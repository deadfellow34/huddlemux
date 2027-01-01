//! The private folder of one process. A lock file next to it says that its owner is alive.
use crate::system::private;
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// Creating a folder and looking for leftovers takes other windows a moment, never longer.
const GATE: Duration = Duration::from_secs(5);
const LOCK: &str = "lock";
static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(super) struct Home {
    pub path: PathBuf,
    key: PathBuf,
    lock: File,
}

fn options() -> OpenOptions {
    let mut o = OpenOptions::new();
    o.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o
}

impl Home {
    /// The gate covers the moment in which a new folder exists but is not locked yet. Leftovers
    /// are deleted after it, under their own lock, because that can take a while.
    pub fn open(base: &Path) -> Result<Self, String> {
        let base = std::path::absolute(base).map_err(broken)?;
        private(&base).map_err(broken)?;
        #[cfg(windows)]
        let base = crate::git::storage_dir(base);
        let gate = gate(&base)?;
        let dead = leftovers(&base);
        let home = Self::create(&base);
        let _ = gate.unlock();
        for (key, lock) in dead {
            clear(&key, &lock);
        }
        home
    }
    fn create(base: &Path) -> Result<Self, String> {
        let id = crate::cache::hash((SystemTime::now(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let path = base.join(format!("s-{}-{id:016x}", std::process::id()));
        let key = path.with_extension(LOCK);
        let lock = options().create_new(true).open(&key).map_err(broken)?;
        let ready = lock
            .try_lock()
            .map_err(|e| broken(e.into()))
            .and_then(|()| private(&path).map_err(broken));
        if let Err(e) = ready {
            clear(&key, &lock);
            return Err(e);
        }
        Ok(Self { path, key, lock })
    }
    /// Deletes everything at once. Later calls do nothing.
    pub fn close(&self) {
        clear(&self.key, &self.lock);
    }
}

fn broken(e: std::io::Error) -> String {
    format!(
        "Değişiklik kaydı için klasör açılamadı. Disk alanını ve klasör izinlerini denetle. {e}"
    )
}

fn gate(base: &Path) -> Result<File, String> {
    let file = options()
        .create(true)
        .truncate(false)
        .open(base.join("open.gate"))
        .map_err(broken)?;
    let until = Instant::now() + GATE;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::Error(e)) => return Err(broken(e)),
            Err(TryLockError::WouldBlock) if Instant::now() >= until => {
                return Err("Başka bir Huddlemux penceresi değişiklik kaydını açıyor. Biraz sonra yeniden dene.".into());
            }
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// Lock files whose owner is gone. Holding the lock keeps other windows from deleting the same.
fn leftovers(base: &Path) -> Vec<(PathBuf, File)> {
    let Ok(rows) = fs::read_dir(base) else {
        return Vec::new();
    };
    rows.flatten()
        .map(|row| row.path())
        .filter(|key| {
            key.extension().is_some_and(|e| e == LOCK)
                && key
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("s-"))
        })
        .filter_map(|key| {
            let lock = options().open(&key).ok()?;
            lock.try_lock().ok()?;
            Some((key, lock))
        })
        .collect()
}

/// The lock file goes last. If a file cannot be deleted now, the next start finds it again.
fn clear(key: &Path, lock: &File) {
    let path = key.with_extension("");
    let gone = delete(&path);
    let _ = lock.unlock();
    if gone {
        let _ = fs::remove_file(key);
    }
}

/// A folder that only the user can open. Unlike [`private`] it needs an existing parent.
pub(super) fn folder(path: &Path) -> std::io::Result<()> {
    let mut new = fs::DirBuilder::new();
    new.recursive(false);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    new.create(path)
}

/// Git marks its objects read-only, which stops a plain delete on older Windows versions.
pub(super) fn delete(path: &Path) -> bool {
    let _ = fs::remove_dir_all(path);
    #[cfg(windows)]
    if path.symlink_metadata().is_ok() {
        writable(path);
        let _ = fs::remove_dir_all(path);
    }
    matches!(path.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound)
}
#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)]
fn writable(path: &Path) {
    for row in fs::read_dir(path).into_iter().flatten().flatten() {
        let path = row.path();
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if meta.is_dir() {
            writable(&path);
        } else {
            let mut access = meta.permissions();
            access.set_readonly(false);
            let _ = fs::set_permissions(&path, access);
        }
    }
}
