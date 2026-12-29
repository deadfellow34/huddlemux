//! Opt-in, local same-account publication of the current terminal turn.
//! Only visible messages, public progress, counters and turn results. No terminal capture.
//! That is the snapshot, which each reader gets and which never changes its form: a terminal
//! works alongside newer and older versions of Huddlemux.
//! Beside it is a second channel. Who asks there gets what was thought and done as well: the
//! bridge, for a window over SSH. It is kept in memory only.
use super::bridge::story::{Kept, Steps};
use crate::{
    chat::Chat,
    json::{self, Value, quote},
    model::{safe, safe_id},
    system, time,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};
const LIMIT: usize = 1024 * 1024;
/// More than this is no answer.
const ANSWER: usize = 3 * LIMIT;
/// No question for the steps is so long.
const QUESTION: usize = 1024;
/// So long a terminal waits for a question, and then for a reader to take the answer.
const PATIENCE: Duration = Duration::from_millis(300);
/// So long a reader waits for all of it.
const WAIT: Duration = Duration::from_millis(700);
#[derive(Default)]
struct Current {
    metrics: super::metrics::Metrics,
    agents: Vec<crate::agents::Agent>,
    turn: u64,
    dir: String,
    bin: String,
    id: String,
    prompt: String,
    text: String,
    done: bool,
    ok: bool,
    /// When it began, and what was done in it. The snapshot has neither.
    at: i64,
    steps: Kept,
}
impl Current {
    fn event(&mut self, e: &crate::stream::Event) {
        use crate::stream::Event;
        match e {
            Event::Limits(rows) => self.metrics.limits = Some(rows.clone()),
            Event::Plan(items) => {
                self.metrics.plan(items);
                self.steps.plan(items)
            }
            Event::Tool(tool) => {
                self.metrics.tool(tool, false);
                self.steps.step(tool)
            }
            Event::Remark(text) => self.steps.remark(text),
            _ => {}
        }
    }
    fn encode(&self) -> String {
        self.write(&self.text, "")
    }
    fn write(&self, text: &str, more: &str) -> String {
        let agents = crate::agents::encode(&self.agents);
        format!(
            r#"{{{}{more}"agents":[{agents}],"turn":{},"dir":{},"bin":{},"session":{},"prompt":{},"text":{},"ok":{},"done":{}}}"#,
            self.metrics.fields(),
            self.turn,
            quote(&self.dir),
            quote(&self.bin),
            quote(&self.id),
            quote(&self.prompt),
            quote(text),
            self.ok,
            self.done
        )
    }
    fn decode(v: &Value<'_>) -> Option<Self> {
        Self::any(v).filter(|c| safe_id(&c.id))
    }
    /// Also one that has no name yet: the assistant gives it in the first turn.
    fn any(v: &Value<'_>) -> Option<Self> {
        Some(Self {
            metrics: super::metrics::Metrics::decode(v),
            agents: v["agents"]
                .items()
                .iter()
                .take(64)
                .filter_map(crate::agents::Agent::decode)
                .collect(),
            turn: v["turn"].number()?,
            dir: v["dir"].text().into(),
            bin: v["bin"].text().into(),
            id: v["session"].text().into(),
            prompt: v["prompt"].text().into(),
            text: v["text"].text().into(),
            done: v["done"].yes(),
            ok: v["ok"].yes(),
            ..Self::default()
        })
    }
    /// An answer is being written, or a helper goes on after it.
    fn works(&self) -> bool {
        self.turn > 0 && (!self.done || self.agents.iter().any(|a| a.status.live()))
    }
}
/// The turn that runs or ran last, and the one before it, whose end a reader may have missed.
#[derive(Default)]
struct Turns {
    now: Current,
    before: Option<Box<Current>>,
}
impl Turns {
    fn begin(&mut self, new: Current) {
        let turn = self.now.turn + 1;
        let old = std::mem::replace(&mut self.now, Current { turn, ..new });
        self.before = old.done.then(|| Box::new(old))
    }
    /// The answer to one question. It has the text and the steps that the reader does not
    /// know. None when it is no question.
    fn answer(&self, question: &[u8]) -> Option<String> {
        let v = json::parse(question)?;
        let steps = Steps::asked(&v)?;
        let turn = v["turn"].number::<u64>()?;
        let known = (v["offset"].number::<usize>()?, v["seen"].number::<u64>()?);
        let missed = self.before.as_deref().filter(|c| c.turn == turn);
        let c = missed.filter(|_| !v["over"].yes()).unwrap_or(&self.now);
        let (offset, seen) = if c.turn == turn { known } else { (0, 0) };
        let (rows, (until, _)) = c.steps.since(seen, steps);
        let end = until.max(offset).min(c.text.len());
        let (at, now) = (c.at, time::now());
        let more = format!(r#""offset":{end},"at":{at},"now":{now},{rows}"#);
        Some(c.write(c.text.get(offset..end)?, &more))
    }
}
/// A reader never brings the terminal down with it.
fn hold(state: &Mutex<Turns>) -> MutexGuard<'_, Turns> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}
pub struct Monitor {
    state: Arc<Mutex<Turns>>,
    _channel: channel::Publisher,
}
impl Monitor {
    pub fn start() -> Result<Self, String> {
        Self::at(&dir()?)
    }
    fn at(dir: &Path) -> Result<Self, String> {
        let state = Arc::new(Mutex::new(Turns::default()));
        let channel = channel::Publisher::start(dir, &state)?;
        Ok(Self {
            state,
            _channel: channel,
        })
    }
    pub fn begin(&self, chat: &Chat, prompt: &str) {
        let new = Current {
            at: time::now(),
            dir: chat
                .cwd
                .canonicalize()
                .unwrap_or_default()
                .display()
                .to_string(),
            bin: chat.connection.provider().bin().to_string(),
            id: chat.id.clone().unwrap_or_default(),
            prompt: safe(prompt),
            ..Current::default()
        };
        hold(&self.state).begin(new)
    }
    pub fn identify(&self, chat: &Chat) {
        if let Some(id) = &chat.id {
            hold(&self.state).now.id.clone_from(id)
        }
    }
    /// The chat goes on somewhere else, so there is nothing to follow here until `begin`.
    pub fn leave(&self) {
        let mut turns = hold(&self.state);
        turns.now.id.clear();
        turns.before = None
    }
    pub fn metrics(&self, hud: &crate::hud::Hud) {
        let now = &mut hold(&self.state).now;
        now.metrics.refresh(hud);
        now.steps.refresh(&hud.progress)
    }
    pub fn event(&self, e: &crate::stream::Event) {
        hold(&self.state).now.event(e)
    }
    pub fn agents(&self, agents: &[crate::agents::Agent]) {
        hold(&self.state).now.agents = agents.to_vec()
    }
    pub fn push(&self, text: &str) {
        let s = &mut hold(&self.state).now;
        if s.text.len() + text.len() <= LIMIT {
            s.text.push_str(&safe(text));
            s.steps.said(s.text.len())
        }
    }
    pub fn finish(&self, chat: &Chat, ok: bool) {
        self.identify(chat);
        let now = &mut hold(&self.state).now;
        now.ok = ok;
        now.done = true;
    }
}
pub(super) struct Terminal {
    pub tag: String,
    pub session: String,
    pub bin: String,
    pub title: String,
    /// Sub-agents that work.
    pub agents: usize,
}
impl Terminal {
    pub fn matches(&self, c: &Chat) -> bool {
        !c.connection.api()
            && c.id.as_ref() == Some(&self.session)
            && c.connection.provider().bin() == self.bin
    }
}
// Unix sockets include the whole pathname in a small fixed buffer. Once a
// long home has been migrated, the longer product name can push the steps
// socket over that limit. Only use the exact redirect created by migration.
#[cfg(unix)]
fn socket_dir(base: &Path) -> PathBuf {
    use std::os::unix::net::SocketAddr;
    let live = base.join("live");
    if base.ends_with(".huddlemux")
        && SocketAddr::from_pathname(live.join("000000000000000000000000.steps")).is_err()
    {
        let alias = base.with_file_name(".ortak");
        if fs::read_link(&alias).is_ok_and(|to| to == Path::new(".huddlemux")) {
            return alias.join("live");
        }
    }
    live
}
fn dir() -> Result<PathBuf, String> {
    let base = system::own()?;
    #[cfg(unix)]
    let path = socket_dir(&base);
    #[cfg(not(unix))]
    let path = base.join("live");
    system::private(&path).map_err(|_| super::BAD)?;
    if path.is_symlink() || !path.is_dir() {
        return Err(super::BAD.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = path.metadata().map_err(|_| super::BAD)?;
        if meta.mode() & 0o077 != 0 || meta.uid() != channel::uid() {
            return Err("Canlı izleme için kullanıcıya özel dizin gerekli.".into());
        }
    }
    Ok(path)
}
fn valid(s: &str) -> bool {
    s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn record(live: &Path, tag: &str) -> Option<Current> {
    any(live, tag).filter(|c| safe_id(&c.id))
}
fn any(live: &Path, tag: &str) -> Option<Current> {
    if !valid(tag) {
        return None;
    }
    Current::any(&json::parse(&channel::read(live, tag)?)?)
}
/// What the second channel of a terminal has to say.
enum Word {
    /// There is none: the terminal is older than it, or is closed.
    None,
    /// It is there and did not answer in time.
    Silent,
    Said(Vec<u8>),
}
pub(super) fn list(root: &Path) -> Vec<Terminal> {
    let all = everywhere().into_iter();
    all.filter_map(|(dir, t)| (dir == root).then_some(t))
        .collect()
}
/// An assistant is at work in a terminal on the files of the repository that this folder is in,
/// or a helper of its last answer.
pub(super) fn works_in(folder: &Path) -> bool {
    dir().is_ok_and(|live| at_work(&live, folder))
}
/// An assistant is at work in a terminal of this computer, in whatever folder.
pub(crate) fn uses(bin: &str) -> bool {
    let live = dir().ok();
    let mut all = live
        .iter()
        .flat_map(|live| tags(live).filter_map(|tag| any(live, &tag)));
    all.any(|c| c.works() && c.bin == bin)
}
fn at_work(live: &Path, folder: &Path) -> bool {
    let near = near(folder);
    let mut all = tags(live).filter_map(|tag| any(live, &tag));
    all.any(|c| c.works() && near(Path::new(&c.dir)))
}
/// Whether another folder has files of the repository that this one is in.
pub(super) fn near(folder: &Path) -> impl Fn(&Path) -> bool + use<> {
    let top = crate::git::top(folder).unwrap_or_else(|_| folder.into());
    // Git on Windows writes `C:/x`, and all the others here are canonical.
    let top = top.canonicalize().unwrap_or(top);
    move |at| at.starts_with(&top) || top.starts_with(at)
}
/// All of them, each with its folder.
pub(super) fn everywhere() -> Vec<(PathBuf, Terminal)> {
    dir().map(|live| open(&live)).unwrap_or_default()
}
fn tags(live: &Path) -> impl Iterator<Item = String> + use<> {
    let records = fs::read_dir(live).into_iter().flatten().flatten();
    let names = records.filter_map(|item| item.file_name().into_string().ok());
    names.filter(|tag| valid(tag)).take(64)
}
fn open(live: &Path) -> Vec<(PathBuf, Terminal)> {
    tags(live)
        .filter_map(|tag| {
            let v = record(live, &tag)?;
            let terminal = Terminal {
                tag,
                session: v.id,
                bin: v.bin,
                title: crate::model::title(&v.prompt),
                agents: v.agents.iter().filter(|a| a.status.live()).count(),
            };
            Some((v.dir.into(), terminal))
        })
        .collect()
}
const CLOSED: &str = r#"{"closed":true}"#;
/// What a window does not know yet of the terminal in `v`. With `seen` also the steps that
/// have changed since then, if that terminal can tell them.
pub(super) fn watch(
    chat: &Chat,
    v: &Value<'_>,
    seen: Option<(u64, Steps)>,
) -> Result<String, String> {
    match dir() {
        Ok(live) => look(&live, chat, v, seen),
        Err(_) => Ok(CLOSED.into()),
    }
}
fn look(
    live: &Path,
    chat: &Chat,
    v: &Value<'_>,
    seen: Option<(u64, Steps)>,
) -> Result<String, String> {
    let root = chat.cwd.canonicalize().map_err(|_| super::BAD)?;
    let ours = |c: &Current| Path::new(&c.dir) == root;
    let tag = v["terminal"].text();
    let offset = v["offset"].number::<usize>().ok_or(super::BAD)?;
    let turn = v["turn"].number::<u64>().ok_or(super::BAD)?;
    let word = match seen.filter(|_| valid(tag)) {
        None => Word::None,
        Some((seen, steps)) => {
            let (steps, over) = (steps.word(), v["over"].yes());
            let ask = format!(
                r#"{{"turn":{turn},"offset":{offset},"seen":{seen},"steps":"{steps}","over":{over}}}"#
            );
            channel::ask(live, tag, &(ask + "\n"))
        }
    };
    let said = match &word {
        Word::None => None,
        // An empty one: the terminal has let go of the question.
        Word::Said(answer) => Some(json::parse(answer).unwrap_or(Value::Null)),
        Word::Silent => Some(Value::Null),
    };
    if let Some(v) = said {
        let c = Current::decode(&v);
        let (end, told) = (v["offset"].number(), v["told"].number::<u64>());
        let (Some(c), Some(end), Some(told)) = (c, end, told) else {
            // Nothing is told out of order. The next question gets all of it.
            let seen = seen.map_or(0, |(seen, _)| seen);
            return Ok(format!(
                r#"{{"entries":[],"told":{seen},"left":true,"turn":{turn},"offset":{offset},"prompt":"","delta":"","ok":false,"done":false}}"#
            ));
        };
        if !ours(&c) {
            return Ok(CLOSED.into());
        }
        let more = format!(
            r#""entries":{},"told":{told},"left":{},"at":{},"now":{},"#,
            v["entries"].encode(),
            v["left"].yes(),
            v["at"].number::<i64>().unwrap_or(0),
            v["now"].number::<i64>().unwrap_or(0)
        );
        return frame(&c, chat, turn, (&c.text, end), &more);
    }
    let Some(c) = record(live, tag).filter(ours) else {
        return Ok(CLOSED.into());
    };
    let known = if turn == c.turn { offset } else { 0 };
    let delta = c.text.get(known..).ok_or(super::BAD)?;
    frame(&c, chat, turn, (delta, c.text.len()), "")
}
/// The answer to a window that knows `turn`: what is new of the text, and where that ends.
fn frame(
    c: &Current,
    chat: &Chat,
    turn: u64,
    (delta, end): (&str, usize),
    more: &str,
) -> Result<String, String> {
    if chat.id.as_ref() != Some(&c.id)
        || chat.connection.provider().bin() != c.bin
        || chat.connection.api()
    {
        return Err(super::BAD.into());
    }
    let prompt = if turn == c.turn { "" } else { &c.prompt };
    let agents = crate::agents::encode(&c.agents);
    Ok(format!(
        r#"{{{}{more}"agents":[{agents}],"turn":{},"offset":{end},"prompt":{},"delta":{},"ok":{},"done":{}}}"#,
        c.metrics.fields(),
        c.turn,
        quote(prompt),
        quote(delta),
        c.ok,
        c.done
    ))
}
#[cfg(unix)]
mod channel {
    use super::*;
    use std::{
        io::{self, ErrorKind, Read, Write},
        os::unix::{
            fs::{FileTypeExt, MetadataExt},
            net::{UnixListener, UnixStream},
        },
        thread,
    };
    pub fn uid() -> u32 {
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        // SAFETY: POSIX geteuid has no arguments or memory requirements.
        unsafe { geteuid() }
    }
    /// Its name is no tag, so an older reader does not take it for a terminal.
    fn second(path: &Path) -> PathBuf {
        path.with_extension("steps")
    }
    pub struct Publisher(PathBuf);
    impl Publisher {
        pub fn start(dir: &Path, state: &Arc<Mutex<Turns>>) -> Result<Self, String> {
            let path = dir.join(super::super::random_code()?);
            listen(&path, state, snapshot).map_err(|_| "Yerel izleme soketi açılamadı.")?;
            // Without it the terminal is seen as one of an older Ortak.
            let _ = listen(&second(&path), state, steps);
            Ok(Self(path))
        }
    }
    impl Drop for Publisher {
        fn drop(&mut self) {
            // The snapshot goes first: without it the terminal is closed for each reader.
            for path in [&self.0, &second(&self.0)] {
                let _ = UnixStream::connect(path);
                let _ = fs::remove_file(path);
            }
        }
    }
    type Serve = fn(&mut UnixStream, &Weak<Mutex<Turns>>) -> Option<()>;
    fn listen(path: &Path, state: &Arc<Mutex<Turns>>, serve: Serve) -> io::Result<()> {
        let socket = UnixListener::bind(path)?;
        let state = Arc::downgrade(state);
        thread::spawn(move || {
            for conn in socket.incoming() {
                if state.strong_count() == 0 {
                    break;
                }
                match conn {
                    Ok(mut stream) => {
                        serve(&mut stream, &state);
                    }
                    // Too many files are open, for one. That passes.
                    Err(_) => thread::sleep(Duration::from_millis(50)),
                }
            }
        });
        Ok(())
    }
    fn snapshot(stream: &mut UnixStream, state: &Weak<Mutex<Turns>>) -> Option<()> {
        // A burst of clients may have disconnected while waiting in accept().
        // Send the opening byte first so those clients never lock the turn
        // or serialize a large transcript. The snapshot on the wire is unchanged.
        send(stream, b"{", Instant::now() + PATIENCE)?;
        // Release both the lock and the publisher state before waiting on the reader.
        let payload = hold(&*state.upgrade()?).now.encode();
        send(
            stream,
            payload.strip_prefix('{')?.as_bytes(),
            Instant::now() + PATIENCE,
        )
    }
    fn steps(stream: &mut UnixStream, state: &Weak<Mutex<Turns>>) -> Option<()> {
        let until = Instant::now() + PATIENCE;
        let mut question = Vec::new();
        while !question.ends_with(b"\n") {
            let mut part = [0; QUESTION];
            let room = QUESTION - question.len();
            let n = receive(stream, &mut part[..room], until).filter(|n| *n > 0)?;
            question.extend_from_slice(&part[..n])
        }
        let answer = hold(&*state.upgrade()?).answer(&question)?;
        send(stream, answer.as_bytes(), Instant::now() + PATIENCE)
    }
    /// What is left until then. No time at all would mean to wait for ever.
    fn left(until: Instant) -> Option<Duration> {
        let left = until.saturating_duration_since(Instant::now());
        (left >= Duration::from_millis(1)).then_some(left)
    }
    fn receive(stream: &mut UnixStream, part: &mut [u8], until: Instant) -> Option<usize> {
        loop {
            let left = left(until)?;
            // macOS refuses it when the other end is closed, and then nobody has to wait.
            let _ = stream.set_read_timeout(Some(left));
            match stream.read(part) {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                read => return read.ok(),
            }
        }
    }
    fn send(stream: &mut UnixStream, mut data: &[u8], until: Instant) -> Option<()> {
        while !data.is_empty() {
            stream.set_write_timeout(Some(left(until)?)).ok()?;
            match stream.write(data) {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                sent => data = &data[sent.ok().filter(|n| *n > 0)?..],
            }
        }
        Some(())
    }
    fn mine(path: &Path) -> bool {
        let meta = path.symlink_metadata();
        meta.is_ok_and(|meta| meta.file_type().is_socket() && meta.uid() == uid())
    }
    pub fn read(dir: &Path, tag: &str) -> Option<Vec<u8>> {
        let path = dir.join(tag);
        if !mine(&path) {
            return None;
        }
        let socket = UnixStream::connect(&path).ok()?;
        socket
            .set_read_timeout(Some(Duration::from_millis(350)))
            .ok()?;
        let mut data = vec![];
        socket.take(ANSWER as u64).read_to_end(&mut data).ok()?;
        Some(data)
    }
    /// A question for the steps, one line.
    pub fn ask(dir: &Path, tag: &str, question: &str) -> Word {
        let path = second(&dir.join(tag));
        if !mine(&path) {
            return Word::None;
        }
        match UnixStream::connect(&path) {
            Ok(stream) => exchange(stream, question).map_or(Word::Silent, Word::Said),
            // The program behind it is gone.
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotFound) => {
                Word::None
            }
            Err(_) => Word::Silent,
        }
    }
    fn exchange(mut stream: UnixStream, question: &str) -> Option<Vec<u8>> {
        let until = Instant::now() + WAIT;
        send(&mut stream, question.as_bytes(), until)?;
        let (mut data, mut part) = (Vec::new(), vec![0; 64 * 1024]);
        loop {
            match receive(&mut stream, &mut part, until)? {
                0 => return Some(data),
                n if data.len() + n > ANSWER => return None,
                n => data.extend_from_slice(&part[..n]),
            }
        }
    }
    #[cfg(test)]
    pub mod tests {
        use super::*;
        /// Comes for the snapshot and does not read it.
        pub fn look(dir: &Path, tag: &str) -> UnixStream {
            UnixStream::connect(dir.join(tag)).unwrap()
        }
        /// Says nothing.
        pub fn mute(dir: &Path, tag: &str) -> UnixStream {
            UnixStream::connect(second(&dir.join(tag))).unwrap()
        }
        /// Asks and does not read the answer.
        pub fn stuck(dir: &Path, tag: &str) -> UnixStream {
            let mut stream = mute(dir, tag);
            let ask = "{\"steps\":\"full\",\"turn\":0,\"offset\":0,\"seen\":0}\n";
            stream.write_all(ask.as_bytes()).unwrap();
            stream
        }
    }
}
#[cfg(windows)]
#[path = "live_windows.rs"]
mod channel;

#[cfg(test)]
mod tests;
