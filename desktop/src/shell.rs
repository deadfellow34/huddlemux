//! What Windows shows of Ortak outside its window: the icon on the task bar says that
//! something runs, waits for the user or has failed, and its menu begins a chat. The
//! window can go to an icon beside the clock (`tray.rs`), and a key brings it from
//! everywhere (`summon.rs`).
//!
//! A thread of its own talks to the Explorer (`windows.rs`), so nothing here waits for
//! it. The rest is the same everywhere, and tests listen to the orders.
#[cfg(windows)]
mod icon;
#[cfg(windows)]
mod jump;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
mod startup;
mod summon;
mod tray;
#[cfg(windows)]
mod windows;
mod wishes;

use crate::{
    app::{App, Msg},
    stand::Stand,
};
use iced::Task;
use std::{path::PathBuf, sync::mpsc, time::Duration};
pub use wishes::Outside;

/// Whether this Ortak has what is told here. Tests and pictures show it everywhere.
pub(crate) const HERE: bool = cfg!(any(windows, test, feature = "visual-test"));
/// So long the end waits for Windows to take the icon away.
const FAREWELL: Duration = Duration::from_millis(500);

/// The state of all chats together. What needs the user first comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bar {
    #[default]
    Rests,
    /// Moves.
    Runs,
    /// Red until the chat was seen.
    Failed,
    /// Yellow.
    Waits,
}
/// What the thread is to do.
#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Order {
    /// The window whose icon it is.
    Window(isize),
    /// It comes back into view and has a new icon, which knows nothing of the state.
    Shown,
    Bar(Bar),
    /// The projects in the menu of the icon.
    Projects(Vec<PathBuf>),
    /// Only an explicit request to hide the window needs an immediate reply.
    /// Windows returns its number with `Event::Icon`.
    Icon {
        icon: Option<tray::Icon>,
        reply: Option<u64>,
    },
    /// Says something beside that icon: a title and a few words.
    Say(String, String),
    /// The key that brings the window. It is answered with `Event::Key`.
    Key(summon::Key),
    /// Takes everything away. What it holds is dropped then.
    End(mpsc::Sender<()>),
}
#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Event {
    /// The window is there, by its number.
    Window(isize),
    /// Which request to hide the window, and whether Windows took its icon.
    Icon(u64, bool),
    /// It could not be brought back.
    Lost,
    /// From the menu of that icon.
    Open,
    New,
    Quit,
    /// The setup of another version wants the window to end.
    Leave,
    /// The user puts the window beside the clock.
    Away,
    /// Whether Windows gave this key.
    Key(summon::Key, Option<summon::Refused>),
    /// It was pressed, and whether the window was in use then.
    Summoned(bool),
    /// Whether Windows is to start Ortak, and what it says to that.
    Start(bool),
    Starts(Result<bool, String>),
}
impl From<Event> for Msg {
    fn from(event: Event) -> Self {
        Self::Shell(event)
    }
}
type Line = Box<dyn Fn(Order) + Send>;

#[derive(Default)]
pub(crate) struct Shell {
    /// None in pictures, in most tests and on other systems.
    line: Option<Line>,
    bar: Bar,
    /// None until the settings were read.
    projects: Option<Vec<PathBuf>>,
    tray: tray::Tray,
    summon: summon::Summon,
}
impl Shell {
    /// Ends the thread. What it returns waits until the icon is gone.
    pub fn close(&mut self) -> impl FnOnce() + Send + 'static {
        let (gone, end) = mpsc::channel();
        self.order(Order::End(gone));
        let line = self.line.take();
        move || {
            if line.is_some() {
                let _ = end.recv_timeout(FAREWELL);
            }
        }
    }
    fn order(&self, order: Order) {
        if let Some(line) = &self.line {
            line(order)
        }
    }
}

impl App {
    #[cfg(not(windows))]
    pub(crate) fn open_shell(&mut self) -> Task<Msg> {
        Task::none()
    }
    #[cfg(windows)]
    pub(crate) fn open_shell(&mut self) -> Task<Msg> {
        if !crate::keep::real() {
            return Task::none();
        }
        let (tx, events) = iced::futures::channel::mpsc::unbounded();
        let tells = move |event| drop(tx.unbounded_send(event));
        self.shell.line = windows::start(tells);
        let events = if self.shell.line.is_some() {
            Task::run(events, Msg::Shell)
        } else {
            // The shell thread never started. Deliver this after first_look.
            Task::done(Event::Lost.into())
        };
        Task::batch([
            crate::veil::number().map(|n| Event::Window(n).into()),
            events,
            self.look_at_start(),
        ])
    }
    pub(crate) fn shell_event(&mut self, event: Event) -> Task<Msg> {
        match event {
            Event::Window(number) => {
                #[cfg(all(windows, not(any(test, feature = "visual-test"))))]
                crate::pulse::watch::begins(number);
                self.shell.order(Order::Window(number));
                Task::none()
            }
            Event::Key(key, refused) => {
                self.key_told(key, refused);
                Task::none()
            }
            Event::Summoned(front) => self.summoned(front),
            event => self.tray_event(event),
        }
    }
    /// Tells the task bar what has changed.
    pub(crate) fn tell_shell(&mut self) {
        self.tell_tray();
        self.tell_key();
        let bar = self.bar();
        if std::mem::replace(&mut self.shell.bar, bar) != bar {
            self.shell.order(Order::Bar(bar))
        }
        // The window of a server leaves the menu to the others.
        let recent = &self.prefs.recent;
        if self.ready && !self.is_far() && self.shell.projects.as_ref() != Some(recent) {
            self.shell.projects = Some(recent.clone());
            self.shell.order(Order::Projects(recent.clone()))
        }
    }
    fn bar(&self) -> Bar {
        // A server that is started for a test runs for the whole day and does not count.
        let of = |said: crate::waiting::Said| match said.row.stand {
            Stand::Waits => Bar::Waits,
            Stand::Failed => Bar::Failed,
            Stand::Runs => Bar::Runs,
            Stand::Ready => Bar::Rests,
        };
        let rank = |bar: &Bar| *bar as u8;
        let all = self.in_window().into_iter().map(of);
        all.max_by_key(rank).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
