//! What an assistant says and does in a turn, in the order it came: parts of
//! the answer, remarks, summaries of its thinking, and the steps in between.
use crate::{
    app::{Doc, Tab},
    markup::{Fed, News, near, whole},
    paths::kept,
    worker::Snapshot,
};
use huddlemux_core::{
    agents::Agent,
    archive::story::Part,
    failure::{Failure, Kind as FailureKind},
};
use iced::widget::markdown;
use std::{
    borrow::Cow,
    cell::{Cell, OnceCell},
    time::Instant,
};

mod aide;
#[cfg(test)]
mod bench;
pub(crate) mod crew;
pub(crate) mod deed;
mod fold;
pub(crate) mod hint;
pub(crate) mod home;
pub(crate) mod menu;
pub(crate) mod past;
pub(crate) mod plan;
pub(crate) mod proposal;
pub(crate) mod recap;
mod repetition;
mod sent;
mod step;
mod thought;
pub(crate) use step::pressed;
mod view;

pub(crate) use fold::head;
pub(crate) use view::bubble;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A part of the answer. Its text is in `Doc::raw`.
    Answer,
    /// Said between the steps, apart from the answer.
    Remark,
    /// What the provider shares of its thinking.
    Thought,
    /// What the user sent into the running turn.
    Word,
    /// What the user answered to a request, below what was asked.
    Reply,
    /// The plan the assistant wrote for the user, to be agreed to.
    Proposal,
    /// Where the list of steps was announced; its rows are in the attempt.
    Plan,
    /// Where the first sub-agent started; their rows are in the attempt.
    Agents,
}
pub struct Piece {
    pub kind: Kind,
    /// Replacements need a generation even if they preserve byte length.
    pub(crate) revision: u64,
    /// Steps of the turn that came before it.
    pub after: usize,
    /// Where it begins: in `Doc::raw`, or in everything the provider shared of
    /// its thinking. Of a reply, where the words of the user begin in its text.
    start: usize,
    /// Its text, unless it is a part of the answer.
    pub text: String,
    /// A thought that is over lies open because the user wants to read it.
    open: bool,
    /// A receipt can include images sent while the answer was running.
    pictures: Box<[crate::pictures::Shot]>,
    /// Exclusive end in Doc::raw for an answer. All other kinds own their text.
    end: usize,
    /// Only needed while waiting for a paragraph boundary after a step.
    boundary: Option<Box<Boundary>>,
    /// A hidden message normally needs only its original bytes. Parse and
    /// keep Markdown on first display or code access.
    content: OnceCell<Box<Rendered>>,
}
struct Rendered {
    body: markdown::Content,
    colors: crate::prose::Syntax,
    paths: Option<crate::paths::State>,
    /// The source had to be written in another way for iced.
    other: bool,
    /// It is still coming, and some of it has to be, or had to.
    fed: Option<Box<Fed>>,
    /// Items before this point cannot contain a block of code.
    skip: Cell<usize>,
}
impl Rendered {
    fn code(&self, number: usize) -> Option<(Option<&str>, &str)> {
        use markdown::Item;
        let items = self.body.items();
        let start = self.skip.get().min(items.len());
        let skip = items[start..].iter().position(|item| {
            matches!(
                item,
                Item::CodeBlock { .. } | Item::List { .. } | Item::Quote(_)
            )
        });
        let first = skip.map_or(items.len(), |i| start + i);
        self.skip.set(first);
        crate::prose::block(&items[first..], number)
    }
    fn extend(&mut self, before: &str, more: &str) {
        if more.is_empty() {
            return;
        }
        // Iced reparses the last item. A partial fence can become code.
        let last = self.body.items().len().saturating_sub(1);
        self.skip.set(self.skip.get().min(last));
        if self.fed.is_none() && (self.other || near(before, more)) {
            return self.renew(before, more);
        }
        let paths = self
            .paths
            .get_or_insert_with(|| crate::paths::State::after(before));
        let new = paths.push(more);
        let Some(fed) = &mut self.fed else {
            if !grown(&mut self.body, &new) {
                self.body = markdown::Content::parse(&kept("", &[before, more].concat()))
            }
            return;
        };
        match fed.push(&new) {
            News::More(at) if grown(&mut self.body, &fed.text[at..]) => {}
            News::More(_) | News::Other => {
                self.body = markdown::Content::parse(&fed.text);
                self.skip.set(0)
            }
            News::Old => self.renew(before, more),
        }
    }
    /// The same where what came changes how all of the text is drawn.
    fn renew(&mut self, before: &str, more: &str) {
        let all = [before, more].concat();
        let fed = Fed::new(&kept("", &all));
        self.body = markdown::Content::parse(&fed.text);
        self.skip.set(0);
        self.paths = Some(crate::paths::State::after(&all));
        self.fed = Some(Box::new(fed))
    }
}
/// Iced reads its last block again with what came. It forgets that block, and with the next
/// part the one before it, when nothing of the new text is drawn: False then.
fn grown(body: &mut markdown::Content, more: &str) -> bool {
    let known = body.items().len();
    body.push_str(more);
    more.is_empty() || body.items().len() >= known.max(1)
}
impl Piece {
    pub fn answer(end: usize) -> Self {
        Self {
            end,
            ..Self::new(Kind::Answer, 0, 0)
        }
    }
    pub(crate) fn source<'a>(&'a self, raw: &'a str) -> &'a str {
        if self.kind == Kind::Answer {
            &raw[self.start..self.end]
        } else {
            &self.text
        }
    }
    fn parse(&self, raw: &str) -> markdown::Content {
        markdown::Content::parse(&whole(&kept("", self.source(raw))))
    }
    /// Search keeps its own plain text index. Inspect cold pieces without
    /// retaining a second copy of the entire chat as parsed Markdown.
    pub(crate) fn inspect<T>(&self, raw: &str, f: impl FnOnce(&[markdown::Item]) -> T) -> T {
        if let Some(rendered) = self.content.get() {
            f(rendered.body.items())
        } else {
            f(self.parse(raw).items())
        }
    }
    pub(crate) fn items(&self, raw: &str) -> &[markdown::Item] {
        self.rendered(raw).body.items()
    }
    fn rendered(&self, raw: &str) -> &Rendered {
        self.content.get_or_init(|| {
            let source = kept("", self.source(raw));
            let source = whole(&source);
            Box::new(Rendered {
                body: markdown::Content::parse(&source),
                colors: Default::default(),
                paths: None,
                other: matches!(source, Cow::Owned(_)),
                fed: None,
                skip: Cell::new(0),
            })
        })
    }
    fn new(kind: Kind, after: usize, start: usize) -> Self {
        Self {
            kind,
            revision: 0,
            after,
            start,
            text: String::new(),
            open: false,
            pictures: Box::default(),
            end: start,
            boundary: None,
            content: OnceCell::new(),
        }
    }
    fn write(&mut self, more: &str) {
        if let Some(rendered) = self.content.get_mut() {
            rendered.extend(&self.text, more);
        }
        self.text.push_str(more)
    }
    /// Takes over a newer version of the whole text.
    fn set(&mut self, text: &str) {
        if let Some(more) = text.strip_prefix(&self.text) {
            self.write(more)
        } else {
            self.revision = self.revision.wrapping_add(1);
            self.text = text.to_owned();
            self.content.take();
        }
    }
}
/// Code blocks are numbered in reading order within their piece. The number of
/// the piece stands in front, so a folded piece moves no other number.
const BLOCKS: usize = 1 << 16;

pub fn first_block(piece: usize) -> usize {
    piece * BLOCKS
}

impl Doc {
    /// Materialize the public conversation before detaching a provider's actions.
    /// An untyped piece would otherwise render as assistant prose, even a thought.
    pub(crate) fn into_transcript(mut self, rows: &mut Vec<Doc>) {
        self.sent = self.sent_here();
        self.input = None;
        self.attempt = None;
        self.mark = None;
        if self.user || self.pieces.iter().all(|p| p.kind == Kind::Answer) {
            if self.user || !self.raw.is_empty() || !self.pictures.is_empty() {
                rows.push(self);
            }
            return;
        }
        let start = rows.len();
        for piece in self.pieces {
            let user = match piece.kind {
                Kind::Answer | Kind::Proposal => false,
                Kind::Reply => {
                    let (asked, said) = piece.text.split_at(piece.start);
                    if !asked.trim().is_empty() {
                        rows.push(Doc::new(false, asked.trim_end().to_owned()));
                    }
                    if !said.trim().is_empty() {
                        rows.push(Doc::new(true, said.to_owned()));
                    }
                    continue;
                }
                Kind::Word => true,
                Kind::Remark | Kind::Thought | Kind::Agents | Kind::Plan => continue,
            };
            let text = piece.source(&self.raw);
            if !text.trim().is_empty() || !piece.pictures.is_empty() {
                let mut row = Doc::new(user, text.to_owned());
                row.pictures = piece.pictures.into_vec();
                rows.push(row);
            }
        }
        if let Some(last) = rows[start..].iter_mut().rev().find(|d| !d.user) {
            last.at = self.at;
            last.spent = self.spent;
        }
    }

    /// Steps the turn has reported so far.
    fn seen(&self) -> usize {
        self.attempt.as_ref().map_or(0, |a| a.steps.len())
    }
    fn last(&self, kind: Kind) -> Option<usize> {
        self.pieces.iter().rposition(|p| p.kind == kind)
    }
    /// Nothing came after this piece.
    fn newest(&self, i: usize) -> bool {
        i + 1 == self.pieces.len() && self.pieces[i].after == self.seen()
    }
    fn open(&mut self, kind: Kind, start: usize) -> &mut Piece {
        let after = self.seen();
        self.pieces.push(Piece::new(kind, after, start));
        self.pieces.last_mut().expect("just pushed")
    }
    /// More of the answer. After a step it begins a part of its own, but never
    /// in the middle of a paragraph: an SSH host reports text and steps apart.
    pub(crate) fn append(&mut self, chunk: &str) {
        let last = self.last(Kind::Answer);
        let before = self.raw.len();
        self.raw.push_str(chunk);
        let seam = match last {
            None => Some(0),
            Some(i) if self.newest(i) => None,
            // A live user message is a hard boundary, even within a paragraph.
            Some(i) if self.pieces[i + 1..].iter().any(|p| p.kind == Kind::Word) => Some(0),
            Some(i) => {
                let piece = &mut self.pieces[i];
                piece
                    .boundary
                    .get_or_insert_default()
                    .find(&self.raw[piece.start..], before - piece.start)
            }
        };
        let (old, new) = chunk.split_at(seam.unwrap_or(chunk.len()));
        let opens = !new.trim().is_empty();
        if let Some(i) = last {
            let piece = &mut self.pieces[i];
            if !old.is_empty()
                && let Some(rendered) = piece.content.get_mut()
            {
                rendered.extend(&self.raw[piece.start..before], old);
            }
            piece.end += old.len();
            if opens {
                piece.boundary = None;
            }
        }
        if opens {
            // Leave whitespace after a boundary in raw until the first word
            // arrives. It can be a code block's indentation, even across chunks.
            let start = last.map_or(0, |i| self.pieces[i].end);
            let end = self.raw.len();
            self.open(Kind::Answer, start).end = end;
        }
    }
    /// What a log tells next of the turn. A step that is new began at `at`.
    pub(crate) fn told(&mut self, part: &Part, at: Instant) {
        match part {
            Part::Text(text) if self.raw.is_empty() => self.append(text),
            Part::Text(text) => self.append(&format!("\n\n{text}")),
            Part::Stopped => {
                if let Some(a) = &mut self.attempt {
                    a.failure
                        .get_or_insert_with(|| Failure::of(FailureKind::Cancelled));
                }
            }
            Part::Remark(text) => {
                self.remark("");
                self.remark(text)
            }
            Part::Thought(text) => self.think(&format!("\n\n{text}"), Some(self.thought)),
            Part::Plan(rows) => self.planned(rows.clone()),
            Part::Step(tool) => {
                if let Some(a) = &mut self.attempt {
                    let known = a.steps.len();
                    a.step(tool);
                    if let Some(step) = a.steps.get_mut(known) {
                        step.start = at
                    }
                }
            }
        }
    }
    pub fn snapshot(&mut self, s: &Snapshot) {
        let Some(a) = self.attempt.as_mut() else {
            return;
        };
        a.snapshot(s);
        if s.apart {
            return;
        }
        self.think(&s.summary, s.cut);
        if s.cut.is_none() {
            self.note(&s.note)
        }
    }
    pub fn planned(&mut self, rows: Vec<String>) {
        if let Some(a) = self.attempt.as_mut() {
            a.plan = rows;
            if !a.plan.is_empty() {
                self.mark(Kind::Plan)
            }
        }
    }
    pub fn agents(&mut self, rows: Vec<Agent>) {
        if let Some(a) = self.attempt.as_mut() {
            a.rates.agents(Instant::now(), &rows);
            a.agents = rows;
            if !a.agents.is_empty() {
                self.mark(Kind::Agents)
            }
        }
    }
    /// More of a remark. An empty text starts the next one.
    pub fn remark(&mut self, text: &str) {
        match self.last(Kind::Remark) {
            Some(i)
                if !text.is_empty()
                    && !self.pieces[i + 1..].iter().any(|p| p.kind == Kind::Word) =>
            {
                self.pieces[i].write(text)
            }
            _ => self.open(Kind::Remark, 0).write(text),
        }
    }
    /// The latest remark as a whole. An SSH host reports only that, and only
    /// from time to time: a text with the same beginning is the same remark.
    /// With a plan it can be the step that is being worked on.
    fn note(&mut self, note: &str) {
        const SAME: usize = 24;
        let plan = self.attempt.iter().flat_map(|a| &a.plan);
        if note.is_empty() || plan.into_iter().any(|row| row.ends_with(note)) {
            return;
        }
        let alike = |p: &Piece| {
            let mut both = p.text.chars().zip(note.chars()).take(SAME);
            both.all(|(a, b)| a == b)
        };
        match self.last(Kind::Remark).filter(|&i| alike(&self.pieces[i])) {
            Some(i) => self.pieces[i].set(note),
            None => self.open(Kind::Remark, 0).set(note),
        }
    }
    /// `summary` is the end of what the provider shares of its thinking, after
    /// `cut` bytes that are no longer sent. An SSH host does not tell how many:
    /// then it is one text that changes.
    pub fn think(&mut self, summary: &str, cut: Option<usize>) {
        let last = self.last(Kind::Thought);
        let Some(cut) = cut else {
            match last {
                Some(i) => self.pieces[i].set(summary),
                None if summary.is_empty() => {}
                None => self.open(Kind::Thought, 0).set(summary),
            }
            return;
        };
        let told = std::mem::replace(&mut self.thought, cut + summary.len());
        let from = |at: usize| summary.get(at.saturating_sub(cut)..).unwrap_or_default();
        match last.filter(|&i| self.newest(i)) {
            // What is no longer sent cannot be set again, only added to.
            Some(i) if self.pieces[i].start < cut => self.pieces[i].write(from(told)),
            Some(i) => {
                let text = from(self.pieces[i].start).trim_start();
                self.pieces[i].set(text)
            }
            None if from(told).trim().is_empty() => {}
            None => self.open(Kind::Thought, told).set(from(told).trim_start()),
        }
    }
    /// A thought or a remark that is told by itself.
    pub(crate) fn begins(&mut self, kind: Kind, text: &str) {
        let start = self.thought;
        self.thought += text.len();
        self.open(kind, start).write(text)
    }
    /// The last piece of this kind goes on: what stood behind `from` is another text now.
    /// False when so much of it is not here.
    pub(crate) fn goes_on(&mut self, kind: Kind, from: usize, more: &str) -> bool {
        let last = self.last(kind).map(|i| &mut self.pieces[i]);
        let Some(piece) = last.filter(|p| p.text.is_char_boundary(from)) else {
            return false;
        };
        if from == piece.text.len() {
            piece.write(more);
        } else {
            let text = piece.text[..from].to_owned() + more;
            piece.set(&text);
        }
        true
    }
    /// What the user sent into the turn while it was running.
    pub fn word(&mut self, text: &str) {
        self.open(Kind::Word, 0).text = text.to_owned()
    }
    /// What the user wrote here, the first one first: the message, or what went into
    /// the answer while it was running.
    pub(crate) fn own_words(&self) -> Vec<&str> {
        use huddlemux_core::handoff::own;
        if self.user {
            return self.asked().then(|| own(&self.raw)).into_iter().collect();
        }
        self.words().map(|(_, words)| words).collect()
    }
    /// What the user answered, and to what.
    pub fn replied(&mut self, asked: &str, said: &str) {
        self.open(Kind::Reply, asked.len() + 1).text = format!("{asked}\n{said}")
    }
    /// Marks the place of something that keeps changing: the plan, the agents.
    fn mark(&mut self, kind: Kind) {
        if self.last(kind).is_none() {
            self.open(kind, 0);
        }
    }
    /// The part of the answer that stays when the work of the turn is folded.
    pub fn final_part(&self) -> Option<usize> {
        self.last(Kind::Answer)
    }
    /// What the assistant said in the pieces that `of` picks, and what it proposed.
    fn texts<'a>(&'a self, of: impl Fn(usize) -> bool + 'a) -> impl Iterator<Item = &'a str> {
        self.pieces
            .iter()
            .enumerate()
            .filter_map(move |(n, piece)| {
                let text = match piece.kind {
                    Kind::Answer if of(n) => piece.source(&self.raw),
                    Kind::Remark if of(n) => &piece.text,
                    Kind::Proposal => &piece.text,
                    _ => return None,
                }
                .trim();
                (!text.is_empty()).then_some(text)
            })
    }
    /// Replaying history only needs line counts, so borrow the visible text.
    fn spoken(&self, all: bool) -> impl Iterator<Item = &str> {
        let last = self.final_part();
        self.texts(move |n| all || last == Some(n) || self.replies(n))
    }
    /// What is copied: with `all` everything the assistant said in the turn,
    /// else the parts that stay when the work is folded.
    pub fn said(&self, all: bool) -> String {
        self.spoken(all).collect::<Vec<_>>().join("\n\n")
    }
    /// How the turn ended, without what was said on the way.
    pub fn ending(&self) -> String {
        let last = self.final_part();
        let texts = self.texts(|n| last == Some(n));
        texts.collect::<Vec<_>>().join("\n\n")
    }
    /// The table with this number, counted as the code is.
    pub(crate) fn table(&self, number: usize) -> Option<Vec<Vec<String>>> {
        let piece = self.pieces.get(number / BLOCKS)?;
        let text = piece.source(&self.raw);
        crate::sheets::tables(text).into_iter().nth(number % BLOCKS)
    }
    pub(crate) fn syntax(&self, number: usize) -> Option<&crate::prose::Syntax> {
        // One slot per piece. Other fences must not evict it on every redraw.
        if !number.is_multiple_of(BLOCKS) {
            return None;
        }
        Some(&self.pieces.get(number / BLOCKS)?.content.get()?.colors)
    }
    /// The code block with this number (first_block), and its language.
    pub(crate) fn code(&self, number: usize) -> Option<(Option<&str>, &str)> {
        let piece = self.pieces.get(number / BLOCKS)?;
        piece.rendered(&self.raw).code(number % BLOCKS)
    }
}

impl Tab {
    /// A live reply was deliberately skipped during a scroll. Its parser
    /// can be freed once the turn is complete, even without another scroll.
    pub(crate) fn finished_markdown(&mut self, response: Option<usize>) {
        for i in [response, self.docs.len().checked_sub(1)]
            .into_iter()
            .flatten()
        {
            if !self.markdown_window.contains(&i)
                && let Some(doc) = self.docs.get_mut(i)
            {
                for piece in &mut doc.pieces {
                    piece.content.take();
                }
            }
        }
    }
    /// Keep neighboring turns warm for scroll reversals and tab switches.
    /// Visit only the rows leaving the previous window, even on a long jump.
    pub(crate) fn keep_markdown(&mut self, start: usize, end: usize) {
        const NEAR: usize = 24;
        let len = self.docs.len();
        let next = start.saturating_sub(NEAR)..(end + NEAR).min(len);
        if self.markdown_window == next {
            return;
        }
        let old = std::mem::replace(&mut self.markdown_window, next.clone());
        let end = old.end.min(len);
        let before = old.start..end.min(next.start);
        let after = old.start.max(next.end)..end;
        for i in before.chain(after) {
            if (self.busy || self.streaming) && (self.response == Some(i) || i + 1 == len) {
                continue;
            }
            for piece in &mut self.docs[i].pieces {
                piece.content.take();
            }
        }
    }
    /// The provider took in what was sent into the running turn.
    pub(crate) fn steered(&mut self, text: String) {
        self.questions_close();
        let pictures = self.followups.taken();
        if let Some(d) = self.reply() {
            let piece = d.open(Kind::Word, 0);
            piece.text = text;
            piece.pictures = pictures.into_boxed_slice();
        }
    }
}

/// Only completed lines can change the fence state. An incomplete line may
/// still acquire more backticks, or text following a potential closing fence.
#[derive(Default)]
struct Boundary {
    read: usize,
    fence: Option<(char, usize)>,
    ready: bool,
}
impl Boundary {
    /// Bytes in the new chunk through the first blank line outside code.
    fn find(&mut self, text: &str, before: usize) -> Option<usize> {
        if self.ready {
            return Some(0);
        }
        if !text[before..].contains('\n') && !text[..before].ends_with('\n') {
            return None;
        }
        for line in text[self.read..].split_inclusive('\n') {
            if !line.ends_with('\n') {
                break;
            }
            self.read += line.len();
            let line = line.trim_start_matches(' ');
            let sign = line.chars().next().filter(|c| matches!(c, '`' | '~'));
            let long = sign.map_or(0, |s| line.chars().take_while(|c| *c == s).count());
            match self.fence {
                Some((s, n)) => {
                    let ends = sign == Some(s) && long >= n && line[long..].trim().is_empty();
                    if ends {
                        self.fence = None;
                    }
                }
                None if long >= 3 => self.fence = sign.map(|s| (s, long)),
                None if self.read >= before && line.trim().is_empty() => {
                    self.ready = true;
                    return Some(self.read - before);
                }
                None => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod retention {
    use super::*;
    use crate::app::App;

    fn warm(doc: &Doc) -> bool {
        doc.pieces.iter().any(|p| p.content.get().is_some())
    }

    #[test]
    fn scrolling_history_keeps_nearby_replies_and_reopens_the_same_code() {
        let mut app = App::new().0;
        let t = app.tab();
        t.docs = (0..1000)
            .map(|i| Doc::new(i % 2 == 0, format!("**{i}**\n\n```rust\nlet n = {i};\n```")))
            .collect();
        for start in (0..1000).step_by(10).rev() {
            t.keep_markdown(start, start + 10);
            for d in t.docs[start..start + 10].iter().filter(|d| !d.user) {
                assert_eq!(d.code(0).unwrap().0, Some("rust"));
            }
        }
        assert!(warm(&t.docs[11]));
        assert_eq!(t.docs.iter().filter(|d| warm(d)).count(), 17);
        assert!(crate::find::text_of(&t.docs[999]).contains("999"));
        assert!(!warm(&t.docs[999]));
        t.put_before(vec![Doc::new(true, "Earlier".into())]);
        t.keep_markdown(991, 1001);
        assert_eq!(t.docs[1000].code(0).unwrap().1.trim(), "let n = 999;");
        assert_eq!(t.docs.iter().filter(|d| warm(d)).count(), 1);
    }

    #[test]
    fn an_offscreen_stream_keeps_its_incremental_parser() {
        let mut app = App::new().0;
        let t = app.tab();
        t.docs = (0..100).map(|_| Doc::new(false, "Bak C:".into())).collect();
        t.busy = true;
        t.response = Some(97);
        t.keep_markdown(90, 100);
        for d in &t.docs[97..] {
            let _ = d.pieces[0].items(&d.raw);
        }
        t.keep_markdown(0, 10);
        assert!(warm(&t.docs[97]) && !warm(&t.docs[98]) && warm(&t.docs[99]));
        let d = &mut t.docs[97];
        d.append(r"\src\_örnek");
        let cold = Doc::new(false, d.raw.clone());
        assert_eq!(crate::find::text_of(d), crate::find::text_of(&cold));
        t.busy = false;
        t.finished_markdown(t.response);
        assert!(!warm(&t.docs[97]) && !warm(&t.docs[99]));
    }
}
