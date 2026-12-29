//! Chats of the connected computer that were found by their messages (palette/far_hunt.rs).
use super::{
    chats::{Event, Want},
    computers::folder,
    *,
};
use huddlemux_core::model::safe;

/// More letters than a host sends around the words.
const TEXT: usize = 600;

/// The last message of a chat that has the words, as the host has told it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    want: Want,
    /// Its place among the chats, the last used one first.
    pub n: u64,
    dir: String,
    title: String,
    last: i64,
    pub at: i64,
    pub user: bool,
    pub text: String,
}
/// How such a chat is shown.
pub struct Shown {
    pub id: String,
    pub conn: Connection,
    pub title: String,
    pub folder: String,
    pub tab: Option<u64>,
    pub away: bool,
    pub open: Msg,
}
impl Found {
    /// None where the host tells something that is no chat.
    pub fn read(v: &Value) -> Option<Self> {
        Some(Self {
            want: Want {
                project: Some(get(v, "project")).filter(|id| safe_id(id))?,
                conn: provider(&get(v, "provider"))?,
                session: Some(get(v, "session")).filter(|id| safe_id(id))?,
            },
            n: v["n"].as_u64()?,
            dir: get(v, "dir").chars().take(4096).collect(),
            title: get(v, "title").chars().take(240).collect(),
            last: v["last"].as_i64()?,
            at: v["at"].as_i64()?,
            user: v["user"] == true,
            text: safe(&get(v, "text")).chars().take(TEXT).collect(),
        })
    }
}
impl App {
    pub(crate) fn found_shown(&self, found: &Found, words: &str) -> Option<Shown> {
        let link = self.ssh_link()?;
        let want = &found.want;
        let space = format!("{}#{}", link.profile.id(), want.project);
        let tab = self.tabs.iter().find(|t| want.is(t, &space));
        let key = list::note_key(&space, want.conn, &want.session)?;
        let name = tab.map(|t| t.title.as_str()).or(self.notes.name(&key));
        Some(Shown {
            conn: want.conn,
            title: name.unwrap_or(&found.title).to_owned(),
            folder: folder(&found.dir).to_owned(),
            tab: tab.map(|t| t.id),
            away: self.shelved(&key, found.last),
            open: message(Ui::Chats(Event::Hit(want.clone(), words.to_owned()))),
            id: format!("in:{key}"),
        })
    }
    /// Opens a chat at its last message with these words.
    pub(super) fn ssh_visit_at(&mut self, want: Want, words: String) -> Task<Msg> {
        let Some(link) = self.ssh_link() else {
            return Task::none();
        };
        let space = format!("{}#{}", link.profile.id(), want.project);
        let tab = self.tabs.iter().find(|t| want.is(t, &space)).map(|t| t.id);
        if let Some(id) = tab {
            let open = self.update(Msg::Focus(id));
            return Task::batch([open, self.find_there(words)]);
        }
        let open = self.ssh_visit(want.clone(), None);
        // Its folder may have to be connected first. Then the words wait for it.
        if want.is(self.current(), &space) {
            return Task::batch([open, self.find_there(words)]);
        }
        self.ssh.chats.words = Some((want, words));
        open
    }
    /// The words that a chat was found by, now that it is in view.
    pub(super) fn ssh_words(&mut self, space: &str) -> Task<Msg> {
        match self.ssh.chats.words.take() {
            Some((want, words)) if want.is(self.current(), space) => self.find_there(words),
            _ => Task::none(),
        }
    }
    /// The list of a project ends with the newest 200. An older chat is asked for by its id.
    pub(super) fn ssh_seek(
        &mut self,
        space: &str,
        want: Want,
        ticket: Option<String>,
    ) -> Task<Msg> {
        let link = self.ssh.links.get(space).filter(|l| !l.pipe.closed());
        let link = link.filter(|l| l.knows(huddlemux_core::remote::bridge::search::FEATURE));
        let Some(link) = link else {
            return self.toast(Toast::error(chats::UNLISTED));
        };
        let pipe = link.pipe.clone();
        let ask = json!({"op":"list","project":link.root,"query":want.session});
        let from = self.in_view();
        let s = &mut self.ssh;
        s.chats.want = Some(want);
        s.chats.result_ticket = ticket;
        s.chats.from = from;
        let (turn, space) = (s.generation, space.to_owned());
        blocking(
            move || pipe.exchange(ask).map(|(_, v)| v),
            move |r| message(Ui::Chats(Event::Sought(turn, space.clone(), r))),
        )
    }
    pub(super) fn ssh_sought(&mut self, space: &str, told: Result<Value, String>) -> Task<Msg> {
        let (want, ticket) = (
            self.ssh.chats.want.take(),
            self.ssh.chats.result_ticket.take(),
        );
        let (Some(want), Some(link)) = (want, self.ssh.links.get_mut(space)) else {
            return Task::none();
        };
        let list = match told {
            Ok(list) => list,
            Err(e) => return self.toast(Toast::error(e)),
        };
        let bin = want.conn.provider().bin();
        let same = |r: &&Value| r["provider"] == bin && r["session"] == want.session;
        let Some(row) = items(&list["sessions"]).iter().find(same) else {
            return self.toast(Toast::error(chats::UNLISTED));
        };
        link.rows.push(row.clone());
        self.ssh_land(space, Some(want), ticket)
    }
}
