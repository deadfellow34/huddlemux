//! Which chats are at work outside of Ortak, and where an answer came that the
//! user has not seen. The list knows both before a chat is opened, so a press on
//! a chat moves no row.
use crate::{
    app::{App, Msg, Page, Tab},
    notes,
};
use huddlemux_core::{index::Lively, time};
use iced::Task;
use std::collections::HashMap;

struct Log {
    last: i64,
    runs: bool,
}
/// A chat by its tab, by its key, or by both.
pub(super) type Who = (Option<u64>, Option<String>);

pub(crate) struct Live {
    /// The chats that were written to lately, by their key.
    logs: HashMap<String, Log>,
    /// Up to when the user has seen a chat, or was told of its answers.
    told: HashMap<String, i64>,
    /// What was answered before Ortak started is no news.
    since: i64,
    /// Chats at work in the order they began.
    order: Vec<Who>,
}
impl Default for Live {
    fn default() -> Self {
        Self {
            logs: HashMap::new(),
            told: HashMap::new(),
            since: time::now(),
            order: Vec::new(),
        }
    }
}
fn same(a: &Who, b: &Who) -> bool {
    a.0.is_some() && a.0 == b.0 || a.1.is_some() && a.1 == b.1
}
impl Live {
    /// Takes over what the logs say. Gives the chats with a new answer.
    fn hear(&mut self, all: Vec<(String, Lively)>) -> Vec<String> {
        let mut fresh = Vec::new();
        self.logs.clear();
        for (key, log) in all {
            let told = self.told.get(&key).copied().unwrap_or(self.since);
            if let Some(at) = log.end.answered.filter(|at| *at > told) {
                self.told.insert(key.clone(), at);
                fresh.push(key.clone())
            }
            let (last, runs) = (log.last, log.end.runs);
            self.logs.insert(key, Log { last, runs });
        }
        fresh
    }
    fn seen(&mut self, key: String, now: i64) {
        let at = self.told.entry(key).or_insert(now);
        *at = now.max(*at)
    }
    pub(super) fn runs(&self, key: &str) -> bool {
        self.logs.get(key).is_some_and(|log| log.runs)
    }
    pub(super) fn last(&self, key: &str) -> Option<i64> {
        self.logs.get(key).map(|log| log.last)
    }
    /// The places of the chats at work: each keeps its own until it is done.
    pub(super) fn ranks(&mut self, all: &[Who]) -> Vec<usize> {
        self.order
            .retain(|old| all.iter().any(|who| same(old, who)));
        let place = |who: &Who| {
            let old = self.order.iter().position(|old| same(old, who));
            let at = old.unwrap_or(self.order.len());
            match old {
                Some(at) => self.order[at] = who.clone(),
                None => self.order.push(who.clone()),
            }
            at
        };
        all.iter().map(place).collect()
    }
}

impl App {
    /// A terminal works on the chat of this tab. While the tab is still empty its
    /// log is not followed yet.
    pub(super) fn works_there(&self, t: &Tab) -> bool {
        let opening = t.log.is_none() && t.docs.is_empty() && !t.busy && t.ssh.is_none();
        let key = || notes::key(&t.chat);
        t.runs_there() || opening && key().is_some_and(|key| self.live.runs(&key))
    }
    /// Marks the chats in which an answer came while the user was elsewhere.
    pub(crate) fn hear_logs(&mut self, all: Vec<Lively>) -> Task<Msg> {
        let rows = &self.library.rows;
        let named = all.into_iter().filter_map(|log| {
            let own = |path: &&std::path::PathBuf| **path == log.path;
            let row = rows
                .iter()
                .find(|r| r.chat.source.as_ref().is_some_and(|p| own(&p)))?;
            Some((row.key.clone(), log))
        });
        let named = named.collect();
        let here = Some(self.current()).filter(|t| t.ssh.is_none() && self.page == Page::Chat);
        let here = here.and_then(|t| notes::key(&t.chat));
        let mut fresh = self.live.hear(named);
        fresh.retain(|key| Some(key) != here.as_ref());
        for key in &fresh {
            self.notes.mark(key, true)
        }
        self.filter();
        if fresh.is_empty() {
            return Task::none();
        }
        self.save_notes()
    }
    /// What stands in front of the user counts as seen.
    pub(crate) fn see_chat(&mut self) {
        let t = self.current();
        if self.focused
            && self.page == Page::Chat
            && t.ssh.is_none()
            && let Some(key) = notes::key(&t.chat)
        {
            self.live.seen(key, time::now())
        }
    }
}

#[cfg(test)]
mod tests;
