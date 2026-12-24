//! The window comes into view when all of it can be seen. iced shows a window
//! before its first frame is drawn: on Windows as an empty white one, which then
//! gets its size, its colours and its chats one after the other. So Windows is
//! told to draw it out of sight until these have found their places.
use crate::app::{App, Msg};
use iced::{Subscription, Task, window};
use std::time::{Duration, Instant};

/// The longest wait for the list and the chat. What takes longer comes when the
/// window is in view, as everything did before.
const PATIENCE: Duration = Duration::from_millis(700);
/// How long a window that stands may wait for its frames.
const STILL: Duration = Duration::from_millis(250);
/// The first of these frames was drawn before the second one is asked for.
const FRAMES: u8 = 3;
const TICK: Duration = Duration::from_millis(40);

#[derive(Clone, Debug)]
pub enum Event {
    /// The window is there: out of sight, or in view if Windows would not hide it.
    Opened(bool),
    Frame,
    Tick,
}
impl From<Event> for Msg {
    fn from(event: Event) -> Self {
        Self::Veil(event)
    }
}
#[derive(Default)]
pub(crate) struct Veil {
    /// When the system could draw the window for the first time.
    opened: Option<Instant>,
    /// The colours of the system are known.
    themed: bool,
    /// Since when all of it stands, and the frames drawn after that.
    stands: Option<(Instant, u8)>,
}
impl Veil {
    /// Whether the window can come into view now.
    fn lifts(&mut self, stands: bool, frame: bool, now: Instant) -> bool {
        let Some(opened) = self.opened else {
            return false;
        };
        if !stands && now.duration_since(opened) < PATIENCE {
            self.stands = None;
            return false;
        }
        let (since, frames) = self.stands.get_or_insert((now, 0));
        *frames += u8::from(frame);
        *frames >= FRAMES || now.duration_since(*since) >= STILL
    }
}

impl App {
    /// Opens the window that was made hidden. `maximized` fills the screen.
    #[cfg(windows)]
    pub(crate) fn veiled(&mut self, maximized: bool) -> Task<Msg> {
        self.veil = Some(Veil::default());
        window::latest().and_then(move |id| {
            let hide = system::with(id, system::hide);
            hide.then(move |hidden| {
                let fill = if maximized {
                    window::maximize(id, true)
                } else {
                    Task::none()
                };
                fill.chain(window::set_mode(id, window::Mode::Windowed))
                    .chain(Task::done(Event::Opened(hidden).into()))
            })
        })
    }
    /// The same for one that was out of sight since Ortak was started.
    #[cfg(windows)]
    pub(crate) fn veiled_late(&mut self, maximized: bool) -> Task<Msg> {
        let open = self.veiled(maximized);
        // The colours were known long ago.
        self.system_theme(self.system_dark);
        open
    }
    /// The window has not got its first size yet.
    pub(crate) fn unopened(&self) -> bool {
        self.unseen() || self.veil.as_ref().is_some_and(|v| v.opened.is_none())
    }
    pub(crate) fn system_theme(&mut self, dark: bool) {
        self.system_dark = dark;
        if let Some(veil) = &mut self.veil {
            veil.themed = true
        }
    }
    pub(crate) fn veil_event(&mut self, event: Event) -> Task<Msg> {
        let now = Instant::now();
        let stands = self.ready
            && self.measured()
            && (self.is_far() || !self.scanning && !self.current().loading);
        let Some(veil) = &mut self.veil else {
            return Task::none();
        };
        match event {
            Event::Opened(false) => {
                self.veil = None;
                return self.look_at_window();
            }
            Event::Opened(true) => {
                veil.opened = Some(now);
                return self.look_at_window();
            }
            Event::Frame | Event::Tick => {}
        }
        let frame = matches!(event, Event::Frame);
        if !veil.lifts(stands && veil.themed, frame, now) {
            return Task::none();
        }
        self.veil = None;
        #[cfg(windows)]
        return window::latest()
            .and_then(|id| system::with(id, system::show))
            .discard();
        #[cfg(not(windows))]
        Task::none()
    }
    pub(crate) fn veil_subscription(&self) -> Option<Subscription<Msg>> {
        self.veil.as_ref()?.opened?;
        Some(Subscription::batch([
            window::frames().map(|_| Event::Frame.into()),
            iced::time::every(TICK).map(|_| Event::Tick.into()),
        ]))
    }
}

/// The number that Windows gives the window.
#[cfg(windows)]
pub(crate) fn number() -> Task<isize> {
    window::latest().and_then(|id| system::with(id, |number| number))
}
/// The few functions of Windows, named here as in app_icon.rs.
#[cfg(windows)]
mod system {
    use iced::{Task, window};
    use std::{ffi::c_void, thread, time::Duration};
    use window::raw_window_handle::RawWindowHandle;

    type Handle = *mut c_void;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(window: Handle, what: u32, value: *const c_void, size: u32)
        -> i32;
    }
    const DWMWA_CLOAK: u32 = 13;
    /// Nobody waits longer for the window, whatever stands still in Ortak.
    const ALARM: Duration = Duration::from_secs(2);

    pub fn with<T>(id: window::Id, act: fn(isize) -> T) -> Task<T>
    where
        T: Default + Send + 'static,
    {
        window::run(id, move |window| match window.window_handle() {
            Ok(handle) => match handle.as_raw() {
                RawWindowHandle::Win32(handle) => act(handle.hwnd.get()),
                _ => T::default(),
            },
            Err(_) => T::default(),
        })
    }
    fn cloak(window: isize, on: bool) -> bool {
        let on = i32::from(on);
        // SAFETY: the value is a BOOL that outlives the call. A window that is
        // gone, or that belongs to another program, only gives an error.
        let result = unsafe {
            DwmSetWindowAttribute(window as Handle, DWMWA_CLOAK, (&raw const on).cast(), 4)
        };
        result >= 0
    }
    /// Draws the window out of sight from now on. False when it cannot be done.
    pub fn hide(window: isize) -> bool {
        // Without the thread that brings it back in any case it is not hidden.
        let back = move || {
            thread::sleep(ALARM);
            cloak(window, false);
        };
        let alarm = thread::Builder::new().name("veil".into()).spawn(back);
        alarm.is_ok() && cloak(window, true)
    }
    pub fn show(window: isize) {
        cloak(window, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }
    #[test]
    fn it_waits_for_all_of_the_window_and_for_its_frames() {
        let start = Instant::now();
        let mut veil = Veil::default();
        // It is not even open.
        assert!(!veil.lifts(true, true, after(start, 5000)));
        veil.opened = Some(start);
        for ms in [10, 30, 50, 70] {
            assert!(!veil.lifts(false, true, after(start, ms)), "{ms}");
        }
        assert!(!veil.lifts(true, true, after(start, 80)));
        // Something moved once more.
        assert!(!veil.lifts(false, true, after(start, 90)));
        assert!(!veil.lifts(true, true, after(start, 100)));
        assert!(!veil.lifts(true, false, after(start, 105)));
        assert!(!veil.lifts(true, true, after(start, 110)));
        assert!(veil.lifts(true, true, after(start, 120)));
    }
    #[test]
    fn it_never_waits_long() {
        let start = Instant::now();
        // The list takes its time.
        let mut veil = Veil {
            opened: Some(start),
            ..Veil::default()
        };
        assert!(!veil.lifts(false, true, after(start, 690)));
        assert!(!veil.lifts(false, true, after(start, 710)));
        assert!(!veil.lifts(false, true, after(start, 720)));
        assert!(veil.lifts(false, true, after(start, 730)));
        // The system draws no frames.
        let mut veil = Veil {
            opened: Some(start),
            ..Veil::default()
        };
        assert!(!veil.lifts(true, false, after(start, 40)));
        assert!(!veil.lifts(true, false, after(start, 280)));
        assert!(veil.lifts(true, false, after(start, 300)));
    }
    #[test]
    fn the_app_lets_go_of_it_when_the_chats_are_there() {
        let (mut a, _) = App::new();
        assert!(a.veil_subscription().is_none());
        a.veil = Some(Veil::default());
        assert!(a.unopened() && a.veil_subscription().is_none());
        let _ = a.update(Event::Opened(true).into());
        assert!(!a.unopened() && a.veil_subscription().is_some());
        (a.ready, a.scanning) = (true, true);
        for _ in 0..5 {
            let _ = a.update(Event::Frame.into());
        }
        assert!(a.veil.is_some());
        a.scanning = false;
        let _ = a.update(Msg::System(iced::theme::Mode::Light));
        assert!(!a.system_dark);
        for _ in 0..3 {
            let _ = a.update(Event::Frame.into());
        }
        assert!(a.veil.is_none() && a.veil_subscription().is_none());
        // Where Windows cannot hide it, nothing waits.
        a.veil = Some(Veil::default());
        let _ = a.update(Event::Opened(false).into());
        assert!(a.veil.is_none());
    }
}
