//! Which chats are at work outside of Ortak, and where an answer came that the
//! user has not seen. The list knows both before a chat is opened, so a press on
//! a chat moves no row.
use crate::{
    app::{App, Msg, Page, Tab},
    notes,
    stand::Crew,
};
use huddlemux_core::{index::Lively, time};
use iced::Task;
use std::collections::HashMap;

struct Log {
    last: i64,
    runs: bool,
    /// Sub-agents that work, and since when.
    agents: usize,
    since: Option<i64>,
}
/// A chat by its tab, by its key, or by both.
pub(crate) type Who = (Option<u64>, Option<String>);

pub(crate) struct Live {
    /// The chats that were written to lately, by their key.
    logs: HashMap<String, Log>,
    /// Up to when the user has seen a chat, or was told of its answers.
    told: HashMap<String, i64>,
    /// What was answered before Ortak started is no news.
    since: i64,
    order: Ranks,
    /// When nothing went on any more in a chat that this window worked on. The logs of what
    /// was stopped end in the middle and look as if it still ran.
    over: HashMap<String, i64>,
}
impl Default for Live {
    fn default() -> Self {
        Self {
            logs: HashMap::new(),
            told: HashMap::new(),
            since: time::now(),
            order: Ranks::default(),
            over: HashMap::new(),
        }
    }
}
/// The last line of a log can be written a moment after its program was stopped.
const SLACK: i64 = 5;
pub(crate) fn same(a: &Who, b: &Who) -> bool {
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
            let over = self
                .over
                .get(&key)
                .is_some_and(|at| log.last <= *at + SLACK);
            let crew = if over { Default::default() } else { log.crew };
            let log = Log {
                last: log.last,
                runs: log.end.runs && !over,
                agents: crew.agents,
                since: crew.since,
            };
            self.logs.insert(key, log);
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
    /// Sub-agents of a chat that work after its answer.
    pub(crate) fn crew(&self, key: &str) -> Option<Crew> {
        let log = self.logs.get(key).filter(|log| log.agents > 0)?;
        let seconds = log.since.map_or(0, |at| (time::now() - at).max(0) as u64);
        Some(Crew {
            agents: log.agents,
            seconds,
            apart: 0,
        })
    }
    pub(crate) fn works(&self, key: &str) -> bool {
        self.logs
            .get(key)
            .is_some_and(|log| log.runs || log.agents > 0)
    }
    /// This window has the chat open, and nothing goes on in it now.
    pub(super) fn rests(&mut self, key: &str, now: i64) {
        match self.over.get_mut(key) {
            Some(at) => *at = now,
            None => drop(self.over.insert(key.to_owned(), now)),
        }
    }
    pub(crate) fn last(&self, key: &str) -> Option<i64> {
        self.logs.get(key).map(|log| log.last)
    }
    pub(super) fn ranks(&mut self, all: &[Who]) -> Vec<usize> {
        self.order.of(all)
    }
}
/// Chats at work in the order they began.
#[derive(Default)]
pub(crate) struct Ranks(Vec<Who>);
impl Ranks {
    /// Their places: each keeps its own until it is done.
    pub(crate) fn of(&mut self, all: &[Who]) -> Vec<usize> {
        self.0.retain(|old| all.iter().any(|who| same(old, who)));
        let place = |who: &Who| {
            let old = self.0.iter().position(|old| same(old, who));
            let at = old.unwrap_or(self.0.len());
            match old {
                Some(at) => self.0[at] = who.clone(),
                None => self.0.push(who.clone()),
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
    /// What was stopped here leaves a log that ends in the middle and looks as if it still ran.
    pub(super) fn settle_logs(&mut self, now: i64) {
        // Commands in the background write nothing into the log of the chat.
        let rests = |t: &Tab| !(t.busy || t.runs_there() || t.makes() || t.goes_on_after());
        let ours = |t: &&Tab| t.worker.is_some() && t.log.is_none() && rests(t);
        for t in self.tabs.iter().filter(ours) {
            if let Some(key) = notes::key(&t.chat) {
                self.live.rests(&key, now)
            }
        }
    }
    /// The chat is closed, and its assistant with all that still worked for it ends too.
    pub(crate) fn closes_log(&mut self, i: usize) {
        let t = &self.tabs[i];
        let ours = t.worker.is_some() && t.log.is_none() && t.ssh.is_none();
        if let Some(key) = notes::key(&t.chat).filter(|_| ours) {
            self.live.rests(&key, time::now());
            // The logs are only told again when something is written.
            if let Some(log) = self.live.logs.get_mut(&key) {
                (log.runs, log.agents) = (false, 0)
            }
        }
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
        fresh.retain(|key| Some(key) != here.as_ref() && !self.automatic(key));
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
