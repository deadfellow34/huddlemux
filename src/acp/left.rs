//! Reads on in the log of Antigravity while it answers, and between two answers for as long as
//! a command runs there. The protocol says nothing about a command in the background: its step
//! is over at once or stays open, and the agent is silent until the command is over.
use super::*;
use crate::chores::Chore;

/// How often somebody looks into the log.
const LOOK: Duration = Duration::from_secs(1);
pub(super) const WAITS: &str = "Arkadaki komut bekleniyor";

impl Client {
    /// The commands that run on without a step that shows them.
    pub(crate) fn left(&self) -> &[Chore] {
        self.ledger.left.rows()
    }
    /// The next part of the log. False when there is nothing new, or when somebody has looked
    /// just now.
    pub(super) fn reads_on(&mut self) -> bool {
        if self.last_peek.is_some_and(|at| at.elapsed() < LOOK) {
            return false;
        }
        self.last_peek = Some(Instant::now());
        let Some(path) = self.transcript() else {
            return false;
        };
        let before = self.ledger.at();
        self.ledger.read(&path);
        self.ledger.at() != before
    }
    /// Shows the context, the tokens and the commands of the turn as they are now.
    /// `self.usage` only changes at the end of the turn.
    pub(super) fn peek_transcript(&mut self, out: &mut dyn Sink) {
        if !self.reads_on() {
            return;
        }
        if let Some(ctx) = self.ledger.context {
            let h = out.state();
            self.caps.context = true;
            h.measured = Some(time::now());
            h.context = Some(ctx);
        }
        let sum = self.ledger.sum().unwrap_or_default();
        // Preview cumulative turn tokens on HUD without clobbering official `self.usage`.
        if sum.total > 0
            && self.usage.is_none_or(|old| sum.total >= old.total)
            && let Some(base) = self.base_stats
        {
            let model = self.settings.model.current.clone();
            let h = out.state();
            h.stats = base;
            h.stats.record(&model, sum);
        }
        self.tell_left(out);
        out.refresh();
    }
    /// agy does nothing but wait for a command in the background. Its step can still be open.
    pub(super) fn only_waits(&self) -> bool {
        let open = self.tools.values().filter(|t| works(t)).count();
        self.ledger.left.waits() && open <= self.left().len()
    }
    fn tell_left(&mut self, out: &mut dyn Sink) {
        if self.ledger.news() {
            out.event(Event::Chores(self.left().to_vec()))
        }
        let progress = &mut out.state().progress;
        // The step of such a command can stay open for as long as the command runs.
        let said = ["Yanıt yazılıyor", WAITS].contains(&progress.phase.as_str());
        let open = progress.active.len();
        let only = open == 0 || said && open <= self.ledger.left.rows().len();
        if self.ledger.left.waits() && only {
            progress.phase = WAITS.into()
        } else if progress.phase == WAITS {
            progress.phase = "Yanıt bekleniyor".into()
        }
    }
    /// The answer is there. What it waited for is over, and only a server runs on.
    pub(super) fn left_after_turn(&mut self, out: &mut dyn Sink) {
        if let Some(path) = self.transcript() {
            while self.ledger.read(&path) {}
        }
        self.ledger.turn_ends();
        self.tell_left(out);
        self.ledger.settle()
    }
    /// Looks between two answers whether what was left running still does. A server says
    /// nothing for days and is there nevertheless, for as long as its program is.
    pub(crate) fn look(&mut self) {
        self.overhear();
        let before = self.left().len();
        if self.pipe.ended() {
            self.gone()
        }
        if !self.follows_unheard() && before == 0 {
            return;
        }
        self.reads_on();
        if self.left().len() < before {
            self.wakes()
        }
        if self.pipe.ended() {
            self.ledger.forget_left()
        }
    }
}
