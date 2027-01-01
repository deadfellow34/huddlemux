//! Asks Windows every few seconds whether the window answers, and has it recorded when it does
//! not for a while.
use std::time::{Duration, Instant};

/// Windows itself waits five seconds before it says that a window does not answer. This long
/// after that it is a freeze and no slow moment.
const LONG: Duration = Duration::from_secs(9);

#[derive(Debug, PartialEq)]
enum News {
    Froze,
    /// It answers again, after this long.
    Back(Duration),
}
#[derive(Default)]
struct Watch {
    since: Option<Instant>,
    told: bool,
}
impl Watch {
    fn looks(&mut self, hangs: bool, now: Instant) -> Option<News> {
        let since = *self.since.get_or_insert(now);
        if !hangs {
            self.since = None;
            let told = std::mem::take(&mut self.told);
            return told.then(|| News::Back(now - since));
        }
        if self.told || now - since < LONG {
            return None;
        }
        self.told = true;
        Some(News::Froze)
    }
}

#[cfg(all(windows, not(test)))]
pub(crate) use system::{begins, ends};

#[cfg(all(windows, not(test)))]
mod system {
    use super::{News, Watch};
    use crate::{crash, pulse::MARK};
    use std::{
        sync::{
            Once,
            atomic::{AtomicBool, Ordering::Relaxed},
        },
        thread,
        time::{Duration, Instant},
    };
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsHungAppWindow};

    /// So often it is looked at.
    const LOOK: Duration = Duration::from_secs(5);
    static ONCE: Once = Once::new();
    static OVER: AtomicBool = AtomicBool::new(false);

    /// From now on this window is looked after. The next start tells of a freeze that did not
    /// end.
    pub(crate) fn begins(window: isize) {
        ONCE.call_once(|| {
            let looks = move || looks(window);
            let _ = thread::Builder::new().name("pulse".into()).spawn(looks);
        })
    }
    /// The user has ended the program. A window that waits for the rest of it is no freeze.
    pub(crate) fn ends() {
        OVER.store(true, Relaxed)
    }
    fn looks(window: isize) {
        let mut watch = Watch::default();
        loop {
            thread::sleep(LOOK);
            // SAFETY: a window that is gone is none that hangs.
            let hangs = unsafe { IsHungAppWindow(HWND(window as *mut _)) }.as_bool();
            if OVER.load(Relaxed) {
                return;
            }
            match watch.looks(hangs, Instant::now()) {
                Some(News::Froze) => crash::froze(&MARK.words(iced_renderer::recover::at_work())),
                Some(News::Back(took)) => crash::thawed(took),
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_freeze_that_lasts_is_told_and_its_end_once() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let mut watch = Watch::default();
        assert_eq!(watch.looks(false, at(0)), None);
        // One slow moment.
        assert_eq!(watch.looks(true, at(5)), None);
        assert_eq!(watch.looks(false, at(10)), None);
        assert_eq!(watch.looks(true, at(15)), None);
        assert_eq!(watch.looks(true, at(20)), None);
        assert_eq!(watch.looks(true, at(25)), Some(News::Froze));
        assert_eq!(watch.looks(true, at(30)), None);
        let took = Duration::from_secs(20);
        assert_eq!(watch.looks(false, at(35)), Some(News::Back(took)));
        assert_eq!(watch.looks(false, at(40)), None);
        // The next one is a new one.
        assert_eq!(watch.looks(true, at(45)), None);
        assert_eq!(watch.looks(true, at(55)), Some(News::Froze));
    }
}
