//! SSH exec subsystem. No network listeners, web grants or terminal parsing here.
//! The caller authenticates the OS account via OpenSSH. Paths are accepted
//! only by the local registration command. Wire requests use opaque handles, except for
//! `fetch`, which gives only files of the project and those that the chat has named.
pub mod accounts;
pub mod aide;
pub mod ask;
pub mod branch;
pub mod chats;
pub mod commands;
pub mod continuity;
pub mod copies;
mod delivery;
pub mod errands;
pub mod fetch;
pub mod files;
pub mod follow;
pub mod history;
mod hunt;
pub mod keeper;
pub mod ledger;
pub(super) mod line;
#[cfg(unix)]
pub mod persistent;
mod queue;
pub mod roads;
pub mod rounds;
pub mod search;
pub mod silence;
pub mod size;
pub mod slow;
pub mod story;
pub mod tree;
pub mod turns;
mod verify;
pub mod work;
mod worker;
use super::{BAD, Reply, Request, live, random_code, sessions::Board};
use crate::{
    archive::{author, deeds::log_of, week},
    catalog::Catalog,
    chat::Chat,
    connection::Connection,
    git::leaks::FEATURE as STAGED,
    git::{focus, message::tidy},
    index::Index,
    json::{self, Value, quote},
    mode::Mode,
    model::{clean, safe_id},
    ops::REPLACE,
    persona::{self, Persona},
    renewal, system, time,
};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
};
use story::{Room, Steps};
pub use verify::FEATURE as CHECKS;
use worker::{Action, Slot};

pub const CONTEXT_WINDOW: &str = "context_window";
pub const WINDOW_CHOICES: [u64; 6] = [32000, 64000, 128000, 256000, 512000, 1000000];

fn requested_window(
    v: &Value<'_>,
    c: crate::connection::Connection,
) -> Result<Option<u64>, String> {
    let n = &v[CONTEXT_WINDOW];
    if !n.exists() {
        return Ok(None);
    }
    n.number::<u64>()
        .filter(|size| c == crate::connection::Connection::Codex && WINDOW_CHOICES.contains(size))
        .map(Some)
        .ok_or_else(|| BAD.to_owned())
}

pub const SUBAGENT_LIMIT: &str = "subagent_limit";
/// The host tells after an answer what the user could write next, if the message asked for it
/// and the assistant offers that.
pub const NEXT: &str = "next-v1";
/// In the hello of a window and of a host that tell each other what still works after an
/// answer, and what the assistant says by itself then.
pub const OWN_TURNS: &str = "own-turns-v1";
/// A mode that the user picks between two turns counts at once there, `listen` brings the one
/// that the window shows, and each poll tells which one counts.
pub const RULES: &str = "own-turns-mode-v1";
/// Ends one sub-agent of a chat. Whoever knows `OWN_TURNS` knows this as well. With
/// `CHORES` it also ends a command that runs on in the background.
pub const END_AGENT: &str = "end-agent";
pub use worker::RESTS;
pub use worker::left::{FEATURE as CHORES, LOG as CHORE_LOG};
pub use worker::servers::FEATURE as MCP;
pub const STEER_IMAGES: &str = "steer-images-v1";
/// A separate operation prevents an old detached owner from silently
/// forwarding the text without reserving the queue entry.
pub const QUEUE_STEER: &str = "queue-steer-v1";
pub const QUEUE_FILES: &str = "queue-files-v1";

fn subagent_limit(v: &Value<'_>) -> Result<Option<std::num::NonZeroU8>, String> {
    let n = &v[SUBAGENT_LIMIT];
    n.exists()
        .then(|| n.number().ok_or_else(|| BAD.to_owned()))
        .transpose()
}

pub const VERSION: u32 = 1;
pub const MAX_FRAME: usize = 4 * 1024 * 1024;
pub const MAX_REQUEST: usize = 640 * 1024;
const DENIED: &str =
    "Proje erişimi yok. Uzak bilgisayarda proje dizininde huddlemux remote allow çalıştır.";
const STALE: &str = "Oturum değişti. Yeniden bağlanıp son mesajı kontrol et.";
const READ_ONLY: &str = "Salt okunur. Bu projede mesaj göndermeye izin ver.";
const STORE: &str = "SSH proje kaydı okunamadı.";
const IO: &str = "SSH protokol bağlantısı kesildi.";
/// So many folders can be open.
pub(super) const ROOTS: usize = 256;

pub(super) struct Root {
    pub id: String,
    pub dir: PathBuf,
}
pub(super) fn roots() -> Result<Vec<Root>, String> {
    roots_in(&system::own()?)
}
fn roots_in(base: &Path) -> Result<Vec<Root>, String> {
    let file = base.join("ssh-projects.json");
    let data = match fs::read(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Ok(data) if data.len() <= 1024 * 1024 && !file.is_symlink() => data,
        _ => return Err(STORE.into()),
    };
    let value = json::parse(&data).ok_or(STORE)?;
    let Value::Array(items) = value else {
        return Err(STORE.into());
    };
    items
        .into_iter()
        .map(|v| {
            let id = v["id"].text().to_owned();
            let dir = PathBuf::from(v["dir"].text());
            if !dir.is_absolute() || id.len() != 24 || !safe_id(&id) {
                return Err(STORE.into());
            }
            Ok(Root { id, dir })
        })
        .collect()
}
impl Root {
    fn valid(&self) -> bool {
        self.dir.is_dir() && self.dir.canonicalize().is_ok_and(|p| p == self.dir)
    }
    fn encode(&self) -> String {
        format!(
            r#"{{"id":{},"dir":{}}}"#,
            quote(&self.id),
            quote(&self.dir.to_string_lossy())
        )
    }
}
/// Whether a folder can be opened.
pub(super) fn fits(dir: &Path) -> bool {
    dir.is_dir()
        && dir.parent().is_some()
        && dir
            .to_str()
            .is_some_and(|s| !s.chars().any(char::is_control))
}
pub fn registered(path: &Path) -> Result<bool, String> {
    let path = path.canonicalize().map_err(|_| DENIED)?;
    Ok(roots()?.iter().any(|r| r.dir == path))
}
#[cfg(test)]
fn registered_in(base: &Path, dir: &Path) -> bool {
    roots_in(base).is_ok_and(|all| all.iter().any(|root| root.dir == dir))
}
pub fn register(path: &Path, allow: bool) -> Result<PathBuf, String> {
    register_in(&system::own()?, path, allow)
}
fn register_in(base: &Path, path: &Path, allow: bool) -> Result<PathBuf, String> {
    system::private(base).map_err(|_| STORE)?;
    let _guard = system::lock(&base.join("ssh-projects.lock"), true)?;
    let mut roots = roots_in(base)?;
    let dir = if allow {
        path.canonicalize().map_err(|_| DENIED)?
    } else {
        let path = std::path::absolute(path).map_err(|_| DENIED)?;
        if roots.iter().any(|r| r.dir == path) {
            path
        } else {
            path.canonicalize().map_err(|_| DENIED)?
        }
    };
    if allow {
        if !fits(&dir) {
            return Err(DENIED.into());
        }
        if !roots.iter().any(|r| r.dir == dir) {
            if roots.len() >= ROOTS {
                return Err(format!("En fazla {ROOTS} proje kaydedilebilir."));
            }
            roots.insert(
                0,
                Root {
                    id: random_code()?,
                    dir: dir.clone(),
                },
            );
        }
    } else {
        roots.retain(|r| r.dir != dir)
    }
    let text = format!(
        "[{}]",
        roots.iter().map(Root::encode).collect::<Vec<_>>().join(",")
    );
    if text.len() > 1024 * 1024 {
        return Err(STORE.into());
    }
    system::atomic(&base.join("ssh-projects.json"), text.as_bytes()).map_err(|_| STORE)?;
    Ok(dir)
}

pub fn frame(reader: &mut impl BufRead, limit: usize) -> Result<Option<Vec<u8>>, String> {
    let mut line = Vec::new();
    let n = reader
        .take(limit as u64 + 1)
        .read_until(b'\n', &mut line)
        .map_err(|_| IO)?;
    if n == 0 {
        return Ok(None);
    }
    if n > limit || line.pop() != Some(b'\n') {
        return Err("Eksik veya çok büyük SSH çerçevesi.".into());
    }
    Ok(Some(line))
}

struct Project {
    root: Root,
    board: Board,
    jobs: work::Workspace,
    roads: roads::Roads,
    errands: errands::Errands,
    files: files::Files,
    loans: fetch::Loans,
    books: ledger::Books,
    checks: verify::Checks,
    slow: slow::Asked,
    /// The answer to the request that takes this very project away.
    leaves: String,
    tree: tree::Tree,
    turns: turns::Turns,
    copies: copies::Copies,
    catalog: Catalog,
    slots: HashMap<u64, Slot>,
    write: bool,
    able: worker::Able,
    next: u64,
}
pub(super) fn available(c: Connection, dir: &Path) -> bool {
    !c.api() && crate::discovery::resolve(c.provider(), dir).is_ok()
}
fn providers(dir: &Path, cat: &Catalog) -> String {
    let own = system::own().ok();
    let entries = Connection::ALL
        .iter()
        .filter(|c| !c.api())
        .map(|&c| {
            let chat = Chat::at(c, dir.to_owned(), None).expect("new");
            let models = cat
                .models(&chat)
                .into_iter()
                .take(128)
                .map(|m| {
                    format!(
                        // An older host takes ultracode only in place of a level.
                        r#"{{"name":{},"levels":{},"default_effort":{},"both":{}{}}}"#,
                        quote(&m.id),
                        quote(&m.levels.join(" ")),
                        quote(cat.default_effort(&chat, &m)),
                        m.levels.iter().any(|l| l == crate::catalog::ULTRACODE),
                        size::limits(cat, &chat, Some(&m.id))
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let current = cat.current(&chat);
            let options = c
                .profile()
                .and_then(|p| own.as_deref().and_then(|o| crate::registry::load_options(o, p)))
                .map(|s| format!(r#","options":{}"#, crate::registry::encode_settings(&s)))
                .unwrap_or_default();
            format!(
                r#"{{"default":{},"default_effort":{},"window":{},"bin":{},"installed":{},"account":"unchecked","models":[{}]{options}{}}}"#,
                quote(&current.id),
                quote(&current.default),
                current.window.unwrap_or(0),
                quote(c.provider().bin()),
                available(c, dir),
                models,
                size::limits(cat, &chat, None)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{entries}]")
}
/// How hard the assistant thought in its last answer. A window that opens the chat goes on
/// with it. Without a word from the window the assistant would use its default.
fn last_effort(catalog: &Catalog, chat: &Chat) -> String {
    let last = Some(chat).filter(|c| c.connection.subscription() && c.id.is_some());
    let last = last.and_then(|c| c.clone().restore().ok());
    let last = last.filter(|c| catalog.validate(c).is_ok());
    let effort = last.and_then(|c| c.effort);
    effort.map_or_else(String::new, |e| format!(r#","effort":{}"#, quote(&e)))
}
/// The chat with another model and effort. An empty word leaves the choice to the assistant.
pub(super) fn chosen(
    catalog: &Catalog,
    chat: &Chat,
    model: &str,
    effort: &str,
) -> Result<Chat, String> {
    if !model.is_empty()
        && model != "auto"
        && chat.model.as_deref() != Some(model)
        && !catalog.models(chat).iter().any(|m| m.id == model)
    {
        return Err("Uzak model katalogda bulunamadı.".into());
    }
    let mut chosen = chat.clone();
    let requested = if model.is_empty() { "auto" } else { model };
    chosen.select(
        (chosen.model.as_deref().unwrap_or("auto") != requested).then(|| requested.to_string()),
        Some(if effort.is_empty() { "auto" } else { effort }.into()),
    )?;
    catalog.validate(&chosen)?;
    Ok(chosen)
}
fn connection(name: &str) -> Result<Connection, String> {
    Connection::ALL
        .iter()
        .copied()
        .find(|c| !c.api() && c.provider().bin() == name)
        .ok_or(BAD.into())
}
impl Project {
    fn check(&self) -> bool {
        self.root.valid()
            && roots().is_ok_and(|roots| {
                roots
                    .iter()
                    .any(|r| r.id == self.root.id && r.dir == self.root.dir)
            })
    }
    fn sessions(&mut self, query: &str) -> Result<String, String> {
        let list = self.board.run(Request::List(query.into()))?;
        let terminals = live::list(&self.root.dir);
        let mut entries = Vec::new();
        let mut listed = Vec::new();
        for s in list.sessions {
            let Some(chat) = self.board.snapshot(s.key) else {
                continue;
            };
            if chat.connection.api()
                || chat.cwd.canonicalize().ok().as_ref() != Some(&self.root.dir)
            {
                continue;
            }
            let k = self
                .slots
                .iter()
                .find_map(|(&k, v)| v.matches(&chat).then_some(k))
                .unwrap_or(s.key);
            let terminal = terminals.iter().find(|v| v.matches(&chat));
            listed.push(k);
            let there = (chat.account, chat.source.clone());
            let slot = self.slots.entry(k).or_insert_with(|| Slot::new(chat));
            if slot.chat.account != there.0 && !slot.active() {
                // It has gone on with another account in a terminal or in another window.
                (slot.chat.account, slot.chat.source) = there
            }
            let mut entry = row(k, &s.title, slot, terminal.map_or("", |v| &v.tag));
            if s.silent {
                entry.insert_str(entry.len() - 1, r#","silent":true"#)
            }
            entries.push(entry);
            slot.record = Some(s.key);
        }
        for live in &terminals {
            if let Some((&key, _)) = self.slots.iter().find(|(_, s)| live.matches(&s.chat)) {
                if !listed.contains(&key) {
                    entries.push(row(key, &live.title, &self.slots[&key], &live.tag))
                }
                continue;
            }
            if let Ok(c) = connection(&live.bin) {
                let mut chat = Chat::at(c, self.root.dir.clone(), None)?;
                if !safe_id(&live.session) {
                    continue;
                }
                chat.id = Some(live.session.clone());
                self.next += 1;
                let slot = Slot::new(chat);
                entries.push(row(self.next, &live.title, &slot, &live.tag));
                self.slots.insert(self.next, slot);
            }
        }
        Ok(format!(
            r#"{{"sessions":[{}],"notice":{}}}"#,
            entries.join(","),
            quote(&list.notice)
        ))
    }
    /// Something here comes to its end without the user, and only with this program.
    fn unfinished(&self) -> bool {
        self.checks.running()
            || self.errands.running()
            || renewal::runs()
            || self.slots.values().any(Slot::unfinished)
    }
    /// A chat or a task works with this program, here or for another connection.
    fn uses(&self, bin: &str) -> bool {
        let same = |s: &Slot| s.chat.connection.provider().bin() == bin;
        let task = |c: Connection| c.provider().bin() == bin && self.jobs.uses(c.provider());
        self.slots
            .values()
            .any(|s| same(s) && (s.active() || s.works()))
            || renewal::known().any(task)
            || delivery::uses(bin)
    }
    /// An assistant or a helper of it works on the files of the repository that this folder is
    /// in: in a chat of this window or of another one, or in a terminal.
    fn at_work(&self, dir: &Path) -> bool {
        self.slots.values().any(|s| s.active() || s.works())
            || delivery::busy(dir)
            || live::works_in(dir)
            || self.apart_in(dir)
    }
    /// What a command of a chat has started works there, maybe long after the answer.
    fn apart_in(&self, dir: &Path) -> bool {
        let places = self.places_apart();
        !places.is_empty() && {
            let near = live::near(dir);
            places.iter().any(|at| near(at))
        }
    }
    /// The same in this folder or below it.
    fn apart_below(&self, dir: &Path) -> bool {
        let real = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
        self.places_apart().iter().any(|at| at.starts_with(&real))
    }
    fn places_apart(&self) -> Vec<PathBuf> {
        let real = |at: PathBuf| at.canonicalize().unwrap_or(at);
        let places = self.slots.values().flat_map(Slot::places_apart);
        places.map(real).collect()
    }
    /// The repository that a request is about: that of the project, or one below it.
    fn repo(&self, v: &Value<'_>) -> Result<PathBuf, String> {
        match v["repo"].text() {
            "" => Ok(self.root.dir.clone()),
            name => crate::git::nested::place(&self.root.dir, name)
                .ok_or_else(|| crate::git::status::NONE.into()),
        }
    }
    fn route(&mut self, v: &Value<'_>) -> Result<String, String> {
        let op = v["op"].text();
        // A copy of a project that takes itself away still tells how that went.
        let check = v["check"].text();
        let awaited = op == "verify_poll" && self.slow.has(check) && self.leaves.contains(check);
        if v["project"].text() != self.root.id || !awaited && !self.check() {
            return Err(DENIED.into());
        }
        match op {
            "rules" => {
                if v["set"].yes() && !self.write {
                    return Err(READ_ONLY.into());
                }
                return crate::rules::serve(&crate::system::own()?, v);
            }
            "usage" => {
                let days = v["days"]
                    .number::<u32>()
                    .filter(|n| matches!(n, 0 | 1 | 7 | 30))
                    .ok_or(BAD)?;
                let profile = v["connection"].text();
                let connection = if profile.is_empty() {
                    None
                } else {
                    Some(
                        Connection::ALL
                            .iter()
                            .copied()
                            .find(|c| c.command() == profile)
                            .ok_or(BAD)?,
                    )
                };
                let mut index = Index::new()?;
                index.refresh();
                let model = v["model"].text();
                let filter = crate::index::Filter {
                    dir: self.root.dir.clone(),
                    connection,
                    model: (!model.is_empty()).then(|| model.to_owned()),
                    ..Default::default()
                };
                let mut report = crate::allowance::Dashboard::read(&index, &filter, days);
                for slot in self.slots.values() {
                    slot.merge_limits(&mut report);
                }
                let knows = self.able.accounts;
                if v["refresh"].yes() {
                    return self.slow.measured(v, &self.root.dir, report, knows);
                }
                accounts::seen(&mut report, knows);
                return Ok(report.encode());
            }
            renewal::FEATURE => {
                let used = self.uses(v["bin"].text());
                return self.slow.renewal(v, &self.root.dir, self.write, used);
            }
            op if slow::knows(op) => return self.slow.answer(v, &self.root.dir, self.write),
            "release-idle-v1" if self.write => {
                let released = self
                    .slots
                    .values_mut()
                    .map(|slot| usize::from(slot.release_idle()))
                    .sum::<usize>();
                return Ok(format!(r#"{{"released":{released}}}"#));
            }
            "release-idle-v1" => return Err(READ_ONLY.into()),
            "receipt" | "runs" | "attach" => return self.deliveries(v),
            "grant" => {
                self.write = v["write"].yes();
                if !self.write {
                    self.checks.revoke();
                    self.errands.revoke();
                    self.jobs.revoke();
                    // What another window has begun goes on, and can still be read here.
                    for slot in self.slots.values_mut().filter(|slot| !slot.found) {
                        #[cfg(unix)]
                        if let Some(t) = slot.detached.take() {
                            persistent::revoke(&t);
                        }
                        slot.stop()
                    }
                }
                return Ok(format!(r#"{{"write":{}}}"#, self.write));
            }
            "work" if self.write || work::looks(v["action"].text(), v["line"].text()) => {
                let slot = v["key"]
                    .number::<u64>()
                    .filter(|&k| k != 0)
                    .map(|k| self.slots.get(&k).ok_or(STALE))
                    .transpose()?;
                if slot.is_some_and(|s| {
                    v["revision"].number() != Some(s.revision)
                        || s.chat.connection.provider().bin() != v["provider"].text()
                }) {
                    return Err(STALE.into());
                }
                let own = slot.filter(|_| v["mine"].yes()).map(Slot::named);
                let source = slot.map(|s| &s.chat);
                return self.jobs.request(v, &self.root, source, own.as_ref());
            }
            errands::FEATURE => {
                let dir = self.repo(v)?;
                // Other windows and terminals work on the same files.
                let busy = self.errands.moves(v) && self.at_work(&dir);
                return self.errands.answer(v, &dir, self.write, busy);
            }
            roads::FEATURE if self.write || roads::looks(v["action"].text()) => {
                let dir = self.repo(v)?;
                // Other windows and terminals work on the same files.
                if roads::moves(v["action"].text()) && self.at_work(&dir) {
                    return Err(roads::AT_WORK.into());
                }
                // An answer that is late would end the connection of the window.
                if v["background"].yes()
                    && let Some(work) = self.roads.work(v, &dir)?
                {
                    return self.checks.beside(work);
                }
                return self.roads.answer(v, &dir);
            }
            week::FEATURE => return Ok(week::week(&self.root.dir, false)?.encode()),
            author::FEATURE => {
                let dir = &self.root.dir;
                let repo = match v["repo"].text() {
                    "" => None,
                    name => Some(crate::git::nested::place(dir, name).ok_or(BAD)?),
                };
                let line = v["line"].number();
                let path = v["path"].text();
                let told = author::author(dir, repo.as_deref(), path, line.ok_or(BAD)?)?;
                return Ok(told.write());
            }
            keeper::FEATURE if self.write || keeper::looks(v["action"].text()) => {
                let home = system::own()?;
                let told = keeper::answer(&home, &self.root.id, v)?;
                if v["action"].text() == "put" {
                    keeper::wake(&home, true)
                }
                return Ok(told);
            }
            rounds::FEATURE if self.write => {
                let slot = v["key"].number::<u64>().and_then(|k| self.slots.get(&k));
                return self.jobs.round(v, &self.root.dir, slot.map(|s| &s.chat));
            }
            tidy::FEATURE if self.write => {
                let slot = v["key"].number::<u64>().and_then(|k| self.slots.get(&k));
                let mut chat = Chat::at(
                    connection(v["provider"].text())?,
                    self.root.dir.clone(),
                    None,
                )?;
                chat.model = slot.and_then(|s| s.chat.model.clone());
                let work = tidy::answer(v, chat, self.catalog.clone())?;
                return self.checks.beside(Box::new(work));
            }
            fetch::FEATURE => {
                let slot = v["key"].number::<u64>().and_then(|k| self.slots.get(&k));
                let chat = slot.map(Slot::named);
                let log = || chat.as_ref().and_then(log_of);
                return self.loans.request(v, &self.root.dir, &log);
            }
            tree::FEATURE => {
                let (loans, slow) = (&mut self.loans, &mut self.slow);
                return self.tree.answer(v, &self.root.dir, loans, slow);
            }
            turns::FEATURE => {
                let at_work = || self.at_work(&self.root.dir);
                let work = self.turns.work(v, &self.root.dir, self.write, &at_work)?;
                return self.slow.run(v, work);
            }
            copies::FEATURE => {
                let chat = branch::source(self, v);
                let at_work = |dir: &Path| {
                    let real = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
                    let here = self.root.dir.starts_with(&real);
                    here && self.at_work(dir) || copies::busy(dir) || self.apart_below(dir)
                };
                let (dir, write) = (&self.root.dir, self.write);
                let work = self.copies.work(v, dir, write, chat, &at_work)?;
                let told = self.slow.run(v, work)?;
                if v["action"].text() == "clear" {
                    self.leaves.clone_from(&told)
                }
                return Ok(told);
            }
            ledger::FEATURE => {
                let slot = v["key"].number::<u64>().and_then(|k| self.slots.get(&k));
                return Ok(self.books.tell(slot.map(Slot::named)));
            }
            continuity::FEATURE if self.write => return continuity::handle(&self.root.dir, v),
            continuity::FEATURE => return Err(READ_ONLY.into()),
            "history-v1" | "profile-rules" | "profile-hook" if !self.write => {
                return Err(READ_ONLY.into());
            }
            "history-v1" if self.write => {
                return history::handle(&self.root.dir, v, true);
            }
            "health" if v["processes"].yes() => {
                return Ok(crate::sysinfo::process_report(&self.root.dir));
            }
            "health" => return Ok(crate::sysinfo::HostHealth::sample(&self.root.dir).encode()),
            "profile-rules" if self.write => {
                crate::rules::Rules::approve_project(
                    &self.root.dir,
                    v["expected"].text(),
                    v["approve"].yes(),
                )?;
                return Ok("{}".into());
            }
            "profile-hook" if self.write => {
                let p = crate::profile::ProjectProfile::load(&self.root.dir);
                let cmd = v["command"].text();
                if !p.present
                    || p.encode() != v["expected"].text()
                    || cmd.is_empty()
                    || ![p.on_turn_done, p.on_error, p.on_checkpoint]
                        .iter()
                        .any(|s| s.trim() == cmd)
                {
                    return Err(BAD.into());
                }
                if v["background"].yes() {
                    return self.checks.start(self.root.dir.clone(), cmd.to_owned());
                }
                return verify::run(&self.root.dir, cmd);
            }
            "profile" => match v["action"].text() {
                "init" if self.write => {
                    crate::profile::ProjectProfile::write_starter(
                        &self.root.dir,
                        v["assistant"].text(),
                        v["verify"].text(),
                    )?;
                    return Ok(crate::profile::ProjectProfile::load(&self.root.dir).reply());
                }
                "init" => return Err(READ_ONLY.into()),
                _ => return Ok(crate::profile::ProjectProfile::load(&self.root.dir).reply()),
            },
            "decisions" => {
                let _lock =
                    if self.write && matches!(v["action"].text(), "add" | "extract" | "remove") {
                        Some(crate::profile::DecisionLog::lock(&self.root.dir)?)
                    } else {
                        None
                    };
                let mut log = crate::profile::DecisionLog::load(&self.root.dir);
                match v["action"].text() {
                    "add" if self.write => {
                        log.add(v["text"].text(), v["auto"].yes());
                        log.save(&self.root.dir)?;
                    }
                    "extract" if self.write => {
                        if log.extract_from_reply(v["text"].text()) > 0 {
                            log.save(&self.root.dir)?;
                        }
                    }
                    "remove" if self.write => {
                        let id = v["item_id"].number::<u64>().ok_or(BAD)?;
                        if !log.remove(id) {
                            return Err(BAD.into());
                        }
                        log.save(&self.root.dir)?;
                    }
                    "add" | "extract" | "remove" => return Err(READ_ONLY.into()),
                    _ => {}
                }
                return Ok(log.encode());
            }
            "checkpoint" => match v["action"].text() {
                "capture" if self.write => return self.slow.capture(v, &self.root.dir),
                "restore" if self.write => {
                    // Other windows and terminals work on the same files.
                    if self.at_work(&self.root.dir) {
                        return Err(crate::checkpoint::AT_WORK.into());
                    }
                    crate::checkpoint::Checkpoint::restore(&self.root.dir, v["item_id"].text())?;
                    let all = crate::checkpoint::Checkpoint::list(&self.root.dir)?;
                    return Ok(crate::checkpoint::encode_list(&all));
                }
                "capture" | "restore" => return Err(READ_ONLY.into()),
                _ => {
                    let all = crate::checkpoint::Checkpoint::list(&self.root.dir)?;
                    return Ok(crate::checkpoint::encode_list(&all));
                }
            },
            "mcp" => match v["action"].text() {
                "add" if self.write => {
                    let inv = crate::mcp_manage::add_server(
                        &self.root.dir,
                        v["name"].text(),
                        v["target"].text(),
                    )?;
                    return Ok(crate::mcp_manage::encode(&inv));
                }
                "toggle_server" if self.write => {
                    let inv = crate::mcp_manage::toggle_server(
                        &self.root.dir,
                        v["name"].text(),
                        v["enabled"].yes(),
                    )?;
                    return Ok(crate::mcp_manage::encode(&inv));
                }
                "toggle_skill" if self.write => {
                    let inv = crate::mcp_manage::toggle_skill(
                        &self.root.dir,
                        v["owner"].text(),
                        v["name"].text(),
                        v["enabled"].yes(),
                    )?;
                    return Ok(crate::mcp_manage::encode(&inv));
                }
                "add" | "toggle_server" | "toggle_skill" => return Err(READ_ONLY.into()),
                _ => {
                    return Ok(crate::mcp_manage::encode(&crate::mcp_manage::inspect(
                        &self.root.dir,
                    )));
                }
            },
            "verify" if self.write => {
                let cmd = v["command"].text().trim();
                if cmd.is_empty() || cmd.len() > 1024 {
                    return Err("Geçersiz doğrulama komutu.".into());
                }
                if v["background"].yes() {
                    return self.checks.start(self.root.dir.clone(), cmd.to_owned());
                }
                return verify::run(&self.root.dir, cmd);
            }
            "verify_poll" | "verify_stop" if self.slow.has(v["check"].text()) => {
                return self.slow.collect(v["check"].text(), op == "verify_stop");
            }
            "verify_poll" if self.write => return self.checks.poll(v["check"].text()),
            "verify_stop" if self.write => {
                self.checks.stop(v["check"].text());
                return Ok("{}".into());
            }
            "verify" | "verify_poll" | "verify_stop" => return Err(READ_ONLY.into()),
            "fs" if !self.write && matches!(v["action"].text(), "write" | "replace") => {
                return Err(READ_ONLY.into());
            }
            "fs" => return crate::ops::fs_answer(&self.root.dir, v),
            "staged-secrets" => {
                return crate::git::leaks::staged(&self.root.dir).map(|seen| seen.encode());
            }
            "hunk" => {
                let tree = crate::ops::hunk_tree(&self.root.dir)?;
                let root = std::path::Path::new(&tree);
                if v["action"].text() == "revert" {
                    if !self.write {
                        return Err(READ_ONLY.into());
                    }
                    if v["tree"].text() != tree {
                        return Err(STALE.into());
                    }
                    crate::ops::revert_hunk(root, v["patch"].text())?;
                }
                let rows = crate::ops::encode_hunks(&crate::ops::list_hunks(root)?);
                return Ok(format!(
                    r#"{{"tree":{},{}"#,
                    crate::json::quote(&tree),
                    &rows[1..]
                ));
            }
            "tmux" => match v["action"].text() {
                "run" if self.write => {
                    let out = crate::vt::tmux_run(
                        v["session"].text(),
                        &self.root.dir,
                        v["command"].text(),
                    )?;
                    return Ok(format!(r#"{{"output":{}}}"#, quote(&out)));
                }
                "key" if self.write => {
                    let out = crate::vt::tmux_send_key(v["session"].text(), v["key"].text())?;
                    return Ok(format!(r#"{{"output":{}}}"#, quote(&out)));
                }
                "capture" => {
                    let out = crate::vt::tmux_capture(v["session"].text())?;
                    return Ok(format!(r#"{{"output":{}}}"#, quote(&out)));
                }
                _ => return Err(READ_ONLY.into()),
            },
            "intel" if self.write && v["action"].text() == "bench" && v["background"].yes() => {
                let lines = ["a", "b"].map(|key| v[key].text().to_owned());
                let rounds = v["runs"].number();
                let rounds = rounds.unwrap_or(crate::intelligence::bench::ROUNDS);
                return self.checks.compare(self.root.dir.clone(), lines, rounds);
            }
            "intel" => return crate::intelligence::bridge_dispatch(&self.root.dir, v, self.write),
            "file" if self.write => return self.files.request(v),
            "work"
            | "file"
            | rounds::FEATURE
            | roads::FEATURE
            | keeper::FEATURE
            | tidy::FEATURE => {
                return Err(READ_ONLY.into());
            }
            "list" => {
                let mut list = self.sessions(v["query"].text())?;
                list.insert_str(list.len() - 1, &accounts::told());
                return Ok(list);
            }
            branch::FEATURE => return branch::ask(self, v, connection(v["provider"].text())?),
            accounts::FEATURE => return accounts::change(self, v),
            "new" => {
                if self.slots.len() >= 512 {
                    return Err("Oturum sınırına ulaşıldı.".into());
                }
                let c = connection(v["provider"].text())?;
                let mut chat = Chat::at(c, self.root.dir.clone(), None)?;
                chat.fork = branch::origin(self, v, c)?;
                accounts::begins(self, v, &mut chat)?;
                self.next += 1;
                let slot = Slot::new(chat);
                let result = row(self.next, "Yeni sohbet", &slot, "");
                self.slots.insert(self.next, slot);
                return Ok(result);
            }
            _ => (),
        }
        let key = v["key"].number::<u64>().ok_or(BAD)?;
        let first = op == "read" && v["before"].text().is_empty() && v["follow"].yes();
        let follows = first.then(|| self.begin_to_follow(key)).flatten();
        let begins = matches!(op, "send" | "load" | "configure");
        // One whose answer is there does not count, whatever still runs for it.
        let works =
            |s: &&Slot| s.active() && !s.detached.as_ref().is_some_and(delivery::Ticket::rests);
        let running = match begins {
            true => self.slots.values().filter(works).count(),
            false => 0,
        };
        let slot = self.slots.get_mut(&key).ok_or(STALE)?;
        slot.keep_size();
        if slot.chat.cwd.canonicalize().ok().as_ref() != Some(&self.root.dir) {
            return Err(DENIED.into());
        }
        let rev = v["revision"].number::<u64>().ok_or(BAD)?;
        if rev != slot.revision {
            return Err(STALE.into());
        }
        if matches!(op, "steer" | STEER_IMAGES | QUEUE_STEER) {
            if !self.write {
                return Err(READ_ONLY.into());
            }
            return self.files.steer(slot, &self.root, v);
        }
        #[cfg(unix)]
        if slot.detached.is_some()
            && (matches!(
                op,
                "poll"
                    | "cancel"
                    | "answer"
                    | "listen"
                    | END_AGENT
                    | CHORE_LOG
                    | MCP
                    | worker::MODES
            ) || op == aide::FEATURE && aide::needs_owner(v))
        {
            return persistent::proxy(slot, v, self.write);
        }
        match op {
            "search-log-v1" => {
                let query = v["query"].text().trim();
                if !(2..=80).contains(&query.chars().count()) || query.chars().any(char::is_control)
                {
                    return Err(BAD.into());
                }
                let record = slot.record.ok_or(STALE)?;
                let page = self
                    .board
                    .run(Request::Read(record, v["before"].text().into()))?;
                return Ok(hunt::result(page, query));
            }
            "watch" => return live::watch(&slot.chat, v, seen(v)),
            "read" => {
                let before = follows.as_deref().unwrap_or(v["before"].text());
                let steps = Steps::asked(v);
                let stamp = slot
                    .record
                    .filter(|_| v["before"].text().is_empty())
                    .and_then(|rec| self.board.stamp(rec));
                let asked_stamp = v["stamp"].text();
                if !asked_stamp.is_empty()
                    && v["before"].text().is_empty()
                    && stamp.as_deref() == Some(asked_stamp)
                {
                    let now = time::now();
                    let mut out = format!(
                        r#"{{"unchanged":true,"stamp":{},"revision":{rev},"writable":{},"now":{now}"#,
                        quote(asked_stamp),
                        self.write
                    );
                    out.push_str(&last_effort(&self.catalog, &slot.chat));
                    out.push_str(&slot.tell_size());
                    if slot.chat.id.is_some() {
                        let state = queue::transact(&self.root, &slot.chat, None, None)
                            .unwrap_or_else(|_| "null".into());
                        out.push_str(&format!(r#","queue":{state}"#));
                    }
                    if follows.is_some() {
                        let page = slot.record.is_some();
                        out.push_str(&format!(r#","follow":true,"page":{page}"#));
                    }
                    out.push('}');
                    return Ok(out);
                }
                // From the last one back, as far as they fit.
                let (mut rows, mut room) = (Vec::new(), Room::of(steps));
                let mut reply = match slot.record {
                    Some(record) if steps.is_some() => {
                        self.board.story(record, before, &mut |entry| {
                            let row = story::encode(entry, steps);
                            let fits = room.takes(row.len());
                            if fits {
                                rows.push(row)
                            }
                            fits
                        })?
                    }
                    Some(record) => self.board.run(Request::Read(record, before.into()))?,
                    None => Reply::default(),
                };
                reply.revision = rev;
                reply.writable = self.write;
                let mut encoded = reply.encode();
                if steps.is_some() {
                    rows.reverse();
                    let (rows, now) = (rows.join(","), time::now());
                    encoded.pop();
                    encoded.push_str(&format!(r#","entries":[{rows}],"now":{now}}}"#))
                }
                if let Some(stamp) = &stamp {
                    encoded.pop();
                    encoded.push_str(&format!(r#","stamp":{}}}"#, quote(stamp)));
                }
                if slot.chat.id.is_some() && v["before"].text().is_empty() {
                    let state = queue::transact(&self.root, &slot.chat, None, None)
                        .unwrap_or_else(|_| "null".into());
                    encoded.pop();
                    encoded.push_str(&last_effort(&self.catalog, &slot.chat));
                    encoded.push_str(&slot.tell_size());
                    encoded.push_str(&format!(r#","queue":{state}}}"#));
                }
                if follows.is_some() {
                    // A chat that is not in the list yet has no page.
                    let page = slot.record.is_some();
                    encoded.pop();
                    encoded.push_str(&format!(r#","follow":true,"page":{page}}}"#))
                }
                return Ok(encoded);
            }
            follow::FEATURE => return self.follow(key, v),
            aide::FEATURE => return slot.tell_aide(v),
            CHORE_LOG => return slot.tell_chore(v),
            MCP => return slot.tell_servers(v, self.write),
            "poll" => return slot.poll(v["offset"].number().ok_or(BAD)?, seen(v)),
            "release" if !slot.active() => {
                slot.release();
                return Ok("{}".into());
            }
            "cancel" => {
                slot.stop();
                return Ok("{}".into());
            }
            _ if !self.write => return Err(READ_ONLY.into()),
            "queue" if v["change"].text() == "snapshot" => {
                return queue::transact(&self.root, &slot.chat, None, None);
            }
            "queue" => {
                if live::list(&self.root.dir)
                    .iter()
                    .any(|l| l.matches(&slot.chat))
                {
                    return Err(STALE.into());
                }
                return queue::transact(&self.root, &slot.chat, Some(v), None);
            }
            worker::MODES => return slot.pick(v["mode"].text()),
            "listen" => return slot.listen(&self.root, v["mode"].text()),
            END_AGENT => return slot.end(v),
            "answer" => return slot.answer(v["token"].text(), ask::answer(v).ok_or(BAD)?),
            _ => (),
        }
        // After a reconnect nobody here knows yet of the process that the chat belongs to.
        let owner = match op == "send" && !slot.active() {
            true => delivery::owner(&self.root, &slot.chat),
            false => None,
        };
        // It still answers. The message would wait for all that goes on there afterwards.
        if owner.as_ref().is_some_and(|t| !t.rests()) {
            return Err("Oturum kullanımda.".into());
        }
        // Its answer is there, and only its helpers still work in a process of their own.
        // That takes the next message as well.
        let known = slot.detached.as_ref().is_some_and(delivery::Ticket::rests);
        let rests = op == "send" && (known || owner.is_some());
        if !rests && slot.active() {
            return Err("Oturum kullanımda.".into());
        }
        if !rests && running >= 6 {
            return Err("Aynı anda altı sohbet çalışabilir. Biri bitince yeniden dene.".into());
        }
        // A terminal with this Ortak lets go as soon as nothing runs there.
        if !v["take"].yes()
            && live::list(&self.root.dir)
                .iter()
                .any(|l| l.matches(&slot.chat))
        {
            return Err("Terminalde çalışıyor. Önce terminaldeki oturumu kapat.".into());
        }
        let c = slot.chat.connection;
        if !available(c, &self.root.dir) {
            return Err("Uzak bilgisayarda asistan bulunamadı.".into());
        }
        // A window that does not know of modes sends none.
        let rights = match v["mode"].text() {
            // Only a message brings one.
            "" if op != "send" => slot.rights(),
            "" => Default::default(),
            name => {
                let mode = Mode::picked(name).filter(|m| crate::mode::offered(c).contains(m));
                (mode.ok_or(BAD)?, v["plan"].yes() && c.subscription())
            }
        };
        let limit = subagent_limit(v)?;
        let (window, size) = (requested_window(v, c)?, size::asked(v, c)?);
        let able = self.able.resting(v);
        let action = match op {
            "send" => {
                let text = v["text"].text();
                if text.trim().is_empty() || text.len() > 96 * 1024 || text.contains('\0') {
                    return Err(BAD.into());
                }
                Action::Send(text.to_owned(), self.files.take(&v["files"], text)?)
            }
            "load" if c.profile().is_some() => Action::Load,
            "configure" if c.profile().is_some() => {
                Action::Configure(v["kind"].text().into(), v["value"].text().into())
            }
            _ => return Err(BAD.into()),
        };
        if c.profile().is_none() {
            let (model, effort) = (v["model"].text(), v["effort"].text());
            slot.chat = chosen(&self.catalog, &slot.chat, model, effort)?;
        }
        slot.chat.had_mode(v[crate::mode::OWN].text());
        slot.chat.subagent_limit = limit;
        slot.sized(size, &self.catalog, window);
        slot.chat.no_agents = v[crate::subagents::FEATURE].yes();
        slot.chat.hands = crate::hands::Choice::decode(&v[crate::hands::FEATURE]);
        slot.chat.suggests = v["suggests"].yes();
        // How the user of the window wants to be answered. Without a word of theirs
        // counts what this computer keeps.
        slot.chat.persona = match &v[persona::FEATURE] {
            sent @ Value::Object(_) => Some(Persona::parse(sent).into()),
            _ => Some(persona::unwatched().into()),
        };
        // Reserve before binding the queue head to its receipt. A claim
        // survives launch failure and never authorizes an automatic retry.
        let ticket = if op == "send" {
            // Whoever runs the helpers of the last answer goes on with the chat. Another
            // process would end them.
            let asks = v["persistent"].yes() && slot.comes_back();
            let persistent = rests || asks && !slot.works();
            delivery::Ticket::reserve(&self.root, &slot.chat, slot.revision + 1, v, persistent)?
        } else {
            None
        };
        let claim = if let Action::Send(text, _) = &action
            && v["entry"].exists()
        {
            Some(queue::transact(
                &self.root,
                &slot.chat,
                Some(v),
                Some((text, ticket.as_ref().ok_or(BAD)?)),
            )?)
        } else {
            None
        };
        let window = self.catalog.current(&slot.chat).window;
        let fields = ticket.as_ref().map(delivery::Ticket::fields);
        let mut result = match ticket {
            #[cfg(unix)]
            Some(t) if t.persistent => {
                let before = slot.detached.clone();
                let found = owner.as_ref().map(|t| t.id.clone());
                if owner.is_some() {
                    slot.detached = owner
                }
                let begun = persistent::launch(slot, &self.root, action, window, able, rights, t);
                // It has not taken the message, and this chat was not asked about there.
                let bound = slot.detached.as_ref().map(|t| &t.id);
                if begun.is_err() && found.is_some() && found.as_ref() == bound {
                    slot.detached = before
                }
                begun?
            }
            ordinary => slot.launch(action, &self.root, window, able, rights, ordinary)?,
        };
        if let Some(fields) = fields {
            result.pop();
            result.push_str(&format!(",{fields}}}"));
        }
        if let Some(state) = claim {
            result.pop();
            result.push_str(&format!(r#","queue":{state}}}"#));
        }
        Ok(result)
    }
}
/// How far the window knows the steps of an answer that runs, if it wants to see them.
fn seen(v: &Value<'_>) -> Option<(u64, Steps)> {
    Some((v["seen"].number().unwrap_or(0), Steps::asked(v)?))
}
fn row(key: u64, title: &str, slot: &Slot, tag: &str) -> String {
    let chat = &slot.chat;
    let revision = slot.revision;
    format!(
        r#"{{"key":{key},"revision":{revision},"title":{},"provider":{},"session":{},"model":{},"terminal":{}{}}}"#,
        quote(title),
        quote(chat.connection.provider().bin()),
        quote(chat.id.as_deref().unwrap_or("")),
        quote(chat.model.as_deref().unwrap_or("")),
        quote(tag),
        accounts::mark(chat.account)
    )
}
#[derive(Default)]
struct Server {
    nonce: String,
    able: worker::Able,
    /// So long the window is silent at most.
    silent: Option<std::time::Duration>,
    chats: chats::Look,
    search: search::Search,
    project: Option<Project>,
}
/// The words for all that a window may ask of this host.
pub fn features() -> Vec<&'static str> {
    let mut all = vec![
        CONTEXT_WINDOW,
        size::FEATURE,
        SUBAGENT_LIMIT,
        NEXT,
        crate::subagents::FEATURE,
        crate::hands::FEATURE,
        "delivery-v1",
        "queue-claims-v1",
        QUEUE_STEER,
        QUEUE_FILES,
        "queue-resolution-v1",
        "queue-handoff-v1",
        "list",
        "read",
        "search-log-v1",
        "send",
        "load",
        "configure",
        "poll",
        "cancel",
        "answer",
        "watch",
        "work",
        "release",
        "usage",
        "queue",
        "steer",
        STEER_IMAGES,
        "selected-review",
        "v20",
        "v21",
        "continuity-v1",
        "history-v1",
        "history-range-v1",
        "item-id-v1",
        "release-idle-v1",
        OWN_TURNS,
        RULES,
        worker::left::FEATURE,
        CHORE_LOG,
        MCP,
        REPLACE,
        STAGED,
        CHECKS,
        worker::MODES,
        crate::mode::AGENTS,
        crate::mode::OWN,
        crate::marks::FEATURE,
        crate::rules::FEATURE,
        crate::jobs::shells::FEATURE,
        persona::FEATURE,
        persona::CHROME,
        crate::takeover::FEATURE,
        roads::FEATURE,
        roads::COMMITS,
        errands::FEATURE,
        author::FEATURE,
        keeper::FEATURE,
        keeper::ONCE,
        keeper::REVISIONS,
        week::FEATURE,
        rounds::FEATURE,
        rounds::ASKS,
        tidy::FEATURE,
        ask::FEATURE,
        focus::FEATURE,
        chats::FEATURE,
        search::FEATURE,
        crate::awake::FEATURE,
        super::folders::PATHS,
        files::FEATURE,
        fetch::FEATURE,
        tree::FEATURE,
        turns::FEATURE,
        copies::FEATURE,
        follow::FEATURE,
        ledger::FEATURE,
        commands::FEATURE,
        branch::FEATURE,
        aide::FEATURE,
        work::LOOKS,
        work::COMMITS,
        work::MINE,
        work::NESTED,
        story::FEATURE,
        silence::FEATURE,
        crate::storage::FEATURE,
        renewal::FEATURE,
        crate::alike::FEATURE,
        accounts::FEATURE,
    ];
    if cfg!(unix) {
        all.push(PERSISTENT)
    }
    all
}
/// Only some systems can do this, so a host without it need not be an older one.
pub const PERSISTENT: &str = "persistent-v1";
impl Server {
    /// The next request. None when the window is gone, with a word or without one.
    fn next(&self, input: &mut silence::Line) -> Result<Option<Vec<u8>>, String> {
        let at_work = || self.project.as_ref().is_some_and(Project::unfinished);
        frame(&mut input.within(self.silent, &at_work), MAX_REQUEST)
    }
    fn route(&mut self, v: &Value<'_>) -> Result<String, String> {
        if self.nonce.is_empty() {
            if v["op"].text() != "hello" {
                return Err(BAD.into());
            }
            self.nonce = random_code()?;
            let can = |name: &str| v["features"].items().iter().any(|f| f.text() == name);
            self.able = worker::Able {
                asks: can(ask::FEATURE),
                long: can(ask::LONG),
                hears: can(OWN_TURNS),
                accounts: can(accounts::FEATURE),
                ..Default::default()
            };
            self.silent = silence::promised(v);
            // An older window says none.
            crate::lang::choose(v[crate::lang::FEATURE].text() == "en");
            let projects = roots()?
                .into_iter()
                .filter(Root::valid)
                .map(|p| p.encode())
                .collect::<Vec<_>>()
                .join(",");
            keeper::wake(&system::own()?, false);
            let index = Index::new().map_err(|_| STORE)?;
            let user =
                std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
            let features = features().into_iter().map(quote);
            let features = features.collect::<Vec<_>>().join(",");
            return Ok(format!(
                r#"{{"version":"{}","os":"{}","user":{},"projects":[{}],"scope":"read","features":[{features}],"providers":{}}}"#,
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                quote(&clean(&user)),
                projects,
                providers(&system::own()?, &Catalog::load(&index))
            ));
        }
        if v["server"].text() != self.nonce {
            return Err(STALE.into());
        }
        if v["op"].text() == silence::ALIVE {
            return Ok("{}".into());
        }
        if v["op"].text() == chats::FEATURE {
            return self.chats.list(roots()?);
        }
        if v["op"].text() == search::FEATURE {
            return self.search.answer(v, &mut self.chats, roots);
        }
        if v["op"].text() == crate::marks::FEATURE {
            return chats::mark(v);
        }
        if v["op"].text() == crate::jobs::shells::FEATURE {
            return crate::jobs::shells::answer(v);
        }
        if v["op"].text() == persona::FEATURE {
            return persona::answer(v);
        }
        if v["op"].text() == crate::storage::FEATURE {
            // It can delete chats of every project. Whoever has closed every folder for SSH
            // wants nothing changed that way either.
            if v["action"].text() == "set" {
                if roots()?.is_empty() {
                    return Err(DENIED.into());
                }
                if !self.project.as_ref().is_some_and(|open| open.write) {
                    return Err(READ_ONLY.into());
                }
            }
            return crate::storage::answer(v);
        }
        if v["op"].text() == crate::alike::FEATURE {
            if roots()?.is_empty() {
                return Err(DENIED.into());
            }
            return crate::alike::answer(v);
        }
        if v["op"].text() == "select" && self.project.is_none() {
            let root = roots()?
                .into_iter()
                .find(|r| r.id == v["project"].text() && r.valid())
                .ok_or(DENIED)?;
            let board = Board::new(root.dir.clone(), false, false, None)?
                .keyless()
                .with_silent();
            let catalog = Catalog::load(&Index::new().map_err(|_| STORE)?);
            let mut project = Project {
                jobs: Default::default(),
                roads: Default::default(),
                errands: Default::default(),
                files: files::Files::new()?,
                loans: Default::default(),
                books: Default::default(),
                checks: Default::default(),
                slow: Default::default(),
                leaves: String::new(),
                tree: Default::default(),
                turns: Default::default(),
                copies: Default::default(),
                root,
                board,
                slots: Default::default(),
                catalog,
                write: false,
                able: self.able,
                next: 1_000_000,
            };
            let list = project.sessions("")?;
            let result = format!(
                r#"{{"dir":{},"providers":{},"list":{list}{}}}"#,
                quote(&project.root.dir.to_string_lossy()),
                providers(&project.root.dir, &project.catalog),
                accounts::told()
            );
            self.project = Some(project);
            return Ok(result);
        }
        self.project.as_mut().ok_or(DENIED)?.route(v)
    }
}
pub fn serve(input: impl Read + Send + 'static, output: impl Write) -> Result<(), String> {
    let end = serves(input, output);
    // The window is gone. An assistant that is being replaced must not stay in half.
    renewal::finish();
    end
}
fn serves(input: impl Read + Send + 'static, mut output: impl Write) -> Result<(), String> {
    #[cfg(not(test))]
    crate::git::snapshot::history::maintain();
    #[cfg(unix)]
    persistent::remember();
    let mut server = Server::default();
    let mut previous = 0u64;
    let mut input = silence::Line::of(input);
    while let Some(line) = server.next(&mut input)? {
        let v = json::parse(&line).ok_or(BAD)?;
        let id = v["id"]
            .number::<u64>()
            .filter(|&i| i > previous)
            .ok_or(BAD)?;
        if v["v"].number() != Some(VERSION) {
            return Err("Huddlemux CLI güncellemesi gerekli.".into());
        }
        previous = id;
        let key = v["key"].number::<u64>().unwrap_or_default();
        let body = match server.route(&v) {
            Ok(data) => format!(r#""data":{data}"#),
            Err(e) => format!(
                r#""error":{}"#,
                quote(&clean(&e).chars().take(280).collect::<String>())
            ),
        };
        let response = format!(
            r#"{{"v":1,"id":{id},"seq":{id},"server":{},"key":{key},{body}}}"#,
            quote(&server.nonce)
        );
        if response.len() >= MAX_FRAME {
            writeln!(output,r#"{{"v":1,"id":{id},"seq":{id},"server":{},"key":{key},"error":"SSH yanıtı boyut sınırını aştı."}}"#,quote(&server.nonce)).and_then(|_|output.flush()).map_err(|_|IO)?;
            continue;
        }
        writeln!(output, "{response}")
            .and_then(|_| output.flush())
            .map_err(|_| IO)?;
    }
    Ok(())
}
