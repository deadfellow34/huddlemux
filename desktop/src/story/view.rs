//! A turn as it is read: one line that says what the assistant did, behind it
//! the work in the order it happened, and the answer.
use super::{
    Kind, Piece,
    deed::{Told, sentence},
    first_block, fold,
    step::{LANE, ROOM, pressed},
};
use crate::lang::text;
use crate::{
    app::{App, Doc, Msg},
    composer::tint,
    find::words::within,
    fit::fit,
    kit::mark,
    navigation::tool,
    prose::{Page, Place},
    theme::{Ink, mono, surface},
    toast::Copied,
    turn::Attempt,
    view::{El, glyph, line, short_name, small},
};
use huddlemux_core::{
    agents::{Agent, Status},
    connection::Connection,
    model::Provider,
    progress::Detail,
    stream::needed,
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::{Fill, Shrink},
    Padding,
    widget::{Column, column, container, row, space, text_editor},
};
use std::ops::Range;

/// Room between the parts of a turn, close to that between two paragraphs.
pub const PART: f32 = 13.;
/// Height of the line over a turn.
const LINE: f32 = 28.;

/// The line over a turn. `open` is None when nothing is behind it.
fn headline<'a>(
    connection: Connection,
    live: bool,
    words: String,
    open: Option<(bool, Msg)>,
    room: f32,
    c: Ink,
) -> El<'a> {
    let provider = connection.provider();
    let sign = if live {
        mark(provider, 16., c)
    } else {
        crate::kit::mark_in(provider, 16., c.muted)
    };
    let sentence = container(fit(words).size(13.5).color(c.muted)).max_width(room - 48.);
    let mut words = row![container(sign).center_x(LANE), sentence]
        .spacing(ROOM)
        .align_y(Center)
        .height(LINE);
    let Some((open, msg)) = open else {
        return words.into();
    };
    words = words.push(glyph(if open { "down" } else { "next" }, c.muted, 13.));
    pressed(words, 0., msg)
}
/// The colour of text beside the answer.
fn quieter(c: Ink) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(c.muted),
        ..Default::default()
    }
}
/// Words the user sent, at the right edge.
pub fn bubble<'a>(body: impl Into<El<'a>>, room: f32, c: Ink) -> El<'a> {
    container(body)
        .padding([11, 17])
        .max_width(room * 0.78)
        .style(move |_| surface(c.active, Color::TRANSPARENT, 18.))
        .into()
}

/// Something a turn shows below its line.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Part {
    /// Steps with nothing said in between.
    Steps(Range<usize>),
    Piece(usize),
}

impl App {
    /// The work of a turn is shown.
    pub fn unfolded(&self, a: &Attempt) -> bool {
        let p = &self.prefs;
        let stays = a.end.is_none() || !p.collapse || a.held || a.failure.is_some();
        a.expanded
            .unwrap_or(p.detail == Detail::Full || p.expand && stays)
    }
    /// There is work to fold away.
    fn folds(&self, d: &Doc, a: &Attempt) -> bool {
        let p = &self.prefs;
        let said = |x: &Piece| {
            use Kind::*;
            matches!(x.kind, Answer | Word | Reply | Proposal)
        };
        let work = |x: &Piece| !said(x) && self.may(a, x);
        p.show_summary(a.connection)
            && (p.steps && !a.steps.is_empty() || d.pieces.iter().any(work))
    }
    /// What Copy on docs[i] copies: what is shown of its turn.
    pub fn shown_text(&self, i: usize) -> String {
        let t = self.current();
        let d = &t.docs[i];
        match &d.attempt {
            Some(a) => d.said(!self.folds(d, a) || self.unfolded(a)),
            None => t.turn_text(i),
        }
    }
    /// The parts of a turn that may be shown at all.
    pub(crate) fn may(&self, a: &Attempt, piece: &Piece) -> bool {
        let p = &self.prefs;
        let shown = p.show_summary(a.connection);
        match piece.kind {
            Kind::Answer | Kind::Word | Kind::Reply => true,
            Kind::Proposal => !piece.text.trim().is_empty(),
            Kind::Remark if needed(&piece.text) => true,
            // Claude Code sums up its steps in remarks.
            Kind::Remark => {
                let steps = p.steps || a.connection.provider() != Provider::Claude;
                shown && steps && !piece.text.trim().is_empty()
            }
            Kind::Thought => shown && !piece.text.trim().is_empty(),
            Kind::Plan => shown && !a.plan.is_empty(),
            Kind::Agents => !a.agents.is_empty() && (p.subagents || a.roster_open),
        }
    }
    /// What is shown of a turn below its line, in the order it happened.
    pub(super) fn parts(&self, d: &Doc, a: &Attempt) -> Vec<Part> {
        let open = !self.folds(d, a) || self.unfolded(a);
        let steps = open && self.prefs.steps && self.prefs.show_summary(a.connection);
        let last = d.final_part();
        // A plan that is being worked on is always at the end, where the eyes
        // are. Afterwards it stands where it was made.
        let ahead = a.plan.iter().any(|row| super::plan::ahead(row));
        let pinned = (a.end.is_none() || a.held) && ahead;
        let mut parts = Vec::new();
        let mut from = 0;
        for (n, piece) in d.pieces.iter().enumerate() {
            let running = |g: &Agent| g.status == Status::Running;
            let stays = match piece.kind {
                Kind::Answer => Some(n) == last,
                Kind::Word | Kind::Reply | Kind::Proposal => true,
                // They can go on after the turn has ended.
                Kind::Agents => a.agents.iter().any(running),
                _ => false,
            };
            // "Ham kaynak" shows the whole answer once, in its last place.
            let raw = d.raw_view && piece.kind == Kind::Answer && Some(n) != last;
            let pinned = pinned && piece.kind == Kind::Plan;
            if raw || pinned || !self.may(a, piece) || !(open || stays) {
                continue;
            }
            if steps && piece.after > from {
                parts.push(Part::Steps(from..piece.after))
            }
            from = from.max(piece.after);
            parts.push(Part::Piece(n))
        }
        if steps && a.steps.len() > from {
            parts.push(Part::Steps(from..a.steps.len()))
        }
        let plan = d.last(Kind::Plan).filter(|_| open && pinned);
        let plan = plan.filter(|&n| self.may(a, &d.pieces[n]));
        parts.extend(plan.map(Part::Piece));
        parts
    }
    /// Opens what is folded over this piece of docs[i].
    pub(crate) fn uncover(&mut self, i: usize, piece: usize) {
        if self.current().hidden(i) {
            self.tab().turn_over(i)
        }
        let d = &self.current().docs[i];
        let folded = |a: &&Attempt| !self.parts(d, a).contains(&Part::Piece(piece));
        let turn = d.attempt.as_deref().filter(folded).map(|a| a.id);
        if let Some(a) = turn.and_then(|id| self.tab().turn(id)) {
            a.expanded = Some(true)
        }
        let d = &mut self.tab().docs[i];
        let plan = d
            .pieces
            .get(piece)
            .is_some_and(|p| p.kind == Kind::Proposal);
        if let Some(a) = d.attempt.as_mut().filter(|_| plan) {
            a.spread = Some(true)
        }
    }
    /// The body of an answer, without its actions and its footer.
    pub fn story<'a>(&'a self, i: usize, d: &'a Doc, c: Ink) -> Column<'a, Msg> {
        let mut page = Column::new().width(Fill).spacing(PART);
        let Some(a) = &d.attempt else {
            if let Some((count, open)) = self.current().earlier(i) {
                let words = format!("{count} ara mesaj");
                let conn = self.current().chat.connection;
                let open = Some((open, Msg::Unfold(i)));
                page = page.push(headline(conn, false, words, open, self.chat_width(), c))
            }
            return self.texts(page, i, d, c);
        };
        let p = &self.prefs;
        let live = a.end.is_none();
        let steps = p.show_summary(a.connection) && p.steps;
        let folds = self.folds(d, a);
        let open = !folds || self.unfolded(a);
        page = page.push(crate::chores::begun_by(d, a).map(|words| small(words, c.muted)));
        if folds || live && d.raw.is_empty() {
            let waits = live && self.current().wants().is_some();
            let told = Told {
                steps,
                agents: p.subagents,
                waits,
            };
            let mut words = sentence(short_name(a.connection), a, told);
            // The footer has the time; without the clocks there is none.
            if !live && !p.clock && a.seconds() > 0 {
                words = format!("{words}, {} sürdü", time::elapsed(a.seconds()))
            }
            let open = folds.then(|| (open, Msg::Expand(a.id, !open)));
            // The mark is lit while the assistant works.
            page = page.push(headline(
                a.connection,
                live && !waits,
                words,
                open,
                self.chat_width(),
                c,
            ))
        }
        // Some commands only do something, like one that sums up the chat.
        if !live && !folds && !d.answered() && a.failure.is_none() {
            let words = format!("{} yanıt yazmadan bitirdi", short_name(a.connection));
            page = page.push(headline(
                a.connection,
                false,
                words,
                None,
                self.chat_width(),
                c,
            ))
        }
        let last = d.final_part().filter(|_| !live && d.selection.is_none());
        for (k, part) in self.parts(d, a).into_iter().enumerate() {
            let ends = matches!(part, Part::Piece(n) if Some(n) == last);
            page = page
                .push((ends && k > 0).then(|| line(c)))
                .push(match part {
                    Part::Steps(range) => self.group(a, range, c),
                    Part::Piece(n) => self.piece(i, d, n, a, c),
                })
        }
        if live {
            page = page.push(self.repetition(a, c));
        }
        if live
            && self.current().response == Some(i)
            && let Some(direction) = self.current().followups.direction.as_deref()
        {
            let preview: String = direction
                .split_whitespace()
                .take(12)
                .map(|word| word.chars().take(80).collect::<String>())
                .collect::<Vec<_>>()
                .join(" ");
            page = page.push(
                row![
                    glyph("push", c.gold, 14.),
                    small("Kabul bekleniyor", c.gold),
                    crate::fit::raw(preview)
                        .size(13.)
                        .color(c.muted)
                        .width(Fill),
                ]
                .spacing(6)
                .align_y(Center),
            );
        }
        if open && folds && p.detail >= Detail::High {
            let model = if a.model.is_empty() {
                "model bildirilmedi"
            } else {
                &a.model
            };
            // The worker's turn id also advances for configuration and history.
            // Only another answer to the same input is a retry.
            let label = if a.past() {
                a.connection.label().to_owned()
            } else if a.id == a.input {
                format!("{} · {model}", a.connection.label())
            } else {
                format!("{} · {model} · Yeniden denendi", a.connection.label())
            };
            page = page.push(small(label, c.muted))
        }
        page
    }
    /// An answer that has no steps: from the archive, or replayed.
    fn texts<'a>(
        &'a self,
        mut page: Column<'a, Msg>,
        i: usize,
        d: &'a Doc,
        c: Ink,
    ) -> Column<'a, Msg> {
        if let Some(body) = &d.selection {
            return page.push(self.source(i, body));
        }
        let t = self.current();
        let aside = t.aside(i);
        page = page.push(t.concludes(i).then(|| line(c)));
        for n in 0..d.pieces.len() {
            page = page.push(match aside {
                true => self.remark(i, d, n, c),
                false => self.prose(i, d, n, c),
            })
        }
        page
    }
    /// Words said along the way, once the answer they led to is there. They stay as
    /// large, so nothing moves when a turn ends.
    fn remark<'a>(&'a self, i: usize, d: &'a Doc, n: usize, c: Ink) -> El<'a> {
        let words = self.prose(i, d, n, c.quiet());
        container(words).width(Fill).style(quieter(c)).into()
    }
    fn source<'a>(&'a self, i: usize, body: &'a text_editor::Content) -> El<'a> {
        text_editor(body)
            .size(self.prefs.font as f32 - 1.)
            .font(mono())
            .height(Shrink)
            .on_action(move |a| Msg::SelectEdit(i, a))
            .into()
    }
    pub(super) fn prose<'a>(&'a self, i: usize, d: &'a Doc, n: usize, c: Ink) -> El<'a> {
        let t = self.current();
        let mut page = Page::new(
            c,
            self.prefs.font as f32,
            self.chat_width(),
            Place::Chat(i),
            d,
        );
        page.wrap = t.wrap;
        page.copied = match self.copied {
            Some((Copied::Code(tab, at, j), _)) if (tab, at) == (t.id, i) => Some(j),
            _ => None,
        };
        page.begin(first_block(n))
            .leading(self.prefs.leading())
            .seek(self.sought(i, n))
            .marked(&self.marking, (d.key, n))
            .view(d.pieces[n].items(&d.raw))
    }
    fn piece<'a>(&'a self, i: usize, d: &'a Doc, n: usize, a: &'a Attempt, c: Ink) -> El<'a> {
        let piece = &d.pieces[n];
        // Only the end of the turn tells which words were the answer.
        let note = a.end.is_some() && Some(n) != d.final_part();
        match piece.kind {
            Kind::Answer => match &d.selection {
                Some(body) => self.source(i, body),
                None if note => self.remark(i, d, n, c),
                None => self.prose(i, d, n, c),
            },
            // It is a word of Huddlemux, and is in its language.
            Kind::Remark if needed(&piece.text) => small(piece.text.as_str(), c.muted),
            Kind::Remark if a.connection.provider() == Provider::Claude => self.aside(i, d, n, c),
            Kind::Remark if note => self.remark(i, d, n, c),
            Kind::Remark => self.prose(i, d, n, c),
            Kind::Thought => self.aside(i, d, n, c),
            Kind::Word => {
                let tone = c.provider(a.connection.provider());
                let marks = self.sought(i, n).map(|s| s.marks(&piece.text));
                let marks = marks.unwrap_or_default();
                let words = tint::words(&piece.text, self.prefs.font as f32, tone, &marks, c);
                let images = crate::pictures::line(&piece.pictures, c);
                container(bubble(
                    column![
                        small("Canlı talimat · sağlayıcı kabul etti", c.muted),
                        images,
                        words
                    ]
                    .spacing(5),
                    self.chat_width(),
                    c,
                ))
                .align_right(Fill)
                .into()
            }
            Kind::Reply => {
                let marks = self.sought(i, n).map(|s| s.marks(&piece.text));
                let marks = marks.unwrap_or_default();
                let part = |at: Range<usize>, size: f32| {
                    let marks = within(&marks, at.clone());
                    tint::words(&piece.text[at], size, c.muted, &marks, c)
                };
                let font = self.prefs.font as f32;
                let asked = part(0..piece.start - 1, (font - 2.).max(12.));
                let said = part(piece.start..piece.text.len(), font);
                let words = column![container(asked).style(quieter(c)), said].spacing(3);
                container(bubble(words, self.chat_width(), c))
                    .align_right(Fill)
                    .into()
            }
            Kind::Proposal => self.proposal(i, d, n, c),
            Kind::Plan => self.plan(a, c),
            Kind::Agents => self.agent_list(a, c),
        }
    }
    /// Text beside the answer: smaller and quieter, with a bar at its left.
    fn aside<'a>(&'a self, i: usize, d: &'a Doc, n: usize, c: Ink) -> El<'a> {
        let size = (self.prefs.font as f32 - 1.).max(12.);
        let room = self.chat_width() - 18.;
        let words = Page::new(c.quiet(), size, room, Place::Chat(i), d)
            .leading(self.prefs.leading())
            .begin(first_block(n))
            .seek(self.sought(i, n))
            .marked(&self.marking, (d.key, n))
            .view(d.pieces[n].items(&d.raw));
        // Fixed width: only then the row makes it as tall as the text.
        let bar = container(space())
            .width(2)
            .height(Fill)
            .style(move |_| surface(c.edge, Color::TRANSPARENT, 1.));
        row![bar, container(words).style(quieter(c))]
            .spacing(14)
            .height(Shrink)
            .into()
    }
    /// A question. A long one is shown in part.
    pub fn question<'a>(&'a self, i: usize, d: &'a Doc, c: Ink) -> El<'a> {
        let font = self.prefs.font as f32;
        let head = fold::head(&d.raw).filter(|_| !d.open);
        let long = head.is_some() || d.open;
        let words: El = if let Some(body) = &d.selection {
            text_editor(body)
                .size(font)
                .height(Shrink)
                .on_action(move |a| Msg::SelectEdit(i, a))
                .into()
        } else {
            let tone = c.provider(self.current().chat.connection.provider());
            let shown = head.unwrap_or(&d.raw);
            let marks = self.sought(i, 0).map(|s| s.marks(&d.raw));
            let marks = within(&marks.unwrap_or_default(), 0..shown.len());
            tint::words(shown, font, tone, &marks, c)
        };
        // Its text is folded away with the rest of the message.
        let along = crate::along::talk::along(&d.raw).filter(|_| !d.open);
        let along = along.map(|words| {
            let line = row![glyph("chat", c.muted, 13.), small(words, c.muted)];
            container(line.spacing(6).align_y(Center)).padding(Padding::ZERO.top(8))
        });
        let more = (long && d.selection.is_none()).then(|| {
            let (sign, words) = if d.open {
                ("less", "Kısalt")
            } else {
                ("down", "Tamamını göster")
            };
            let words = row![
                text(words).size(13).color(c.muted),
                glyph(sign, c.muted, 13.)
            ]
            .spacing(6)
            .align_y(Center);
            container(pressed(words, 4., Msg::Unfold(i))).padding(Padding::ZERO.top(8))
        });
        let actions = row![
            tool("copy", "Mesajı kopyala", Msg::Copy(i), c),
            self.dots(i, "Mesaj seçenekleri", c)
        ];
        // The actions appear left of the bubble while the pointer is on it.
        let line = row![
            space().width(74),
            bubble(column![words, along, more], self.chat_width(), c)
        ];
        let line = self.uncovered(i, line, container(actions).center_y(Fill));
        match crate::pictures::band(i, d, self.chat_width() * 0.78, c) {
            Some(pictures) => column![pictures, line].align_x(iced::Alignment::End).into(),
            None => line,
        }
    }
}
