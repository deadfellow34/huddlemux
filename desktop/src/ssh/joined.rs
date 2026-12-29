//! A copy of a project that was made for a chat is reached without another word of the user:
//! the connection to it comes with the wish for the copy, and so does the right to write.
use super::{chats::reach, moved::rejoin, *};
use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

/// A project on a connection of its own that no chat uses yet.
#[derive(Clone)]
pub struct Reached {
    profile: Profile,
    pipe: Arc<Pipe>,
    hello: Value,
    data: Value,
    /// It can be written to.
    write: bool,
}
impl fmt::Debug for Reached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reached")
    }
}
impl Reached {
    /// Runs on a worker. `project` belongs to the computer of `profile`. `write`: the user has
    /// allowed it there, or in the project that it is a new copy of.
    pub(crate) fn go(
        profile: &Profile,
        project: &str,
        write: bool,
        stop: Cancel,
    ) -> Result<Self, String> {
        let mut profile = profile.clone();
        profile.last = project.to_owned();
        let (pipe, hello, data) = reach(&profile, stop).map_err(|miss| match miss {
            chats::Miss::Way(why) | chats::Miss::Project(why) => why,
        })?;
        let there = Self {
            profile,
            pipe,
            hello,
            data,
            write,
        };
        if !write {
            return Ok(there);
        }
        let grant = json!({"op":"grant","project":project,"write":true});
        match there.pipe.exchange(grant) {
            Ok((_, told)) if told["write"] == true => Ok(there),
            Ok(_) => {
                there.close();
                Err("Yazma izni alınamadı.".into())
            }
            Err(why) => {
                there.close();
                Err(why)
            }
        }
    }
    pub(crate) fn close(&self) {
        self.pipe.close()
    }
    fn space(&self) -> String {
        format!("{}#{}", self.profile.id(), self.profile.last)
    }
    /// A connection that was made by hand.
    #[cfg(any(test, feature = "visual-test"))]
    pub(super) fn sample(
        profile: &Profile,
        pipe: Arc<Pipe>,
        (hello, data): (Value, Value),
        write: bool,
    ) -> Self {
        Self {
            profile: profile.clone(),
            pipe,
            hello,
            data,
            write,
        }
    }
}
#[cfg(test)]
impl State {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
}
impl App {
    /// Takes the connection over. Nothing that is in view changes. Gives the place of the
    /// project, `computer#project`.
    pub(crate) fn ssh_join(&mut self, there: Reached) -> (String, Task<Msg>) {
        let space = there.space();
        let project = there.profile.last.clone();
        let granted = there.write && self.ssh.granted.insert(space.clone());
        // The user may be connecting to another computer just now. That goes on as it was, so
        // this one takes its place only for a moment, with a number that no other gets.
        static NEXT: AtomicU64 = AtomicU64::new(1 << 40);
        let turn = NEXT.fetch_add(1, Ordering::Relaxed);
        let s = &mut self.ssh;
        let own = (
            std::mem::replace(&mut s.form, there.profile),
            s.edit.take(),
            std::mem::replace(&mut s.hello, there.hello),
            s.candidate.replace(there.pipe.clone()),
            s.cancel.take(),
            std::mem::replace(&mut s.generation, turn),
        );
        let flags = (s.testing, s.automatic, s.access);
        (s.testing, s.automatic) = (false, true);
        let joined = self.ssh_event(Ui::Selected(turn, project, Ok(there.data)));
        let s = &mut self.ssh;
        (s.form, s.edit, s.hello, s.candidate, s.cancel, s.generation) = own;
        (s.testing, s.automatic, s.access) = flags;
        match s.links.get_mut(&space) {
            Some(link) if Arc::ptr_eq(&link.pipe, &there.pipe) => link.write = there.write,
            // Another connection to it was faster. What is allowed there stays as it is.
            other => {
                let shut = other.is_none_or(|link| !link.write);
                if granted && shut {
                    s.granted.remove(&space);
                }
            }
        }
        (space, joined)
    }
    /// Whether this project is connected.
    pub(crate) fn ssh_joined(&self, space: &str) -> bool {
        let link = self.ssh.links.get(space);
        link.is_some_and(|l| !l.pipe.closed())
    }
    /// The user has allowed to write there.
    pub(crate) fn ssh_granted(&self, space: &str) -> bool {
        self.ssh.granted.contains(space)
    }
    /// A chat that has not begun goes into another project of its computer, with all that was
    /// written and chosen for it.
    pub(crate) fn ssh_settle(&mut self, i: usize, space: &str) {
        let t = &mut self.tabs[i];
        rejoin(t, space, &[]);
        t.place = None;
        self.offers_again(i, space);
        self.ssh_allows(i, space)
    }
    /// What the host of this chat takes from it.
    fn ssh_allows(&mut self, i: usize, space: &str) {
        let knows = |word| self.ssh.links.get(space).is_some_and(|l| l.knows(word));
        let (modes, frees, hears, rules) = (
            knows("modes"),
            knows(huddlemux_core::mode::AGENTS),
            knows(huddlemux_core::remote::bridge::OWN_TURNS),
            knows(huddlemux_core::remote::bridge::RULES),
        );
        if let Some(s) = &mut self.tabs[i].ssh {
            (s.modes, s.frees, s.hears, s.rules) = (modes, frees, hears, rules)
        }
    }
    /// An empty chat of a project that is connected, for the assistant of the chat that wished
    /// it. It comes into view if that one still is.
    pub(crate) fn ssh_begins(&mut self, space: &str, of: u64) -> Task<Msg> {
        let old = self.tabs.iter().find(|t| t.id == of && t.ssh.is_some());
        let conn = old.map_or(Connection::Claude, |t| t.chat.connection);
        let id = self.ssh_tab(space, conn, None);
        match self.current().id == of {
            true => self.update(Msg::Focus(id)),
            false => {
                self.arrange();
                Task::none()
            }
        }
    }
    /// The project is no more: its connection ends, and so do its chats in this window. The
    /// project at `home` comes into view instead.
    pub(crate) fn ssh_gone(&mut self, space: &str, home: Option<&str>) -> Task<Msg> {
        let at = |t: &Tab, space: &str| t.ssh.as_ref().is_some_and(|s| s.space == space);
        let shown = at(self.current(), space);
        if let Some(home) = home.filter(|home| self.ssh.links.contains_key(*home) && shown)
            && !self.tabs.iter().any(|t| at(t, home))
        {
            self.ssh_tab(home, self.current().chat.connection, None);
        }
        let mut gone = Vec::new();
        while let Some(i) = self.tabs.iter().position(|t| at(t, space)) {
            gone.push(self.take_out(i))
        }
        // Something can have been written while the copy went.
        for mut old in gone {
            if old.draft.is_empty() && !old.laden() {
                continue;
            }
            let id = self.ssh_tab(home.unwrap_or(space), old.chat.connection, None);
            let (pictures, along) = old.unload();
            if let Some(new) = self.tabs.iter_mut().find(|t| t.id == id) {
                (new.draft, new.pictures, new.along) = (old.draft, pictures, along)
            }
        }
        let next = home.and_then(|home| self.tabs.iter().rposition(|t| at(t, home)));
        let there = match (shown, next) {
            (true, Some(next)) => {
                self.active = next;
                self.activate()
            }
            // Another project is chosen where the computers stand.
            (true, None) => {
                let shown = self.activate();
                Task::batch([shown, self.update(Msg::Page(Page::Remote))])
            }
            (false, _) => Task::none(),
        };
        self.ssh.granted.remove(space);
        let left = self.ssh_leave(space);
        let look = home.map_or_else(Task::none, |home| self.ssh_look(home));
        Task::batch([there, left, look])
    }
}
