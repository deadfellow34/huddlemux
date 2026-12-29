//! Queue ownership changes only after an explicit choice. An SSH destination
//! has no session ID until the user starts it. Keep its rows here, paused, in
//! the meantime, including the files that never belong on the bridge.
use super::{Act, App, Connection, Msg, Tab, Task};
use crate::{follow::Action, pictures, ssh::Op};
use huddlemux_core::queue::{Entry, Queue};
use serde_json::{Value, json};
use std::path::PathBuf;

pub(crate) const FEATURE: &str = "queue-handoff-v1";
const CHANGED: &str = "Sıra değişti. Mesajları kontrol edip yeniden dene.";
const FAILED: &str =
    "Sıra aktarımı doğrulanamadı. Mesajlar duraklatıldı. Geçmişi yenileyip sırayı kontrol et.";

#[derive(PartialEq)]
pub(super) struct Waiting {
    owner: String,
    turn: u64,
    version: Option<String>,
    rows: Vec<(u64, u64, String, Vec<PathBuf>)>,
}

impl Waiting {
    pub(super) fn snapshot(app: &App) -> Self {
        let t = app.current();
        let f = &t.followups;
        Self {
            owner: app.usage_owner(),
            turn: t.turn,
            version: t.ssh.as_ref().map(|s| s.queue_version.clone()),
            rows: f
                .queue
                .rows()
                .iter()
                .map(|e| {
                    (
                        e.id,
                        e.turn,
                        e.text.clone(),
                        pictures::paths(f.pictures(e.id)),
                    )
                })
                .collect(),
        }
    }
}

fn same(a: &[Entry], b: &[Entry]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.id == b.id
                && a.turn == b.turn
                && a.text == b.text
                && a.file_revision == b.file_revision
        })
}

impl Tab {
    pub(super) fn handoff_pending(&self) -> bool {
        matches!(self.followups.pending, Some(Action::Handoff))
    }

    /// A named session may still own a saved queue after a lost acknowledgement.
    /// Only a fresh empty host read (with a real queue version) releases it.
    pub(crate) fn detached_queue(&self) -> bool {
        self.followups.staged
            && !self.handoff_pending()
            && (self.chat.id.is_none()
                || self
                    .ssh
                    .as_ref()
                    .is_some_and(|s| !s.queue_version.is_empty()))
    }

    /// Serialize text and opaque attachment metadata. The destination is always a fresh session,
    /// so its IDs can match the locally held pictures without remapping.
    fn queue_write(&mut self, action: Action) -> Value {
        let s = self.ssh.as_ref().unwrap();
        let f = &mut self.followups;
        let rows = f.queue.rows();
        let serial = rows.iter().map(|e| e.id).max().unwrap_or_default();
        let rows = rows
            .iter()
            .map(|e| json!({"id":e.id, "turn":e.turn, "text":e.text,"expected_files":f.pictures(e.id).len(),"file_revision":e.file_revision}))
            .collect::<Vec<_>>();
        let change = if matches!(action, Action::Handoff) {
            "handoff"
        } else {
            "import"
        };
        f.halt();
        f.ready = false;
        f.staged = true;
        f.pending = Some(action);
        json!({"op":"queue","change":change,"version":s.queue_version,"session":self.chat.id,
            "paused":true,"serial":serial,"rows":rows})
    }

    pub(crate) fn import_queue(&mut self) -> Value {
        self.queue_write(Action::Import)
    }

    /// A first read may beat registration of the new queue, or the
    /// acknowledgement of a successful import may have been lost.
    pub(crate) fn reconcile_staged(
        &mut self,
        q: &Queue,
        v: &Value,
        accepted: &[u64],
    ) -> Result<bool, String> {
        let f = &mut self.followups;
        if !f.staged {
            return Ok(false);
        }
        // An older read must not remove the checkpoint while a write is
        // still on the wire. Its own reply (or a fresh read) reconciles it.
        if matches!(f.pending, Some(Action::Handoff | Action::Import)) {
            return Ok(true);
        }
        f.halt();
        f.ready = false;
        let s = self.ssh.as_mut().unwrap();
        s.queue_version.clear();
        // Only an empty snapshot without any accepted checkpoint rows can
        // still be the original detach. Never strip local files on an ID alone.
        let has_receipt = f.queue.rows().iter().any(|e| accepted.contains(&e.id));
        if q.rows().is_empty() && !f.queue.rows().is_empty() && !has_receipt {
            if v["claimed"].as_str().is_some_and(|id| !id.is_empty())
                || v["uncertain"].as_u64().is_some_and(|id| id != 0)
            {
                return Err(FAILED.into());
            }
            // A fresh destination without any version still needs importing.
            // A versioned, empty queue is the source of a completed detach.
            s.queue_version = v["version"].as_str().ok_or(FAILED)?.to_owned();
            f.show = true;
            return Ok(true);
        }
        // A second device may already have changed the queue. Keep the host
        // sequence and reconcile unmatched checkpoint rows as unsent drafts.
        f.staged = false;
        Ok(false)
    }

    pub(crate) fn imported_queue(&mut self, result: Result<Value, String>) {
        self.followups.pending = None;
        let checked = result.and_then(|v| {
            let (q, version) = acknowledged(&v)?;
            if !q.paused || !same(q.rows(), self.followups.queue.rows()) {
                return Err(FAILED.to_owned());
            }
            self.ssh.as_mut().unwrap().queue_version = version;
            self.followups.queue = q;
            self.followups.staged = false;
            Ok(())
        });
        self.followups.ready = false;
        self.followups.halt();
        if let Err(reason) = checked {
            self.error = reason;
        }
    }
}

fn acknowledged(v: &Value) -> Result<(Queue, String), String> {
    let text = v.to_string();
    let raw = huddlemux_core::json::parse(text.as_bytes()).ok_or(FAILED)?;
    let version = v["version"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(FAILED)?;
    Ok((Queue::decode(&raw)?, version.to_owned()))
}

impl App {
    pub(super) fn cannot_move_queue(&self, to: Connection) -> Option<String> {
        let t = self.current();
        let files = t.followups.shots().next().is_some();
        if t.followups
            .queue
            .rows()
            .iter()
            .any(|r| t.followups.missing_files(r))
        {
            return Some(crate::follow::MISSING_FILES.into());
        }
        if files && to.api() {
            return Some(
                "Doğrudan API sohbetleri yalnızca yazı taşır, dosya veya görsel eklenemez.".into(),
            );
        }
        if t.ssh.is_none()
            && !to.api()
            && self.diagnostics.state(to, &t.chat.cwd) == crate::probes::State::Missing
        {
            return Some(format!(
                "{} bu bilgisayarda bulunamadı. Önce Ayarlar → Bağlantılar sayfasından ekle.",
                to.label()
            ));
        }
        if let Some(s) = &t.ssh {
            if !self.prefs.resume && !t.followups.staged {
                return Some(
                    "Uzak sırayı güvenle taşımak için Ayarlar’da “Kaldığım yerden devam et” seçeneğini aç.".into(),
                );
            }
            if !self.ssh_installed(to) || !self.ssh_writable() || s.uncertain {
                return Some(
                    "Önce bağlantıyı, yazma iznini ve bekleyen işlemleri kontrol et.".into(),
                );
            }
            if self.ssh_link().is_none_or(|l| {
                !l.queue
                    || !l.knows(FEATURE)
                    || (files && !l.knows(huddlemux_core::remote::bridge::QUEUE_FILES))
            }) {
                return Some(
                    "Sırayı taşımak için uzak bilgisayardaki Huddlemux’u güncelle.".into(),
                );
            }
            if (!t.followups.staged && (t.chat.id.is_none() || s.queue_version.is_empty()))
                || (t.followups.staged && !t.detached_queue())
            {
                return Some(FAILED.into());
            }
            if files {
                return self.no_pictures();
            }
        }
        None
    }

    pub(super) fn queue_choice(&mut self, act: Act) -> Task<Msg> {
        let t = self.current();
        if !matches!(act, Act::MoveQueue | Act::LeaveQueue) || t.handoff_pending() {
            return Task::none();
        }
        let change = t.transfer.as_ref().unwrap();
        let to = change.plan.to;
        let account = change.account;
        if self.cannot_continue() || change.waiting.as_ref() != Some(&Waiting::snapshot(self)) {
            let t = self.tab();
            t.transfer = None;
            t.error = CHANGED.into();
            return Task::none();
        }
        if matches!(act, Act::LeaveQueue) {
            // The regular transfer keeps the source chat open, with its queue.
            self.tab().transfer.as_mut().unwrap().waiting = None;
            return Task::none();
        }
        if let Some(reason) = self.cannot_move_queue(to) {
            self.tab().error = reason;
            return Task::none();
        }
        if t.ssh.is_some() && !t.followups.staged {
            let id = t.id;
            let req = self.tab().queue_write(Action::Handoff);
            let save = self.queue_checkpoint();
            return self.ssh_request_after(id, Op::Queue, req, save);
        }
        self.move_queue_to(super::Aim { to, account })
    }

    pub(crate) fn handed_off_queue(&mut self, id: u64, result: Result<Value, String>) -> Task<Msg> {
        let Some(t) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == id && t.handoff_pending())
        else {
            return Task::none();
        };
        t.followups.pending = None;
        let old = &t.ssh.as_ref().unwrap().queue_version;
        let replied = result.is_ok();
        let checked = result.and_then(|v| {
            let (q, version) = acknowledged(&v)?;
            if !q.rows().is_empty() || *old == version {
                return Err(FAILED.into());
            }
            Ok(())
        });
        if let Err(reason) = checked {
            // A malformed success may still have detached the rows. Keep the
            // checkpoint until a host read confirms who owns them.
            t.followups.staged = replied;
            if replied {
                t.ssh.as_mut().unwrap().queue_version.clear();
            }
            t.error = reason;
            t.transfer = None;
            return Task::none();
        }
        t.followups.staged = true;
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return Task::none();
        };
        let active = std::mem::replace(&mut self.active, i);
        let task = match self.current().transfer.as_ref() {
            Some(change)
                if !self.cannot_continue()
                    && change.waiting.as_ref() == Some(&Waiting::snapshot(self)) =>
            {
                self.move_queue_to(super::Aim {
                    to: change.plan.to,
                    account: change.account,
                })
            }
            _ => {
                self.tab().transfer = None;
                self.tab().error = FAILED.into();
                Task::none()
            }
        };
        if active != i {
            self.active = active;
            return Task::batch([task, self.activate()]);
        }
        task
    }

    fn move_queue_to(&mut self, aim: super::Aim) -> Task<Msg> {
        let t = self.tab();
        t.transfer = None;
        let mut waiting = std::mem::take(&mut t.followups);
        waiting.halt();
        waiting.finish_steering();
        waiting.ready = false;
        waiting.show = true;
        waiting.staged = t.ssh.is_some();
        // A moved queue must land in a fresh session. A previous session
        // could already own remote entries with the same IDs.
        if let Some(previous) = &mut t.continuation {
            previous.sessions.clear();
        }
        let task = self.continue_now(aim);
        self.tab().followups = waiting;
        task
    }
}
