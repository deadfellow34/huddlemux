//! Long-lived per-tab workers. Stop/decision never wait for the paint queue.
use crate::{
    permit::Wish,
    pictures::Shot,
    touched::{Records, Touched, Watch},
};
use huddlemux_core::{
    chat::Chat,
    checkpoint::Checkpoint,
    engine::Engine,
    hud::Hud,
    index::Stats,
    mode::Mode,
    picture::Picture,
    progress::Progress,
    servers::{Order, Server},
    stream::{Answer, Ask, Event, Sink, Steering},
};
use iced::{Subscription, futures::stream};
use std::{
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{Receiver, Sender, channel};
/// How long a request of an SSH host waits for its answer. One of this computer
/// waits until its turn ends.
pub const PATIENCE: Duration = Duration::from_secs(120);
/// How long the end of a turn waits for the list of its files.
const SOON: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub stats: Stats,
    pub model: String,
    pub effort: String,
    pub context: Option<u64>,
    pub capacity: Option<u64>,
    pub measured: Option<i64>,
    pub estimated: bool,
    pub phase: String,
    pub summary: String,
    /// Progress::summary_cut. None from an SSH host, which does not tell.
    pub cut: Option<usize>,
    /// The thoughts and remarks are told by themselves, each in its place, and these here
    /// are only the latest.
    pub apart: bool,
    pub note: String,
    pub thinking: bool,
    /// Progress::events: moves with provider lines that change nothing else.
    pub events: u64,
}
impl Snapshot {
    pub fn context_snapshot(&self) -> huddlemux_core::indicators::Context {
        huddlemux_core::indicators::Context {
            used: self.context,
            capacity: self.capacity,
            estimated: self.estimated,
            at: self.measured,
        }
    }
    pub fn read(h: &Hud) -> Self {
        let p = &h.progress;
        Self {
            stats: h.stats,
            model: h.model.clone(),
            effort: h.effort.clone(),
            context: h.context,
            capacity: h.capacity,
            measured: h.measured,
            estimated: h.estimated,
            phase: p.phase.clone(),
            summary: p.summary.clone(),
            cut: Some(p.summary_cut),
            apart: false,
            note: p.note.clone(),
            thinking: p.thinking,
            events: p.events,
        }
    }
    /// Whether `next` carries turn progress. Snapshots are re-sent on a timer
    /// (and on every SSH poll), so an identical one is not a provider event.
    pub fn progressed(&self, next: &Snapshot) -> bool {
        self.phase != next.phase
            || self.summary != next.summary
            || self.note != next.note
            || self.thinking != next.thinking
            || self.model != next.model
            || self.stats.tokens != next.stats.tokens
            || self.context != next.context
            || self.measured != next.measured
            || self.events != next.events
    }
}
/// What goes to the assistant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub text: String,
    pub pictures: Vec<Shot>,
}
impl From<String> for Message {
    fn from(text: String) -> Self {
        Self {
            text,
            pictures: Vec::new(),
        }
    }
}
impl From<&str> for Message {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}
#[derive(Clone, Debug)]
pub enum Command {
    Send(Message),
    Open(bool),
    Configure(String, String),
    /// Reads what the assistant has begun to say by itself.
    Listen,
}
#[derive(Clone, Debug)]
pub struct Request {
    pub id: u64,
    pub turn: u64,
    pub key: u64,
    pub ask: Ask,
    /// What is asked, as the card shows it.
    pub wish: Arc<Wish>,
    /// When this window learned of it; an SSH host asked a little earlier.
    pub at: Instant,
    /// How long it waits for its answer. None: until the turn ends.
    pub limit: Option<Duration>,
    /// Whether it takes effect outside of the project, by the real folders. None: nobody
    /// could look.
    pub outside: Option<bool>,
}
impl Request {
    /// A permission with the time limit of an SSH host.
    #[cfg(any(test, feature = "visual-test"))]
    pub fn new(id: u64, turn: u64, key: u64, action: String, detail: String) -> Self {
        Self::of(id, turn, key, Ask::new(&action, &detail), Some(PATIENCE))
    }
    pub fn of(id: u64, turn: u64, key: u64, ask: Ask, limit: Option<Duration>) -> Self {
        Self {
            id,
            turn,
            key,
            wish: Arc::new(wish(&ask)),
            ask,
            at: Instant::now(),
            limit,
            outside: None,
        }
    }
    /// The same with a look at its folder on this computer.
    fn seen_from(self, project: &Path) -> Self {
        let real = |dir: &Path| dir.canonicalize().ok();
        let folder = self.wish.folder().and_then(|dir| real(&project.join(dir)));
        let outside = folder.zip(real(project));
        Self {
            outside: outside.map(|(folder, project)| !folder.starts_with(project)),
            ..self
        }
    }
    /// Seconds until an unanswered request is turned down.
    pub fn left(&self) -> u64 {
        let left = |limit: Duration| limit.saturating_sub(self.at.elapsed()).as_secs();
        self.limit.map_or(u64::MAX, left)
    }
    /// The same in the last half minute. Before that it only distracts.
    pub fn short(&self) -> Option<u64> {
        Some(self.left()).filter(|left| (1..=30).contains(left))
    }
}
/// The card leaves out fields that mean nothing in a request it knows. Any other
/// request is shown as it came.
fn wish(ask: &Ask) -> Wish {
    if ask.permission() && ask.known() {
        return Wish::read(&ask.detail);
    }
    let mut raw = vec![ask.detail.clone()];
    for q in &ask.questions {
        raw.push(q.text.clone());
        raw.extend(q.options.iter().map(|o| format!("- {}", o.label)))
    }
    raw.retain(|part| !part.is_empty());
    Wish {
        raw: raw.join("\n"),
        ..Default::default()
    }
}
#[derive(Debug, Clone)]
pub enum Output {
    Steering(Steering),
    Delta(String),
    Notice(Event),
    Hud(Box<Snapshot>),
    Ask(Request),
    Withdraw(u64),
    Done(Box<Chat>, Result<(), String>),
    /// The assistant has begun to answer without a message.
    Speaks,
    /// What the turn left different in the folder. It comes with the end, or after it
    /// when a large folder takes longer.
    Touched(Box<Touched>),
}
#[derive(Clone, Debug)]
pub struct Wire {
    #[cfg(feature = "visual-test")]
    pub arrived: Instant,
    pub id: u64,
    pub turn: u64,
    pub value: Output,
}
#[derive(Clone)]
pub struct Bus {
    pub tx: Sender<Wire>,
    rx: Arc<Mutex<Option<Receiver<Wire>>>>,
}
impl Hash for Bus {
    fn hash<H: Hasher>(&self, h: &mut H) {
        Arc::as_ptr(&self.rx).hash(h)
    }
}
impl Bus {
    pub fn new() -> Self {
        let (tx, rx) = channel(96);
        Self {
            tx,
            rx: Arc::new(Mutex::new(Some(rx))),
        }
    }
    pub fn events(&self) -> Subscription<Wire> {
        Subscription::run_with(self.clone(), |b| {
            let rx =
                b.rx.lock()
                    .expect("receiver")
                    .take()
                    .expect("one permanent subscription");
            stream::unfold(rx, |mut rx| async { rx.recv().await.map(|e| (e, rx)) })
        })
    }
}
pub struct Input {
    pub chat: Chat,
    pub turn: u64,
    pub cmd: Command,
    /// Its assistant does not know the end of the chat, which was written elsewhere.
    pub outgrown: bool,
    pub catalog: Arc<huddlemux_core::catalog::Catalog>,
}
pub struct Handle {
    finished: mpsc::Receiver<()>,
    inbox: mpsc::SyncSender<Input>,
    stop: Arc<AtomicBool>,
    directions: mpsc::SyncSender<Direction>,
    answers: mpsc::SyncSender<(u64, u64, Answer)>,
    picked: Picked,
    ends: Ends,
    orders: Orders,
    attends: Arc<AtomicBool>,
    resumable: Arc<AtomicBool>,
    /// Whatever it is asked to run, it starts nothing.
    #[cfg(test)]
    tame: bool,
}
/// The turn that should get this instruction, its text and attached pictures.
type Direction = (u64, String, Vec<Picture>);
/// The mode picked during a turn, with the turn, until the provider is asked for it.
type Picked = Arc<Mutex<Option<(u64, Mode)>>>;
/// Commands of the assistant that the user ends, by name.
type Ends = Arc<Mutex<Vec<String>>>;
fn next_end(ends: &Ends) -> Option<String> {
    ends.lock().ok()?.pop()
}
/// What the user wants of an MCP server.
type Orders = Arc<Mutex<Vec<Order>>>;
fn next_order(orders: &Orders) -> Option<Order> {
    orders.lock().ok()?.pop()
}
/// The mode that was picked in this turn or since its end.
fn next_mode(picked: &Mutex<Option<(u64, Mode)>>, turn: u64) -> Option<Mode> {
    let picked = picked.lock().ok()?.take();
    // One of an earlier turn is in the chat that came with this one.
    picked.filter(|(of, _)| *of == turn).map(|p| p.1)
}
/// How often the worker looks for what comes between two turns.
const LOOK: Duration = Duration::from_millis(180);
/// How long it waits for the window to ask for what the assistant says by itself.
const AGAIN: Duration = Duration::from_secs(2);
impl Handle {
    pub fn start(bus: &Bus, id: u64, base: PathBuf, records: Records) -> Self {
        let (inbox, rx) = mpsc::sync_channel::<Input>(1);
        let (directions, directions_rx) = mpsc::sync_channel(2);
        let (answers, decisions) = mpsc::sync_channel(12);
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let picked = Picked::default();
        let picks = picked.clone();
        let ends = Ends::default();
        let ending = ends.clone();
        let orders = Orders::default();
        let ordered = orders.clone();
        let attends = Arc::new(AtomicBool::new(false));
        let attending = attends.clone();
        let resumable = Arc::new(AtomicBool::new(false));
        let can_resume = resumable.clone();
        let tx = bus.tx.clone();
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            let mut engine = Engine::default();
            engine.transport = crate::platform::transport();
            engine.heeds = true;
            #[cfg(feature = "visual-test")]
            if crate::visual::is_browser() {
                engine.transport = Some(|| Box::new(crate::visual::Fixture))
            }
            let mut hud: Option<Hud> = None;
            let mut previous = 0;
            let mut recoverable = false;
            let mut left = Left::default();
            let mut spoke: Option<Instant> = None;
            let tell = |turn, value| {
                let wire = Wire {
                    #[cfg(feature = "visual-test")]
                    arrived: Instant::now(),
                    id,
                    turn,
                    value,
                };
                tx.blocking_send(wire).is_ok()
            };
            loop {
                attending.store(engine.attends(), Ordering::Release);
                // Helpers and detached commands can finish between turns. Do not
                // permanently pin their worker based on a single snapshot at Done.
                can_resume.store(
                    recoverable
                        && !engine.attends()
                        && engine.can_release()
                        && hud.as_ref().is_some_and(|h| !h.progress.agents.running()),
                    Ordering::Release,
                );
                while let Some(order) = next_order(&ordered) {
                    engine.order_server(order)
                }
                let news = [left.news(engine.chores()), left.served(engine.servers())];
                if !news.into_iter().flatten().all(|news| tell(previous, news)) {
                    break;
                }
                let input = if let Some(old) = hud.as_mut()
                    && (old.progress.agents.running() || engine.attends() || engine.tends())
                {
                    let result = rx.recv_timeout(LOOK);
                    if matches!(result, Err(mpsc::RecvTimeoutError::Disconnected)) {
                        break;
                    }
                    while let Some(id) = next_end(&ending) {
                        // An assistant that is gone is noticed by the next look.
                        let _ = engine.end(&id, &old.progress.agents);
                    }
                    if let Some(mode) = next_mode(&picks, previous) {
                        engine.rule(mode)
                    }
                    // A final usage event may follow the completion event.
                    if engine.idle(old) && !old.progress.agents.rows.is_empty() {
                        let rows = old.progress.agents.rows.clone();
                        if !tell(previous, Output::Notice(Event::Agents(rows))) {
                            break;
                        }
                    }
                    for news in engine.news() {
                        // Without a window the next look ends all this.
                        tell(previous, Output::Notice(news));
                    }
                    let due = spoke.is_none_or(|at| at.elapsed() > AGAIN);
                    if result.is_err() && engine.speaks() && due {
                        spoke = Some(Instant::now());
                        if !tell(previous, Output::Speaks) {
                            break;
                        }
                    }
                    match result {
                        Ok(v) => v,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            engine.hand_over(old.progress.agents.running());
                            continue;
                        }
                        Err(_) => break,
                    }
                } else if engine.holds().is_some() {
                    match rx.recv_timeout(huddlemux_core::takeover::LOOK) {
                        Ok(v) => v,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            engine.hand_over(false);
                            continue;
                        }
                        Err(_) => break,
                    }
                } else if let Ok(v) = rx.recv() {
                    v
                } else {
                    break;
                };
                let Input {
                    mut chat,
                    turn,
                    cmd,
                    outgrown,
                    catalog,
                } = input;
                if outgrown {
                    engine.outgrow()
                }
                previous = turn;
                can_resume.store(false, Ordering::Release);
                spoke = None;
                let first_command = hud.is_none();
                if first_command {
                    huddlemux_core::archive::ledger::catch_up(&mut chat)
                }
                let mut state = Hud::new(&chat, &catalog);
                let mut agents = None;
                if let Some(old) = hud.take() {
                    let mut old: Hud = old;
                    let mut crew = std::mem::take(&mut old.progress.agents);
                    if !matches!(cmd, Command::Listen) {
                        crew.move_on()
                    }
                    agents = Some(crew);
                    state.stats = old.stats;
                    state.quota = old.quota;
                    state.limits = old.limits;
                    if chat.model.is_none()
                        || huddlemux_core::catalog::means(&state.model, &old.model)
                    {
                        state.context = old.context;
                        state.estimated = old.estimated;
                        state.measured = old.measured;
                        state.model = old.model;
                        state.capacity = old.capacity.or(state.capacity);
                    }
                }
                state.progress = Progress::new(chat.thinking);
                if let Some(agents) = agents {
                    state.progress.agents = agents
                }
                let dir = chat.cwd.clone();
                let mut sink = Gui {
                    tx: &tx,
                    dir: &dir,
                    id,
                    turn,
                    directions: &directions_rx,
                    decisions: &decisions,
                    cancel: &cancel,
                    picked: &picks,
                    ends: &ending,
                    orders: &ordered,
                    hud: state,
                    last: Instant::now(),
                    last_hud: Instant::now(),
                    sent_thinking: false,
                    sent_summary: false,
                    first: true,
                    buffer: String::new(),
                    aside: false,
                    told: 0,
                    left,
                    serial: 1 << 60,
                };
                let mut watch = None;
                let result = match cmd {
                    // Without its folder no program starts, and that would read as if the
                    // program were missing.
                    Command::Send(_) if !chat.connection.api() && !chat.cwd.is_dir() => {
                        let why = format!(
                            "Bu sohbetin klasörü bulunamadı: {}",
                            crate::platform::tilde(&chat.cwd)
                        );
                        sink.emit(Output::Notice(Event::Notice(why.clone())));
                        Err(why)
                    }
                    Command::Send(_)
                        if !chat.connection.api()
                            && first_command
                            && huddlemux_core::discovery::resolve(
                                chat.connection.provider(),
                                &chat.cwd,
                            )
                            .is_err() =>
                    {
                        sink.emit(Output::Notice(Event::Failure(
                            huddlemux_core::failure::Failure::of(
                                huddlemux_core::failure::Kind::Missing,
                            ),
                        )));
                        Err("Program bulunamadı.".into())
                    }
                    Command::Open(history) => engine.open(&mut chat, history, &mut sink),
                    Command::Configure(key, value) => {
                        engine.configure(&mut chat, &key, &value, &mut sink)
                    }
                    Command::Listen => {
                        watch = Watch::begin(&records, &chat);
                        let result = engine.listen(&mut chat, &mut sink);
                        if let Some(watch) = &mut watch {
                            watch.end()
                        }
                        result
                    }
                    Command::Send(Message { text, pictures }) => {
                        // Nothing of the answer may get into the snapshot before it.
                        Checkpoint::wait(&chat.cwd, || !sink.cancelled());
                        watch = Watch::begin(&records, &chat);
                        let files: Vec<_> = pictures.into_iter().map(|s| s.file).collect();
                        let result = if sink.cancelled() {
                            Err("İstek durduruldu.".into())
                        } else {
                            engine.send_with(&mut chat, &base, &text, &files, &mut sink)
                        };
                        if let Some(watch) = &mut watch {
                            watch.end()
                        }
                        result
                    }
                };
                // The files stand under the answer, so they come together with its end.
                let files = watch.map(|watch| {
                    let (tell, files) = mpsc::sync_channel(1);
                    let chat = chat.clone();
                    thread::spawn(move || tell.send(Box::new(watch.compare(&chat))));
                    files
                });
                let soon = files.as_ref().and_then(|f| f.recv_timeout(SOON).ok());
                let late = files.filter(|_| soon.is_none());
                if let Some(files) = soon {
                    sink.emit(Output::Touched(files))
                }
                sink.snapshot();
                // Never retire an ACP process unless the agent advertised a way back.
                recoverable = chat.id.is_some()
                    && (chat.connection.subscription()
                        || chat.remote.is_some()
                            && engine
                                .local
                                .as_ref()
                                .is_some_and(|c| c.can_resume_after_idle()));
                sink.emit(Output::Done(Box::new(chat), result));
                if let Some(files) = late.and_then(|f| f.recv().ok()) {
                    sink.emit(Output::Touched(files))
                }
                (hud, left) = (Some(sink.hud), sink.left)
            }
            drop(engine);
            let _ = done.send(());
        });
        Self {
            finished,
            inbox,
            stop,
            answers,
            directions,
            picked,
            ends,
            orders,
            attends,
            resumable,
            #[cfg(test)]
            tame: false,
        }
    }
    /// A worker that starts nothing; the answers it is given can be read.
    #[cfg(test)]
    pub(crate) fn asking(room: usize) -> (Self, mpsc::Receiver<(u64, u64, Answer)>) {
        let (answers, given) = mpsc::sync_channel(room);
        let mut handle = Self::idle().0;
        handle.answers = answers;
        (handle, given)
    }
    /// A worker that starts nothing; what it is asked to run can be read.
    #[cfg(any(test, feature = "visual-test"))]
    pub(crate) fn idle() -> (Self, mpsc::Receiver<Input>) {
        let (inbox, asked) = mpsc::sync_channel(4);
        // Directions are taken and answered by nobody.
        let (directions, taken) = mpsc::sync_channel(4);
        std::mem::forget(taken);
        let handle = Self {
            finished: mpsc::channel().1,
            inbox,
            stop: Arc::new(AtomicBool::new(false)),
            answers: mpsc::sync_channel(1).0,
            directions,
            picked: Picked::default(),
            ends: Ends::default(),
            orders: Orders::default(),
            attends: Arc::default(),
            resumable: Arc::default(),
            #[cfg(test)]
            tame: true,
        };
        (handle, asked)
    }
    /// A worker of a picture. It starts nothing.
    #[cfg(feature = "visual-test")]
    pub(crate) fn still() -> Self {
        let (inbox, asked) = mpsc::sync_channel(4);
        // Nobody takes what it is asked, and nobody is told that.
        std::mem::forget(asked);
        Self {
            finished: mpsc::channel().1,
            inbox,
            stop: Arc::default(),
            answers: mpsc::sync_channel(1).0,
            directions: mpsc::sync_channel(1).0,
            picked: Picked::default(),
            ends: Ends::default(),
            orders: Orders::default(),
            attends: Arc::default(),
            resumable: Arc::default(),
            #[cfg(test)]
            tame: true,
        }
    }
    #[cfg(test)]
    pub(crate) fn allow_resume(&self) {
        self.resumable.store(true, Ordering::Release);
    }
    pub(crate) fn can_resume(&self) -> bool {
        self.resumable.load(Ordering::Acquire) && !self.attends()
    }
    pub fn close(mut self) -> mpsc::Receiver<()> {
        self.cancel();
        std::mem::replace(&mut self.finished, mpsc::channel().1)
    }
    pub fn run(&self, input: Input) -> Result<(), String> {
        // The assistants of whoever runs the tests are not to be started.
        #[cfg(test)]
        assert!(self.tame, "this chat needs Handle::idle() before it sends");
        self.stop.store(false, Ordering::Release);
        self.inbox
            .try_send(input)
            .map_err(|_| "Sohbet başlatılamadı. Kapatıp yeniden aç.".into())
    }
    pub fn steer(&self, turn: u64, text: String, pictures: Vec<Picture>) -> bool {
        self.directions.try_send((turn, text, pictures)).is_ok()
    }
    /// Another mode for the running turn, or for what goes on after it. Only the latest one
    /// counts.
    pub fn pick(&self, turn: u64, mode: Mode) {
        if let Ok(mut picked) = self.picked.lock() {
            *picked = Some((turn, mode))
        }
    }
    /// Ends a command that the assistant left running.
    pub fn end(&self, id: String) {
        if let Ok(mut ends) = self.ends.lock()
            && !ends.contains(&id)
        {
            ends.push(id)
        }
    }
    /// Connects an MCP server again, or switches it off or on.
    pub fn order(&self, order: Order) {
        if let Ok(mut orders) = self.orders.lock()
            && !orders.contains(&order)
        {
            orders.push(order)
        }
    }
    #[cfg(test)]
    pub(crate) fn ordered(&self) -> Vec<Order> {
        self.orders.lock().unwrap().clone()
    }
    /// The process of the assistant is there and can still say something.
    pub fn attends(&self) -> bool {
        self.attends.load(Ordering::Acquire)
    }
    #[cfg(test)]
    pub(crate) fn attend(&self) {
        self.attends.store(true, Ordering::Release)
    }
    /// The mode that it was told of last, with its turn.
    #[cfg(test)]
    pub(crate) fn told_mode(&self) -> Option<(u64, Mode)> {
        self.picked.lock().unwrap().take()
    }
    #[cfg(test)]
    pub(crate) fn ended(&self) -> Vec<String> {
        self.ends.lock().unwrap().clone()
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release)
    }
    /// False when the answer could not be handed over, so the card has to stay.
    pub fn answer(&self, req: &Request, answer: Answer) -> bool {
        let sent = self.answers.try_send((req.turn, req.key, answer));
        // Without a worker nobody waits for the answer any more.
        !matches!(sent, Err(mpsc::TrySendError::Full(_)))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        self.cancel()
    }
}
struct Gui<'a> {
    tx: &'a Sender<Wire>,
    /// The folder of the chat.
    dir: &'a Path,
    id: u64,
    turn: u64,
    directions: &'a mpsc::Receiver<Direction>,
    decisions: &'a mpsc::Receiver<(u64, u64, Answer)>,
    cancel: &'a AtomicBool,
    picked: &'a Picked,
    ends: &'a Ends,
    orders: &'a Orders,
    hud: Hud,
    last: Instant,
    last_hud: Instant,
    sent_thinking: bool,
    sent_summary: bool,
    first: bool,
    buffer: String,
    /// The buffer holds a remark, not a part of the answer.
    aside: bool,
    /// End of the summary that the last snapshot brought.
    told: usize,
    left: Left,
    serial: u64,
}
/// What the window knows of the commands that run on, and of the MCP servers.
#[derive(Default)]
struct Left(Vec<huddlemux_core::chores::Chore>, Vec<Server>);
impl Left {
    /// What it has to be told now.
    fn news(&mut self, now: &[huddlemux_core::chores::Chore]) -> Option<Output> {
        (self.0 != now).then(|| {
            self.0 = now.to_vec();
            Output::Notice(Event::Chores(now.to_vec()))
        })
    }
    fn served(&mut self, now: &[Server]) -> Option<Output> {
        (self.1 != now).then(|| {
            self.1 = now.to_vec();
            Output::Notice(Event::Servers(now.to_vec()))
        })
    }
}
impl Gui<'_> {
    fn emit(&self, value: Output) {
        let _ = self.tx.blocking_send(Wire {
            #[cfg(feature = "visual-test")]
            arrived: Instant::now(),
            id: self.id,
            turn: self.turn,
            value,
        });
    }
    fn flush(&mut self) {
        if !self.buffer.is_empty() {
            let text = std::mem::take(&mut self.buffer);
            self.emit(if self.aside {
                Output::Notice(Event::Remark(text))
            } else {
                Output::Delta(text)
            });
            self.last = Instant::now();
            self.first = false
        }
    }
    /// The window gets everything in the order it happened: text that waits
    /// here is older than what a snapshot brings.
    fn snapshot(&mut self) {
        self.flush();
        self.emit(Output::Hud(Box::new(Snapshot::read(&self.hud))));
        let p = &self.hud.progress;
        self.told = p.summary_cut + p.summary.len();
        self.sent_thinking |= p.thinking;
        self.sent_summary |= !p.summary.is_empty() || !p.note.is_empty();
        self.last_hud = Instant::now()
    }
    /// What was thought before the next text or step reaches the window first.
    fn settle(&mut self) {
        let p = &self.hud.progress;
        if p.summary_cut + p.summary.len() != self.told {
            self.snapshot()
        }
    }
    fn write(&mut self, text: &str, aside: bool) {
        self.settle();
        if self.aside != aside {
            self.flush();
            self.aside = aside
        }
        self.buffer.push_str(text);
        if self.first || self.buffer.len() > 32768 || self.last.elapsed().as_millis() >= 20 {
            self.flush()
        }
    }
}
impl Sink for Gui<'_> {
    /// An assistant over ACP has made the chat by now, so the lists have a row of it.
    fn session(&mut self, chat: &huddlemux_core::chat::Chat) {
        let id = chat.id.as_ref().filter(|_| chat.remote.is_some());
        if let Some(id) = id.filter(|id| huddlemux_core::model::safe_id(id)) {
            self.emit(Output::Notice(Event::Session(id.clone())))
        }
    }
    fn steering(&mut self, state: Steering) {
        self.settle();
        self.flush();
        self.emit(Output::Steering(state))
    }
    fn take_direction(&mut self) -> Option<String> {
        let (text, pictures) = self.take_direction_with_pictures()?;
        if !pictures.is_empty() {
            self.steering(Steering::Unconfirmed);
            return None;
        }
        Some(text)
    }
    fn take_direction_with_pictures(&mut self) -> Option<(String, Vec<Picture>)> {
        self.directions
            .try_iter()
            .find(|(turn, ..)| *turn == self.turn)
            .map(|(_, text, pictures)| (text, pictures))
    }
    fn take_mode(&mut self) -> Option<Mode> {
        next_mode(self.picked, self.turn)
    }
    fn picks(&self) -> Option<huddlemux_core::stream::Picks> {
        let (picked, turn) = (self.picked.clone(), self.turn);
        Some(Box::new(move || {
            let picked = *picked.lock().ok()?;
            picked.filter(|(of, _)| *of == turn).map(|p| p.1)
        }))
    }
    fn take_end(&mut self) -> Option<String> {
        next_end(self.ends)
    }
    fn take_server(&mut self) -> Option<Order> {
        next_order(self.orders)
    }
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, s: &str) {
        if self.hud.progress.phase != "Yanıt yazılıyor" {
            self.hud.progress.phase = "Yanıt yazılıyor".into();
        }
        self.write(&huddlemux_core::model::safe(s), false)
    }
    fn event(&mut self, e: Event) {
        match e {
            // It comes in as many small pieces as the answer.
            Event::Remark(text) if !text.is_empty() => self.write(&text, true),
            e => {
                if let Event::Chores(rows) = &e {
                    self.left.0.clone_from(rows)
                }
                if let Event::Servers(rows) = &e {
                    self.left.1.clone_from(rows)
                }
                self.settle();
                self.flush();
                self.emit(Output::Notice(e))
            }
        }
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire) || self.tx.is_closed()
    }
    fn refresh(&mut self) {
        if self.last.elapsed().as_millis() >= 20 {
            self.flush()
        }
        let p = &self.hud.progress;
        let has_text = !p.summary.is_empty() || !p.note.is_empty();
        if (p.thinking && !self.sent_thinking)
            || (has_text && !self.sent_summary)
            || self.last_hud.elapsed().as_millis() >= if has_text { 80 } else { 160 }
        {
            self.snapshot()
        }
    }
    fn questions(&self) -> bool {
        true
    }
    fn room(&self) -> usize {
        huddlemux_core::stream::ROOM
    }
    /// The user can think about it as long as the turn runs.
    fn patience(&self) -> Option<Duration> {
        None
    }
    fn request(&mut self, key: u64, ask: &Ask) -> Option<Answer> {
        if !ask.fits() || self.cancelled() {
            return Some(Answer::Deny);
        }
        if ask.permission() && !ask.detail.is_empty() {
            let rules = huddlemux_core::rules::Rules::for_project(self.dir);
            match rules.check_in(self.dir, self.hud.connection, ask) {
                huddlemux_core::rules::Verdict::Deny => return Some(Answer::Deny),
                huddlemux_core::rules::Verdict::Allow => return Some(Answer::Allow),
                huddlemux_core::rules::Verdict::Ask => {}
            }
        }
        self.settle();
        self.flush();
        let limit = self.patience();
        let ask = Request::of(self.id, self.turn, key, ask.clone(), limit);
        self.emit(Output::Ask(ask.seen_from(self.dir)));
        None
    }
    fn decision(&mut self) -> Option<(u64, Answer)> {
        while let Ok((turn, key, answer)) = self.decisions.try_recv() {
            if turn == self.turn {
                return Some((key, answer));
            }
        }
        None
    }
    fn withdraw(&mut self, key: u64) {
        self.emit(Output::Withdraw(key))
    }
    fn ask(&mut self, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        self.serial += 1;
        let key = self.serial;
        if let Some(answer) = self.request(key, ask) {
            return answer;
        }
        let mut given = Answer::Deny;
        while !self.cancelled() && alive() {
            match self.decisions.recv_timeout(Duration::from_millis(30)) {
                Ok((turn, k, answer)) if turn == self.turn && k == key => {
                    given = answer;
                    break;
                }
                // The window is gone, and with it everybody who could answer.
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        self.withdraw(key);
        if self.cancelled() || !alive() {
            return Answer::Deny;
        }
        given
    }
}
#[cfg(test)]
mod requests;
#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_folder_is_judged_by_where_it_really_is() {
        let base = std::env::temp_dir().join(format!("ortak-izin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("proje/src")).unwrap();
        std::fs::create_dir_all(base.join("gizli")).unwrap();
        let link = |to: &str, at: &str| {
            std::os::unix::fs::symlink(base.join(to), base.join(at)).unwrap();
        };
        link("proje", "kisayol");
        link("gizli", "proje/disari");
        let look = |project: &str, folder: &str| {
            let folder = huddlemux_core::json::quote(folder);
            let detail = format!(r#"{{"command":"ls","cwd":{folder}}}"#);
            let ask = Request::of(1, 1, 1, Ask::new("Bash", &detail), None);
            ask.seen_from(&base.join(project)).outside
        };
        let at = |name: &str| base.join(name).to_string_lossy().into_owned();
        // The project was opened through a link.
        assert_eq!(look("kisayol", &at("proje/src")), Some(false));
        assert_eq!(look("proje", "src"), Some(false));
        assert_eq!(look("proje", &at("proje/disari")), Some(true));
        assert_eq!(look("proje", &at("gizli")), Some(true));
        assert_eq!(look("proje", &at("yok")), None);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn snapshot_progressed_ignores_identical_periodic_snapshots() {
        let old = Snapshot {
            phase: "Düşünüyor".into(),
            summary: "Özet".into(),
            ..Default::default()
        };
        assert!(!old.progressed(&old.clone()));
        let mut usage = old.clone();
        usage.stats.tokens.output += 2400;
        let mut measured = old.clone();
        measured.measured = Some(1);
        let mut phase = old.clone();
        phase.phase = "Yanıt yazılıyor".into();
        let mut summary = old.clone();
        summary.summary.push_str(" devam");
        // Command output or reasoning at Detail::Low: only the counter moves.
        let mut quiet = old.clone();
        quiet.events += 1;
        for new in [usage, measured, phase, summary, quiet] {
            assert!(old.progressed(&new));
        }
        let mut account = old.clone();
        account.effort = "high".into();
        account.capacity = Some(258_400);
        assert!(!old.progressed(&account));
    }
}
