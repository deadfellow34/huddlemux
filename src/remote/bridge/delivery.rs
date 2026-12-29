//! Durable host-side idempotency guard. Names only contain fixed-width hex.
//! An interrupted write is never taken as permission to re-run a prompt.
use super::{
    BAD, Chat, Project, READ_ONLY, Root, STALE, Slot, Value, connection, fs, json, quote, system,
    time,
};
use crate::accounts::Account;
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

const DISK: &str =
    "SSH teslim kaydı yazılamadı. Mesajı yeniden göndermeden önce durumunu kontrol et.";
const ALREADY: &str = "Bu mesaj için zaten bir teslim kaydı var. Tekrar gönderilmedi.";
const TTL: u64 = 14 * 86400;
/// So long the owner of a message may take to start. The computer can be busy, and a Mac first
/// checks a program that is new. A window waits 25 seconds for an answer.
pub(super) const START: Duration = Duration::from_secs(15);
/// After that nobody takes a message any more that still waits for its owner. A slow one has to
/// find it waiting until the very end, and whoever started it asks for a moment longer.
const ABANDONED: u64 = 2 * START.as_secs();

#[derive(Clone, Debug)]
pub(super) struct Ticket {
    pub id: String,
    pub path: PathBuf,
    pub persistent: bool,
    pub provider: String,
    pub revision: u64,
    pub session: String,
    pub account: Account,
    /// Its assistant has gone on by itself since the message was answered.
    pub own: bool,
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

/// A disk that is full, or a folder that takes nothing more, has no place for a new file. What
/// is there keeps its place, and a reader takes the spaces behind the words for nothing.
fn write_over(path: &Path, mut text: String) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new().write(true).open(path)?;
    let old = file.metadata()?.len() as usize;
    text.extend(std::iter::repeat_n(' ', old.saturating_sub(text.len())));
    file.write_all(text.as_bytes())?;
    file.sync_all()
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
        persistent: bool,
    ) -> Result<Option<Self>, String> {
        // A client predating delivery-v1 still needs a durable receipt for
        // a queue claim. It can recover that row through an ordinary read.
        let generated;
        let id = if !v["delivery_id"].exists() && !v["persistent"].yes() {
            if v["op"].text() != "send" || !v["entry"].exists() && !persistent {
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
            account: chat.account,
            own: false,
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
        let own = if self.own { r#""own":true,"# } else { "" };
        let wire = format!(
            r#"{{{own}"delivery_id":"{}","persistent":{},"provider":{}{},"revision":{},"session":{},"state":"{state}","delivery":"{delivery}","at":{}}}"#,
            self.id,
            self.persistent,
            quote(&self.provider),
            super::accounts::mark(self.account),
            self.revision,
            quote(session.unwrap_or(&self.session)),
            time::now()
        );
        let status = self.path.join("status");
        system::atomic(&status, wire.as_bytes())
            .or_else(|_| write_over(&status, wire))
            .map_err(|_| DISK.to_owned())
    }
    /// Makes sure that nobody takes the message any more, so that it can be sent again without
    /// a doubt. False when somebody has begun with it.
    #[cfg(unix)]
    pub fn give_up(&self) -> bool {
        let untouched = || {
            let raw = fs::read(self.path.join("status")).unwrap_or_default();
            json::parse(&raw).is_some_and(|v| v["state"].text() == "starting")
        };
        let free = fs::File::create_new(self.path.join("started")).is_ok()
            || self.path.join("aborted").exists() && untouched();
        if free {
            // Without it the window hears that nobody knows, and gives the message back too.
            let _ = self.record("failed", "failed", None);
        }
        free
    }
    fn following(&self) -> bool {
        self.persistent
            && self.path.join("active").is_file()
            && self.lock().is_err_and(|e| e == system::HELD)
    }
    /// The answer is there, and something still works for it in its own process.
    pub fn rests(&self) -> bool {
        self.following() && self.answered()
    }
    /// Its answer is there, or it ended without one.
    pub fn answered(&self) -> bool {
        let over = |raw: Vec<u8>| {
            json::parse(&raw).is_some_and(|v| !matches!(v["state"].text(), "running" | "starting"))
        };
        fs::read(self.path.join("status")).is_ok_and(over)
    }
    pub fn lock(&self) -> Result<system::Lock, String> {
        system::lock(&self.path.join("live"), false)
    }
    /// What its process has told since.
    #[cfg(unix)]
    pub fn now(&self) -> Option<Self> {
        let (now, _) = Self::read_in(self.path.parent()?, &self.id).ok()?;
        Some(now)
    }
    /// Another run that the chat of this one belongs to by now.
    #[cfg(unix)]
    pub fn successor(&self, chat: &Chat) -> Option<Self> {
        owner_in(self.path.parent()?, chat).filter(|next| next.id != self.id)
    }
    pub fn read(root: &Root, id: &str) -> Result<(Self, String), String> {
        Self::read_in(&store(root)?, id)
    }
    fn read_in(dir: &Path, id: &str) -> Result<(Self, String), String> {
        if !valid(id) {
            return Err(BAD.into());
        }
        let path = dir.join(id);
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
            account: Account::parse(v["account"].text()).ok_or(STALE)?,
            own: v["own"].yes(),
        };
        let suspect = match v["state"].text() {
            "starting" => old(&file, ABANDONED),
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

/// The run of this chat that still has something to do, although the connection that began it is
/// gone. Nothing else can take its next message: the chat belongs to that process.
pub(super) fn owner(root: &Root, chat: &Chat) -> Option<Ticket> {
    owner_in(&store(root).ok()?, chat)
}
fn owner_in(dir: &Path, chat: &Chat) -> Option<Ticket> {
    let session = chat.id.as_deref().filter(|id| !id.is_empty())?;
    let provider = chat.connection.provider().bin();
    let entries = fs::read_dir(dir).ok()?.flatten();
    let active = entries.filter(|e| e.path().join("active").exists());
    active
        .filter_map(|e| Ticket::read_in(dir, &e.file_name().to_string_lossy()).ok())
        .map(|(ticket, _)| ticket)
        .find(|t| t.session == session && t.provider == provider && t.following())
}
/// A message of any connection is being answered on the files of the repository that this
/// folder is in, or something still works for its answer. More than one project can have them.
pub(super) fn busy(folder: &Path) -> bool {
    let near = super::live::near(folder);
    let all = super::roots().unwrap_or_default().into_iter();
    let mut near = all.filter(|root| near(&root.dir));
    near.any(|root| store(&root).is_ok_and(|dir| busy_in(&dir)))
}
fn busy_in(dir: &Path) -> bool {
    live_in(dir).next().is_some()
}
/// The messages that are being answered, by the names of their tickets.
fn live_in(dir: &Path) -> impl Iterator<Item = String> + use<> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let held = |lock: &Path| system::lock(lock, false).is_err_and(|e| e == system::HELD);
    let live = entries.filter(move |e| {
        let lock = e.path().join("live");
        lock.exists() && held(&lock)
    });
    live.filter_map(|e| e.file_name().into_string().ok())
}
/// A message of any project is being answered by this program.
pub(super) fn uses(bin: &str) -> bool {
    let all = super::roots().unwrap_or_default().into_iter();
    let mut dirs = all.filter_map(|root| store(&root).ok());
    dirs.any(|dir| uses_in(&dir, bin))
}
fn uses_in(dir: &Path, bin: &str) -> bool {
    live_in(dir).any(|id| Ticket::read_in(dir, &id).is_ok_and(|(t, _)| t.provider == bin))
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
                // The answer that the window has is not the last one there any more. All of
                // them stand in the log.
                if !ticket.persistent
                    || ticket.own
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
                    chat.account = ticket.account;
                    if !ticket.session.is_empty() {
                        chat.id = Some(ticket.session.clone())
                    }
                    let mut slot = Slot::new(chat);
                    slot.revision = ticket.revision;
                    slot.detached = Some(ticket.clone());
                    slot.found = v["found"].yes();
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
                    r#"{{"key":{key},"revision":{},"session":{},"provider":{}{},"active":true{queue}}}"#,
                    ticket.revision,
                    quote(&ticket.session),
                    quote(&ticket.provider),
                    super::accounts::mark(ticket.account)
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
    /// The assistant says something by itself after the answer.
    pub fn goes_on(&mut self) {
        self.ticket.revision += 1;
        self.ticket.own = true;
        let _ = self.ticket.record("running", "accepted", None);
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
fn the_run_of_a_chat_is_found_by_its_session_for_as_long_as_it_goes_on() {
    use crate::connection::Connection;
    let dir = std::env::temp_dir().join(super::random_code().unwrap());
    let ticket = |n: &str, session: &str| {
        let ticket = Ticket {
            id: n.repeat(32),
            path: dir.join(n.repeat(32)),
            persistent: true,
            provider: "codex".into(),
            revision: 1,
            session: session.into(),
            account: Default::default(),
            own: false,
        };
        fs::create_dir_all(&ticket.path).unwrap();
        fs::write(ticket.path.join("active"), b"").unwrap();
        ticket
    };
    let (mine, other) = (ticket("a", "s1"), ticket("b", "s2"));
    let mut chat = Chat::at(Connection::Codex, std::env::temp_dir(), None).unwrap();
    assert!(owner_in(&dir, &chat).is_none() && !busy_in(&dir));
    let guards = [mine, other].map(|t| Tracker::begin(t).unwrap());
    guards[0].finish("done", "accepted", Some("s1"));
    guards[1].finish("done", "accepted", Some("s2"));
    assert!(owner_in(&dir, &chat).is_none(), "a chat without a session");
    chat.id = Some("s1".into());
    let found = owner_in(&dir, &chat).unwrap();
    assert!(found.id == "a".repeat(32) && found.rests());
    chat.connection = Connection::Claude;
    assert!(owner_in(&dir, &chat).is_none());
    chat.connection = Connection::Codex;
    assert!(busy_in(&dir));
    // The ticket is written by its run, which this test does not start.
    let told = |bin: &str| uses_in(&dir, bin);
    assert!(!told("claude"));
    assert_eq!(told("codex"), live_in(&dir).count() == 2);
    drop(guards);
    assert!(!uses_in(&dir, "codex"));
    assert!(owner_in(&dir, &chat).is_none() && !busy_in(&dir));
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn a_message_whose_owner_starts_slowly_is_not_taken_for_lost() {
    let dir = std::env::temp_dir().join(super::random_code().unwrap());
    let id = "a".repeat(32);
    let ticket = Ticket {
        id: id.clone(),
        path: dir.join(&id),
        persistent: true,
        provider: "codex".into(),
        revision: 1,
        session: String::new(),
        account: Default::default(),
        own: false,
    };
    fs::create_dir_all(&ticket.path).unwrap();
    ticket.record("starting", "received", None).unwrap();
    let state = |age: u64| {
        let status = ticket.path.join("status");
        let status = fs::OpenOptions::new().write(true).open(status).unwrap();
        let at = std::time::SystemTime::now() - Duration::from_secs(age);
        status.set_modified(at).unwrap();
        let (_, status) = Ticket::read_in(&dir, &id).unwrap();
        let v = json::parse(status.as_bytes()).unwrap();
        v["state"].text().to_owned()
    };
    // The longest start, and as long as an answer about it may take on top.
    assert_eq!(state(18), "starting");
    assert_eq!(state(60), "interrupted");
    fs::remove_dir_all(dir).unwrap();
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
        account: Default::default(),
        own: false,
    };
    let mut guard = Tracker::begin(ticket.clone()).unwrap();
    fs::write(path.join("active"), b"").unwrap();
    assert!(ticket.following() && !ticket.rests());
    guard.finish("done", "accepted", None);
    assert!(ticket.following() && ticket.rests());
    // The assistant speaks by itself: no message may come between now.
    guard.goes_on();
    assert!(ticket.following() && !ticket.rests());
    let status = fs::read(path.join("status")).unwrap();
    let status = json::parse(&status).unwrap();
    assert_eq!(status["revision"].number(), Some(2u64));
    assert!(status["own"].yes() && status["delivery"].text() == "accepted");
    guard.finish("done", "accepted", None);
    assert!(ticket.rests());
    assert!(
        fs::read_to_string(path.join("status"))
            .unwrap()
            .contains(r#""state":"done""#)
    );
    drop(guard);
    assert!(!ticket.following());
    fs::remove_dir_all(path).unwrap();
}

#[cfg(unix)]
#[test]
fn an_answered_message_does_not_look_cut_off_when_nothing_new_can_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(super::random_code().unwrap());
    let id = "a".repeat(32);
    let ticket = Ticket {
        id: id.clone(),
        path: dir.join(&id),
        persistent: true,
        provider: "codex".into(),
        revision: 1,
        session: String::new(),
        account: Default::default(),
        own: false,
    };
    fs::create_dir_all(&ticket.path).unwrap();
    let rights = |mode| fs::set_permissions(dir.join(&id), fs::Permissions::from_mode(mode));
    let mut receipt = Tracker::begin(ticket).unwrap();
    // No other file finds a place in the folder, as on a disk that is full.
    rights(0o500).unwrap();
    receipt.session("s1");
    receipt.accepted();
    receipt.finish("done", "accepted", Some("s1"));
    drop(receipt);
    let (ticket, status) = Ticket::read_in(&dir, &id).unwrap();
    rights(0o700).unwrap();
    fs::remove_dir_all(dir).unwrap();
    let status = json::parse(status.as_bytes()).unwrap();
    assert_eq!(status["state"].text(), "done", "{}", status.encode());
    assert_eq!(status["delivery"].text(), "accepted");
    assert_eq!(ticket.session, "s1");
}
