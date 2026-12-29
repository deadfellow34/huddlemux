//! A picture of the screen into the message. Windows has a tool to choose the part; it
//! starts only when somebody asks for it, and puts the picture into the clipboard. From
//! there it goes the way of every pasted picture.
use super::{Act, paste};
use crate::{
    app::{App, Msg, blocking},
    toast::Toast,
};
use iced::Task;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

pub(crate) const TITLE: &str = "Ekran görüntüsü al…";
/// Somebody may look for the right window first.
const LONGEST: Duration = Duration::from_secs(180);
/// Back in this window without a picture, it was given up. The tool is a little slower
/// than the focus. What is copied later is not meant for the message.
const LATE: Duration = Duration::from_secs(4);
/// Who was here for longer than this and goes again has left the tool behind.
const FLICKER: Duration = Duration::from_secs(1);
const LOOK: Duration = Duration::from_millis(200);

/// What the window tells the one who watches the clipboard.
#[derive(Debug)]
struct Watch {
    since: Instant,
    /// Since when this window is in front again.
    back: Mutex<Option<Instant>>,
    /// Another one took its place.
    old: AtomicBool,
}
impl Watch {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            back: Mutex::new(None),
            old: AtomicBool::new(false),
        }
    }
    fn front(&self, on: bool) {
        let mut back = self.back.lock().unwrap_or_else(PoisonError::into_inner);
        if !on && back.is_some_and(|at| at.elapsed() > FLICKER) {
            self.old.store(true, Relaxed)
        }
        *back = on.then(Instant::now)
    }
    fn over(&self, now: Instant) -> bool {
        let back = self.back.lock().unwrap_or_else(PoisonError::into_inner);
        let late = back.is_some_and(|at| now.duration_since(at) > LATE);
        late || self.old.load(Relaxed) || now.duration_since(self.since) > LONGEST
    }
    /// The picture, once there is one. `stand` changes with everything that is copied.
    fn wait(
        &self,
        stand: impl Fn() -> u32,
        mut find: impl FnMut() -> Result<paste::Found, String>,
    ) -> Result<Option<PathBuf>, String> {
        let mut seen = stand();
        let mut failed = None;
        while !self.over(Instant::now()) {
            std::thread::sleep(LOOK);
            let now = stand();
            if now == seen {
                continue;
            }
            // The tool may still have it open. Then a later look finds it.
            match find() {
                Ok(paste::Found::Picture(path)) => return Ok(Some(path)),
                Ok(_) => (seen, failed) = (now, None),
                Err(why) => failed = Some(why),
            }
        }
        failed.map_or(Ok(None), Err)
    }
}
/// The watch that runs now, if there is one.
#[derive(Default)]
pub struct Taking(Option<Arc<Watch>>);

#[cfg(windows)]
fn stand() -> u32 {
    // SAFETY: it only gives a number and needs nothing of this window.
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}
#[cfg(not(windows))]
fn stand() -> u32 {
    0
}
impl App {
    pub(crate) fn snip(&mut self) -> Task<Msg> {
        self.menu = None;
        if let Some(why) = self.no_adding().map(|why| format!("{why}.")) {
            return self.toast(Toast::new(why));
        }
        if let Some(why) = self.no_pictures() {
            return self.toast(Toast::error(why));
        }
        if !cfg!(windows) {
            let words = "Ekran görüntüsü buradan yalnızca Windows’ta alınır. Aldığın görüntüyü yapıştırabilirsin.";
            return self.toast(Toast::new(words));
        }
        // A second press begins anew. Two watches would add the picture twice.
        let watch = Arc::new(Watch::new());
        if let Some(old) = self.extra.snip.0.replace(watch.clone()) {
            old.old.store(true, Relaxed)
        }
        let tab = self.current().id;
        let take = move || {
            let before = stand();
            crate::platform::open_target("ms-screenclip:".into())
                .map_err(|_| "Windows’un ekran alıntısı aracı açılamadı.".to_owned())?;
            // What was copied while the tool started counts as well.
            let first = std::cell::Cell::new(Some(before));
            watch.wait(|| first.take().unwrap_or_else(stand), paste::find)
        };
        blocking(take, move |taken: Result<_, String>| match taken {
            Ok(Some(path)) => Act::Snapped(tab, path).into(),
            Ok(None) => Act::Seen.into(),
            Err(why) => Msg::Say(Toast::error(why)),
        })
    }
    /// It belongs to the chat it was taken for, also when another one is in view now.
    pub(super) fn snapped(&mut self, tab: u64, path: PathBuf) -> Task<Msg> {
        let Some(at) = self.tabs.iter().position(|t| t.id == tab) else {
            return Task::none();
        };
        let open = std::mem::replace(&mut self.active, at);
        let added = self.add_pictures(vec![path]);
        self.active = open;
        added
    }
    /// This window came to the front or left it.
    pub(crate) fn snip_sees(&self, front: bool) {
        if let Some(watch) = &self.extra.snip.0 {
            watch.front(front)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn only_a_new_picture_is_taken() {
        let (stand, looks) = (Cell::new(5), Cell::new(0));
        let watch = Watch::new();
        let find = || {
            looks.set(looks.get() + 1);
            Ok(match looks.get() {
                1 => paste::Found::Text,
                _ => paste::Found::Picture("a.png".into()),
            })
        };
        // Words are copied first, and after that the picture comes.
        let next = || {
            stand.set(stand.get() + 1);
            stand.get() / 3
        };
        assert_eq!(watch.wait(next, find), Ok(Some("a.png".into())));
        assert_eq!(looks.get(), 2);
    }

    #[test]
    fn it_ends_when_somebody_comes_back_without_one() {
        let watch = Watch::new();
        let now = Instant::now();
        assert!(!watch.over(now + LATE * 2));
        watch.front(true);
        assert!(!watch.over(now + LATE / 2) && watch.over(now + LATE * 2));
        watch.front(false);
        assert!(!watch.over(now + LATE * 2), "the tool is in front again");
        *watch.back.lock().unwrap() = now.checked_sub(FLICKER * 2);
        watch.front(false);
        assert!(watch.over(now), "somebody went on to another program");
        watch.old.store(false, Relaxed);
        assert!(watch.over(now + LONGEST * 2));
        watch.old.store(true, Relaxed);
        assert!(watch.over(now), "another one took its place");
    }

    #[test]
    fn a_picture_that_cannot_be_read_is_told() {
        let (watch, count) = (Watch::new(), Cell::new(0));
        let next = || {
            count.set(count.get() + 1);
            if count.get() == 3 {
                watch.old.store(true, Relaxed)
            }
            count.get()
        };
        assert_eq!(watch.wait(next, || Err("a".into())), Err("a".into()));
    }
}
