//! What goes on after an answer from another computer: sub-agents that still work there, and
//! what the assistant says by itself when one of them is done. The program there keeps the
//! assistant for as long as that takes, if it knows of this window that it listens.
use super::*;
use crate::turn::Attempt;
use huddlemux_core::{
    chores::{Chore, MAX},
    remote::bridge::{END_AGENT, OWN_TURNS},
};
use std::time::{Duration, Instant};

/// How the host says that the chat stands after its answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Beside {
    #[default]
    Nothing,
    /// Something still works, or the assistant may be about to speak of it.
    Works,
    /// The assistant has begun to say something and waits to be heard.
    Speaks,
}
impl Beside {
    pub(super) fn of(poll: &Value) -> Self {
        match poll["beside"].as_str() {
            Some("works") => Self::Works,
            Some("speaks") => Self::Speaks,
            _ => Self::Nothing,
        }
    }
}
/// How far the window knew the last answer before it sent the next message. The host may say
/// no to that message, and then all goes on as it was.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Resting {
    offset: usize,
    changed: usize,
    seen: (u64, bool),
    beside: Beside,
}

impl Link {
    /// The program there does not end what still works when the next message comes.
    pub(super) fn keeps_crews(&self) -> bool {
        self.knows(OWN_TURNS)
    }
}
impl Target {
    /// The sub-agents of the last answer go on there, whatever is sent next.
    pub(crate) fn keeps_crew(&self) -> bool {
        self.hears && !self.lost && self.beside != Beside::Nothing
    }
    /// The host is asked again and again, so what it told of its commands still counts.
    pub(crate) fn tells_of_commands(&self, busy: bool) -> bool {
        !self.lost && (busy || self.beside != Beside::Nothing)
    }
}
/// One command that runs there. The clocks of two computers differ, so only its age is told.
fn chore(v: &Value, known: &[Chore]) -> Option<Chore> {
    let id = get(v, "id");
    let sound = id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
    let old = known.iter().find(|c| c.id == id);
    let began = Instant::now().checked_sub(Duration::from_secs(number(v, "age")));
    sound.then(|| Chore {
        title: get(v, "title").chars().take(300).collect(),
        since: old.map_or(began.unwrap_or_else(Instant::now), |c| c.since),
        ends: v["ends"] == true,
        id,
    })
}

impl Tab {
    /// Before a message goes: what still works there is asked about from here on.
    pub(super) fn rest_begins(&mut self) {
        let works = self.crew_goes_on();
        let Some(s) = &mut self.ssh else { return };
        let now = Resting {
            offset: s.offset,
            changed: s.changed,
            seen: s.steps.so_far(),
            beside: s.beside,
        };
        s.resting = (works || s.beside != Beside::Nothing).then_some(now)
    }
    /// The host did not take the message. `fails` says so in the chat and gives up all that
    /// works there, which is right only when the connection is gone.
    pub(super) fn rest_goes_on(&mut self, fails: impl FnOnce(&mut Self)) {
        let resting = self.ssh.as_mut().and_then(|s| s.resting.take());
        let crews: Vec<_> = self.crews().map(|a| (a.id, a.agents.clone())).collect();
        fails(self);
        let (Some(was), Some(s)) = (resting, &mut self.ssh) else {
            return;
        };
        (s.offset, s.changed, s.beside) = (was.offset, was.changed, was.beside);
        s.steps.go_back(was.seen);
        for a in self.crews() {
            if let Some((_, rows)) = crews.iter().find(|(id, _)| *id == a.id) {
                a.agents.clone_from(rows)
            }
        }
    }
    /// A sub-agent of the last answer, or of those that the assistant gave by itself after
    /// it, still works.
    pub(super) fn crew_goes_on(&self) -> bool {
        let last = self.docs.last().and_then(|d| d.attempt.as_deref());
        let live = |a: &Attempt| a.agents.iter().any(|row| row.status.live());
        last.is_some_and(|a| a.id == self.turn) && self.own_chain().any(live)
    }
    /// The commands that run there in the background. An older host tells of none.
    pub(super) fn left_there(&mut self, v: &Value) {
        let rows = items(&v["chores"]).iter().take(MAX);
        let rows = rows.filter_map(|v| chore(v, self.chores())).collect();
        self.left_running(rows)
    }
    /// The assistant there has begun to answer without a message. That is shown as a turn,
    /// and what is to be asked of the host is given back. None when it has to wait.
    pub(super) fn listen_there(&mut self) -> Option<Value> {
        let s = self.ssh.as_ref()?;
        let due = s.beside == Beside::Speaks && !s.lost && !s.polling && s.key != 0;
        if !due || self.own_waits() {
            return None;
        }
        self.leave_terminal();
        self.steps_begin();
        self.begin_own();
        self.error.clear();
        let s = self.ssh.as_mut()?;
        s.follow.step_back();
        (s.offset, s.changed, s.steer_serial) = (0, 0, 0);
        s.accepted_entry = None;
        s.tokens.clear();
        s.polling = true;
        s.beside = Beside::Nothing;
        Some(json!({"op":"listen"}))
    }
    /// The host has begun to tell it, or it was over by then.
    pub(super) fn listens(&mut self, told: Result<&Value, &str>) -> bool {
        let Some(s) = &mut self.ssh else { return false };
        s.polling = false;
        if told.is_ok_and(|v| number(v, "revision") == s.revision + 1) {
            s.revision += 1;
            return true;
        }
        // Nothing of it was seen, so nobody has to know.
        self.take_own_back();
        false
    }
}
impl App {
    /// Ends one sub-agent on the other computer.
    pub(crate) fn far_ends_agent(&self, id: u64, number: u64) -> Task<Msg> {
        self.ssh_request(id, Op::EndAgent, json!({"op":END_AGENT,"agent":number}))
    }
    /// Ends one command there, by the name that the host has told.
    pub(crate) fn far_ends_chore(&self, id: u64, name: &str) -> Task<Msg> {
        self.ssh_request(id, Op::EndAgent, json!({"op":END_AGENT,"chore":name}))
    }
}

#[cfg(test)]
mod tests;
