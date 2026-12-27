//! One bounded, redacted projection per explicitly shared tab. Engine and
//! permission ownership never move to the browser or to a second Bus reader.
#[cfg(test)]
mod face;
mod facts;
mod http;
pub mod panel;
#[cfg(any(test, feature = "visual-test"))]
mod samples;
mod view;
use crate::{
    app::{App, Tab},
    platform::Prefs,
    worker::{Command, Request},
};
use huddlemux_core::{
    connection::Connection,
    remote::{Web, random_code},
    stream::Answer,
};
pub use panel::Sharing;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
const IDLE: Duration = Duration::from_secs(1800);
const TTL: Duration = Duration::from_secs(12 * 3600);
const PAIR: Duration = Duration::from_secs(120);
/// How often the numbers of a chat are looked at.
const LOOK: Duration = Duration::from_secs(2);
/// So many chats are shared at once.
const SLOTS: usize = 12;

fn secret() -> Result<String, String> {
    Ok(random_code()? + &random_code()?)
}
fn safe_text(text: &str) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|token| {
            let word = token.trim_end();
            let lower = word.to_ascii_lowercase();
            if word.contains('\\')
                || word.starts_with('/')
                || word.contains(":/")
                || word.contains("(/")
                || word.contains("`/")
                || word.contains("=/")
                || word.contains("/Users/")
                || word.contains("/home/")
                || word.contains("/tmp/")
                || word.contains("/private/")
                || word.contains("~/")
                || word.contains("/etc/")
                || word.contains("/var/")
                || lower.contains("sk-")
                || lower.contains("api_key=")
                || lower.starts_with("ghp_")
            {
                if word.len() == token.len() {
                    "[gizli]"
                } else {
                    "[gizli] "
                }
            } else {
                token
            }
        })
        .collect()
}
/// What a device may do besides watching.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Rights {
    pub write: bool,
    pub cancel: bool,
    pub decide: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Right {
    Write,
    Cancel,
    Decide,
}
impl Rights {
    fn has(mut self, right: Right) -> bool {
        *self.get(right)
    }
    fn get(&mut self, right: Right) -> &mut bool {
        match right {
            Right::Write => &mut self.write,
            Right::Cancel => &mut self.cancel,
            Right::Decide => &mut self.decide,
        }
    }
    fn flip(&mut self, right: Right) {
        let on = self.get(right);
        *on = !*on
    }
}
struct Pending {
    id: String,
    code: String,
    at: Instant,
    proposed: Rights,
    approved: Option<Rights>,
    kind: &'static str,
}
struct Device {
    id: String,
    csrf: String,
    at: Instant,
    last: Instant,
    rights: Rights,
    kind: &'static str,
}
/// What a browser says it runs on. Only a hint for people: the code on both
/// screens tells who it is.
fn kind(agent: &str) -> &'static str {
    let all = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        // An iPad asks for pages as a Mac does.
        ("Macintosh", "Mac veya iPad"),
        ("Linux", "Linux"),
    ];
    let found = all.iter().find(|(word, _)| agent.contains(word));
    found.map_or("Tarayıcı", |(_, name)| name)
}
struct Entry {
    user: bool,
    text: String,
    summary: String,
    error: &'static str,
    /// What the answer used, once that is known.
    spend: Value,
}
impl Entry {
    fn encode(&self) -> Value {
        json!({"user":self.user,"text":self.text,"summary":self.summary,"error":self.error,"spend":self.spend})
    }
}
struct Permit {
    key: u64,
    external: String,
    read: Option<String>,
}
fn safe_read(t: &Tab, r: &Request) -> Option<String> {
    // All commands, writes, external paths and agent-defined actions stay local.
    if !t.chat.connection.subscription()
        || t.chat.connection.provider().bin() != "claude"
        || !r.ask.permission()
        || r.ask.action != "Read"
    {
        return None;
    }
    let args: Value = serde_json::from_str(&r.ask.detail).ok()?;
    let file = args["file_path"].as_str()?;
    matches!(
        file,
        "README.md" | "Cargo.toml" | "CHANGELOG.md" | "LICENSE"
    )
    .then(|| file.into())
}
struct Slot {
    id: String,
    owner: Option<String>,
    tab: u64,
    dir: PathBuf,
    connection: Connection,
    project: String,
    title: String,
    model: String,
    revision: u64,
    turn: u64,
    busy: bool,
    /// The turn runs in a terminal, so nobody can stop it from here.
    there: bool,
    stage: String,
    waiting: bool,
    permit: Option<Permit>,
    size: usize,
    lines: Vec<Entry>,
    offset: usize,
    summary: bool,
    number: u64,
    ring: VecDeque<(u64, String)>,
    held: bool,
    /// What the answers used, all together.
    spent: u64,
    /// How the chat stands (facts.rs), and when that was looked at.
    facts: Value,
    looked: Option<Instant>,
}
impl Slot {
    fn new(id: String, t: &Tab, summary: bool) -> Self {
        let mut slot = Self {
            id,
            owner: None,
            tab: t.id,
            dir: t.chat.cwd.clone(),
            connection: t.chat.connection,
            project: safe_text(&t.label()),
            title: String::new(),
            model: String::new(),
            revision: 0,
            turn: 0,
            busy: false,
            there: false,
            stage: String::new(),
            waiting: false,
            permit: None,
            size: 0,
            lines: vec![],
            offset: 0,
            summary,
            number: 0,
            ring: VecDeque::new(),
            held: false,
            spent: 0,
            facts: Value::Null,
            looked: None,
        };
        slot.sync(t, summary);
        slot
    }
    fn visible_to(&self, device: &str) -> bool {
        self.owner.as_deref().is_none_or(|o| o == device)
    }
    fn writable(&self) -> bool {
        self.connection.api()
    }
    fn publish(&mut self, kind: &str, value: Value) {
        self.number += 1;
        if self.ring.len() == 96 {
            self.ring.pop_front();
        }
        let mut body =
            json!({"kind":kind,"rev":self.revision,"turn":self.turn,"data":value}).to_string();
        if body.len() > 8192 {
            body = r#"{"kind":"reset"}"#.into()
        }
        self.ring.push_back((self.number, body));
    }
    fn sync(&mut self, t: &Tab, summary: bool) {
        let first = t.pending.first();
        let waiting = first.is_some();
        // A question or a plan needs more than a yes or no.
        let permit = first.filter(|r| r.ask.permission());
        let permitted = self.permit.as_ref().map(|p| p.key);
        let mut reset = self.number == 0 || self.size != t.docs.len() || summary != self.summary;
        let model = t
            .chat
            .model
            .clone()
            .unwrap_or_else(|| t.state.model.clone());
        self.there = !t.busy && t.runs_there();
        let works = t.busy || self.there;
        let busy =
            works || t.loading || t.transfer.is_some() || t.carry.is_some() || t.approval.is_some();
        if self.turn != t.turn
            || self.busy != busy
            || self.model != model
            || self.waiting != waiting
            || permitted != permit.map(|p| p.key)
            || reset
        {
            self.revision += 1;
            if self.turn != t.turn || permitted != permit.map(|p| p.key) {
                self.permit = permit.and_then(|r| {
                    Some(Permit {
                        key: r.key,
                        external: random_code().ok()?,
                        read: safe_read(t, r),
                    })
                })
            }
            self.turn = t.turn;
            self.waiting = waiting;
            self.busy = busy;
            self.title = safe_text(&t.title);
            self.model = model;
            reset = true;
        }
        // The log tells a moment after an answer what it used. That is no new state of the
        // chat: an order that is on its way still fits.
        let spent = t.docs.iter().filter_map(|d| d.spent.as_ref());
        let spent = spent.fold(0, |sum: u64, s| sum.wrapping_add(s.stats.tokens.total + 1));
        reset |= spent != self.spent;
        self.spent = spent;
        let a = t.docs.last().and_then(|d| d.attempt.as_ref());
        let stage = if permit.is_some() {
            "İzin bekleniyor"
        } else if waiting {
            "Bilgisayarda yanıtın bekleniyor"
        } else if t.cancelled && t.busy {
            "Durduruluyor"
        } else if works && !summary {
            "Çalışıyor"
        } else if works {
            a.map_or("Yanıt bekleniyor", |a| a.stage())
        } else {
            ""
        };
        let text = t.docs.last().map_or("", |d| d.raw.as_str());
        if reset || text.len() < self.offset {
            // Throw away old events when visibility changes. A reset fetches only
            // the newest page, including a single versioned permission snapshot.
            self.ring.clear();
            self.summary = summary;
            self.size = t.docs.len();
            self.offset = 0;
            self.lines.clear();
            let mut budget = 768 * 1024;
            for d in t.docs.iter().rev().take(128) {
                let len = d.raw.len().min(128 * 1024).min(budget);
                if len == 0 && budget == 0 {
                    break;
                }
                budget -= len;
                let raw = &d.raw[..d.raw.floor_char_boundary(len)];
                let mut end = raw.len();
                if self.lines.is_empty() {
                    if works {
                        end = raw.rfind(char::is_whitespace).unwrap_or(0)
                    }
                    self.offset = end;
                }
                let mut body = safe_text(&raw[..end]);
                if len < d.raw.len() {
                    body.push_str("\n[Önizleme sınırı]")
                }
                let attempt = d.attempt.as_ref();
                self.lines.push(Entry {
                    user: d.user,
                    text: body,
                    summary: attempt
                        .filter(|_| summary)
                        .map_or_else(String::new, |a| safe_text(&a.summary)),
                    error: attempt
                        .and_then(|a| a.failure.as_ref())
                        .map_or("", |f| f.message()),
                    spend: d.spent.as_ref().map_or(Value::Null, |s| facts::spent(s)),
                });
            }
            self.lines.reverse();
            self.stage = safe_text(stage);
            self.publish("reset", Value::Null);
        } else {
            let end = text[..text.floor_char_boundary(text.len().min(128 * 1024))]
                .rfind(char::is_whitespace)
                .unwrap_or(0);
            if self.offset < end && !self.lines.is_empty() {
                let delta = safe_text(&text[self.offset..end]);
                self.offset = end;
                self.lines.last_mut().unwrap().text.push_str(&delta);
                self.publish("append", json!(delta))
            }
            let current = if summary {
                a.map_or_else(String::new, |a| safe_text(&a.summary))
            } else {
                String::new()
            };
            if let Some(last) = self.lines.last_mut()
                && (current != last.summary || self.stage != stage)
            {
                last.summary.clone_from(&current);
                self.stage = safe_text(stage);
                self.publish("progress", json!({"stage":self.stage,"summary":current}))
            }
        }
    }
    /// Tells how the chat stands when that has changed.
    fn stands(&mut self, app: &App, t: &Tab) {
        if self.looked.is_some_and(|at| at.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        let facts = facts::of(app, t, self.summary);
        if facts != self.facts {
            self.facts = facts;
            self.publish("facts", self.facts.clone())
        }
    }
    fn page(&self, rights: Rights, before: usize) -> Value {
        let end = before.min(self.lines.len());
        let start = end.saturating_sub(24);
        let permit = self
            .permit
            .as_ref()
            .filter(|_| rights.decide)
            .map(|p| json!({"id":p.external,"read":p.read}));
        json!({"id":self.id,"project":self.project,"title":self.title,"provider":self.connection.label(),"model":self.model,
            "messages":self.lines[start..end].iter().map(Entry::encode).collect::<Vec<_>>(),"before":start,"limited":self.size>self.lines.len(),
            "event":self.number,"rev":self.revision,"turn":self.turn,"busy":self.busy,"stage":self.stage,"waiting":self.waiting,
            "write":rights.write&&self.writable(),"cancel":rights.cancel&&!self.there,"permit":permit,"facts":self.facts})
    }
}
enum Act {
    Send(String),
    Stop,
    Answer(u64, bool),
    New(String),
}
struct Intent {
    device: String,
    op: String,
    slot: String,
    rev: u64,
    act: Act,
}
struct Receipt {
    slot: String,
    request: String,
    result: Value,
    at: Instant,
}
/// So many orders are remembered at once.
const RECEIPTS: usize = 256;
#[derive(Default)]
struct State {
    closed: bool,
    deadline: Option<Instant>,
    slots: Vec<Slot>,
    pending: HashMap<String, Pending>,
    devices: HashMap<String, Device>,
    attempts: VecDeque<Instant>,
    queue: VecDeque<Intent>,
    receipts: HashMap<(String, String), Receipt>,
}
/// A chat of this computer that can be shared now.
fn shareable(t: &Tab) -> bool {
    // One that has not begun shows nothing, but with an API it can begin over there.
    let begun = !t.welcome() || t.chat.connection.api();
    let still = !t.loading && t.transfer.is_none();
    t.ssh.is_none() && t.chat.cwd.is_absolute() && still && begun
}
impl State {
    fn share(&mut self, t: &Tab, prefs: &Prefs) -> Result<(), String> {
        if !shareable(t) {
            return Ok(());
        }
        if self.slots.len() >= SLOTS {
            return Err(format!("En fazla {SLOTS} sohbet paylaşılabilir."));
        }
        let summary = prefs.show_summary(t.chat.connection);
        self.slots.push(Slot::new(random_code()?, t, summary));
        Ok(())
    }
    /// The chats that every device sees, by their tabs.
    fn shared(&self) -> impl Iterator<Item = u64> + '_ {
        let all = self.slots.iter().filter(|p| p.owner.is_none());
        all.map(|p| p.tab)
    }
    fn audience(&self) -> Vec<String> {
        let mut ids: Vec<_> = self.devices.values().map(|d| d.id.clone()).collect();
        ids.sort();
        ids
    }
    fn waiting(&self) -> impl Iterator<Item = &Pending> {
        let all = self.pending.values();
        all.filter(|p| p.approved.is_none() && p.at.elapsed() < PAIR)
    }
    /// Makes room for one more receipt. The oldest go first, unless their orders are
    /// still to be carried out: a page asks for the end of an order within minutes.
    fn remembers(&mut self) -> bool {
        if self.receipts.len() >= RECEIPTS {
            let ended = |r: &&Receipt| r.result["state"] != "queued";
            let mut old: Vec<_> = self.receipts.values().filter(ended).map(|r| r.at).collect();
            old.sort();
            if let Some(last) = old.get(RECEIPTS / 4).or(old.last()).copied() {
                self.receipts
                    .retain(|_, r| r.at > last || r.result["state"] == "queued")
            }
        }
        self.receipts.len() < RECEIPTS
    }
    fn expire(&mut self) {
        self.pending.retain(|_, p| p.at.elapsed() < PAIR);
        self.devices
            .retain(|_, d| d.last.elapsed() < IDLE && d.at.elapsed() < TTL);
        self.slots.retain(|s| {
            s.owner
                .as_ref()
                .is_none_or(|owner| self.devices.values().any(|d| &d.id == owner))
        });
        self.receipts
            .retain(|(id, _), _| self.devices.values().any(|d| &d.id == id));
        self.attempts
            .retain(|t| t.elapsed() < Duration::from_secs(60))
    }
}
#[derive(Default)]
pub struct Hub(Arc<Mutex<State>>);
impl Hub {
    pub fn new(tabs: &[Tab], selected: &[u64], prefs: &Prefs) -> Result<Self, String> {
        let mut s = State::default();
        for t in tabs.iter().filter(|t| selected.contains(&t.id)) {
            s.share(t, prefs)?
        }
        if s.slots.is_empty() {
            return Err("Paylaşmak için açık bir sohbet seç.".into());
        }
        Ok(Self(Arc::new(Mutex::new(s))))
    }
    /// Shares one more chat or takes one back. The devices stay, and so does the last
    /// of the chats: without any there is nothing to share.
    pub fn toggle(&self, t: &Tab, prefs: &Prefs) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        if s.slots.iter().any(|p| p.tab == t.id && p.owner.is_some()) {
            return Err("Önce paylaşılacak cihazları kontrol et.".into());
        }
        if s.slots.iter().any(|p| p.tab == t.id) {
            if s.shared().any(|id| id != t.id) {
                s.slots.retain(|p| p.tab != t.id)
            }
            return Ok(());
        }
        s.share(t, prefs)
    }
    fn widen(&self, tab: u64, owner: &str, devices: &[String]) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        s.expire();
        if s.audience() == devices
            && let Some(slot) = s
                .slots
                .iter_mut()
                .find(|p| p.tab == tab && p.owner.as_deref() == Some(owner))
        {
            slot.owner = None;
            Ok(())
        } else {
            Err("Cihazlar değişti. Listeyi yeniden kontrol et.".into())
        }
    }
    /// The chats that somebody can look at on another device now, by their tabs.
    pub fn watched(&self) -> Vec<u64> {
        let s = self.0.lock().unwrap();
        let slots = s.slots.iter().filter(|_| !s.devices.is_empty());
        slots.map(|p| p.tab).collect()
    }
    pub fn sync(&self, app: &App) {
        let mut s = self.0.lock().unwrap();
        s.slots.retain_mut(|slot| {
            let Some(t) = app.tabs.iter().find(|t| {
                t.ssh.is_none()
                    && t.id == slot.tab
                    && slot.dir == t.chat.cwd
                    && slot.connection == t.chat.connection
            }) else {
                return false;
            };
            slot.project = safe_text(&app.project_name(t));
            slot.sync(t, app.prefs.show_summary(t.chat.connection));
            slot.stands(app, t);
            true
        });
    }
    pub fn consume(&self, app: &mut App) {
        let mut s = self.0.lock().unwrap();
        s.expire();
        while let Some(q) = s.queue.pop_front() {
            let authorized = !s.closed && s.devices.values().any(|d| d.id == q.device);
            let Some(at) = s.slots.iter().position(|p| p.id == q.slot) else {
                continue;
            };
            let slot = &mut s.slots[at];
            slot.held = false;
            let Some(idx) = app
                .tabs
                .iter()
                .position(|t| t.ssh.is_none() && t.id == slot.tab)
            else {
                continue;
            };
            let tab = &mut app.tabs[idx];
            let mut ok = false;
            let mut created = None;
            if authorized
                && slot.visible_to(&q.device)
                && slot.revision == q.rev
                && tab.turn == slot.turn
                && slot.dir == tab.chat.cwd
                && slot.connection == tab.chat.connection
            {
                match q.act {
                    Act::Send(text)
                        if !slot.busy && !tab.busy && slot.writable() && tab.carry.is_none() =>
                    {
                        let draft = std::mem::take(&mut tab.draft);
                        let active = std::mem::replace(&mut app.active, idx);
                        let menu = app.menu.take();
                        let _ = app.dispatch(Command::Send(text.into()), None);
                        app.menu = menu;
                        app.active = active;
                        app.tabs[idx].draft = draft;
                        ok = app.tabs[idx].turn != slot.turn;
                    }
                    Act::Stop if tab.busy && !tab.cancelled => {
                        if let Some(w) = &tab.worker {
                            w.cancel();
                            tab.cancelled = true;
                            tab.pending.clear();
                            ok = true;
                        }
                    }
                    Act::Answer(key, yes) if tab.busy => {
                        if let Some(i) = tab.pending.iter().position(|p| {
                            p.key == key
                                && p.turn == tab.turn
                                && p.ask.permission()
                                && (!yes || safe_read(tab, p).is_some())
                        }) && let Some(w) = &tab.worker
                        {
                            let answer = if yes { Answer::Allow } else { Answer::Deny };
                            ok = w.answer(&tab.pending[i], answer);
                            if ok {
                                tab.pending.remove(i);
                            }
                        }
                    }
                    Act::New(id) if slot.writable() => {
                        if let Ok(chat) = huddlemux_core::chat::Chat::at(
                            slot.connection,
                            slot.dir.clone(),
                            tab.chat.model.clone(),
                        ) {
                            app.serial += 1;
                            let mut tab = Tab::new(app.serial, chat, "Yeni sohbet".into());
                            tab.chat.thinking = app.prefs.detail;
                            created = Some(Slot::new(
                                id,
                                &tab,
                                app.prefs.show_summary(tab.chat.connection),
                            ));
                            app.tabs.push(tab);
                            ok = true;
                        }
                    }
                    _ => {}
                }
            }
            slot.sync(
                &app.tabs[idx],
                app.prefs.show_summary(app.tabs[idx].chat.connection),
            );
            if let Some(mut slot) = created {
                slot.owner = Some(q.device.clone());
                s.slots.push(slot)
            }
            if let Some(receipt) = s.receipts.get_mut(&(q.device, q.op)) {
                receipt.result["state"] = json!(if ok { "accepted" } else { "conflict" });
            }
        }
    }
}

#[cfg(test)]
mod tests;
