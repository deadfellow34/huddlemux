//! Collects the names for `list`. The work runs in threads that send what they
//! have as they go. A slow project is cut where it stands, and a drive that has
//! stopped answering holds up a thread, not the caller.
use super::{Files, tidy};
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader, ErrorKind, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread::{self, Builder},
    time::{Duration, Instant},
};

/// Longest list. Of a larger project the entries closest to its root stay.
const COUNT: usize = 100_000;
/// Most text taken from one Git command.
const BYTES: u64 = 16 * 1024 * 1024;
/// Deepest folder that is opened outside Git.
const DEPTH: usize = 32;
/// When the search stops, and how long its last names may take to arrive.
const TIME: Duration = Duration::from_millis(1500);
const GRACE: Duration = Duration::from_millis(300);
/// Threads that look names up on disk, and how many names each one reports at
/// a time.
const WORKERS: usize = 8;
const BATCH: usize = 512;

/// Version control data, dependencies, caches and build output by the names
/// their tools use. Names people use as well, such as "build", "out" or "bin",
/// are not here: a file too many is better than one that cannot be found.
const SKIP: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".jj",
    "node_modules",
    "bower_components",
    "target",
    "dist",
    ".venv",
    "venv",
    "__pycache__",
    ".cache",
    ".next",
    ".nuxt",
    ".turbo",
    ".parcel-cache",
    ".gradle",
    ".tox",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".terraform",
    "DerivedData",
];
/// Files that mark any other folder as a cache or as a Python environment.
const MARKS: &[&str] = &["CACHEDIR.TAG", "pyvenv.cfg"];
/// Files that the system and Git leave everywhere.
const JUNK: &[&str] = &[".git", ".DS_Store", "Thumbs.db", "desktop.ini"];

/// Folders in the home folder that are offered but not opened, like the hidden
/// ones there. They belong to other programs, and macOS asks the user for
/// permission before each of them is read.
const PRIVATE: &[&str] = if cfg!(target_os = "macos") {
    &[
        "Desktop",
        "Documents",
        "Downloads",
        "Library",
        "Movies",
        "Music",
        "Pictures",
    ]
} else {
    &["AppData"]
};

enum Part {
    /// The folder can be read.
    Opened,
    Failed(ErrorKind),
    Names(Vec<String>),
    /// Something was left out.
    Cut,
}

/// One listing. Tests use other limits and their own Git setup.
#[derive(Clone)]
pub(super) struct Scan {
    pub dir: PathBuf,
    pub home: Option<PathBuf>,
    pub git: fn(&Path) -> Command,
    pub count: usize,
    pub time: Duration,
    pub grace: Duration,
}
impl Scan {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.into(),
            home: crate::model::home().map(PathBuf::from),
            git: crate::git::command,
            count: COUNT,
            time: TIME,
            grace: GRACE,
        }
    }

    pub fn run(self) -> Result<Files, String> {
        let end = Instant::now() + self.time;
        let (count, last) = (self.count, end + self.grace);
        let (tx, rx) = channel();
        Builder::new()
            .name("files".into())
            .spawn(move || self.gather(end, &tx))
            .map_err(|e| format!("Dosyalar listelenemedi, tekrar dene. {e}"))?;
        let (names, cut) = collect(&rx, last)?;
        Ok(tidy(names, cut, count))
    }

    fn gather(mut self, end: Instant, tx: &Sender<Part>) {
        let opened = match fs::read_dir(&self.dir) {
            Ok(_) => Part::Opened,
            Err(e) => Part::Failed(e.kind()),
        };
        let failed = matches!(opened, Part::Failed(_));
        if tx.send(opened).is_err() || failed {
            return;
        }
        // Links are resolved so that the folders above and the home folder are
        // recognised.
        if let Ok(real) = self.dir.canonicalize() {
            self.dir = real;
        }
        self.home = self.home.and_then(|h| h.canonicalize().ok());
        if self.home.as_ref() != Some(&self.dir) && self.known(end) {
            self.repository(end, tx)
        } else {
            self.walk(end, tx)
        }
    }

    /// Whether Git can list this folder. It cannot if it refuses the
    /// repository, and it has nothing to say about a folder that the repository
    /// around it ignores.
    fn known(&self, end: Instant) -> bool {
        let ignored = |options: &[&str]| {
            // check-ignore refuses the literal patterns that are set for every
            // Git command here. "." is safe without them.
            let question = ["--no-literal-pathspecs", "check-ignore", "-q", "."];
            self.names(&[options, &question].concat(), end).1
        };
        // Without a look for ".git" a Mac without developer tools would offer
        // to install them for every folder.
        if !self.dir.ancestors().any(|d| d.join(".git").exists()) {
            return false;
        }
        match ignored(&[]) {
            Some(1) => true,
            // Rules that begin with "*" say this about the top of their own
            // repository, and Git still lists what the next ones let in.
            Some(0) => ignored(&["--git-dir=.git"]) == Some(0),
            _ => false,
        }
    }

    /// Tracked files come from the index at once. Finding the untracked ones
    /// means reading every folder, so both run side by side and a deadline
    /// only cuts the second.
    fn repository(&self, end: Instant, tx: &Sender<Part>) {
        let (scan, sender) = (self.clone(), tx.clone());
        let untracked = Builder::new().spawn(move || scan.untracked(end, &sender));
        let (names, code) = self.names(&["ls-files", "-z", "--cached"], end);
        self.existing(&names, end, tx);
        if code != Some(0) {
            let _ = tx.send(Part::Cut);
        }
        if untracked.is_err() {
            self.untracked(end, tx)
        }
    }

    fn untracked(&self, end: Instant, tx: &Sender<Part>) {
        let args = ["ls-files", "-z", "--others", "--exclude-standard"];
        let (names, code) = self.names(&args, end);
        let _ = tx.send(Part::Names(names));
        if code != Some(0) {
            let _ = tx.send(Part::Cut);
        }
    }

    /// The names a Git command prints, each ended by a NUL, and its exit code.
    /// There is no code if it was stopped by the deadline or the size limit.
    fn names(&self, args: &[&str], end: Instant) -> (Vec<String>, Option<i32>) {
        let mut git = (self.git)(&self.dir);
        let Ok(mut git) = git.args(args).stderr(Stdio::null()).spawn() else {
            return (Vec::new(), None);
        };
        let (tx, rx) = channel();
        let out = git.stdout.take();
        let _ = Builder::new().spawn(move || out.map(|out| read(out, &tx)));
        let mut names = Vec::new();
        while let Ok(part) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            match part {
                Some(part) => names.extend(part),
                None => return (names, git.wait().ok().and_then(|s| s.code())),
            }
        }
        let _ = git.kill();
        // Even a killed process can hang in the system for a while.
        let _ = Builder::new().spawn(move || git.wait());
        (names, None)
    }

    /// Sends the names that are on disk. Git also lists files that were deleted
    /// or left out by a sparse checkout.
    fn existing(&self, names: &[String], end: Instant, tx: &Sender<Part>) {
        let size = names.len().div_ceil(WORKERS).max(BATCH);
        thread::scope(|s| {
            for part in names.chunks(size) {
                let work = move || self.check(part, end, tx);
                if Builder::new().spawn_scoped(s, work).is_err() {
                    work()
                }
            }
        })
    }

    fn check(&self, names: &[String], end: Instant, tx: &Sender<Part>) {
        for part in names.chunks(BATCH) {
            let found = part.iter().filter_map(|name| {
                if Instant::now() >= end {
                    // Better a file that is gone than a list without files.
                    return Some(name.clone());
                }
                let data = fs::symlink_metadata(self.dir.join(name)).ok()?;
                // A submodule is a plain name in the index and a folder here.
                let slash = if data.is_dir() { "/" } else { "" };
                Some(format!("{name}{slash}"))
            });
            if tx.send(Part::Names(found.collect())).is_err() {
                return;
            }
        }
    }

    /// Lists a folder that Git knows nothing about, level by level, so that a
    /// limit cuts the deepest entries. Links are listed but not followed.
    fn walk(&self, end: Instant, tx: &Sender<Part>) {
        // Enough for the first levels if Git has used up the time.
        let end = end.max(Instant::now() + self.grace / 3);
        let mut queue = VecDeque::from([(self.dir.clone(), String::new(), 0)]);
        let (mut count, mut cut) = (0, false);
        while count + queue.len() <= self.count
            && Instant::now() < end
            && let Some((dir, name, depth)) = queue.pop_front()
        {
            let Some((rows, whole)) = self.entries(&dir, depth, end) else {
                continue;
            };
            cut |= !whole;
            let at_home = self.home.as_ref() == Some(&dir);
            let mut names = Vec::new();
            for (row, folder) in rows {
                if !folder {
                    if !JUNK.contains(&row.as_str()) {
                        names.push(format!("{name}{row}"));
                    }
                } else if SKIP.contains(&row.as_str()) {
                    continue;
                } else if depth == DEPTH || at_home && private(&row) {
                    names.push(format!("{name}{row}/"));
                    cut = true;
                } else {
                    let path = dir.join(&row);
                    queue.push_back((path, format!("{name}{row}/"), depth + 1));
                }
            }
            if depth > 0 {
                names.push(name);
            }
            count += names.len();
            if tx.send(Part::Names(names)).is_err() {
                return;
            }
        }
        // What was found but not opened is still worth offering.
        cut |= !queue.is_empty();
        let rest = queue.into_iter().map(|(_, name, _)| name);
        let _ = tx.send(Part::Names(rest.filter(|n| !n.is_empty()).collect()));
        if cut {
            let _ = tx.send(Part::Cut);
        }
    }

    /// Files, links and folders (true) in `dir`, and whether these are all.
    /// Nothing for a folder that cannot be read or that marks itself as a cache.
    fn entries(
        &self,
        dir: &Path,
        depth: usize,
        end: Instant,
    ) -> Option<(Vec<(String, bool)>, bool)> {
        let mut rows = Vec::new();
        for row in fs::read_dir(dir).ok()?.flatten() {
            if rows.len() > self.count || Instant::now() >= end {
                return Some((rows, false));
            }
            let (Ok(name), Ok(kind)) = (row.file_name().into_string(), row.file_type()) else {
                continue;
            };
            if depth > 0 && MARKS.contains(&name.as_str()) {
                return None;
            }
            // Pipes and devices would block or confuse whoever opens them.
            if visible(&name) && (kind.is_dir() || kind.is_file() || kind.is_symlink()) {
                rows.push((name, kind.is_dir()));
            }
        }
        Some((rows, true))
    }
}

fn private(name: &str) -> bool {
    name.starts_with('.') || PRIVATE.contains(&name)
}

/// Names with control or direction characters do not fit into a line of text
/// and could pass for another file.
fn visible(name: &str) -> bool {
    !name
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

/// Passes names on as they arrive, up to the size limit, and nothing (None)
/// once it has seen the end of them.
fn read(out: impl Read, tx: &Sender<Option<Vec<String>>>) {
    let mut out = BufReader::with_capacity(64 * 1024, out.take(BYTES));
    let (mut names, mut name) = (Vec::new(), Vec::new());
    loop {
        name.clear();
        let read = out.read_until(0, &mut name);
        if name.pop() != Some(0) {
            // The end, or a name that was cut and must not be offered.
            if matches!(read, Ok(0)) && out.get_ref().limit() > 0 {
                let _ = tx.send(None);
            }
            return;
        }
        // Other encodings cannot be written in a message.
        match std::str::from_utf8(&name) {
            Ok(text) if visible(text) => names.push(text.to_owned()),
            _ => {}
        }
        // The end of the next name is not here yet and may take a while.
        if !out.buffer().contains(&0) && tx.send(Some(std::mem::take(&mut names))).is_err() {
            return;
        }
    }
}

fn collect(rx: &Receiver<Part>, end: Instant) -> Result<(Vec<String>, bool), String> {
    let (mut names, mut opened, mut cut) = (Vec::new(), false, false);
    loop {
        match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(Part::Opened) => opened = true,
            Ok(Part::Failed(kind)) => return Err(failure(kind).into()),
            Ok(Part::Names(part)) => names.extend(part),
            Ok(Part::Cut) => cut = true,
            Err(RecvTimeoutError::Disconnected) if opened => return Ok((names, cut)),
            Err(_) if opened => return Ok((names, true)),
            Err(_) => return Err(failure(ErrorKind::TimedOut).into()),
        }
    }
}

fn failure(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NotFound => {
            "Proje klasörü bulunamadı. Taşındıysa veya silindiyse projeyi yeniden seç."
        }
        ErrorKind::NotADirectory => "Bu yol bir klasör değil. Proje klasörünü yeniden seç.",
        ErrorKind::PermissionDenied => {
            "Proje klasörü okunamıyor. Huddlemux’un bu klasöre izni olduğunu kontrol et, sonra tekrar dene."
        }
        _ => "Proje klasörü yanıt vermiyor. Bağlı olduğu sürücüyü kontrol et, sonra tekrar dene.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_and_readable_names_are_taken() {
        // A few bytes at a time, as from a slow drive.
        struct Slow<'a>(&'a [u8], usize);
        impl Read for Slow<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = self.1.min(buf.len());
                self.0.read(&mut buf[..n])
            }
        }
        let odd = b"a\0\xff\xfe\0iki\nsat\xc4\xb1r\0\xe2\x80\xaetxt.exe\0b\0";
        for (text, names, whole) in [
            (&b""[..], "", true),
            ("iç/ö.rs\0-a b.txt\0".as_bytes(), "iç/ö.rs|-a b.txt", true),
            // Git was stopped in the middle of "yarım.txt".
            (b"a.txt\0b.txt\0yar", "a.txt|b.txt", false),
            (odd, "a|b", true),
        ] {
            for size in [1, 8, 1024] {
                let (tx, rx) = channel();
                read(Slow(text, size), &tx);
                drop(tx);
                let parts: Vec<_> = rx.iter().collect();
                assert_eq!(parts.last() == Some(&None), whole);
                let got: Vec<_> = parts.into_iter().flatten().flatten().collect();
                assert_eq!(got.join("|"), names);
            }
        }
    }

    #[test]
    fn endless_output_is_cut_even_between_two_names() {
        let name = [&[b'a'; 1023][..], b"\0"].concat();
        let most = BYTES as usize / name.len();
        let (tx, rx) = channel();
        read(name.repeat(most + 1).as_slice(), &tx);
        drop(tx);
        // Without the mark of the end, or it would pass for all there is.
        let parts: Option<Vec<_>> = rx.iter().collect();
        assert_eq!(parts.unwrap().concat().len(), most);
    }

    #[test]
    fn a_search_that_runs_out_of_time_says_so() {
        let scan = Scan {
            grace: Duration::ZERO,
            ..Scan::new(&std::env::temp_dir())
        };
        let (tx, rx) = channel();
        scan.walk(Instant::now(), &tx);
        assert!(rx.try_iter().any(|part| matches!(part, Part::Cut)));
        let (rows, whole) = scan.entries(Path::new("/"), 0, Instant::now()).unwrap();
        assert!(rows.is_empty() && !whole);
        // Files that Git tracks are offered without a look at the disk then.
        scan.check(&["yok/a.txt".into()], Instant::now(), &tx);
        let part = rx.try_recv();
        assert!(matches!(part, Ok(Part::Names(names)) if names == ["yok/a.txt"]));
    }

    #[test]
    fn every_failure_says_what_to_do() {
        for (kind, help) in [
            (ErrorKind::NotFound, "projeyi yeniden seç"),
            (ErrorKind::NotADirectory, "Proje klasörünü yeniden seç"),
            (ErrorKind::PermissionDenied, "izni olduğunu kontrol et"),
            (ErrorKind::Other, "sürücüyü kontrol et"),
        ] {
            assert!(failure(kind).contains(help));
        }
    }

    #[test]
    fn a_silent_drive_does_not_hold_up_the_caller() {
        let (tx, rx) = channel();
        let now = Instant::now;
        assert!(collect(&rx, now()).unwrap_err().contains("yanıt vermiyor"));
        tx.send(Part::Opened).unwrap();
        tx.send(Part::Names(vec!["a.txt".into()])).unwrap();
        // The sender is still there, so more could have come.
        assert_eq!(collect(&rx, now()).unwrap(), (vec!["a.txt".into()], true));
        tx.send(Part::Opened).unwrap();
        drop(tx);
        assert_eq!(collect(&rx, now()).unwrap(), (vec![], false));
    }
}
