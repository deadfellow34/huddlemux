//! Further accounts of Claude Code and Codex: which there are, and what the user does with
//! them. The assistants sign in by themselves, this window only opens the place for it.
use crate::{
    app::{App, Msg, Tab, blocking},
    extra,
    toast::Toast,
    usage::Answer,
};
use huddlemux_core::{
    accounts::{Account, Entry, Holds, Shelf, USUAL, WITH},
    allowance::Owner,
    chat::Chat,
    connection::Connection,
    model::Provider,
    subscription, time,
};
use iced::Task;
use std::collections::{HashMap, HashSet};

mod far;
pub(crate) use far::named;
mod form;
mod going;
mod offer;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
pub(crate) mod tests;
pub use form::Form;

const GONE: &str = "Bu hesap artık yok.";

/// The accounts of this computer as the disk told them. Nothing here is read while a page is
/// drawn.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub shelf: Option<Shelf>,
    /// Also those that were taken away and have left their chats.
    pub all: Vec<Entry>,
    /// Why they could not be read.
    pub trouble: String,
    /// Somebody has looked. Before that nothing can be said of an account.
    pub read: bool,
}
impl Known {
    /// This waits for the disk.
    pub fn read() -> Self {
        match Shelf::here() {
            Ok(shelf) => Self::of(shelf),
            Err(trouble) => Self {
                trouble,
                read: true,
                ..Self::default()
            },
        }
    }
    fn of(shelf: Shelf) -> Self {
        let (all, trouble) = match shelf.all() {
            Ok(all) => (all, String::new()),
            Err(why) => (Vec::new(), why),
        };
        Self {
            shelf: Some(shelf),
            all,
            trouble,
            read: true,
        }
    }
    /// Those with which somebody can work or could again.
    pub fn open(&self) -> impl Iterator<Item = &Entry> {
        self.all.iter().filter(|e| !e.closed())
    }
    pub fn entry(&self, (p, id): Owner) -> Option<&Entry> {
        self.all.iter().find(|e| (e.provider, e.id) == (p, id))
    }
    /// How an account is called. None while there is only the ordinary one: then nobody has
    /// to know that there could be others.
    pub fn name(&self, (p, id): Owner) -> Option<&str> {
        if !WITH.contains(&p) || !self.read {
            return None;
        }
        match id.usual() {
            true => self.open().any(|e| e.provider == p).then_some(USUAL),
            false => Some(self.entry((p, id)).map_or("Kaldırılmış hesap", |e| &e.name)),
        }
    }
    /// Why no message can go to this account.
    pub fn refuses(&self, owner: Owner) -> Option<&str> {
        match self.entry(owner) {
            _ if owner.1.usual() || !self.read => None,
            Some(entry) => entry.trouble,
            None if self.trouble.is_empty() => Some(GONE),
            None => Some(&self.trouble),
        }
    }
}

/// How a sign-in was found.
#[derive(Clone, Debug)]
pub struct Proof {
    pub at: i64,
    pub found: Result<(), String>,
}
#[derive(Default)]
pub struct Own {
    /// None until the disk was read.
    pub known: Option<Known>,
    /// Whose row on the page shows more.
    pub shown: Option<Owner>,
    pub proofs: HashMap<Owner, Proof>,
    /// The assistant is asked about these.
    pub asks: HashSet<Owner>,
    /// What each of them shares with the ordinary one, since it was added.
    pub shares: HashMap<Owner, String>,
}
impl Own {
    pub fn known(&self) -> &Known {
        static NONE: std::sync::LazyLock<Known> = std::sync::LazyLock::new(Known::default);
        self.known.as_ref().unwrap_or(&NONE)
    }
}

#[derive(Clone, Debug)]
pub enum Act {
    /// The form for a new one.
    Add,
    Rename(Owner),
    SignOut(Owner),
    Remove(Owner),
    /// What stands in the form.
    Kind(Provider),
    Name(String),
    Chats(bool),
    Sure,
    /// So much is in the account that may go.
    Held(Owner, Holds),
    Added(Result<(Owner, String, Known), String>),
    Changed(Owner, Result<(String, Known), String>),
    /// Its row shows more, or no more.
    Show(Owner),
    SignIn(Owner),
    Check(Owner),
    Checked(Owner, Result<(), String>),
    /// A new chat with it.
    Begin(Owner),
    /// This chat uses another one from now on.
    Pick(u64, Account),
    /// The same, and the turn that found its quota used up goes on there.
    GoOn(u64, Account),
    Moved(u64, Account, bool, Result<Option<Box<Chat>>, String>),
    Quota(Owner, Answer),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Account(act).into()
    }
}
/// The connection of an account. Direct keys have none.
pub(crate) fn connection(p: Provider) -> Connection {
    match p {
        Provider::Codex => Connection::Codex,
        Provider::Claude => Connection::Claude,
        Provider::Acp(profile) => Connection::LocalAcp(profile),
    }
}
/// Whose account a chat uses.
pub(crate) fn owner(chat: &Chat) -> Owner {
    (chat.connection.provider(), chat.account)
}

impl App {
    /// The accounts of the computer on which this chat runs.
    pub(crate) fn accounts_of(&self, t: &Tab) -> &Known {
        match &t.ssh {
            None => self.extra.accounts.known(),
            Some(far) => self.far_accounts(far),
        }
    }
    /// How the account of a chat is called, when there is more than one.
    pub(crate) fn account_name(&self, t: &Tab) -> Option<&str> {
        let own = t.chat.connection.subscription();
        self.accounts_of(t).name(owner(&t.chat)).filter(|_| own)
    }
    /// The account that this assistant uses for a small work beside the open chat.
    pub(crate) fn account_for(&self, conn: Connection) -> Account {
        let t = self.current();
        match t.ssh.is_none() && t.chat.connection == conn {
            true => t.chat.account,
            false => self.prefs.usual.account(conn),
        }
    }
    /// The same for a work in the project of a chat on another computer. Its accounts are not
    /// those of this one, so only that chat can tell.
    pub(crate) fn account_there(&self, chat: Option<u64>, conn: Connection) -> Account {
        let same = |t: &&Tab| Some(t.id) == chat && t.chat.connection == conn;
        let there = self.tabs.iter().find(same);
        there.map(|t| t.chat.account).unwrap_or_default()
    }
    /// How the assistants before and after a change are called. Of the same one the accounts
    /// tell more.
    pub(crate) fn both_ends(
        &self,
        before: &crate::transfer::Continuation,
        to: Connection,
    ) -> (String, String) {
        let t = self.current();
        let known = self.accounts_of(t);
        let named = |id| known.name((to.provider(), id)).unwrap_or(USUAL).to_owned();
        if before.from == to {
            return (named(before.account), named(t.chat.account));
        }
        let short = |conn| crate::view::short_name(conn).to_owned();
        (short(before.from), short(to))
    }
    /// The disk was read. A chat that has not begun does not wait for an account that is
    /// gone or broken: it gets the ordinary one, and the user reads why.
    pub(crate) fn accounts_read(&mut self, known: Known) -> Task<Msg> {
        let mut told = None;
        let new = |t: &&mut Tab| t.welcome() && t.ssh.is_none();
        for t in self.tabs.iter_mut().filter(new) {
            if let Some(why) = known.refuses(owner(&t.chat)) {
                let words = format!("{why} Yeni sohbet {USUAL} hesabıyla açıldı.");
                t.chat.account = Account::USUAL;
                t.notice.clone_from(&words);
                told = Some(words)
            }
        }
        let lost = self
            .prefs
            .usual
            .leave_accounts(|owner| known.refuses(owner).is_some());
        // Nobody reads the quota of an account that is not there any more.
        let here =
            |owner: Owner| owner.1.usual() || known.entry(owner).is_some_and(|e| !e.closed());
        self.asked.keep_only(here);
        if self.usage.owner == "local" {
            self.usage.report.cards.retain(|card| here(card.owner()))
        }
        self.extra.accounts.known = Some(known);
        match lost {
            true => {
                let words = format!(
                    "Seçili hesap kullanılamıyor. Yeni sohbetler {USUAL} hesabıyla açılır."
                );
                let toast = told.is_none().then(|| self.toast(Toast::error(words)));
                Task::batch(toast.into_iter().chain([self.save()]))
            }
            false => Task::none(),
        }
    }
    pub(crate) fn account_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Add | Act::Rename(_) | Act::SignOut(_) | Act::Remove(_) => self.account_form(act),
            Act::Kind(_) | Act::Name(_) | Act::Chats(_) | Act::Held(..) => {
                self.account_typed(act);
                Task::none()
            }
            Act::Sure => self.account_sure(),
            Act::Added(done) => self.account_added(done),
            Act::Changed(owner, done) => self.account_changed(owner, done),
            Act::Show(owner) => {
                let shown = &mut self.extra.accounts.shown;
                *shown = (*shown != Some(owner)).then_some(owner);
                Task::none()
            }
            Act::SignIn((p, id)) => {
                let shelf = self.extra.accounts.known().shelf.clone();
                blocking(
                    move || crate::terminal::sign_in(&shelf.ok_or(GONE)?, p, id),
                    |done| match done {
                        Ok(()) => Msg::Seen,
                        Err(why) => Msg::Say(Toast::error(why)),
                    },
                )
            }
            Act::Check(owner) => self.check_account(owner),
            Act::Checked(owner, found) => {
                let own = &mut self.extra.accounts;
                own.asks.remove(&owner);
                let at = time::now();
                own.proofs.insert(owner, Proof { at, found });
                Task::none()
            }
            Act::Begin((p, id)) => {
                let task = self.update(Msg::New(connection(p)));
                self.tab().chat.account = id;
                Task::batch([task, self.keep_account()])
            }
            Act::Pick(tab, to) => self.change_account(tab, to, false),
            Act::GoOn(tab, to) => self.change_account(tab, to, true),
            Act::Moved(tab, to, sends, done) => self.account_moved(tab, to, sends, done),
            Act::Quota(owner, answer) => self.quota_told(owner, answer),
        }
    }
    /// Opens the program for this account and asks it who it is. This sends no message.
    fn check_account(&mut self, owner: Owner) -> Task<Msg> {
        if !self.extra.accounts.asks.insert(owner) {
            return Task::none();
        }
        let dir = self.quota_dir();
        blocking(
            move || {
                let mut chat = Chat::at(connection(owner.0), dir, None)?;
                chat.account = owner.1;
                subscription::check(&chat)
            },
            move |found| Act::Checked(owner, found).into(),
        )
    }
}
