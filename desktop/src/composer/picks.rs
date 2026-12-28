//! Model, effort and mode. A turn keeps what it started with; what is picked
//! while it runs is kept for the next message. So it is while another computer is asked
//! about Git.
use crate::{
    app::{App, Msg, Tab, focus},
    ssh::Target,
    worker::Command,
};
use huddlemux_core::{
    catalog::{Catalog, Choice},
    chat::Chat,
};
use iced::Task;

fn select(chat: &mut Chat, key: &str, value: &str) -> Result<(), String> {
    let value = Some(value.to_owned());
    if key == "model" {
        chat.effort = None;
        chat.select(value, None)
    } else {
        chat.select(None, value)
    }
}

impl Tab {
    pub(crate) fn picked(&self, key: &str) -> Option<&str> {
        let mut picks = self.picks.iter();
        picks
            .find(|(k, _)| k == key)
            .map(|(_, value)| value.as_str())
    }
    fn pick_later(&mut self, key: String, value: String) {
        // Another model has other effort levels.
        let model = key == "model";
        self.picks
            .retain(|(k, _)| *k != key && !(model && k == "effort"));
        self.picks.push((key, value))
    }
    /// The chat as the next message will find it.
    pub(crate) fn next_chat(&self) -> Chat {
        let mut chat = self.chat.clone();
        for (key, value) in &self.picks {
            // A value that is refused is reported when it is applied.
            let _ = select(&mut chat, key, value);
        }
        chat
    }
    /// The same with one more choice. Err: this model does not have it.
    pub(super) fn picks_too(
        &self,
        key: &str,
        value: &str,
        catalog: &Catalog,
    ) -> Result<Chat, String> {
        let mut chat = self.next_chat();
        select(&mut chat, key, value)?;
        catalog.validate(&chat).map(|()| chat)
    }
    /// The effort the next message runs with; `model` is that message's model.
    pub(crate) fn effort(&self, model: &Choice) -> String {
        if self.picks.is_empty() && !matches!(self.state.effort.as_str(), "" | "auto") {
            self.state.effort.clone()
        } else {
            model.default.clone()
        }
    }
    /// Applies a pick to an idle chat on this computer.
    pub(super) fn pick(&mut self, key: &str, value: &str, catalog: &Catalog) {
        let mut next = self.chat.clone();
        let picked = select(&mut next, key, value).and_then(|()| catalog.validate(&next));
        if let Err(e) = picked {
            self.followups.halt();
            self.error = e;
            return;
        }
        let model = catalog.current(&next);
        if self.state.model != model.id {
            self.state.context = None;
            self.state.capacity = model.window;
            self.state.measured = None;
            self.state.estimated = false;
        }
        self.state.model = model.id;
        self.state.effort = model.default;
        self.chat = next
    }
}
impl App {
    /// A choice from the model, effort or mode menu.
    pub(crate) fn pick(&mut self, key: String, mut value: String) -> Task<Msg> {
        let t = self.current();
        // What an agent offers has a name of its own.
        let own = t.chat.connection.profile().is_some() && self.mode_of(&value).is_none();
        if key == "mode" && t.governed() && !own {
            return self.mode_named(&value);
        }
        if key == "model" {
            let q = crate::seek::plain(&value);
            if matches!(
                q.as_str(),
                "auto" | "otomatik" | "automatic" | "default" | "varsayilan"
            ) {
                value = "auto".into();
            } else if t.chat.connection.profile().is_some() {
                if let Some((id, _)) = t.options.model.items.iter().find(|(id, title)| {
                    crate::seek::plain(id) == q || crate::seek::plain(title) == q
                }) {
                    value = id.clone();
                }
            } else if t.ssh.is_some() {
                if let Some(link) = self.ssh_link()
                    && let Some(models) = link
                        .providers
                        .as_array()
                        .and_then(|ps| {
                            ps.iter()
                                .find(|p| p["bin"] == t.chat.connection.provider().bin())
                        })
                        .and_then(|p| p["models"].as_array())
                    && let Some(id) = models.iter().filter_map(|m| m["name"].as_str()).find(|id| {
                        crate::seek::plain(id) == q
                            || crate::seek::plain(&crate::titles::model(id)) == q
                    })
                {
                    value = id.to_owned();
                }
            } else {
                let models = self.library.catalog.models(&t.next_chat());
                if let Some(m) = models.into_iter().find(|m| {
                    crate::seek::plain(&m.id) == q
                        || crate::seek::plain(&crate::titles::model(&m.id)) == q
                }) {
                    value = m.id;
                }
            }
        } else if key == "mode" && t.chat.connection.profile().is_some() {
            let q = crate::seek::plain(&value);
            if let Some((id, _)) = t.options.mode.items.iter().find(|(id, title)| {
                crate::seek::plain(id) == q
                    || crate::seek::plain(title) == q
                    || crate::seek::plain(&crate::lang::say(title)) == q
            }) {
                value = id.clone();
            }
        }
        let kept = self.keep_choice(&key, &value);
        let t = self.current();
        // An agent is asked for the change, and a message is on its way or waits for a copy.
        let sends = t.makes() && t.chat.connection.profile().is_some();
        let read_only_acp =
            t.chat.connection.profile().is_some() && t.ssh.is_some() && !self.ssh_writable();
        if t.busy || sends || read_only_acp || t.ssh.as_ref().is_some_and(Target::asks) {
            self.tab().pick_later(key, value);
            return Task::batch([focus(), kept]);
        }
        self.tab().followups.halt();
        Task::batch([self.apply_pick(key, value), kept])
    }
    fn apply_pick(&mut self, key: String, value: String) -> Task<Msg> {
        let t = self.current();
        if t.chat.connection.profile().is_some() {
            return self.dispatch(Command::Configure(key, value), None);
        }
        if t.ssh.is_some() {
            return self.ssh_pick(key, value);
        }
        let catalog = self.library.catalog.clone();
        self.tab().pick(&key, &value, &catalog);
        focus()
    }
    /// After a turn: what was picked meanwhile, then the next queued message.
    /// Chats behind the open one go on in the same way.
    pub(crate) fn go_on(&mut self) -> Task<Msg> {
        let open = self.active;
        let mut tasks = Vec::new();
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            // The other computer takes nothing while it is asked about Git or still read-only.
            let asks = |s: &Target| s.asks() || t.loading;
            let asked = t.ssh.as_ref().is_some_and(asks);
            let read_only = t.ssh.as_ref().is_some_and(|s| {
                self.ssh
                    .links
                    .get(&s.space)
                    .is_none_or(|l| !l.write || l.pipe.closed())
            });
            if t.busy
                || asked
                || read_only
                || t.makes()
                || (t.picks.is_empty() && !t.followups.ready)
            {
                continue;
            }
            self.active = i;
            self.behind = i != open;
            while !self.current().busy && !self.current().picks.is_empty() {
                let (key, value) = self.tab().picks.remove(0);
                let task = self.apply_pick(key, value);
                // An agent is asked for the change; the rest follows its answer.
                if self.current().busy {
                    tasks.push(task)
                }
            }
            if !self.current().busy && self.current().followups.ready {
                tasks.push(self.dequeue())
            }
        }
        self.active = open;
        self.behind = false;
        tasks.push(self.send_brought());
        tasks.push(self.send_later());
        Task::batch(tasks)
    }
}
