//! A compositor that comes back after its graphics card has let go of it.
//!
//! This file is not part of iced. When the driver of a card is reset or replaced, wgpu calls
//! the device lost: from then on each call on it does nothing, and nobody is told. The loop
//! of iced takes what `present` gives then for a passing error and asks for the next frame,
//! for ever. The window keeps its last picture while the program behind it goes on.
//!
//! [`Compositor`] stands around the one of the card. When a frame shows that the device is
//! gone, it lets go of the surface, builds everything anew for the same window and gives the
//! window a new renderer. The loop of iced takes part without knowing: after `Lost` it asks
//! for a new surface, and after `Outdated` it draws the frame once more.
use crate::core::{Color, Rectangle};
use crate::fallback::{self, Renderer};
use crate::graphics;
use crate::graphics::Compositor as _;
use crate::graphics::compositor::{Display, Information, SurfaceError, Window};
use crate::graphics::{Settings, Shell, Viewport};

use std::any::Any;
use std::borrow::Cow;
use std::cell::Cell;
use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, mpsc};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

mod health;
pub use health::Pace;
use health::{Health, Patience};

/// How a device went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The driver was reset or replaced, or the card is gone.
    Lost,
    /// The card has no memory left.
    Full,
    /// For seconds there was no room for a new frame.
    Silent,
    /// A call on it ended in a panic that says nothing of the card.
    Panic,
}

/// What happens to the picture of a window, for whoever keeps a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The device is gone. The window keeps its last picture for now.
    Broke(Why),
    /// Building it anew did not work, for this reason. It is tried again.
    Failed(String),
    /// The window draws again.
    Repaired {
        /// Since the device was gone.
        took: Duration,
        /// How often it was tried before it worked.
        tries: u32,
        /// The card that draws now.
        card: String,
    },
}

static HEARS: OnceLock<fn(&Event)> = OnceLock::new();

/// From now on `hears` is told of each event. It is called where the window is drawn and must
/// not take long. Only the first one counts.
pub fn listen(hears: fn(&Event)) {
    let _ = HEARS.set(hears);
}
fn tell(event: &Event) {
    match HEARS.get() {
        Some(hears) => hears(event),
        None => log::warn!("{event:?}"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Outside,
    Startup,
    Frame,
}
thread_local!(static SCOPE: Cell<Scope> = const { Cell::new(Scope::Outside) });
static AT_WORK: AtomicBool = AtomicBool::new(false);

/// Whether the window waits for its card at this moment. For another thread that finds the
/// window standing still.
pub fn at_work() -> bool {
    AT_WORK.load(Ordering::Relaxed)
}

/// Whether this thread is performing a guarded graphics operation.
pub fn guarded() -> bool {
    SCOPE.get() != Scope::Outside
}
/// A hook runs before unwinding, and is not called again if a panic is
/// propagated. Only known graphics failures are handled during startup.
pub fn handles(payload: &(dyn Any + Send)) -> bool {
    match SCOPE.get() {
        Scope::Outside => false,
        Scope::Frame => true,
        Scope::Startup => startup_failure(&words(payload)),
    }
}
fn startup_failure(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.starts_with("wgpu error:")
        || lower.contains("device is lost")
        || lower.contains("device lost")
        || lower == "out of memory"
        || lower == "not enough memory left."
}
fn guard<T>(act: impl FnOnce() -> T) -> Result<T, Box<dyn Any + Send>> {
    in_scope(Scope::Frame, act)
}
fn in_scope<T>(
    scope: Scope,
    act: impl FnOnce() -> T,
) -> Result<T, Box<dyn Any + Send>> {
    let before = SCOPE.replace(scope);
    AT_WORK.store(true, Ordering::Relaxed);
    let result = catch_unwind(AssertUnwindSafe(act));
    AT_WORK.store(before != Scope::Outside, Ordering::Relaxed);
    SCOPE.set(before);
    if result.is_err() {
        // Text is prepared for the card with the fonts at hand. They are as good as before.
        graphics::text::font_system().clear_poison();
    }
    result
}

/// A driver may reject a pipeline before the first compositor even exists.
/// Treat that as a failed adapter so the next backend can still start. Never
/// leave the thread in a guarded state while the future is suspended.
pub(crate) async fn initial<T>(
    work: impl Future<Output = Result<T, graphics::Error>>,
) -> Result<T, graphics::Error> {
    let mut work = pin!(work);
    std::future::poll_fn(|cx| {
        match in_scope(Scope::Startup, || work.as_mut().poll(cx)) {
            Ok(poll) => poll,
            Err(payload) => {
                let why = words(&*payload);
                if !startup_failure(&why) {
                    std::panic::resume_unwind(payload);
                }
                tell(&Event::Failed(why.clone()));
                Poll::Ready(Err(graphics::Error::BackendError(why)))
            }
        }
    })
    .await
}
/// What a panic said.
fn words(payload: &(dyn Any + Send)) -> String {
    let text = payload.downcast_ref::<String>().map(String::as_str);
    let text = text.or_else(|| payload.downcast_ref::<&str>().copied());
    text.unwrap_or("panic").trim().to_owned()
}
/// What wgpu says of a device that is gone. While something is made on it or a size is set it
/// keeps quiet, and says only at the first use that this "is invalid" or "not configured".
const GONE: [&str; 6] = [
    "device is lost",
    "device lost",
    "is invalid",
    "invalid surface",
    "not configured",
    "wait for gpu",
];
/// What a panic says of the card. wgpu gives no other word of a loss from some of its calls.
fn reason(payload: &(dyn Any + Send)) -> Why {
    let said = words(payload).to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| said.contains(word));
    if says(&["memory"]) {
        Why::Full
    } else if says(&GONE) {
        Why::Lost
    } else {
        Why::Panic
    }
}

/// A device that is gone and has no successor yet.
#[derive(Debug)]
struct Fault {
    since: Instant,
    /// Attempts since the last picture, including devices that never drew.
    total: u32,
    /// Attempts to replace the most recent device.
    tries: u32,
    next: Instant,
    /// Nothing was wrong with it. The first card is looked for.
    looks: bool,
    /// Why it could not be built anew so far, each reason once.
    told: Vec<String>,
}

/// A renderer that needs no card.
pub trait Standin {
    /// One for these settings.
    fn standin(settings: &Settings) -> Self;
}
#[cfg(feature = "tiny-skia")]
impl Standin for iced_tiny_skia::Renderer {
    fn standin(settings: &Settings) -> Self {
        Self::new(settings.default_font, settings.default_text_size)
    }
}
/// A drawing that can be begun without a card. A widget keeps what it has drawn, and has to
/// find it as one for the card when the card is back.
pub trait Loose {
    /// An empty one.
    fn loose(bounds: Rectangle) -> Self;
}
#[cfg(all(feature = "wgpu-bare", feature = "geometry"))]
impl Loose for iced_wgpu::geometry::Frame {
    fn loose(bounds: Rectangle) -> Self {
        Self::new(bounds)
    }
}

/// A compositor whose card can be reached in more than one way, as with Vulkan and DirectX.
pub trait Ways: graphics::Compositor {
    /// One that draws in any other way than this one.
    fn by_another<W: Window + Clone>(
        settings: Settings,
        window: W,
        shell: Shell,
        than: &str,
    ) -> impl Future<Output = Result<Self, graphics::Error>>;
}
#[cfg(feature = "wgpu-bare")]
impl Ways for iced_wgpu::window::Compositor {
    async fn by_another<W: Window + Clone>(
        settings: Settings,
        window: W,
        shell: Shell,
        than: &str,
    ) -> Result<Self, graphics::Error> {
        use iced_wgpu::{Settings, wgpu::Backends, window::compositor};
        let mut settings = Settings::from(settings);
        let than = Backends::from_comma_list(&than.to_lowercase());
        settings.backends = Backends::all() - than;
        Ok(compositor::new(settings, window, shell).await?)
    }
}

/// The compositor `A` of a card, built anew each time its device is gone. Without a card at
/// the start it is `B`, for which nothing of this happens.
pub struct Compositor<A, B>
where
    A: graphics::Compositor,
    B: graphics::Compositor,
{
    /// Nothing while the card is gone.
    inner: Option<fallback::Compositor<A, B>>,
    settings: Settings,
    shell: Shell,
    /// How long things take.
    pub pace: Pace,
    /// The card that it began with, and the way in which that was reached.
    card: (String, String),
    /// How often a device went. What a window has of another age has to go as well.
    age: u32,
    fault: Option<Fault>,
    /// A replacement is only known to work when it presents a frame.
    pending: Option<(Fault, String)>,
    /// `Lost` was given. The next surface that is asked for takes the place of another one.
    asked: bool,
    /// What is on its way out, and since when.
    leaving: Vec<(Instant, mpsc::Receiver<()>)>,
    health: Health,
}

/// The surface of a window. It is empty while the window waits for a new one.
#[derive(Debug)]
pub struct Surface<S> {
    inner: Option<S>,
    age: u32,
    size: (u32, u32),
    outdated: u32,
}

/// What belongs to a device that is gone, in the order in which it goes.
struct Old<A: graphics::Compositor> {
    _surface: Option<A::Surface>,
    _renderer: Option<A::Renderer>,
    _compositor: Option<A>,
}

/// Drops something of a card. That can wait for the card for seconds and can end in a panic,
/// so it happens beside the window. What comes back hears of the end.
fn away<T: Send + 'static>(old: T) -> (Instant, mpsc::Receiver<()>) {
    let (end, ended) = mpsc::channel();
    let drops = move || {
        let _ = catch_unwind(AssertUnwindSafe(move || drop(old)));
        let _ = end.send(());
    };
    // Without a thread to be had the closure is dropped here, and all that is in it.
    let _ = thread::Builder::new().name("graphics".into()).spawn(drops);
    (Instant::now(), ended)
}
/// Outside of a browser the card answers within the call.
fn at_once<T>(work: impl Future<Output = T>) -> Option<T> {
    let mut context = Context::from_waker(Waker::noop());
    match pin!(work).poll(&mut context) {
        Poll::Ready(result) => Some(result),
        Poll::Pending => None,
    }
}

type Inks<A, B> = Renderer<
    <A as graphics::Compositor>::Renderer,
    <B as graphics::Compositor>::Renderer,
>;
type Sheet<A, B> = fallback::Surface<
    <A as graphics::Compositor>::Surface,
    <B as graphics::Compositor>::Surface,
>;

impl<A, B> Compositor<A, B>
where
    A: Ways + Send + 'static,
    A::Renderer: Send + 'static,
    A::Surface: Send + 'static,
    B: graphics::Compositor,
    B::Renderer: Standin,
{
    /// Whether all is drawn without a card.
    fn plain(&self) -> bool {
        matches!(self.inner, Some(fallback::Compositor::Secondary(_)))
    }
    /// The next surface that is asked for takes the place of another one.
    fn asks(&mut self) -> SurfaceError {
        self.asked = true;
        SurfaceError::Lost
    }
    /// Lets go of what a window has of the card, and of the device itself with `whole`.
    fn leaves(
        &mut self,
        renderer: Option<&mut Inks<A, B>>,
        surface: Option<&mut Surface<Sheet<A, B>>>,
        whole: bool,
    ) {
        let standin = || Renderer::Blank(B::Renderer::standin(&self.settings));
        let renderer = renderer.map(|ink| mem::replace(ink, standin()));
        let surface = surface.and_then(|surface| surface.inner.take());
        let old = Old::<A> {
            _surface: match surface {
                Some(fallback::Surface::Primary(surface)) => Some(surface),
                _ => None,
            },
            _renderer: match renderer {
                Some(Renderer::Primary(renderer)) => Some(renderer),
                _ => None,
            },
            _compositor: match whole.then(|| self.inner.take()).flatten() {
                Some(fallback::Compositor::Primary(inner)) => Some(inner),
                _ => None,
            },
        };
        self.leaving.push(away(old));
    }
    /// Everything of the device goes, and a new one comes with one of the next frames. Without
    /// a reason nothing was wrong with it, and the first card is looked for.
    fn renews(
        &mut self,
        renderer: Option<&mut Inks<A, B>>,
        surface: Option<&mut Surface<Sheet<A, B>>>,
        why: Option<Why>,
    ) {
        self.health.breaks(why, &self.pace, self.pending.is_some());
        if let Some(why) = why {
            tell(&Event::Broke(why));
        }
        let next = Instant::now() + self.pace.wait(self.health.repairs);
        // If a rebuilt device failed before its first frame, the outage
        // never ended. In particular, do not renew the same-card deadline.
        let mut fault = self
            .pending
            .take()
            .map(|(fault, _)| fault)
            .unwrap_or_else(|| Fault {
                since: Instant::now(),
                total: 0,
                tries: 0,
                next,
                looks: why.is_none(),
                told: vec![],
            });
        fault.tries = 0;
        fault.next = next;
        fault.looks &= why.is_none();
        self.fault = Some(fault);
        self.leaves(renderer, surface, true);
        self.age += 1;
        // Other windows let go of their parts with their next frame.
        self.shell.request_redraw();
    }
    /// The device is gone, for this reason.
    fn breaks(
        &mut self,
        why: Why,
        renderer: Option<&mut Inks<A, B>>,
        surface: Option<&mut Surface<Sheet<A, B>>>,
    ) {
        self.renews(renderer, surface, Some(why));
        // The end of the program does not have to wait for the card, which goes by itself now.
        assert!(
            self.health.panics <= self.pace.most,
            "the graphics card failed {} times in a row",
            self.health.panics
        );
    }
    /// Everything anew for this window, or why not.
    fn build<W: Window + Clone>(
        &self,
        fault: &Fault,
        window: &W,
        (width, height): (u32, u32),
    ) -> Result<(A, A::Surface), String> {
        let another = self.health.another(fault.tries);
        let built = guard(|| {
            let (settings, shell) = (self.settings, self.shell.clone());
            let (window, there) = (window.clone(), window.clone());
            let inner = if another {
                at_once(A::by_another(settings, there, shell, &self.card.1))
            } else {
                let display = window.clone();
                at_once(A::with_backend(settings, display, there, shell, None))
            };
            let mut inner = inner
                .ok_or("no answer")?
                .map_err(|error| error.to_string())?;
            let card = inner.information().adapter;
            let other = card != self.card.0 && self.health.other.is_none();
            if other && fault.since.elapsed() < self.pace.same_card {
                return Err(format!("only {card}"));
            }
            let surface = inner.create_surface(window, width, height);
            Ok((inner, surface))
        });
        built.unwrap_or_else(|payload| Err(words(&*payload)))
    }
    /// The device that is gone gets its successor, when its time has come.
    fn repair<W: Window + Clone>(
        &mut self,
        window: &W,
        size: (u32, u32),
    ) -> Option<Sheet<A, B>> {
        let mut fault = self.fault.take()?;
        if Instant::now() < fault.next {
            self.fault = Some(fault);
            thread::sleep(self.pace.rest);
            return None;
        }
        fault.tries += 1;
        fault.total = fault.total.saturating_add(1);
        match self.build(&fault, window, size) {
            Ok((inner, surface)) => {
                let adapter = inner.information().adapter;
                let first = adapter == self.card.0;
                self.health.renewed(first, &self.pace);
                self.inner = Some(fallback::Compositor::Primary(inner));
                self.pending = Some((fault, adapter));
                Some(fallback::Surface::Primary(surface))
            }
            Err(why) => {
                let wait = self.pace.wait(self.health.repairs + fault.tries);
                fault.next = Instant::now() + wait;
                // A card can stay away for minutes, and a record has room for few lines.
                if fault.told.len() < 5 && !fault.told.contains(&why) {
                    tell(&Event::Failed(why.clone()));
                    fault.told.push(why);
                }
                self.fault = Some(fault);
                None
            }
        }
    }
    /// A surface of the card that is there. When it cannot be made the device has to go.
    fn sheet<W: Window + Clone>(
        &mut self,
        window: W,
        (width, height): (u32, u32),
    ) -> Option<Sheet<A, B>> {
        let plain = self.plain();
        let inner = self.inner.as_mut()?;
        let makes = || inner.create_surface(window, width, height);
        if plain {
            return Some(makes());
        }
        guard(makes)
            .map_err(|payload| self.breaks(reason(&*payload), None, None))
            .ok()
    }
    /// A surface for a window that has lost its own, or none yet.
    fn successor<W: Window + Clone>(
        &mut self,
        window: W,
        size: (u32, u32),
    ) -> Option<Sheet<A, B>> {
        let Pace { rest, leave, .. } = self.pace;
        self.leaving.retain(|(since, ended)| {
            let there = Err(mpsc::RecvTimeoutError::Timeout);
            since.elapsed() < leave && ended.recv_timeout(rest) == there
        });
        if !self.leaving.is_empty() {
            return None;
        }
        if self.inner.is_none() {
            return self.repair(&window, size);
        }
        // Only the surface was lost, or another window has had everything built anew.
        self.sheet(window, size)
    }
    /// What the loop of iced hears of a frame that took so long, or why the device has to go.
    fn end_of_frame(
        &mut self,
        end: thread::Result<Result<(), SurfaceError>>,
        took: Duration,
    ) -> Result<Result<(), SurfaceError>, Why> {
        let end = end.map_err(|payload| reason(&*payload))?;
        if end.is_ok()
            && let Some((fault, card)) = self.pending.take()
            && (!fault.looks || card == self.card.0)
        {
            if card == self.card.0 {
                self.health.other = None;
            }
            tell(&Event::Repaired {
                took: fault.since.elapsed(),
                tries: fault.total,
                card,
            });
        }
        // Without room DirectX goes on after a second. The others give up the frame.
        let late = took >= self.pace.slow;
        match end {
            Ok(()) if !late => self.health.picture(&self.pace),
            Ok(()) | Err(SurfaceError::Timeout) => {
                if self.health.waited(&self.pace) {
                    return Err(Why::Silent);
                }
            }
            Err(SurfaceError::Outdated) => {}
            Err(SurfaceError::Lost)
                if self.health.misses < self.pace.silent =>
            {
                self.health.misses += 1;
            }
            Err(SurfaceError::OutOfMemory) => return Err(Why::Full),
            Err(_) => return Err(Why::Lost),
        }
        Ok(end)
    }
}

impl<A, B> graphics::Compositor for Compositor<A, B>
where
    A: Ways + Send + 'static,
    A::Renderer: Send + 'static,
    A::Surface: Send + 'static,
    B: graphics::Compositor,
    B::Renderer: Standin,
{
    type Renderer = Inks<A, B>;
    type Surface = Surface<Sheet<A, B>>;

    async fn with_backend(
        settings: Settings,
        display: impl Display + Clone,
        compatible_window: impl Window + Clone,
        shell: Shell,
        backend: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        let inner = fallback::Compositor::with_backend(
            settings,
            display,
            compatible_window,
            shell.clone(),
            backend,
        )
        .await?;
        let Information { adapter, backend } = inner.information();
        Ok(Self {
            inner: Some(inner),
            settings,
            shell,
            pace: Pace::default(),
            card: (adapter, backend),
            age: 0,
            fault: None,
            pending: None,
            asked: false,
            leaving: vec![],
            health: Health::default(),
        })
    }

    fn create_renderer(&self) -> Self::Renderer {
        let blank = || Renderer::Blank(B::Renderer::standin(&self.settings));
        match &self.inner {
            Some(inner) if self.plain() => inner.create_renderer(),
            // What stands in the way now is found once more with the first frame.
            Some(inner) => guard(|| inner.create_renderer())
                .unwrap_or_else(|_payload| blank()),
            None => blank(),
        }
    }

    fn create_surface<W: Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        // When the device goes just now, the window still has a renderer of it.
        let age = self.age;
        let again = mem::take(&mut self.asked);
        let inner = if again || self.inner.is_none() {
            self.successor(window, (width, height))
        } else {
            // The first one of a window.
            self.sheet(window, (width, height))
        };
        Surface {
            inner,
            age,
            size: (width, height),
            outdated: 0,
        }
    }

    fn configure_surface(
        &mut self,
        surface: &mut Self::Surface,
        width: u32,
        height: u32,
    ) {
        if surface.size != (width, height) {
            surface.size = (width, height);
            surface.outdated = 0;
        }
        let plain = self.plain();
        let (Some(inner), Some(there)) = (&mut self.inner, &mut surface.inner)
        else {
            return;
        };
        if plain {
            inner.configure_surface(there, width, height);
        } else if surface.age == self.age
            && let Err(payload) =
                guard(|| inner.configure_surface(there, width, height))
        {
            // The renderer goes with the next frame.
            self.breaks(reason(&*payload), None, Some(surface));
        }
    }

    fn load_font(&mut self, font: Cow<'static, [u8]>) {
        if let Some(inner) = &mut self.inner {
            inner.load_font(font);
        } else {
            graphics::text::font_system()
                .write()
                .expect("Write to font system")
                .load_font(font);
        }
    }

    fn information(&self) -> Information {
        match &self.inner {
            Some(inner) => inner.information(),
            None => Information {
                adapter: self.card.0.clone(),
                backend: self.card.1.clone(),
            },
        }
    }

    fn present(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), SurfaceError> {
        let plain = self.plain();
        if surface.age != self.age {
            // All of it is of a device that is gone.
            self.leaves(Some(renderer), Some(surface), false);
        }
        let (Some(inner), Some(there)) = (&mut self.inner, &mut surface.inner)
        else {
            return Err(self.asks());
        };
        if let Renderer::Blank(_) = renderer {
            // A card that has just come back can be gone again, or have no memory left.
            return Err(match guard(|| inner.create_renderer()) {
                Ok(new) => {
                    *renderer = new;
                    SurfaceError::Outdated
                }
                Err(payload) => {
                    let why = reason(&*payload);
                    self.breaks(why, Some(renderer), Some(surface));
                    self.asks()
                }
            });
        }
        let draws = || {
            inner.present(
                renderer,
                there,
                viewport,
                background_color,
                on_pre_present,
            )
        };
        if plain {
            return draws();
        }
        let start = Instant::now();
        let end = guard(draws);
        // A genuine resize changes the size. Repeated reconfiguration
        // of the same size with no picture means the surface is stuck.
        if matches!(end, Ok(Err(SurfaceError::Outdated))) {
            surface.outdated += 1;
            if surface.outdated >= self.pace.silent {
                self.breaks(Why::Lost, Some(renderer), Some(surface));
                return Err(self.asks());
            }
        } else {
            surface.outdated = 0;
        }
        match self.end_of_frame(end, start.elapsed()) {
            Ok(Ok(())) if self.health.other.is_some_and(Patience::over) => {
                self.renews(Some(renderer), Some(surface), None);
                Err(self.asks())
            }
            Ok(Err(SurfaceError::Lost)) => {
                self.leaves(None, Some(surface), false);
                Err(self.asks())
            }
            Ok(end) => end,
            Err(why) => {
                self.breaks(why, Some(renderer), Some(surface));
                Err(self.asks())
            }
        }
    }

    fn screenshot(
        &mut self,
        renderer: &mut Self::Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        let size = viewport.physical_size();
        let empty = vec![0; size.width as usize * size.height as usize * 4];
        match (&mut self.inner, &renderer) {
            (None, _) | (_, Renderer::Blank(_)) => empty,
            (Some(inner), _) => {
                guard(|| inner.screenshot(renderer, viewport, background_color))
                    .unwrap_or(empty)
            }
        }
    }
}
