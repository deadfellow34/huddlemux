//! The sub-agents of a chat that goes on in a terminal. They stand in the last turn,
//! and what still works moves on to the next one.
use crate::{
    app::{Doc, Tab},
    story::Kind,
    turn::{Attempt, Phase},
};
use huddlemux_core::agents::Agent;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Crew {
    rows: Vec<Agent>,
    /// The turn that shows them.
    home: Option<u64>,
    /// Those that have ended and stand in an earlier turn.
    stayed: HashSet<u64>,
}

impl Tab {
    /// This turn shows sub-agents that a terminal runs.
    pub(crate) fn shows_crew(&self, turn: u64) -> bool {
        let home = self.log.as_ref().and_then(|log| log.crew.home);
        home == Some(turn)
    }
    /// One of them works, maybe after the turn that began it.
    pub(crate) fn crew_works(&self) -> bool {
        let rows = self.log.iter().flat_map(|log| &log.crew.rows);
        rows.into_iter().any(|a| a.status.live())
    }
    /// Shows them where the chat stands now, with the news when there is any.
    pub(crate) fn crew(&mut self, news: Option<Vec<Agent>>) {
        let Some(crew) = self.log.as_mut().map(|log| &mut log.crew) else {
            return;
        };
        let was = crew.home;
        let mut rows = news.unwrap_or_else(|| std::mem::take(&mut crew.rows));
        // The news name them all again. Only one that was woken comes along.
        rows.retain(|row| row.status.live() || !crew.stayed.contains(&row.number));
        for row in &rows {
            crew.stayed.remove(&row.number);
        }
        let last = self.docs.last().and_then(|d| Some(d.attempt.as_ref()?.id));
        let mut seen = None;
        if let Some(was) = was.filter(|_| was != last) {
            seen = self.move_on(was, &mut rows)
        }
        if !rows.is_empty() {
            let home = last.unwrap_or_else(|| self.room());
            if let Some(was) = was {
                let moved: Vec<_> = rows.iter().map(|a| (was, a.number)).collect();
                self.aides.moved(&moved, home)
            }
            if let Some(d) = self.docs.last_mut() {
                d.agents(rows.clone());
                if let (Some(a), Some((open, selected))) = (&mut d.attempt, seen) {
                    (a.roster_open, a.selected) = (open, selected)
                }
            }
            if let Some(log) = &mut self.log {
                log.crew.home = Some(home)
            }
        }
        // The chat itself is silent while it waits for them.
        let heard = rows.iter().filter(|a| a.status.live());
        let heard = heard.map(|a| a.updated).max();
        if let Some(a) = self.attempt() {
            a.last_event = a.last_event.max(heard)
        }
        if let Some(log) = &mut self.log {
            log.crew.rows = rows
        }
    }
    /// Takes the rows out of the turn they stood in, and tells how they were shown.
    /// Those that ended before another question stay there.
    fn move_on(&mut self, turn: u64, rows: &mut Vec<Agent>) -> Option<(bool, Option<u64>)> {
        let of = |d: &Doc| d.attempt.as_ref().is_some_and(|a| a.id == turn);
        let i = self.docs.iter().rposition(of)?;
        let asked = self.docs[i..].iter().any(|d| d.user);
        let old = self.docs[i].attempt.as_mut()?;
        let stayed = &mut self.log.as_mut()?.crew.stayed;
        rows.retain(|row| {
            let Some(k) = old.agents.iter().position(|a| a.number == row.number) else {
                return true;
            };
            let stays = asked && !row.status.live();
            if stays {
                stayed.insert(row.number);
                old.agents[k] = row.clone()
            } else {
                old.agents.remove(k);
            }
            !stays
        });
        let shown = (old.roster_open, old.selected);
        let bare = old.agents.is_empty() && old.steps.is_empty() && old.failure.is_none();
        let only = self.docs[i].pieces.iter().all(|p| p.kind == Kind::Agents);
        if bare && only && !self.docs[i].pieces.is_empty() {
            // Nothing else was said in it.
            self.docs.remove(i);
            self.response = self.response.map(|at| at - usize::from(at > i));
            self.reflow()
        }
        Some(shown)
    }
    /// A place under the last answer. What comes from the archive has no turn of
    /// its own that could show them.
    fn room(&mut self) -> u64 {
        self.turn += 1;
        let connection = self.chat.connection;
        let mut turn = Attempt::queued(self.turn, self.turn, connection, String::new(), None, None);
        turn.end = Some(turn.start);
        turn.status = Phase::Complete;
        // It holds nothing but the list.
        turn.expanded = Some(true);
        let mut doc = Doc::new(false, String::new());
        doc.attempt = Some(Box::new(turn));
        self.add_doc(doc);
        self.turn
    }
    /// Nobody looks after them any more.
    pub(super) fn leave_crew(&mut self) {
        let home = self.log.as_ref().and_then(|log| log.crew.home);
        // What a command has started goes on, and is found again by who comes next.
        let rows = self.log.iter().flat_map(|log| &log.crew.rows);
        let apart = rows.filter(|row| row.outside && row.status.live());
        let mut apart: Vec<_> = apart.cloned().collect();
        if let Some(turn) = home.filter(|_| !apart.is_empty()) {
            self.move_on(turn, &mut apart);
        }
        if let Some(turn) = home.and_then(|id| self.turn(id)) {
            turn.agents.iter_mut().for_each(Agent::lost)
        }
    }
}

#[cfg(test)]
mod tests;
