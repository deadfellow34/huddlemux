//! Chats of several messages: what the providers are told about modes, plans, stops
//! and later instructions, and what the window hears of them. The programs are
//! replaced by one that plays the scenes of a test.
#![cfg(unix)]
use huddlemux_core::{
    agents::Roster,
    chat::Chat,
    connection::Connection,
    engine::Engine,
    hud::Hud,
    json::{self, Value},
    mode::Mode,
    picture::Picture,
    stream::{Answer, Ask, Event, Sink, Steering},
};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
mod branch;
mod chores;
mod claude;
mod codex;
mod live;
mod next;
mod orders;
mod persona;
mod quota;
mod steer;
mod stop;
mod stored;
mod text;

/// Far more than any step here takes, also on a busy computer.
const LIMIT: Duration = Duration::from_secs(60);

/// The home of the process that plays a test.
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap())
}

/// What the window of a test does and hears during one message.
#[derive(Default)]
struct Window {
    hud: Option<Hud>,
    text: String,
    /// Notices, modes and plans in the order they came.
    told: Vec<String>,
    /// The names in each list of commands.
    commands: Vec<String>,
    /// The points a copy of the chat can reach to, each instead of the one before.
    marks: Vec<String>,
    /// How new chats were named while their first turn ran.
    named: Vec<String>,
    /// What runs in the background, each time that it is told.
    chores: Vec<String>,
    /// The user ends these, each when this was written.
    ends: Vec<(&'static str, &'static str)>,
    /// Stops when this was written or this file is there.
    stop_at: Option<&'static str>,
    stop_with: Option<PathBuf>,
    /// Stops when the provider says that so much of the context is used.
    stop_full: Option<u64>,
    /// The user picks these modes, each when this was written.
    picks: Vec<(&'static str, Mode)>,
    /// Send when this text was written or the tool with this ID is running.
    directions: Vec<(&'static str, &'static str)>,
    /// Files attached to the next direction.
    pictures: Vec<Picture>,
    /// IDs of tools still running at each acknowledgement.
    accepted_during: Vec<String>,
    /// Shows questions and plans, and says yes to a card for the whole session.
    asks: bool,
    start: Option<Instant>,
}
impl Sink for Window {
    fn state(&mut self) -> &mut Hud {
        self.hud.as_mut().unwrap()
    }
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
        // A scene can wait until something has reached the window.
        fs::write(home().join("heard"), &self.text).unwrap()
    }
    fn event(&mut self, e: Event) {
        match e {
            Event::Mode(mode) => self
                .told
                .push(format!("mode {}", mode.map_or("?", Mode::name))),
            Event::Notice(text) => {
                fs::write(home().join("noticed"), &text).unwrap();
                self.told.push(text)
            }
            Event::Proposal(text) => self.told.push(format!("plan {text}")),
            Event::Standing(list) => {
                for q in list {
                    let labels = q.options.iter().map(|o| o.label.as_str());
                    let words: Vec<_> = std::iter::once(q.text.as_str()).chain(labels).collect();
                    self.told.push(format!("asks {}", words.join(" ")))
                }
            }
            Event::Failure(f) => self.told.push(format!("failure {}", f.code)),
            Event::Commands(list) => {
                let names: Vec<_> = list.iter().map(|c| c.name.as_str()).collect();
                self.commands.push(names.join(" "))
            }
            Event::Chores(rows) => {
                let titles: Vec<_> = rows.iter().map(|c| c.title.as_str()).collect();
                self.chores.push(titles.join(" "))
            }
            Event::Session(id) => self.named.push(id),
            Event::Mark(mark) => self.marks.push(match mark {
                Some(mark) => format!("{} {}", mark.id, mark.at.unwrap_or_default()),
                None => "none".into(),
            }),
            _ => {}
        }
    }
    fn take_mode(&mut self) -> Option<Mode> {
        let next = self.picks.first()?;
        let due = self.text.contains(next.0);
        due.then(|| self.picks.remove(0).1)
    }
    fn steering(&mut self, state: Steering) {
        self.told.push(format!("{state:?}"));
        if state == Steering::Accepted {
            let active = &self.hud.as_ref().unwrap().progress.active;
            self.accepted_during.extend(active.keys().cloned());
            // Shows between which words it was read.
            self.push("|")
        }
    }
    fn take_direction(&mut self) -> Option<String> {
        let next = self.directions.first()?;
        let due = self.text.contains(next.0)
            || self
                .hud
                .as_ref()
                .unwrap()
                .progress
                .active
                .contains_key(next.0);
        due.then(|| self.directions.remove(0).1.into())
    }
    fn take_direction_with_pictures(&mut self) -> Option<(String, Vec<Picture>)> {
        let text = self.take_direction()?;
        Some((text, std::mem::take(&mut self.pictures)))
    }
    fn take_end(&mut self) -> Option<String> {
        let next = self.ends.first()?;
        let due = self.text.contains(next.0);
        due.then(|| self.ends.remove(0).1.into())
    }
    fn questions(&self) -> bool {
        self.asks
    }
    fn ask(&mut self, ask: &Ask, _: &mut dyn FnMut() -> bool) -> Answer {
        self.told.push(format!("card {}", ask.action));
        if self.asks {
            Answer::Session
        } else {
            Answer::Deny
        }
    }
    fn cancelled(&self) -> bool {
        assert!(self.start.is_none_or(|at| at.elapsed() < LIMIT), "too long");
        self.stop_at.is_some_and(|text| self.text.contains(text))
            || self.stop_with.as_ref().is_some_and(|file| file.exists())
            || self.stop_full.is_some()
                && self
                    .hud
                    .as_ref()
                    .is_some_and(|h| h.context == self.stop_full)
    }
}

/// One chat and its home, where nothing of this computer is read or changed.
struct Stage {
    engine: Engine,
    chat: Chat,
    window: Window,
    /// Sub-agents that come along with the next message.
    crew: Roster,
    home: PathBuf,
}
impl Stage {
    /// Runs the calling test again in a process that knows only its own home. The
    /// outer one gets None.
    fn new(test: &str, connection: Connection, play: &str) -> Option<Self> {
        if std::env::var_os("ORTAK_STAGE").is_none() {
            assert!(json::parse(play.as_bytes()).is_some(), "{play}");
            perform(test, play);
            return None;
        }
        let home = home();
        let chat = Chat::at(connection, home.join("proje"), None).unwrap();
        Some(Self {
            engine: Engine::default(),
            chat,
            window: Window::default(),
            crew: Roster::default(),
            home,
        })
    }
    fn send(&mut self, text: &str) -> Result<(), String> {
        let mut hud = Hud::new(&self.chat, &Default::default());
        hud.progress.agents = std::mem::take(&mut self.crew);
        self.window = Window {
            hud: Some(hud),
            start: Some(Instant::now()),
            stop_at: self.window.stop_at.take(),
            stop_with: self.window.stop_with.take(),
            stop_full: self.window.stop_full.take(),
            picks: std::mem::take(&mut self.window.picks),
            directions: std::mem::take(&mut self.window.directions),
            pictures: std::mem::take(&mut self.window.pictures),
            ends: std::mem::take(&mut self.window.ends),
            asks: self.window.asks,
            ..Default::default()
        };
        let own = huddlemux_core::system::own().unwrap();
        let end = self
            .engine
            .send(&mut self.chat, &own, text, &mut self.window);
        (self.window.stop_at, self.window.stop_with) = (None, None);
        self.window.stop_full = None;
        end
    }
    /// Sends with these settings, and nothing may go wrong.
    fn run(&mut self, mode: Mode, plan: bool) -> &Window {
        (self.chat.mode, self.chat.plan) = (mode, plan);
        self.send("dene").unwrap();
        &self.window
    }
    fn file(&self, name: &str) -> String {
        fs::read_to_string(self.home.join(name)).unwrap_or_default()
    }
    /// The messages to the provider that contain a word.
    fn wire(&self, word: &str) -> Vec<String> {
        let wire = self.file("wire");
        let lines = wire.lines().filter(|line| line.contains(word));
        lines.map(str::to_owned).collect()
    }
    /// How often the provider was started.
    fn starts(&self) -> usize {
        self.file("argv").lines().count()
    }
    /// What the lock file of the only session says.
    fn trace(&self) -> String {
        let locks = self.home.join(".huddlemux/locks");
        let mut files = fs::read_dir(locks).unwrap();
        let text = fs::read_to_string(files.next().unwrap().unwrap().path()).unwrap();
        assert!(files.next().is_none());
        text
    }
}
fn perform(test: &str, play: &str) {
    struct Home(PathBuf);
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let home = std::env::temp_dir().join(format!("ortak-mode-{}-{n}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let home = Home(home.canonicalize().unwrap());
    for dir in ["proje", "bin"] {
        fs::create_dir(home.0.join(dir)).unwrap()
    }
    fs::write(home.0.join("play"), play).unwrap();
    let peer = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mode_peer.py");
    for program in ["codex", "claude"] {
        symlink(&peer, home.0.join("bin").join(program)).unwrap()
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env_clear()
        .env("HOME", &home.0)
        .env("PATH", format!("{}/bin:/usr/bin:/bin", home.0.display()))
        .env("ORTAK_STAGE", "1")
        .current_dir(home.0.join("proje"))
        .status()
        .unwrap();
    assert!(status.success());
}
/// One part of a message to the provider, as it was written.
fn part(line: &str, path: &[&str]) -> String {
    let v = json::parse(line.as_bytes()).unwrap();
    path.iter().fold(&v, |v: &Value<'_>, key| &v[key]).encode()
}
