//! What the user picks and writes on the card of a request before it is sent.
use super::{
    Want,
    own::{self, OWN},
    question::SECRET,
    standing::{OPEN, front},
};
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
        text_editor::{self, Content},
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
    /// The answer in own words counts, and its field takes the keyboard.
    Own,
    /// Something was done in that field.
    Write(text_editor::Action),
    /// What stands in the message box is the answer.
    Box,
    /// The next choice, or the one before it.
    Step(bool),
    /// The choice on which the arrows stand, of a question that takes several.
    Mark,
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
    /// The user explicitly opened this request above the draft.
    pub(crate) reviewing: bool,
    /// Turn and number of its request.
    of: Option<(u64, u64)>,
    /// Since when it can be seen. None while something covers it.
    seen: Option<Instant>,
    /// The question in view.
    pub(super) at: usize,
    pub(super) rows: Vec<Row>,
    /// What is written in the message box now is for the question in view. Otherwise
    /// there is a message in it that was begun before.
    pub(super) typed: bool,
    pub(super) note: Option<String>,
    /// The field for the own answer to each question.
    pub(super) fields: Vec<Content>,
    /// The question in view has a field that waits for the keyboard.
    pub(super) seat: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Row {
    /// Numbers of the choices, in their order.
    pub picked: Vec<usize>,
    pub own: String,
    /// The own answer was chosen, maybe before anything is written there.
    pub mine: bool,
    /// The row on which the arrows stand when several can be picked.
    pub mark: Option<usize>,
}
impl Row {
    /// Whether the own words are part of the answer. Of a question with one
    /// answer the last thing the user did counts.
    pub fn owns(&self, q: &Question) -> bool {
        !self.own.trim().is_empty() && (q.many || self.picked.is_empty())
    }
    /// The same for its sign on the card.
    pub fn chosen(&self, q: &Question) -> bool {
        self.owns(q) || self.mine && (q.many || self.picked.is_empty())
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
    fn answers(&self, ask: &Ask) -> Vec<Vec<String>> {
        let rows = ask.questions.iter().zip(&self.rows);
        rows.map(|(q, row)| row.words(q)).collect()
    }
    /// It is about questions that nobody in the program waits for.
    pub(super) fn is_open(&self) -> bool {
        self.of.is_some_and(|(_, key)| key == OPEN)
    }
    /// What was written and never sent. A secret is kept nowhere.
    fn unsent(&self) -> String {
        let words = self.rows.iter().zip(&self.fields);
        let words = words.map(|(row, field)| match field.is_empty() {
            true => "",
            false => row.own.trim(),
        });
        let words = words.filter(|words| !words.is_empty());
        words.collect::<Vec<_>>().join("\n\n")
    }
    /// The card as if it had been in view for a while.
    #[cfg(any(test, feature = "visual-test"))]
    pub(crate) fn rest(&mut self) {
        self.seen = Instant::now().checked_sub(GUARD)
    }
}

/// The answer can be read while it is written.
fn open(q: &Question) -> bool {
    !q.secret
}
/// It is typed into a field that shows nothing of it.
fn secret(q: &Question) -> bool {
    q.free && q.secret
}
impl Tab {
    /// What the assistant of this chat waits for. A card about something the user
    /// asked for himself is in front of him anyway.
    pub(crate) fn wants(&self) -> Option<Want> {
        self.front().map(|r| Want::of(&r.ask))
    }
    /// What is written in the message box is an answer to the assistant, not a message.
    pub(crate) fn answering(&self) -> bool {
        self.reply.typed && self.question().is_some_and(|(_, q)| open(q))
    }
    /// The question in view.
    pub(super) fn question(&self) -> Option<(Key, &Question)> {
        let r = self.front()?;
        let q = r.ask.questions.get(self.reply.at)?;
        Some(((self.id, r.turn, r.key), q))
    }
    /// Keeps the card in step with the request in front and with the message box.
    /// `shown`: nothing covers it.
    pub(crate) fn follow_card(&mut self, shown: bool) {
        let free = self.approval.is_none() && !self.loading && !self.cancelled;
        let first = front(&self.pending, &self.standing, self.turn, free);
        let of = first.map(|r| (r.turn, r.key));
        let mut empty = self.draft.is_empty();
        if self.reply.of != of {
            let count = first.map_or(0, |r| r.ask.questions.len());
            let old = std::mem::replace(
                &mut self.reply,
                Reply {
                    of,
                    rows: vec![Row::default(); count],
                    fields: vec![Content::new(); count],
                    typed: empty,
                    ..Default::default()
                },
            );
            // The question was taken back, or its turn is over. Nothing written gets lost, and
            // it is no answer to the next question either.
            let words = old.unsent();
            if !words.is_empty() {
                self.draft = own::written(&crate::follow::before(&words, &self.draft.text()));
                (empty, self.reply.typed) = (false, false)
            }
        }
        let reply = &mut self.reply;
        if !shown || of.is_none() {
            reply.seen = None;
            return;
        }
        reply.typed |= empty;
        let q = first.and_then(|r| r.ask.questions.get(reply.at));
        // It came into view, or a menu over it has closed. Without choices only its field
        // is of use, but it does not take the keyboard from a message that is being written.
        let field = q.is_some_and(|q| secret(q) || empty && q.options.is_empty());
        reply.seat |= reply.seen.is_none() && field;
        reply.seen.get_or_insert_with(Instant::now);
    }
    /// Shows another question.
    fn turn_to(&mut self, next: usize) {
        let Some(q) = self.front().and_then(|r| r.ask.questions.get(next)) else {
            return;
        };
        let seat = secret(q) || q.options.is_empty();
        if next != self.reply.at {
            (self.reply.at, self.reply.seat) = (next, seat);
            // What stands in the box was written for something else.
            self.reply.typed = self.draft.is_empty()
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
        match seat && self.asked().is_some_and(|(_, q)| open(q)) {
            true => crate::layer::take(OWN),
            false => Task::none(),
        }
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
        let t = self.current();
        let typed = t.reply.typed && !t.draft.is_empty();
        self.asked().filter(|(_, q)| typed && open(q))
    }
    /// Sending from an empty box means what was chosen on the card.
    pub(crate) fn answer_card(&mut self) -> Task<Msg> {
        match self.asked().map(|(key, _)| key).filter(|_| self.settled()) {
            Some(key) => self.permit_act(key, Act::Go),
            None => Task::none(),
        }
    }
    /// Whether the question in view has an answer, so that Enter may go on.
    pub(crate) fn settled(&self) -> bool {
        let t = self.current();
        let row = t.reply.rows.get(t.reply.at);
        let words = t.question().zip(row).map(|((_, q), row)| row.words(q));
        words.is_some_and(|words| !words.is_empty())
    }
    /// The choice that a digit stands for while the message box is empty. The one after
    /// the last choice stands for the own answer.
    pub(crate) fn digit(&self, typed: &str) -> Option<Msg> {
        let (key, q) = self.asked()?;
        let n: usize = typed.parse().ok()?;
        let count = q.options.len();
        let act = match n {
            _ if !self.current().draft.is_empty() || count == 0 => return None,
            n if (1..=count.min(9)).contains(&n) => Act::Pick(n - 1),
            n if n == count + 1 && n <= 9 && open(q) => Act::Own,
            _ => return None,
        };
        Some(Msg::Permit(key, act))
    }
    /// What Escape does to the card in front. None without one.
    pub(crate) fn leave_card(&mut self) -> Option<Task<Msg>> {
        let t = self.current();
        let r = t.front()?;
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
        let Some(r) = t.front() else {
            return Task::none();
        };
        let last = t.reply.last(&r.ask);
        let q = r.ask.questions.get(t.reply.at).cloned();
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
            Act::Secret(text) if text.len() <= Ask::WORDS => {
                let row = &mut t.reply.rows[t.reply.at];
                row.own = text;
                if q.is_some_and(|q| !q.many) {
                    row.picked.clear()
                }
            }
            Act::Secret(_) => {}
            Act::Turn(next) => {
                t.turn_to(next);
                return focus();
            }
            Act::Go if !last => {
                let next = t.reply.at + 1;
                return self.permit_act(key, Act::Turn(next));
            }
            Act::Go => return self.send_answers(key),
            Act::Pick(_) | Act::Own | Act::Write(_) | Act::Box | Act::Step(_) | Act::Mark => {
                return q.map_or_else(Task::none, |q| self.choose(key, &q, act));
            }
        }
        Task::none()
    }
    fn send_answers(&mut self, key: Key) -> Task<Msg> {
        let (id, turn, number) = key;
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(r) = t.front() else {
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
        let rows = t.reply.answers(&r.ask);
        let mut all = r.ask.questions.iter().zip(&t.reply.rows);
        if all.any(|(q, row)| !q.free && row.owns(q)) {
            let words = r.ask.told(&rows, true);
            return self.answer_beside(key, words);
        }
        // What does not fit would arrive as a no, and nobody would know.
        let Answer::Choices(rows) = r.ask.settle(Answer::Choices(rows)) else {
            return self.toast(Toast::error("Bu yanıt gönderilemiyor. Yeniden seç."));
        };
        let task = self.respond(id, turn, number, Answer::Choices(rows));
        self.card_leaves(key);
        Task::batch([task, focus()])
    }
    /// The form takes nothing but its own choices, so it is closed and the words go out as
    /// a message.
    fn answer_beside(&mut self, key: Key, words: String) -> Task<Msg> {
        let (id, turn, number) = key;
        if self.current().id != id {
            return Task::none();
        }
        let task = self.respond(id, turn, number, Answer::Deny);
        if !self.card_leaves(key) {
            return task;
        }
        let (sent, said) = self.say(words.clone());
        if !sent {
            self.tab().keep_said(&words)
        }
        Task::batch([task, said, focus()])
    }
    /// What was answered is not left in the box when the card goes. False: it is still there.
    fn card_leaves(&mut self, (id, turn, number): Key) -> bool {
        let there = |t: &Tab| t.front().is_some_and(|r| is(r, turn, number));
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        let gone = !there(t);
        if gone {
            t.reply = Reply::default()
        }
        gone
    }
}
fn is(r: &Request, turn: u64, number: u64) -> bool {
    (r.turn, r.key) == (turn, number)
}

#[cfg(test)]
mod tests;
