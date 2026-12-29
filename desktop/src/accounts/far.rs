//! The accounts of another computer are its own. It tells which it has, and does itself what
//! is done with them. This window only names one for a new chat or for one that goes on.
use super::Known;
use crate::{
    app::{App, Msg},
    ssh::{Link, Op, Target},
    toast::Toast,
};
use huddlemux_core::accounts::{Account, Entry, FEATURE};
use iced::Task;
use serde_json::{Value, json};
use std::sync::LazyLock;

static NONE: LazyLock<Known> = LazyLock::new(Known::default);
/// More than two assistants can have there, also with those that were taken away.
const MOST: usize = 64;

impl Known {
    /// What the other computer says of its accounts. A row that makes no sense is left out.
    pub(crate) fn told(answer: &Value) -> Self {
        let rows = answer["accounts"].as_array().map_or(&[][..], Vec::as_slice);
        let word = |row: &Value, key: &str| row[key].as_str().unwrap_or_default().to_owned();
        let entry = |row: &Value| {
            let [bin, id, name, state] = ["provider", "id", "name", "state"].map(|k| word(row, k));
            Entry::told(&bin, &id, &name, &state)
        };
        Self {
            all: rows.iter().take(MOST).filter_map(entry).collect(),
            read: true,
            ..Self::default()
        }
    }
}
/// The account that a row or an answer of the other computer names.
pub(crate) fn named(row: &Value) -> Account {
    let word = row["account"].as_str().unwrap_or_default();
    Account::parse(word).unwrap_or_default()
}
impl App {
    pub(super) fn far_accounts(&self, far: &Target) -> &Known {
        let link = self.ssh.links.get(&far.space);
        link.map_or(&NONE, |link| &link.accounts)
    }
    /// Those of a computer by its name among all of them.
    pub(crate) fn accounts_at(&self, computer: &str) -> &Known {
        if computer.is_empty() {
            return self.extra.accounts.known();
        }
        // Each open project of it has heard the same.
        let mut links = self.ssh.links.values().filter(|l| l.computer() == computer);
        let live = |l: &&Link| !l.pipe.closed();
        links.find(live).map_or(&NONE, |link| &link.accounts)
    }
    /// The other computer takes the files of the chat along to its other account.
    pub(super) fn far_change(&mut self, id: u64, to: Account, sends: bool) -> Task<Msg> {
        let Some(link) = self.ssh_link().filter(|l| !l.pipe.closed()) else {
            return self.toast(Toast::error("Uzak bilgisayara bağlı değilsin."));
        };
        let refused = match link.knows(FEATURE) {
            false => Some(link.behind("hesap değiştiremiyor")),
            true if !link.write => Some(format!("{}.", crate::ssh::READS)),
            true => None,
        };
        if let Some(why) = refused {
            return self.toast(Toast::error(why));
        }
        let t = self.tab();
        t.loading = true;
        t.notice = super::going::GOES.into();
        let ask = json!({"op":FEATURE,"account":to.to_string()});
        self.ssh_request(id, Op::Account(to, sends), ask)
    }
    /// What it has answered.
    pub(crate) fn far_changed(
        &mut self,
        space: &str,
        id: u64,
        (to, sends): (Account, bool),
        answer: Result<Value, String>,
    ) -> Task<Msg> {
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return Task::none();
        };
        let mut chat = t.chat.clone();
        let done = answer.map(|v| {
            if let Some(rows) = v["list"]["sessions"].as_array()
                && let Some(link) = self.ssh.links.get_mut(space)
            {
                link.rows.clone_from(rows)
            }
            chat.account = to;
            chat.quota = None;
            (v["whole"] == true).then(|| Box::new(chat))
        });
        self.account_moved(id, to, sends, done)
    }
}
