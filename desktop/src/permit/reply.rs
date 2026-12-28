//! What the user picks and writes on the card of a request before it is sent. An
//! answer in own words is written in the message box below the card.
use super::{Want, question::SECRET};
use crate::{
    app::{App, Msg, Tab, focus},
    composer::spoken,
    toast::Toast,
    worker::Request,
};
use huddlemux_core::stream::{Answer, Ask, Question};
use iced::{
    Task,
    widget::{
        operation,
        text_editor::{Action, Content, Motion},
    },
};
use std::time::{Duration, Instant};

/// A card takes no answer in its first moment: the click or the key was meant for
/// what had been in that place before.
pub(super) const GUARD: Duration = Duration::from_millis(700);
/// The line for words beside a no.
pub(super) const NOTE: &str = "refusal-note";

/// A request: its chat, its turn and its own number.
pub type Key = (u64, u64, u64);

#[derive(Clone, Debug)]
pub enum Act {
    /// Yes, yes for the session, or no.
    Give(Answer),
    /// Opens the line for words beside a no, changes it, or closes it.
    Note(Option<String>),
    /// Takes a choice, or gives it back.
    Pick(usize),
    /// The answer in own words counts.
    Own,
    /// An answer that must not be readable on the screen.
    Secret(String),
    /// Shows another question.
    Turn(usize),
    /// The next question, or all answers after the last one.
    Go,
}

/// The card in front, as far as the user has got with it.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    /// Turn and number of its request.
    of: Option<(u64, u64)>,
    /// Since when it can be seen. None while something covers it.
    seen: Option<Instant>,
    /// The question in view.
    pub(super) at: usize,
    pub(super) rows: Vec<Row>,
    /// The message box holds the answer to the question in view. Otherwise there
    /// is a message in it that was begun before.
    pub(super) typed: bool,
    pub(super) note: Option<String>,
    /// The question in view has a field of its own that waits for the keyboard.
    seat: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Row {
    /// Numbers of the choices, in their order.
    pub picked: Vec<usize>,
    pub own: String,
}
impl Row {
    /// Whether the own words are part of the answer. Of a question with one
    /// answer the last thing the user did counts.
    pub fn owns(&self, q: &Question) -> bool {
        q.free && !self.own.trim().is_empty() && (q.many || self.picked.is_empty())
    }
    /// The answer as the core takes it: labels, and at most one own text.
    pub fn words(&self, q: &Question) -> Vec<String> {
        let labels = self.picked.iter().filter_map(|&i| q.options.get(i));
        let mut words: Vec<_> = labels.map(|o| o.label.clone()).collect();
        let own = spoken(self.own.trim().to_owned());
        if self.owns(q) && !words.contains(&own) {
            words.push(own)
        }
        words
    }
}
impl Reply {
    /// Whether the card has been in view long enough to be answered.
    pub(super) fn ready(&self) -> bool {
        self.seen.is_some_and(|at| at.elapsed() >= GUARD)
    }
    /// How many questions have an answer.
    pub(super) fn answered(&self, ask: &Ask) -> usize {
        let rows = ask.questions.iter().zip(&self.rows);
        rows.filter(|(q, row)| !row.words(q).is_empty()).count()
    }
    /// Nothing is left to do but to send the answers.
    pub(crate) fn last(&self, ask: &Ask) -> bool {
        let count = ask.questions.len();
        self.at + 1 >= count || self.answered(ask) == count
    }
    /// Something is chosen or written, so Escape keeps the card.
    pub(super) fn begun(&self) -> bool {
        let empty = |row: &Row| row.picked.is_empty() && row.own.trim().is_empty();
        !self.rows.iter().all(empty)
    }
    fn answers(&self, ask: &Ask) -> Answer {
        let rows = ask.questions.iter().zip(&self.rows);
        Answer::Choices(rows.map(|(q, row)| row.words(q)).collect())
    }
    /// The card as if it had been in view for a while.
    #[cfg(any(test, feature = "visual-test"))]
    pub(crate) fn rest(&mut self) {
        self.seen = Instant::now().checked_sub(GUARD)
    }
}

/// The question can be answered in the message box.
fn open(q: &Question) -> bool {
    q.free && !q.secret
}
/// The answer is typed on the card.
fn secret(q: &Question) -> bool {
    q.free && q.secret
}
impl Tab {
    /// What the assistant of this chat waits for. A card about something the user
    /// asked for himself is in front of him anyway.
    pub(crate) fn wants(&self) -> Option<Want> {
        self.pending.first().map(|r| Want::of(&r.ask))
    }
    /// The message box holds an answer to the assistant, not a message.
    pub(crate) fn answering(&self) -> bool {
        self.reply.typed && self.question().is_some_and(|(_, q)| open(q))
    }
    /// The question in view.
    pub(super) fn question(&self) -> Option<(Key, &Question)> {
        let r = self.pending.first()?;
        let q = r.ask.questions.get(self.reply.at)?;
        Some(((self.id, r.turn, r.key), q))
    }
    /// Keeps the card in step with the request in front and with the message box.
    /// `shown`: nothing covers it. `command`: the box holds a command.
    pub(crate) fn follow_card(&mut self, shown: bool, command: bool) {
        let first = self.pending.first();
        let of = first.map(|r| (r.turn, r.key));
        let empty = self.draft.is_empty();
        if self.reply.of != of {
            let count = first.map_or(0, |r| r.ask.questions.len());
            self.reply = Reply {
                of,
                rows: vec![Row::default(); count],
                typed: empty,
                ..Default::default()
            }
        }
        let reply = &mut self.reply;
        if !shown || of.is_none() {
            reply.seen = None;
            return;
        }
        let q = first.and_then(|r| r.ask.questions.get(reply.at));
        // It came into view, or a menu over it has closed.
        reply.seat |= reply.seen.is_none() && q.is_some_and(secret);
        reply.seen.get_or_insert_with(Instant::now);
        let Some(q) = q.filter(|q| open(q)) else {
            return;
        };
        let row = &mut reply.rows[reply.at];
        reply.typed |= empty && row.own.is_empty();
        if reply.typed && !command {
            let text = self.draft.text().trim_end().to_owned();
            // A single "/" is on its way to become a command.
            if row.own != text && text != "/" {
                if !q.many && !text.is_empty() {
                    row.picked.clear()
                }
                row.own = text
            }
        }
    }
    /// Shows another question. The message box goes along with it.
    fn turn_to(&mut self, next: usize) {
        let Some(r) = self.pending.first() else {
            return;
        };
        let asked = &r.ask.questions;
        let (Some(q), true) = (asked.get(next), next != self.reply.at) else {
            return;
        };
        if self.reply.typed && asked.get(self.reply.at).is_some_and(open) {
            self.draft = Content::new()
        }
        self.reply.at = next;
        self.reply.seat = secret(q);
        self.reply.typed = self.draft.is_empty();
        if self.reply.typed && open(q) {
            let mut draft = Content::with_text(&self.reply.rows[next].own);
            draft.perform(Action::Move(Motion::DocumentEnd));
            self.draft = draft
        }
    }
}
impl App {
    /// The question that Enter and the digits in the message box answer: nothing
    /// covers it, and no message is being written.
    pub(crate) fn asked(&self) -> Option<(Key, &Question)> {
        let t = self.current();
        let free = self.page == crate::app::Page::Chat && self.menu.is_none();
        t.question().filter(|_| free && t.approval.is_none())
    }
    /// A secret answer is typed on its card. The message box is empty and keeps out of
    /// the way, so that nothing of it is written there by mistake.
    pub(crate) fn hidden_answer(&self) -> Option<Key> {
        let (key, q) = self.asked()?;
        (secret(q) && self.current().draft.is_empty()).then_some(key)
    }
    /// Gives the keyboard to the field on the card when it has just come into view.
    pub(crate) fn seat(&mut self) -> Task<Msg> {
        let seat = std::mem::take(&mut self.tab().reply.seat);
        if seat && self.hidden_answer().is_some() {
            return crate::layer::take(SECRET);
        }
        Task::none()
    }
    /// Letters typed while nothing has the keyboard belong to it as well.
    pub(crate) fn add_secret(&mut self, typed: &str) -> Option<Task<Msg>> {
        let key = self.hidden_answer()?;
        let reply = &mut self.tab().reply;
        reply.seat = true;
        let own = reply.rows[reply.at].own.clone() + typed;
        Some(self.permit_act(key, Act::Secret(own)))
    }
    /// The question whose answer stands in the message box.
    pub(crate) fn boxed(&self) -> Option<(Key, &Question)> {
        let typed = self.current().reply.typed;
        self.asked().filter(|(_, q)| typed && open(q))
    }
    /// Whether the question in view has an answer, so that Enter may go on.
    pub(crate) fn settled(&self) -> bool {
        let t = self.current();
        let row = t.reply.rows.get(t.reply.at);
        let words = t.question().zip(row).map(|((_, q), row)| row.words(q));
        words.is_some_and(|words| !words.is_empty())
    }
    /// The choice that a digit stands for while the message box is empty.
    pub(crate) fn digit(&self, typed: &str) -> Option<Msg> {
        let (key, q) = self.asked()?;
        let n: usize = typed.parse().ok()?;
        let fits = (1..=q.options.len().min(9)).contains(&n) && self.current().draft.is_empty();
        fits.then_some(Msg::Permit(key, Act::Pick(n - 1)))
    }
    /// What Escape does to the card in front. None without one.
    pub(crate) fn leave_card(&mut self) -> Option<Task<Msg>> {
        let t = self.current();
        let r = t.pending.first()?;
        let key = (t.id, r.turn, r.key);
        Some(if t.reply.note.is_some() {
            Task::batch([self.permit_act(key, Act::Note(None)), focus()])
        } else if t.reply.begun() || self.mild {
            Task::none()
        } else {
            self.permit_act(key, Act::Give(Answer::Deny))
        })
    }
    pub(crate) fn permit_act(&mut self, key: Key, act: Act) -> Task<Msg> {
        let (id, turn, number) = key;
        let mine = |t: &&mut Tab| t.id == id && t.reply.of == Some((turn, number));
        let Some(t) = self.tabs.iter_mut().find(mine) else {
            return Task::none();
        };
        let Some(r) = t.pending.first() else {
            return Task::none();
        };
        let q = r.ask.questions.get(t.reply.at);
        match act {
            Act::Give(answer) if t.reply.ready() => return self.respond(id, turn, number, answer),
            Act::Give(_) => {}
            Act::Note(note) => {
                let opened = t.reply.note.is_none() && note.is_some();
                t.reply.note = note;
                if opened {
                    return operation::focus(NOTE);
                }
            }
            Act::Pick(i) => {
                let Some(q) = q.filter(|q| i < q.options.len()) else {
                    return Task::none();
                };
                let (many, secret) = (q.many, q.secret);
                let row = &mut t.reply.rows[t.reply.at];
                let had = row.picked.iter().position(|&p| p == i);
                match had {
                    Some(at) => drop(row.picked.remove(at)),
                    None if many => {
                        row.picked.push(i);
                        row.picked.sort_unstable()
                    }
                    None => row.picked = vec![i],
                }
                if !secret {
                    return focus();
                }
            }
            Act::Own => {
                let single = q.is_some_and(|q| !q.many);
                let row = &mut t.reply.rows[t.reply.at];
                if single {
                    row.picked.clear()
                }
                // From here on the message in the box is the answer.
                if t.draft.is_empty() {
                    t.draft = Content::with_text(&row.own);
                    t.draft.perform(Action::Move(Motion::DocumentEnd))
                }
                t.reply.typed = true;
                return focus();
            }
            Act::Secret(text) if text.len() <= Ask::WORDS => {
                let single = q.is_some_and(|q| !q.many);
                let row = &mut t.reply.rows[t.reply.at];
                row.own = text;
                if single {
                    row.picked.clear()
                }
            }
            Act::Secret(_) => {}
            Act::Turn(next) => {
                t.turn_to(next);
                return focus();
            }
            Act::Go if !t.reply.last(&r.ask) => {
                let next = t.reply.at + 1;
                return self.permit_act(key, Act::Turn(next));
            }
            Act::Go => return self.send_answers(key),
        }
        Task::none()
    }
    fn send_answers(&mut self, key: Key) -> Task<Msg> {
        let (id, turn, number) = key;
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(r) = t.pending.first() else {
            return Task::none();
        };
        if !t.reply.ready() || t.reply.answered(&r.ask) == 0 {
            return Task::none();
        }
        if t.reply.rows.iter().any(|row| row.own.len() > Ask::WORDS) {
            return self.toast(Toast::error(
                "Kendi yanıtın 4 KiB sınırını aşıyor. Kısaltıp yeniden dene.",
            ));
        }
        // What does not fit would arrive as a no, and nobody would know.
        let Answer::Choices(rows) = r.ask.settle(t.reply.answers(&r.ask)) else {
            return self.toast(Toast::error("Bu yanıt gönderilemiyor. Yeniden seç."));
        };
        let used = t.reply.typed
            && t.question().is_some_and(|(_, q)| open(q))
            && t.question()
                .is_some_and(|(_, q)| t.reply.rows[t.reply.at].owns(q));
        let task = self.respond(id, turn, number, Answer::Choices(rows));
        let gone = |t: &&mut Tab| t.id == id && !t.pending.iter().any(|r| is(r, turn, number));
        if used && let Some(t) = self.tabs.iter_mut().find(gone) {
            t.draft = Content::new()
        }
        Task::batch([task, focus()])
    }
}
fn is(r: &Request, turn: u64, number: u64) -> bool {
    (r.turn, r.key) == (turn, number)
}

#[cfg(test)]
mod tests;
