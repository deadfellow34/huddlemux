//! What goes on between two messages of a chat whose window is on another computer: the
//! sub-agents and commands that the last answer left running, and what the assistant says by
//! itself when one of them is done. All of it belongs to the process of the assistant, so
//! that is never ended while something works.
use crate::{engine::Engine, hud::Hud};
use std::time::{Duration, Instant};

/// How often somebody looks at it.
pub(crate) const LOOK: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Beside {
    #[default]
    Nothing,
    /// Something still works, or the assistant may be about to speak of it.
    Works,
    /// The assistant has begun to say something and waits for `Engine::listen`.
    Speaks,
}
impl Beside {
    /// How a window is told.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Self::Nothing => None,
            Self::Works => Some("works"),
            Self::Speaks => Some("speaks"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// So long a chat in which nothing works any more keeps its assistant.
    pub rest: Duration,
    /// So soon after the end of a sub-agent its assistant goes on by itself.
    pub wakes: Duration,
    /// So long the assistant waits for a window that listens to it.
    pub heard: Duration,
    /// A sub-agent without any sign of life for so long is given up.
    pub silent: Duration,
}
impl Limits {
    pub const fn resting(seconds: u64) -> Self {
        Self {
            rest: Duration::from_secs(seconds),
            wakes: Duration::from_secs(60),
            heard: Duration::from_secs(20),
            silent: Duration::from_secs(6 * 60 * 60),
        }
    }
    /// For a window that never listens. What the assistant says by itself is read all the
    /// same, because it would stand still otherwise, and stands in the log.
    pub const fn deaf(self) -> Self {
        Self {
            heard: Duration::ZERO,
            ..self
        }
    }
}

pub(crate) struct Between {
    limits: Limits,
    pub beside: Beside,
    /// Since when nothing works.
    quiet: Instant,
    /// What a command has started goes on, and nobody else would tell of it.
    apart: bool,
    worked: bool,
    /// When something worked last that comes to an end.
    unfinished: Option<Instant>,
    /// The same, until the assistant has spoken of it.
    awaited: Option<Instant>,
    /// How it was at the last look: sub-agents went on, the assistant spoke, and all that had
    /// ended was there before its first word.
    helped: bool,
    talked: bool,
    whole: bool,
    /// Since when the assistant waits for somebody who listens.
    spoke: Option<Instant>,
}
impl Between {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            beside: Beside::Nothing,
            quiet: Instant::now(),
            apart: false,
            worked: false,
            unfinished: None,
            awaited: None,
            helped: false,
            talked: false,
            whole: false,
            spoke: None,
        }
    }
    /// Reads what has come since the last look. True when the sub-agents have changed.
    pub fn look(&mut self, engine: &mut Engine, hud: &mut Hud) -> bool {
        let mut changed = engine.idle(hud);
        let crew = &mut hud.progress.agents;
        if crew.running() && crew.silent(self.limits.silent) {
            crew.disconnected();
            changed = true
        }
        if !engine.speaks() {
            self.spoke = None
        } else if self.spoke.get_or_insert_with(Instant::now).elapsed() >= self.limits.heard {
            engine.unheard()
        }
        if engine.works(crew) {
            (self.quiet, self.worked) = (Instant::now(), true)
        }
        self.apart = crew.live() && !crew.running();
        let (helped, talks) = (engine.helped(crew), engine.talks());
        if helped || talks {
            self.unfinished = Some(Instant::now());
            self.awaited = self.unfinished
        } else if self.talked && self.whole {
            self.awaited = None
        }
        let ended = self.helped && !helped;
        self.whole = talks && (!self.talked || self.whole && !ended);
        (self.helped, self.talked) = (helped, talks);
        self.beside = if engine.speaks() {
            Beside::Speaks
        } else if self.worked && self.quiet.elapsed() < self.limits.wakes {
            Beside::Works
        } else {
            Beside::Nothing
        };
        changed
    }
    /// Ends all that works. The assistant ends with it, so nobody is left who could speak of it.
    pub fn stop(&mut self, engine: &mut Engine, hud: &mut Hud) {
        engine.stop(&mut hud.progress.agents);
        (self.worked, self.unfinished, self.awaited) = (false, None, None)
    }
    /// Something works that comes to an end by itself, or the assistant may be about to speak
    /// of it. A server never ends.
    pub fn unfinished(&self) -> bool {
        let lately = |at: Instant| at.elapsed() < self.limits.wakes;
        self.unfinished.is_some_and(lately)
    }
    /// The assistant will still say something by itself, as far as anybody can know.
    pub fn later(&self) -> bool {
        let lately = |at: Instant| at.elapsed() < self.limits.wakes;
        self.beside != Beside::Nothing && self.awaited.is_some_and(lately)
    }
    /// Nothing works, and nobody has written for a while.
    pub fn over(&self) -> bool {
        let rests = self.beside == Beside::Nothing && !self.apart;
        rests && self.quiet.elapsed() >= self.limits.rest
    }
}

#[cfg(all(test, unix))]
mod tests;
