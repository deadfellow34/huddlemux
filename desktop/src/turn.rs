use crate::{
    app::{Doc, Tab},
    diff::{self, File},
    worker::{Message, Snapshot},
};
use huddlemux_core::{
    chat,
    connection::Connection,
    failure::{Failure, Kind},
    stream::Tool,
};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
mod rate;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Queued,
    Starting,
    Running,
    Approval,
    Complete,
    Failed,
    Stopped,
    Interrupted,
}

pub struct Attempt {
    pub input: u64,
    pub id: u64,
    /// Reconstructed from a log, possibly without the original attachments.
    pub observed: bool,
    pub connection: Connection,
    pub model: String,
    pub start: Instant,
    pub end: Option<Instant>,
    /// Wall clock (Unix seconds) when the turn started and ended, for the
    /// footer. None when not observed: a terminal turn first seen in the
    /// middle has no start, a dropped connection is not an end.
    pub started: Option<i64>,
    pub ended: Option<i64>,
    pub status: Phase,
    pub phase: String,
    /// The end of what it shared of its thinking, for the shared view.
    pub summary: String,
    pub thinking: bool,
    pub plan: Vec<String>,
    pub agents: Vec<huddlemux_core::agents::Agent>,
    pub(crate) rates: rate::Rates,
    pub selected: Option<u64>,
    pub roster_open: bool,
    pub steps: Vec<Step>,
    pub failure: Option<Failure>,
    /// What the assistant said about it, where nothing better is known. Never a part of what
    /// the user copies for a report.
    pub reason: String,
    /// Why Ortak itself did not send the message.
    pub refusal: Option<String>,
    /// The work is folded or unfolded by the user; None follows the settings.
    pub expanded: Option<bool>,
    /// The turn ended while the user was reading in it: it stays unfolded.
    pub held: bool,
    pub details: bool,
    /// All rows of a long plan are shown.
    pub whole_plan: bool,
    /// The user folded or opened the plan it wrote. None: open while it waits.
    pub spread: Option<bool>,
    /// Nobody asked for it: the assistant went on by itself.
    pub own: bool,
    /// That plan is carried out in another chat.
    pub carried: bool,
    /// What changed in the folder while it ran. None until that was read.
    pub touched: Option<Box<crate::touched::Touched>>,
    /// Last real provider event (not a periodic snapshot) for the busy line.
    pub last_event: Option<Instant>,
    /// Output tokens before this turn; the busy line shows the difference.
    /// None while that total is not the provider's own (see token_base).
    pub output_base: Option<u64>,
}
/// Turns from the archive get numbers that no turn of this window reaches.
pub(crate) const PAST: u64 = 1 << 40;
pub(crate) fn past() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(PAST);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
/// Most text of commands, outputs and patches that a turn keeps.
const DETAILS: usize = 8 << 20;
/// More steps than any real turn has.
const STEPS: usize = 4096;

pub struct Step {
    pub id: String,
    pub name: String,
    pub status: String,
    pub start: Instant,
    pub seconds: Option<u64>,
    pub detail: String,
    pub exit: Option<i64>,
    /// Opened or closed by the user; None follows the settings.
    pub open: Option<bool>,
    /// First step of a group that is shown from its first step on.
    pub whole: bool,
    // What the window shows of an open step (Tool).
    pub input: String,
    pub output: String,
    pub reason: String,
    pub files: Vec<File>,
    pub(crate) file_state: u64,
    pub(crate) diff_lines: std::collections::HashMap<String, u32>,
    /// Bytes of the patch that `files` was read from.
    patch: usize,
}
impl Step {
    fn new(id: &str) -> Self {
        Step {
            id: id.to_owned(),
            name: String::new(),
            status: String::new(),
            start: Instant::now(),
            seconds: None,
            detail: String::new(),
            exit: None,
            open: None,
            whole: false,
            input: String::new(),
            output: String::new(),
            reason: String::new(),
            files: Vec::new(),
            file_state: 0,
            diff_lines: Default::default(),
            patch: 0,
        }
    }
    fn size(&self) -> usize {
        self.input.len() + self.output.len() + self.patch
    }
    /// Lets go of the long texts. The names of the files stay.
    fn forget(&mut self) {
        (self.input, self.output) = Default::default();
        for f in &mut self.files {
            f.forget("Bu eski değişikliğin satırları artık tutulmuyor.")
        }
        self.patch = 0
    }
}
impl Attempt {
    /// A new turn's attempt before the provider has answered. `started` is
    /// the wall clock of the send, None for a turn first seen in the middle.
    pub fn queued(
        input: u64,
        id: u64,
        connection: Connection,
        model: String,
        started: Option<i64>,
        output_base: Option<u64>,
    ) -> Self {
        Attempt {
            input,
            id,
            observed: id >= PAST,
            connection,
            model,
            start: Instant::now(),
            end: None,
            started,
            ended: None,
            status: Phase::Queued,
            phase: String::new(),
            summary: String::new(),
            thinking: false,
            plan: vec![],
            steps: vec![],
            agents: vec![],
            rates: Default::default(),
            selected: None,
            roster_open: false,
            failure: None,
            reason: String::new(),
            refusal: None,
            expanded: None,
            held: false,
            details: false,
            whole_plan: false,
            spread: None,
            own: false,
            carried: false,
            touched: None,
            last_event: None,
            output_base,
        }
    }
    pub fn snapshot(&mut self, h: &Snapshot) {
        self.rates.record(None, Instant::now(), h.stats.tokens);
        if !h.summary.is_empty() {
            self.summary.clone_from(&h.summary);
        }
        self.thinking |= h.thinking;
        if !h.phase.is_empty() {
            self.phase.clone_from(&h.phase)
        }
        if !h.model.is_empty() {
            self.model.clone_from(&h.model)
        }
        if self.status == Phase::Starting {
            self.status = Phase::Running;
        }
    }
    pub fn step(&mut self, t: &Tool) {
        let known = self.steps.iter().rposition(|s| s.id == t.id);
        if known.is_none() {
            if self.steps.len() >= STEPS {
                return;
            }
            self.steps.push(Step::new(&t.id))
        }
        let i = known.unwrap_or(self.steps.len() - 1);
        self.tell(i, t);
        let mut size: usize = self.steps.iter().map(Step::size).sum();
        for step in &mut self.steps {
            if size <= DETAILS {
                break;
            }
            size -= step.size();
            step.forget()
        }
    }
    fn tell(&mut self, i: usize, t: &Tool) {
        let step = &mut self.steps[i];
        for (old, new) in [
            (&mut step.input, &t.input),
            (&mut step.output, &t.output),
            (&mut step.reason, &t.reason),
        ] {
            if !new.is_empty() {
                old.clone_from(new)
            }
        }
        if !t.patch.is_empty() {
            step.patch = t.patch.len();
            step.files = diff::read(&t.patch).0
        }
        // Titles can contain a command, a path or a whole tool argument.
        if !t.kind.is_empty() || step.name.is_empty() {
            step.name = t.label().into();
        }
        if !t.detail.is_empty() {
            step.detail.clone_from(&t.detail)
        }
        step.exit = t.exit.or(step.exit);
        if step.seconds.is_some() && matches!(t.status.as_str(), "Çalışıyor" | "in_progress") {
            return;
        }
        step.status = match t.status.as_str() {
            "completed" | "Tamamlandı" => "Tamamlandı",
            "failed" | "Hata" => "Hata",
            "rejected" | "Reddedildi" => "Reddedildi",
            "cancelled" | "Durduruldu" => "Durduruldu",
            _ => "Çalışıyor",
        }
        .into();
        if step.status != "Çalışıyor" {
            step.seconds = t
                .duration
                .map(|v| v / 1000)
                .or(step.seconds)
                .or_else(|| Some(step.start.elapsed().as_secs()))
        }
    }
    pub fn find(&mut self, id: &str) -> Option<&mut Step> {
        self.steps.iter_mut().rfind(|s| s.id == id)
    }
    /// The newest step that is still running.
    pub fn running(&self) -> Option<&Step> {
        self.steps.iter().rev().find(|s| s.seconds.is_none())
    }
    /// It comes from the archive, which does not know the model.
    pub fn past(&self) -> bool {
        self.id >= PAST
    }
    pub fn heard(&mut self) {
        self.last_event = Some(Instant::now())
    }
    pub fn seconds(&self) -> u64 {
        self.end
            .unwrap_or_else(Instant::now)
            .duration_since(self.start)
            .as_secs()
    }
    pub fn remaining(&self) -> u64 {
        let wait = self
            .failure
            .as_ref()
            .and_then(|e| e.retry_after)
            .unwrap_or(0);
        Duration::from_secs(wait)
            .saturating_sub(self.end.map_or(Duration::ZERO, |t| t.elapsed()))
            .as_secs_f32()
            .ceil() as u64
    }
    pub fn stage(&self) -> &str {
        if self.status == Phase::Approval {
            "İzin bekleniyor"
        } else if let Some(t) = self.running() {
            match t.name.as_str() {
                "Read" | "Dosya okuma" => "Dosyalar inceleniyor",
                "Write" | "Edit" | "Dosya değişikliği" => "Değişiklik hazırlanıyor",
                "Grep" | "Glob" | "Arama" => "Aranıyor",
                "Bash" | "PowerShell" | "Komut" if t.detail.starts_with("cargo test") => {
                    "Testler çalışıyor"
                }
                "Bash" | "PowerShell" | "Komut" => "Komut çalışıyor",
                _ => "Araç çalışıyor",
            }
        } else if self.phase.is_empty() {
            "Yanıt bekleniyor"
        } else {
            &self.phase
        }
    }
    pub fn finish(&mut self, failed: bool, partial: bool, cancelled: bool) {
        if self.end.is_some() {
            return;
        }
        self.end = Some(Instant::now());
        self.ended = Some(huddlemux_core::time::now());
        if self.failure.is_none() {
            if cancelled {
                self.failure = Some(Failure::of(Kind::Cancelled))
            } else if failed {
                self.failure = Some(Failure::of(if partial {
                    Kind::Interrupted
                } else {
                    Kind::Unknown
                }))
            }
        }
        self.status = match self.failure.as_ref().map(|f| f.kind) {
            None => Phase::Complete,
            Some(Kind::Cancelled) => Phase::Stopped,
            Some(Kind::Interrupted) => Phase::Interrupted,
            _ => Phase::Failed,
        };
        for s in self.steps.iter_mut().filter(|s| s.seconds.is_none()) {
            s.seconds = Some(s.start.elapsed().as_secs());
            s.status = "Sona erdi".into()
        }
    }
}
impl Tab {
    /// A turn sent from this window: the message and the turn start now.
    pub fn begin_attempt(&mut self, message: Message, retry: Option<u64>) {
        self.begin_turn(message, retry, Some(huddlemux_core::time::now()))
    }
    /// `sent` is when the message was sent and the turn started; None for a
    /// turn first seen in the middle (SSH terminal watch), never guessed.
    pub fn begin_turn(&mut self, message: Message, retry: Option<u64>, sent: Option<i64>) {
        let crew = self.crew_leaves();
        if let Some(origin) = &mut self.origin {
            origin.sent = true;
        }
        let input = retry.unwrap_or(self.turn);
        if retry.is_none() {
            let mut user = Doc::from_message(chat::Message {
                user: true,
                text: message.text,
                at: sent,
                ..Default::default()
            });
            user.input = Some(input);
            let first = |p: &crate::transfer::Continuation| p.through == self.docs.len();
            let first = self.continuation.as_ref().is_some_and(first);
            user.continued = self.spent.is_some() || first && !self.quotes_wait();
            user.came = sent.map(|_| std::time::Instant::now());
            user.hold(message.pictures);
            self.add_doc(user);
            self.draft = Default::default();
        }
        let mut doc = Doc::new(false, String::new());
        let model = self
            .chat
            .model
            .clone()
            .unwrap_or_else(|| self.state.model.clone());
        doc.attempt = Some(Box::new(Attempt::queued(
            input,
            self.turn,
            self.chat.connection,
            model,
            sent,
            self.token_base(),
        )));
        crew.join(&mut doc);
        self.response = Some(self.docs.len());
        self.add_doc(doc);
        self.cancelled = false;
        self.unread = false;
        self.tools.clear();
        self.state.summary.clear();
        self.state.note.clear();
        self.state.thinking = false;
        self.state.phase.clear();
        self.state.apart = false
    }
    pub fn attempt(&mut self) -> Option<&mut Attempt> {
        self.reply()?.attempt.as_deref_mut()
    }
    pub fn turn(&mut self, id: u64) -> Option<&mut Attempt> {
        let sheet = self.aides.open.iter_mut().flat_map(|s| &mut s.docs);
        let docs = self.docs.iter_mut().chain(sheet);
        let mut turns = docs.filter_map(|d| d.attempt.as_deref_mut());
        turns.find(|a| a.id == id)
    }
    /// The answer that is being written.
    pub fn reply(&mut self) -> Option<&mut Doc> {
        self.open_attempt()?;
        self.docs.get_mut(self.response?)
    }
    /// The output total a turn's token count starts from. A new thread starts
    /// from zero like the provider. A resumed one starts from the archive's
    /// sum, which is not the provider's running total (Codex may restore the
    /// whole thread's), so the count stays hidden until the provider has
    /// reported its own total in this tab.
    fn token_base(&self) -> Option<u64> {
        let new = self.chat.id.is_none() && self.chat.fork.is_none();
        (new || self.tokens_synced).then_some(self.state.stats.tokens.output)
    }
    /// Read-only twin of `attempt`: the response attempt that is still open.
    pub fn open_attempt(&self) -> Option<&Attempt> {
        let a = self.docs.get(self.response?)?.attempt.as_deref()?;
        (a.id == self.turn && a.connection == self.chat.connection && a.end.is_none()).then_some(a)
    }
    /// The attempt of the running turn, which the busy line describes.
    pub fn live(&self) -> Option<&Attempt> {
        self.open_attempt()
            .filter(|_| self.busy || self.runs_there())
    }
    /// The last turn failed, and sending its message again can help now.
    pub fn retries(&self, id: u64) -> bool {
        let last = self.docs.last().and_then(|d| d.attempt.as_ref());
        let Some((a, f)) = last.and_then(|a| Some((a, a.failure.as_ref()?))) else {
            return false;
        };
        let refused = f.kind == Kind::Model && self.state.model == a.model;
        let ended = a.id == id && a.end.is_some() && a.remaining() == 0;
        let still = !self.busy && !self.loading && self.making.is_none();
        // Archives can contain placeholders for missing pictures or only a page
        // of the original message. Let the user review those in the editor first.
        ended
            && !a.observed
            && !refused
            && still
            && !self.waiting()
            && !self.runs_there()
            && self.asked_by(a.input)
    }
    /// The message of the user that a turn answers. An assistant can also begin by itself.
    pub fn asked_by(&self, input: u64) -> bool {
        self.docs.iter().any(|d| d.input == Some(input))
    }
    pub fn retry(&self, id: u64) -> Option<(u64, Message)> {
        let a = self.docs.last()?.attempt.as_ref()?;
        if !self.retries(id) {
            return None;
        }
        let asked = self.docs.iter().find(|d| d.input == Some(a.input))?;
        Some((a.input, asked.message()))
    }
}
