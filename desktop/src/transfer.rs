//! A chat goes on with another assistant. Session IDs of a provider never cross to
//! another one, only what the user picked from the messages.
mod form;

use crate::{
    app::{App, Doc, Msg, Tab, focus},
    branch::Start,
};
use huddlemux_core::{chat::Chat, connection::Connection, handoff::Transfer};
use iced::Task;
use std::{borrow::Cow, path::PathBuf};

/// What the form shows before a chat goes on with another assistant.
pub struct Change {
    pub plan: Transfer,
    /// The new chat works in this folder, because the old one is gone.
    pub(crate) dir: Option<PathBuf>,
    /// The exact text that is added, instead of the messages.
    exact: bool,
    /// Messages there was no room for.
    pub(crate) unfit: usize,
    /// The new chat begins at an earlier message, with the same assistant (branch.rs).
    start: Option<Start>,
    /// The form has put the message that failed into the box.
    brought: bool,
}
impl Change {
    /// The new chat takes the place of the open one.
    pub(crate) fn begins_instead(&self) -> bool {
        self.start.as_ref().is_some_and(|s| s.instead)
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Act {
    /// Takes one message along, or leaves it.
    Toggle(usize),
    All(bool),
    Exact(bool),
    /// Goes to the other assistant, with the messages or without.
    Go(bool),
}

impl Doc {
    /// What another assistant gets to read of a message.
    pub(crate) fn handed(&self) -> Cow<'_, str> {
        match self.proposal() {
            None => Cow::Borrowed(&self.raw),
            Some(plan) if self.raw.is_empty() => Cow::Borrowed(&plan.text),
            Some(plan) => Cow::Owned(format!("{}\n\n{}", self.raw, plan.text)),
        }
    }
}
impl Tab {
    /// Closes the form and leaves the chat as it was. False when there was none.
    pub(crate) fn leave_transfer(&mut self) -> bool {
        let Some(change) = self.transfer.take() else {
            return false;
        };
        if change.brought {
            self.draft = Default::default();
            self.unload();
        }
        true
    }
}
impl App {
    pub fn switch_provider(&mut self, to: Connection) -> Task<Msg> {
        self.menu = None;
        if to == self.current().chat.connection {
            return focus();
        }
        self.hand_on(to, None)
    }
    /// The same after a message that got no answer. It waits in the box over there, so it
    /// is not among the messages that were already said.
    pub(crate) fn relieve(
        &mut self,
        to: Connection,
        dir: Option<PathBuf>,
        input: u64,
    ) -> Task<Msg> {
        let t = self.tab();
        let asked = t.docs.iter().position(|d| d.user && d.input == Some(input));
        let left = asked.filter(|i| {
            let answer = t.docs.get(i + 1);
            answer.is_none_or(|d| d.raw.trim().is_empty() && d.proposal().is_none())
        });
        let empty = t.draft.text().trim().is_empty() && !t.laden();
        let left = left.filter(|_| empty && !t.busy && !t.loading && !t.waiting());
        if let Some(i) = left {
            let raw = t.docs[i].raw.clone();
            t.take_back(&raw);
            t.pictures = t.docs[i].pictures.clone()
        }
        self.menu = None;
        self.offer(to, dir, left, None)
    }
    /// Offers a new chat that goes on with this one, with another assistant or in another
    /// folder.
    pub(crate) fn hand_on(&mut self, to: Connection, dir: Option<PathBuf>) -> Task<Msg> {
        self.offer(to, dir, None, None)
    }
    /// What the same assistant gets to read of this chat where it cannot open it.
    pub(crate) fn quotes(&mut self) -> Option<Change> {
        if self.current().docs.is_empty() {
            return None;
        }
        let _ = self.offer(self.current().chat.connection, None, None, None);
        self.tab().transfer.take()
    }
    /// Offers the messages before a point of this chat to a new one.
    pub(crate) fn quote_before(&mut self, start: Start) -> Task<Msg> {
        self.offer(self.current().chat.connection, None, None, Some(start))
    }
    /// `left` is a message that does not go along.
    fn offer(
        &mut self,
        to: Connection,
        dir: Option<PathBuf>,
        left: Option<usize>,
        start: Option<Start>,
    ) -> Task<Msg> {
        let t = self.current();
        if t.busy || t.loading || t.waiting() {
            self.tab().error =
                "Asistanı değiştirmek için önce yanıtın bitmesini bekle veya durdur.".into();
            return Task::none();
        }
        // Without a name the provider picks its own model.
        let (model, capacity) = if t.ssh.is_some() {
            let provider = self
                .ssh_link()
                .and_then(|l| l.providers.as_array())
                .and_then(|rows| rows.iter().find(|v| v["bin"] == to.provider().bin()));
            (
                provider
                    .and_then(|p| p["default"].as_str())
                    .unwrap_or_default()
                    .to_owned(),
                provider
                    .and_then(|p| p["window"].as_u64())
                    .filter(|n| *n > 0),
            )
        } else {
            let target = self.fresh_chat(to, t.chat.cwd.clone());
            let choice = self.library.catalog.current(&target);
            let known = to.profile().is_none() && choice.id != "otomatik" && start.is_none();
            (if known { choice.id } else { String::new() }, choice.window)
        };
        let t = self.tab();
        let most = start.as_ref().map_or(t.docs.len(), |s| s.count);
        let texts = t.docs.iter().take(most).enumerate();
        let texts = texts.map(|(i, d)| match left {
            Some(n) if n == i => (d.user, Cow::Borrowed("")),
            _ => (d.user, d.handed()),
        });
        let texts: Vec<_> = texts.collect();
        let written = start.as_ref().map(Start::written);
        let own = t.draft.text().len();
        let draft = written.unwrap_or_else(|| own + t.along.size(own));
        let plan = Transfer::preview(to, model, capacity, draft, texts.len(), |i| {
            (texts[i].0, texts[i].1.as_ref())
        });
        let written = texts.iter().filter(|(_, text)| !text.trim().is_empty());
        let taken = plan.excerpts.len() + plan.guarded;
        let unfit = written.count().saturating_sub(taken);
        t.transfer = Some(Change {
            plan,
            dir,
            exact: false,
            unfit,
            start,
            brought: left.is_some(),
        });
        if t.chat.id.is_none() && t.docs.is_empty() {
            return self.apply_transfer(false);
        }
        Task::none()
    }
    /// `id` is the chat the form was open for.
    pub(crate) fn transfer_act(&mut self, id: u64, act: Act) -> Task<Msg> {
        if self.current().id != id {
            return Task::none();
        }
        if let Act::Go(include) = act {
            return self.apply_transfer(include);
        }
        if let Some(change) = &mut self.tab().transfer {
            let rows = &mut change.plan.excerpts;
            match act {
                Act::Toggle(i) => {
                    if let Some(row) = rows.get_mut(i) {
                        row.selected ^= true
                    }
                }
                Act::All(on) => rows.iter_mut().for_each(|row| row.selected = on),
                Act::Exact(on) => change.exact = on,
                Act::Go(_) => {}
            }
            change.plan.rebuild()
        }
        Task::none()
    }
    fn apply_transfer(&mut self, include: bool) -> Task<Msg> {
        let old = self.tab();
        if old.busy || old.loading || old.waiting() {
            return Task::none();
        }
        let ready = |change: &mut Change| !include || change.plan.count > 0;
        let Some(change) = old.transfer.take_if(ready) else {
            return Task::none();
        };
        if let Some(start) = change.start {
            return self.branch_quoted(start, include.then_some(change.plan));
        }
        // The other assistant takes over what waited for the quota.
        old.due = None;
        let dir = change.dir.unwrap_or_else(|| old.chat.cwd.clone());
        let change = change.plan;
        let (far, thinking) = (old.ssh.is_some(), old.chat.thinking);
        let mut chat = match far {
            true => Chat::at(change.to, dir, None).expect("new chat"),
            false => self.fresh_chat(change.to, dir),
        };
        chat.thinking = thinking;
        self.serial += 1;
        let mut next = Tab::new(self.serial, chat, "Yeni sohbet".into());
        let old = self.tab();
        next.ssh = old.ssh.as_ref().map(|s| crate::ssh::Target {
            space: s.space.clone(),
            ..Default::default()
        });
        std::mem::swap(&mut next.draft, &mut old.draft);
        (next.pictures, next.along) = old.unload();
        std::mem::swap(&mut next.git, &mut old.git);
        std::mem::swap(&mut next.patch, &mut old.patch);
        next.show_hud = old.show_hud;
        next.wrap = old.wrap;
        if old.welcome() {
            next.place = old.place
        }
        if include {
            // The first message starts with the carried text, so the title the
            // assistant derives from it would say nothing.
            next.title = old.title.clone();
            next.named = true;
            for e in change.excerpts.iter().filter(|e| e.selected) {
                next.add_doc(Doc::new(e.user, e.text.clone()));
            }
            next.carry = Some(change);
        }
        let lives = |a: &crate::turn::Attempt| a.agents.iter().any(|x| x.status.live());
        let crew = |d: &Doc| d.attempt.as_deref().is_some_and(lives);
        // What still runs for the old chat would end with it.
        let runs = !old.chores().is_empty() || old.docs.iter().any(crew);
        if old.followups.queue.rows().is_empty() && !runs {
            *old = next;
        } else {
            old.followups.queue.pause();
            self.active = self.tabs.len();
            self.tabs.push(next)
        }
        self.activate()
    }
}

#[cfg(test)]
mod tests;
