//! SSH exec subsystem. No network listeners, web grants or terminal parsing here.
//! The caller authenticates the OS account via OpenSSH. Paths are accepted
//! only by the local registration command. Wire requests use opaque handles, except for
//! `fetch`, which gives only files of the project and those that the chat has named.
pub mod aide;
pub mod ask;
pub mod branch;
pub mod chats;
pub mod commands;
pub mod continuity;
mod delivery;
pub mod fetch;
pub mod files;
pub mod follow;
pub mod history;
mod hunt;
pub mod keeper;
pub mod ledger;
mod line;
#[cfg(unix)]
pub mod persistent;
mod queue;
pub mod roads;
pub mod rounds;
pub mod story;
mod verify;
pub mod work;
mod worker;
use super::{BAD, Reply, Request, live, random_code, sessions::Board};
use crate::{
    archive::{author, deeds::log_of, week},
    catalog::Catalog,
    chat::Chat,
    connection::Connection,
    git::focus,
    git::leaks::FEATURE as STAGED,
    index::Index,
    json::{self, Value, quote},
    mode::Mode,
    model::{clean, safe_id},
    ops::REPLACE,
    persona::{self, Persona},
    system, time,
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
/// In the hello of a window and of a host that tell each other what still works after an
/// answer, and what the assistant says by itself then.
pub const OWN_TURNS: &str = "own-turns-v1";
/// Ends one sub-agent of a chat. Whoever knows `OWN_TURNS` knows this as well. With
/// `CHORES` it also ends a command that runs on in the background.
pub const END_AGENT: &str = "end-agent";
pub use worker::left::FEATURE as CHORES;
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
    let file = system::own()?.join("ssh-projects.json");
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
pub fn register(path: &Path, allow: bool) -> Result<PathBuf, String> {
    let base = system::own()?;
    system::private(&base).map_err(|_| STORE)?;
    let _guard = system::lock(&base.join("ssh-projects.lock"), true)?;
    let mut roots = roots()?;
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
    files: files::Files,
    loans: fetch::Loans,
    books: ledger::Books,
    checks: verify::Checks,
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
                        r#"{{"name":{},"levels":{},"default_effort":{},"both":{}}}"#,
                        quote(&m.id),
                        quote(&m.levels.join(" ")),
                        quote(cat.default_effort(&chat, &m)),
                        m.levels.iter().any(|l| l == crate::catalog::ULTRACODE)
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
                r#"{{"default":{},"default_effort":{},"window":{},"bin":{},"installed":{},"account":"unchecked","models":[{}]{options}}}"#,
                quote(&current.id),
                quote(&current.default),
                current.window.unwrap_or(0),
                quote(c.provider().bin()),
                available(c, dir),
                models
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{entries}]")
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
            let slot = self.slots.entry(k).or_insert_with(|| Slot::new(chat));
            entries.push(row(k, &s.title, slot, terminal.map_or("", |v| &v.tag)));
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
    fn route(&mut self, v: &Value<'_>) -> Result<String, String> {
        if v["project"].text() != self.root.id || !self.check() {
            return Err(DENIED.into());
        }
        let op = v["op"].text();
        match op {
            "rules" => {
                if v["set"].yes() {
                    if !self.write {
                        return Err(READ_ONLY.into());
                    }
                    let rules = crate::rules::Rules::from_value(&v["rules"]);
                    rules.save()?;
                    return Ok(rules.encode());
                }
                return Ok(crate::rules::Rules::read().encode());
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
                if v["refresh"].yes() {
                    crate::allowance::refresh(&mut report.cards, &self.root.dir)
                }
                return Ok(report.encode());
            }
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
                    self.jobs.revoke();
                    for slot in self.slots.values_mut() {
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
            roads::FEATURE if self.write || roads::looks(v["action"].text()) => {
                let dir = match v["repo"].text() {
                    "" => self.root.dir.clone(),
                    name => crate::git::nested::place(&self.root.dir, name)
                        .ok_or(crate::git::status::NONE)?,
                };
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
            fetch::FEATURE => {
                let slot = v["key"].number::<u64>().and_then(|k| self.slots.get(&k));
                let chat = slot.map(Slot::named);
                let log = || chat.as_ref().and_then(log_of);
                return self.loans.request(v, &self.root.dir, &log);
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
                    return Ok(crate::profile::ProjectProfile::load(&self.root.dir).encode());
                }
                "init" => return Err(READ_ONLY.into()),
                _ => return Ok(crate::profile::ProjectProfile::load(&self.root.dir).encode()),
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
                "capture" if self.write => {
                    crate::checkpoint::Checkpoint::capture(&self.root.dir, v["label"].text())?;
                    let all = crate::checkpoint::Checkpoint::list(&self.root.dir);
                    return Ok(crate::checkpoint::encode_list(&all));
                }
                "restore" if self.write => {
                    // Other windows and terminals work on the same files.
                    if self.slots.values().any(|s| s.active() || s.works())
                        || delivery::busy(&self.root.dir)
                        || live::works_in(&self.root.dir)
                    {
                        return Err(crate::checkpoint::AT_WORK.into());
                    }
                    crate::checkpoint::Checkpoint::restore(&self.root.dir, v["item_id"].text())?;
                    let all = crate::checkpoint::Checkpoint::list(&self.root.dir);
                    return Ok(crate::checkpoint::encode_list(&all));
                }
                "capture" | "restore" => return Err(READ_ONLY.into()),
                _ => {
                    let all = crate::checkpoint::Checkpoint::list(&self.root.dir);
                    return Ok(crate::checkpoint::encode_list(&all));
                }
            },
            "github" => match v["action"].text() {
                "create_pr" if self.write => {
                    let url = crate::github::create_pr(
                        &self.root.dir,
                        v["title"].text(),
                        v["body"].text(),
                        v["draft"].yes(),
                    )?;
                    return Ok(format!(r#"{{"url":{}}}"#, quote(&url)));
                }
                "create_pr" => return Err(READ_ONLY.into()),
                _ => return Ok(crate::github::encode(&crate::github::list(&self.root.dir)?)),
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
            "symbols" => match v["action"].text() {
                "extract" => {
                    let line = v["line"].number::<usize>().unwrap_or(1);
                    let body =
                        crate::symbols::extract_symbol(&self.root.dir, v["path"].text(), line)?;
                    return Ok(format!(r#"{{"body":{}}}"#, quote(&body)));
                }
                _ => {
                    let hits =
                        crate::symbols::search_symbols(&self.root.dir, v["query"].text(), 40);
                    return Ok(crate::symbols::encode_symbols(&hits));
                }
            },
            "ci" => match v["action"].text() {
                "log" => {
                    let id = v["item_id"].number::<u64>().ok_or(BAD)?;
                    let log = crate::ops::ci_failed_log(&self.root.dir, id)?;
                    return Ok(format!(r#"{{"log":{}}}"#, quote(&log)));
                }
                "pr_comments" => {
                    let pr = v["pr"].number::<u64>().ok_or(BAD)?;
                    let list = crate::ops::pr_comments(&self.root.dir, pr)?;
                    return Ok(crate::ops::encode_pr_comments(&list));
                }
                _ => {
                    let runs = crate::ops::ci_runs(&self.root.dir)?;
                    return Ok(crate::ops::encode_ci(&runs));
                }
            },
            "services" => match v["action"].text() {
                "logs" => {
                    let log = crate::ops::docker_logs(&self.root.dir, v["name"].text())?;
                    return Ok(format!(r#"{{"log":{}}}"#, quote(&log)));
                }
                "start" | "stop" | "restart" if self.write => {
                    crate::ops::docker_action(
                        &self.root.dir,
                        v["name"].text(),
                        v["action"].text(),
                    )?;
                    let items = crate::ops::list_services(&self.root.dir);
                    return Ok(crate::ops::encode_services(&items));
                }
                "start" | "stop" | "restart" => return Err(READ_ONLY.into()),
                _ => {
                    let items = crate::ops::list_services(&self.root.dir);
                    return Ok(crate::ops::encode_services(&items));
                }
            },
            "db" => match v["action"].text() {
                "query" => {
                    let out =
                        crate::ops::db_query(&self.root.dir, v["target"].text(), v["sql"].text())?;
                    return Ok(format!(r#"{{"output":{}}}"#, quote(&out)));
                }
                _ => {
                    let out = crate::ops::db_schema(&self.root.dir, v["target"].text())?;
                    return Ok(format!(r#"{{"output":{}}}"#, quote(&out)));
                }
            },
            "logwatch" => {
                let hit = crate::ops::scan_log_errors(&self.root.dir, v["source"].text())?;
                return Ok(format!(r#"{{"output":{}}}"#, quote(&hit)));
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
            "web" => {
                let doc = crate::symbols::fetch_web_doc(v["url"].text())?;
                return Ok(format!(r#"{{"doc":{}}}"#, quote(&doc)));
            }
            "intel" if self.write && v["action"].text() == "bench" && v["background"].yes() => {
                let lines = ["a", "b"].map(|key| v[key].text().to_owned());
                let rounds = v["runs"].number();
                let rounds = rounds.unwrap_or(crate::intelligence::bench::ROUNDS);
                return self.checks.compare(self.root.dir.clone(), lines, rounds);
            }
            "intel" => return crate::intelligence::bridge_dispatch(&self.root.dir, v, self.write),
            "team" => return crate::team::bridge_dispatch(&self.root.dir, v, self.write),
            "file" if self.write => return self.files.request(v),
            "work" | "file" | rounds::FEATURE | roads::FEATURE | keeper::FEATURE => {
                return Err(READ_ONLY.into());
            }
            "list" => return self.sessions(v["query"].text()),
            branch::FEATURE => return branch::ask(self, v, connection(v["provider"].text())?),
            "new" => {
                if self.slots.len() >= 512 {
                    return Err("Oturum sınırına ulaşıldı.".into());
                }
                let c = connection(v["provider"].text())?;
                let mut chat = Chat::at(c, self.root.dir.clone(), None)?;
                chat.fork = branch::origin(self, v, c)?;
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
                "poll" | "cancel" | "answer" | "listen" | END_AGENT | worker::MODES
            ) || op == aide::FEATURE && !v["there"].yes())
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
            "listen" => return slot.listen(&self.root),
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
        if !rests && (running >= 6 || slot.active()) {
            return Err("Oturum kullanımda.".into());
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
            "" => Default::default(),
            name => {
                let mode = Mode::picked(name).filter(|m| crate::mode::offered(c).contains(m));
                (mode.ok_or(BAD)?, v["plan"].yes() && c.subscription())
            }
        };
        let limit = subagent_limit(v)?;
        let window = requested_window(v, c)?;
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
        slot.chat.subagent_limit = limit;
        slot.chat.requested_window = window;
        // How the user of the window wants to be answered. Without a word of theirs
        // counts what this computer keeps.
        slot.chat.persona = match &v[persona::FEATURE] {
            sent @ Value::Object(_) => Some(Persona::parse(sent).into()),
            _ => None,
        };
        // Reserve before binding the queue head to its receipt. A claim
        // survives launch failure and never authorizes an automatic retry.
        let ticket = if op == "send" {
            // Whoever runs the helpers of the last answer goes on with the chat. Another
            // process would end them.
            let persistent = rests || v["persistent"].yes() && !slot.works();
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
                let begun =
                    persistent::launch(slot, &self.root, action, window, self.able, rights, t);
                // It has not taken the message, and this chat was not asked about there.
                let bound = slot.detached.as_ref().map(|t| &t.id);
                if begun.is_err() && found.is_some() && found.as_ref() == bound {
                    slot.detached = before
                }
                begun?
            }
            ordinary => slot.launch(action, &self.root, window, self.able, rights, ordinary)?,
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
        r#"{{"key":{key},"revision":{revision},"title":{},"provider":{},"session":{},"model":{},"terminal":{}}}"#,
        quote(title),
        quote(chat.connection.provider().bin()),
        quote(chat.id.as_deref().unwrap_or("")),
        quote(chat.model.as_deref().unwrap_or("")),
        quote(tag)
    )
}
#[derive(Default)]
struct Server {
    nonce: String,
    able: worker::Able,
    chats: chats::Look,
    project: Option<Project>,
}
/// The words for all that a window may ask of this host.
pub fn features() -> Vec<&'static str> {
    let mut all = vec![
        CONTEXT_WINDOW,
        SUBAGENT_LIMIT,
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
        worker::left::FEATURE,
        REPLACE,
        STAGED,
        CHECKS,
        worker::MODES,
        crate::mode::AGENTS,
        crate::marks::FEATURE,
        crate::rules::FEATURE,
        crate::jobs::shells::FEATURE,
        persona::FEATURE,
        crate::takeover::FEATURE,
        roads::FEATURE,
        roads::COMMITS,
        author::FEATURE,
        keeper::FEATURE,
        week::FEATURE,
        rounds::FEATURE,
        rounds::ASKS,
        ask::FEATURE,
        focus::FEATURE,
        chats::FEATURE,
        files::FEATURE,
        fetch::FEATURE,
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
    ];
    if cfg!(unix) {
        all.push(PERSISTENT)
    }
    all
}
/// Only some systems can do this, so a host without it need not be an older one.
pub const PERSISTENT: &str = "persistent-v1";
impl Server {
    fn route(&mut self, v: &Value<'_>) -> Result<String, String> {
        if self.nonce.is_empty() {
            if v["op"].text() != "hello" {
                return Err(BAD.into());
            }
            self.nonce = random_code()?;
            let can = |name: &str| v["features"].items().iter().any(|f| f.text() == name);
            self.able = worker::Able {
                asks: can(ask::FEATURE),
                hears: can(OWN_TURNS),
            };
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
        if v["op"].text() == chats::FEATURE {
            return self.chats.list(roots()?);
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
        if v["op"].text() == "select" && self.project.is_none() {
            let root = roots()?
                .into_iter()
                .find(|r| r.id == v["project"].text() && r.valid())
                .ok_or(DENIED)?;
            let board = Board::new(root.dir.clone(), false, false, None)?.keyless();
            let catalog = Catalog::load(&Index::new().map_err(|_| STORE)?);
            let mut project = Project {
                jobs: Default::default(),
                roads: Default::default(),
                files: files::Files::new()?,
                loans: Default::default(),
                books: Default::default(),
                checks: Default::default(),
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
                r#"{{"dir":{},"providers":{},"list":{list}}}"#,
                quote(&project.root.dir.to_string_lossy()),
                providers(&project.root.dir, &project.catalog)
            );
            self.project = Some(project);
            return Ok(result);
        }
        self.project.as_mut().ok_or(DENIED)?.route(v)
    }
}
pub fn serve(mut input: impl BufRead, mut output: impl Write) -> Result<(), String> {
    #[cfg(not(test))]
    crate::git::snapshot::history::maintain();
    let mut server = Server::default();
    let mut previous = 0u64;
    while let Some(line) = frame(&mut input, MAX_REQUEST)? {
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
