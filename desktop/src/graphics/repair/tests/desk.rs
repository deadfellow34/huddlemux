//! A graphics card that does what a test wants of it, and a window that draws with it.
use super::super::*;
use iced::{Color, Size, window::raw_window_handle as handle};
use iced_renderer::{
    fallback::{self, Renderer},
    graphics::{
        self, Compositor as _, Shell, Viewport,
        compositor::{Display, Information, SurfaceError, Window},
        error::Reason,
        text::font_system,
    },
    recover::{self, Pace, Standin, guarded},
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) const GEFORCE: &str = "GeForce";
pub(super) const WITHOUT: &str = "Basic Render Driver";
pub(super) const SLOW: Duration = Duration::from_millis(40);
/// The two ways to the card, as Vulkan and DirectX are.
pub(super) const FIRST: &str = "first";
pub(super) const OTHER: &str = "other";

/// How a frame ends on a card that is there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Frame {
    Fine,
    /// The device is gone, and everything after it on the same device ends so as well.
    Gone,
    /// The same, in the middle of a frame.
    Breaks,
    /// The font system is in use when it happens.
    BreaksInText,
    /// A panic with these words. The device is gone as well.
    Says(&'static str),
    Late,
    /// There was no room for a second, and it is drawn nevertheless.
    Slow,
    SurfaceOnly,
    Outdated,
}
#[derive(Debug, Default)]
pub(super) struct World {
    /// What the next frames do. After them all is fine.
    pub(super) frames: VecDeque<Frame>,
    /// What each frame does while the card is reached in the first way.
    pub(super) first: Option<Frame>,
    /// A different adapter reached by the other backend.
    pub(super) alternative: Option<&'static str>,
    /// With these words the next renderers and the next surfaces cannot be made.
    pub(super) inks: VecDeque<&'static str>,
    pub(super) sheets: VecDeque<&'static str>,
    /// What the next cards are when everything is built anew. After them it is the first one.
    pub(super) cards: VecDeque<Result<&'static str, &'static str>>,
    /// When a device was asked for.
    pub(super) asked: Vec<Instant>,
    pub(super) devices: u32,
    gone: Vec<u32>,
    /// The device of each part that lives now, and whether it is a surface.
    pub(super) parts: Vec<(u32, bool)>,
    /// The most surfaces that lived at once.
    pub(super) most: usize,
    /// How long a surface takes to go.
    pub(super) slow: Duration,
    /// The threads on which something of a device that is gone was dropped.
    pub(super) dropped: Vec<Option<String>>,
    pub(super) resize_breaks: bool,
    /// The computer has no card at all.
    pub(super) none: bool,
    /// Some drivers fail inside pipeline creation before the first frame.
    pub(super) startup: Option<&'static str>,
    pub(super) startup_handled: bool,
    /// It cannot be reached in the first way any more.
    pub(super) barred: bool,
    /// The screen is off. A new surface has room for so many pictures, and nobody takes them.
    pub(super) dark: Option<u32>,
}
pub(super) type Shared = Arc<Mutex<World>>;
thread_local! {
    pub(super) static WORLD: RefCell<Shared> = RefCell::default();
    /// What the window was told of its card.
    static HEARD: RefCell<Vec<Event>> = RefCell::default();
}

/// Something that belongs to a device: the card itself, a renderer or a surface.
pub(super) struct Part {
    world: Shared,
    device: u32,
    surface: bool,
}
impl Part {
    fn of(world: &Shared, device: u32, surface: bool) -> Self {
        let mut w = world.lock().unwrap();
        w.parts.push((device, surface));
        w.most = w.most.max(w.parts.iter().filter(|part| part.1).count());
        drop(w);
        Self {
            world: world.clone(),
            device,
            surface,
        }
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        let slow = self.world.lock().unwrap().slow;
        if self.surface {
            thread::sleep(slow)
        }
        let mut w = self.world.lock().unwrap();
        let here = (self.device, self.surface);
        let at = w.parts.iter().position(|part| *part == here).unwrap();
        w.parts.remove(at);
        if w.gone.contains(&self.device) {
            let name = thread::current().name().map(str::to_owned);
            w.dropped.push(name)
        }
    }
}

pub(super) struct Card {
    part: Part,
    name: &'static str,
    way: &'static str,
}
impl Card {
    fn reached(way: &'static str) -> Result<Self, graphics::Error> {
        let world = WORLD.with(|w| w.borrow().clone());
        let mut w = world.lock().unwrap();
        w.asked.push(Instant::now());
        let default = if way == OTHER {
            w.alternative.unwrap_or(GEFORCE)
        } else {
            GEFORCE
        };
        let mut name = w.cards.pop_front().unwrap_or(Ok(default));
        // DirectX gives a new device for a card only when nothing of the old one is left.
        if w.parts.iter().any(|part| w.gone.contains(&part.0)) {
            name = Ok(WITHOUT)
        }
        if w.none || (w.barred && way == FIRST) {
            name = Err("no card")
        }
        let name = name.map_err(|why| graphics::Error::GraphicsAdapterNotFound {
            backend: "fake",
            reason: Reason::RequestFailed(why.into()),
        })?;
        w.devices += 1;
        let device = w.devices;
        drop(w);
        Ok(Self {
            part: Part::of(&world, device, false),
            name,
            way,
        })
    }
    /// A part of it, or a panic with the next of these words. The device is gone then.
    fn part(&self, surface: bool) -> Part {
        let mut w = self.part.world.lock().unwrap();
        let words = if surface { &mut w.sheets } else { &mut w.inks };
        if let Some(words) = words.pop_front() {
            w.gone.push(self.part.device);
            drop(w);
            std::panic::resume_unwind(Box::new(words))
        }
        drop(w);
        Part::of(&self.part.world, self.part.device, surface)
    }
}
impl recover::Ways for Card {
    async fn by_another<W: Window + Clone>(
        _: graphics::Settings,
        _: W,
        _: Shell,
        than: &str,
    ) -> Result<Self, graphics::Error> {
        Self::reached(if than == FIRST { OTHER } else { FIRST })
    }
}
impl graphics::Compositor for Card {
    type Renderer = Part;
    type Surface = Part;

    async fn with_backend(
        _: graphics::Settings,
        _: impl Display + Clone,
        _: impl Window + Clone,
        _: Shell,
        _: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        let failure = WORLD.with(|w| w.borrow().lock().unwrap().startup.take());
        if let Some(why) = failure {
            WORLD.with(|w| w.borrow().lock().unwrap().startup_handled = recover::handles(&why));
            panic!("{why}");
        }
        Self::reached(FIRST)
    }
    fn create_renderer(&self) -> Part {
        self.part(false)
    }
    fn create_surface<W: Window + Clone>(&mut self, _: W, _: u32, _: u32) -> Part {
        if let Some(room) = &mut self.part.world.lock().unwrap().dark {
            *room = 2
        }
        self.part(true)
    }
    fn configure_surface(&mut self, sheet: &mut Part, _: u32, _: u32) {
        assert_eq!(sheet.device, self.part.device);
        let breaks = std::mem::take(&mut self.part.world.lock().unwrap().resize_breaks);
        if breaks {
            self.part.world.lock().unwrap().gone.push(sheet.device);
            std::panic::resume_unwind(Box::new("resize"))
        }
    }
    fn information(&self) -> Information {
        Information {
            adapter: self.name.into(),
            backend: self.way.into(),
        }
    }
    fn present(
        &mut self,
        ink: &mut Part,
        sheet: &mut Part,
        _: &Viewport,
        _: Color,
        shown: impl FnOnce(),
    ) -> Result<(), SurfaceError> {
        let device = self.part.device;
        assert_eq!((ink.device, sheet.device), (device, device));
        assert!(guarded());
        let mut w = self.part.world.lock().unwrap();
        if w.gone.contains(&device) {
            return Err(SurfaceError::Other);
        }
        let mut frame = w.frames.pop_front().unwrap_or(Frame::Fine);
        if let Some(each) = w.first.filter(|_| self.way == FIRST) {
            frame = each
        }
        match &mut w.dark {
            Some(0) => frame = Frame::Late,
            Some(room) => *room -= 1,
            None => {}
        }
        use Frame::{Breaks, BreaksInText, Gone, Says};
        if matches!(frame, Gone | Breaks | BreaksInText | Says(_)) {
            w.gone.push(device)
        }
        drop(w);
        match frame {
            Frame::Fine | Frame::Slow => {
                if frame == Frame::Slow {
                    thread::sleep(SLOW)
                }
                shown();
                Ok(())
            }
            Frame::Gone => Err(SurfaceError::Other),
            // Like a panic, without its message in the test output.
            Frame::Breaks => std::panic::resume_unwind(Box::new("mapped")),
            Frame::BreaksInText => {
                let _held = font_system().write().unwrap();
                std::panic::resume_unwind(Box::new("mapped"))
            }
            Frame::Says(words) => std::panic::resume_unwind(Box::new(words.to_owned())),
            Frame::Late => Err(SurfaceError::Timeout),
            Frame::SurfaceOnly => Err(SurfaceError::Lost),
            Frame::Outdated => Err(SurfaceError::Outdated),
        }
    }
    fn screenshot(&mut self, _: &mut Part, _: &Viewport, _: Color) -> Vec<u8> {
        std::panic::resume_unwind(Box::new("mapped"))
    }
}

/// What draws without a card.
pub(super) struct Soft;
pub(super) struct Plain;
impl Standin for Plain {
    fn standin(_: &graphics::Settings) -> Self {
        Self
    }
}
impl graphics::Compositor for Soft {
    type Renderer = Plain;
    type Surface = u32;

    async fn with_backend(
        _: graphics::Settings,
        _: impl Display + Clone,
        _: impl Window + Clone,
        _: Shell,
        _: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        Ok(Self)
    }
    fn create_renderer(&self) -> Plain {
        Plain
    }
    fn create_surface<W: Window + Clone>(&mut self, _: W, _: u32, _: u32) -> u32 {
        0
    }
    fn configure_surface(&mut self, sheet: &mut u32, width: u32, _: u32) {
        *sheet = width
    }
    fn information(&self) -> Information {
        Information {
            adapter: "CPU".into(),
            backend: "soft".into(),
        }
    }
    fn present(
        &mut self,
        _: &mut Plain,
        sheet: &mut u32,
        _: &Viewport,
        _: Color,
        shown: impl FnOnce(),
    ) -> Result<(), SurfaceError> {
        assert!(!guarded());
        if *sheet == 0 {
            return Err(SurfaceError::Outdated);
        }
        shown();
        Ok(())
    }
    fn screenshot(&mut self, _: &mut Plain, _: &Viewport, _: Color) -> Vec<u8> {
        vec![1]
    }
}

#[derive(Clone)]
pub(super) struct Pane;
impl handle::HasWindowHandle for Pane {
    fn window_handle(&self) -> Result<handle::WindowHandle<'_>, handle::HandleError> {
        Err(handle::HandleError::Unavailable)
    }
}
impl handle::HasDisplayHandle for Pane {
    fn display_handle(&self) -> Result<handle::DisplayHandle<'_>, handle::HandleError> {
        Err(handle::HandleError::Unavailable)
    }
}

pub(super) type Whole = recover::Compositor<Card, Soft>;
/// A window with what iced keeps for it.
pub(super) struct Shown {
    pub(super) ink: Renderer<Part, Plain>,
    pub(super) sheet: recover::Surface<fallback::Surface<Part, u32>>,
}
impl Shown {
    /// The device that its renderer is of. None while it is a blank one.
    pub(super) fn device(&self) -> Option<u32> {
        match &self.ink {
            Renderer::Primary(part) => Some(part.device),
            _ => None,
        }
    }
}
pub(super) struct Desk {
    pub(super) world: Shared,
    pub(super) whole: Whole,
}
pub(super) fn view() -> Viewport {
    Viewport::with_physical_size(Size::new(8, 8), 1.)
}
impl Desk {
    /// The first start, as iced does it, with waits that a test can wait for.
    pub(super) fn new() -> Self {
        WORLD.with(|w| *w.borrow_mut() = Shared::default());
        Self::on(WORLD.with(|w| w.borrow().clone()))
    }
    pub(super) fn on(world: Shared) -> Self {
        recover::listen(|event| HEARD.with(|all| all.borrow_mut().push(event.clone())));
        let settings = graphics::Settings::default();
        let start = Whole::with_backend(settings, Pane, Pane, Shell::headless(), None);
        let mut start = std::pin::pin!(start);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let std::task::Poll::Ready(Ok(mut whole)) = start.as_mut().poll(&mut context) else {
            unreachable!()
        };
        whole.pace = Pace {
            rest: Duration::from_millis(4),
            again: Duration::from_millis(20),
            longest: Duration::from_millis(60),
            same_card: Duration::from_millis(150),
            apart: Duration::from_millis(400),
            leave: Duration::from_millis(500),
            silent: 3,
            room: 4,
            ..Pace::default()
        };
        Self { world, whole }
    }
    pub(super) fn opens(&mut self) -> Shown {
        let sheet = self.whole.create_surface(Pane, 8, 8);
        Shown {
            ink: self.whole.create_renderer(),
            sheet,
        }
    }
    /// One turn of the loop of iced, with its answers to each error. True when a picture came.
    pub(super) fn draws(&mut self, shown: &mut Shown) -> bool {
        let start = Instant::now();
        let mut came = false;
        let (ink, sheet) = (&mut shown.ink, &mut shown.sheet);
        let end = self
            .whole
            .present(ink, sheet, &view(), Color::BLACK, || came = true);
        match end {
            Ok(()) => assert!(came),
            Err(SurfaceError::Outdated) => self.whole.configure_surface(&mut shown.sheet, 8, 8),
            Err(SurfaceError::Lost) => shown.sheet = self.whole.create_surface(Pane, 8, 8),
            Err(SurfaceError::Timeout) => {}
            Err(e) => panic!("iced would go on for ever: {e:?}"),
        }
        // Whatever happens, the window hears the user in between. A busy computer needs some
        // time for the panics of these tests.
        assert!(start.elapsed() < Duration::from_secs(1));
        came
    }
    /// Until a picture comes again. Gives the turns it took.
    pub(super) fn comes_back(&mut self, shown: &mut Shown) -> u32 {
        for turn in 1..2000 {
            if self.draws(shown) {
                return turn;
            }
            thread::sleep(Duration::from_millis(1))
        }
        panic!("it stays frozen")
    }
    pub(super) fn next(&self, frames: impl IntoIterator<Item = Frame>) {
        self.world.lock().unwrap().frames.extend(frames)
    }
    pub(super) fn devices(&self) -> u32 {
        self.world.lock().unwrap().devices
    }
    /// So many pictures, one after the other.
    pub(super) fn pictures(&mut self, shown: &mut Shown, count: u32) {
        for _ in 0..count {
            assert!(self.draws(shown))
        }
    }
}
/// What was told since the last look.
pub(super) fn heard() -> Vec<Event> {
    HEARD.with(|all| all.take())
}
