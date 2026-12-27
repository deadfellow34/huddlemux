//! Durable host-side idempotency guard. Names only contain fixed-width hex.
//! An interrupted write is never taken as permission to re-run a prompt.
use super::{
    BAD, Chat, Project, READ_ONLY, Root, STALE, Slot, Value, connection, fs, json, quote, system,
    time,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

const DISK: &str =
    "SSH teslim kaydı yazılamadı. Mesajı yeniden göndermeden önce durumunu kontrol et.";
const ALREADY: &str = "Bu mesaj için zaten bir teslim kaydı var. Tekrar gönderilmedi.";
const TTL: u64 = 14 * 86400;

#[derive(Clone, Debug)]
pub(super) struct Ticket {
    pub id: String,
    pub path: PathBuf,
    pub persistent: bool,
    pub provider: String,
    pub revision: u64,
    pub session: String,
}
pub(super) fn valid(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn store(root: &Root) -> Result<PathBuf, String> {
    let dir = system::own()?.join("deliveries");
    let path = dir.join(&root.id);
    if dir.is_symlink() || path.is_symlink() {
        return Err(DISK.into());
    }
    system::private(&path).map_err(|_| DISK)?;
    Ok(path)
}
fn old(path: &Path, seconds: u64) -> bool {
    path.symlink_metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age > Duration::from_secs(seconds))
}

fn prune(dir: &Path) -> Result<(), String> {
    let mut count = 0;
    for entry in fs::read_dir(dir).map_err(|_| DISK)?.flatten() {
        let path = entry.path();
        if !valid(&entry.file_name().to_string_lossy())
            || !entry.file_type().is_ok_and(|ty| ty.is_dir())
        {
            continue;
        }
        if old(&path, TTL)
            && system::lock(&path.join("live"), false).is_ok()
            && !super::queue::awaits(&path)
        {
            let _ = fs::remove_dir_all(path);
        } else {
            count += 1;
        }
    }
    if count >= 8192 {
        return Err(DISK.into());
    }
    Ok(())
}
impl Ticket {
    pub fn reserve(
        root: &Root,
        chat: &Chat,
        revision: u64,
        v: &Value<'_>,
    ) -> Result<Option<Self>, String> {
        let persistent = v["persistent"].yes();
        // A client predating delivery-v1 still needs a durable receipt for
        // a queue claim. It can recover that row through an ordinary read.
        let generated;
        let id = if !v["delivery_id"].exists() && !persistent {
            if v["op"].text() != "send" || !v["entry"].exists() {
                return Ok(None);
            }
            generated = format!("{}{}", super::random_code()?, &super::random_code()?[..8]);
            &generated
        } else {
            v["delivery_id"].text()
        };
        if !valid(id) || (persistent && (v["op"].text() != "send" || !cfg!(unix))) {
            return Err(BAD.into());
        }
        let dir = store(root)?;
        let guard = system::lock(&dir.join("write.lock"), true)?;
        // Full pruning is rate-limited. Receipt checks never scan prior jobs.
        let marker = dir.join("sweep");
        if !marker.exists() || old(&marker, 3600) {
            prune(&dir)?;
            system::atomic(&marker, b"").map_err(|_| DISK)?;
        }
        let path = dir.join(id);
        fs::create_dir(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                ALREADY
            } else {
                DISK
            }
        })?;
        let this = Self {
            id: id.to_owned(),
            path,
            persistent,
            provider: chat.connection.provider().bin().into(),
            revision,
            session: chat.id.clone().unwrap_or_default(),
        };
        this.record("starting", "received", None)?;
        drop(guard);
        Ok(Some(this))
    }
    pub fn fields(&self) -> String {
        format!(
            r#""delivery_id":"{}","persistent":{},"delivery":"received""#,
            self.id, self.persistent
        )
    }
    pub fn record(&self, state: &str, delivery: &str, session: Option<&str>) -> Result<(), String> {
        let wire = format!(
            r#"{{"delivery_id":"{}","persistent":{},"provider":{},"revision":{},"session":{},"state":"{state}","delivery":"{delivery}","at":{}}}"#,
            self.id,
            self.persistent,
            quote(&self.provider),
            self.revision,
            quote(session.unwrap_or(&self.session)),
            time::now()
        );
        system::atomic(&self.path.join("status"), wire.as_bytes()).map_err(|_| DISK.to_owned())
    }
    fn following(&self) -> bool {
        self.persistent
            && self.path.join("active").is_file()
            && self.lock().is_err_and(|e| e == system::HELD)
    }
    pub fn lock(&self) -> Result<system::Lock, String> {
        system::lock(&self.path.join("live"), false)
    }
    pub fn read(root: &Root, id: &str) -> Result<(Self, String), String> {
        if !valid(id) {
            return Err(BAD.into());
        }
        let path = store(root)?.join(id);
        if path.is_symlink() {
            return Err(STALE.into());
        }
        let file = path.join("status");
        if file.is_symlink() || !file.metadata().is_ok_and(|m| m.len() < 8192) {
            return Err(STALE.into());
        }
        let raw = fs::read_to_string(&file).map_err(|_| STALE)?;
        let v = json::parse(raw.as_bytes()).ok_or(STALE)?;
        if v["delivery_id"].text() != id {
            return Err(STALE.into());
        }
        let this = Self {
            id: id.into(),
            path,
            persistent: v["persistent"].yes(),
            provider: v["provider"].text().into(),
            revision: v["revision"].number().ok_or(STALE)?,
            session: v["session"].text().into(),
        };
        let suspect = match v["state"].text() {
            "starting" => old(&file, 10),
            "running" => true,
            _ => false,
        };
        if suspect && let Ok(_lock) = this.lock() {
            // The worker could have completed after our first read.
            let latest = fs::read_to_string(&file).map_err(|_| STALE)?;
            if latest != raw {
                let updated = json::parse(latest.as_bytes()).ok_or(STALE)?;
                let mut this = this;
                this.session = updated["session"].text().into();
                return Ok((this, latest));
            }

            return Ok((
                this,
                raw.replace(r#""state":"running""#, r#""state":"interrupted""#)
                    .replace(r#""state":"starting""#, r#""state":"interrupted""#)
                    .replace(r#""delivery":"received""#, r#""delivery":"unknown""#),
            ));
        }
        Ok((this, raw))
    }
}

impl Project {
    pub(super) fn deliveries(&mut self, v: &Value<'_>) -> Result<String, String> {
        let id = v["delivery_id"].text();
        match v["op"].text() {
            "receipt" => {
                if !valid(id) {
                    return Err(BAD.into());
                }
                Ok(Ticket::read(&self.root, id)
                    .map(|(_, s)| s)
                    .unwrap_or_else(|_| {
                        format!(
                            r#"{{"delivery_id":"{id}","delivery":"unknown","state":"unknown"}}"#
                        )
                    }))
            }
            "runs" => {
                let dir = store(&self.root)?;
                let mut runs = Vec::new();
                let history = v["history"].yes();
                for entry in fs::read_dir(dir).map_err(|_| DISK)?.flatten() {
                    let name = entry.file_name();
                    let id = name.to_string_lossy();
                    if !valid(&id) || !history && !entry.path().join("active").exists() {
                        continue;
                    }
                    if let Ok((ticket, status)) = Ticket::read(&self.root, &id)
                        && ticket.persistent
                        && let Some(row) = json::parse(status.as_bytes())
                    {
                        let following = ticket.following();
                        let active =
                            following || matches!(row["state"].text(), "running" | "starting");
                        let at = row["at"].number::<i64>().unwrap_or(0);
                        let status = if following {
                            status.replacen('{', r#"{"following":true,"#, 1)
                        } else {
                            status
                        };
                        if history || active {
                            runs.push((active, at, status));
                        }
                    }
                }
                runs.sort_unstable_by(|a, b| b.cmp(a));
                let rows = runs
                    .into_iter()
                    .take(64)
                    .map(|(_, _, s)| s)
                    .collect::<Vec<_>>();
                Ok(format!(r#"{{"runs":[{}]}}"#, rows.join(",")))
            }
            "attach" => {
                if !self.write {
                    return Err(READ_ONLY.into());
                }
                let (ticket, status) = Ticket::read(&self.root, id)?;
                if !ticket.persistent
                    || (!status.contains(r#""state":"running""#) && !ticket.following())
                {
                    return Err(STALE.into());
                }
                let key = if let Some((&key, _)) = self
                    .slots
                    .iter()
                    .find(|(_, slot)| slot.detached.as_ref().is_some_and(|t| t.id == id))
                {
                    key
                } else {
                    if self.slots.len() >= 512 {
                        return Err(STALE.into());
                    }
                    let mut chat =
                        Chat::at(connection(&ticket.provider)?, self.root.dir.clone(), None)?;
                    if !ticket.session.is_empty() {
                        chat.id = Some(ticket.session.clone())
                    }
                    let mut slot = Slot::new(chat);
                    slot.revision = ticket.revision;
                    slot.detached = Some(ticket.clone());
                    self.next += 1;
                    self.slots.insert(self.next, slot);
                    self.next
                };
                // Attaching skips the history read. Supply its queue snapshot
                // here so a reconnecting window can match its local files.
                let mut queue = String::new();
                if !ticket.session.is_empty() {
                    let mut chat = self.slots[&key].chat.clone();
                    chat.id = Some(ticket.session.clone());
                    let state = super::queue::transact(&self.root, &chat, None, None)
                        .unwrap_or_else(|_| "null".into());
                    queue = format!(r#","queue":{state}"#);
                }
                Ok(format!(
                    r#"{{"key":{key},"revision":{},"session":{},"provider":{},"active":true{queue}}}"#,
                    ticket.revision,
                    quote(&ticket.session),
                    quote(&ticket.provider)
                ))
            }
            _ => Err(BAD.into()),
        }
    }
}

/// The worker owns this lock for exactly as long as the delivery can still complete.
/// An abandoned lock plus a non-terminal status means a crash, never an implicit retry.
pub(super) struct Tracker {
    ticket: Ticket,
    _guard: system::Lock,
    accepted: bool,
}
impl Tracker {
    pub fn begin(ticket: Ticket) -> Result<Self, String> {
        let guard = ticket.lock()?;
        ticket.record("running", "received", None)?;
        Ok(Self {
            ticket,
            _guard: guard,
            accepted: false,
        })
    }
    pub fn persistent(&self) -> bool {
        self.ticket.persistent
    }
    pub fn session(&mut self, id: &str) {
        self.ticket.session = id.to_owned();
        let delivery = if self.accepted {
            "accepted"
        } else {
            "received"
        };
        let _ = self.ticket.record("running", delivery, None);
    }
    /// A provider response proves acceptance even if the turn later fails.
    pub fn accepted(&mut self) {
        if !self.accepted {
            self.accepted = true;
            let _ = self.ticket.record("running", "accepted", None);
        }
    }
    pub fn finish(&self, state: &str, delivery: &str, session: Option<&str>) {
        let delivery = if self.accepted { "accepted" } else { delivery };
        let _ = self.ticket.record(state, delivery, session);
    }
}

#[test]
fn completed_receipt_is_attachable_only_until_the_last_agent_releases_the_guard() {
    let path = std::env::temp_dir().join(super::random_code().unwrap());
    fs::create_dir(&path).unwrap();
    let ticket = Ticket {
        id: "a".repeat(32),
        path: path.clone(),
        persistent: true,
        provider: "codex".into(),
        revision: 1,
        session: "s1".into(),
    };
    let guard = Tracker::begin(ticket.clone()).unwrap();
    fs::write(path.join("active"), b"").unwrap();
    guard.finish("done", "accepted", None);
    assert!(ticket.following());
    assert!(
        fs::read_to_string(path.join("status"))
            .unwrap()
            .contains(r#""state":"done""#)
    );
    drop(guard);
    assert!(!ticket.following());
    fs::remove_dir_all(path).unwrap();
}
