//! The thread that has the browser. The window sends it orders and hears news; the pages
//! themselves are in page.rs. It ends the browser when the window lets go of it.
use super::{
    element::{Element, Mark},
    faults::Faults,
    find::Found,
    keys::Key,
    launch::Browser,
    page::{Hand, Page},
    socket::{self, Mouth, Said},
};
use crate::mosaic::Mosaic;
use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use image::RgbaImage;
use std::{
    net::TcpStream,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// How large the page is and how much of the screen it gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// In points of the page.
    pub size: (u32, u32),
    /// It behaves like a phone or a tablet.
    pub mobile: bool,
    /// Points of the window for one of the page.
    pub zoom: f32,
    /// Pixels of the screen for one point of the window.
    pub scale: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Down,
    Up,
}
/// The place of the pointer in points of the page, with the keys that are held.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub held: u8,
    /// The left button is down, so the page may be selecting or dragging.
    pub drags: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// An address that may be opened.
    Go(String),
    /// The user has said yes to this host.
    Allow(String),
    /// One page back or on.
    Walk(bool),
    Reload,
    Stop,
    View(View),
    Move(Spot),
    Press(Press, Button, u8, Spot),
    /// The wheel, in points of the page. Down and to the right is positive.
    Wheel(Spot, f32, f32),
    Key(Key),
    Type(String),
    /// The marked words, which a cut takes away as well.
    Copy(bool),
    /// Which element stands there.
    Look(f32, f32),
    Take(f32, f32),
    Shot,
    /// Yes or no to a question of the page.
    Answer(bool),
    /// Nobody sees the page now, or somebody does again.
    Rest(bool),
    End,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// No browser is on this computer, or none that may be used.
    Missing,
    /// There is one, but it did not start.
    Stuck,
    /// It was there and is gone.
    Gone,
    /// It ended because nobody looked for a while.
    Rested,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    Window,
    Download,
    Program,
    Files,
}
#[derive(Clone, Debug)]
pub enum News {
    /// A new picture lies ready.
    Picture,
    Place {
        url: String,
        back: bool,
        forward: bool,
    },
    Loads(bool),
    /// Another document: what the last one said is over.
    Fresh,
    /// The page did not come. The word is that of the browser.
    Failed(String),
    /// The page wants to leave for an address nobody has said yes to.
    Leaves(String),
    Blocked(Blocked),
    Faults(Faults),
    /// A question of the page: whether it can be answered with no, and its words.
    Asks(bool, String),
    Asked,
    /// How the pointer looks over the page now.
    Hand(Hand),
    Over(Option<Mark>),
    Taken(Box<Element>, Option<Arc<RgbaImage>>),
    Shot(Option<Arc<RgbaImage>>),
    Copied(String),
    Crashed,
    Ended(Why),
}
/// A picture of the page, and the size of the page in it.
#[derive(Clone, Debug)]
pub struct Picture {
    pub mosaic: Mosaic,
    pub view: (f32, f32),
}
/// The newest picture. An old one that nobody has fetched is not needed any more.
type Slot = Arc<Mutex<Option<Picture>>>;
/// So much of what the browser says may wait. Then nobody listens to it for a while, and
/// a page that never stops talking fills no memory.
const MOST: usize = 32_000_000;
/// What both threads and the window know of each other.
#[derive(Default)]
struct Load {
    waiting: AtomicUsize,
    /// It is over, however much still waits.
    over: AtomicBool,
}
impl Load {
    fn over(&self) -> bool {
        self.over.load(Relaxed)
    }
    fn full(&self) -> bool {
        self.waiting.load(Relaxed) > MOST
    }
}
enum In {
    Order(Order),
    Said(String),
    Ping(Vec<u8>),
    Gone,
}
#[derive(Clone)]
pub struct Line(mpsc::Sender<In>);
impl Line {
    /// Nobody listens after the end, and then nothing is left to do.
    pub fn send(&self, order: Order) {
        let _ = self.0.send(In::Order(order));
    }
    /// One that ends nowhere, to look at what is sent.
    #[cfg(any(test, feature = "visual-test"))]
    pub fn sample() -> (Self, Box<dyn Fn() -> Vec<Order>>) {
        let (tx, rx) = mpsc::channel();
        let all = move || {
            let order = |said| match said {
                In::Order(order) => Some(order),
                _ => None,
            };
            rx.try_iter().filter_map(order).collect()
        };
        (Self(tx), Box::new(all))
    }
}
/// What a page needs of the world around it. Tests have one without a browser.
pub trait Port {
    fn send(&mut self, words: String);
    fn tell(&mut self, news: News);
    fn show(&mut self, picture: Picture);
}
struct Real {
    mouth: Mouth<TcpStream>,
    /// The connection is broken.
    lost: bool,
    out: UnboundedSender<News>,
    slot: Slot,
}
impl Port for Real {
    fn send(&mut self, words: String) {
        self.lost |= self.mouth.text(&words).is_err()
    }
    fn tell(&mut self, news: News) {
        let _ = self.out.unbounded_send(news);
    }
    fn show(&mut self, picture: Picture) {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        // The window was told about the one that waits, and finds this one instead.
        if slot.replace(picture).is_none() {
            drop(slot);
            self.tell(News::Picture)
        }
    }
}

pub struct Engine {
    pub line: Line,
    slot: Slot,
    load: Arc<Load>,
    thread: Option<JoinHandle<()>>,
    /// The orders that a test has not looked at yet.
    #[cfg(test)]
    pub sent: Option<Box<dyn Fn() -> Vec<Order>>>,
}
impl Engine {
    /// Starts one of the browsers of this computer. It opens the first page as soon as it
    /// gets the order.
    #[cfg(not(test))]
    pub fn start(view: View) -> (Self, UnboundedReceiver<News>) {
        #[cfg(feature = "visual-test")]
        let find = || {
            super::find::for_tests()
                .into_iter()
                .chain(super::find::all())
                .collect()
        };
        #[cfg(not(feature = "visual-test"))]
        let find = super::find::all;
        Self::with(view, None, find)
    }
    /// A test of the window begins no program of this computer.
    #[cfg(test)]
    pub fn start(_: View) -> (Self, UnboundedReceiver<News>) {
        let (line, sent) = Line::sample();
        let mut engine = Self::sample(line, None);
        engine.sent = Some(sent);
        (engine, unbounded().1)
    }
    /// `base`: another place for the folder of the browser, for tests.
    pub(super) fn with(
        view: View,
        base: Option<PathBuf>,
        find: impl FnOnce() -> Vec<Found> + Send + 'static,
    ) -> (Self, UnboundedReceiver<News>) {
        let (tx, rx) = mpsc::channel();
        let (out, news) = unbounded();
        let slot = Slot::default();
        let load = Arc::new(Load::default());
        let (own, ears, all) = (slot.clone(), tx.clone(), load.clone());
        let work = move || {
            let why = run((&find(), base), view, (&rx, ears, &all), &out, own);
            // Whoever still listens to the browser is done as well.
            all.over.store(true, Relaxed);
            let _ = out.unbounded_send(News::Ended(why));
        };
        let thread = thread::Builder::new().name("preview".into()).spawn(work);
        let engine = Self {
            line: Line(tx),
            slot,
            load,
            thread: thread.ok(),
            #[cfg(test)]
            sent: None,
        };
        (engine, news)
    }
    pub fn picture(&self) -> Option<Picture> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        slot.take()
    }
    fn ends(&self) {
        self.load.over.store(true, Relaxed);
        self.line.send(Order::End)
    }
    /// Lets the browser end. The answer waits for that, but not for long.
    pub fn close(mut self) -> impl FnOnce() + Send + 'static {
        self.ends();
        let thread = self.thread.take();
        move || {
            let end = Instant::now() + Duration::from_secs(4);
            let Some(thread) = thread else { return };
            while !thread.is_finished() && Instant::now() < end {
                thread::sleep(Duration::from_millis(20))
            }
        }
    }
    #[cfg(any(test, feature = "visual-test"))]
    pub fn sample(line: Line, picture: Option<Picture>) -> Self {
        Self {
            line,
            slot: Arc::new(Mutex::new(picture)),
            load: Arc::default(),
            thread: None,
            #[cfg(test)]
            sent: None,
        }
    }
}
/// Dropped without a word, it ends as well.
impl Drop for Engine {
    fn drop(&mut self) {
        self.ends()
    }
}

type Ears = socket::Ear<std::io::BufReader<TcpStream>>;
fn open(
    found: &Found,
    base: Option<&Path>,
    scale: f32,
) -> Result<(Browser, Ears, Mouth<TcpStream>), String> {
    let browser = Browser::start(found, base, scale)?;
    let (ear, mouth) =
        socket::connect(browser.port, &browser.path).map_err(|e| format!("no connection: {e}"))?;
    Ok((browser, ear, mouth))
}
fn listen(mut ear: Ears, to: mpsc::Sender<In>, load: &Load) {
    loop {
        while load.full() && !load.over() {
            thread::sleep(Duration::from_millis(2))
        }
        let said = match ear.next() {
            Ok(Said::Text(words)) => In::Said(words),
            Ok(Said::Ping(bytes)) => In::Ping(bytes),
            Ok(Said::Closed) | Err(_) => In::Gone,
        };
        if let In::Said(words) = &said {
            load.waiting.fetch_add(words.len(), Relaxed);
        }
        let over = matches!(said, In::Gone) || load.over();
        if to.send(said).is_err() || over {
            return;
        }
    }
}
fn run(
    (found, base): (&[Found], Option<PathBuf>),
    view: View,
    (rx, ears, load): (&mpsc::Receiver<In>, mpsc::Sender<In>, &Arc<Load>),
    out: &UnboundedSender<News>,
    slot: Slot,
) -> Why {
    if found.is_empty() {
        return Why::Missing;
    }
    let opened = found
        .iter()
        .find_map(|one| match open(one, base.as_deref(), view.scale) {
            Ok(all) => Some(all),
            Err(why) => {
                log::warn!("preview: {} did not start: {why}", one.name);
                None
            }
        });
    let Some((browser, ear, mouth)) = opened else {
        return Why::Stuck;
    };
    let hears = thread::Builder::new().name("preview-ear".into());
    let all = load.clone();
    if hears.spawn(move || listen(ear, ears, &all)).is_err() {
        return Why::Stuck;
    }
    let port = Real {
        mouth,
        lost: false,
        out: out.clone(),
        slot,
    };
    let mut page = Page::new(port, view);
    page.begin();
    let why = serve(&mut page, rx, load);
    page.farewell();
    browser.end();
    why
}
fn serve(page: &mut Page<Real>, rx: &mpsc::Receiver<In>, load: &Load) -> Why {
    loop {
        let wait = page.next().map_or(Duration::from_secs(20), |at| {
            at.saturating_duration_since(Instant::now())
        });
        match rx.recv_timeout(wait) {
            Ok(In::Order(Order::End)) | Err(RecvTimeoutError::Disconnected) => return Why::Gone,
            Ok(In::Order(order)) => page.order(order, Instant::now()),
            Ok(In::Said(words)) => {
                load.waiting.fetch_sub(words.len(), Relaxed);
                page.heard(&words, Instant::now())
            }
            Ok(In::Ping(bytes)) => page.port().lost |= page.port().mouth.pong(&bytes).is_err(),
            Ok(In::Gone) => return Why::Gone,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if page.port().lost || page.over() || load.over() {
            return Why::Gone;
        }
        if !page.tick(Instant::now()) {
            return Why::Rested;
        }
    }
}
