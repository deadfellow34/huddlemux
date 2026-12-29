//! An answer that broke off: the assistant goes on where it stood, after a press that sends
//! those words into the same chat. Sending the first message again would do the work twice.
use crate::{
    app::{App, Msg, Tab},
    turn::Attempt,
    worker::Command,
};
use huddlemux_core::failure::Kind;
use iced::Task;

/// The button, and the one that begins from the start instead.
pub(crate) const TITLE: &str = "Devam et";
pub(crate) const ANEW: &str = "Baştan dene";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// The turn with this number, in the chat with that one, goes on.
    GoOn(u64, u64),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Msg::Broken(act)
    }
}
/// What is sent then.
pub(crate) fn words() -> &'static str {
    crate::lang::pick(TITLE, "Continue")
}
/// The end came from outside, not from what was asked for.
fn from_outside(kind: Kind) -> bool {
    use Kind::*;
    match kind {
        Silent | Timeout | Closed | Garbled | Busy | Offline | Interrupted | Unknown => true,
        // These can go on as well, once the reason is gone.
        Login | Limit | Quota | Cancelled => true,
        Model | Missing | Length | Refused => false,
    }
}
impl Tab {
    /// The last turn broke off when something was done already, so it can go on.
    pub(crate) fn may_go_on(&self, id: u64) -> bool {
        let Some(d) = self.docs.last() else {
            return false;
        };
        let broke = |a: &Attempt| {
            let ended = a.id == id && a.end.is_some() && a.remaining() == 0;
            let outside = a.failure.as_ref().is_some_and(|f| from_outside(f.kind));
            ended && outside && a.refusal.is_none() && (d.answered() || !a.steps.is_empty())
        };
        d.attempt.as_deref().is_some_and(broke)
            && !self.busy
            && !self.loading
            && self.making.is_none()
            && !self.waiting()
            && !self.runs_there()
            && self.transfer.is_none()
    }
}
impl App {
    pub(crate) fn broken(&mut self, act: Act) -> Task<Msg> {
        let Act::GoOn(tab, id) = act;
        if self.current().id != tab {
            return Task::none();
        }
        self.go_on_broken(id)
    }
    /// What is written in the box stays there.
    pub(crate) fn go_on_broken(&mut self, id: u64) -> Task<Msg> {
        if !self.current().may_go_on(id) {
            return Task::none();
        }
        let draft = std::mem::take(&mut self.tab().draft);
        let task = self.dispatch(Command::Send(words().into()), None);
        self.tab().draft = draft;
        task
    }
}

#[cfg(test)]
mod tests;
