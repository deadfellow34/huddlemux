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
            return Task::batch([open, self.ssh_rediscover(id), self.find_there(words)]);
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
    /// Reconnect may omit a tab from the newest 200. Each lookup belongs to its
    /// tab, independent of the foreground search and other reconnects.
    pub(super) fn ssh_rediscover(&self, id: u64) -> Task<Msg> {
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(s) = t
            .ssh
            .as_ref()
            .filter(|s| s.key == 0 && !s.reattach && !s.lost)
        else {
            return Task::none();
        };
        let Some(session) = t.chat.id.as_ref().filter(|s| safe_id(s)) else {
            return Task::none();
        };
        let space = s.space.clone();
        let Some(link) = self.ssh.links.get(&space) else {
            return Task::none();
        };
        if link.pipe.closed() || !link.knows(huddlemux_core::remote::bridge::search::FEATURE) {
            return Task::none();
        }
        let want = Want {
            project: link.root.clone(),
            conn: t.chat.connection,
            session: session.clone(),
        };
        let (g, pipe) = (link.generation, link.pipe.clone());
        let request = json!({"op":"list","project":link.root,"query":session});
        blocking(
            move || pipe.exchange(request).map(|(_, v)| v),
            move |r| message(Ui::Rediscovered(g, id, space.clone(), want.clone(), r)),
        )
    }
    pub(super) fn ssh_rediscovered(
        &mut self,
        g: u64,
        id: u64,
        space: &str,
        want: Want,
        answer: Result<Value, String>,
    ) -> Task<Msg> {
        let Some(link) = self.ssh.links.get_mut(space) else {
            return Task::none();
        };
        if link.generation != g || link.root != want.project || link.pipe.closed() {
            return Task::none();
        }
        let Some(t) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == id && want.is(t, space))
        else {
            return Task::none();
        };
        if t.ssh
            .as_ref()
            .is_none_or(|s| s.key != 0 || s.reattach || s.lost)
        {
            return Task::none();
        }
        let list = match answer {
            Ok(list) => list,
            Err(e) => {
                t.error = e;
                return Task::none();
            }
        };
        let row = items(&list["sessions"]).iter().find(|r| {
            r["provider"] == want.conn.provider().bin()
                && r["session"] == want.session
                && number(r, "key") != 0
        });
        let Some(row) = row else { return Task::none() };
        match link.rows.iter().find(|r| r["key"] == row["key"]) {
            Some(known)
                if known["provider"] != row["provider"] || known["session"] != row["session"] =>
            {
                return Task::none();
            }
            Some(_) => (),
            None => link.rows.push(row.clone()),
        }
        self.ssh_bind_row(id, row)
    }
    /// Only the address is missing. Rejoining a second time would reset the queue.
    pub(super) fn ssh_bind_row(&mut self, id: u64, row: &Value) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(s) = &mut t.ssh else {
            return Task::none();
        };
        if s.key != 0 || s.reattach || s.lost || t.busy || t.loading {
            return Task::none();
        }
        s.key = number(row, "key");
        s.revision = number(row, "revision");
        s.terminal = get(row, "terminal");
        t.chat.account = crate::accounts::named(row);
        self.ssh_read(id, false)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::follow::tests::{app, settle};
    use iced::widget::text_editor::Content;

    #[test]
    fn an_open_chat_beyond_the_first_page_keeps_its_tab_and_draft() {
        let (mut a, host) = app(true);
        let (space, id) = (
            a.current().ssh.as_ref().unwrap().space.clone(),
            a.current().id,
        );
        let rows: Vec<_> = (1..=200)
            .map(|key| json!({"provider":"claude","key":key,"session":format!("other-{key}")}))
            .collect();
        let link = a.ssh.links.get_mut(&space).unwrap();
        link.features
            .push(huddlemux_core::remote::bridge::search::FEATURE.into());
        link.rows = rows.clone();
        a.tab().draft = Content::with_text("draft");
        let count = a.tabs.len();
        assert!(!moved::rejoin(a.tab(), &space, &rows));
        let want = Want {
            project: "proje".into(),
            conn: Connection::Claude,
            session: "terminal".into(),
        };
        host.says(json!({"sessions":[
            {"provider":"codex","session":"terminal","key":201},
            {"provider":"claude","session":"terminal","key":202,"revision":3}
        ]}));
        host.says(json!({"v":1,"messages":[{"user":true,"text":"Eski"}],"revision":3,
            "older":"","active":false,"offset":0,"notice":"","delta":"","sessions":[],"writable":false}));
        let task = a.ssh_visit_at(want, "Eski".into());
        settle(&mut a, task);
        let requests = host.asked();
        assert!(
            requests
                .iter()
                .any(|v| v["op"] == "list" && v["query"] == "terminal")
        );
        assert!(
            requests
                .iter()
                .any(|v| v["op"] == "read" && v["key"] == 202)
        );
        let t = a.current();
        assert_eq!(
            (a.tabs.len(), t.id, t.ssh.as_ref().unwrap().key),
            (count, id, 202)
        );
        assert_eq!(t.draft.text().trim(), "draft");
    }

    #[test]
    fn a_failed_attach_or_grant_reads_an_older_chat_without_sending() {
        for op in [Op::Reattach, Op::Grant] {
            let (mut a, host) = app(true);
            let t = a.tab();
            let (id, turn, space) = (t.id, t.turn, t.ssh.as_ref().unwrap().space.clone());
            t.draft = Content::with_text("draft");
            assert!(!moved::rejoin(t, &space, &[]));
            t.ssh.as_mut().unwrap().reattach = true;
            t.loading = true;
            let link = a.ssh.links.get_mut(&space).unwrap();
            link.write = false;
            link.features
                .push(huddlemux_core::remote::bridge::search::FEATURE.into());
            let generation = link.generation;
            host.says(json!({"sessions":[{"provider":"claude","session":"terminal","key":202,"revision":3}]}));
            host.says(
                json!({"v":1,"messages":[],"revision":3,"older":"","active":false,
                "offset":0,"notice":"","delta":"","sessions":[],"writable":false}),
            );
            let task = a.ssh_reply(generation, &space, id, turn, op, Err("ended".into()));
            settle(&mut a, task);
            let sent = host.asked();
            assert!(sent.iter().any(|v| v["op"] == "read" && v["key"] == 202));
            assert!(!sent.iter().any(|v| v["op"] == "send"));
            assert_eq!(a.current().draft.text().trim(), "draft");
        }
    }

    #[test]
    fn a_late_lookup_cannot_rebind_a_new_connection() {
        let (mut a, host) = app(true);
        let (space, id) = (
            a.current().ssh.as_ref().unwrap().space.clone(),
            a.current().id,
        );
        a.ssh
            .links
            .get_mut(&space)
            .unwrap()
            .features
            .push(huddlemux_core::remote::bridge::search::FEATURE.into());
        assert!(!moved::rejoin(a.tab(), &space, &[]));
        host.says(json!({"sessions":[{"provider":"claude","session":"terminal","key":201}]}));
        let lookup = a.ssh_rediscover(id);
        a.ssh.links.get_mut(&space).unwrap().generation += 1;
        settle(&mut a, lookup);
        assert_eq!(a.current().ssh.as_ref().unwrap().key, 0);
        assert!(host.asked().iter().all(|v| v["op"] != "read"));
    }
}
