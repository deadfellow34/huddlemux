//! Real repositories in private temporary folders, cut off from the user's Git configuration.
use super::{Attempt, FileChange, Kind, LIMITS, Limits, Restore, Skip, Snapshot, Store, site::Env};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

mod content;
mod index;
mod kept;
mod limits;
mod names;
mod random;
mod repositories;
mod restore;
#[cfg(unix)]
mod run;
mod store;
mod take;

/// A busy test machine must not turn into a "too slow".
const CALM: Limits = Limits {
    time: Duration::from_secs(120),
    ..LIMITS
};

struct Lab {
    root: PathBuf,
    repo: PathBuf,
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl Lab {
    /// An empty folder and a place for the store, but no repository yet.
    fn bare() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let id = crate::cache::hash((SystemTime::now(), std::process::id(), n));
        let root = std::env::temp_dir().join(format!("ortak-snapshot-{id:016x}"));
        let repo = root.join("çalışma alanı");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(root.join("home/.config")).unwrap();
        fs::write(root.join("global"), "").unwrap();
        fs::write(root.join("system"), "").unwrap();
        Self { root, repo }
    }
    fn new() -> Self {
        let lab = Self::bare();
        lab.init(&lab.repo, &[]);
        lab
    }
    /// One commit with a few files of every sort.
    fn with_files() -> Self {
        let lab = Self::new();
        lab.write("oku.txt", "bir\niki\nüç\n");
        lab.write("kaynak/ana dosya.rs", "fn main() {}\n");
        lab.write("kaynak/-ş işlev.rs", "// eski\n");
        lab.write("silinecek.txt", "a\nb\n");
        lab.commit();
        lab
    }
    fn init(&self, dir: &Path, more: &[&str]) {
        fs::create_dir_all(dir).unwrap();
        self.git_in(dir, &[&["init", "-q"], more].concat());
        for (key, value) in [
            ("user.name", "T"),
            ("user.email", "t@example.invalid"),
            ("commit.gpgSign", "false"),
            ("gc.auto", "0"),
            ("maintenance.auto", "false"),
        ] {
            self.git_in(dir, &["config", key, value]);
        }
    }
    fn env(&self) -> Env {
        let file = |name: &str| self.root.join(name).into_os_string();
        vec![
            ("GIT_CONFIG_GLOBAL", file("global")),
            ("GIT_CONFIG_SYSTEM", file("system")),
            ("GIT_CONFIG_NOSYSTEM", OsString::from("1")),
            ("HOME", file("home")),
            ("USERPROFILE", file("home")),
            ("XDG_CONFIG_HOME", file("home/.config")),
        ]
    }
    fn run(&self, dir: &Path, args: &[&str]) -> Output {
        let mut git = Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                git.env_remove(name);
            }
        }
        git.current_dir(dir)
            .envs(self.env())
            // Some tests set traps in the repository. The fixture must not run into them.
            .args(["-c", "core.fsmonitor=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(["-c", "protocol.file.allow=always"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    fn git_in(&self, dir: &Path, args: &[&str]) {
        let out = self.run(dir, args);
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "git {args:?}: {text}");
    }
    fn git(&self, args: &[&str]) {
        self.git_in(&self.repo, args);
    }
    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "kayıt"]);
    }
    fn path(&self, name: &str) -> PathBuf {
        self.repo.join(name)
    }
    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    /// Git reads a file again if it was written in the same second as the index.
    fn age(&self, name: &str) {
        let file = fs::File::options().write(true).open(self.path(name));
        let time = SystemTime::now() - Duration::from_secs(60);
        file.unwrap().set_modified(time).unwrap();
    }
    fn read(&self, name: &str) -> String {
        String::from_utf8(fs::read(self.path(name)).unwrap()).unwrap()
    }
    fn remove(&self, name: &str) {
        fs::remove_file(self.path(name)).unwrap();
    }
    fn exists(&self, name: &str) -> bool {
        self.path(name).symlink_metadata().is_ok()
    }
    /// Whether the file system finds a file under every spelling of its name.
    fn ignores_case(&self) -> bool {
        self.exists(".GIT")
    }
    /// The names in the project folder as they are written on disk.
    fn names(&self) -> Vec<String> {
        let rows = fs::read_dir(&self.repo).unwrap();
        let names = rows.map(|r| r.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.filter(|n| n != ".git").collect();
        names.sort_unstable();
        names
    }

    fn store(&self) -> Store {
        self.store_with(CALM)
    }
    fn store_with(&self, limits: Limits) -> Store {
        Store::with(&self.root.join("ortak/snapshots"), limits, self.env()).unwrap()
    }
    fn take(&self, store: &Store) -> Snapshot {
        store.take(&self.repo).unwrap().unwrap()
    }
    /// What `work` changed, one line per file.
    fn turn(&self, store: &Store, work: impl FnOnce(&Self)) -> Vec<String> {
        let before = self.take(store);
        work(self);
        let after = self.take(store);
        show(&store.changes(&before, &after).unwrap())
    }
}

/// "M path +1 -2", with "?" for lines that cannot be counted.
fn show(files: &[FileChange]) -> Vec<String> {
    let count = |n: Option<usize>| n.map_or("?".into(), |n| n.to_string());
    files
        .iter()
        .map(|f| {
            let kind = match f.kind {
                Kind::Created => "C",
                Kind::Modified => "M",
                Kind::Deleted => "D",
                Kind::Renamed => "R",
            };
            let from = f.from.as_ref().map(|p| format!("{p} > "));
            let from = from.unwrap_or_default();
            let (added, removed) = (count(f.added), count(f.removed));
            format!("{kind} {from}{} +{added} -{removed}", f.path)
        })
        .collect()
}

/// Every file below a folder with its size, time and content.
fn listing(dir: &Path) -> BTreeMap<PathBuf, (Option<SystemTime>, u64, u64)> {
    let mut found = BTreeMap::new();
    let mut open = vec![dir.to_owned()];
    while let Some(folder) = open.pop() {
        for row in fs::read_dir(folder).unwrap() {
            let path = row.unwrap().path();
            let meta = path.symlink_metadata().unwrap();
            let data = if meta.is_dir() {
                open.push(path.clone());
                Vec::new()
            } else if meta.is_symlink() {
                let target = fs::read_link(&path).unwrap();
                target.to_string_lossy().into_owned().into_bytes()
            } else {
                fs::read(&path).unwrap()
            };
            let hash = crate::cache::hash(data);
            found.insert(path, (meta.modified().ok(), meta.len(), hash));
        }
    }
    found
}
