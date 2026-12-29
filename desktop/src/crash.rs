//! What is left when the window goes down by a fault of its own. A program with a window has no
//! stderr on Windows, so without this it would vanish without a word. Written are the time, the
//! version and the place in the code, never the message of the fault: that may quote a chat.
use crate::{
    app::{App, Msg},
    sidebar::act::Act,
    toast::Toast,
};
use huddlemux_core::{system, time};
use iced::Task;
use std::{
    fs, io,
    panic::Location,
    path::{Path, PathBuf},
};

const LOG: &str = "crash.log";
/// It is there until the next start has told of it.
const NEWS: &str = "crash.new";
/// Older lines go first.
const KEPT: usize = 100;
const TOLD: &str = "Huddlemux son açılışta beklenmedik biçimde kapandı. Nerede olduğu kaydedildi.";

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
fn line(at: i64, window: bool, place: &str) -> String {
    let (day, clock) = (time::calendar(at), time::clock(at));
    let who = if window { "pencere" } else { "arka plan" };
    let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let version = env!("CARGO_PKG_VERSION");
    format!("{day} {clock} · {version} · {system} · {who} · {place}")
}
/// Another window may write at the same time. The worst that can happen is a lost line.
fn note(dir: &Path, line: &str, window: bool) -> io::Result<()> {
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
    if window {
        system::atomic(&dir.join(NEWS), b"")?
    }
    Ok(())
}
/// True once after a window went down.
fn news(dir: &Path) -> bool {
    fs::remove_file(dir.join(NEWS)).is_ok()
}

/// From now on a fault leaves a line. What happened before with it happens still.
pub(crate) fn watch() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A thread of the background that ends this way takes only its own work with it.
        let window = std::thread::current().name() == Some("main");
        let line = line(time::now(), window, &place(info.location()));
        if let Some(dir) = folder()
            && let Err(e) = note(&dir, &line, window)
        {
            eprintln!("{LOG}: {e}")
        }
        before(info)
    }))
}
impl App {
    /// One quiet line at the start after such an end.
    pub(crate) fn tell_crash(&mut self) -> Task<Msg> {
        let Some(dir) = folder().filter(|dir| news(dir)) else {
            return Task::none();
        };
        let show = Act::Folder(dir).into();
        self.toast(Toast::note(TOLD).action("Kaydı göster", show))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_of_the_window_is_told_once_and_one_of_the_background_never() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("Logs");
        assert!(!news(&dir));
        note(&dir, "bir", false).unwrap();
        assert!(!news(&dir));
        note(&dir, "iki", true).unwrap();
        assert!(news(&dir) && !news(&dir));
        assert_eq!(fs::read_to_string(dir.join(LOG)).unwrap(), "bir\niki\n");
    }
    #[test]
    fn the_record_does_not_grow_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..KEPT + 5 {
            note(dir.path(), &format!("satır {i}"), false).unwrap()
        }
        let all = fs::read_to_string(dir.path().join(LOG)).unwrap();
        assert_eq!(all.lines().count(), KEPT);
        assert!(all.starts_with("satır 5\n") && all.ends_with("satır 104\n"));
    }
    #[test]
    fn a_line_names_the_place_and_no_folder_of_a_user() {
        let here = place(Some(Location::caller()));
        assert!(here.contains("src/crash.rs:"), "{here}");
        let line = line(1_767_000_000, true, &here);
        assert!(line.contains(env!("CARGO_PKG_VERSION")) && line.contains("pencere"));
        assert!(!line.contains("/Users/") && !line.contains("\\Users\\"));
        assert_eq!(place(None), "?");
    }
}
