//! A commit is prepared in a copy of the index. The real one keeps every other staged change
//! and does not move before the commit exists, so nothing has to be repaired after a failure.
//! Meanwhile it is locked.
//!
//! `git commit --only` does the same inside Git, but it cannot take files that are not tracked
//! yet, a file that only leaves the index, or a name that changes in case alone.
use super::super::run::{self, Place};
use super::super::status::{Kind, Row};
use super::{Job, Path, PathBuf, Result, Temp};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    io::{self, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// Mode and id of a file, ready for `git update-index --index-info`. Only zeros mean no file.
pub(super) type Version = String;
pub(super) const NONE: &str = "000000 ";
/// Version before and after, by path.
pub(super) type Edits = BTreeMap<String, (Version, Version)>;

/// The changes of a commit in terms of paths: what to read from disk and what to drop.
struct Plan<'a> {
    add: Vec<&'a str>,
    drop: Vec<&'a str>,
}
impl<'a> Plan<'a> {
    fn new(rows: &'a [Row]) -> Self {
        let (gone, there): (Vec<_>, Vec<_>) =
            rows.iter().partition(|r| r.change.kind == Kind::Deleted);
        let add = there.iter().map(|r| &*r.change.path).collect::<Vec<_>>();
        let old = rows.iter().map(|r| &*r.change.from);
        let drop = gone
            .iter()
            .map(|r| &*r.change.path)
            // The old name of a rename may be in use again.
            .chain(old.filter(|from| !from.is_empty() && !add.contains(from)))
            .collect();
        Self { add, drop }
    }
}

/// Editors and prompts lock the index for a moment. Waits in milliseconds, then no more.
const PAUSES: [u64; 6] = [50, 150, 300, 600, 1200, 0];

/// Keeps the real index locked. Whoever commits from an index that does not know our files yet
/// takes them back out of the history, without noticing.
///
/// The lock belongs to a Git that waits for its input, so it cannot outlive this program.
pub(super) struct Lock {
    git: Child,
    input: Option<ChildStdin>,
    turn: Turn,
}
impl Lock {
    /// Hold the real index while a discard or its undo checks the selected versions.
    pub(super) fn checked(place: &Place) -> Result<Self> {
        let lock = Self::new(place)?;
        if !lock.holds() {
            return Err(run::explain("index.lock"));
        }
        Ok(lock)
    }
    pub(super) fn apply(self, lines: &str) -> Result<()> {
        if !lines.is_empty() && (!self.holds() || !self.write(lines)) {
            return Err(run::SEALED.into());
        }
        Ok(())
    }
    fn new(place: &Place) -> Result<Self> {
        let index = place.git.join("index");
        // When the index is a link, Git locks the file it leads to.
        let mut path = fs::canonicalize(&index).unwrap_or(index).into_os_string();
        path.push(".lock");
        for pause in PAUSES {
            if let Some(turn) = Turn::take(path.clone().into()) {
                return Self::start(place, turn);
            }
            thread::sleep(Duration::from_millis(pause));
        }
        Err(run::explain("index.lock"))
    }
    fn start(place: &Place, turn: Turn) -> Result<Self> {
        let mut git = run::local(&place.root);
        git.args(INFO)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut git = git.spawn().map_err(run::unstarted)?;
        let input = git.stdin.take();
        let mut lock = Self { git, input, turn };
        let start = Instant::now();
        while !lock.holds() && start.elapsed() < Duration::from_secs(5) {
            if !matches!(lock.git.try_wait(), Ok(None)) {
                break;
            }
            thread::sleep(Duration::from_millis(3));
        }
        Ok(lock)
    }
    fn holds(&self) -> bool {
        self.turn.0.exists()
    }
    /// Changes the index and unlocks it. False when nothing was changed.
    fn write(mut self, lines: &str) -> bool {
        if let Some(mut pipe) = self.input.take() {
            let lines = lines.to_owned();
            thread::spawn(move || {
                let _ = pipe.write_all(lines.as_bytes());
            });
        }
        self.end(run::LOCAL)
    }
    /// Stops it when it takes longer. True when Git was content.
    fn end(&mut self, time: Duration) -> bool {
        self.wait(time).unwrap_or_else(|| {
            let _ = self.git.kill();
            self.wait(Duration::from_secs(1));
            false
        })
    }
    fn wait(&mut self, time: Duration) -> Option<bool> {
        let start = Instant::now();
        loop {
            if let Ok(Some(status)) = self.git.try_wait() {
                return Some(status.success());
            }
            if start.elapsed() >= time {
                return None;
            }
            thread::sleep(Duration::from_millis(3));
        }
    }
}
impl Lock {
    /// Unlocks the index and changes nothing at all.
    ///
    /// Without input Git would end as well, but it may write the entries in another form
    /// first. At a line it cannot read it gives up and takes its lock along. A signal does not
    /// do: shortly after the lock was made it can leave the file behind for good.
    fn release(&mut self) {
        if let Some(mut pipe) = self.input.take() {
            let _ = pipe.write_all(b"-\0");
        }
        self.end(Duration::from_secs(10));
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        self.release()
    }
}

/// The file that locks an index. Two commits of this program that start at the same time could
/// not tell whose Git was faster, so they take turns.
struct Turn(PathBuf);
impl Turn {
    fn all() -> MutexGuard<'static, BTreeSet<PathBuf>> {
        static ALL: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
        ALL.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn take(lock: PathBuf) -> Option<Self> {
        // Made only when it is ours, because dropping one ends the turn.
        if lock.exists() || !Self::all().insert(lock.clone()) {
            return None;
        }
        Some(Self(lock))
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        Self::all().remove(&self.0);
    }
}

pub(super) struct Index<'a> {
    place: &'a Place,
    /// The commit that the real index belongs to, or the empty tree.
    base: String,
    file: PathBuf,
    /// What the commit holds unless a hook changes it.
    tree: String,
    chosen: HashSet<&'a str>,
    /// What was staged for the chosen paths before.
    before: Edits,
    lock: Option<Lock>,
}
impl<'a> Index<'a> {
    /// The copy holds HEAD with the chosen changes as they are on disk, and nothing else. Of
    /// the files in `parts` it holds only what the patch of each brings.
    pub fn build(
        place: &'a Place,
        base: String,
        rows: &'a [Row],
        parts: &[(&str, &[u8])],
        temp: &Temp,
        job: &Job<'_>,
    ) -> Result<Self> {
        let plan = Plan::new(rows);
        let mut index = Self {
            place,
            base,
            file: temp.file("index"),
            tree: String::new(),
            chosen: plan.add.iter().chain(&plan.drop).copied().collect(),
            before: Edits::new(),
            lock: None,
        };
        copy(&place.git.join("index"), &index.file)
            .map_err(|e| format!("Hazırlık alanı okunamadı. Tekrar dene. {e}"))?;
        let none = format!("{NONE}{}", "0".repeat(index.base.len()));
        let mut lines = plan.drop.iter().map(|p| line(&none, p)).collect::<Vec<_>>();
        for (path, versions) in edits(index.git().args(STAGED).arg(&index.base))? {
            let own = index.chosen.contains(&*path);
            if !own || parts.iter().any(|(part, _)| **part == *path) {
                lines.push(line(&versions.0, &path));
            }
            if own {
                index.before.insert(path, versions);
            }
        }
        index.feed(index.git().args(INFO), lines.concat(), job)?;
        let add = plan
            .add
            .iter()
            .filter(|p| !parts.iter().any(|(part, _)| part == *p))
            .map(|p| format!("{p}\0"))
            .collect::<String>();
        let mut git = index.git();
        git.args(["update-index", "--add", "--replace", "-z", "--stdin"]);
        index.feed(&mut git, add, job)?;
        for (_, patch) in parts {
            let mut git = index.git();
            git.args(["apply", "--cached", "--whitespace=nowarn"])
                .args(["--no-ignore-whitespace", "-"]);
            index.feed(&mut git, *patch, job)?;
        }
        index.tree = index.write_tree()?;
        Ok(index)
    }
    pub fn path(&self) -> &Path {
        &self.file
    }
    /// From here to `settle` nobody else can stage or commit anything.
    pub fn lock(&mut self) -> Result<()> {
        self.lock = None;
        self.lock = Some(Lock::new(self.place)?);
        Ok(())
    }
    /// False when the lock was somebody else's, who took it in the same moment and is done now.
    pub fn locked(&self) -> bool {
        self.lock.as_ref().is_some_and(Lock::holds)
    }
    fn git(&self) -> Command {
        let mut git = run::local(&self.place.root);
        git.env("GIT_INDEX_FILE", &self.file);
        git
    }
    /// Filters such as Git LFS may read very large files here, so the time of the job counts.
    fn feed(&self, git: &mut Command, input: impl Into<Vec<u8>>, job: &Job<'_>) -> Result<()> {
        let input = input.into();
        if input.is_empty() {
            return Ok(());
        }
        let answer = run::gather_within(git, input, job.limit())?;
        if answer.code == Some(0) {
            return Ok(());
        }
        Err(run::explain(&answer.err))
    }
    /// The chosen files may be back to what HEAD has.
    pub fn is_empty(&self) -> Result<bool> {
        Ok(edits(self.git().args(STAGED).arg(&self.base))?.is_empty())
    }
    /// What the new commit can hold. After the commit a hook may change the copy once more.
    pub fn trees(&self) -> Vec<String> {
        [self.tree.clone()]
            .into_iter()
            .chain(self.write_tree())
            .collect()
    }
    fn write_tree(&self) -> Result<String> {
        // Left behind when Git was killed. Nobody else uses this copy.
        let _ = fs::remove_file(self.file.with_extension("lock"));
        let answer = run::gather(self.git().arg("write-tree"), vec![])?;
        match answer.code {
            Some(0) => Ok(String::from_utf8_lossy(&answer.out).trim().into()),
            _ => Err(run::explain(&answer.err)),
        }
    }
    /// Lets the real index follow the new commit and unlocks it. Whatever else is staged there
    /// stays. Can be called again, because a hook may commit too.
    pub fn settle(&mut self, new: &str) -> Result<()> {
        let real = || run::local(&self.place.root);
        let staged = edits(real().args(STAGED).arg(&self.base))?;
        let mut tree = real();
        tree.args([
            "diff-tree",
            "-r",
            "--raw",
            "-z",
            "--no-renames",
            "--no-abbrev",
        ]);
        // Something that was staged for the file in the meantime is newer than the commit. And
        // a hook can add files of its own, for which the user prepared something else.
        let untouched = |path: &String| match self.chosen.contains(&**path) {
            true => staged.get(path) == self.before.get(path),
            false => !staged.contains_key(path),
        };
        let mut after = edits(tree.args([&*self.base, new]))?;
        // A chosen file can be back to what HEAD has while something else is staged for it.
        for (path, (old, _)) in &self.before {
            let same = || (old.clone(), old.clone());
            after.entry(path.clone()).or_insert_with(same);
        }
        let lines = after.iter().filter(|(path, _)| untouched(path));
        let lines = lines.map(|(path, (_, new))| line(new, path));
        let lines = lines.collect::<Vec<_>>();
        // A file has to leave before a folder of the same name can come.
        let (gone, there): (Vec<_>, Vec<_>) = lines.into_iter().partition(|l| l.starts_with(NONE));
        let input = [gone, there].concat().concat();
        let written = self.lock.take().is_some_and(|lock| lock.write(&input));
        if !written && !input.is_empty() {
            self.insist(&input)?;
        }
        self.base = new.into();
        self.before.clear();
        Ok(())
    }
    /// Without the lock, for a second round or after somebody deleted it.
    fn insist(&self, input: &str) -> Result<()> {
        let mut last = Ok(());
        for pause in PAUSES {
            last = run::feed(run::local(&self.place.root).args(INFO), input.into());
            if last.is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(pause));
        }
        last
    }
    /// Only saves time: without it Git reads the new files again at every look.
    pub fn refresh(&self) {
        // That it fails when some files differ is normal.
        let mut git = run::local(&self.place.root);
        let _ = run::gather(git.args(["update-index", "-q", "--refresh"]), vec![]);
    }
}

pub(super) const INFO: [&str; 3] = ["update-index", "-z", "--index-info"];
pub(super) const STAGED: [&str; 7] = [
    "diff-index",
    "--cached",
    "--raw",
    "-z",
    "--no-renames",
    "--no-abbrev",
    "--ignore-submodules=none",
];
pub(super) fn line(version: &str, path: &str) -> String {
    format!("{version}\t{path}\0")
}

/// Git compares times to know which files it has to read again. A copy that is younger than
/// the original would hide a file that changed in the same moment as the index.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let time = match fs::metadata(from) {
        Ok(meta) => meta.modified()?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    fs::copy(from, to)?;
    fs::File::options().write(true).open(to)?.set_modified(time)
}

/// Reads `:100644 100755 <old> <new> M`, NUL, name, NUL.
pub(super) fn edits(git: &mut Command) -> Result<Edits> {
    let mut all = Edits::new();
    let (mut open, mut odd) = (None, false);
    run::records(git, &mut |record| {
        let Some(versions) = open.take() else {
            let text = String::from_utf8_lossy(record);
            let mut parts = text.trim_start_matches(':').split(' ');
            let mut next = || parts.next().unwrap_or_default();
            let (old, new) = (next().to_owned(), next().to_owned());
            open = Some((format!("{old} {}", next()), format!("{new} {}", next())));
            return true;
        };
        match std::str::from_utf8(record) {
            Ok(path) => drop(all.insert(path.into(), versions)),
            Err(_) => odd = true,
        }
        !odd
    })?;
    if odd {
        return Err(
            "Hazırlık alanında adı UTF-8 olmayan bir dosya var. Bu commit’i terminalde yap.".into(),
        );
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::super::super::fixture::Repo;
    use super::*;

    #[test]
    fn a_lock_that_is_given_back_at_once_leaves_nothing_behind() {
        let r = Repo::new();
        let place = Place::find(&r.dir).unwrap();
        let index = || fs::read(r.path(".git/index")).unwrap();
        let before = index();
        for _ in 0..20 {
            let mut lock = Lock::new(&place).unwrap();
            assert!(lock.holds());
            lock.release();
            // Git gave up by itself. One that a signal ended would have no code.
            let ended = lock.git.try_wait().unwrap().unwrap();
            assert_eq!(ended.code(), Some(128));
            assert!(!lock.holds());
        }
        assert_eq!(index(), before);
    }
}
