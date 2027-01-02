use super::{
    BAD, EXPIRED, Reply, Request, Session, Transport,
    attachments::Upload,
    bridge::{
        ledger::Books,
        line::{self, Refused},
        story::Kept,
    },
    metrics::Metrics,
};
use crate::{
    agents::{Agent, Roster},
    allowance::Card,
    archive::{
        Archive,
        deeds::log_of,
        fold,
        story::{Entry, Story, story},
    },
    between::{Beside, Between, LOOK, Limits},
    catalog::Catalog,
    chat::{Chat, Message},
    engine::Engine,
    hud::Hud,
    index::{Filter, Index, Report, Session as Listed},
    indicators::Context,
    marks::Marks,
    model::{clean, safe},
    stream::{Answer, Ask, Event, Settings, Sink},
    system, time,
};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
mod permits;
mod phone;
pub(super) use phone::Shot;

const STALE: &str = "Sohbet bu sırada değişti. Son mesajlara bakıp yeniden dene.";
const GONE: &str = "Sohbet bulunamadı. Listeyi yenile.";
const DENIED: &str = " Yeni araç izni reddedildi. Gerekiyorsa sohbeti bilgisayarında sürdür.";
const WATCH: &str =
    "Bu paylaşım yalnızca izlemek için. Yazmak istersen bilgisayarında yazmaya açık başlat.";
const LIMIT: usize = 1024 * 1024;
pub(super) struct Board {
    scope: Filter,
    /// Public namespace for notification links. Chat numbers restart at one.
    notice_scope: String,
    /// Chats over an API key are neither shown nor counted.
    keyless: bool,
    write: bool,
    /// The pages may answer what an assistant asks.
    approve: bool,
    /// What they answered, for the terminal of the share.
    pub told: Arc<Mutex<Vec<String>>>,
    index: Mutex<Index>,
    /// The models, read when a page asks for them first.
    catalog: Mutex<Option<Arc<Catalog>>>,
    books: Books,
    /// When the assistants were asked last what is left of their quotas.
    asked: Mutex<HashMap<crate::allowance::Owner, Instant>>,
    transport: Transport,
    state: Mutex<State>,
    /// Whose picture is read and sent now.
    pub turns: super::shots::Turns,
    pub stop: Arc<AtomicBool>,
}
#[derive(Default)]
struct State {
    ids: HashMap<Id, u64>,
    /// The last key that a chat was given.
    last: u64,
    slots: HashMap<u64, Slot>,
    recent: VecDeque<u64>,
}
struct Slot {
    chat: Chat,
    /// Its name in the list. Empty for one that began here.
    title: String,
    revision: u64,
    worker: Option<(line::Sender<Job>, thread::JoinHandle<()>)>,
    turn: Option<Arc<Turn>>,
    /// What an ACP assistant offers to choose from. It says so when it was started.
    settings: Settings,
}
impl Slot {
    fn new(chat: Chat) -> Self {
        Self {
            chat,
            title: String::new(),
            revision: 0,
            worker: None,
            turn: None,
            settings: Settings::default(),
        }
    }
    fn works(&self) -> bool {
        self.turn.as_ref().is_some_and(|t| t.running())
    }
    /// Takes over what the turn has told of the chat: its name, its model and its choices.
    fn settle(&mut self) {
        let Some(mut p) = self.turn.as_ref().and_then(|t| t.output.lock().ok()) else {
            return;
        };
        if let Some(settings) = p.settings.take() {
            self.settings = settings
        }
        if let Some(chat) = p.chat.take() {
            let source = self.chat.source.take();
            self.chat = chat;
            self.chat.source = self.chat.source.take().or(source)
        }
        if self.chat.id.is_none() {
            self.chat.id.clone_from(&p.session)
        }
    }
}
/// What is asked of an assistant.
enum Task {
    Send(String, Option<Upload>),
    /// The history that only an ACP assistant has. It tells its models as well.
    Load,
    /// Another model or effort of an ACP assistant.
    Configure(String, String),
}
struct Job {
    turn: Arc<Turn>,
    task: Task,
    /// The model and the effort, if others were picked.
    picked: Option<(Option<String>, Option<String>)>,
    capacity: Option<u64>,
    window: Option<u64>,
}
impl Drop for Job {
    fn drop(&mut self) {
        if let Ok(mut p) = self.turn.output.lock()
            && !p.done
        {
            p.done = true;
            p.notice = "Yanıt yarıda kaldı. Yeniden göndermeden önce son mesajlara bak.".into();
        }
    }
}
struct Turn {
    cancel: AtomicBool,
    output: Mutex<Progress>,
    /// When it began, and what was asked. None when a history is loaded.
    at: i64,
    since: Instant,
    question: Option<String>,
    /// Enough to show an attachment badge before the provider writes its log.
    pictures: usize,
    /// The name of the chat, for whoever is asked.
    title: String,
    /// A page has begun it and may answer what its assistant asks.
    asks: bool,
}
#[derive(Default)]
struct Progress {
    /// How it stands, for a page that shows it.
    metrics: Metrics,
    steps: Kept,
    agents: Vec<Agent>,
    settings: Option<Settings>,
    /// The chat as the assistant has it now, and the name that it got.
    chat: Option<Chat>,
    session: Option<String>,
    /// The assistant has named this turn, even if its answer stops later.
    accepted: bool,
    text: String,
    replay: VecDeque<Message>,
    bytes: usize,
    notice: String,
    done: bool,
    /// The answer is there, and something that it left running still works.
    beside: bool,
    /// The assistant speaks once more: of its sub-agents or of a workflow, not of a server.
    later: bool,
    denied: bool,
    failed: bool,
    /// What waits for an answer from a page, the oldest first.
    permits: Vec<permits::Waiting>,
}
impl Progress {
    /// The words of a program can hold a key, and the phone shows them somewhere else.
    fn fails(&mut self, why: &str) {
        self.failed = true;
        self.notice = crate::subscription::shown(why, 480)
    }
}
impl Turn {
    fn running(&self) -> bool {
        !self.output.lock().expect("turn").done
    }
    /// The answer is there. What it has left running goes on.
    fn ends(&self, engine: &Engine, hud: &Hud) {
        let mut p = self.output.lock().expect("output");
        p.done = true;
        p.beside = engine.works(&hud.progress.agents);
        p.later = engine.unfinished(&hud.progress.agents)
    }
    /// Its assistant can go without ending anything.
    fn over(&self) -> bool {
        self.output.lock().is_ok_and(|p| p.done && !p.beside)
    }
    fn read(&self, offset: usize, reply: &mut Reply) -> Result<(), String> {
        let p = self.output.lock().map_err(|_| STALE)?;
        reply.delta = p.text.get(offset..).ok_or(STALE)?.into();
        reply.offset = p.text.len();
        reply.active = !p.done;
        reply.notice = p.notice.clone();
        if p.denied {
            reply.notice.push_str(DENIED)
        }
        if p.done {
            reply.messages = p.replay.iter().cloned().collect()
        }
        Ok(())
    }
}
type Id = (crate::connection::Connection, PathBuf, String);
impl State {
    fn key(&mut self, id: Id) -> u64 {
        let next = self.last + 1;
        let key = *self.ids.entry(id).or_insert(next);
        self.last = self.last.max(key);
        key
    }
    /// A chat that began here has a name of its own now, by which the list finds it.
    fn settle(&mut self) {
        for (key, slot) in &mut self.slots {
            slot.settle();
            if let Some(id) = &slot.chat.id {
                let id = (slot.chat.connection, slot.chat.cwd.clone(), id.clone());
                self.ids.entry(id).or_insert(*key);
            }
        }
    }
}
/// A page of a log: it ends at `end`, and the last `skip` of it were sent before.
struct Place {
    file: PathBuf,
    chat: Chat,
    end: u64,
    skip: usize,
}
impl Place {
    /// What the next question names after `count` of this page were sent. `rest` of it are
    /// left, and `older` is the end of the page before.
    fn before(&self, rest: usize, count: usize, older: Option<u64>) -> String {
        match older {
            _ if rest > 0 => format!("{}.{}", self.end, self.skip + count),
            Some(next) => format!("{next}.0"),
            None => String::new(),
        }
    }
}
/// The name of a chat in a list.
pub(super) fn label(report: &Report<'_>, s: &Listed<'_>, chat: &Chat) -> String {
    if chat.remote.is_some() && s.log.title.is_empty() {
        return format!("Oturum {}", report.short_id(&s.log.id));
    }
    clean(s.label).chars().take(180).collect()
}
impl Board {
    pub(super) fn writable(&self) -> bool {
        self.write
    }

    pub fn new(
        project: PathBuf,
        all: bool,
        write: bool,
        transport: Transport,
    ) -> Result<Self, String> {
        if !project.is_absolute() || !project.is_dir() {
            return Err("Paylaşmadan önce bir proje seç.".into());
        }
        let dir = project.canonicalize().map_err(|e| e.to_string())?;
        Ok(Self {
            notice_scope: super::random_code()?,
            scope: Filter {
                dir,
                all,
                ..Default::default()
            },
            keyless: false,
            write,
            approve: false,
            told: Arc::default(),
            index: Mutex::new(Index::new()?),
            catalog: Mutex::default(),
            books: Books::default(),
            asked: Mutex::default(),
            transport,
            state: Mutex::default(),
            turns: Default::default(),
            stop: Arc::default(),
        })
    }
    /// For whoever may use only the programs of this computer, not its keys.
    pub fn keyless(mut self) -> Self {
        self.keyless = true;
        self
    }
    /// For a window that may have a chat open in which nothing was said yet. It has to find it
    /// again after a lost connection, and shows no others.
    pub fn with_silent(mut self) -> Self {
        self.scope.silent = true;
        self
    }
    /// A chat that a test has made.
    #[cfg(test)]
    pub fn holds(&self, key: u64, chat: Chat) {
        let mut state = self.state.lock().unwrap();
        state.slots.insert(key, Slot::new(chat));
    }
    pub fn close(&self) {
        self.stop.store(true, Ordering::Release);
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let workers = state
            .slots
            .values_mut()
            .filter_map(|slot| slot.worker.take().map(|(_, handle)| handle))
            .collect::<Vec<_>>();
        drop(state);
        let deadline = Instant::now() + Duration::from_secs(5);
        for handle in workers {
            while !handle.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20))
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
    fn list(&self, q: &str, reply: &mut Reply) -> Result<(), String> {
        let mut index = self.index.lock().map_err(|_| GONE)?;
        index.preview();
        self.fill(&index, q, reply)
    }
    pub(super) fn fill(&self, index: &Index, q: &str, reply: &mut Reply) -> Result<(), String> {
        let report = index.snapshot(&self.scope, 0, time::now());
        // A search in the messages finds chats that are older than all in the list.
        let same = |s: &Listed<'_>| !q.is_empty() && s.log.id == q;
        let q = fold(q);
        let marks = Marks::read();
        self.state.lock().map_err(|_| GONE)?.settle();
        let mut shown = 0;
        for s in &report.sessions {
            let Ok(chat) = Chat::snapshot(s) else {
                continue;
            };
            if !self.allowed(&chat) {
                continue;
            }
            let project = clean(&chat.cwd.to_string_lossy());
            let connection = chat.connection.label().to_owned();
            let title = label(&report, s, &chat);
            let fits = || fold(&format!("{title} {project} {connection}")).contains(&q);
            if !q.is_empty() && !same(s) && !fits() {
                continue;
            }
            let mark = marks.at(chat.connection, chat.id.as_deref(), s.last);
            // A pinned one is shown however old it is.
            if shown >= 200 {
                reply.notice = "En güncel 200 sonuç gösteriliyor. Aramayla daralt.".into();
                if !mark.pin {
                    continue;
                }
            }
            let silent = s.silent();
            shown += usize::from(!silent);
            let mut state = self.state.lock().map_err(|_| GONE)?;
            let id = (chat.connection, chat.cwd.clone(), s.log.id.clone());
            let key = state.key(id);
            reply.sessions.push(Session {
                key,
                title: title.clone(),
                connection,
                project,
                model: chat.model.clone().unwrap_or_default(),
                acp: chat.remote.is_some(),
                at: (s.last > 0).then_some(s.last),
                busy: state.slots.get(&key).is_some_and(Slot::works),
                pin: mark.pin,
                away: mark.away > 0,
                silent,
            });
            let slot = state.slots.entry(key);
            let slot = slot
                .and_modify(|slot| {
                    // The list does not know the effort that was picked.
                    let effort = slot.chat.effort.take();
                    slot.chat = chat.clone();
                    slot.chat.effort = effort
                })
                .or_insert_with(|| Slot::new(chat));
            slot.title = title
        }
        Ok(())
    }
    pub(super) fn snapshot(&self, key: u64) -> Option<Chat> {
        let chat = self.state.lock().ok()?.slots.get(&key)?.chat.clone();
        self.allowed(&chat).then_some(chat)
    }
    /// Lightweight `len:mtime` stamp of the transcript file on disk, without reading its body.
    pub(super) fn stamp(&self, key: u64) -> Option<String> {
        let chat = self.snapshot(key)?;
        let begun = || {
            if chat.connection
                == crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity)
                && let Some(id) = chat.remote.as_deref()
            {
                return crate::chat::antigravity_transcript(id);
            }
            log_of(&chat).filter(|_| chat.remote.is_none())
        };
        let file = chat.source.clone().or_else(begun)?;
        let file = crate::storage::ready(&file).ok()?;
        let meta = std::fs::metadata(&file).ok()?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        // The other computer keeps its page while the file is the same, but an older program may
        // have read it otherwise: without aborts of Codex, with notes of Claude Code as words of
        // the user, and with long messages of Antigravity cut.
        let version = if chat.connection.api() { "" } else { "c3:" };
        Some(format!("{version}{}:{mtime}", meta.len()))
    }
    fn allowed(&self, chat: &Chat) -> bool {
        !(self.keyless && chat.connection.api())
            && chat
                .cwd
                .canonicalize()
                .is_ok_and(|dir| self.scope.all || dir == self.scope.dir)
            && chat
                .source
                .as_ref()
                .is_none_or(|path| crate::storage::there(path) && !path.is_symlink())
    }
    fn read(&self, key: u64, before: &str, reply: &mut Reply) -> Result<(), String> {
        let Some(page) = self.page(key, before, reply)? else {
            return Ok(());
        };
        let (end, skip) = (page.end, page.skip);
        let found = Archive::page(&page.file, &page.chat, "", Some(end));
        let (mut messages, older) = found.map_err(|_| GONE)?;
        messages.truncate(messages.len().checked_sub(skip).ok_or(STALE)?);
        let mut size = 0;
        let count = messages
            .iter()
            .rev()
            .take(100)
            .take_while(|m| {
                size += m.text.len();
                size <= 256 * 1024
            })
            .count();
        reply.older = page.before(messages.len() - count, count, older);
        reply.messages = messages.split_off(messages.len() - count);
        Ok(())
    }
    /// The same with what was done between the messages. `take` gets the entries from the
    /// last one back until it has enough.
    pub(super) fn story(
        &self,
        key: u64,
        before: &str,
        take: &mut dyn FnMut(&Entry) -> bool,
    ) -> Result<Reply, String> {
        let mut reply = Reply {
            writable: self.write,
            ..Default::default()
        };
        let Some(page) = self.page(key, before, &mut reply)? else {
            return Ok(reply);
        };
        let found = story(&page.file, &page.chat, Some(page.end));
        let Story { mut entries, older } = found.map_err(|_| GONE)?;
        entries.truncate(entries.len().checked_sub(page.skip).ok_or(STALE)?);
        let count = entries.iter().rev().take_while(|e| take(e)).count();
        reply.older = page.before(entries.len() - count, count, older);
        Ok(reply)
    }
    /// Where a page stands. None for a chat whose history is not on this computer.
    fn page(&self, key: u64, before: &str, reply: &mut Reply) -> Result<Option<Place>, String> {
        let chat = {
            let state = self.state.lock().map_err(|_| GONE)?;
            let s = state.slots.get(&key).ok_or(GONE)?;
            reply.revision = s.revision;
            reply.active = s.works();
            s.chat.clone()
        };
        if !self.allowed(&chat) {
            return Err(GONE.into());
        }
        // One that began here is not in the list yet.
        let begun = || {
            if chat.connection
                == crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity)
                && let Some(id) = chat.remote.as_deref()
            {
                return crate::chat::antigravity_transcript(id);
            }
            log_of(&chat).filter(|_| chat.remote.is_none())
        };
        let Some(file) = chat.source.clone().or_else(begun) else {
            if chat.connection.profile().is_none() || chat.id.is_none() {
                return Ok(None);
            }
            reply.notice = if self.write {
                "Geçmiş asistanda duruyor. Görmek için yükle."
            } else {
                "Geçmiş asistanda duruyor. Görmek için paylaşımı bilgisayarında yazmaya açık başlat."
            }
            .into();
            return Ok(None);
        };
        // From the archive of old chats, if it is there.
        let file = crate::storage::ready(&file).map_err(|_| GONE)?;
        let (end, skip) = if before.is_empty() {
            (file.metadata().map_err(|_| GONE)?.len(), 0usize)
        } else {
            let (offset, n) = before.split_once('.').ok_or(BAD)?;
            (
                offset.parse().map_err(|_| BAD)?,
                n.parse().map_err(|_| BAD)?,
            )
        };
        Ok(Some(Place {
            file,
            chat,
            end,
            skip,
        }))
    }
    fn launch(
        &self,
        key: u64,
        rev: u64,
        task: Task,
        picked: Option<(Option<String>, Option<String>)>,
        // Another client than the page of this program cannot show a request.
        page: bool,
        reply: &mut Reply,
    ) -> Result<(), String> {
        if !self.write {
            return Err(WATCH.into());
        }
        let (question, pictures) = match &task {
            Task::Send(s, upload) => (
                Some(s.clone()),
                upload.as_ref().map_or(0, |u| u.pictures().len()),
            ),
            _ => (None, 0),
        };
        if question
            .as_ref()
            .is_some_and(|s| s.trim().is_empty() || s.len() > 96 * 1024 || s.contains('\0'))
        {
            return Err("Mesaj boş ya da çok uzun. En çok 96 KiB gönderilebilir.".into());
        }
        let catalog = self.catalog()?;
        let mut state = self.state.lock().map_err(|_| GONE)?;
        if state.slots.values().filter(|s| s.works()).count() >= 6 {
            return Err("Aynı anda altı sohbet çalışabilir. Biri bitince yeniden dene.".into());
        }
        let slot = state.slots.get_mut(&key).ok_or(GONE)?;
        if slot.revision != rev || slot.works() {
            return Err(STALE.into());
        }
        slot.settle();
        if !self.allowed(&slot.chat) || self.stop.load(Ordering::Acquire) {
            return Err(GONE.into());
        }
        if !matches!(task, Task::Send(..)) && slot.chat.connection.profile().is_none() {
            return Err(BAD.into());
        }
        if let Some((model, effort)) = picked.clone() {
            slot.chat.select(model, effort)?
        }
        let first = || question.as_deref().and_then(|text| text.lines().next());
        let title = match slot.title.as_str() {
            "" => clean(first().unwrap_or_default())
                .chars()
                .take(80)
                .collect(),
            title => title.to_owned(),
        };
        let turn = Arc::new(Turn {
            cancel: AtomicBool::new(false),
            output: Mutex::default(),
            at: time::now(),
            since: Instant::now(),
            question,
            pictures,
            title,
            asks: self.approve && page,
        });
        let window = crate::context_size::kept_for(&catalog, &slot.chat);
        slot.chat.requested_window = window;
        let capacity = catalog.current(&slot.chat).window;
        let job = Job {
            turn: turn.clone(),
            task,
            picked,
            capacity,
            window,
        };
        // Reopen for explicit replay on the same worker, after releasing the previous guard.
        let spawn = if let Some((sender, _)) = &slot.worker {
            match sender.hand(job) {
                Ok(()) => None,
                Err(Refused::Full) => return Err(STALE.into()),
                Err(Refused::Shut(returned)) => Some(returned),
            }
        } else {
            Some(job)
        };
        if let Some(job) = spawn {
            let (tx, rx) = line::line();
            let chat = slot.chat.clone();
            let transport = self.transport;
            let stop = self.stop.clone();
            let base = system::own()?;
            let handle = thread::Builder::new()
                .name("huddlemux-remote".into())
                .spawn(move || worker(chat, base, job, rx, stop, || assistant(transport)))
                .map_err(|e| e.to_string())?;
            slot.worker = Some((tx, handle));
        }
        slot.turn = Some(turn);
        slot.revision += 1;
        reply.revision = slot.revision;
        reply.active = true;
        state.recent.retain(|k| *k != key);
        state.recent.push_back(key);
        if state.recent.len() > 16
            && let Some(i) = state
                .recent
                .iter()
                .position(|k| state.slots[k].turn.as_ref().is_some_and(|t| t.over()))
            && let Some(k) = state.recent.remove(i)
            && let Some(s) = state.slots.get_mut(&k)
        {
            s.settle();
            s.turn = None;
            s.worker = None;
        }
        Ok(())
    }
    pub fn run(&self, request: Request) -> Result<Reply, String> {
        if self.stop.load(Ordering::Acquire) {
            return Err(EXPIRED.into());
        }
        let mut reply = Reply {
            writable: self.write,
            ..Default::default()
        };
        match request {
            Request::List(q) => self.list(&q, &mut reply)?,
            Request::Read(k, b) => self.read(k, &b, &mut reply)?,
            Request::Send(k, r, s) => {
                self.launch(k, r, Task::Send(s, None), None, false, &mut reply)?
            }
            Request::Load(k, r) => self.launch(k, r, Task::Load, None, false, &mut reply)?,
            Request::Cancel(k, r) | Request::Poll(k, r, _) => {
                let state = self.state.lock().map_err(|_| GONE)?;
                let slot = state
                    .slots
                    .get(&k)
                    .filter(|s| s.revision == r)
                    .ok_or(STALE)?;
                let turn = slot.turn.as_ref().ok_or(STALE)?;
                reply.revision = r;
                if let Request::Poll(_, _, offset) = request {
                    turn.read(offset, &mut reply)?
                } else {
                    turn.cancel.store(true, Ordering::Release);
                    reply.active = turn.running()
                }
            }
        }
        Ok(reply)
    }
}
struct RemoteSink<'a> {
    turn: &'a Turn,
    /// The folder of the chat.
    dir: PathBuf,
    stop: &'a AtomicBool,
    hud: Hud,
}
impl RemoteSink<'_> {
    /// Codex records local image paths as soon as it accepts a turn. Keep those
    /// files even if the answer fails. Release unsent files before going idle.
    fn finish_upload(&self, task: &mut Task, completed: bool) {
        if let Task::Send(_, upload) = task
            && let Some(upload) = upload.take()
            && ((completed && !self.cancelled())
                || self.turn.output.lock().expect("output").accepted)
        {
            upload.commit()
        }
    }
}
impl Sink for RemoteSink<'_> {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Acquire) || self.turn.cancel.load(Ordering::Acquire)
    }
    fn session(&mut self, chat: &Chat) {
        let mut chat = chat.clone();
        chat.restrain();
        self.turn.output.lock().expect("output").chat = Some(chat)
    }
    fn refresh(&mut self) {
        // The thoughts go only as the short summary in the numbers.
        let mut p = self.turn.output.lock().expect("output");
        p.metrics.refresh(&self.hud)
    }
    fn waits(&mut self, on: bool) {
        self.turn.output.lock().expect("output").notice =
            if on { crate::takeover::WAITS } else { "" }.into()
    }
    fn push(&mut self, s: &str) {
        let mut p = self.turn.output.lock().expect("output");
        if p.text.len() + s.len() > LIMIT {
            self.turn.cancel.store(true, Ordering::Release);
            p.notice = "Yanıt 1 MiB sınırında durdu. Sürdürmek için yeni bir mesaj yaz.".into()
        } else {
            p.text.push_str(&safe(s));
            let length = p.text.len();
            p.steps.said(length)
        }
    }
    fn event(&mut self, e: Event) {
        let mut p = self.turn.output.lock().expect("output");
        match e {
            Event::History(u, t) => {
                if t.len() > LIMIT {
                    return;
                }
                let t = safe(&t);
                p.bytes += t.len();
                // ACP replays carry no message time.
                p.replay.push_back(Message {
                    user: u,
                    text: t,
                    ..Default::default()
                });
                while p.bytes > LIMIT || p.replay.len() > 300 {
                    if let Some(old) = p.replay.pop_front() {
                        p.bytes = p.bytes.saturating_sub(old.text.len())
                    } else {
                        break;
                    }
                }
            }
            Event::Notice(s) | Event::Stop(s) => p.notice = clean(&s).chars().take(300).collect(),
            Event::Agents(rows) => p.agents = rows,
            Event::Limits(cards) => p.metrics.limits = Some(cards),
            Event::Options(settings, _) => p.settings = Some(*settings),
            Event::Session(id) => p.session = Some(id),
            Event::Mark(Some(_)) => p.accepted = true,
            Event::Plan(rows) => p.steps.plan(&phone::plan(&rows)),
            Event::Remark(text) => p.steps.remark(&text),
            Event::Tool(tool) => p.steps.step(&phone::shown(&tool)),
            _ => {}
        }
    }
    fn questions(&self) -> bool {
        self.turn.asks
    }
    fn room(&self) -> usize {
        self.space()
    }
    /// Its end is told by `decision`.
    fn patience(&self) -> Option<Duration> {
        None
    }
    fn request(&mut self, key: u64, ask: &Ask) -> Option<Answer> {
        self.asks(key, ask)
    }
    fn decision(&mut self) -> Option<(u64, Answer)> {
        self.answered()
    }
    fn withdraw(&mut self, key: u64) {
        self.taken_back(key)
    }
    fn ask(&mut self, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        self.asks_and_waits(ask, alive)
    }
}
/// What the assistant of a chat keeps from one message to the next.
struct Last {
    model: String,
    context: Context,
    limits: Vec<Card>,
    crew: Roster,
}
impl Last {
    fn of(hud: &Hud) -> Self {
        Self {
            model: hud.model.clone(),
            context: hud.snapshot(),
            limits: hud.limits.clone(),
            crew: hud.progress.agents.clone(),
        }
    }
    fn give(mut self, hud: &mut Hud) {
        hud.limits = self.limits;
        if crate::catalog::means(&hud.model, &self.model) {
            hud.model = self.model;
            (hud.context, hud.capacity) = (self.context.used, self.context.capacity);
            (hud.estimated, hud.measured) = (self.context.estimated, self.context.at)
        }
        // Those that still work go on beside the next answer.
        self.crew.move_on();
        hud.progress.agents = self.crew
    }
}
/// Waits for the next message as long as the assistant may stay. What the last answer left
/// running would end with the assistant, so that goes on for as long as it takes.
fn between(
    rx: &line::Receiver<Job>,
    engine: &mut Engine,
    sink: &mut RemoteSink<'_>,
) -> Option<Job> {
    let mut rest = Between::new(REST);
    loop {
        if let Some(next) = rx.within(LOOK) {
            return next;
        }
        if sink.stop.load(Ordering::Acquire) {
            return None;
        }
        let works = engine.works(&sink.hud.progress.agents);
        if works && sink.turn.cancel.load(Ordering::Acquire) {
            rest.stop(engine, &mut sink.hud);
            sink.agents()
        }
        engine.hand_over(sink.hud.progress.agents.running());
        if rest.look(engine, &mut sink.hud) {
            sink.agents()
        }
        if let Ok(mut p) = sink.turn.output.lock() {
            p.beside = rest.beside != Beside::Nothing;
            p.later = rest.later()
        }
        if rest.over() {
            return None;
        }
    }
}
/// How long the assistant of a chat stays when nothing works for it any more.
const REST: Limits = Limits::resting(45).deaf();

fn assistant(transport: Transport) -> Engine {
    let mut engine = Engine::default();
    engine.transport = transport;
    engine.heeds = true;
    engine
}
fn worker(
    mut chat: Chat,
    base: PathBuf,
    job: Job,
    rx: line::Receiver<Job>,
    stop: Arc<AtomicBool>,
    create: impl Fn() -> Engine,
) {
    let mut next = Some(job);
    while let Some(job) = next {
        serve(&mut chat, &base, job, &rx, &stop, &create);
        // Its assistant has ended by now, which takes a while.
        next = rx.last()
    }
}
/// The messages for one assistant, from the first one until it has rested for a while.
fn serve(
    chat: &mut Chat,
    base: &Path,
    mut job: Job,
    rx: &line::Receiver<Job>,
    stop: &AtomicBool,
    create: &impl Fn() -> Engine,
) {
    let mut engine = create();
    let mut last: Option<Last> = None;
    loop {
        let restored = chat.clone().restore().and_then(|mut restored| {
            if let Some((model, effort)) = job.picked.take() {
                restored.select(model, effort)?
            }
            restored.restrain();
            Ok(restored)
        });
        let mut hud = Hud::new(restored.as_ref().unwrap_or(chat), &Default::default());
        if let Some(last) = last.take() {
            last.give(&mut hud)
        }
        hud.capacity = hud.capacity.or(job.capacity);
        let mut sink = RemoteSink {
            turn: &job.turn,
            dir: chat.cwd.clone(),
            stop,
            hud,
        };
        sink.agents();
        let res = restored.and_then(|restored| {
            *chat = restored;
            chat.requested_window = job.window;
            chat.persona = Some(crate::persona::unwatched().into());
            if sink.cancelled() {
                return Err(EXPIRED.into());
            }
            match &job.task {
                Task::Send(text, Some(upload)) => {
                    engine.send_with(chat, base, text, upload.pictures(), &mut sink)
                }
                Task::Send(text, None) => engine.send(chat, base, text, &mut sink),
                Task::Configure(kind, value) => {
                    if engine.local.is_none() {
                        engine.open(chat, false, &mut sink)?
                    }
                    engine.configure(chat, kind, value, &mut sink)
                }
                Task::Load => {
                    engine.renew(create());
                    engine.open(chat, true, &mut sink)
                }
            }
        });
        sink.finish_upload(&mut job.task, res.is_ok());
        sink.refresh();
        let hud = &sink.hud;
        if !hud.limits.is_empty() {
            crate::allowance::kept::keep(hud.owner(), &hud.limits)
        }
        let mut p = job.turn.output.lock().expect("output");
        if let Some(acp) = &engine.local {
            p.settings = Some(acp.settings.clone())
        }
        let mut now = chat.clone();
        now.restrain();
        p.chat = Some(now);
        p.permits.clear();
        if let Err(e) = res {
            p.fails(&e)
        }
        if sink.cancelled() && !p.notice.contains("MiB") {
            p.notice = "Durduruldu. Yapılmış değişiklikler korunur.".into()
        }
        drop(p);
        job.turn.ends(&engine, &sink.hud);
        let Some(next) = between(rx, &mut engine, &mut sink) else {
            return;
        };
        last = Some(Last::of(&sink.hud));
        job = next;
    }
}
