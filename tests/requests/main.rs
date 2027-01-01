//! What the agents ask the user and what they get back: from the lines of a
//! provider to the lines sent to it. The programs are replaced by one that replays
//! the lines of a test.
#![cfg(unix)]
use huddlemux_core::{
    chat::Chat,
    connection::Connection,
    engine::Engine,
    hud::Hud,
    mode::Mode,
    stream::{Answer, Ask, Event, ROOM, Sink, Tool},
};
use std::{
    collections::VecDeque,
    fs,
    os::unix::fs::symlink,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
mod acp;
mod claude;
mod codex;
mod pictures;
mod rules;
mod ssh;

/// Far more than any step here takes, also on a busy computer.
const LIMIT: Duration = Duration::from_secs(60);

/// A home of its own, so nothing of this computer is read or changed.
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Fixture {
    fn new(lines: &str) -> Self {
        Self::at(&std::env::temp_dir(), lines)
    }
    fn at(folder: &std::path::Path, lines: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let home = folder.join(format!(
            "ortak-ask-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        let home = home.canonicalize().unwrap();
        fs::create_dir(home.join("proje")).unwrap();
        fs::create_dir(home.join("bin")).unwrap();
        fs::write(home.join("lines"), lines).unwrap();
        let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/replay_peer.py");
        for p in ["opencode", "codex", "claude"] {
            symlink(peer, home.join("bin").join(p)).unwrap()
        }
        Self(home)
    }
    /// The programs play one scene of a test for each message instead.
    fn scenes(play: &str) -> Self {
        let f = Self::new("");
        fs::write(f.0.join("play"), play).unwrap();
        let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mode_peer.py");
        for p in ["codex", "claude"] {
            let place = f.0.join("bin").join(p);
            fs::remove_file(&place).unwrap();
            symlink(peer, place).unwrap()
        }
        f
    }
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", format!("{}/bin:/usr/bin:/bin", self.0.display()))
            .current_dir(self.0.join("proje"));
        command
    }
}
/// What a provider was told about its requests, in the order of the answers.
fn answers(home: &std::path::Path) -> Vec<String> {
    let wire = fs::read_to_string(home.join("wire")).unwrap();
    let own = [
        r#""method":"#,
        r#""type":"control_request""#,
        r#""type":"user""#,
    ];
    let answers = wire.lines().filter(|l| !own.iter().any(|w| l.contains(w)));
    answers.map(str::to_owned).collect()
}

/// What the user does with the next request.
enum Say {
    Now(Answer),
    /// Thinks for a while first.
    After(Duration, Answer),
    /// Answers when the provider no longer waits for it.
    Late(Answer),
    /// Like the terminal: nothing goes on before the user has answered.
    Blocking(Duration, Answer),
    /// Stops the turn and answers in the same moment.
    Stop(Answer),
}
/// A window that hands over every answer as it is, right or wrong.
struct Window {
    hud: Hud,
    says: VecDeque<Say>,
    stopped: bool,
    patience: Option<Duration>,
    room: usize,
    /// Requests that were shown and wait for `decision`.
    open: Vec<(u64, Instant, Say)>,
    asked: Vec<Ask>,
    /// What the user picks as soon as a request is open.
    pick: Option<Mode>,
    /// What happens elsewhere right before that.
    meanwhile: fn(),
    text: String,
    notices: Vec<String>,
    steps: Vec<Tool>,
    end: Result<(), String>,
}
impl Sink for Window {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, text: &str) {
        self.text.push_str(text)
    }
    fn event(&mut self, e: Event) {
        match e {
            Event::Notice(text) => self.notices.push(text),
            Event::Tool(t) => self.steps.push(t),
            _ => {}
        }
    }
    fn cancelled(&self) -> bool {
        self.stopped
    }
    fn questions(&self) -> bool {
        true
    }
    fn patience(&self) -> Option<Duration> {
        self.patience
    }
    fn room(&self) -> usize {
        self.room
    }
    fn ask(&mut self, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        let say = self.shown(ask);
        let (wait, answer) = match say {
            Say::Now(answer) => (Duration::ZERO, answer),
            Say::After(wait, answer) | Say::Blocking(wait, answer) => (wait, answer),
            Say::Late(answer) => (LIMIT, answer),
            Say::Stop(answer) => {
                self.stopped = true;
                (Duration::ZERO, answer)
            }
        };
        let start = Instant::now();
        while start.elapsed() < wait && alive() {
            thread::sleep(Duration::from_millis(5))
        }
        assert!(start.elapsed() < LIMIT, "nobody ended {ask:?}");
        answer
    }
    fn request(&mut self, key: u64, ask: &Ask) -> Option<Answer> {
        match self.shown(ask) {
            Say::Now(answer) => Some(answer),
            Say::Blocking(wait, answer) => {
                thread::sleep(wait);
                Some(answer)
            }
            say => {
                self.open.push((key, Instant::now(), say));
                None
            }
        }
    }
    fn take_mode(&mut self) -> Option<Mode> {
        let picked = self.pick.take_if(|_| !self.open.is_empty());
        picked.inspect(|_| (self.meanwhile)())
    }
    fn decision(&mut self) -> Option<(u64, Answer)> {
        let due = |(_, at, say): &(u64, Instant, Say)| match say {
            Say::After(wait, _) => at.elapsed() >= *wait,
            Say::Stop(_) => true,
            // Later than this window waits, and still handed over.
            _ => self.patience.is_some_and(|p| at.elapsed() >= p),
        };
        let i = self.open.iter().position(due)?;
        let (key, _, say) = self.open.remove(i);
        self.stopped |= matches!(say, Say::Stop(_));
        let (Say::Now(answer)
        | Say::After(_, answer)
        | Say::Late(answer)
        | Say::Blocking(_, answer)
        | Say::Stop(answer)) = say;
        Some((key, answer))
    }
}
impl Window {
    fn new(chat: &Chat, says: Vec<Say>, patience: Option<Duration>) -> Self {
        Self {
            hud: Hud::new(chat, &Default::default()),
            says: says.into(),
            stopped: false,
            patience,
            room: ROOM,
            open: vec![],
            asked: vec![],
            pick: None,
            meanwhile: || (),
            text: String::new(),
            notices: vec![],
            steps: vec![],
            end: Ok(()),
        }
    }
    fn shown(&mut self, ask: &Ask) -> Say {
        assert!(ask.fits(), "{ask:?}");
        self.asked.push(ask.clone());
        let say = self.says.pop_front();
        say.unwrap_or_else(|| panic!("nobody expected {ask:?}"))
    }
    fn actions(&self) -> Vec<&str> {
        self.asked.iter().map(|ask| ask.action.as_str()).collect()
    }
    fn answers(&self) -> Vec<String> {
        answers(&PathBuf::from(std::env::var_os("HOME").unwrap()))
    }
}
/// Runs the calling test again in a process that knows only the fixture. The outer
/// one gets None.
fn play(test: &str, connection: Connection, lines: &str, says: Vec<Say>) -> Option<Window> {
    wait(test, connection, lines, says, Some(LIMIT))
}
fn wait(
    test: &str,
    connection: Connection,
    lines: &str,
    says: Vec<Say>,
    patience: Option<Duration>,
) -> Option<Window> {
    show(test, connection, lines, says, (patience, ROOM))
}
fn show(
    test: &str,
    connection: Connection,
    lines: &str,
    says: Vec<Say>,
    (patience, room): (Option<Duration>, usize),
) -> Option<Window> {
    if !inside(test, lines, &[]) {
        return None;
    }
    let mut chat = Chat::at(connection, std::env::current_dir().unwrap(), None).unwrap();
    let mut window = Window::new(&chat, says, patience);
    window.room = room;
    let home = huddlemux_core::system::own().unwrap();
    let mut engine = Engine::default();
    window.end = engine.send(&mut chat, &home, "dene", &mut window);
    assert!(window.says.is_empty(), "{:?} came", window.asked);
    Some(window)
}
/// True in the process that knows only the fixture, with these files in its project.
fn inside(test: &str, lines: &str, files: &[(&str, &[u8])]) -> bool {
    if std::env::var_os("ORTAK_REPLAY").is_some() {
        return true;
    }
    let f = Fixture::new(lines);
    for (name, bytes) in files {
        fs::write(f.0.join("proje").join(name), bytes).unwrap()
    }
    let status = f
        .command(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env("ORTAK_REPLAY", "1")
        .status()
        .unwrap();
    assert!(status.success());
    false
}
fn rows(rows: &[&[&str]]) -> Answer {
    let row = |r: &&[&str]| r.iter().map(|s| (*s).to_owned()).collect();
    Answer::Choices(rows.iter().map(row).collect())
}
fn note(text: &str) -> Answer {
    Answer::DenyWith(text.into())
}
