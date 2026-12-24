//! Files that every window of Ortak writes: the settings, what is noted about
//! chats and the other computers. A window hands in what was changed in it. That
//! goes into what the file says at this moment, so nothing is lost that another
//! window has written.
use huddlemux_core::system::{self, Lock};
use serde_json::{Map, Value};
use std::{
    fs, io, mem,
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

/// How often a file is tried that another window has at this moment, and the
/// pause between two tries.
const TRIES: u32 = 400;
const PAUSE: Duration = Duration::from_millis(5);

/// Keeps the other windows from a file until it is written. They need it for a
/// moment only.
pub(crate) fn hold(home: &Path, name: &str) -> Result<Lock, String> {
    let locks = home.join("locks");
    system::private(&locks).map_err(|e| e.to_string())?;
    let lock = locks.join(format!("{name}.lock"));
    for _ in 0..TRIES {
        if let Ok(lock) = system::lock(&lock, false) {
            return Ok(lock);
        }
        thread::sleep(PAUSE)
    }
    Err("Başka bir Huddlemux penceresi kaydediyor, yeniden dene.".into())
}
/// None when there is no such file. Nobody may write a new one in place of a file
/// that only could not be read.
pub(crate) fn text(file: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut tries = 0;
    loop {
        match fs::read(file) {
            Ok(text) => return Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            // Windows refuses it while another program puts a new one there.
            Err(_) if tries < 10 => {
                tries += 1;
                thread::sleep(PAUSE)
            }
            Err(e) => return Err(e),
        }
    }
}

/// Changes on their way into a file, in the order in which they were made.
pub(crate) struct Changes<T> {
    waiting: Mutex<Vec<T>>,
    /// Whoever writes has it.
    writer: Mutex<()>,
}
fn enter<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}
impl<T> Changes<T> {
    pub const fn new() -> Self {
        Self {
            waiting: Mutex::new(Vec::new()),
            writer: Mutex::new(()),
        }
    }
    pub fn add(&self, change: T) {
        enter(&self.waiting).push(change)
    }
    /// Writes all that waits. What could not be written goes with the next one.
    /// None: somebody else has written it already.
    pub fn write<R>(
        &self,
        write: impl FnOnce(&[T]) -> Result<R, String>,
    ) -> Result<Option<R>, String> {
        let _writer = enter(&self.writer);
        let mut all = mem::take(&mut *enter(&self.waiting));
        if all.is_empty() {
            return Ok(None);
        }
        let done = write(&all);
        if done.is_err() {
            let mut waiting = enter(&self.waiting);
            all.append(&mut waiting);
            *waiting = all
        }
        done.map(Some)
    }
}

/// `file` with what changed in a window between `before` and `now`. Keys that this
/// version of Ortak does not know stay as they are.
pub(crate) fn merged(
    mut file: Map<String, Value>,
    before: &Map<String, Value>,
    now: &Map<String, Value>,
) -> Map<String, Value> {
    for (key, value) in now {
        let old = before.get(key);
        match file.get_mut(key) {
            Some(there) if old != Some(value) => *there = both(old, value, there),
            Some(_) => {}
            None => {
                file.insert(key.clone(), value.clone());
            }
        }
    }
    file
}
/// The newer value. A list has what either side added, and nothing that either
/// side took away.
fn both(before: Option<&Value>, now: &Value, there: &Value) -> Value {
    let (Some(Value::Array(before)), Value::Array(now), Value::Array(there)) = (before, now, there)
    else {
        return now.clone();
    };
    let own = now
        .iter()
        .filter(|v| there.contains(v) || !before.contains(v));
    let theirs = there
        .iter()
        .filter(|v| !before.contains(v) && !now.contains(v));
    Value::Array(own.chain(theirs).cloned().collect())
}

/// The same short name for a text in every version of Ortak (FNV-1a), for the name of
/// a file.
pub(crate) fn mark(text: &str) -> String {
    let step = |sum: u64, byte| (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    format!("{:016x}", text.bytes().fold(0xcbf2_9ce4_8422_2325, step))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
    };

    /// A folder like the one of Ortak, which leaves nothing behind. It is not there yet.
    pub struct Home(pub PathBuf);
    impl Home {
        pub fn new(name: &str) -> Self {
            // Tests run side by side, and two may use the same name.
            static NEXT: AtomicUsize = AtomicUsize::new(1);
            let n = NEXT.fetch_add(1, Relaxed);
            let dir = format!("ortak-shared-{name}-{}-{n}", std::process::id());
            Self(std::env::temp_dir().join(dir))
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn map(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }
    #[test]
    fn only_what_was_changed_here_goes_into_the_file() {
        let before = map(json!({"theme":1,"font":16,"pins":["a","b"],"project":"/x"}));
        // The other window has another theme, a new pin and a setting of a newer version.
        let file = map(json!({"theme":3,"font":16,"pins":["a","b","c"],"later":true}));
        let mut now = before.clone();
        now["font"] = json!(18);
        now["pins"] = json!(["d", "b"]);
        assert_eq!(
            Value::Object(merged(file.clone(), &before, &now)),
            json!({"theme":3,"font":18,"pins":["d","b","c"],"later":true,"project":"/x"})
        );
        // Whoever changes the same setting last decides.
        now["theme"] = json!(5);
        assert_eq!(merged(file, &before, &now)["theme"], 5);
    }
    #[test]
    fn a_change_that_could_not_be_written_goes_with_the_next_one() {
        let changes = Changes::new();
        assert_eq!(changes.write(|_| Ok(())), Ok(None), "nothing waits");
        changes.add(1);
        assert!(
            changes
                .write(|_| Err::<(), _>("Disk dolu.".into()))
                .is_err()
        );
        changes.add(2);
        assert_eq!(changes.write(|all| Ok(all.to_vec())), Ok(Some(vec![1, 2])));
        assert_eq!(changes.write(|all| Ok(all.to_vec())), Ok(None));
    }
    #[test]
    fn a_file_belongs_to_one_window_at_a_time() {
        let home = Home::new("shared");
        let first = hold(&home.0, "bir").unwrap();
        assert!(hold(&home.0, "iki").is_ok(), "another file");
        let dir = home.0.clone();
        let second = thread::spawn(move || hold(&dir, "bir").map(drop));
        thread::sleep(PAUSE * 4);
        assert!(!second.is_finished());
        drop(first);
        second.join().unwrap().unwrap();
    }
    #[test]
    fn a_file_that_cannot_be_read_is_not_a_missing_one() {
        let home = Home::new("shared-text");
        assert!(matches!(text(&home.0.join("yok.json")), Ok(None)));
        fs::create_dir_all(home.0.join("klasör.json")).unwrap();
        assert!(text(&home.0.join("klasör.json")).is_err());
    }
    #[test]
    fn a_mark_never_changes() {
        assert_eq!(mark(""), "cbf29ce484222325");
        assert_eq!(mark("a"), "af63dc4c8601ec8c");
        assert_eq!(mark("foobar"), "85944171f73967e8");
    }
}
