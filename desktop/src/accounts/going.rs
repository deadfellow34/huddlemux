//! A chat goes on with another account, because the user has pressed for it. Claude Code
//! opens the same session there. Codex begins a new one and gets the messages told, as when
//! the assistant is changed. In the window it stays the same chat either way.
use super::Act;
use crate::{
    app::{App, Msg, Tab, blocking, focus},
    toast::Toast,
    transfer::Aim,
    worker::Command,
};
use huddlemux_core::{
    accounts::{self, Account},
    chat::Chat,
    connection::Connection,
};
use iced::Task;
use std::{sync::mpsc, time::Duration};

/// So long the program of a chat has to end before its files are taken along.
const ENDS: Duration = Duration::from_secs(12);
pub(super) const GOES: &str = "Sohbet öbür hesaba geçiyor…";
/// What the new account is told when the turn was already under way.
const ON: &str = "Kaldığın yerden devam et.";

/// Waits until programs that were told to end are gone.
pub(super) fn wait(ends: Vec<mpsc::Receiver<()>>) {
    for end in ends {
        let _ = end.recv_timeout(ENDS);
    }
}
impl Tab {
    /// The program of the chat ends. The next message starts it anew.
    pub(super) fn let_go(&mut self) -> Option<mpsc::Receiver<()>> {
        let worker = self.worker.take()?;
        self.chat_measured();
        self.worker_idle_since = None;
        self.options_ready = false;
        Some(worker.close())
    }
    /// The chat has another account now, and nothing is known of its quota here.
    fn has_account(&mut self, chat: Chat) {
        self.chat = chat;
        self.limits.clear();
        (self.limits_known, self.due, self.log) = (false, None, None);
        self.outgrown = false
    }
}
impl App {
    /// `sends`: the turn that found the quota used up goes on there at once.
    pub(super) fn change_account(&mut self, id: u64, to: Account, sends: bool) -> Task<Msg> {
        self.menu = None;
        let t = self.current();
        if t.id != id {
            return Task::none();
        }
        if t.chat.account == to {
            return focus();
        }
        let provider = t.chat.connection.provider();
        if let Some(why) = self.accounts_of(t).refuses((provider, to)) {
            let why = why.to_owned();
            return self.toast(Toast::error(why));
        }
        if t.welcome() {
            return self.begins_with(to);
        }
        if let Some(why) = self.switch_blocker() {
            return self.toast(Toast::error(why));
        }
        // Nobody has written to this account since the change: the way back is the same.
        let told = t.chat.id.is_none() && t.continuation.is_some();
        if told || t.chat.connection == Connection::Codex && t.chat.id.is_some() {
            return self.retold_with(to);
        }
        if t.ssh.is_some() {
            return self.far_change(id, to, sends);
        }
        let t = self.tab();
        // Nothing may be sent or opened until it is over.
        t.loading = true;
        t.notice = GOES.into();
        let ends = t.let_go().into_iter().collect();
        let mut chat = t.chat.clone();
        blocking(
            move || {
                wait(ends);
                let whole = accounts::go_on(&mut chat, to)?;
                Ok(whole.then(|| Box::new(chat)))
            },
            move |done| Act::Moved(id, to, sends, done).into(),
        )
    }
    /// Nothing was said yet.
    fn begins_with(&mut self, to: Account) -> Task<Msg> {
        let t = self.tab();
        // It ends by itself, and holds nothing that the next one needs.
        drop(t.let_go());
        let mut chat = t.chat.clone();
        (chat.account, chat.quota) = (to, None);
        t.has_account(chat);
        t.notice.clear();
        Task::batch([self.keep_account(), focus()])
    }
    /// The other account cannot open the session, so it is told the messages. What is told
    /// stands over the box, and the user sends it.
    pub(super) fn retold_with(&mut self, to: Account) -> Task<Msg> {
        let aim = Aim {
            to: self.current().chat.connection,
            account: Some(to),
        };
        let task = self.continue_with(aim);
        Task::batch([task, self.keep_account()])
    }
    pub(super) fn account_moved(
        &mut self,
        id: u64,
        to: Account,
        sends: bool,
        done: Result<Option<Box<Chat>>, String>,
    ) -> Task<Msg> {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return Task::none();
        };
        let t = &mut self.tabs[i];
        t.loading = false;
        t.notice.clear();
        let open = std::mem::replace(&mut self.active, i);
        self.behind = i != open;
        let task = match done {
            Err(why) => self.toast(Toast::error(why)),
            // The hand-over opens the chat, so it needs the user in front of it.
            Ok(None) if self.behind => self.toast(Toast::error(
                "Sohbet öbür hesaba olduğu gibi geçemiyor. Sohbeti açıp yeniden dene.",
            )),
            Ok(None) => self.retold_with(to),
            Ok(Some(chat)) => {
                self.tab().has_account(*chat);
                let whose = self.account_name(self.current()).unwrap_or_default();
                let words = format!(
                    "Sohbet “{whose}” hesabıyla sürüyor. İlk yanıtta sohbetin tamamı bu hesabın kotasından okunur."
                );
                let told = self.toast(Toast::note(words));
                let sent = match sends {
                    true => self.goes_on_there(),
                    false => Task::none(),
                };
                Task::batch([told, sent, self.keep_account()])
            }
        };
        self.active = open;
        self.behind = false;
        task
    }
    /// The message that nobody answered goes out again. A turn that had begun is not begun a
    /// second time.
    fn goes_on_there(&mut self) -> Task<Msg> {
        let t = self.current();
        let last = t.docs.last();
        let begun = last.is_some_and(|d| d.answered());
        let again = last.and_then(|d| d.attempt.as_ref()).map(|a| a.id);
        let again = again.filter(|_| !begun).and_then(|a| t.retry(a));
        let (message, retry) = match again {
            Some((input, message)) => (message, Some(input)),
            None => (crate::lang::say(ON).as_ref().into(), None),
        };
        // A message that waits for a terminal is not the one that goes out here.
        let held = self.tab().held.take();
        let sent = self.keeping_box(|app| app.dispatch(Command::Send(message), retry));
        let t = self.tab();
        t.held = held.or(t.held.take());
        sent
    }
}
