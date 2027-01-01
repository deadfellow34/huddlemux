//! What an agent says without a message. agy goes on by itself when a server or another command
//! that it left running has ended. No answer to a request tells the end of that, only its log.
use super::*;
use crate::{
    refusal,
    rules::{Rules, Ruling},
    subscription::UNENDED,
};

/// So soon after the end of such a command it speaks.
const WAKES: Duration = Duration::from_secs(60);
/// Nothing has followed its last word for so long.
const OVER: Duration = Duration::from_millis(700);
/// The same when no log says which word is the last.
const QUIET: Duration = Duration::from_secs(5);
/// Between two answers only so long is read at once.
const DRAIN: Duration = Duration::from_millis(50);
/// So long it is waited for what agy tells behind an answer that is no turn.
const NEWS: Duration = Duration::from_millis(100);
pub(super) const USE: &str = "usage_update";
/// News before the first word, such as a new list of commands. The oldest ones are left out.
const KEPT: usize = 64;
/// Nobody reads a longer list of what was refused.
const TOLD: usize = 32;

#[derive(Default)]
pub(super) struct Own {
    /// What was read and not shown yet.
    lines: VecDeque<Vec<u8>>,
    /// It has begun to say something.
    speaks: bool,
    /// Nobody came to listen, so the rest is left out. It stands in the log.
    unheard: bool,
    /// The last step that nobody heard of has not come to its end.
    works: bool,
    heard: Option<Instant>,
    /// When a command that it left running has ended.
    woken: Option<Instant>,
    /// Requests for a permission that nobody has heard of, and why they were refused. The next
    /// answer tells them.
    refused: Vec<(Vec<u8>, refusal::Why)>,
    /// The name of the chat, for the end of the process.
    pub title: String,
}
impl Own {
    pub fn keep(&mut self, line: Vec<u8>, speaks: bool) {
        self.speaks |= speaks;
        // Of what it says nothing may be missing.
        if !self.speaks && self.lines.len() >= KEPT {
            self.lines.pop_front();
        }
        self.lines.push_back(line)
    }
    fn follow(&mut self, update: &Value<'_>) {
        if matches!(
            update["sessionUpdate"].text(),
            "tool_call" | "tool_call_update"
        ) {
            let over = ["completed", "failed", "cancelled"];
            self.works = !over.contains(&update["status"].text())
        }
    }
}

impl Client {
    /// It has begun to say something and waits for `listen`.
    pub(crate) fn speaks(&self) -> bool {
        self.own.speaks
    }
    /// It does something by itself, whether anybody hears that or not.
    pub(crate) fn talks(&self) -> bool {
        !self.closed && (self.own.speaks || self.goes_on())
    }
    /// Nobody hears it, and it has not come to its end. A command of it can be silent for long.
    /// What broke off without an end does not count for ever.
    fn goes_on(&self) -> bool {
        let quiet = self.own.heard.map_or(Duration::MAX, |at| at.elapsed());
        let over = match self.transcript() {
            Some(_) => self.ledger.rests && !self.ledger.left.awaited() && quiet > OVER,
            None => !self.own.works && quiet > QUIET,
        };
        self.own.unheard && !over && quiet < UNENDED
    }
    /// Something can still come before the next message.
    pub(crate) fn attends(&self) -> bool {
        let woken = self.own.woken.is_some_and(|at| at.elapsed() < WAKES);
        !self.closed && (woken || self.talks() || !self.left().is_empty())
    }
    pub(crate) fn unheard(&mut self) {
        if std::mem::take(&mut self.own.speaks) {
            self.own.works = false;
            for line in std::mem::take(&mut self.own.lines) {
                match json::parse(&line) {
                    // It would wait for ever.
                    Some(v) if v["id"].exists() => self.settle_alone(&v, &line),
                    Some(v) => self.own.follow(&v["params"]["update"]),
                    None => (),
                }
            }
            (self.own.unheard, self.own.heard) = (true, Some(Instant::now()));
            // Its log must not tell of the end of an earlier answer.
            self.last_peek = None;
            self.reads_on();
        }
    }
    /// Its program has ended, and with it all that it did.
    pub(super) fn gone(&mut self) {
        self.own.unheard = false
    }
    /// Reads its log while nobody hears it, for that tells the end.
    pub(super) fn follows_unheard(&mut self) -> bool {
        self.own.unheard &= self.goes_on();
        self.own.unheard
    }
    /// A command that it left running has ended.
    pub(super) fn wakes(&mut self) {
        self.own.woken = Some(Instant::now())
    }
    /// Reads between two answers until it says something.
    pub(super) fn overhear(&mut self) {
        let begun = Instant::now();
        while !self.own.speaks
            && begun.elapsed() < DRAIN
            && let Ok(Ok(line)) = self.pipe.lines.recv_timeout(Duration::from_millis(2))
        {
            self.aside(line)
        }
    }
    fn aside(&mut self, line: Vec<u8>) {
        let Some(v) = json::parse(&line) else {
            return;
        };
        self.follows_unheard();
        self.own.heard = Some(Instant::now());
        let p = &v["params"];
        self.own.follow(&p["update"]);
        let ours = !self.remote.is_empty() && p["sessionId"].text() == self.remote;
        let asks = v["id"].exists() && v["method"].exists();
        let speaks = ours
            && match v["method"].text() {
                "session/update" => agent_step(&p["update"]),
                "session/request_permission" => true,
                _ => false,
            };
        if asks && (!speaks || self.own.unheard) {
            return self.settle_alone(&v, &line);
        }
        let name = &p["update"]["title"];
        if ours && p["update"]["sessionUpdate"].text() == "session_info_update" {
            self.own.title = title(name.text())
        }
        if ours && !self.own.unheard {
            self.own.keep(line, speaks)
        }
    }
    /// Answers a request that nobody can answer, because the agent would wait for ever. It is a
    /// no, except with full access.
    fn settle_alone(&mut self, v: &Value<'_>, line: &[u8]) {
        let p = &v["params"];
        let ours = p["sessionId"].text() == self.remote
            && v["method"].text() == "session/request_permission";
        let ruling = match ours {
            true => self.ruling(&p["toolCall"]),
            false => Ruling::default(),
        };
        if ours && ruling == Ruling::Free && self.waves_through(v) {
            return;
        }
        let _ = self.decline(v);
        if ours && self.own.refused.len() < TOLD {
            let why = match ruling {
                Ruling::Blocked => refusal::RULE,
                // Else full access would have said yes.
                Ruling::Unsure if self.free && Rules::for_project(&self.dir).is_err() => {
                    refusal::UNREAD
                }
                Ruling::Unsure if self.free => refusal::TANGLED,
                _ => refusal::UNHEARD,
            };
            self.own.refused.push((line.to_vec(), why))
        }
    }
    /// The user can still read that something was refused, and why.
    fn tell_refused(&mut self, out: &mut dyn Sink) {
        for (line, why) in std::mem::take(&mut self.own.refused) {
            if let Some(v) = json::parse(&line) {
                let call = &v["params"]["toolCall"];
                self.tool(call, out);
                self.refused(call, why, out);
                // It never ran, so it must not count as running during this answer.
                let id = call["toolCallId"].text();
                out.state().progress.done(id, true, None, None)
            }
        }
        // It does not explain how the turn that begins now will end.
        self.down = false
    }
    /// agy tells how full the context is a moment after it has opened a chat or changed a
    /// setting. Nothing else would read that before the next message.
    pub(crate) fn news(&mut self, out: &mut dyn Sink) {
        let begun = Instant::now();
        while self.profile == Profile::Antigravity
            && !self.own.speaks
            && let Some(rest) = NEWS.checked_sub(begun.elapsed())
            && let Ok(Ok(line)) = self.pipe.lines.recv_timeout(rest)
        {
            let kind = |v: Value<'_>| v["params"]["update"]["sessionUpdate"].text() == USE;
            let last = json::parse(&line).is_some_and(kind);
            self.aside(line);
            if last {
                break;
            }
        }
        if !self.own.speaks {
            self.tell_kept(false, out)
        }
    }
    /// A message can be faster than whoever listens. What was said before it stands before the
    /// answer, and is not taken for its first words.
    pub(super) fn catch_up(&mut self, out: &mut dyn Sink) {
        self.overhear();
        // Behind its first word too.
        while self.own.speaks
            && let Ok(Ok(line)) = self.pipe.lines.recv_timeout(Duration::from_millis(5))
        {
            self.aside(line)
        }
        let spoke = std::mem::take(&mut self.own.speaks);
        (self.own.woken, self.own.unheard) = (None, false);
        self.own.title.clear();
        self.tell_kept(spoke, out);
        self.tell_refused(out);
        if spoke {
            self.pieces.split()
        }
    }
    fn tell_kept(&mut self, spoke: bool, out: &mut dyn Sink) {
        for line in std::mem::take(&mut self.own.lines) {
            let Some(v) = json::parse(&line) else {
                continue;
            };
            if v["id"].exists() {
                self.settle_alone(&v, &line)
            } else {
                self.update(&v["params"]["update"], spoke, false, out)
            }
        }
    }
    /// Reads what it says by itself, as a turn.
    pub(crate) fn listen(&mut self, out: &mut dyn Sink) -> Result<()> {
        (self.own.speaks, self.own.woken) = (false, None);
        self.own.title.clear();
        self.pieces = Default::default();
        self.base_stats = Some(out.state().stats);
        self.usage = None;
        out.state().progress.phase = "Yanıt bekleniyor".into();
        self.tell_refused(out);
        let result = self.hear_out(out);
        self.flush(true, out);
        let saved = self.save(out);
        self.left_after_turn(out);
        result.and(saved)?;
        if out.cancelled() {
            let stopped = crate::failure::Failure::of(crate::failure::Kind::Cancelled);
            out.event(Event::Failure(stopped));
        }
        let end = if out.cancelled() {
            STOPPED
        } else {
            "Tamamlandı"
        };
        out.event(Event::Stop(end.into()));
        Ok(())
    }
    fn hear_out(&mut self, out: &mut dyn Sink) -> Result<()> {
        let mut heard = Instant::now();
        let mut stopped: Option<Instant> = None;
        loop {
            // The agent is timed, not the user who thinks about its request.
            if !self.pending.is_empty() {
                heard = Instant::now()
            }
            out.refresh();
            self.flush(false, out);
            self.peek_transcript(out);
            if out.cancelled() && stopped.is_none() {
                self.cancel()?;
                self.cancel_permissions(out)?;
                stopped = Some(Instant::now())
            }
            self.decide(out)?;
            let line = match self.own.lines.pop_front() {
                Some(line) => line,
                None => match self.pipe.lines.recv_timeout(Duration::from_millis(20)) {
                    Ok(line) => line?,
                    Err(RecvTimeoutError::Timeout) => {
                        let gone = stopped.is_some_and(|at| at.elapsed() > Duration::from_secs(1));
                        if gone || self.has_spoken(heard.elapsed(), out) {
                            return Ok(());
                        }
                        continue;
                    }
                    Err(_) => {
                        self.closed = true;
                        return Err(EOF.into());
                    }
                },
            };
            heard = Instant::now();
            let v = json::parse(&line).ok_or(BAD)?;
            if v["id"].exists() && v["method"].exists() {
                self.request(&v, stopped.is_none(), out)?
            } else if v["method"].text() == "session/update"
                && v["params"]["sessionId"].text() == self.remote
            {
                self.update(&v["params"]["update"], true, false, out)
            }
        }
    }
    fn has_spoken(&self, quiet: Duration, out: &mut dyn Sink) -> bool {
        if !self.pending.is_empty() {
            return false;
        }
        let waits = self.ledger.left.awaited();
        let last = match self.transcript() {
            Some(_) => self.ledger.rests && !waits && quiet > OVER,
            None => quiet > QUIET,
        };
        last || quiet > crate::patience::limit(&out.state().progress, waits)
    }
}
