//! A terminal that lives: a program, the screen it writes on, and the threads between them.
//! What is typed goes to the program without a way through the app, and the app hears only
//! that there is something new.
use super::{
    colors::Colors,
    flow::Flow,
    pty::{self, Program, Session},
};
use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    grid::{Dimensions, Scroll},
    term::{Config, Osc52, Term, TermMode},
};
use std::{
    io::Read,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;

/// Lines above the screen that can be scrolled to.
pub(super) const HISTORY: usize = 5000;
/// Until the window has said how large it is, and after which nobody waits for it.
const FIRST: Duration = Duration::from_millis(700);
/// One read, and how many of them wait for the screen.
const PART: usize = 64 * 1024;
const PARTS: usize = 4;
/// So much may wait for a program that does not read.
const MOST: usize = 4 * 1024 * 1024;
/// A program that writes nothing for so long waits for a line, if its cursor stands behind
/// something. After the longer time it does not matter where the cursor stands.
const QUIET: Duration = Duration::from_millis(300);
const PATIENCE: Duration = Duration::from_secs(5);
/// What was written before the end may take so long to come onto the screen.
const LAST: Duration = Duration::from_millis(400);
/// The largest text that a program may offer for the clipboard, and the longest name.
const OFFER: usize = 256 * 1024;
const NAME: usize = 80;

pub(super) type Screen = Term<Ear>;

/// A line that is written into the terminal as soon as the program waits for one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Typed {
    pub line: String,
    /// With Enter behind it. Only for a button that says so.
    pub runs: bool,
}
impl Typed {
    fn bytes(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = self.line.replace(|c: char| c.is_control(), " ").into();
        if self.runs {
            bytes.push(b'\r')
        }
        bytes
    }
}
/// How it ended.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum End {
    Code(i32),
    /// It has never begun, or nobody knows what became of it.
    Failed(String),
}
/// What a program has said that does not stand on its screen.
#[derive(Clone, Debug, Default)]
pub(super) struct Said {
    pub title: String,
    /// A text that it wants in the clipboard. The user decides.
    pub offer: Option<Arc<str>>,
    pub end: Option<End>,
}
/// Everything beside the screen itself, so that the screen can reach it while it is written.
pub(super) struct Wire {
    id: u64,
    to: mpsc::Sender<Vec<u8>>,
    /// Bytes that the program has not taken yet.
    waiting: AtomicUsize,
    /// Counts everything new.
    news: AtomicU64,
    /// Somebody looks at the screen all the time and needs no message.
    watched: AtomicBool,
    /// A message is on its way already.
    told: AtomicBool,
    wake: UnboundedSender<u64>,
    said: Mutex<Said>,
    colors: Mutex<Colors>,
    size: Mutex<Size>,
    sized: Condvar,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Size {
    pub columns: u16,
    pub rows: u16,
    /// Pixels of a cell, for programs that ask.
    pub cell: (u16, u16),
    known: bool,
}
impl Size {
    pub fn new(columns: u16, rows: u16, cell: (u16, u16)) -> Self {
        Self {
            columns: columns.clamp(2, 1000),
            rows: rows.clamp(1, 500),
            cell,
            known: true,
        }
    }
}
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows.into()
    }
    fn screen_lines(&self) -> usize {
        self.rows.into()
    }
    fn columns(&self) -> usize {
        self.columns.into()
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|broken| broken.into_inner())
}
/// A name without signs that would move something, and not longer than anybody reads.
fn plain(name: &str) -> String {
    let name = name.chars().filter(|c| !c.is_control()).take(NAME);
    name.collect::<String>().trim().to_owned()
}

impl Wire {
    fn send(&self, bytes: Vec<u8>) {
        if bytes.is_empty() || lock(&self.said).end.is_some() {
            return;
        }
        let count = bytes.len();
        // A program that does not read would let this grow without an end.
        if self.waiting.fetch_add(count, SeqCst) + count > MOST || self.to.send(bytes).is_err() {
            self.waiting.fetch_sub(count, SeqCst);
        }
    }
    /// The app has to look, whoever watches.
    fn tell(&self) {
        self.news.fetch_add(1, SeqCst);
        if !self.told.swap(true, SeqCst) {
            // Without an app there is nobody to tell.
            let _ = self.wake.send(self.id);
        }
    }
    /// The screen has changed.
    fn changed(&self) {
        self.news.fetch_add(1, SeqCst);
        if !self.watched.load(SeqCst) && !self.told.swap(true, SeqCst) {
            let _ = self.wake.send(self.id);
        }
    }
}
/// What the screen tells while it is written. The lock of the screen is held here.
pub(super) struct Ear(Arc<Wire>);
impl EventListener for Ear {
    fn send_event(&self, event: Event) {
        let wire = &self.0;
        match event {
            Event::PtyWrite(text) => wire.send(text.into_bytes()),
            Event::ColorRequest(n, answer) => {
                let color = lock(&wire.colors).at(n);
                wire.send(answer(color).into_bytes())
            }
            Event::TextAreaSizeRequest(answer) => {
                let size = *lock(&wire.size);
                let size = WindowSize {
                    num_lines: size.rows,
                    num_cols: size.columns,
                    cell_width: size.cell.0,
                    cell_height: size.cell.1,
                };
                wire.send(answer(size).into_bytes())
            }
            Event::Title(name) => {
                lock(&wire.said).title = plain(&name);
                wire.tell()
            }
            Event::ResetTitle => {
                lock(&wire.said).title.clear();
                wire.tell()
            }
            // Never written without a yes.
            Event::ClipboardStore(_, text) if !text.is_empty() && text.len() <= OFFER => {
                lock(&wire.said).offer = Some(text.into());
                wire.tell()
            }
            // What the user has copied is nobody's business. The screen does not even ask,
            // see `config`.
            _ => {}
        }
    }
}
/// The words of the system go into the log, they say nothing to the user.
fn failed(why: String) -> String {
    log::warn!("terminal: {why}");
    "Terminal başlatılamadı.".into()
}
fn config() -> Config {
    Config {
        scrolling_history: HISTORY,
        osc52: Osc52::OnlyCopy,
        ..Config::default()
    }
}

pub(super) struct Live {
    pub id: u64,
    wire: Arc<Wire>,
    term: Mutex<Screen>,
    /// Who holds it is next at the screen. Without it a program that writes much would take
    /// the screen again before the window has had a look.
    next: Mutex<()>,
    pty: Mutex<Option<Arc<Session>>>,
    /// Nobody here can see which programs run in it.
    blind: AtomicBool,
    /// The user has typed something into it.
    used: AtomicBool,
    closed: AtomicBool,
    /// When the program has written last.
    heard: Mutex<Option<Instant>>,
    /// A line that waits for the program.
    typed: Mutex<Option<Typed>>,
}
impl Live {
    fn new(id: u64, wake: UnboundedSender<u64>) -> (Arc<Self>, mpsc::Receiver<Vec<u8>>) {
        let (to, orders) = mpsc::channel();
        let size = Size {
            known: false,
            ..Size::new(80, 24, (8, 18))
        };
        let wire = Arc::new(Wire {
            id,
            to,
            waiting: AtomicUsize::new(0),
            news: AtomicU64::new(0),
            watched: AtomicBool::new(false),
            told: AtomicBool::new(false),
            wake,
            said: Mutex::default(),
            colors: Mutex::new(Colors::of(crate::theme::Ink::new(true))),
            size: Mutex::new(size),
            sized: Condvar::new(),
        });
        let live = Self {
            id,
            term: Mutex::new(Term::new(config(), &size, Ear(wire.clone()))),
            next: Mutex::default(),
            wire,
            pty: Mutex::default(),
            blind: AtomicBool::new(false),
            used: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            heard: Mutex::default(),
            typed: Mutex::default(),
        };
        (Arc::new(live), orders)
    }
    /// Starts the program that `make` finds. That may take a while and is done elsewhere.
    pub fn start(
        id: u64,
        wake: UnboundedSender<u64>,
        typed: Option<Typed>,
        make: impl FnOnce() -> Result<Program, String> + Send + 'static,
    ) -> Arc<Self> {
        let (live, orders) = Self::new(id, wake);
        // Reserve the terminal before another button or keystroke can reach it.
        if let Some(typed) = typed {
            live.line(typed);
        }
        let own = live.clone();
        let runs = move || {
            if let Err(why) = own.runs(make, orders) {
                own.ends(End::Failed(why))
            }
        };
        if let Err(e) = thread::Builder::new().name("terminal".into()).spawn(runs) {
            live.ends(End::Failed(failed(e.to_string())))
        }
        live
    }
    /// A screen without a program, for tests and pictures.
    #[cfg(any(test, feature = "visual-test"))]
    pub fn still(id: u64, columns: u16, rows: u16, written: &[u8]) -> Arc<Self> {
        let (wake, _) = tokio::sync::mpsc::unbounded_channel();
        let (live, orders) = Self::new(id, wake);
        // Nobody reads what is typed, and nothing fails because of it.
        std::mem::forget(orders);
        live.resize(Size::new(columns, rows, (8, 18)));
        live.write_screen(written);
        live
    }
    #[cfg(any(test, feature = "visual-test"))]
    pub fn write_screen(&self, bytes: &[u8]) {
        let mut flow = Flow::default();
        flow.takes(bytes.to_vec(), || self.term());
        self.wire.changed()
    }
    /// The text in view, for tests.
    #[cfg(test)]
    pub fn shown(&self) -> String {
        let term = self.term();
        let (mut text, back) = (String::new(), term.grid().display_offset() as i32);
        for row in 0..term.screen_lines() as i32 {
            let cells = &term.grid()[alacritty_terminal::index::Line(row - back)];
            let cells = cells.into_iter().map(|cell| cell.c);
            text += cells.collect::<String>().trim_end();
            text.push('\n')
        }
        text.trim_end().to_owned()
    }
    /// Until the program has ended. Runs on a thread of its own, which writes to it.
    fn runs(
        self: &Arc<Self>,
        make: impl FnOnce() -> Result<Program, String>,
        orders: mpsc::Receiver<Vec<u8>>,
    ) -> Result<(), String> {
        let program = make()?;
        self.blind.store(program.blind, SeqCst);
        let size = self.first_size();
        let pty = Arc::new(pty::open(&program, size.columns, size.rows).map_err(failed)?);
        *lock(&self.pty) = Some(pty.clone());
        // It may have got another size, or been closed, while it was started.
        let now = *lock(&self.wire.size);
        if now != size {
            // The program goes on with the old size.
            let _ = pty.resize(now.columns, now.rows);
        }
        if self.closed.load(SeqCst) {
            let pty = pty.clone();
            thread::spawn(move || pty.end());
        }
        let done = self.listens(&pty);
        let own = self.clone();
        let waits = pty.clone();
        thread::spawn(move || {
            let end = match waits.wait_checked() {
                Ok(code) => End::Code(code),
                Err(error) => {
                    log::warn!("terminal exit status: {error}");
                    End::Failed("Terminalin çıkış kodu alınamadı.".into())
                }
            };
            // The last words may still be on their way. Somebody else may hold the terminal
            // open, so this has an end.
            let _ = done.recv_timeout(LAST);
            own.ends(end)
        });
        while let Ok(bytes) = orders.recv() {
            // The end sends an empty one.
            if bytes.is_empty() || pty.write(&bytes).is_err() {
                break;
            }
            self.wire.waiting.fetch_sub(bytes.len(), SeqCst);
        }
        Ok(())
    }
    /// The size of the place where it is shown, if that is known soon.
    fn first_size(&self) -> Size {
        let size = lock(&self.wire.size);
        let waits = |size: &mut Size| !size.known && !self.closed.load(SeqCst);
        let waited = self.wire.sized.wait_timeout_while(size, FIRST, waits);
        *waited.unwrap_or_else(|broken| broken.into_inner()).0
    }
    /// Brings what the program writes onto the screen. Says when nothing comes any more.
    fn listens(self: &Arc<Self>, pty: &Arc<Session>) -> mpsc::Receiver<()> {
        let (tx, parts) = mpsc::sync_channel::<Vec<u8>>(PARTS);
        let (over, done) = mpsc::channel();
        let from = pty.output();
        thread::spawn(move || {
            let Ok(mut from) = from else { return };
            let mut part = vec![0; PART];
            while let Ok(n @ 1..) = from.read(&mut part) {
                if tx.send(part[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let own = self.clone();
        thread::spawn(move || {
            own.reads(&parts);
            let _ = over.send(());
        });
        done
    }
    fn reads(&self, parts: &mpsc::Receiver<Vec<u8>>) {
        let mut flow = Flow::default();
        let mut first = None;
        loop {
            // A program may hold its changes back until all of them can be shown at once.
            let held = flow.until();
            let types = lock(&self.typed).is_some().then(|| Instant::now() + QUIET);
            let until = [held, types].into_iter().flatten().min();
            let part = match until {
                Some(until) => parts.recv_timeout(until.saturating_duration_since(Instant::now())),
                None => parts.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match part {
                Ok(part) => {
                    first.get_or_insert_with(Instant::now);
                    *lock(&self.heard) = Some(Instant::now());
                    flow.takes(part, || self.term());
                    self.wire.changed()
                }
                Err(RecvTimeoutError::Timeout) => {
                    if held.is_some_and(|held| held <= Instant::now()) {
                        flow.lets_go(&mut self.term());
                        self.wire.changed()
                    }
                    self.types(first)
                }
                Err(RecvTimeoutError::Disconnected) => {
                    // EOF may arrive before a synchronized update's closing marker.
                    if flow.until().is_some() {
                        flow.lets_go(&mut self.term());
                        self.wire.changed()
                    }
                    return;
                }
            }
        }
    }
    /// Writes the line that waits, when the program waits for one too.
    fn types(&self, first: Option<Instant>) {
        let quiet = lock(&self.heard).is_some_and(|heard| heard.elapsed() >= QUIET);
        let behind = self.term().grid().cursor.point.column.0 > 0;
        let long = first.is_some_and(|first| first.elapsed() >= PATIENCE);
        if quiet
            && (behind || long)
            && let Some(typed) = lock(&self.typed).take()
        {
            self.wire.send(typed.bytes())
        }
    }
    fn ends(&self, end: End) {
        let _ = self.wire.to.send(Vec::new());
        lock(&self.wire.said).end.get_or_insert(end);
        *lock(&self.pty) = None;
        self.wire.tell()
    }

    pub fn term(&self) -> MutexGuard<'_, Screen> {
        let _next = lock(&self.next);
        lock(&self.term)
    }
    pub fn mode(&self) -> TermMode {
        *self.term().mode()
    }
    pub fn said(&self) -> MutexGuard<'_, Said> {
        lock(&self.wire.said)
    }
    pub fn over(&self) -> bool {
        self.said().end.is_some()
    }
    pub fn used(&self) -> bool {
        self.used.load(SeqCst)
    }
    /// What a person types. It brings the end of the text back into view.
    pub fn keys(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.used.store(true, SeqCst);
        // A delayed command with Enter must never execute the user's own input.
        *lock(&self.typed) = None;
        let mut term = self.term();
        term.selection = None;
        term.scroll_display(Scroll::Bottom);
        drop(term);
        self.wire.changed();
        self.wire.send(bytes)
    }
    /// An answer that nobody has typed, such as where the mouse is.
    pub fn answer(&self, bytes: Vec<u8>) {
        self.wire.send(bytes)
    }
    /// Writes a line as if it was typed, as soon as the program is ready for it.
    pub fn line(&self, typed: Typed) {
        self.used.store(true, SeqCst);
        // Held until the line is kept, so that the first words of the program cannot come in
        // between and miss it.
        let heard = lock(&self.heard);
        match *heard {
            None => *lock(&self.typed) = Some(typed),
            Some(_) => self.wire.send(typed.bytes()),
        }
    }
    pub fn resize(&self, new: Size) {
        let old = std::mem::replace(&mut *lock(&self.wire.size), new);
        self.wire.sized.notify_all();
        if (old.columns, old.rows) == (new.columns, new.rows) {
            return;
        }
        self.term().resize(new);
        let pty = lock(&self.pty).clone();
        if let Some(pty) = pty {
            // The program goes on with the old size, and the next change tries again.
            let _ = pty.resize(new.columns, new.rows);
        }
        self.wire.changed()
    }
    pub fn paint(&self, colors: Colors) {
        *lock(&self.wire.colors) = colors
    }
    /// Counts everything that is new on the screen.
    pub fn news(&self) -> u64 {
        self.wire.news.load(SeqCst)
    }
    /// Whether somebody looks at the screen by himself.
    pub fn watch(&self, on: bool) {
        self.wire.watched.store(on, SeqCst)
    }
    /// The app has heard, and wants to hear of the next thing.
    pub fn heard(&self) {
        self.wire.told.store(false, SeqCst)
    }
    /// Something runs in it that would be stopped. When nobody can ask, the screen has to say
    /// it: while a program works, its cursor mostly stands at the beginning of an empty line.
    pub fn busy(&self) -> bool {
        if self.over() {
            return false;
        }
        if self.blind.load(SeqCst) {
            let new = lock(&self.heard).is_some_and(|at| at.elapsed() < Duration::from_secs(1));
            let term = self.term();
            let screen = term.mode().contains(TermMode::ALT_SCREEN);
            return self.used() && (new || screen || term.grid().cursor.point.column.0 == 0);
        }
        let pty = lock(&self.pty).clone();
        pty.is_some_and(|pty| pty.busy())
    }
    /// Ends the program and all it has started. The receiver hears when that is done.
    pub fn close(self: &Arc<Self>) -> mpsc::Receiver<()> {
        self.closed.store(true, SeqCst);
        self.wire.sized.notify_all();
        let (tx, done) = mpsc::channel();
        let own = self.clone();
        thread::spawn(move || {
            let pty = lock(&own.pty).clone();
            if let Some(pty) = pty {
                pty.end();
                let until = Instant::now() + Duration::from_secs(3);
                while !own.over() && Instant::now() < until {
                    thread::sleep(Duration::from_millis(10))
                }
            }
            let _ = tx.send(());
        });
        done
    }
}

#[cfg(test)]
mod tests;
