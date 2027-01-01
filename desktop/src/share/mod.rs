//! One bounded, redacted projection per explicitly shared tab. Engine and
//! permission ownership never move to the browser or to a second Bus reader.
mod approve;
#[cfg(test)]
mod face;
mod facts;
mod http;
mod news;
pub mod panel;
#[cfg(any(test, feature = "visual-test"))]
mod samples;
mod view;
use crate::{
    app::{App, Tab},
    platform::Prefs,
    worker::{Command, Request},
};
use approve::Permit;
use huddlemux_core::{
    connection::Connection,
    remote::{Web, attachments::Upload, random_code, record},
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
        .flat_map(|token| {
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
                // The line goes on or ends as it did. A list and a code block need that.
                ["[gizli]", &token[word.len()..]]
            } else {
                [token, ""]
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
    /// Answers every request of an assistant, once for each.
    pub approve: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Right {
    Write,
    Cancel,
    Decide,
    Approve,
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
            Right::Approve => &mut self.approve,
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
    /// When it last listened for what happens while its page is not in view.
    news: Option<Instant>,
}
impl Device {
    /// How long it still stays in without somebody touching its page. One that answers
    /// requests, or listens for news just now, is of no use when it is gone before they come.
    fn left(&self) -> Duration {
        let whole = TTL.saturating_sub(self.at.elapsed());
        if self.rights.approve {
            return whole;
        }
        let last = self.news.map_or(self.last, |news| news.max(self.last));
        whole.min(IDLE.saturating_sub(last.elapsed()))
    }
    fn over(&self) -> bool {
        self.left().is_zero()
    }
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
    pictures: usize,
    summary: String,
    error: &'static str,
    /// What the answer used, once that is known.
    spend: Value,
}
impl Entry {
    fn encode(&self) -> Value {
        let mut entry = json!({"user":self.user,"text":self.text,"summary":self.summary,"error":self.error,"spend":self.spend});
        if self.user && self.pictures > 0 {
            entry["pictures"] = json!(self.pictures);
        }
        entry
    }
}
struct Slot {
    id: String,
    owner: Option<String>,
    tab: u64,
    dir: PathBuf,
    connection: Connection,
    session: Option<String>,
    /// The computer on which the assistant works.
    computer: String,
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
            session: t.chat.id.clone(),
            computer: record::computer(),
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
        let permission = first.is_some_and(|r| r.ask.permission());
        let wanted = first.map(|r| r.key);
        let permitted = self.permit.as_ref().map(|p| p.key);
        let old = self.permit.as_ref().is_some_and(Permit::old);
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
            || self.session != t.chat.id
            || self.busy != busy
            || self.model != model
            || self.waiting != waiting
            || permitted != wanted
            || old
            || reset
        {
            self.revision += 1;
            if self.turn != t.turn || permitted != wanted || old {
                self.permit = first.and_then(|r| Permit::new(t, r, &self.computer))
            }
            self.turn = t.turn;
            self.session.clone_from(&t.chat.id);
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
        let stage = if permission {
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
                    pictures: d.pictures.len().max(d.unseen),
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
    fn page(&self, rights: Rights, device: &str, before: usize) -> Value {
        let end = before.min(self.lines.len());
        let start = end.saturating_sub(24);
        let permit = self.permit.as_ref().map(|p| p.page(rights, device));
        json!({"id":self.id,"project":self.project,"title":self.title,"provider":self.connection.label(),"model":self.model,
            "messages":self.lines[start..end].iter().map(Entry::encode).collect::<Vec<_>>(),"before":start,"limited":self.size>self.lines.len(),
            "event":self.number,"rev":self.revision,"turn":self.turn,"busy":self.busy,"stage":self.stage,"waiting":self.waiting,
            "write":rights.write&&self.writable(),"cancel":rights.cancel&&!self.there,"permit":permit,"facts":self.facts})
    }
}
enum Act {
    Send(String, Option<Upload>),
    Stop,
    Answer(u64, bool),
    Approve(approve::Given),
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
    request: Option<[u8; 32]>,
    result: Value,
    at: Instant,
}
/// So many orders are remembered at once.
const RECEIPTS: usize = 256;
#[derive(Default)]
struct State {
    #[cfg(test)]
    uploads: Option<Arc<tempfile::TempDir>>,
    closed: bool,
    deadline: Option<Instant>,
    slots: Vec<Slot>,
    pending: HashMap<String, Pending>,
    devices: HashMap<String, Device>,
    attempts: VecDeque<Instant>,
    queue: VecDeque<Intent>,
    receipts: HashMap<(String, String), Receipt>,
    /// What was answered from other devices, the newest last.
    told: VecDeque<approve::Told>,
    news: news::News,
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
        self.devices.retain(|_, d| !d.over());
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
        s.follow(app)
    }
    pub fn consume(&self, app: &mut App) -> iced::Task<crate::app::Msg> {
        let mut tasks = Vec::new();
        // Uncommitted files are removed after releasing the hub lock.
        let mut discarded = Vec::new();
        let mut s = self.0.lock().unwrap();
        s.expire();
        while let Some(mut q) = s.queue.pop_front() {
            let photo = match &mut q.act {
                Act::Send(_, upload) if upload.is_some() => {
                    discarded.push(upload.take().unwrap());
                    discarded.last()
                }
                _ => None,
            };
            let expired = s.deadline.is_some_and(|end| end <= Instant::now());
            let mut devices = s.devices.values();
            let device = devices.find(|d| !s.closed && d.id == q.device);
            let device = device.map(|d| (d.rights, d.kind));
            let authorized = device.is_some_and(|(rights, _)| approve::may(rights, &q.act));
            let mut told = None;
            // Leaving the queue is final even if the shared tab disappeared.
            // No other request sees this provisional result while we hold the lock.
            let receipt_key = (q.device.clone(), q.op);
            if let Some(receipt) = s.receipts.get_mut(&receipt_key) {
                receipt.result["state"] = json!("conflict");
            }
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
                && !expired
                && slot.visible_to(&q.device)
                && slot.revision == q.rev
                && tab.turn == slot.turn
                && slot.dir == tab.chat.cwd
                && slot.connection == tab.chat.connection
            {
                match q.act {
                    Act::Send(text, _)
                        if !slot.busy
                            && !tab.busy
                            && slot.writable()
                            && slot.session == tab.chat.id
                            && tab.carry.is_none()
                            && !tab.runs_there()
                            && tab.chat.model.as_ref().unwrap_or(&tab.state.model)
                                == &slot.model =>
                    {
                        let pictures = photo
                            .into_iter()
                            .flat_map(Upload::pictures)
                            .cloned()
                            .map(crate::pictures::Shot::from_upload)
                            .collect();
                        let message = crate::worker::Message { text, pictures };
                        let draft = std::mem::take(&mut tab.draft);
                        let active = std::mem::replace(&mut app.active, idx);
                        let menu = app.menu.take();
                        // Run the automatic checkpoint for this tab without
                        // moving the desktop user's keyboard or scroll position.
                        let behind = std::mem::replace(&mut app.behind, true);
                        let sent = app.dispatch(Command::Send(message), None);
                        app.behind = behind;
                        app.menu = menu;
                        app.active = active;
                        app.tabs[idx].draft = draft;
                        ok = app.tabs[idx].turn != slot.turn && app.tabs[idx].busy;
                        if ok {
                            tasks.push(sent);
                        }
                        if ok && photo.is_some() {
                            discarded.pop().unwrap().commit();
                            tasks.push(app.tabs[idx].read_pictures());
                        }
                    }
                    Act::Stop if tab.busy && !tab.cancelled => {
                        if let Some(w) = &tab.worker {
                            w.cancel();
                            tab.cancelled = true;
                            tab.pending.clear();
                            ok = true;
                        }
                    }
                    Act::Answer(key, yes) if tab.busy => ok = approve::decide(tab, key, yes),
                    Act::Approve(given) if tab.busy => {
                        let from = (q.device.as_str(), device.map_or("", |d| d.1));
                        let done = approve::carry(app, idx, slot.permit.as_ref(), given, from);
                        if let Some((task, line)) = done {
                            tasks.push(task);
                            told = Some(line);
                            ok = true
                        }
                    }
                    Act::New(id) if slot.writable() => {
                        if let Ok(chat) = huddlemux_core::chat::Chat::at(
                            slot.connection,
                            slot.dir.clone(),
                            tab.chat.model.clone(),
                        ) {
                            app.serial += 1;
                            let account = tab.chat.account;
                            let mut tab = Tab::new(app.serial, chat, "Yeni sohbet".into());
                            tab.chat.thinking = app.prefs.detail;
                            tab.chat.account = account;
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
            if ok && let Some(receipt) = s.receipts.get_mut(&receipt_key) {
                receipt.result["state"] = json!("accepted");
            }
            if let Some(line) = told {
                s.tell(line)
            }
        }
        iced::Task::batch(tasks)
    }
}

#[cfg(test)]
mod tests;
