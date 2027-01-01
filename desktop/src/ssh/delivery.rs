//! The window tracks receipts by host-generated project scope and a fresh ID
//! per send/steer. Never retry an uncertain send. Older hosts keep their path.
use super::*;
use crate::{
    app::Popup,
    dialog::Dialog,
    kit::{Look, press_small, tip},
    theme::Ink,
    view::{El, cut, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, container, row, tooltip},
};
use std::time::Duration;

#[derive(Clone)]
pub enum Action {
    Check,
    Open,
    Close,
    Attach(String),
    History(String),
    Reviewed(u64, String, bool),
    Result(u64, u64, String, Result<Value, String>),
}

#[derive(Default)]
pub(crate) struct Delivery {
    run: String,
    /// The run was not sent from here. It was found when the window was opened again.
    found: bool,
    /// Known only from the message in the queue that it answers.
    claim: bool,
    /// The queue went on by itself when the connection to the answer broke.
    pub(super) queue_went: bool,
    prior: Vec<Prior>,
    /// Tab turn of the original send, independent of later receipt reads.
    pub(super) sent_at: u64,
    /// Automatic returns still at the start of the box while other sends
    /// await receipts. These messages are already part of the saved draft.
    pub(super) returned: Vec<(u64, crate::worker::Message)>,
    // Remember what was actually requested, independently of the setting
    // and any later steering receipt.
    persistent_run: bool,
    /// The host has turned the last message down.
    pub(crate) refused: bool,
    pub(super) recover: Option<crate::worker::Message>,
    // The host has reserved the head. Keep the exact row and its local files
    // independently of the transcript, which can be replaced on reconnect.
    pub(super) claimed: Option<(huddlemux_core::queue::Entry, Vec<crate::pictures::Shot>)>,
    pub(super) active_entry: Option<u64>,
    pub(super) uncertain_entry: Option<u64>,
    /// This window was told how the turn of this row failed, so it stands in the chat.
    pub(super) failed_entry: Option<u64>,
    pub(super) legacy_claim: bool,
    // The run may be observed from another window. Track ownership of
    // this window's files separately from the run being watched.
    upload: Option<(u64, String)>,
    steer_upload: Option<(u64, String)>,
    accepted_entries: Vec<(u64, String)>,
    latest: String,
    stage: &'static str,
    outcome: Option<Outcome>,
    next: Option<Instant>,
    reading: bool,
    retries: u8,
    pub(super) runs: Option<Vec<Value>>,
    pub(super) reviewing: Option<(u64, chats::Want, String)>,
    pub(super) review_ready: Option<(chats::Want, String)>,
    pending: Option<String>,
}
struct Prior {
    id: String,
    sent_at: u64,
    draft: crate::worker::Message,
    next: Instant,
}
const SENDING: &str = "Gönderiliyor…";
const UNKNOWN: &str = "! Teslim doğrulanamadı";
const WAIT: &str = "Mesajın ulaştı, asistan bekleniyor";
const THERE: &str = "Mesajın ulaştı";
/// The assistant has it. Nobody has to be told: the chat shows how it works on it.
const OK: &str = "accepted";

// The host keeps delivery="accepted" after the first output, even if the
// worker later dies. A receipt describes both delivery and execution.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Done,
    Failed,
    Interrupted,
    Cancelled,
}

fn valid(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
}
impl Delivery {
    /// A reconnect can replace the transcript before the receipt arrives.
    /// Each unresolved send still owns its original words and selections.
    pub(crate) fn outstanding(&self) -> impl Iterator<Item = (u64, &crate::worker::Message)> {
        let current = self
            .recover
            .as_ref()
            .filter(|_| self.stage != OK && self.outcome != Some(Outcome::Done));
        self.prior
            .iter()
            .map(|p| (p.sent_at, &p.draft))
            .chain(current.map(|draft| (self.sent_at, draft)))
    }
    pub(crate) fn needs_recovery(&self) -> bool {
        self.outstanding().next().is_some()
    }
    pub(super) fn shows_steps(frame: &Value) -> bool {
        !items(&frame["tools"]).is_empty()
            || items(&frame["entries"])
                .iter()
                .any(|row| row["step"].is_object())
    }
    /// The first answer or the final poll can settle a send before its receipt.
    pub(crate) fn poll_changes_draft(&self, frame: &Value) -> bool {
        let reply = &frame["reply"];
        self.recover.is_some()
            && (reply["active"] == false
                || reply["delta"].as_str().is_some_and(|s| !s.is_empty())
                || Self::shows_steps(frame))
    }
    pub(crate) fn queue_pending(&self) -> bool {
        self.claimed.is_some() || self.active_entry.is_some() || self.queue_uncertain()
    }
    /// The host has reserved the message that began the turn, and nobody has read it yet.
    pub(super) fn first_unread(&self) -> bool {
        self.claimed.is_some() || self.active_entry.is_some()
    }
    /// Something waits for that, so it is asked about sooner.
    pub(super) fn sooner(&mut self, wait: Duration) {
        if self.latest == self.run
            && let Some(next) = &mut self.next
        {
            *next = (*next).min(Instant::now() + wait)
        }
    }
    pub(crate) fn queue_uncertain(&self) -> bool {
        self.uncertain_entry.is_some()
    }
    pub(crate) fn claimed_row(
        &self,
    ) -> Option<(&huddlemux_core::queue::Entry, &[crate::pictures::Shot])> {
        self.claimed
            .as_ref()
            .map(|(row, pictures)| (row, pictures.as_slice()))
    }
    pub(super) fn submitted(&mut self, id: u64) {
        self.upload = valid(&self.run).then(|| (id, self.run.clone()));
    }
    pub(super) fn steering_row(&mut self, id: u64) {
        self.steer_upload = Some((id, self.latest.clone()));
    }
    /// The direction with this ticket is on its way, although this window has not sent it, or
    /// before the connection broke. False when it is no ticket.
    pub(super) fn steers_again(&mut self, id: u64, ticket: &str) -> bool {
        if !valid(ticket) {
            return false;
        }
        ticket.clone_into(&mut self.latest);
        self.steer_upload = Some((id, ticket.to_owned()));
        (self.outcome, self.reading, self.retries) = (None, false, 0);
        self.acknowledged(true);
        true
    }
    /// The host has not taken the last direction, so nothing is to be heard of it any more.
    pub(super) fn steer_refused(&mut self) {
        self.steer_upload = None;
        if self.latest == self.run {
            return;
        }
        self.latest.clone_from(&self.run);
        (self.outcome, self.reading, self.retries) = (None, false, 0);
        (self.stage, self.next) = (OK, None);
        if self.first_unread() {
            self.acknowledged(true)
        }
    }
    /// The message of the queue that began the turn was refused and goes once more.
    pub(super) fn goes_again(&mut self, req: &mut Value, id: u64) -> Result<(), String> {
        let queue_went = self.queue_went;
        self.issue(req, self.persistent_run)?;
        self.queue_went = queue_went;
        self.submitted(id);
        Ok(())
    }
    pub(super) fn accepted_steer(&mut self, id: u64) {
        self.remember_acceptance(id, &self.latest.clone());
        self.steer_upload = None;
    }
    pub(crate) fn upload_ticket(&self, id: u64) -> &str {
        self.steer_upload
            .as_ref()
            .filter(|(row, _)| *row == id)
            .or_else(|| self.upload.as_ref().filter(|(row, _)| *row == id))
            .map_or("", |(_, ticket)| ticket.as_str())
    }
    pub(crate) fn restore_upload(&mut self, id: u64, ticket: &str) {
        if self.active_entry == Some(id) && ticket == self.run {
            self.submitted(id);
        }
    }
    pub(crate) fn accepted_upload(&self, id: u64, ticket: &str) -> bool {
        !ticket.is_empty()
            && self
                .accepted_entries
                .iter()
                .any(|(row, accepted)| *row == id && accepted == ticket)
    }
    fn remember_acceptance(&mut self, id: u64, ticket: &str) {
        if valid(ticket) && !self.accepted_upload(id, ticket) {
            self.accepted_entries.insert(0, (id, ticket.to_owned()));
            self.accepted_entries.truncate(32);
        }
    }
    pub(super) fn read_acceptances(&mut self, queue: &Value) {
        // Merge with live receipts. A stale snapshot can predate the last
        // acceptance, and older hosts report only bare row IDs.
        for id in items(&queue["accepted"])
            .iter()
            .take(16)
            .rev()
            .filter_map(Value::as_u64)
        {
            if let Some(ticket) = queue["accepted_deliveries"][id.to_string()].as_str() {
                self.remember_acceptance(id, ticket);
            }
        }
    }
    pub(super) fn retire_steer(&mut self) -> Option<u64> {
        if let Some((id, ticket)) = &self.steer_upload
            && self.accepted_upload(*id, ticket)
        {
            return self.steer_upload.take().map(|(id, _)| id);
        }
        None
    }
    pub(super) fn retire_upload(&mut self) -> Option<u64> {
        let (id, ticket) = self.upload.as_ref()?;
        if self.accepted_upload(*id, ticket) {
            return self.upload.take().map(|(id, _)| id);
        }
        None
    }
    pub(super) fn forget_upload(&mut self) {
        self.upload = None;
        self.steer_upload = None;
    }
    /// Observe a pending delivery after a restart without reissuing its send.
    pub(super) fn observe_claim(&mut self, id: &str, entry: u64) {
        if !valid(id) {
            return;
        }
        if self.run != id {
            (self.persistent_run, self.claim) = (false, true);
            self.run = id.into();
            self.outcome = None;
            self.recover = None;
        }
        self.active_entry = Some(entry);
        self.latest.clone_from(&self.run);
        self.stage = WAIT;
        self.next = Some(Instant::now());
    }
    pub(super) fn accepted_claim(&mut self) -> Option<u64> {
        let id = self
            .claimed
            .take()
            .map(|(row, _)| row.id)
            .or_else(|| self.active_entry.take())?;
        self.remember_acceptance(id, &self.run.clone());
        Some(id)
    }
    pub(super) fn issue(&mut self, req: &mut Value, persistent: bool) -> Result<(), String> {
        use huddlemux_core::remote::random_code;
        let id = format!("{}{}", random_code()?, &random_code()?[..8]);
        if req["op"] == "send" {
            self.returned.clear();
            if let Some(draft) = self.recover.take()
                && self.outcome != Some(Outcome::Done)
                && valid(&self.run)
            {
                self.prior.push(Prior {
                    id: self.run.clone(),
                    sent_at: self.sent_at,
                    draft,
                    next: Instant::now(),
                });
            }
            self.run.clone_from(&id);
            self.recover = None;
            self.persistent_run = persistent;
            (self.found, self.queue_went) = (false, false);
            req["persistent"] = json!(self.persistent_run);
        }
        req["delivery_id"] = json!(id);
        self.latest = id;
        self.stage = SENDING;
        self.outcome = None;
        self.reading = false;
        self.refused = false;
        self.retries = 0;
        self.next = None;
        Ok(())
    }
    pub(super) fn prior_due(&mut self) -> Option<Value> {
        let prior = self.prior.iter_mut().find(|p| p.next <= Instant::now())?;
        prior.next = Instant::now() + Duration::from_secs(10);
        Some(json!({"op":"receipt","delivery_id":prior.id}))
    }
    pub(super) fn prior_reply(&mut self, v: &Value) -> Option<(u64, crate::worker::Message)> {
        let index = self.prior.iter().position(|p| v["delivery_id"] == p.id)?;
        if v["delivery"] == "accepted" || v["state"] == "done" {
            self.prior.remove(index);
            return None;
        }
        if matches!(v["state"].as_str(), Some("starting" | "running")) {
            return None;
        }
        let prior = self.prior.remove(index);
        Some((prior.sent_at, prior.draft))
    }
    pub(super) fn matches(&self, v: &Value) -> bool {
        !self.latest.is_empty() && v["delivery_id"] == self.latest
    }
    pub(super) fn matches_steer(&self, poll: &Value) -> bool {
        match poll.get("steer_delivery_id") {
            None => true, // Older hosts send only the serial.
            Some(id) if self.latest == self.run => id.is_null(),
            Some(id) => id.as_str() == Some(self.latest.as_str()),
        }
    }
    pub(super) fn for_run(&self, v: &Value) -> bool {
        self.matches(v) && self.run == self.latest
    }
    pub(super) fn pending_send(&self) -> bool {
        self.stage == SENDING && self.latest == self.run
    }
    pub(super) fn revoke(&mut self) {
        self.pending = None;
        self.runs = None;
    }
    /// The host has the message, and it is the one that decides whether the answer goes on
    /// without a connection. An older one does not say it.
    pub(super) fn settle_run(&mut self, v: &Value) {
        if let Some(persistent) = v["persistent"].as_bool()
            && v["delivery_id"] == self.run
        {
            self.persistent_run = persistent
        }
    }
    pub(super) fn live_ticket(&self) -> Option<&str> {
        (self.persistent_run && valid(&self.run)).then_some(self.run.as_str())
    }
    /// Goes on with a run that this window did not send. False when it is no run, or when it
    /// was tried before.
    pub(super) fn takes_up(&mut self, id: &str) -> bool {
        let claim = std::mem::take(&mut self.claim);
        if !valid(id) || self.run == id && !claim {
            return false;
        }
        (self.run, self.latest) = (id.into(), id.into());
        (self.persistent_run, self.found) = (true, true);
        (self.recover, self.outcome) = (None, None);
        self.retries = 0;
        self.acknowledged(true);
        true
    }
    /// The host has to know that closing writing here does not stop what others have begun.
    pub(super) fn attaches(&self, id: &str) -> Value {
        json!({"op":"attach","delivery_id":id,"found":self.found})
    }
    /// Such a run cannot be followed. True when it was one.
    pub(super) fn gives_up(&mut self) -> bool {
        if !std::mem::take(&mut self.found) {
            return false;
        }
        self.persistent_run = false;
        (self.stage, self.next) = ("", None);
        true
    }
    pub(crate) fn tracked(&self) -> bool {
        !self.run.is_empty()
    }
    pub(crate) fn awaiting_receipt(&self) -> bool {
        self.tracked()
            && self.outcome.is_none()
            && (self.pending_send() || self.next.is_some() || self.reading)
    }
    pub(super) fn rejoin(&mut self) -> Self {
        let mut d = std::mem::take(self);
        d.pending = None;
        // The chat is read again, and what it says of the failure may be gone then.
        d.failed_entry = None;
        d.runs = None;
        d.reviewing = None;
        d.review_ready = None;
        d.reading = false;
        d.retries = 0;
        if !d.latest.is_empty() {
            d.next = Some(Instant::now());
        }
        d
    }
    pub(super) fn acknowledged(&mut self, ok: bool) {
        if !self.latest.is_empty() {
            self.stage = if ok { WAIT } else { UNKNOWN };
            self.next = Some(Instant::now() + Duration::from_secs(1));
        }
    }
    pub(super) fn accepted(&mut self) {
        if !self.latest.is_empty() {
            self.stage = OK;
            self.next = None;
        }
    }
    pub(super) fn due(&mut self) -> Option<Value> {
        if self.next.is_some_and(|n| n <= Instant::now()) {
            self.next = None;
            self.reading = true;
            Some(json!({"op":"receipt","delivery_id":self.latest}))
        } else {
            None
        }
    }
    // A read can be retried, but the original send must never be replayed.
    pub(super) fn receipt_error(&mut self, busy: bool) -> Option<crate::worker::Message> {
        self.reading = false;
        if self.outcome.is_some()
            || self.latest.is_empty()
            || self.stage == OK && self.latest != self.run
        {
            return None;
        }
        if self.retries < 3 {
            self.next = Some(Instant::now() + Duration::from_secs(1 << self.retries));
            self.retries += 1;
            return None;
        }
        self.next = None;
        if self.stage == OK {
            return None;
        }
        self.stage = UNKNOWN;
        if !busy && self.latest == self.run {
            self.recover.take()
        } else {
            None
        }
    }
    pub(super) fn received(&mut self, v: &Value, busy: bool) {
        if !self.matches(v) {
            return;
        }
        self.reading = false;
        if self.outcome.is_some() {
            return;
        }
        if self.for_run(v) {
            self.outcome = match v["state"].as_str() {
                Some("done") => Some(Outcome::Done),
                Some("failed") => Some(Outcome::Failed),
                Some("interrupted") => Some(Outcome::Interrupted),
                Some("cancelled") => Some(Outcome::Cancelled),
                _ => None,
            };
            if self.outcome.is_some() {
                self.next = None;
            }
        }
        let accepted = v["delivery"] == "accepted";
        if self.stage == OK && !accepted {
            return;
        }
        if self.for_run(v) && (accepted || self.outcome == Some(Outcome::Done)) {
            self.recover = None;
        }
        let active = matches!(v["state"].as_str(), Some("starting" | "running"));
        self.stage = match v["delivery"].as_str() {
            Some("accepted") => OK,
            Some("received") if busy || active => WAIT,
            Some("received") => THERE,
            Some("failed") => "! Teslim başarısız",
            _ => UNKNOWN,
        };
        // After reconnect a persistent worker can still be running without
        // a live poll. Only read its receipt, never replay the original send.
        let detached = !busy && self.for_run(v) && active;
        self.next = (self.outcome.is_none() && (self.stage == WAIT && busy || detached))
            .then(|| Instant::now() + Duration::from_secs(10));
        if self.next.is_some() {
            self.retries = 0;
        }
    }
    pub(super) fn finished(&mut self) -> Option<crate::worker::Message> {
        // A steering receipt only describes that direction. If the original
        // queue claim is still unresolved, check its own receipt at turn end.
        if self.claimed.is_some() && self.run != self.latest {
            self.latest.clone_from(&self.run);
            self.stage = WAIT;
            self.outcome = None;
        }
        if !self.tracked() || self.run != self.latest {
            return None;
        }
        // A terminal receipt can beat the last live poll. In that case we
        // already know whether a draft needs recovery, even if the link drops.
        match self.outcome {
            Some(Outcome::Done) => None,
            Some(_) => self.recover.take(),
            None => {
                self.next = Some(Instant::now());
                None
            }
        }
    }
    pub(super) fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    pub(super) fn label(&self) -> &'static str {
        match self.outcome {
            Some(Outcome::Failed) => "! Yanıt başarısız",
            Some(Outcome::Interrupted) => "! Yanıt kesildi",
            Some(Outcome::Cancelled) => "Yanıt durduruldu",
            _ if self.stage == OK => "",
            _ => self.stage,
        }
    }
}

fn seen_path(space: &str, id: &str) -> Option<PathBuf> {
    if !valid(id) {
        return None;
    }
    let dir = huddlemux_core::system::own().ok()?.join("ssh-read");
    if dir.is_symlink() {
        return None;
    }
    Some(dir.join(format!("{:016x}-{id}", huddlemux_core::cache::hash(space))))
}

fn event(a: Action) -> Msg {
    message(Ui::Delivery(a))
}
impl App {
    /// History pages don't identify individual deliveries. A validated read
    /// may offer a receipt, but only the reader can confirm this result.
    pub(super) fn delivery_read(&mut self, id: u64) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(s) = &mut t.ssh else {
            return Task::none();
        };
        let Some((serial, want, ticket)) = s.delivery.reviewing.take() else {
            return Task::none();
        };
        let space = s.space.clone();
        if serial != s.cache_id
            || t.loading
            || t.docs.is_empty()
            || !want.is(t, &space)
            || self.current().id != id
            || self.page != Page::Chat
        {
            return Task::none();
        }
        self.tab().ssh.as_mut().unwrap().delivery.review_ready = Some((want, ticket));
        Task::none()
    }

    fn confirm_result(&mut self, id: u64, ticket: String, seen: bool) -> Task<Msg> {
        let t = self.current();
        let Some(s) = &t.ssh else { return Task::none() };
        let Some((want, expected)) = &s.delivery.review_ready else {
            return Task::none();
        };
        if t.id != id
            || t.loading
            || self.page != Page::Chat
            || s.lost
            || !valid(&ticket)
            || &ticket != expected
            || !want.is(t, &s.space)
        {
            return Task::none();
        }
        let space = s.space.clone();
        self.tab().ssh.as_mut().unwrap().delivery.review_ready = None;
        if !seen {
            return Task::none();
        }
        for target in self
            .tabs
            .iter_mut()
            .filter_map(|tab| tab.ssh.as_mut())
            .filter(|target| target.space == space)
        {
            if let Some(rows) = &mut target.delivery.runs {
                for row in rows.iter_mut().filter(|row| row["delivery_id"] == ticket) {
                    row["seen"] = json!(true);
                }
            }
        }
        blocking(
            move || {
                let Some(path) = seen_path(&space, &ticket) else {
                    return Ok(());
                };
                huddlemux_core::system::private(path.parent().unwrap())
                    .and_then(|_| huddlemux_core::system::atomic(&path, b""))
                    .map_err(|e| e.to_string())
            },
            Msg::Saved,
        )
    }
    pub(super) fn delivery_event(&mut self, action: Action) -> Task<Msg> {
        if let Action::Reviewed(id, ticket, seen) = action {
            return self.confirm_result(id, ticket, seen);
        }
        let tab_id = self.current().id;
        let owner_id = match &action {
            Action::Result(_, id, ..) => *id,
            _ => tab_id,
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == owner_id) else {
            return Task::none();
        };
        let Some(s) = &tab.ssh else {
            return Task::none();
        };
        let space = s.space.clone();
        if matches!(action, Action::Check) {
            if !s.lost && s.uncertain && s.delivery.tracked() && !tab.busy {
                let d = &mut self.tab().ssh.as_mut().unwrap().delivery;
                d.next = Some(Instant::now());
                d.retries = 0;
                return self.ssh_pulse();
            }
            return Task::none();
        }
        let Some(link) = self
            .ssh
            .links
            .get(&space)
            .filter(|l| l.knows(lasting::RUNS) && !l.pipe.closed())
        else {
            return Task::none();
        };
        let write = link.write;
        if !write && matches!(action, Action::Attach(_)) {
            return self.toast(Toast::error(READS));
        }
        if let Action::History(id) = &action {
            let Some(run) = s
                .delivery
                .runs
                .as_ref()
                .and_then(|rows| rows.iter().find(|r| r["delivery_id"] == *id))
            else {
                return Task::none();
            };
            let session = get(run, "session");
            let Some(conn) = provider(&get(run, "provider")) else {
                return Task::none();
            };
            if !safe_id(&session)
                || !valid(id)
                || !matches!(
                    run["state"].as_str(),
                    Some("done" | "failed" | "cancelled" | "interrupted")
                )
            {
                return Task::none();
            }
            let want = chats::Want {
                project: link.root.clone(),
                conn,
                session,
            };
            self.close_popup();
            return self.ssh_visit(want, Some(id.clone()));
        }
        let gen_id = link.generation;
        let root = link.root.clone();
        let pipe = link.pipe.clone();
        if let Action::Result(g, id, request, result) = action {
            if g != gen_id {
                return Task::none();
            }
            let Some(owner) = self
                .tabs
                .iter_mut()
                .find(|t| t.id == id && t.ssh.as_ref().is_some_and(|s| s.space == space))
            else {
                return Task::none();
            };
            let d = &mut owner.ssh.as_mut().unwrap().delivery;
            if d.pending.as_ref() != Some(&request) {
                return Task::none();
            }
            d.pending = None;
            let v = match result {
                Ok(v) => v,
                Err(e) => return self.toast(Toast::error(e)),
            };
            if request.is_empty() {
                d.runs = Some(
                    items(&v["runs"])
                        .iter()
                        .filter(|r| valid(&get(r, "delivery_id")))
                        .take(64)
                        .cloned()
                        .collect(),
                );
                return Task::none();
            }
            if !write {
                return Task::none();
            }
            if self.popup == Some(Popup::SshRuns(id)) {
                self.popup = None;
            }
            d.runs = None;
            d.retries = 0;
            let key = number(&v, "key");
            let revision = number(&v, "revision");
            let Some(conn) = provider(&get(&v, "provider")) else {
                return self.ssh_unsupported();
            };
            if key == 0 || revision == 0 || v["active"] != true {
                return self.ssh_unsupported();
            }
            if let Some(t) = self.tabs.iter().find(|t| {
                t.busy
                    && t.ssh.as_ref().is_some_and(|s| {
                        s.space == space && (s.key == key || s.delivery.run == request)
                    })
            }) {
                return if tab_id == id {
                    self.update(Msg::Focus(t.id))
                } else {
                    Task::none()
                };
            }
            // A separate live view preserves existing drafts and scrollback.
            let focus = tab_id == id;
            let id = self.ssh_tab(&space, conn, Some(&v));
            let t = self.tabs.last_mut().unwrap();
            let target = t.ssh.as_mut().unwrap();
            target.revision = revision;
            target.delivery.persistent_run = true;
            target.delivery.run = request.clone();
            target.delivery.latest = request;
            target.delivery.acknowledged(true);
            t.turn += 1;
            t.busy = true;
            t.title = "Uzak görev".into();
            t.steps_begin();
            t.begin_turn("Uzak görev".into(), None, None);
            self.attached_queue(id, &v);
            let pulse = self.ssh_pulse();
            if focus {
                return Task::batch([self.update(Msg::Focus(id)), pulse]);
            }
            return pulse;
        }
        if matches!(action, Action::Close) {
            self.close_popup();
            return Task::none();
        }
        let popup = Popup::SshRuns(tab_id);
        let opening = self.popup != Some(popup);
        // Reopening during a list refresh reuses the outstanding request.
        if matches!(action, Action::Open) && s.delivery.pending.is_some() {
            self.popup = Some(popup);
            return Task::none();
        }
        let d = &mut self.tab().ssh.as_mut().unwrap().delivery;
        let req = match action {
            Action::Open if d.pending.is_none() => {
                if opening {
                    d.runs = None;
                }
                String::new()
            }
            Action::Attach(id)
                if d.pending.is_none()
                    && valid(&id)
                    && d.runs
                        .as_ref()
                        .is_some_and(|rows| rows.iter().any(|v| v["delivery_id"] == id)) =>
            {
                id
            }
            _ => return Task::none(),
        };
        d.pending = Some(req.clone());
        if req.is_empty() {
            self.popup = Some(popup);
        }
        let query = if req.is_empty() {
            json!({"op":"runs","project":root,"history":true})
        } else {
            json!({"op":"attach","project":root,"delivery_id":req})
        };
        blocking(
            move || {
                pipe.exchange(query).map(|(_, mut v)| {
                    if let Some(rows) = v.get_mut("runs").and_then(Value::as_array_mut) {
                        for row in rows.iter_mut().take(64).filter(|r| r.is_object()) {
                            row["seen"] = json!(
                                seen_path(&space, &get(row, "delivery_id"))
                                    .is_some_and(|p| p.is_file())
                            );
                        }
                    }
                    v
                })
            },
            move |res| event(Action::Result(gen_id, tab_id, req.clone(), res)),
        )
    }

    pub(crate) fn delivery_panel(&self, owner: u64, c: Ink) -> El<'_> {
        let t = self.current();
        let Some(s) = t.ssh.as_ref().filter(|_| t.id == owner) else {
            return self.scrim(Msg::Escape, false);
        };
        let d = &s.delivery;
        let rows = d.runs.as_deref().unwrap_or_default();
        let write = self.ssh_link().is_some_and(|l| l.write);
        let mut list = column![].spacing(8);
        if rows.is_empty() {
            let state = if d.pending.is_some() {
                "Yükleniyor…"
            } else if d.runs.is_none() {
                "Uzak görevler alınamadı."
            } else {
                "Çalışan uzak görev yok."
            };
            list = list.push(small(state, c.muted))
        }
        for run in rows {
            let id = get(run, "delivery_id");
            let session = get(run, "session");
            let state = get(run, "state");
            let active =
                run["following"] == true || matches!(state.as_str(), "running" | "starting");
            let label = match state.as_str() {
                _ if active => "Çalışıyor",
                "done" => "Tamamlandı",
                "cancelled" => "Durduruldu",
                "failed" => "Başarısız",
                "interrupted" => "Kesildi",
                _ => "Çalışıyor",
            };
            let when = run["at"]
                .as_i64()
                .filter(|at| huddlemux_core::time::plausible(*at))
                .map(|at| {
                    format!(
                        "{} {}",
                        huddlemux_core::time::calendar(at),
                        huddlemux_core::time::clock(at)
                    )
                })
                .unwrap_or_default();
            let badge = if !active && run["seen"] != true {
                "● "
            } else {
                ""
            };
            let title = [
                format!("{badge}{}", crate::lang::say(label)),
                get(run, "provider"),
                cut(&session, 36),
                when,
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            list = list.push(
                row![
                    container(tip(small(title, c.fg), id.clone(), tooltip::Position::Top))
                        .width(Fill),
                    press_small(
                        if active {
                            "Bağlan"
                        } else {
                            "Geçmişi incele"
                        },
                        Look::Outline,
                        (d.pending.is_none() && (active && write || !active && safe_id(&session)))
                            .then(|| event(if active {
                                Action::Attach(id)
                            } else {
                                Action::History(id)
                            }))
                    )
                ]
                .align_y(Center),
            );
        }
        let close = event(Action::Close);
        let help = match (write, self.prefs.far.lasting) {
            (true, true) => {
                "Yanıtlar bağlantı kesilse de orada sürer. Yazma iznini kapatmak bağlı işleri durdurur."
            }
            (true, false) => {
                "Bağlantı kesilince yanıtlar durur. Sürmeleri için Ayarlar → Uzak erişim’deki “Bağlantı kesilse de yanıt sürsün” seçeneğini aç."
            }
            _ => {
                "Görevleri inceleyebilirsin. Çalışan bir göreve bağlanmak için sohbette yazmayı aç."
            }
        };
        self.dialog(
            Dialog {
                sign: crate::view::glyph("server", c.fg, 18.),
                title: "Uzak görevler".into(),
                body: column![small(help, c.muted), list],
                bar: row![
                    press_small(
                        "Yenile",
                        Look::Outline,
                        d.pending.is_none().then(|| event(Action::Open))
                    ),
                    press_small("Kapat", Look::Outline, Some(close.clone()))
                ],
                width: 620.,
                leave: close,
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_tasks_can_be_dismissed_while_loading_without_replaying() {
        use crate::ssh::follow::tests::{app, settle};
        let (mut a, host) = app(true);
        let id = a.current().id;
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .features
            .push("persistent-v1".into());
        host.says(json!({"runs":[{"delivery_id":"a".repeat(32),"state":"done","provider":"codex","session":"old"}]}));
        let task = a.delivery_event(Action::Open);
        assert_eq!(a.popup, Some(Popup::SshRuns(id)));
        let _ = a.update(Msg::Escape);
        assert!(a.popup.is_none());
        let _ = a.delivery_event(Action::Open);
        assert_eq!(a.popup, Some(Popup::SshRuns(id)));
        let _ = a.delivery_event(Action::Close);
        settle(&mut a, task);
        assert!(a.popup.is_none());
        assert_eq!(host.asked().iter().filter(|q| q["op"] == "runs").count(), 1);
    }

    #[test]
    fn opening_a_history_page_does_not_prove_the_requested_result_was_seen() {
        for scenario in ["success", "failed", "other", "unlisted"] {
            let mut a = App::new().0;
            a.far("Ofis", "/srv/site".into());
            a.page = Page::Chat;
            let owner = a.current().id;
            let ticket = "a".repeat(32);
            let space = a.current().ssh.as_ref().unwrap().space.clone();
            let link = a.ssh.links.get_mut(&space).unwrap();
            link.features.push("persistent-v1".into());
            if scenario != "unlisted" {
                link.rows = vec![json!({"key":17,"provider":"claude","session":"s1"})];
            }
            let row = json!({"delivery_id":ticket,"provider":"claude","session":"s1",
                "state":"done","seen":false});
            a.tab().ssh.as_mut().unwrap().delivery.runs = Some(vec![row]);
            let _ = a.delivery_event(Action::History(ticket));
            let seen = |a: &App| {
                let tab = a.tabs.iter().find(|t| t.id == owner).unwrap();
                let d = &tab.ssh.as_ref().unwrap().delivery;
                d.runs.as_ref().unwrap()[0]["seen"] == true
            };
            assert!(!seen(&a));
            if scenario == "unlisted" {
                assert_eq!(a.current().id, owner);
                continue;
            }
            let (id, turn) = (a.current().id, a.current().turn);
            assert_ne!(id, owner);
            if scenario == "other" {
                a.tab().chat.id = Some("s2".into());
            }
            let result = if scenario == "failed" {
                Err("missing".into())
            } else {
                Ok((
                    1,
                    json!({"v":1,"revision":0,"active":false,"offset":0,
                    "messages":[{"user":true,"text":"loaded"}]}),
                ))
            };
            let _ = a.ssh_reply(0, &space, id, turn, Op::Read(false), result);
            assert!(!seen(&a), "{scenario}");
            let _ = a.delivery_event(Action::Reviewed(id, "b".repeat(32), true));
            assert!(!seen(&a));
            let _ = a.delivery_event(Action::Reviewed(id, "a".repeat(32), true));
            assert_eq!(seen(&a), scenario == "success", "{scenario}");
        }
    }

    fn queued_run() -> (App, String, String) {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .features
            .extend(["delivery-v1".into(), "queue-claims-v1".into()]);
        let t = a.tab();
        t.chat.id = Some("s1".into());
        t.draft = iced::widget::text_editor::Content::with_text("separate draft");
        t.followups.queue.add("first".into(), 3).unwrap();
        t.followups.queue.add("second".into(), 3).unwrap();
        t.followups
            .insert_pictures(1, crate::pictures::kept(vec!["first.png".into()]));
        let target = t.ssh.as_mut().unwrap();
        target.key = 7;
        // The upload has just returned its host-side handle.
        target.files.push("a".repeat(24));
        let _ = a.dequeue();
        let s = a.tab().ssh.as_mut().unwrap();
        s.files.clear();
        let space = s.space.clone();
        let ticket = s.delivery.run.clone();
        assert!(valid(&ticket));
        assert!(s.delivery.queue_pending());
        (a, space, ticket)
    }
    #[test]
    fn failed_queued_turn_keeps_the_exact_head_unless_the_agent_accepted_it() {
        for accepted in [false, true] {
            for early in [false, true] {
                let (mut a, space, ticket) = queued_run();
                let (id, turn) = (a.current().id, a.current().turn);
                let ack = json!({"_key":7,"revision":1,"delivery_id":ticket,"delivery":"received",
                    "queue":{"version":"v2","serial":2,"paused":false,"claimed":ticket,
                        "rows":[{"id":2,"turn":3,"text":"second"}]}});
                let _ = a.ssh_reply(0, &space, id, turn, Op::Run, Ok((1, ack)));
                let status = if accepted { "accepted" } else { "unknown" };
                let receipt = json!({"delivery_id":ticket, "delivery":status,"state":"failed"});
                if early {
                    let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((2, receipt.clone())));
                }
                let end = json!({"reply":{"v":1,"revision":1,"active":false,"offset":0},
                    "failure":"request_failed","session":"s1"});
                let _ = a.ssh_reply(0, &space, id, turn, Op::Poll, Ok((3, end)));
                for _ in 0..2 {
                    let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((4, receipt.clone())));
                }
                let t = a.current();
                let f = &t.followups;
                assert_eq!(t.draft.text(), "separate draft");
                assert!(!t.busy && !f.ready && f.queue.paused);
                assert_eq!(f.queue.rows().len(), if accepted { 1 } else { 2 });
                assert_eq!(f.pictures(1).len(), usize::from(!accepted));
                assert_eq!(
                    t.ssh.as_ref().unwrap().delivery.queue_uncertain(),
                    !accepted
                );
                if !accepted {
                    let head = &f.queue.rows()[0];
                    assert_eq!((head.id, head.turn, head.text.as_str()), (1, 3, "first"));
                    assert_eq!(f.pictures(1)[0].file.name(), "first.png");
                }
            }
        }
    }
    /// A queued message has gone and the host has it. What it is asked from now on is kept.
    fn queued_run_with_resolution() -> (App, String, String, Arc<std::sync::Mutex<Vec<Value>>>) {
        let (mut a, space, ticket) = queued_run();
        a.ssh_offers(&["claude", "codex"]);
        let link = a.ssh.links.values_mut().next().unwrap();
        link.features.push("queue-resolution-v1".into());
        let heard = a.far_hears();
        let (id, turn) = (a.current().id, a.current().turn);
        let ack = json!({"_key":7,"revision":1,"delivery_id":ticket,"delivery":"received",
            "queue":{"version":"v2","serial":2,"paused":false,"claimed":ticket,
                "rows":[{"id":2,"turn":3,"text":"second"}]}});
        let _ = a.ssh_reply(0, &space, id, turn, Op::Run, Ok((1, ack)));
        (a, space, ticket, heard)
    }
    fn resolutions(heard: &std::sync::Mutex<Vec<Value>>) -> Vec<Value> {
        let heard = heard.lock().unwrap();
        let queue = heard.iter().filter(|v| v["op"] == "queue");
        queue.cloned().collect()
    }
    #[test]
    fn a_queued_message_whose_failure_was_seen_stays_in_the_chat_and_leaves_the_queue() {
        use crate::testing::answers;
        for (early, taken) in [(false, true), (true, true), (false, false)] {
            let (mut a, space, ticket, heard) = queued_run_with_resolution();
            let (id, turn) = (a.current().id, a.current().turn);
            // A used up quota ends the turn before the assistant has said a word.
            let receipt = json!({"delivery_id":ticket,"delivery":"unknown","state":"failed"});
            if early {
                let result = Ok((2, receipt.clone()));
                let _ = answers(a.ssh_reply(0, &space, id, turn, Op::Receipt, result));
            }
            let end = json!({"reply":{"v":1,"revision":1,"active":false,"offset":0},
                "failure":"quota","session":"s1"});
            let _ = answers(a.ssh_reply(0, &space, id, turn, Op::Poll, Ok((3, end))));
            for _ in 0..2 {
                let result = Ok((4, receipt.clone()));
                let _ = answers(a.ssh_reply(0, &space, id, turn, Op::Receipt, result));
            }
            // The host is told once. Until it has answered the message is not given up.
            let told = resolutions(&heard);
            assert_eq!(told.len(), 1, "early {early}: {told:?}");
            assert_eq!(told[0]["change"], "processed");
            assert_eq!(
                (&told[0]["entry"], &told[0]["version"]),
                (&json!(1), &json!("v2"))
            );
            assert_eq!(a.current().followups.queue.rows()[0].text, "first");
            let result = if taken {
                Ok((
                    5,
                    json!({"version":"v3","serial":2,"paused":true,
                    "rows":[{"id":2,"turn":3,"text":"second"}]}),
                ))
            } else {
                Err("Yok.".into())
            };
            let _ = answers(a.ssh_reply(0, &space, id, turn, Op::Queue, result));
            assert_eq!(resolutions(&heard).len(), 1);
            let t = a.current();
            let f = &t.followups;
            let (_, again) = t.retry(turn).unwrap();
            assert_eq!((again.text.as_str(), again.pictures.len()), ("first", 1));
            assert_eq!(t.draft.text(), "separate draft");
            assert!(!t.busy && !f.ready && f.queue.paused);
            let uncertain = t.ssh.as_ref().unwrap().delivery.queue_uncertain();
            assert_eq!(
                (f.queue.rows().len(), uncertain),
                (2 - usize::from(taken), !taken)
            );
            assert_eq!(f.pictures(1).len(), usize::from(!taken));
            if taken {
                assert_eq!((t.notice.as_str(), t.error.as_str()), ("", ""));
            }
        }
    }
    #[test]
    fn a_queued_message_stays_in_the_queue_when_only_the_connection_was_lost() {
        use crate::testing::answers;
        let (mut a, space, ticket, heard) = queued_run_with_resolution();
        let (id, turn) = (a.current().id, a.current().turn);
        for _ in 0..12 {
            let result = Err("Yok.".into());
            let _ = answers(a.ssh_reply(0, &space, id, turn, Op::Poll, result));
        }
        assert!(!a.current().busy);
        let receipt = json!({"delivery_id":ticket,"delivery":"unknown","state":"failed"});
        for _ in 0..2 {
            let result = Ok((2, receipt.clone()));
            let _ = answers(a.ssh_reply(0, &space, id, turn, Op::Receipt, result));
        }
        assert_eq!(resolutions(&heard), Vec::<Value>::new());
        let t = a.current();
        assert_eq!(t.followups.queue.rows()[0].text, "first");
        assert!(t.ssh.as_ref().unwrap().delivery.queue_uncertain());
    }
    #[test]
    fn a_disconnect_before_the_claim_reply_reattaches_files_once_and_never_replays() {
        let (mut a, space, ticket) = queued_run();
        let (id, turn) = (a.current().id, a.current().turn);
        let _ = a.ssh_reply(0, &space, id, turn, Op::Run, Err("lost".into()));
        let row = json!({"session":"s1","provider":"claude","key":8});
        assert!(moved::rejoin(a.tab(), &space, &[row]));
        let read = json!({"unchanged":true, "queue":{"version":"v2","serial":2,"paused":true,
            "claimed":ticket,"rows":[{"id":1,"turn":3,"text":"first"},{"id":2,"turn":3,"text":"second"}]}});
        let _ = a.ssh_reply(0, &space, id, turn, Op::Read(false), Ok((1, read)));
        let receipt = json!({"delivery_id":ticket,"delivery":"unknown","state":"interrupted"});
        for _ in 0..2 {
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((2, receipt.clone())));
        }
        let t = a.current();
        assert_eq!(t.draft.text(), "separate draft");
        assert_eq!(t.turn, turn);
        let f = &t.followups;
        assert!(!t.busy && !f.ready && f.queue.paused && f.show);
        assert_eq!(f.queue.rows().len(), 2);
        assert_eq!(f.pictures(1).len(), 1);
        assert_eq!(f.pictures(1)[0].file.name(), "first.png");
        assert!(t.ssh.as_ref().unwrap().delivery.queue_uncertain());
    }
    #[test]
    fn a_reattached_queue_head_survives_replay_until_its_own_receipt() {
        for accepted in [true, false] {
            let (mut a, space, ticket) = queued_run();
            let t = a.tab();
            let (id, turn) = (t.id, t.turn);
            let s = t.ssh.as_mut().unwrap();
            s.delivery.persistent_run = true;
            s.uncertain = true;
            t.busy = false;
            moved::rejoin(t, &space, &[]);
            t.ssh.as_mut().unwrap().reattach = true;
            let attached = json!({
                "key":8,"revision":1,"session":"s1","active":true,"provider":"claude",
                "queue":{"version":"after","serial":2,"paused":true,"claimed":ticket,
                    "rows":[{"id":1,"turn":3,"text":"first"},{"id":2,"turn":3,"text":"second"}]}
            });
            let _ = a.ssh_reply(0, &space, id, turn, Op::Reattach, Ok((1, attached)));
            assert!(a.current().busy);
            let mut end = json!({"reply":{"v":1,"revision":1,"active":false,"offset":0}});
            let receipt = if accepted {
                end["reply"]["offset"] = json!(2);
                end["reply"]["delta"] = json!("ok");
                json!({"delivery_id":ticket,"delivery":"accepted","state":"done"})
            } else {
                end["failure"] = json!("request_failed");
                json!({"delivery_id":ticket,"delivery":"unknown","state":"failed"})
            };
            let _ = a.ssh_reply(0, &space, id, turn, Op::Poll, Ok((2, end)));
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((3, receipt)));
            let t = a.current();
            assert!(!t.busy && t.followups.queue.paused && !t.followups.ready);
            assert_eq!(t.followups.queue.rows().len(), if accepted { 1 } else { 2 });
            assert_eq!(t.followups.pictures(1).is_empty(), accepted);
            assert_eq!(
                t.ssh.as_ref().unwrap().delivery.queue_uncertain(),
                !accepted
            );
            assert_eq!(t.draft.text(), "separate draft");
        }
    }
    #[test]
    fn an_older_queue_read_cannot_undo_a_known_acceptance() {
        let (mut a, space, ticket) = queued_run();
        a.tab()
            .followups
            .insert_pictures(2, crate::pictures::kept(vec!["second.png".into()]));
        let (id, turn) = (a.current().id, a.current().turn);
        let _ = a.ssh_reply(0, &space, id, turn, Op::Run, Err("lost".into()));
        let row = json!({"session":"s1","provider":"claude","key":8});
        assert!(moved::rejoin(a.tab(), &space, &[row]));
        let receipt = json!({"delivery_id":ticket,"delivery":"accepted","state":"interrupted"});
        let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((2, receipt)));
        let read = json!({"unchanged":true, "queue":{"version":"v2","serial":2,"paused":true,
            "claimed":ticket,"rows":[{"id":1,"turn":3,"text":"first"},{"id":2,"turn":3,"text":"second"}]}});
        let _ = a.ssh_reply(0, &space, id, turn, Op::Read(false), Ok((1, read)));
        let t = a.current();
        assert_eq!(t.draft.text(), "separate draft");
        assert_eq!(t.followups.queue.rows().len(), 1);
        assert_eq!(t.followups.queue.rows()[0].id, 2);
        assert_eq!(t.followups.pictures(2)[0].file.name(), "second.png");
        assert!(t.followups.pictures(1).is_empty());
        assert!(!t.ssh.as_ref().unwrap().delivery.queue_pending());
    }
    #[test]
    fn acceptance_proof_survives_a_late_snapshot_without_proofs() {
        let mut d = Delivery::default();
        let ticket = "a".repeat(32);
        d.read_acceptances(&json!({"accepted":[1],"accepted_deliveries":{"1":ticket}}));
        d.read_acceptances(&json!({"accepted":[1]}));
        d.read_acceptances(&json!({}));
        assert!(d.accepted_upload(1, &ticket));
        assert!(!d.accepted_upload(1, &"b".repeat(32)));
        assert!(!d.accepted_upload(2, &ticket));
        assert!(!d.accepted_upload(1, ""));
    }
    #[test]
    fn later_sends_preserve_each_unconfirmed_draft_by_ticket() {
        let mut d = Delivery::default();
        let mut receipts = Vec::new();
        for message in ["one", "two", "three"] {
            let mut req = json!({"op":"send"});
            d.issue(&mut req, false).unwrap();
            d.recover = Some(message.into());
            receipts.push(
                json!({"delivery_id":req["delivery_id"],"delivery":"unknown","state":"failed"}),
            );
        }
        assert_eq!(
            d.prior_due().unwrap()["delivery_id"],
            receipts[0]["delivery_id"]
        );
        receipts[1]["delivery"] = json!("accepted");
        assert!(d.prior_reply(&receipts[1]).is_none());
        assert_eq!(d.prior_reply(&receipts[0]).unwrap().1.text, "one");
        assert!(d.prior_reply(&receipts[0]).is_none());
        assert!(d.prior.is_empty());
        assert_eq!(d.recover.unwrap().text, "three");
    }
    #[test]
    fn new_chat_only_unlocks_on_definite_failure() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        let t = a.tab();
        t.chat.id = None;
        let (id, turn) = (t.id, t.turn);
        let s = t.ssh.as_mut().unwrap();
        s.uncertain = true;
        let space = s.space.clone();
        s.delivery.issue(&mut json!({"op":"send"}), false).unwrap();
        s.delivery.recover = Some("test".into());
        let ticket = s.delivery.run.clone();
        for state in ["unknown", "failed"] {
            let v = json!({"delivery_id":ticket,"state":state,"delivery":"unknown"});
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((1, v)));
            assert_eq!(
                a.current().ssh.as_ref().unwrap().uncertain,
                state == "unknown"
            );
            assert_eq!(a.current().draft.text().trim(), "test");
        }
    }
    #[test]
    fn disconnected_run_keeps_its_draft_until_acceptance_or_recovery() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .features
            .push("delivery-v1".into());
        let _ = a.ssh_dispatch(Command::Send("original draft".into()), None);
        let t = a.current();
        let (id, turn) = (t.id, t.turn);
        let target = t.ssh.as_ref().unwrap();
        let space = target.space.clone();
        let ticket = target.delivery.run.clone();
        assert!(valid(&ticket));
        let _ = a.ssh_reply(0, &space, id, turn, Op::Run, Err("lost".into()));
        moved::rejoin(a.tab(), &space, &[]);
        a.tab().docs.clear();
        let receipt = |status: &str| Ok((1, json!({"delivery_id":ticket,"delivery":status})));
        let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, receipt("received"));
        assert!(a.current().draft.text().is_empty());
        assert!(a.current().ssh.as_ref().unwrap().delivery.recover.is_some());
        for _ in 0..2 {
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, receipt("unknown"));
        }
        assert_eq!(a.current().draft.text().trim(), "original draft");
        assert!(!a.current().busy);
    }
    #[test]
    fn a_message_whose_failure_was_seen_stays_in_the_chat_and_not_in_the_box_too() {
        for early in [false, true] {
            let mut a = App::new().0;
            a.far("Ofis", "/srv/site".into());
            let link = a.ssh.links.values_mut().next().unwrap();
            link.features.push("delivery-v1".into());
            let _ = a.ssh_dispatch(Command::Send("only once".into()), None);
            let t = a.current();
            let (id, turn) = (t.id, t.turn);
            let target = t.ssh.as_ref().unwrap();
            let (space, ticket) = (target.space.clone(), target.delivery.run.clone());
            let ack = json!({"_key":7,"revision":1,"delivery_id":ticket,"delivery":"received"});
            let _ = a.ssh_reply(0, &space, id, turn, Op::Run, Ok((1, ack)));
            // A used up quota ends the turn before the assistant has said a word.
            let receipt = json!({"delivery_id":ticket,"state":"failed","delivery":"unknown"});
            if early {
                let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((2, receipt.clone())));
            }
            let end = json!({"reply":{"v":1,"revision":1,"active":false,"offset":0},
                "failure":"quota","session":"s1"});
            let _ = a.ssh_reply(0, &space, id, turn, Op::Poll, Ok((3, end)));
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((4, receipt)));
            let t = a.current();
            assert!(!t.busy && t.retries(turn), "early {early}");
            assert_eq!(t.retry(turn).unwrap().1.text, "only once");
            assert_eq!(t.draft.text().trim(), "", "early {early}");
            assert_eq!(t.notice, "", "early {early}");
        }
    }
    #[test]
    fn a_disconnect_before_agent_acceptance_preserves_the_unsent_draft_once() {
        for cancelled in [false, true] {
            let mut a = App::new().0;
            a.far("Ofis", "/srv/site".into());
            a.ssh
                .links
                .values_mut()
                .next()
                .unwrap()
                .features
                .push("delivery-v1".into());
            let _ = a.ssh_dispatch(Command::Send("original draft".into()), None);
            let t = a.current();
            let (id, turn) = (t.id, t.turn);
            let target = t.ssh.as_ref().unwrap();
            let space = target.space.clone();
            let ticket = target.delivery.run.clone();
            let _ = a.ssh_reply(0, &space, id, turn, Op::Run, Err("lost".into()));
            moved::rejoin(a.tab(), &space, &[]);
            a.tab().docs.clear();
            a.tab().cancelled = cancelled;
            let status = json!({"delivery_id":ticket,"state":"cancelled","delivery":"unknown"});
            for _ in 0..2 {
                let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((1, status.clone())));
            }
            let t = a.current();
            assert_eq!(
                t.draft.text().trim(),
                if cancelled { "" } else { "original draft" }
            );
            assert!(!t.busy);
            if !cancelled {
                assert!(t.notice.contains("taslağa geri alındı"));
            }
        }
    }
    #[test]
    fn accepted_is_not_a_successful_outcome_after_reconnect() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        let row = json!({"provider":"claude","session":"s1","key":7});
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .rows
            .push(row.clone());
        for (state, label) in [
            ("failed", "! Yanıt başarısız"),
            ("interrupted", "! Yanıt kesildi"),
            ("cancelled", "Yanıt durduruldu"),
            ("done", ""),
        ] {
            let t = a.tab();
            t.chat.id = Some("s1".into());
            t.notice.clear();
            let (id, turn) = (t.id, t.turn);
            let target = t.ssh.as_mut().unwrap();
            target.uncertain = true;
            let space = target.space.clone();
            target
                .delivery
                .issue(&mut json!({"op":"send"}), false)
                .unwrap();
            target.delivery.recover = Some("already sent".into());
            let ticket = target.delivery.run.clone();
            assert!(moved::rejoin(t, &space, std::slice::from_ref(&row)));
            let receipt = |state: &str| {
                Ok((
                    1,
                    json!({
                        "provider":"claude","session":"s1","delivery_id":ticket,
                        "delivery":"accepted","state":state
                    }),
                ))
            };
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, receipt("running"));
            let s = a.tab().ssh.as_mut().unwrap();
            assert!(s.uncertain);
            assert!(s.delivery.awaiting_receipt());
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, receipt(state));
            // A late reply from the previous read cannot undo the outcome.
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, receipt("running"));
            let t = a.current();
            let s = t.ssh.as_ref().unwrap();
            assert_eq!(s.delivery.label(), label);
            assert_eq!(s.uncertain, state != "done");
            assert!(!s.delivery.awaiting_receipt());
            assert!(s.delivery.next.is_none());
            assert!(s.delivery.recover.is_none());
            assert!(t.draft.text().is_empty());
            assert!(!t.busy);
            if state != "done" {
                assert_eq!(t.notice, label);
            }
        }
    }
    #[test]
    fn a_starting_worker_gets_time_and_an_early_terminal_receipt_recovers_once() {
        let mut d = Delivery::default();
        let mut req = json!({"op":"send"});
        d.issue(&mut req, false).unwrap();
        d.recover = Some("draft".into());
        req["state"] = json!("starting");
        req["delivery"] = json!("received");
        d.received(&req, false);
        assert!(d.awaiting_receipt() && d.recover.is_some());
        req["state"] = json!("interrupted");
        req["delivery"] = json!("unknown");
        d.received(&req, true);
        assert_eq!(d.finished().unwrap().text, "draft");
        assert!(d.finished().is_none() && d.due().is_none());
    }
    #[test]
    fn final_poll_checks_the_outcome_even_after_early_acceptance() {
        let mut d = Delivery::default();
        let mut req = json!({"op":"send"});
        d.issue(&mut req, false).unwrap();
        req["delivery"] = json!("accepted");
        req["state"] = json!("running");
        d.received(&req, true);
        assert!(d.next.is_none());
        assert!(d.finished().is_none());
        assert_eq!(
            d.due().unwrap(),
            json!({"op":"receipt","delivery_id":req["delivery_id"]})
        );
        assert!(d.awaiting_receipt());
        assert!(d.receipt_error(false).is_none());
        assert!(d.awaiting_receipt());
        req["state"] = json!("failed");
        d.received(&req, false);
        assert_eq!(d.label(), "! Yanıt başarısız");
        d.issue(&mut json!({"op":"send"}), false).unwrap();
        d.received(&req, false);
        assert_eq!(d.label(), SENDING);
    }
    #[test]
    fn failed_receipt_reads_retry_only_the_receipt_then_recover_once() {
        let mut d = Delivery::default();
        d.issue(&mut json!({"op":"send"}), false).unwrap();
        d.recover = Some("draft".into());
        for _ in 0..3 {
            assert!(d.receipt_error(false).is_none());
            assert!(d.next.is_some());
            d.next = Some(Instant::now());
            assert_eq!(d.due().unwrap()["op"], "receipt");
        }
        assert_eq!(d.receipt_error(false).unwrap().text, "draft");
        assert!(d.next.is_none());
        assert!(d.receipt_error(false).is_none());
    }
    #[test]
    fn an_equal_serial_from_another_ssh_client_cannot_consume_our_message() {
        use crate::follow::Action;
        for (queued, own) in [(true, false), (false, false), (true, true)] {
            let mut a = App::new().0;
            a.far("Ofis", "/srv/site".into());
            a.ssh
                .links
                .values_mut()
                .next()
                .unwrap()
                .features
                .push("delivery-v1".into());
            let t = a.tab();
            t.chat.id = Some("s1".into());
            t.ssh.as_mut().unwrap().key = 7;
            (t.turn, t.busy) = (1, true);
            t.begin_attempt("Run".into(), None);
            t.followups.can_steer = true;
            let action = if queued {
                t.followups.queue.add("Local".into(), 1).unwrap();
                Action::Into(1)
            } else {
                t.draft = iced::widget::text_editor::Content::with_text("Local");
                Action::Steer
            };
            let _ = a.ssh_follow(action);
            let t = a.current();
            let (id, turn) = (t.id, t.turn);
            let s = t.ssh.as_ref().unwrap();
            let space = s.space.clone();
            let mut ticket = s.delivery.latest.clone();
            assert!(valid(&ticket));
            if !own {
                let digit = if ticket.starts_with('1') { "2" } else { "1" };
                ticket.replace_range(..1, digit);
            }
            let poll = json!({"reply":{"v":1,"revision":0,"active":true,"offset":0},
                "steering":"accepted","steer_serial":1,"steer_delivery_id":ticket});
            let _ = a.ssh_reply(0, &space, id, turn, Op::Poll, Ok((1, poll)));
            if !own {
                let _ = a.ssh_reply(0, &space, id, turn, Op::Steer(1), Err("rejected".into()));
            }
            let t = a.current();
            let f = &t.followups;
            assert!(f.direction.is_none());
            assert_eq!(
                t.ssh.as_ref().unwrap().delivery.label(),
                if own { "" } else { UNKNOWN }
            );
            if own {
                assert!(f.queue.rows().is_empty());
            } else if queued {
                assert!(f.queue.paused);
                assert_eq!(f.queue.rows()[0].text, "Local");
            } else {
                assert_eq!(t.draft.text().trim_end(), "Local");
            }
        }
    }
    #[test]
    fn receipt_is_bound_to_the_latest_message_and_steer_has_its_own_id() {
        let mut d = Delivery::default();
        let mut send = json!({"op":"send"});
        d.issue(&mut send, true).unwrap();
        assert_eq!(send["persistent"], true);
        assert!(valid(&get(&send, "delivery_id")));
        let mut steer = json!({"op":"steer"});
        d.issue(&mut steer, true).unwrap();
        assert_ne!(send["delivery_id"], steer["delivery_id"]);
        assert!(steer["persistent"].is_null());
        d.acknowledged(true);
        send["delivery"] = json!("accepted");
        d.received(&send, true);
        assert_eq!(d.label(), WAIT);
        let mut d = d.rejoin();
        assert_eq!(d.due().unwrap()["delivery_id"], steer["delivery_id"]);
        steer["delivery"] = json!("accepted");
        d.received(&steer, false);
        assert_eq!(d.label(), "", "the chat itself shows the rest");
        assert!(d.due().is_none());
    }
    #[test]
    fn attach_uses_host_key_and_revision_and_leaves_existing_draft_alone() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .features
            .push("persistent-v1".into());
        let id = a.current().id;
        let ticket = "0".repeat(32);
        a.tab().draft = iced::widget::text_editor::Content::with_text("draft");
        a.tab().ssh.as_mut().unwrap().delivery.pending = Some(ticket.clone());
        let v = json!({"active":true,"provider":"claude","session":"s1","revision":2,"key":15});
        let _ = a.delivery_event(Action::Result(1, id, ticket.clone(), Ok(v.clone())));
        assert_eq!(a.current().id, id);
        let _ = a.delivery_event(Action::Result(0, id, ticket, Ok(v)));
        let s = a.current().ssh.as_ref().unwrap();
        assert_eq!((s.key, s.revision, s.offset), (15, 2, 0));
        assert!(a.current().busy);
        assert_eq!(
            a.tabs
                .iter()
                .find(|t| t.id == id)
                .unwrap()
                .draft
                .text()
                .trim(),
            "draft"
        );
    }
}
