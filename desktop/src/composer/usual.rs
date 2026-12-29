//! What a new chat starts with: the assistant of the last chat, and the model and the
//! effort that were picked last for it, or what the user has fixed in the settings. How
//! freely an assistant may work is never taken from the last chat.
use crate::{
    app::{App, Msg, Tab},
    worker::Snapshot,
};
use huddlemux_core::{
    accounts::Account,
    allowance::Owner,
    catalog::{ULTRACODE, parts},
    chat::Chat,
    connection::Connection,
    failure::Kind,
    json::{self, quote},
};
use iced::Task;
use std::path::PathBuf;

pub(crate) mod begin;

/// Number of the chat every window starts with. Nobody chose anything for it.
pub(crate) const FIRST: u64 = 1;
/// Levels that use a quota up fast. Each of them is meant for the chat it was picked in.
const RARE: [&str; 4] = ["max", "ultra", ULTRACODE, "persistent"];

#[derive(Clone, Debug, PartialEq)]
struct Row {
    connection: Connection,
    account: Account,
    /// None when the assistant decides.
    model: Option<String>,
    effort: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usual {
    /// The assistant of the chat that was in view last.
    pub partner: Option<Connection>,
    rows: Vec<Row>,
}
impl Usual {
    fn row(&self, connection: Connection) -> Option<&Row> {
        self.rows.iter().find(|r| r.connection == connection)
    }
    fn pair(&self, connection: Connection) -> (Option<String>, Option<String>) {
        let row = self.row(connection);
        row.map_or((None, None), |r| (r.model.clone(), r.effort.clone()))
    }
    /// Keeps what was picked in a chat of this computer.
    fn keep(&mut self, chat: &Chat) {
        let connection = chat.connection;
        let old = self.row(connection).filter(|old| old.model == chat.model);
        let old = old.and_then(|old| old.effort.clone());
        let rare = |level: &String| RARE.contains(&level.as_str());
        let row = Row {
            connection,
            account: chat.account,
            model: chat.model.clone(),
            effort: match &chat.effort {
                Some(effort) if rare(effort) => old,
                Some(effort) => match parts(effort).0.map(String::from) {
                    Some(level) if rare(&level) => old,
                    level => level,
                },
                None => None,
            },
        };
        self.rows.retain(|r| r.connection != connection);
        self.rows.push(row)
    }
    /// A chat that has not begun.
    fn chat(&self, connection: Connection, dir: PathBuf) -> Chat {
        let mut chat = Chat::at(connection, dir, None).expect("a new chat");
        (chat.model, chat.effort) = self.pair(connection);
        chat.account = self.account(connection);
        chat
    }
    /// The account that a new chat with this assistant begins with.
    pub(crate) fn account(&self, connection: Connection) -> Account {
        self.row(connection)
            .map_or(Account::USUAL, |row| row.account)
    }
    /// Accounts that nobody can use any more give way to the ordinary one. Whether there was
    /// such a one.
    pub(crate) fn leave_accounts(&mut self, lost: impl Fn(Owner) -> bool) -> bool {
        let mut any = false;
        for row in &mut self.rows {
            if lost((row.connection.provider(), row.account)) {
                row.account = Account::USUAL;
                any = true
            }
        }
        any
    }
    pub(crate) fn read(v: &json::Value) -> Self {
        let connection = |text: &str| {
            let (verb, name) = text.split_once(' ')?;
            Connection::slash(verb, name).ok()
        };
        let row = |v: &json::Value| {
            let mut words = v.items().iter().map(|word| word.text().to_owned());
            let connection = connection(&words.next()?).filter(|c| c.profile().is_none())?;
            let mut word = || words.next().filter(|word| !word.is_empty());
            let (model, effort) = (word(), word());
            let account = Account::parse(&word().unwrap_or_default());
            // They become arguments of a program, and a file can hold anything.
            let mut chat = Chat::at(connection, PathBuf::new(), None).ok()?;
            chat.select(model, effort).ok()?;
            Some(Row {
                connection,
                account: account.unwrap_or_default(),
                model: chat.model,
                effort: chat.effort,
            })
        };
        let rows = v["rows"].items().iter().filter_map(row);
        Self {
            partner: connection(v["partner"].text()),
            rows: rows.take(Connection::ALL.len()).collect(),
        }
    }
    pub(crate) fn write(&self) -> String {
        let word = |word: &Option<String>| quote(word.as_deref().unwrap_or_default());
        let rows = self.rows.iter().map(|r| {
            let connection = quote(&r.connection.command());
            let (model, effort) = (word(&r.model), word(&r.effort));
            // One account is the rule, and then the row says nothing of it.
            let account = match r.account.usual() {
                true => String::new(),
                false => format!(r#","{}""#, r.account),
            };
            format!("[{connection},{model},{effort}{account}]")
        });
        format!(
            r#"{{"partner":{},"rows":[{}]}}"#,
            word(&self.partner.map(Connection::command)),
            rows.collect::<Vec<_>>().join(",")
        )
    }
}

impl Tab {
    /// A chat that has not begun becomes another one. The words stay.
    fn starts_as(&mut self, mut chat: Chat) {
        chat.thinking = self.chat.thinking;
        let hud = huddlemux_core::hud::Hud::new(&chat, &Default::default());
        self.state = Snapshot::read(&hud);
        self.chat = chat
    }
}
impl App {
    /// A chat on this computer that has not begun.
    pub(crate) fn fresh_chat(&self, connection: Connection, dir: PathBuf) -> Chat {
        let mut chat = self.prefs.new_chat(connection, dir);
        chat.thinking = self.prefs.detail;
        if self.library.catalog.validate(&chat).is_err() {
            chat.effort = None
        }
        chat
    }
    /// The settings were read: the first chat gets the folder and the assistant of the
    /// last run. One that came back keeps its own.
    pub(crate) fn first_chat(&mut self) {
        let dir = self.prefs.dir.clone();
        let t = &mut self.tabs[self.active];
        if t.id != FIRST {
            t.chat.cwd = dir;
            return;
        }
        let partner = self.prefs.first_partner().unwrap_or(t.chat.connection);
        t.starts_as(self.prefs.new_chat(partner, dir));
        self.begin_over(self.picked_mode())
    }
    /// The programs were looked for. An assistant that nobody chose and that is not
    /// there makes room for one that is.
    pub(crate) fn meet_partner(&mut self) {
        let t = self.current();
        let connection = t.chat.connection;
        let given = t.id == FIRST && t.welcome() && t.ssh.is_none();
        if !given || connection.api() || self.diagnostics.installed(connection) {
            return;
        }
        if let Some(here) = self.diagnostics.first() {
            let (chat, mode) = (self.fresh_chat(here, t.chat.cwd.clone()), t.picked_mode());
            self.tab().starts_as(chat);
            self.begin_over(mode)
        }
    }
    /// The models were read. A level that a model has lost is left to the assistant.
    pub(crate) fn settle_levels(&mut self) {
        let catalog = self.library.catalog.clone();
        let new = |t: &&mut Tab| t.welcome() && t.ssh.is_none();
        for t in self.tabs.iter_mut().filter(new) {
            if catalog.validate(&t.chat).is_err() {
                let mut chat = t.chat.clone();
                chat.effort = None;
                t.starts_as(chat)
            }
        }
    }
    /// The next new chat starts with what is picked in this one, also while it still answers.
    pub(super) fn keep_choice(&mut self, key: &str, value: &str) -> Task<Msg> {
        self.tab().chosen_here();
        let t = self.current();
        if t.ssh.is_some() || t.chat.connection.profile().is_some() {
            return Task::none();
        }
        let Ok(mut chat) = t.picks_too(key, value, &self.library.catalog) else {
            return Task::none();
        };
        // The account of this chat was not what was picked just now.
        chat.account = self.prefs.usual.account(chat.connection);
        self.prefs.usual.keep(&chat);
        self.save()
    }
    /// The same for its account.
    pub(crate) fn keep_account(&mut self) -> Task<Msg> {
        let t = self.current();
        if t.ssh.is_some() {
            return Task::none();
        }
        let chat = t.next_chat();
        self.prefs.usual.keep(&chat);
        self.save()
    }
    /// A model that the account may not use is not taken for the next chat.
    pub(crate) fn forget_model(&mut self, id: u64) -> Task<Msg> {
        let mut tabs = self.tabs.iter().filter(|t| t.ssh.is_none());
        let Some(t) = tabs.find(|t| t.id == id) else {
            return Task::none();
        };
        let last = t.docs.last().and_then(|d| d.attempt.as_ref());
        let failure = last.and_then(|a| a.failure.as_ref());
        if t.chat.model.is_none() || failure.is_none_or(|f| f.kind != Kind::Model) {
            return Task::none();
        }
        let refused = |r: &Row| r.connection == t.chat.connection && r.model == t.chat.model;
        let rows = &mut self.prefs.usual.rows;
        let before = rows.len();
        rows.retain(|r| !refused(r));
        match rows.len() < before {
            true => self.save(),
            false => Task::none(),
        }
    }
}
#[cfg(test)]
mod tests;
