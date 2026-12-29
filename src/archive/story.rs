//! A closed chat as the window showed it while it ran: the messages that
//! `Archive::page` finds, and between them the remarks, thoughts, plans and
//! steps of the log. For the window, for one that asks for it over SSH, and for the
//! terminal at its highest level. The web sharing reads the messages alone.
use super::{Archive, Pictured, RECORD_LIMIT, SCANNED, WINDOW, parts, pictured, split};
use crate::{
    chat::{self, Chat},
    connection::Connection,
    fork,
    json::{self, Value},
    model::{Provider, safe},
    picture::{Named, Sent},
    stream::Tool,
};
use std::{
    collections::{BTreeSet, HashSet},
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    ops::Range,
    path::{Path, PathBuf},
};

mod antigravity;
mod claude;
mod codex;
pub(super) use claude::injected;
pub(super) use codex::tool_kind;

/// A step whose result has not been read yet.
const RUNNING: &str = "Çalışıyor";

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// A message, in parts of at most 96 KiB.
    Text(String),
    /// The provider explicitly aborted this turn, even if it never emitted a step.
    Stopped,
    /// A short note between the steps, not the answer.
    Remark(String),
    /// What the provider itself keeps as a readable summary of its thinking.
    Thought(String),
    /// The whole list after a change, with the row prefixes of `Event::Plan`.
    /// Empty when it was cleared.
    Plan(Vec<String>),
    /// A call together with its result, at the place of the call.
    Step(Box<Tool>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Written by the user. It starts a new turn.
    pub user: bool,
    pub part: Part,
    /// When it was logged, in Unix seconds. None when the log does not say.
    pub at: Option<i64>,
    /// How many pictures went with a message of the user.
    pub pictures: usize,
    /// Those of them that can still be seen.
    pub sent: Vec<Sent>,
    /// Where the log can be cut after it. See `fork::mark`.
    pub mark: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Story {
    /// In the order of the log. The first turn can have begun before them.
    pub entries: Vec<Entry>,
    /// The `end` of the page before this one, as `Archive::page` gives it.
    pub older: Option<u64>,
}

/// One page of the log, from its end or from the `older` of a later page.
pub fn story(path: &Path, chat: &Chat, end: Option<u64>) -> io::Result<Story> {
    let mut log = Archive::new(path, chat, "")?;
    let end = end.map_or(log.ends[0], |n| n.min(log.ends[0]));
    let (ends, oldest, older) = walk(&mut log, chat, end)?;
    let mut reader = Reader::new(chat);
    if !chat.connection.api() {
        reader.prepare(&mut log, older)?
    }
    let first = reader.border();
    reader.read(&oldest);
    for end in ends.iter().rev().skip(1) {
        reader.read(&log.told(*end)?.1)
    }
    let page = first..reader.border();
    reader.complete(&mut log, end, &page)?;
    Ok(Story {
        entries: reader.finish(page),
        older,
    })
}
/// The walk of `seek_page`: back until a window holds a message. Here the
/// windows on the way count too, because they hold steps. Gives where they end,
/// from the newest to the oldest, the text of the oldest and what is before it.
fn walk(log: &mut Archive, chat: &Chat, end: u64) -> io::Result<(Vec<u64>, Vec<u8>, Option<u64>)> {
    let mut ends = vec![end];
    let mut from = end;
    loop {
        let (start, bytes) = log.told(from)?;
        if start == 0 {
            return Ok((ends, bytes, None));
        }
        if ends.len() >= SCANNED || speaks(chat, &bytes) {
            return Ok((ends, bytes, Some(start)));
        }
        ends.push(start);
        from = start
    }
}
/// The first record of a log.
pub(super) fn head(log: &mut Archive) -> io::Result<Vec<u8>> {
    first(&mut log.file)
}
pub(super) fn first(file: &mut File) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    BufReader::new(file.take(WINDOW)).read_until(b'\n', &mut line)?;
    Ok(line)
}
/// About one window of whole lines behind an offset, and where the next begin.
fn after(log: &mut Archive, start: u64) -> io::Result<(Vec<u8>, u64)> {
    let len = log.file.metadata()?.len().max(start);
    let mut span = WINDOW;
    loop {
        let end = len.min(start.saturating_add(span));
        log.file.seek(SeekFrom::Start(start))?;
        let mut buf = vec![0; (end - start) as usize];
        log.file.read_exact(&mut buf)?;
        if end == len {
            return Ok((buf, end));
        }
        if let Some(i) = buf.iter().rposition(|&b| b == b'\n') {
            buf.truncate(i + 1);
            return Ok((buf, start + i as u64 + 1));
        }
        if span == RECORD_LIMIT {
            return Ok((Vec::new(), end));
        }
        span *= 2;
    }
}
fn rows(bytes: &[u8]) -> impl Iterator<Item = Value<'_>> {
    let lines = bytes.split(|&b| b == b'\n').filter(|line| !line.is_empty());
    lines.filter_map(json::parse)
}
/// Whether a window holds a message that would be shown.
fn speaks(chat: &Chat, bytes: &[u8]) -> bool {
    let (api, provider) = (chat.connection.api(), chat.connection.provider());
    let mut found = false;
    for row in rows(bytes).filter(|row| !claude::injected(row)) {
        chat::message(&row, api, provider, |user, text, _| {
            parts(&mut None, user, text, |_| found = true)
        });
        if found {
            break;
        }
    }
    found
}

pub(super) struct Reader {
    connection: Connection,
    cwd: PathBuf,
    draft: Draft,
    antigravity: antigravity::Reader,
    claude: claude::Reader,
    codex: codex::Reader,
    /// The pictures of the next message, from a record before it.
    copies: Vec<Option<Sent>>,
    /// What is read now is not shown, so its pictures are not unpacked.
    aside: bool,
    /// The turn of Codex that is being read.
    turn: Option<String>,
    /// Entries that `news` has looked at, and those it has handed over.
    told: usize,
    shown: HashSet<usize>,
}
impl Reader {
    pub(super) fn new(chat: &Chat) -> Self {
        Self {
            connection: chat.connection,
            cwd: chat.cwd.clone(),
            draft: Draft::default(),
            antigravity: Default::default(),
            claude: Default::default(),
            codex: Default::default(),
            copies: Vec::new(),
            aside: false,
            turn: None,
            told: 0,
            shown: HashSet::new(),
        }
    }
    /// A reader that begins in the middle of a log. The first record of the log
    /// says how the rest is kept.
    pub(super) fn within(chat: &Chat, head: &[u8]) -> Self {
        let mut reader = Self::new(chat);
        if chat.connection.provider() == Provider::Codex {
            reader.codex.head(head);
            reader.codex.cut = true
        }
        reader
    }
    /// What came since the last call while the turn still runs. A step comes
    /// again when more of it is known.
    pub(super) fn news(&mut self) -> Vec<Entry> {
        let told = std::mem::replace(&mut self.told, self.draft.entries.len());
        let mut places: BTreeSet<_> = self.draft.changed.drain(..).collect();
        places.extend(told..self.told);
        let raw = self.codex.raw().collect::<HashSet<_>>();
        places.retain(|i| self.shown.contains(i) || !raw.contains(i));
        self.shown.extend(&places);
        let entries = places.into_iter().map(|i| self.draft.entries[i].clone());
        entries.collect()
    }
    /// Some step has no result yet.
    pub(super) fn works(&self) -> bool {
        self.waits(&(0..self.draft.entries.len()))
    }
    /// Reads what the page needs to know but does not show.
    fn prepare(&mut self, log: &mut Archive, older: Option<u64>) -> io::Result<()> {
        if self.connection.provider() == Provider::Codex {
            self.codex.head(&head(log)?)
        }
        // From the window before come the results of its calls, and the second
        // record of something it has already told.
        if let Some(end) = older {
            let (start, bytes) = log.chunk(end)?;
            self.codex.cut = start > 0;
            self.aside = true;
            self.read(&bytes);
            self.aside = false
        }
        Ok(())
    }
    /// A result can lie behind the end of the page.
    fn complete(&mut self, log: &mut Archive, end: u64, page: &Range<usize>) -> io::Result<()> {
        let mut from = end;
        for _ in 0..SCANNED {
            if !self.waits(page) {
                break;
            }
            let (bytes, next) = after(log, from)?;
            if next == from {
                break;
            }
            self.read(&bytes);
            from = next
        }
        Ok(())
    }
    /// The page begins with what is read from now on, or it has ended. `page`
    /// looks for repeated messages in one window at a time, so they do not count
    /// across its start.
    fn border(&mut self) -> usize {
        self.draft.previous = None;
        self.codex.border();
        self.draft.entries.len()
    }
    fn read(&mut self, bytes: &[u8]) {
        rows(bytes).for_each(|row| self.row(row))
    }
    pub(super) fn matches_turn(&self, row: &Value<'_>) -> bool {
        self.codex.matches_turn(row["payload"]["turn_id"].text())
    }
    pub(super) fn assignment(&mut self, text: &str, at: Option<i64>) {
        if self.draft.say(true, text, at) {
            self.codex.asked = true;
        }
    }
    pub(super) fn row(&mut self, row: Value<'_>) {
        let connection = self.connection;
        let first = self.draft.entries.len();
        let pictures = pictured(&row, connection.api(), connection.provider());
        let sent = self.sent(&row);
        let mark = fork::mark(
            &row,
            connection.api(),
            connection.provider(),
            &mut self.turn,
        );
        let (draft, cwd) = (&mut self.draft, &self.cwd);
        let at = chat::logged(&row);
        if connection.api() {
            chat::message(&row, true, connection.provider(), |user, text, at| {
                draft.say(user, text, at);
            })
        } else if connection == Connection::LocalAcp(crate::connection::Profile::Antigravity) {
            self.antigravity.row(draft, cwd, &row)
        } else if connection.provider() == Provider::Codex {
            self.codex.row(draft, cwd, row)
        } else {
            self.claude.row(draft, cwd, &row)
        }
        let count = match pictures {
            Pictured::No => None,
            Pictured::Alone(words) => {
                if draft.say(true, &words, at)
                    && !connection.api()
                    && connection.provider() == Provider::Codex
                {
                    self.codex.asked = true;
                }
                Some(0)
            }
            Pictured::Beside(count) => Some(count),
        };
        for e in &mut draft.entries[first..] {
            e.mark.clone_from(&mark)
        }
        let Some(count) = count else {
            return;
        };
        if let Some(e) = draft.entries.get_mut(first).filter(|e| e.user) {
            (e.pictures, e.sent) = (count, sent)
        }
    }
    /// The pictures of this message that are still there.
    fn sent(&mut self, row: &Value<'_>) -> Vec<Sent> {
        let (api, provider) = (self.connection.api(), self.connection.provider());
        if !api && provider == Provider::Codex {
            let copies = chat::copies(row);
            if !copies.is_empty() {
                self.copies = copies.into_iter().map(Named::sent).collect();
                return Vec::new();
            }
        }
        let named = chat::pictures(row, api, provider);
        if named.is_empty() {
            return Vec::new();
        }
        let mut copies = std::mem::take(&mut self.copies);
        if self.aside {
            return Vec::new();
        }
        if copies.len() != named.len() {
            copies = vec![None; named.len()]
        }
        // The file may be gone since then, or hold something else.
        let sent = named.into_iter().zip(copies);
        sent.filter_map(|(named, copy)| copy.or_else(|| named.sent()))
            .collect()
    }
    /// Some step of the page has no result yet.
    fn waits(&self, page: &Range<usize>) -> bool {
        let unseen = &self.codex.unseen;
        let entries = page.clone().zip(&self.draft.entries[page.clone()]);
        let mut steps = entries.filter(|(i, _)| !unseen.contains(i));
        steps.any(|(_, e)| matches!(&e.part, Part::Step(t) if t.status == RUNNING))
    }
    fn finish(self, page: Range<usize>) -> Vec<Entry> {
        let unseen = self.codex.unseen;
        let entries = self.draft.entries.into_iter().enumerate();
        let entries = entries.skip(page.start).take(page.len());
        let shown = entries.filter(|(i, _)| !unseen.contains(i));
        let mut shown = shown.map(|(_, e)| e).collect::<Vec<_>>();
        for entry in &mut shown {
            if let Part::Step(step) = &mut entry.part
                && step.status == RUNNING
            {
                step.status = "Durduruldu".into()
            }
        }
        shown
    }
}

/// What has been read so far, in the order of the log.
#[derive(Default)]
struct Draft {
    entries: Vec<Entry>,
    /// The last message, to find one that only repeats it.
    previous: Option<u64>,
    /// The list as this turn last showed it.
    plan: Vec<String>,
    /// Steps that were looked up to be changed, for `Reader::news`.
    changed: Vec<usize>,
}
impl Draft {
    fn add(&mut self, user: bool, part: Part, at: Option<i64>) {
        self.entries.push(Entry {
            user,
            part,
            at,
            pictures: 0,
            sent: Vec::new(),
            mark: None,
        })
    }
    /// A message by the rules of `Archive::page`. True when it is shown.
    fn say(&mut self, user: bool, text: &str, at: Option<i64>) -> bool {
        let before = self.entries.len();
        let entries = &mut self.entries;
        parts(&mut self.previous, user, text, |part| {
            entries.push(Entry {
                user,
                part: Part::Text(part.to_owned()),
                at,
                pictures: 0,
                sent: Vec::new(),
                mark: None,
            })
        });
        let shown = self.entries.len() > before;
        if shown && user {
            self.plan.clear()
        }
        shown
    }
    /// A message that is not shown still stands between two equal ones.
    fn skip(&mut self, user: bool, text: &str) {
        parts(&mut self.previous, user, text, |_| {})
    }
    /// A remark or a thought.
    fn note(&mut self, part: fn(String) -> Part, text: &str, at: Option<i64>) {
        let text = safe(text);
        split(text.trim(), |piece| {
            self.add(false, part(piece.to_owned()), at)
        })
    }
    fn plan(&mut self, rows: Vec<String>, at: Option<i64>) {
        if rows != self.plan {
            self.plan.clone_from(&rows);
            self.add(false, Part::Plan(rows), at)
        }
    }
    /// Gives the step a place and tells where it is.
    fn step(&mut self, tool: Tool, at: Option<i64>) -> usize {
        self.add(false, Part::Step(Box::new(tool)), at);
        self.entries.len() - 1
    }
    fn tool(&mut self, entry: usize) -> Option<&mut Tool> {
        self.changed.push(entry);
        match &mut self.entries.get_mut(entry)?.part {
            Part::Step(tool) => Some(tool),
            _ => None,
        }
    }
}
/// A length in seconds as the milliseconds of a step.
fn millis(seconds: f64) -> Option<u64> {
    (seconds.is_finite() && seconds >= 0.).then(|| (seconds * 1000.).round() as u64)
}

#[cfg(test)]
pub(super) mod tests;
