//! Words that go straight to the assistant: into the answer that runs, otherwise as the next
//! message. Neither what stands in the box nor what waits in the queue comes in between.
use crate::{
    app::{App, Msg, Tab},
    composer::later::Later,
    follow::{Action, before},
    worker::Command,
};
use iced::{
    Task,
    widget::text_editor::{self, Content, Motion},
};

const UNSENT: &str = "Yanıtın iletilemedi. Yazdıkların kutuda.";

/// What stood in a chat before the words went out.
struct Before {
    turn: u64,
    rows: usize,
    directs: bool,
    asks: bool,
}
impl Before {
    fn of(t: &Tab) -> Self {
        let f = &t.followups;
        Self {
            turn: t.turn,
            rows: f.queue.rows().len(),
            directs: f.direction.is_some(),
            asks: f.pending.is_some(),
        }
    }
    /// Something has taken the words over since.
    fn heard(&self, t: &Tab) -> bool {
        let f = &t.followups;
        t.turn != self.turn
            || f.queue.rows().len() > self.rows
            || f.direction.is_some() && !self.directs
            || f.pending.is_some() && !self.asks
            || f.later.is_some()
    }
}
impl Tab {
    /// Into the answer of this computer. One that has not read the last words yet, or takes
    /// none, gets these before anything else that waits.
    fn say_in(&mut self, words: String) {
        if self.steers() {
            return self.direct(words, None);
        }
        let takes = self.accepts_directions();
        if let Err(why) = self.followups.admit(words.into(), self.turn) {
            self.error = why;
            return;
        }
        let f = &mut self.followups;
        let Some(id) = f.queue.rows().last().map(|row| row.id) else {
            return;
        };
        if takes {
            f.request_steer(id)
        }
        while f.queue.rows().first().is_some_and(|row| row.id != id) {
            f.queue.earlier(id)
        }
    }
    /// The words of an answer that did not get out stand above what was begun in the box.
    pub(crate) fn keep_said(&mut self, words: &str) {
        self.draft = Content::with_text(&before(words, &self.draft.text()));
        let end = text_editor::Action::Move(Motion::DocumentEnd);
        self.draft.perform(end);
        if self.error.is_empty() {
            self.error = UNSENT.into()
        }
    }
}
impl App {
    /// Says it in the open chat. False: it did not get out, and the error tells why.
    pub(crate) fn say(&mut self, words: String) -> (bool, Task<Msg>) {
        let t = self.tab();
        if words.trim().is_empty() {
            return (false, Task::none());
        }
        // An answer from before still waits. Both go out together, in their order.
        let words = match t.followups.later.take() {
            Some(Later::Say(old)) => format!("{old}\n\n{words}"),
            other => {
                t.followups.later = other;
                words
            }
        };
        let was = Before::of(t);
        // What was begun in the box is for another message.
        let draft = std::mem::take(&mut t.draft);
        let along = std::mem::take(&mut t.along);
        let pictures = std::mem::take(&mut t.pictures);
        let task = match (t.busy, t.ssh.is_some()) {
            (true, true) => self.say_there(words),
            (true, false) => {
                t.say_in(words);
                Task::none()
            }
            (false, _) => self.say_next(words),
        };
        let t = self.tab();
        t.draft = draft;
        t.along = along;
        t.pictures = pictures;
        (was.heard(t), task)
    }
    /// Into the answer of another computer.
    fn say_there(&mut self, words: String) -> Task<Msg> {
        let t = self.tab();
        // It takes nothing just now, but will in a moment.
        if t.enters_soon() {
            t.followups.later = Some(Later::Say(words));
            return Task::none();
        }
        let action = match (t.steers(), t.accepts_directions()) {
            (true, _) => Action::Steer,
            (_, true) => Action::AddLive,
            _ => Action::Add,
        };
        t.draft = Content::with_text(&words);
        let task = self.ssh_follow(action);
        let f = &mut self.tab().followups;
        // The box keeps what stands in it when the host has them.
        f.beside |= matches!(f.pending, Some(Action::Add | Action::AddLive));
        task
    }
    fn say_next(&mut self, words: String) -> Task<Msg> {
        let turn = self.current().turn;
        let task = self.dispatch(Command::Send(words.clone().into()), None);
        let t = self.tab();
        // Another computer that is asked about Git takes it as soon as it has answered.
        if t.turn == turn && t.looks_at_git() {
            t.error.clear();
            t.followups.later = Some(Later::Say(words))
        }
        task
    }
}
