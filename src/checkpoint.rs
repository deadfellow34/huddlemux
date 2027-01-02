//! Lightweight per-turn file checkpoints using a private temporary Git index
//! (`GIT_INDEX_FILE` + `git write-tree`) so HEAD, branches, and the user's staging area
//! are never modified. Works both locally and over SSH.
use crate::{
    cache::hash,
    json::{Value, quote},
    model::{clean, safe_id},
    system, time,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::Duration,
};

mod replace;

const MAX_CHECKPOINTS: usize = 30;
/// Names of missing files that the list keeps.
const MISSING: usize = 20;
/// Its files would change under the hands of an assistant, or it would write over them.
pub const AT_WORK: &str = "Bu klasörde bir asistan ya da alt ajan çalışıyor. Bitince veya onu durdurunca geri alabilirsin.";
/// It would hold a part of what the restore brings back.
pub const COMING: &str = "Bu klasörün anlık görüntüsü hâlâ alınıyor. Bitince yeniden dene.";
/// Label of the state that a restore has replaced.
const BEFORE: &str = "Geri almadan önceki hal";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: String,
    pub at: i64,
    pub label: String,
    /// Git tree OID captured with a private index.
    pub tree: String,
    /// What is not in it, because Git could not read it. A folder ends with a slash. The list
    /// on disk has only the first ones.
    pub missing: Vec<String>,
}
/// The state of the folder as a tree, and what is missing in that.
#[derive(Clone, PartialEq, Eq)]
struct Taken {
    tree: String,
    missing: Vec<String>,
}
/// Whether a file is one of these, or lies in a folder that is.
fn among(missing: &[String], path: &str) -> bool {
    let holds = |name: &String| name.ends_with('/') && path.starts_with(name.as_str());
    missing.iter().any(|name| name == path || holds(name))
}

/// A snapshot that was asked for and is not there yet. An answer that is asked for after it
/// waits, also in another process, so that nothing of it gets into the snapshot.
pub struct Coming {
    path: PathBuf,
    // It ends with the process, whatever happens to that.
    _held: system::Lock,
}
impl Drop for Coming {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Checkpoint {
    /// Beside the other locks, so that only lists stand where the lists are.
    fn locks(base: &Path, dir: &Path) -> PathBuf {
        let list = Self::store_path(base, dir);
        let name = list.file_stem().unwrap_or_default().to_string_lossy();
        base.join("locks").join(format!("checkpoint-{name}"))
    }
    /// The list still belongs to the folder that requested the snapshot. Git
    /// reads the entire worktree, though. Find its nearest .git (directory or
    /// worktree file) without waiting for a Git process on the window thread.
    fn marks(base: &Path, dir: &Path) -> PathBuf {
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
        let root = dir.ancestors().find(|p| p.join(".git").exists());
        Self::locks(base, root.unwrap_or(&dir)).with_extension("coming")
    }
    /// Says that a snapshot is asked for, before anybody begins with it.
    pub fn coming(dir: &Path) -> Result<Coming, String> {
        Self::coming_in(&system::own()?, dir)
    }
    pub fn coming_in(base: &Path, dir: &Path) -> Result<Coming, String> {
        let marks = Self::marks(base, dir);
        system::private(&marks).map_err(|e| e.to_string())?;
        let code = crate::remote::random_code()?;
        // Nobody sees it before it is locked. It would count as left behind until then, and
        // one whose lock failed would stay.
        let begun = marks.with_extension(&code);
        let path = marks.join(code);
        let held = system::lock(&begun, false).and_then(|held| {
            fs::rename(&begun, &path).map_err(|e| e.to_string())?;
            Ok(held)
        });
        let held = held.inspect_err(|_| {
            let _ = fs::remove_file(&begun);
        })?;
        Ok(Coming { path, _held: held })
    }
    fn all_marks(base: &Path, dir: &Path) -> impl Iterator<Item = PathBuf> + use<> {
        let marks = fs::read_dir(Self::marks(base, dir)).into_iter().flatten();
        marks.flatten().map(|e| e.path())
    }
    /// Somebody still takes the snapshot with this mark. One that was left behind goes.
    fn is_coming(mark: &Path) -> bool {
        if !mark.exists() {
            return false;
        }
        match system::lock(mark, false) {
            Ok(_left) => {
                let _ = fs::remove_file(mark);
                false
            }
            // Of another error nobody can say when it is over.
            Err(why) => why == system::HELD,
        }
    }
    /// Somebody takes a snapshot of this folder now. It would hold a part of what changes.
    pub fn is_taken(base: &Path, dir: &Path) -> bool {
        Self::all_marks(base, dir).any(|mark| Self::is_coming(&mark))
    }
    /// Waits for the snapshots that were asked for up to now, as long as `goes_on` says so.
    pub fn wait(dir: &Path, goes_on: impl Fn() -> bool) {
        if let Ok(base) = system::own() {
            Self::wait_in(&base, dir, goes_on)
        }
    }
    pub fn wait_in(base: &Path, dir: &Path, goes_on: impl Fn() -> bool) {
        for mark in Self::all_marks(base, dir) {
            while Self::is_coming(&mark) && goes_on() {
                thread::sleep(Duration::from_millis(20))
            }
        }
    }
    fn store_path(base: &Path, dir: &Path) -> PathBuf {
        let canon = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        base.join("checkpoints").join(format!(
            "{:016x}.json",
            hash(canon.to_string_lossy().as_ref())
        ))
    }

    /// Only a missing file has none. One that cannot be read or is damaged is an error, else the
    /// next snapshot would take the place of all the others.
    pub fn list(dir: &Path) -> Result<Vec<Self>, String> {
        Self::list_in(&system::own()?, dir)
    }

    pub fn list_in(base: &Path, dir: &Path) -> Result<Vec<Self>, String> {
        let mut all = Vec::new();
        system::record(&Self::store_path(base, dir), |v| {
            let Value::Array(rows) = &v["items"] else {
                return false;
            };
            let mut ids = std::collections::HashSet::new();
            if !v.unique_object()
                || rows.len() > MAX_CHECKPOINTS
                || !rows.iter().all(|row| {
                    let id = row["id"].text();
                    let tree = row["tree"].text();
                    row.unique_object()
                        && safe_id(id)
                        && ids.insert(id)
                        && row["at"].number::<i64>().is_some()
                        && matches!(row["label"], Value::String(_))
                        && (7..=64).contains(&tree.len())
                        && tree.bytes().all(|b| b.is_ascii_hexdigit())
                })
            {
                return false;
            }
            all = decode_list(v);
            true
        })?;
        Ok(all)
    }

    /// Captures a clean Git tree snapshot of the working tree without touching HEAD or `.git/index`.
    pub fn capture(dir: &Path, label: &str) -> Result<Self, String> {
        let base = system::own()?;
        Self::capture_in(&base, dir, label)
    }

    pub fn capture_in(base: &Path, dir: &Path, label: &str) -> Result<Self, String> {
        let _mark = Self::coming_in(base, dir)?;
        let top = git_root(dir)?;
        let _guard = system::lock(&Self::locks(base, &top).with_extension("tree"), true)?;
        let index = Index::new(base, &top)?;
        let taken = index.work_tree()?;
        Self::keep(base, dir, label, taken, None, Self::lock_list(base, dir)?)
    }
    /// The first of these files of the folder that it lacks. Nothing could bring that one back.
    pub fn lacks<'a>(
        &self,
        dir: &Path,
        mut files: impl Iterator<Item = &'a str>,
    ) -> Result<Option<&'a str>, String> {
        if self.missing.is_empty() {
            return Ok(None);
        }
        let plain = |path: PathBuf| path.canonicalize().unwrap_or(path);
        let (top, dir) = (plain(git_root(dir)?), plain(dir.to_owned()));
        // Part by part: a long path of Windows knows no other separator than its own.
        let at = |base: &Path, name: &str| -> PathBuf {
            let parts = name.split('/').filter(|part| !part.is_empty());
            base.iter().chain(parts.map(AsRef::as_ref)).collect()
        };
        let gone: Vec<_> = self.missing.iter().map(|name| at(&top, name)).collect();
        let lacks = |file: &&str| gone.iter().any(|gone| at(&dir, file).starts_with(gone));
        Ok(files.find(lacks))
    }
    /// The words for what is missing in it. Empty when nothing is.
    pub fn told_missing(&self) -> String {
        if self.missing.is_empty() {
            return String::new();
        }
        let mut names: Vec<_> = self.missing.iter().take(3).map(|n| clean(n)).collect();
        if self.missing.len() > names.len() {
            names.push("…".into())
        }
        let names = names.join(", ");
        format!("Git’in okuyamadığı şunlar içinde yok: {names}")
    }

    fn lock_list(base: &Path, dir: &Path) -> Result<system::Lock, String> {
        system::private(&base.join("locks")).map_err(|e| e.to_string())?;
        system::lock(&Self::locks(base, dir).with_extension("lock"), true)
    }

    /// Puts a state at the top of the list. The oldest falls out, but never `spare`.
    fn keep(
        base: &Path,
        dir: &Path,
        label: &str,
        Taken { tree, missing }: Taken,
        spare: Option<&str>,
        _list: system::Lock,
    ) -> Result<Self, String> {
        let now = time::now();
        let mut all = Self::list_in(base, dir)?;
        let nth = all.len();
        let cp = Self {
            id: format!(
                "cp-{now}-{:08x}",
                hash((dir, label, &tree, nth, now)) as u32
            ),
            at: now,
            label: clean(label).chars().take(120).collect(),
            tree,
            missing,
        };
        all.retain(|c| c.id != cp.id);
        all.insert(0, cp.clone());
        while all.len() > MAX_CHECKPOINTS {
            let oldest = all.iter().rposition(|c| Some(&*c.id) != spare);
            all.remove(oldest.unwrap_or(MAX_CHECKPOINTS));
        }
        system::atomic(&Self::store_path(base, dir), encode_list(&all).as_bytes())
            .map_err(|e| e.to_string())?;
        Ok(cp)
    }

    /// Restores working tree files back to the captured checkpoint tree (without changing HEAD).
    ///
    /// The state before it becomes a checkpoint of its own, so nothing is lost by it. Files that
    /// are newer than the checkpoint stay, and nothing is touched when a file could be lost.
    pub fn restore(dir: &Path, id: &str) -> Result<Checkpoint, String> {
        let base = system::own()?;
        Self::restore_in(&base, dir, id)
    }

    pub fn restore_in(base: &Path, dir: &Path, id: &str) -> Result<Checkpoint, String> {
        if !safe_id(id) {
            return Err("Geçersiz anlık görüntü kimliği.".into());
        }
        // Publish first, so a second restore cannot pass the same check.
        // A capture arriving after the check must wait for the tree lock.
        let mark = Self::coming_in(base, dir)?;
        if Self::all_marks(base, dir).any(|p| p != mark.path && Self::is_coming(&p)) {
            return Err(COMING.into());
        }
        let all = Self::list_in(base, dir)?;
        let cp = all
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| "Anlık görüntü bulunamadı.".to_owned())?;
        let top = git_root(dir)?;
        let _guard = system::lock(&Self::locks(base, &top).with_extension("tree"), false)
            .map_err(|e| if e == system::HELD { COMING.into() } else { e })?;
        let index = Index::new(base, &top)?;
        let now = index.work_tree()?;
        let moves = index.moves(&now.tree, &cp.tree)?;
        let moves = index.changed(moves);
        if moves.is_empty() {
            return Err("Dosyalar zaten bu anlık görüntüdeki gibi.".into());
        }
        if let Some(m) = moves.iter().find(|m| among(&now.missing, &m.path)) {
            return Err(format!(
                "Geri alınmadı: {} şu an saklanamıyor. Ya okunamıyor ya da içinde commit’i olmayan bir Git deposu var. Hiçbir dosyaya dokunulmadı.",
                clean(&m.path)
            ));
        }
        if let Some(why) = moves.iter().find_map(|m| m.obstacle(&top)) {
            return Err(why);
        }
        index.complete(&moves)?;
        index.git(&["read-tree", &cp.tree], None)?;
        // A save while this lock was held by another process must cancel the
        // restore before even the oldest entry of a full list is replaced.
        let list = Self::lock_list(base, dir)?;
        replace::checked(base, &index, &now, &cp.tree, &moves, || {
            let label = format!("{BEFORE} · {}", cp.label);
            Self::keep(base, dir, &label, now.clone(), Some(id), list).map(|_| ())
        })?;
        Ok(cp)
    }
}

/// A private index of the repository, which is gone with this value.
struct Index<'a> {
    top: &'a Path,
    path: PathBuf,
}
impl Drop for Index<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// One file that a checkpoint would write.
#[derive(PartialEq, Eq)]
struct Move {
    path: String,
    /// Mode in the working tree now. All zeros: Git does not see a file there.
    old: String,
    /// Mode in the checkpoint.
    new: String,
    blob: String,
}
const NOTHING: &str = "000000";
const MODULE: &str = "160000";
const PROGRAM: &str = "100755";
/// Whether a file can be run as a program. None where files say nothing of it.
fn runs(file: &Path) -> Option<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(file).ok()?.permissions().mode();
        Some(mode & 0o100 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        None
    }
}

/// Two names of one file on disk.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let id = |path: &Path| path.symlink_metadata().map(|m| (m.dev(), m.ino()));
        matches!((id(a), id(b)), (Ok(a), Ok(b)) if a == b)
    }
    #[cfg(not(unix))]
    {
        matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
    }
}

impl Move {
    /// Why this one would cost a file that nobody has saved.
    fn obstacle(&self, top: &Path) -> Option<String> {
        let name = clean(&self.path);
        let mut above = PathBuf::from(top);
        let mut parts = Path::new(&self.path).components().peekable();
        while let Some(part) = parts.next() {
            above.push(part);
            let Ok(there) = fs::symlink_metadata(&above) else {
                return None;
            };
            if parts.peek().is_some() {
                if !there.is_dir() {
                    let there = above.strip_prefix(top).unwrap_or(&above);
                    return Some(format!(
                        "Geri alınmadı: {name} için klasör gerekiyor ama yerinde bir dosya var ({}). Hiçbir dosyaya dokunulmadı.",
                        clean(&there.to_string_lossy())
                    ));
                }
            } else if there.is_dir() {
                return Some(format!(
                    "Geri alınmadı: {name} dosyasının yerinde artık bir klasör var. Hiçbir dosyaya dokunulmadı."
                ));
            } else if self.old == NOTHING {
                return Some(format!(
                    "Geri alınmadı: {name} şu an Git’in yok saydığı bir dosya, üzerine yazılırsa geri gelmez. Hiçbir dosyaya dokunulmadı."
                ));
            }
        }
        None
    }
}

impl<'a> Index<'a> {
    fn new(base: &Path, top: &'a Path) -> Result<Self, String> {
        static NTH: AtomicU64 = AtomicU64::new(0);
        let folder = base.join("checkpoints");
        system::private(&folder).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let folder = crate::git::storage_dir(folder);
        let nth = NTH.fetch_add(1, Ordering::Relaxed);
        let name = format!("{}-{nth}-{:x}.idx", std::process::id(), time::now());
        let path = folder.join(name);
        Ok(Self { top, path })
    }
    fn git(&self, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
        git_cmd(self.top, &self.path, args, input)
    }
    /// The tree of what lies in the folder now, without the files that Git ignores.
    fn work_tree(&self) -> Result<Taken, String> {
        // A repository without a commit has no HEAD, and then the index begins empty.
        let _ = self.git(&["read-tree", "HEAD"], None);
        let missing = self.add()?;
        let tree = String::from_utf8_lossy(&self.git(&["write-tree"], None)?)
            .trim()
            .to_owned();
        if tree.len() < 7 || !tree.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Geçersiz anlık görüntü ağacı.".into());
        }
        Ok(Taken { tree, missing })
    }
    /// Takes in all files, and tells which ones Git could not: another program holds one, its
    /// rights forbid it, or there is a repository without a commit. Those are in the index in
    /// no version at all, so a restore leaves them alone.
    fn add(&self) -> Result<Vec<String>, String> {
        let out = crate::git::command(self.top)
            .env("GIT_INDEX_FILE", &self.path)
            .args(["add", "-A", "--ignore-errors"])
            .output()
            .map_err(|e| format!("Git çalıştırılamadı: {e}"))?;
        match out.status.code() {
            Some(0) => return Ok(Vec::new()),
            // It went on after what it could not read. Anything else is a real failure.
            Some(1) => {}
            _ => return Err(refused(&out.stderr)),
        }
        // Of a file that HEAD has, the index still holds that version and not the one on disk.
        let differ = ["diff-files", "-z", "--name-only", "--ignore-submodules=all"];
        let stale = self.git(&differ, None)?;
        self.git(
            &["update-index", "--force-remove", "-z", "--stdin"],
            Some(&stale),
        )?;
        let new = ["ls-files", "-z", "--others", "--exclude-standard"];
        let new = self.git(&new, None)?;
        let names = stale.split(|b| *b == 0).chain(new.split(|b| *b == 0));
        let names = names.filter(|name| !name.is_empty());
        let names: std::collections::BTreeSet<_> = names
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect();
        // Nobody knows what is ignored then, and a secret would be taken in.
        let rules = |name: &String| name.rsplit('/').next() == Some(".gitignore");
        if names.iter().any(rules) {
            return Err(refused(&out.stderr));
        }
        Ok(names.into_iter().collect())
    }
    /// What differs, without the files that are only there now.
    fn moves(&self, now: &str, then: &str) -> Result<Vec<Move>, String> {
        let out = self.git(
            &[
                "diff-tree",
                "-r",
                "-z",
                "--raw",
                "--no-renames",
                "--no-abbrev",
                now,
                then,
            ],
            None,
        )?;
        let mut words = out.split(|b| *b == 0);
        let (mut moves, mut gone) = (Vec::new(), Vec::new());
        while let (Some(head), Some(path)) = (words.next(), words.next()) {
            let head = String::from_utf8_lossy(head);
            let mut head = head.trim_start_matches(':').split(' ');
            let mut word = || head.next().unwrap_or_default().to_owned();
            let (old, new, was, blob, kind) = (word(), word(), word(), word(), word());
            if kind == "D" && old != MODULE {
                gone.push((String::from_utf8_lossy(path).into_owned(), old, was));
                continue;
            }
            // Git keeps the files of a submodule in its own repository.
            if kind == "D" || new == MODULE {
                continue;
            }
            let path = String::from_utf8(path.to_vec())
                .map_err(|_| "Geri alınmadı: bir dosyanın adı okunamıyor.".to_owned())?;
            if path.is_empty()
                || !Path::new(&path).components().all(|part| {
                    matches!(part, std::path::Component::Normal(n) if !n.eq_ignore_ascii_case(".git"))
                })
            {
                return Err("Geri alınmadı: bir dosyanın adı okunamıyor.".into());
            }
            moves.push(Move {
                path,
                old,
                new,
                blob,
            });
        }
        if !gone.is_empty() && moves.iter().any(|m| m.old == NOTHING) && self.folds() {
            self.pair(&mut moves, &gone);
        }
        Ok(moves)
    }
    /// Names that differ only in small and capital letters are the same file here.
    fn folds(&self) -> bool {
        let told = self.git(&["config", "--type=bool", "core.ignoreCase"], None);
        told.is_ok_and(|told| told.trim_ascii() == b"true")
    }
    /// A file whose name has only got other small and capital letters since is the same file.
    /// It is in the state before the restore, under its present name.
    fn pair(&self, moves: &mut Vec<Move>, gone: &[(String, String, String)]) {
        moves.retain_mut(|m| {
            let name = m.path.to_lowercase();
            let mut now = gone.iter().filter(|(path, ..)| path.to_lowercase() == name);
            let (Some((path, mode, blob)), None) = (now.next(), now.next()) else {
                return true;
            };
            if m.old != NOTHING || !same_file(&self.top.join(path), &self.top.join(&m.path)) {
                return true;
            }
            m.old.clone_from(mode);
            // With the same content the present name stays.
            *blob != m.blob || *mode != m.new
        });
    }
    /// Without the files that Git ignores by now and that still are as in the checkpoint.
    fn changed(&self, mut moves: Vec<Move>) -> Vec<Move> {
        let file = |m: &Move| {
            // One name in each line, and one that begins with this sign is read in another way.
            let plain = !m.path.contains('\n') && !m.path.starts_with('"');
            let there = || fs::symlink_metadata(self.top.join(&m.path));
            m.old == NOTHING && plain && there().is_ok_and(|f| f.is_file())
        };
        let names: String = moves
            .iter()
            .filter(|m| file(m))
            .fold(String::new(), |names, m| names + &m.path + "\n");
        if names.is_empty() {
            return moves;
        }
        // Who cannot tell takes them for changed, and then nothing is written over them.
        let out = self.git(&["hash-object", "--stdin-paths"], Some(names.as_bytes()));
        let out = String::from_utf8(out.unwrap_or_default()).unwrap_or_default();
        let same: std::collections::HashSet<_> = names.lines().zip(out.lines()).collect();
        // Where files say nothing of it, Git has written the same for all of them.
        let modes = self.git(&["config", "--bool", "core.fileMode"], None);
        let modes = modes.map_or(true, |told| told.trim_ascii() != b"false");
        moves.retain_mut(|m| {
            if m.old != NOTHING || !same.contains(&(&*m.path, &*m.blob)) {
                return true;
            }
            // Nothing is lost when only the right to run it comes back.
            m.old.clone_from(&m.new);
            let runs = runs(&self.top.join(&m.path)).filter(|_| modes);
            runs.is_some_and(|runs| runs != (m.new == PROGRAM))
        });
        moves
    }
    /// Git cleans up what nothing points to. Then an old checkpoint has lost files, and that
    /// has to be known before the first one is written.
    fn complete(&self, moves: &[Move]) -> Result<(), String> {
        let names = moves.iter().map(|m| format!("{}\n", m.blob));
        let asked = names.collect::<String>();
        let out = self.git(&["cat-file", "--batch-check"], Some(asked.as_bytes()))?;
        match String::from_utf8_lossy(&out).contains(" missing") {
            false => Ok(()),
            true => Err(
                "Bu anlık görüntünün bazı dosyalarını Git temizlemiş. Hiçbir dosyaya dokunulmadı."
                    .into(),
            ),
        }
    }
}

fn git_root(dir: &Path) -> Result<PathBuf, String> {
    // A caller such as a Git hook can export a different worktree. Resolve
    // the folder and run the private index with the same clean environment.
    let out = crate::git::command(dir)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|e| format!("Git çalıştırılamadı: {e}"))?;
    if !out.status.success() {
        return Err("Anlık görüntü için klasör bir Git deposu olmalı.".into());
    }
    // Only the final line ending belongs to Git. Removing a space from
    // the directory name can silently select a different repository.
    let root = std::str::from_utf8(&out.stdout)
        .map_err(|_| "Geri alınmadı: bir dosyanın adı okunamıyor.".to_owned())?;
    let root = root.strip_suffix('\n').unwrap_or(root);
    #[cfg(windows)]
    let root = root.strip_suffix('\r').unwrap_or(root);
    Ok(PathBuf::from(root))
}

fn git_cmd(
    root: &Path,
    index: &Path,
    args: &[&str],
    input: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let failed = |e: std::io::Error| format!("Git çalıştırılamadı: {e}");
    let mut child = crate::git::command(root)
        .env("GIT_INDEX_FILE", index)
        .args(args)
        .stdin(match input {
            Some(_) => Stdio::piped(),
            None => Stdio::null(),
        })
        .spawn()
        .map_err(failed)?;
    let pipe = child.stdin.take().zip(input);
    let out = thread::scope(|scope| {
        // Git answers while it still reads, so both have to go on at the same time.
        let feed = pipe.map(|(mut pipe, input)| scope.spawn(move || pipe.write_all(input)));
        let out = child.wait_with_output();
        if let Some(feed) = feed {
            let fed = feed.join().map_err(|_| std::io::ErrorKind::BrokenPipe)?;
            if out.as_ref().is_ok_and(|out| out.status.success()) {
                fed?;
            }
        }
        out
    });
    let out = out.map_err(failed)?;
    if !out.status.success() {
        return Err(refused(&out.stderr));
    }
    Ok(out.stdout)
}
fn refused(err: &[u8]) -> String {
    format!("Git hatası: {}", clean(&String::from_utf8_lossy(err)))
}

pub fn encode_list(items: &[Checkpoint]) -> String {
    let rows = items
        .iter()
        .map(|c| {
            let missing: Vec<_> = c.missing.iter().take(MISSING).map(|n| quote(n)).collect();
            let missing = match missing.is_empty() {
                true => String::new(),
                false => format!(r#","missing":[{}]"#, missing.join(",")),
            };
            format!(
                r#"{{"id":{},"at":{},"label":{},"tree":{}{missing}}}"#,
                quote(&c.id),
                c.at,
                quote(&c.label),
                quote(&c.tree)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"items":[{rows}]}}"#)
}

pub fn decode_list(v: &Value<'_>) -> Vec<Checkpoint> {
    v["items"]
        .items()
        .iter()
        .take(MAX_CHECKPOINTS)
        .filter_map(|x| {
            let id = x["id"].text().to_owned();
            let tree = x["tree"].text().to_owned();
            (!id.is_empty() && !tree.is_empty()).then(|| Checkpoint {
                id,
                at: x["at"].number().unwrap_or(0),
                label: clean(x["label"].text()),
                tree,
                missing: {
                    let names = x["missing"].items().iter().take(MISSING);
                    names.map(|n| n.text().to_owned()).collect()
                },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
