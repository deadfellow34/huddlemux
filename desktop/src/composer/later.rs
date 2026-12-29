//! A message that is sent while another computer is asked about Git. That computer takes
//! nothing else by then, so the message goes out as soon as the answer is here.
use super::Line;
use crate::{
    app::{App, Msg, Tab},
    ssh::Target,
    worker::Command,
};
use iced::Task;

const BEFORE: &str = "Önceki istek sürüyor. Bitince yeniden gönder, yazdıkların duruyor.";
const LOOKING: &str = "Git bilgisi okunuyor. Birazdan yeniden dene.";
const QUEUED: &str = "Önce sıradaki mesaj gidecek. Yazdıkların duruyor.";
const UNSENT: &str = "Mesajın gönderilmedi. Yazdıkların duruyor.";

/// What goes out then.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Later {
    /// What stands in the box by that time.
    Written,
    /// The message of the last turn, which has failed.
    Again,
    /// The words with which that turn goes on.
    GoOn,
    /// An answer from a card. It never stood in the box.
    Say(String),
}

impl Tab {
    /// A message was not taken because another computer is asked about Git.
    pub(crate) fn looks_at_git(&self) -> bool {
        self.error == LOOKING
    }
    /// The other computer still answers, or a choice for the message is on its way to it.
    fn holds(&self) -> bool {
        let choice = self.busy && self.response.is_none();
        let asks = self.ssh.as_ref().is_some_and(Target::asks);
        asks || choice || self.loading || self.followups.pending.is_some()
    }
    /// What waits does not go out any more. Words that stand nowhere else come into the box.
    /// False: nothing has waited.
    pub(crate) fn drop_later(&mut self) -> bool {
        let later = self.followups.later.take();
        if let Some(Later::Say(words)) = &later {
            self.keep_said(words)
        }
        later.is_some()
    }
    /// The choice for a message that waits was refused or stopped, so it stays in the box.
    pub(crate) fn keep_unsent(&mut self) {
        if self.drop_later() && self.error.is_empty() {
            self.error = UNSENT.into()
        }
    }
}
impl App {
    /// Lets a message wait for the answer, or says why it cannot.
    pub(crate) fn wait_for_git(&mut self, cmd: &Command, retry: Option<u64>) {
        let t = self.tab();
        let looks = t.ssh.as_ref().is_some_and(Target::only_looks);
        let later = match cmd {
            Command::Send(_) if retry.is_some() => Some(Later::Again),
            Command::Send(m) if m.text == t.written().text => Some(Later::Written),
            Command::Send(m) if m.text == crate::broken::words() => Some(Later::GoOn),
            _ => None,
        };
        t.drop_later();
        let f = &mut t.followups;
        let why = match later {
            _ if !looks => BEFORE,
            _ if f.ready && !f.queue.rows().is_empty() => QUEUED,
            None => LOOKING,
            Some(_) => "",
        };
        f.later = later.filter(|_| why.is_empty());
        t.error = why.into()
    }
    /// Sends what has waited, once, unless the user has turned to something else.
    pub(super) fn send_later(&mut self) -> Task<Msg> {
        let open = self.current().id;
        for t in self.tabs.iter_mut().filter(|t| t.id != open) {
            if t.drop_later() {
                t.error = UNSENT.into()
            }
        }
        let t = self.tab();
        if t.followups.later == Some(Later::Written) && t.written().text.trim().is_empty() {
            t.followups.later = None
        }
        if t.followups.later.is_none() || t.holds() {
            return Task::none();
        }
        let (later, turn) = (t.followups.later.take(), t.turn);
        t.error.clear();
        let task = match later {
            Some(Later::Again) => self.send_again(),
            Some(Later::GoOn) => {
                match self.current().docs.last().and_then(|d| d.attempt.as_ref()) {
                    Some(a) => self.go_on_broken(a.id),
                    None => Task::none(),
                }
            }
            Some(Later::Say(words)) => return self.say_later(words),
            _ => self.send_box(),
        };
        let t = self.tab();
        if t.turn == turn && t.error.is_empty() {
            t.error = UNSENT.into()
        }
        task
    }
    /// Words that nobody takes any more come into the box, so they are not lost.
    fn say_later(&mut self, words: String) -> Task<Msg> {
        let (sent, task) = self.say(words.clone());
        if !sent {
            self.tab().keep_said(&words)
        }
        task
    }
    fn send_box(&mut self) -> Task<Msg> {
        let t = self.current();
        // It may have become a command, which nobody has asked for by now.
        let message = self.judge(&t.draft.text()) == Line::Message;
        if message
            && t.pictures.is_empty()
            && !self.suite_check_secrets(crate::suite::SendRoute::Send)
        {
            self.send_written()
        } else {
            Task::none()
        }
    }
    fn send_again(&mut self) -> Task<Msg> {
        let t = self.current();
        let last = t.docs.last().and_then(|d| d.attempt.as_ref());
        match last.and_then(|a| t.retry(a.id)) {
            Some((input, message)) => self.dispatch(Command::Send(message), Some(input)),
            None => Task::none(),
        }
    }
}
