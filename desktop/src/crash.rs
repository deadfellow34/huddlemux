//! What is left when the window goes down by a fault of its own, or hears nobody any more. A
//! program with a window has no stderr on Windows, so without this it would vanish without a
//! word. Written are the time, the version and the place in the code, never the message of the
//! fault: that may quote a chat.
use crate::{
    app::{App, Msg},
    sidebar::act::Act,
    toast::Toast,
};
use huddlemux_core::{system, time};
use iced::Task;
use std::{
    cell::RefCell,
    fs, io,
    panic::Location,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, TryLockError},
    thread,
    time::{Duration, Instant},
};

const LOG: &str = "crash.log";
/// It is there until the next start has told of it.
const NEWS: &str = "crash.new";
/// The same for a window that hangs. It goes away when the window answers again.
const HANGS: &str = "freeze.new";
/// Older lines go first.
const KEPT: usize = 100;
const TOLD: &str = "Huddlemux son açılışta beklenmedik biçimde kapandı. Nerede olduğu kaydedildi.";
const HUNG: &str = "Huddlemux son açılışta yanıt vermeyi bıraktı. Nerede takıldığı kaydedildi.";

/// Beside desktop.log.
fn folder() -> Option<PathBuf> {
    let file = crate::graphics::log_file().ok()?;
    file.parent().map(Path::to_owned)
}
/// The path on the computer that built the program says nothing here, and the name of its user
/// is nobody's business.
fn place(at: Option<&Location<'_>>) -> String {
    at.map_or_else(
        || "?".into(),
        |at| {
            let parts: Vec<_> = at.file().split(['/', '\\']).collect();
            let last = parts[parts.len().saturating_sub(4)..].join("/");
            format!("{last}:{}:{}", at.line(), at.column())
        },
    )
}
fn line(at: i64, who: &str, place: &str) -> String {
    let (day, clock) = (time::calendar(at), time::clock(at));
    let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let version = env!("CARGO_PKG_VERSION");
    format!("{day} {clock} · {version} · {system} · {who} · {place}")
}
/// Held while a line is written.
static LINE: Mutex<()> = Mutex::new(());
/// Waits for a line that another thread writes. Not for ever: a fault can come while one is
/// written, and then this is the same thread.
fn alone(line: &Mutex<()>, limit: Duration) -> Option<MutexGuard<'_, ()>> {
    let start = Instant::now();
    loop {
        match line.try_lock() {
            Ok(mine) => return Some(mine),
            Err(TryLockError::Poisoned(mine)) => return Some(mine.into_inner()),
            Err(TryLockError::WouldBlock) if start.elapsed() < limit => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(TryLockError::WouldBlock) => return None,
        }
    }
}
/// Another window may write at the same time. The worst that can happen is a lost line.
fn note(dir: &Path, line: &str, news: Option<&str>) -> io::Result<()> {
    let _alone = alone(&LINE, Duration::from_secs(2));
    system::private(dir)?;
    let path = dir.join(LOG);
    let old = match fs::read(&path) {
        Ok(old) => String::from_utf8_lossy(&old).into_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut rows: Vec<_> = old.lines().filter(|l| !l.trim().is_empty()).collect();
    rows.push(line);
    let kept = rows[rows.len().saturating_sub(KEPT)..].join("\n");
    system::atomic(&path, format!("{kept}\n").as_bytes())?;
    if let Some(news) = news {
        system::atomic(&dir.join(news), b"")?
    }
    Ok(())
}
/// What the user hears of it, once. A window that hung and then went down did the latter.
fn news(dir: &Path) -> Option<&'static str> {
    let [fell, hung] = [NEWS, HANGS].map(|name| fs::remove_file(dir.join(name)).is_ok());
    match (fell, hung) {
        (true, _) => Some(TOLD),
        (_, true) => Some(HUNG),
        _ => None,
    }
}

fn keep(who: &str, what: &str, news: Option<&str>) {
    let line = line(time::now(), who, what);
    if let Some(dir) = folder()
        && let Err(e) = note(&dir, &line, news)
    {
        eprintln!("{LOG}: {e}")
    }
}
/// A line about something that the program got over by itself.
pub(crate) fn record(who: &str, what: &str) {
    keep(who, what, None)
}
/// The window hears nobody, and this is what it was at.
#[cfg(all(windows, not(test)))]
pub(crate) fn froze(place: &str) {
    keep("donma", place, Some(HANGS))
}
/// It hears the user again, and nobody has to be told at the next start.
#[cfg(all(windows, not(test)))]
pub(crate) fn thawed(took: Duration) {
    keep("donma", &format!("bitti, {} sn", took.as_secs()), None);
    if let Some(dir) = folder() {
        let _ = fs::remove_file(dir.join(HANGS));
    }
}

/// Whether the last fault of this thread was at the same place. While a card is away each try
/// to reach it can end there, and one line is enough.
fn again(place: &str) -> bool {
    thread_local!(static LAST: RefCell<String> = const { RefCell::new(String::new()) });
    LAST.with(|last| last.replace(place.to_owned()) == place)
}
/// From now on a fault leaves a line. What happened before with it happens still.
pub(crate) fn watch() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A thread of the background that ends this way takes only its own work with it, and
        // the window draws again after a fault of the graphics card.
        let window = thread::current().name() == Some("main");
        let repaired = window && iced_renderer::recover::handles(info.payload());
        let who = match (window, repaired) {
            (_, true) => crate::graphics::repair::CARD,
            (true, _) => "pencere",
            _ => "arka plan",
        };
        let news = (window && !repaired).then_some(NEWS);
        let place = place(info.location());
        if !(repaired && again(&place)) {
            keep(who, &place, news)
        }
        before(info)
    }))
}
impl App {
    /// One quiet line at the start after such an end.
    pub(crate) fn tell_crash(&mut self) -> Task<Msg> {
        let told = folder().and_then(|dir| Some((news(&dir)?, dir)));
        let Some((words, dir)) = told else {
            return Task::none();
        };
        let show = Act::Folder(dir).into();
        self.toast(Toast::note(words).action("Kaydı göster", show))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_of_the_window_is_told_once_and_one_of_the_background_never() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("Logs");
        assert_eq!(news(&dir), None);
        note(&dir, "bir", None).unwrap();
        assert_eq!(news(&dir), None);
        note(&dir, "iki", Some(NEWS)).unwrap();
        assert_eq!((news(&dir), news(&dir)), (Some(TOLD), None));
        assert_eq!(fs::read_to_string(dir.join(LOG)).unwrap(), "bir\niki\n");
    }
    #[test]
    fn a_window_that_hung_and_fell_is_told_of_once() {
        let dir = tempfile::tempdir().unwrap();
        note(dir.path(), "takıldı", Some(HANGS)).unwrap();
        assert_eq!((news(dir.path()), news(dir.path())), (Some(HUNG), None));
        note(dir.path(), "takıldı", Some(HANGS)).unwrap();
        note(dir.path(), "düştü", Some(NEWS)).unwrap();
        assert_eq!((news(dir.path()), news(dir.path())), (Some(TOLD), None));
    }
    #[test]
    fn the_record_does_not_grow_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..KEPT + 5 {
            note(dir.path(), &format!("satır {i}"), None).unwrap()
        }
        let all = fs::read_to_string(dir.path().join(LOG)).unwrap();
        assert_eq!(all.lines().count(), KEPT);
        assert!(all.starts_with("satır 5\n") && all.ends_with("satır 104\n"));
    }
    #[test]
    fn lines_of_several_threads_do_not_take_each_others_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        thread::scope(|all| {
            for who in 0..4 {
                all.spawn(move || {
                    for i in 0..3 {
                        note(path, &format!("{who}.{i}"), None).unwrap()
                    }
                });
            }
        });
        let all = fs::read_to_string(path.join(LOG)).unwrap();
        assert_eq!(all.lines().count(), 4 * 3);
    }
    #[test]
    fn a_card_that_stays_away_leaves_one_line_for_one_place() {
        let tries = ["a:1", "a:1", "a:1", "b:2", "a:1"];
        assert_eq!(tries.map(again), [false, true, true, false, false]);
    }
    #[test]
    fn a_line_that_is_never_done_is_not_waited_for_for_ever() {
        let (line, limit) = (Mutex::new(()), Duration::from_millis(20));
        let held = alone(&line, limit).unwrap();
        assert!(alone(&line, limit).is_none());
        drop(held);
        assert!(alone(&line, limit).is_some());
    }
    #[test]
    fn a_line_names_the_place_and_no_folder_of_a_user() {
        let here = place(Some(Location::caller()));
        assert!(here.contains("src/crash.rs:"), "{here}");
        let line = line(1_767_000_000, "pencere", &here);
        assert!(line.contains(env!("CARGO_PKG_VERSION")) && line.contains("pencere"));
        assert!(!line.contains("/Users/") && !line.contains("\\Users\\"));
        assert_eq!(place(None), "?");
    }
}
