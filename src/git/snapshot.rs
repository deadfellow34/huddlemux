//! What one turn changed on disk, and a way back.
//!
//! A snapshot is a private copy of the repository's index that Git itself brings up to date with
//! the work tree. The stored file times make that fast: only changed files are read. Git runs
//! with a Git folder of our own, so the user's repository is only read. No object, index, ref or
//! lock file is written there and no hook, filter, gc or fsmonitor service starts.
//!
//! PRIVACY: files that are neither tracked nor ignored are copied into the store, also when they
//! hold secrets. The store is a folder that only the user can open (on Windows it has the access
//! rights of the folder above). It is deleted when the [`Store`] is dropped. After a crash or
//! `process::exit` it stays until the next [`Store::open`].
//!
//! CONTENT is compared the way Git stores it. Line ending conversion applies, so a file that
//! differs only in its line endings has not changed. Whatever else Git would convert is read
//! byte for byte and compared by its real content: clean and process filters (Git LFS,
//! git-crypt, nbstripout) never run, and encodings and `$Id$` keywords are not translated. If
//! such files are too large together, the largest are only watched: a change is reported without
//! line counts and cannot be undone.
//!
//! NOT COVERED: ignored files, empty folders, new files that cannot be opened, and whatever lies
//! inside a submodule or another repository. For a submodule only its checked out commit is
//! compared. Where Git ignores case, a new name that differs only in the case of ASCII letters
//! is not a change.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

mod age;
mod compare;
mod disk;
pub mod history;
mod home;
mod index;
mod keeps;
mod kept;
mod lists;
mod names;
mod place;
mod plan;
mod record;
mod replace;
mod restore;
mod run;
mod seed;
mod site;
#[cfg(test)]
mod tests;
mod watch;

use compare::Compared;
use home::Home;
pub use kept::{Chain, Link};
use place::Place;
use record::Record;
pub use restore::{Left, Restore};

/// Why a folder is not recorded. None of these is an error: the turn simply runs without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    NoRepository,
    /// The folder lies in a repository that ignores it.
    Ignored,
    TooManyFiles,
    TooLarge,
    TooSlow,
}
impl Skip {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoRepository => {
                "Bu klasör bir Git deposunda değil. Değişen dosyaları görmek için burada git init çalıştır."
            }
            Self::Ignored => {
                "Git bu klasörü yok sayıyor. Değişen dosyaları görmek için .gitignore kuralını kaldır ya da deponun kök klasörünü seç."
            }
            Self::TooManyFiles => {
                "Kaydedilecek çok fazla dosya var. İzlenmeyen klasörleri .gitignore dosyasına ekle ya da daha küçük bir klasör seç."
            }
            Self::TooLarge => {
                "Kaydedilecek dosyalar çok büyük. İzlenmeyen büyük dosyaları .gitignore dosyasına ekle."
            }
            Self::TooSlow => {
                "Dosyaların kaydı çok uzun sürdü. Biraz sonra yeniden dene ya da daha küçük bir klasör seç."
            }
        }
    }
}

#[derive(Debug)]
enum Fail {
    Skip(Skip),
    Text(String),
}
type Outcome<T> = std::result::Result<T, Fail>;
impl Fail {
    fn text(self) -> String {
        match self {
            Self::Skip(reason) => reason.message().into(),
            Self::Text(text) => text,
        }
    }
}
impl From<String> for Fail {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}
impl From<&str> for Fail {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

/// What one snapshot may cost before it is given up.
#[derive(Clone, Copy, Debug)]
struct Limits {
    time: Duration,
    /// Changed and new files that Git has to read.
    files: usize,
    bytes: u64,
    /// Files under a filter, which are read although they did not change.
    filtered: u64,
    /// One answer of Git, and the user's index. Both grow with the number of tracked files.
    listing: u64,
    index: u64,
    /// Names of ignored files, which stay in memory with the snapshot.
    hidden: u64,
    /// Recorded content after which a folder gets a new place, so that old content can go.
    keep: u64,
    /// Recorded content of all live snapshots together.
    total: u64,
}
const MIB: u64 = 1024 * 1024;
const LIMITS: Limits = Limits {
    time: Duration::from_secs(4),
    files: 5_000,
    bytes: 128 * MIB,
    filtered: 32 * MIB,
    listing: 64 * MIB,
    index: 64 * MIB,
    hidden: 8 * MIB,
    keep: 256 * MIB,
    total: 2048 * MIB,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Created,
    /// The content, the executable bit or the type of the file.
    Modified,
    Deleted,
    Renamed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// Relative to the recorded folder, with forward slashes.
    pub path: String,
    /// The old name of a renamed file.
    pub from: Option<String>,
    pub kind: Kind,
    /// Lines. None if they cannot be counted: binary files, submodules, files that are only
    /// watched, and turns whose old content is no longer in the user's repository.
    pub added: Option<usize>,
    pub removed: Option<usize>,
}

/// The files of one folder at one moment. Cheap to clone. The content stays in the store as long
/// as a snapshot needs it, so drop the ones whose turn can no longer be undone.
#[derive(Clone, Debug)]
pub struct Snapshot(Arc<Record>);

/// Staged file contents retained by a pending discard and its undo.
#[derive(Clone, Debug)]
pub(super) struct SavedBlobs {
    pack: Arc<place::File>,
    ids: Arc<str>,
}

/// The answer of [`Store::attempt`].
#[derive(Clone, Debug)]
pub enum Attempt {
    Taken(Snapshot),
    Skipped(Skip),
}

/// The private folder of this process. Dropping it deletes the folder and all content in it.
/// All methods start Git and wait for it, so none belongs on a UI thread.
#[derive(Debug)]
pub struct Store(Arc<Inner>);
impl Drop for Store {
    fn drop(&mut self) {
        self.0.home.close();
    }
}

#[derive(Debug)]
struct Inner {
    id: u64,
    home: Home,
    /// The folder of all stores, as the file system calls it.
    base: PathBuf,
    /// Stands in for the user's global Git configuration.
    empty: PathBuf,
    env: site::Env,
    limits: Limits,
    next: AtomicU64,
    used: Arc<AtomicU64>,
    folders: Mutex<HashMap<PathBuf, Arc<Record>>>,
    /// Folders that took too long. Asking again at once would slow down every turn.
    paused: Mutex<HashMap<PathBuf, (Instant, Skip)>>,
    compared: Mutex<Option<(u64, u64, Arc<Compared>)>>,
}

fn guard<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inner {
    fn number(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }
    fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }
    fn last(&self, dir: &Path) -> Option<Arc<Record>> {
        guard(&self.folders).get(dir).cloned()
    }
    /// Lets go of the last snapshots of all other folders. They only save time, and their content
    /// must not keep this folder from being recorded.
    fn forget(&self, dir: &Path) {
        let mut folders = guard(&self.folders);
        let others: Vec<_> = folders.extract_if(|known, _| known != dir).collect();
        drop(folders);
        // This deletes files, which others need not wait for.
        drop(others);
    }
    fn place(&self, sha256: bool) -> Outcome<Arc<Place>> {
        let path = self.home.path.join(format!("git-{}", self.number()));
        Place::create(path, sha256, &self.empty, &self.used)
            .map(Arc::new)
            .map_err(|e| {
                Fail::Text(format!(
                    "Değişiklik kaydı yazılamadı. Disk alanını denetle. {e}"
                ))
            })
    }
    fn take(&self, dir: &Path, limits: &Limits) -> Outcome<Snapshot> {
        let real = dir
            .canonicalize()
            .map_err(|e| format!("Klasör açılamadı. Klasörün yerinde olduğunu denetle. {e}"))?;
        if !site::repository(&real) {
            return Err(Fail::Skip(Skip::NoRepository));
        }
        let record = Arc::new(record::take(self, dir, limits)?);
        guard(&self.folders).insert(dir.into(), record.clone());
        Ok(Snapshot(record))
    }
    /// Both must come from this store and show the same folder.
    fn pair<'a>(
        &self,
        before: &'a Snapshot,
        after: &'a Snapshot,
    ) -> Result<(&'a Record, &'a Record), String> {
        let (old, new) = (&*before.0, &*after.0);
        if old.store != self.id || new.store != self.id {
            return Err("Bu değişiklik kaydı artık yok. Sonraki turda yenisi alınır.".into());
        }
        let (a, b) = (&old.site, &new.site);
        if a.root != b.root || a.prefix != b.prefix || a.settings.sha256 != b.settings.sha256 {
            return Err("Bu iki kayıt aynı klasöre ait değil. Aynı turun kayıtlarını seç.".into());
        }
        Ok((old, new))
    }
}

impl Store {
    /// Creates this process's folder below `base` and deletes those of processes that crashed.
    /// Other running Ortak windows keep theirs.
    pub fn open(base: &Path) -> Result<Self, String> {
        Self::with(base, LIMITS, Vec::new())
    }
    fn with(base: &Path, limits: Limits, env: site::Env) -> Result<Self, String> {
        let home = Home::open(base)?;
        let empty = home.path.join("empty");
        let ready = std::fs::write(&empty, "").and_then(|()| base.canonicalize());
        let base = ready.map_err(|e| {
            home.close();
            format!("Değişiklik kaydı yazılamadı. Disk alanını denetle. {e}")
        })?;
        Ok(Self(Arc::new(Inner {
            id: crate::cache::hash(&home.path),
            home,
            base,
            empty,
            env,
            limits,
            next: AtomicU64::new(1),
            used: Arc::default(),
            folders: Mutex::default(),
            paused: Mutex::default(),
            compared: Mutex::default(),
        })))
    }

    /// Records the tracked files of `dir` and its new files that are not ignored. None if it is
    /// not in a Git repository or would cost too much.
    pub fn take(&self, dir: &Path) -> Result<Option<Snapshot>, String> {
        Ok(match self.attempt(dir)? {
            Attempt::Taken(snapshot) => Some(snapshot),
            Attempt::Skipped(_) => None,
        })
    }

    /// Like [`Store::take`], but says why a folder was not recorded.
    pub fn attempt(&self, dir: &Path) -> Result<Attempt, String> {
        let dir = std::path::absolute(dir)
            .map_err(|e| format!("Klasör yolu geçersiz. Klasörü yeniden seç. {e}"))?;
        let began = Instant::now();
        let mut paused = guard(&self.0.paused);
        if let Some((until, reason)) = paused.get(&dir) {
            if began < *until {
                return Ok(Attempt::Skipped(*reason));
            }
            paused.remove(&dir);
        }
        drop(paused);
        match self.0.take(&dir, &self.0.limits) {
            Ok(snapshot) => Ok(Attempt::Taken(snapshot)),
            Err(Fail::Text(text)) => Err(text),
            Err(Fail::Skip(reason)) => {
                // Failing may cost a twentieth of the time at most, however often we are asked.
                let pause = began.elapsed() * 20;
                guard(&self.0.paused).insert(dir, (Instant::now() + pause, reason));
                Ok(Attempt::Skipped(reason))
            }
        }
    }

    /// The files that differ, sorted by path.
    pub fn changes(&self, before: &Snapshot, after: &Snapshot) -> Result<Vec<FileChange>, String> {
        Ok(self.0.compare(before, after)?.files.clone())
    }

    /// A unified diff of one file, or of all of them. Empty if `path` did not change. A file that
    /// is only watched has none, and among all files it appears with what Git stored for it.
    pub fn patch(
        &self,
        before: &Snapshot,
        after: &Snapshot,
        path: Option<&str>,
    ) -> Result<String, String> {
        self.0.patch(before, after, path)
    }
}
