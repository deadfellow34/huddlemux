//! Turns whose record this window does not have from its own work: those of a chat over SSH,
//! and those of a chat that was opened again.
use super::{Act, At, Kept, Touched, way::There, way::read};
use crate::{
    app::{App, Doc, Msg, Tab, blocking},
    reader::ground,
    ssh::Link,
    toast::Toast,
    turn::Attempt,
};
use huddlemux_core::{model::safe_id, remote::bridge::turns::FEATURE, time, turns::Turn};
use iced::Task;
use serde_json::{Value, json};
use std::path::Path;

/// Turns of a chat that are looked for on the disk.
const TURNS: usize = 60;
/// The assistant writes the time of a message, which can be a little before the first look at
/// the files.
const SLACK: i64 = 2;
const STRANGE: &str = "Uzak bilgisayar değişen dosyaları okunamayan bir biçimde gönderdi.";

impl Tab {
    /// The answer is there, and the host names what it changed.
    pub(crate) fn changed_there(&mut self, v: &Value) {
        let turn = self.turn;
        if let (Some(s), Some(id)) = (&mut self.ssh, v["turn"].as_str().filter(|id| safe_id(id))) {
            s.touched = Some((turn, id.to_owned()))
        }
    }
    /// What the turns of this chat changed, for those answers that do not know it yet. Each
    /// belongs to the answer whose message came while it ran.
    fn turns_found(&mut self, turns: Vec<Turn>, kept: &Kept, dir: Option<&Path>) {
        let touched = |mut turn: Turn| {
            if let Some(dir) = dir {
                turn.dir = dir.to_owned()
            }
            let kept = turn.kept.then(|| kept.clone());
            Touched::of(turn, kept)
        };
        let mut turns = turns;
        turns.sort_by(|a, b| a.id.cmp(&b.id));
        self.turns_renewed(&mut turns);
        let mut found = Vec::new();
        for a in self
            .docs
            .iter_mut()
            .filter_map(|d| d.attempt.as_deref_mut())
            .filter(|a| a.touched.is_none())
        {
            let Some(at) = a.started.and_then(|at| belongs(&turns, a, at)) else {
                continue;
            };
            let turn = turns.remove(at);
            found.push((turn.began, turn.ended));
            a.touched = Some(Box::new(touched(turn)))
        }
        // A message that came into a running answer begins another one here. The record of
        // both is that of the first.
        for d in self.docs.iter_mut().filter(|d| d.did.is_empty()) {
            let new = d.attempt.as_ref().filter(|a| a.touched.is_none());
            let within = |at: i64| found.iter().any(|(from, to)| (*from..=*to).contains(&at));
            if new.and_then(|a| a.started).is_some_and(within) {
                d.did.push(Touched::default())
            }
        }
        // What the assistant did by itself has no message of its own in the log.
        for turn in turns {
            let began = |d: &Doc| d.attempt.as_ref().and_then(|a| a.started).or(d.at);
            let before = |d: &Doc| began(d).is_some_and(|at| at <= turn.began + SLACK);
            if let Some(at) = self.docs.iter().rposition(before) {
                self.docs[at].did.push(touched(turn))
            }
        }
    }
    /// Takes those turns out that somebody here has already. Another window can have taken
    /// files of them back.
    fn turns_renewed(&mut self, turns: &mut Vec<Turn>) {
        for d in &mut self.docs {
            let own = d.attempt.as_deref_mut();
            let own = own.and_then(|a| a.touched.as_deref_mut());
            for known in own.into_iter().chain(&mut d.did) {
                let at = turns.iter().position(|turn| turn.id == known.id);
                if let Some(at) = at.filter(|_| !known.id.is_empty()) {
                    known.back = turns.remove(at).back
                }
            }
        }
    }
}
/// The turn that ran at this time.
fn belongs(turns: &[Turn], a: &Attempt, at: i64) -> Option<usize> {
    let ran = |turn: &Turn| turn.began - SLACK <= at && at <= turn.ended + SLACK;
    let mut found = (0..turns.len()).filter(|i| ran(&turns[*i]));
    // Two short ones after each other: the end tells them apart.
    let away = |i: &usize| a.ended.map_or(0, |end| (turns[*i].ended - end).abs());
    let first = found.next()?;
    Some(found.fold(
        first,
        |best, i| if away(&i) < away(&best) { i } else { best },
    ))
}
impl App {
    /// The connection of this chat.
    pub(super) fn link_to(&self, tab: &Tab) -> Option<&Link> {
        self.ssh.links.get(&tab.ssh.as_ref()?.space)
    }
    fn asks_turns(&self, tab: &Tab) -> Option<There> {
        let link = self.link_to(tab)?;
        let able = link.knows(FEATURE) && !link.pipe.closed();
        able.then(|| There::of(link))
    }
    /// The files of the answer that has just ended. An older host names none, and then the card
    /// has only their number.
    pub(crate) fn asks_touched(&mut self, id: u64) -> Task<Msg> {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some((turn, name)) = tab.ssh.as_mut().and_then(|s| s.touched.take()) else {
            return Task::none();
        };
        let tab = self.tabs.iter().find(|t| t.id == id);
        let Some(there) = tab.and_then(|tab| self.asks_turns(tab)) else {
            return Task::none();
        };
        let at = At { tab: id, turn };
        let ask = move || {
            let told = there.ask(json!({"action":"show","turn":name}))?;
            read(&told, Turn::read).map(Box::new).ok_or(STRANGE.into())
        };
        blocking(ask, move |turn| Act::Told(at, turn).into())
    }
    pub(super) fn told_there(&mut self, at: At, turn: Result<Box<Turn>, String>) -> Task<Msg> {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == at.tab) else {
            return Task::none();
        };
        let Some(space) = tab.ssh.as_ref().map(|s| s.space.clone()) else {
            return Task::none();
        };
        let turn = match turn {
            Ok(turn) => Turn {
                dir: ground(&space),
                ..*turn
            },
            // It stands in the menu of the answer, like the reasons on this computer.
            Err(why) => Turn {
                unknown: why,
                ..Turn::default()
            },
        };
        let kept = turn.kept.then_some(Kept::There);
        tab.learn(at.turn, Touched::of(turn, kept));
        Task::none()
    }
    /// Looks for the turns of a chat that was opened again, on whichever computer it is.
    pub(crate) fn finds_turns(&self, id: u64) -> Task<Msg> {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return Task::none();
        };
        // Nothing is asked before the page is whole, or for answers that did nothing.
        let mut answers = tab.docs.iter().filter_map(|d| d.attempt.as_deref());
        let new = !tab.loading && answers.any(|a| a.observed && a.touched.is_none());
        let session = tab.chat.id.clone().filter(|_| !tab.chat.connection.api());
        let Some(session) = session.filter(|_| new) else {
            return Task::none();
        };
        let bin = tab.chat.connection.provider().bin().to_owned();
        let known = move |turns| Act::Known(id, turns).into();
        if tab.ssh.is_none() {
            let (records, dir) = (self.records.clone(), tab.chat.cwd.clone());
            let list = move || {
                let shelf = records.shelf();
                shelf.map_or(vec![], |shelf| shelf.list(&dir, (&bin, &session), TURNS))
            };
            return blocking(list, known);
        }
        let Some(there) = self.asks_turns(tab) else {
            return Task::none();
        };
        let list = move || {
            let ask = json!({"action":"list","provider":bin,"chat":session});
            let told = there.ask(ask).unwrap_or_default();
            let rows = told["turns"].as_array().map_or(&[][..], Vec::as_slice);
            // The times in the window are those of its own clock.
            let there = told["now"].as_i64().filter(|at| time::plausible(*at));
            let ahead = there.map_or(0, |there| there - time::now());
            let turns = rows.iter().filter_map(|v| read(v, Turn::read));
            let here = |turn: Turn| Turn {
                began: turn.began - ahead,
                ended: turn.ended - ahead,
                ..turn
            };
            turns.map(here).collect()
        };
        blocking(list, known)
    }
    pub(super) fn turns_known(&mut self, id: u64, turns: Vec<Turn>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        match tab.ssh.as_ref().map(|s| ground(&s.space)) {
            Some(ground) => tab.turns_found(turns, &Kept::There, Some(&ground)),
            None => tab.turns_found(turns, &Kept::Shelf, None),
        }
    }
    /// The program on the computer of the open chat is too old to tell more than a number.
    pub(crate) fn no_far_turns(&self) -> bool {
        self.ssh_link().is_some_and(|link| !link.knows(FEATURE))
    }
    /// Nothing can be taken back on another computer without the right to write there.
    pub(super) fn may_take_back(&self, tab: &Tab) -> bool {
        tab.ssh.is_none()
            || self
                .link_to(tab)
                .is_some_and(|l| l.write && !l.pipe.closed())
    }
    pub(crate) fn refuses_back(&mut self, tab: u64) -> Option<Task<Msg>> {
        let there = self.tabs.iter().find(|t| t.id == tab)?;
        let why = match self.link_to(there).filter(|link| !link.pipe.closed()) {
            _ if there.ssh.is_none() => return None,
            None => "Önce yeniden bağlan.",
            Some(link) if !link.write => "Önce mesaj kutusunun üstünden yazmayı aç.",
            Some(_) => return None,
        };
        Some(self.toast(Toast::error(why)))
    }
}

#[cfg(test)]
mod tests;
