//! Notifications of the system, for a user who is in another window: an answer
//! is ready, a turn failed, or Ortak waits for a decision.
//!
//! Toasts on Windows, Notification Center on macOS, the notification service of
//! the desktop on Linux. A thread of its own talks to them (`worker`), so nothing
//! here waits for the system or fails loudly; `Notifier::state` tells why a note
//! would not appear. When a note is due is the caller's decision.
mod chats;
#[cfg(feature = "visual-test")]
pub mod demo;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
pub(crate) mod text;
#[cfg(any(windows, test))]
mod toast;
#[cfg(windows)]
mod windows;
mod worker;

#[cfg(windows)]
use self::windows as system;
#[cfg(all(unix, not(target_os = "macos")))]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
use std::sync::Arc;
#[cfg(any(windows, target_os = "macos", test))]
use std::time::{SystemTime, UNIX_EPOCH};

/// What a note is about. One that waits for the user stays longer where the
/// system allows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ready,
    Failed,
    Waiting,
}
/// What a note lets the user do besides going to its chat. Only Windows shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Offer {
    #[default]
    Nothing,
    /// No, to the request.
    Refuse,
    /// Yes as well: the note shows all of what is asked.
    Decide,
    /// A field for the next message.
    Reply,
}
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub enum Act {
    Open,
    Refuse,
    Allow,
    Reply(String),
}
/// The turn and the request a note is about.
pub type About = (u64, u64);
/// What was done with a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Click {
    pub chat: u64,
    /// Of the note that was used, whatever has come after it.
    pub about: About,
    pub act: Act,
}
/// Both texts can hold provider text. They are cleaned, shortened and escaped
/// here, so the caller passes them as they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// The tab, handed to `clicked`. A chat has one note at a time.
    pub chat: u64,
    pub kind: Kind,
    pub title: String,
    pub body: String,
    pub offer: Offer,
    pub about: About,
    /// It makes no sound.
    pub silent: bool,
}
impl Note {
    /// One that only leads to its chat.
    pub fn new(chat: u64, kind: Kind, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            chat,
            kind,
            title: title.into(),
            body: body.into(),
            offer: Offer::Nothing,
            about: (0, 0),
            silent: false,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The system did not answer yet, or it decides with the first note: macOS asks
    /// the user then, and Windows may not know Ortak before.
    Unknown,
    /// Notes appear. A do not disturb mode can still hold them back for a while.
    Ready,
    /// Nothing will appear: why, and what the user can do about it.
    Off(String),
}
/// Dropping it takes the notes back that are still shown, which can take up to
/// half a second.
pub struct Notifier {
    desk: Arc<worker::Desk>,
}
impl Notifier {
    /// Returns at once. `clicked` gets what was done with a note, once per click.
    /// It runs on a thread of the system and holds that up, so it has to be short.
    pub fn start(clicked: impl Fn(Click) + Send + Sync + 'static) -> Self {
        Self::with(clicked, system::open)
    }
    fn with<S: worker::System>(
        clicked: impl Fn(Click) + Send + Sync + 'static,
        open: impl FnOnce(&Arc<worker::Desk>) -> Result<S, String> + Send + 'static,
    ) -> Self {
        Self {
            desk: worker::Desk::start(Box::new(clicked), open),
        }
    }
    /// Shows `note` in place of an older one for the same chat. Returns at once.
    pub fn show(&self, note: Note) {
        let title = text::line(&crate::lang::say(&note.title), text::TITLE);
        let title = if title.is_empty() {
            "Huddlemux".into()
        } else {
            title
        };
        let body = text::line(&crate::lang::say(&note.body), text::BODY);
        let note = Note {
            title,
            body,
            ..note
        };
        self.desk.order(note.chat, Some(note))
    }
    /// Takes the note of a chat back that the user has opened. Returns at once.
    pub fn clear(&self, chat: u64) {
        self.desk.order(chat, None)
    }
    /// What is known now. Asking also renews an old answer in the background, so
    /// a page that shows the state should ask again after a moment.
    pub fn state(&self) -> State {
        self.desk.state()
    }
}
impl Drop for Notifier {
    fn drop(&mut self) {
        self.desk.close()
    }
}
/// How much larger than usual the user wants to read, up to 2.25. A note keeps its size.
pub fn text_scale() -> f64 {
    #[cfg(all(windows, not(test)))]
    return windows::text_scale();
    #[cfg(not(all(windows, not(test))))]
    1.
}
/// Differs from one run of the program to the next. Tab ids do not, so a note
/// that outlived its run could be taken for one of a tab. No longer than the 16
/// characters that the first Windows 10 takes as a group of toasts.
#[cfg(any(windows, target_os = "macos", test))]
fn run_name() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |since| since.as_secs() as u32);
    format!("{:x}-{now:x}", std::process::id() & 0xfff_ffff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc::{Sender, channel},
        time::Duration,
    };

    struct Fake(Sender<Option<Note>>);
    impl worker::System for Fake {
        fn show(&mut self, note: Note) {
            let _ = self.0.send(Some(note));
        }
        fn clear(&mut self, _: u64) {
            let _ = self.0.send(None);
        }
        fn check(&mut self) {}
        fn close(&mut self) {}
    }
    fn note(title: &str, body: &str) -> Note {
        Note::new(4, Kind::Waiting, title, body)
    }

    #[test]
    fn a_note_leaves_clean_and_short() {
        let (tx, shown) = channel();
        let notifier = Notifier::with(|_| (), move |_| Ok(Fake(tx)));
        let sent = |given: Note| {
            notifier.show(given);
            shown.recv_timeout(Duration::from_secs(60)).unwrap()
        };
        assert_eq!(
            sent(note("Kargo\ntakibi", "İzin \u{202e}bekliyor\x07 & <b>")),
            Some(note("Kargo takibi", "İzin bekliyor & <b>"))
        );
        assert_eq!(sent(note("\n", "")), Some(note("Huddlemux", "")));
        let long = sent(note(&"başlık ".repeat(99), &"gövde ".repeat(99))).unwrap();
        assert!(long.title.ends_with('…') && long.title.chars().count() <= text::TITLE);
        assert!(long.body.ends_with('…') && long.body.chars().count() <= text::BODY);
        // A body has more room than a title.
        assert!(long.body.chars().count() > text::TITLE);
        notifier.clear(4);
        assert_eq!(shown.recv_timeout(Duration::from_secs(60)), Ok(None))
    }
    #[test]
    fn a_run_has_a_short_name() {
        let name = run_name();
        assert!((3..=16).contains(&name.len()), "{name}");
        assert!(name.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
    }
    #[test]
    fn it_can_be_shared_and_dropped_anywhere() {
        fn shared<T: Send + Sync + 'static>(_: &T) {}
        let notifier = Notifier::with(|_| (), |_| Err::<Fake, _>("Yok".into()));
        shared(&notifier);
        std::thread::spawn(move || drop(notifier)).join().unwrap()
    }
}
