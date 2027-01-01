//! What a computer tells of the chats that have a tab here. The tab says itself how its own
//! answers end. What came from another window, a terminal or a phone is known only by the
//! list, and marks a tab that the user does not look at.
use super::*;
use crate::stand::Stand;

/// So many lists may still tell of the last answer of a tab. The first one can have been on
/// its way when the answer ended.
const OWN: u8 = 4;

/// The last answer of the tab with this chat.
#[derive(Clone, Copy)]
pub(super) struct Own {
    turn: u64,
    left: u8,
}
impl Own {
    fn new(turn: u64) -> Self {
        Self { turn, left: OWN }
    }
    fn next(known: Option<Self>, t: &Tab) -> Self {
        let works = t.busy || t.goes_on_after();
        match known.filter(|own| own.turn == t.turn) {
            Some(own) if !works => own.older(),
            // In a chat that was only opened, nothing is an answer of the tab.
            None if !works && t.turn == 0 => Self { turn: 0, left: 0 },
            _ => Self::new(t.turn),
        }
    }
    /// One more list has come since.
    fn older(self) -> Self {
        Self {
            left: self.left.saturating_sub(1),
            ..self
        }
    }
}
impl Others {
    /// The tab is closed. What the user has read in it is not new when the list tells of it.
    fn closes(&mut self, t: &Tab, chat: Want) {
        // Nor has the user read what somebody still writes there.
        match t.fresh || t.unread || t.runs_there() {
            true => self.own.remove(&chat),
            false => self.own.insert(chat, Own::new(t.turn)),
        };
    }
    /// Marks the tabs in which something is new. `looks` is the one that the user sees.
    pub(super) fn reach(&mut self, id: &str, tabs: &mut [Tab], looks: Option<u64>) {
        let before = std::mem::take(&mut self.own);
        for r in &self.rows {
            let space = format!("{id}#{}", r.chat.project);
            let tab = tabs.iter_mut().find(|t| r.chat.is(t, &space));
            let known = before.get(&r.chat).copied();
            let own = match &tab {
                Some(t) => Own::next(known, t),
                // Its tab was closed, and the user had read the last answer.
                None => match known.map(Own::older).filter(|own| own.left > 0) {
                    Some(own) => own,
                    None => continue,
                },
            };
            self.own.insert(r.chat.clone(), own);
            let failed = self.failed(r);
            if !failed && !self.news(r) {
                continue;
            }
            // What a tab says already is more than the list knows.
            let told =
                |t: &Tab| matches!(t.how(), Some(Stand::Waits | Stand::Failed | Stand::Ready));
            let behind = |t: &&mut Tab| own.left == 0 && looks != Some(t.id) && !told(t);
            if let Some(t) = tab.filter(behind) {
                (t.fresh, t.unread) = (!failed, failed)
            }
            if let Some(at) = r.answered.max(r.failed) {
                self.seen.insert(r.chat.clone(), at);
            }
        }
    }
}
impl App {
    /// A chat of the list is opened. What was answered until now is in it.
    pub(in crate::ssh) fn meets(&mut self, id: u64) {
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let space = t.ssh.as_ref().map_or("", |s| &s.space);
        let of = space.rsplit_once('#').map_or("", |(of, _)| of);
        let Some(others) = self.ssh.chats.of.get_mut(of) else {
            return;
        };
        let row = others.rows.iter().find(|r| r.chat.is(t, space));
        if let Some((r, at)) = row.and_then(|r| Some((r, r.answered.max(r.failed)?))) {
            others.seen.insert(r.chat.clone(), at);
        }
    }
    /// Before a tab is closed.
    pub(crate) fn parts_with(&mut self, i: usize) {
        let t = &self.tabs[i];
        let Some((of, project)) = t.ssh.as_ref().and_then(|s| s.space.rsplit_once('#')) else {
            return;
        };
        let chat = t.listed_id().map(|session| Want {
            conn: t.chat.connection,
            project: project.into(),
            session: session.into(),
        });
        if let Some((others, chat)) = self.ssh.chats.of.get_mut(of).zip(chat) {
            others.closes(t, chat)
        }
    }
}
