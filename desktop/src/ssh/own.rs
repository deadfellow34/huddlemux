//! What goes on after an answer from another computer: sub-agents that still work there, and
//! what the assistant says by itself when one of them is done. The program there keeps the
//! assistant for as long as that takes, if it knows of this window that it listens.
use super::*;
use crate::turn::Attempt;
use huddlemux_core::{
    agents::Agent,
    chores::{Chore, MAX},
    mode::Mode,
    remote::bridge::{CHORE_LOG, END_AGENT, OWN_TURNS},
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
    /// The mode that counts for what works there.
    mode: Mode,
    counts: Option<Mode>,
    sent: Mode,
}
/// How far an answer was known when the connection broke, while only commands still ran for it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Left {
    offset: usize,
    changed: usize,
    seen: (u64, bool),
    /// What was said since the last message, and whether the chat was read since the break.
    said: u64,
    read: bool,
    /// When its log had more to say than that.
    grew: Option<Instant>,
}
/// Longer than an assistant there waits for a window that listens to it.
const UNHEARD: Duration = Duration::from_secs(30);

impl Left {
    /// The connection is another one, and the chat has to be read on that first.
    pub(super) fn anew(mut self) -> Self {
        self.read = false;
        self
    }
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
    /// Something of the last message still runs there, or may do so behind a connection that
    /// is gone.
    pub(crate) fn goes_on(&self) -> bool {
        let unknown = self.uncertain && self.delivery.live_ticket().is_some();
        unknown || !self.lost && self.beside != Beside::Nothing
    }
    /// It goes on without the connection.
    pub(crate) fn runs_on(&self) -> bool {
        !self.terminal.is_empty() || self.delivery.live_ticket().is_some()
    }
    /// It goes on when this window closes. A message that is still on its way may not arrive.
    pub(crate) fn outlives(&self) -> bool {
        self.runs_on() && !self.delivery.pending_send()
    }
    /// An answer that runs there ends with the connection. A persistent one and a terminal
    /// do not need it.
    pub(crate) fn needs_connection(&self) -> bool {
        !self.lost && !self.runs_on()
    }
    #[cfg(test)]
    pub(crate) fn runs_alone(&mut self) {
        let mut ask = json!({"op":"send"});
        self.delivery.issue(&mut ask, true).unwrap()
    }
    #[cfg(test)]
    pub(crate) fn arrived(&mut self) {
        self.delivery.acknowledged(true)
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
        since: old.map_or(began.unwrap_or_else(Instant::now), |c| c.since),
        ends: v["ends"] == true,
        workflow: v["workflow"] == true,
        planned: v["planned"] == true,
        ..Chore::new(id, get(v, "title").chars().take(300).collect::<String>())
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
            mode: self.chat.mode,
            counts: s.counts.take(),
            sent: s.sent_mode,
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
        (self.chat.mode, s.counts, s.sent_mode) = (was.mode, was.counts, was.sent);
        s.steps.go_back(was.seen);
        for a in self.crews() {
            if let Some((_, rows)) = crews.iter().find(|(id, _)| *id == a.id) {
                a.agents.clone_from(rows)
            }
        }
    }
    /// The answer is there and is no longer in doubt, and only commands run on in a process that
    /// needs no connection. With a sub-agent among them the whole answer is told again.
    pub(super) fn left_alone(&self) -> Option<Left> {
        let s = self.ssh.as_ref()?;
        let alone = s.beside != Beside::Nothing && s.delivery.live_ticket().is_some();
        let rests = !self.busy && !s.uncertain && !self.crew_bound();
        (alone && rests).then(|| Left {
            offset: s.offset,
            changed: s.changed,
            seen: s.steps.so_far(),
            said: self.said(),
            read: false,
            grew: None,
        })
    }
    /// The chat stands here as its log has it.
    pub(super) fn read_again(&mut self) {
        if let Some(left) = self.ssh.as_mut().and_then(|s| s.left.as_mut()) {
            left.read = true
        }
    }
    /// The words of the assistant since the last message. Its log has other spaces between them.
    fn said(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let from = self.docs.iter().rposition(|d| d.user).map_or(0, |i| i + 1);
        let words = self.docs[from..].iter().flat_map(|d| d.raw.chars());
        let mut h = DefaultHasher::new();
        words
            .filter(|c| !c.is_whitespace())
            .for_each(|c| c.hash(&mut h));
        h.finish()
    }
    /// The chat was read after the break, so what still runs there can be asked for again. An
    /// answer that nobody heard stands only in the log. It is followed until that is whole, and
    /// until the assistant does not wait any more for somebody who listens to it: the process
    /// would tell the same once more.
    pub(super) fn left_due(&mut self, link: Option<&Link>) -> Option<Value> {
        link.filter(|l| l.write && l.knows(lasting::RUNS) && !l.pipe.closed())?;
        self.ssh.as_ref()?.left.filter(|left| left.read)?;
        let said = self.said();
        let free = !self.busy && !self.loading && !self.runs_there();
        let s = self.ssh.as_mut()?;
        let idle = !s.lost && !s.reattach && !s.uncertain && !s.polling && s.key != 0;
        // The log has to say first whether something is written there now.
        let left = s
            .left
            .as_mut()
            .filter(|_| free && idle && s.follow.told())?;
        if left.said != said {
            (left.said, left.grew) = (said, Some(Instant::now()))
        }
        if left.grew.is_some_and(|at| at.elapsed() < UNHEARD) {
            return None;
        }
        let ticket = s.delivery.live_ticket().filter(|_| s.terminal.is_empty());
        let Some(ask) = ticket.map(|id| s.delivery.attaches(id)) else {
            s.left = None;
            return None;
        };
        (s.reattach, self.loading) = (true, true);
        Some(ask)
    }
    /// The connection is back, and `v` names the process of the last answer. Nothing of that is
    /// told again: only what still runs is asked for. False when it is another case.
    pub(super) fn left_again(&mut self, v: &Value) -> bool {
        let bin = self.chat.connection.provider().bin();
        let session = get(v, "session");
        let same = self.chat.id.as_ref().is_some_and(|id| *id == session);
        let (key, revision) = (number(v, "key"), number(v, "revision"));
        let Some(s) = self.ssh.as_mut().filter(|s| !s.uncertain) else {
            return false;
        };
        let sound = same && v["provider"] == bin && key != 0 && revision != 0;
        let Some(left) = s.left.take().filter(|_| sound && !self.busy) else {
            return false;
        };
        (s.key, s.revision) = (key, revision);
        (s.offset, s.changed) = (left.offset, left.changed);
        s.steps.go_back(left.seen);
        s.terminal.clear();
        s.beside = Beside::Works;
        true
    }
    /// A sub-agent of the last answer, or of those that the assistant gave by itself after
    /// it, still works. So does what a command there has started, and the host is asked about
    /// that as well.
    pub(crate) fn crew_goes_on(&self) -> bool {
        self.crew_has(|row| row.status.live())
    }
    /// The same without what a command has started: that is no part of the answer, which is
    /// whole without it.
    pub(super) fn crew_bound(&self) -> bool {
        self.crew_has(Agent::bound)
    }
    fn crew_has(&self, works: impl Fn(&Agent) -> bool) -> bool {
        let last = self.docs.last().and_then(|d| d.attempt.as_deref());
        let any = |a: &Attempt| a.agents.iter().any(&works);
        last.is_some_and(|a| a.id == self.turn) && self.own_chain().any(any)
    }
    /// Which mode counts there. An older host does not tell, and when an agent goes on by
    /// itself after the answer, that host goes back to the mode of the last message.
    pub(super) fn counts_there(&mut self, v: &Value) {
        let Some(s) = &mut self.ssh else { return };
        s.counts = v["rights"].as_str().and_then(Mode::picked);
        let over = v["reply"]["active"] == false;
        if s.counts.is_none() && over && self.chat.connection.profile().is_some() {
            self.chat.mode = s.sent_mode
        }
    }
    /// The commands that run there in the background. An older host tells of none.
    pub(super) fn left_there(&mut self, v: &Value) {
        let rows = items(&v["chores"]).iter().take(MAX);
        let rows = rows.filter_map(|v| chore(v, self.chores())).collect();
        self.left_running(rows);
        for v in items(&v["chores"]).iter().take(MAX) {
            if let Some(url) = v["page"].as_str() {
                self.shows_page(get(v, "id").to_owned(), url.to_owned())
            }
        }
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
        self.arm_own();
        self.error.clear();
        let mode = self.own_mode_there().name();
        let s = self.ssh.as_mut()?;
        s.follow.step_back();
        (s.offset, s.changed, s.steer_serial) = (0, 0, 0);
        s.accepted_entry = None;
        s.tokens.clear();
        s.deciding.clear();
        s.polling = true;
        s.beside = Beside::Nothing;
        Some(json!({"op":"listen","mode":mode}))
    }
    /// The host has begun to tell it, or it was over by then.
    pub(super) fn listens(&mut self, told: Result<&Value, &str>) -> bool {
        let Some(s) = &mut self.ssh else { return false };
        s.polling = false;
        if let Ok(v) = told
            && number(v, "revision") == s.revision + 1
        {
            s.revision += 1;
            s.counts = v["rights"].as_str().and_then(Mode::picked);
            // The host has heard the mode of this window as well.
            if s.counts.is_some() && self.chat.connection != Connection::Codex {
                self.chat.mode = self.own_mode_there()
            }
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
    /// The next question for the command in view there. It waits while anything else is asked
    /// of that computer.
    pub(super) fn far_chore_due(&mut self) -> Option<(u64, Op, Value)> {
        let t = self.current();
        let s = t.ssh.as_ref().filter(|_| t.looks_at_chore())?;
        let link = self.ssh.links.get(&s.space)?;
        let idle = Arc::strong_count(&link.pipe) == 1 && !link.pipe.closed();
        if !idle || s.key == 0 || s.starting || t.loading {
            return None;
        }
        let (id, knows) = (t.id, link.knows(CHORE_LOG));
        let (serial, name) = self.chore_due(knows)?;
        let ask = crate::chores::look::question(&name);
        Some((id, Op::ChoreLog(serial), ask))
    }
    /// Ends one command there, by the name that the host has told.
    pub(crate) fn far_ends_chore(&self, id: u64, name: &str) -> Task<Msg> {
        self.ssh_request(id, Op::EndAgent, json!({"op":END_AGENT,"chore":name}))
    }
}

#[cfg(test)]
mod tests;
