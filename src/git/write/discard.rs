//! Takes changed files back to how the last commit has them, and can bring the changes back.
//!
//! This is the one step that can destroy work. So a copy of every file is recorded first, and
//! without it nothing is touched. The copies live as long as the [`Store`] they are in.
use super::super::branch::SLOW;
use super::super::run::{self, Limit, Place};
use super::super::snapshot::{Attempt, SavedBlobs, Snapshot, Store};
use super::super::status::{Kind, Row, Take, base, scan, settled};
use super::commit::choice::{Names, Print, find, look};
use super::index::{Edits, Lock, NONE, STAGED, Version, edits, line};
use super::{Done, Failure, Path, PathBuf, Result, WRITING};
use crate::model::clean;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    sync::atomic::AtomicBool,
    time::SystemTime,
};

const CHANGED: &str =
    "Dosyalar bu arada değişti, hiçbirine dokunulmadı. Listeye bakıp tekrar dene.";
const AGAIN: &str = "bu arada yeniden değişti";
/// A folder in the way is searched up to here.
const DEEP: usize = 5000;

/// What happens to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// It gets the content of the last commit.
    Old,
    /// It is new, so it is deleted.
    Gone,
    /// It was deleted and comes back.
    Back,
    /// It gets its old name and content.
    Name,
}

/// Git status does not distinguish files that differ only in who can read them.
type Trace = Option<(u64, Option<SystemTime>, fs::Permissions)>;

fn trace(path: &Path) -> Trace {
    let meta = path.symlink_metadata().ok()?;
    Some((meta.len(), meta.modified().ok(), meta.permissions()))
}

fn traces(root: &Path, names: &BTreeSet<String>) -> Vec<Trace> {
    names.iter().map(|name| trace(&root.join(name))).collect()
}
/// The present state of the chosen files.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Now {
    base: String,
    staged: Edits,
    rows: Vec<Row>,
    prints: Vec<Print>,
    traces: Vec<Trace>,
}
impl Now {
    fn read(place: &Place, wanted: &Names<'_>) -> Result<Self> {
        settled(place)?;
        let (list, clash) = find(place, wanted)?;
        let mut rows = list.rows;
        rows.sort_unstable_by(|a, b| a.change.path.cmp(&b.change.path));
        let known: BTreeSet<_> = rows.iter().flat_map(names).collect();
        if let Some(name) = wanted.iter().find(|name| !known.contains(**name)) {
            return Err(format!(
                "{} değişiklik listesinde yok. Listeyi yenile, sonra tekrar seç.",
                clean(name)
            ));
        }
        let apart = |r: &&Row| {
            r.change.path.ends_with('/') || [r.head, r.index, r.tree].contains(&0o160000)
        };
        if let Some(row) = rows.iter().find(apart) {
            return Err(format!(
                "{} ayrı bir Git deposu. Onun değişikliklerini kendi klasöründe at.",
                clean(&row.change.path)
            ));
        }
        if let Some(name) = clash {
            return Err(format!(
                "{name} dosyasını da seç, çünkü yerini seçtiğin dosyalardan biri aldı."
            ));
        }
        // A new staged blob can leave both the status letters and the file
        // on disk unchanged. Compare its actual version across confirmation.
        let base = base(&place.root, &list.oid)?;
        let staged = selected_index(place, &base, &rows, &known)?;
        let traces = rows
            .iter()
            .flat_map(names)
            .map(|name| trace(&place.root.join(name)));
        Ok(Self {
            traces: traces.collect(),
            prints: look(&place.root, &rows)?,
            base,
            staged,
            rows,
        })
    }
    /// The files that the last commit does not have, and those that it does.
    fn sides(&self) -> (Vec<&str>, Vec<&str>) {
        let (mut gone, mut back) = (Vec::new(), Vec::new());
        for row in &self.rows {
            let (path, from) = (&*row.change.path, &*row.change.from);
            if !from.is_empty() {
                gone.push(path);
                back.push(from)
            } else if row.head == 0 {
                gone.push(path)
            } else {
                back.push(path)
            }
        }
        // Somebody may have made a new file under the old name of another one.
        gone.retain(|name| !back.contains(name));
        (gone, back)
    }
}
/// Check the full index before narrowing it to the selection. Restoring a
/// rename's source can otherwise evict a child that exists only in the index.
fn selected_index(
    place: &Place,
    base: &str,
    rows: &[Row],
    known: &BTreeSet<&str>,
) -> Result<Edits> {
    let index = edits(run::local(&place.root).args(STAGED).arg(base))?;
    let (staged, others): (Edits, Edits) = index
        .into_iter()
        .partition(|(path, _)| known.contains(path.as_str()));
    for (name, (old, _)) in &staged {
        if !old.starts_with(NONE) && displaced(&others, name) {
            return Err(format!(
                "{} geri gelirse hazırlık alanındaki başka bir dosya kaybolur. Önce o değişikliği kaydet.",
                clean(name)
            ));
        }
    }
    // git add -N appears as a staged empty blob to diff-index but as no
    // staged file to status. Writing that blob would change the next commit.
    for row in rows {
        let name = &row.change.path;
        if row.index == 0 && staged.get(name).is_some_and(|(_, v)| !v.starts_with(NONE)) {
            return Err(format!(
                "{} yalnızca git add -N ile işaretlenmiş. Değişikliği atmadan önce bu işareti kaldır.",
                clean(name)
            ));
        }
    }
    Ok(staged)
}
fn names(row: &Row) -> impl Iterator<Item = &str> {
    let both = [&*row.change.path, &*row.change.from];
    both.into_iter().filter(|name| !name.is_empty())
}
/// update-index would silently remove an entry occupying an ancestor or
/// descendant of the restored path. Only a slash makes a path a descendant.
fn displaced(index: &Edits, name: &str) -> bool {
    let present = |(_, new): &(Version, Version)| !new.starts_with(NONE);
    let mut parents = name.match_indices('/').map(|(at, _)| &name[..at]);
    if parents.any(|parent| index.get(parent).is_some_and(present)) {
        return true;
    }
    let prefix = format!("{name}/");
    index
        .range(prefix.clone()..)
        .take_while(|(path, _)| path.starts_with(&prefix))
        .any(|(_, edit)| present(edit))
}

/// Refuses when something that nobody chose lies where a file has to come back. Git would
/// delete it without a word.
fn room(root: &Path, gone: &[&str], back: &[&str]) -> Result<()> {
    for name in back {
        let above = name.match_indices('/').map(|(at, _)| &name[..at]);
        let mut above = above.filter(|dir| !gone.contains(dir));
        let taken = above.find(|dir| {
            let meta = root.join(dir).symlink_metadata();
            meta.is_ok_and(|meta| !meta.is_dir())
        });
        if let Some(dir) = taken {
            return Err(format!(
                "{} klasörünün yerinde artık başka bir şey var. Önce onu taşı.",
                clean(dir)
            ));
        }
        if !holds_only(&root.join(name), name, gone).unwrap_or(false) {
            return Err(format!(
                "{} adında artık bir klasör var ve içinde seçmediğin dosyalar duruyor. Önce onu taşı.",
                clean(name)
            ));
        }
    }
    Ok(())
}
/// Whether a folder has nothing but these files. What is no folder has nothing.
fn holds_only(path: &Path, name: &str, gone: &[&str]) -> io::Result<bool> {
    let mut left = vec![(path.to_owned(), name.to_owned())];
    let mut seen = 0;
    while let Some((path, name)) = left.pop() {
        if !path.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
            continue;
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let Some(own) = entry
                .file_name()
                .to_str()
                .map(|own| format!("{name}/{own}"))
            else {
                return Ok(false);
            };
            seen += 1;
            if entry.file_type()?.is_dir() {
                left.push((entry.path(), own))
            } else if seen > DEEP || !gone.contains(&&*own) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
fn record(store: &Store, root: &Path) -> Result<Snapshot> {
    match store.attempt(root)? {
        Attempt::Taken(shot) => Ok(shot),
        Attempt::Skipped(why) => Err(why.message().into()),
    }
}
fn deleted(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        // On Windows a link to a folder is deleted like one.
        Ok(meta) if meta.is_symlink() => fs::remove_file(path).or_else(|_| fs::remove_dir(path)),
        Ok(_) => fs::remove_file(path),
        Err(_) => Ok(()),
    }
}
/// Deletes the folders that a deleted file leaves empty, as Git does.
fn swept(root: &Path, name: &str) {
    let above = Path::new(name).ancestors().skip(1);
    for dir in above.filter(|dir| !dir.as_os_str().is_empty()) {
        if fs::remove_dir(root.join(dir)).is_err() {
            return;
        }
    }
}

/// A checked proposal. It changes nothing before [`Discard::run`].
#[derive(Clone, Debug)]
pub struct Discard {
    place: Place,
    now: Now,
    before: Snapshot,
    blobs: Option<SavedBlobs>,
}
impl Discard {
    /// `paths` are names from `status`.
    pub fn prepare(store: &Store, dir: &Path, paths: &[String]) -> Result<Self> {
        let wanted: Names<'_> = paths.iter().map(String::as_str).collect();
        if wanted.is_empty() {
            return Err("Önce en az bir dosya seç.".into());
        }
        let place = Place::find(dir)?;
        let now = Now::read(&place, &wanted)?;
        let (gone, back) = now.sides();
        room(&place.root, &gone, &back)?;
        let lost = |why| format!("Dosyaların kopyası alınamadığı için hiçbir şey atılmadı. {why}");
        let before = record(store, &place.root).map_err(lost)?;
        let all = now.rows.iter().flat_map(names);
        if let Some(name) = before.lacks(&place.root, all)? {
            return Err(format!(
                "{} geri getirilebilecek şekilde saklanamıyor, bu yüzden buradan atılamaz.",
                clean(name)
            ));
        }
        let versions = now.staged.values().map(|(_, new)| new);
        let ids = versions
            .filter(|v| !v.starts_with(NONE))
            .filter_map(|v| v.split_once(' ').map(|(_, id)| format!("{id}\n")))
            .collect();
        let blobs = store.save_blobs(&before, ids).map_err(lost)?;
        // Nobody wrote to a file while it was recorded.
        if Now::read(&place, &wanted)? != now {
            return Err(CHANGED.into());
        }
        Ok(Self {
            place,
            now,
            before,
            blobs,
        })
    }
    /// The files with what happens to them.
    pub fn files(&self) -> impl Iterator<Item = (&str, Fate)> {
        self.now.rows.iter().map(|row| {
            let fate = match row.change.kind {
                _ if !row.change.from.is_empty() => Fate::Name,
                _ if row.head == 0 => Fate::Gone,
                Kind::Deleted => Fate::Back,
                _ => Fate::Old,
            };
            (&*row.change.path, fate)
        })
    }
    /// Gives what can bring the files back, also when only some of them could be taken back.
    pub fn run(self, store: &Store) -> std::result::Result<(Done, Thrown), Failure> {
        self.run_with(store, record)
    }

    fn run_with(
        self,
        store: &Store,
        capture: impl FnOnce(&Store, &Path) -> Result<Snapshot>,
    ) -> std::result::Result<(Done, Thrown), Failure> {
        let root = &self.place.root;
        let lock = Lock::checked(&self.place)?;
        let wanted: Names<'_> = self.now.rows.iter().map(|r| &*r.change.path).collect();
        if Now::read(&self.place, &wanted)? != self.now {
            return Err(CHANGED.into());
        }
        let (gone, mut back) = self.now.sides();
        room(root, &gone, &back)?;
        let own: BTreeSet<String> = gone.iter().chain(&back).map(ToString::to_string).collect();
        let staged = &self.now.staged;
        let none = format!("{NONE}{}", "0".repeat(self.now.base.len()));
        // A file has to leave before a folder of the same name can come. Nothing on disk was
        // touched if this fails.
        let drop = gone.iter().map(|name| line(&none, name));
        let heads = staged.iter().filter(|(name, _)| back.contains(&&***name));
        let heads = heads.map(|(name, (old, _))| line(old, name));
        let lines: String = drop.chain(heads).collect();
        let only_deleted = back.is_empty();
        // Resetting just the index must not recreate a file that already
        // matches HEAD. Checkout would also replace its private permissions.
        if !staged.is_empty() && !only_deleted {
            let versions = staged.iter().map(|(name, (old, _))| (&**name, &**old));
            let same = self.before.matching(versions)?;
            back.retain(|name| !same.contains(name));
        }
        let checkout = checkout_groups(root, &self.now.rows, &back);
        lock.apply(&lines)?;
        for name in &gone {
            // What is still there is found below.
            if deleted(&root.join(name)).is_ok() {
                swept(root, name)
            }
        }
        let error = checkout
            .into_iter()
            .try_for_each(|(mode, names)| written(root, &names, mode))
            .err();
        // Status does not notice a chmod. Keep what checkout actually left
        // behind if the more expensive second snapshot cannot be taken.
        let observed = traces(root, &own);
        let after = match capture(store, root) {
            Ok(snapshot) if observed == traces(root, &own) => Ok(snapshot),
            _ => Err(observed),
        };
        let thrown = Thrown {
            root: root.clone(),
            before: self.before,
            blobs: self.blobs,
            after,
            names: own,
            base: self.now.base,
            index_only: BTreeSet::new(),
            staged: self
                .now
                .staged
                .into_iter()
                .map(|(name, (_, new))| (name, new))
                .collect(),
        };
        // A late failure to read status cannot take away the undo record.
        let left = match thrown.differing() {
            Ok(left) => left,
            Err(why) => {
                let message = format!(
                    "İşlem sonrası dosyalar denetlenemedi. Geri alma kopyası korunuyor. {why}"
                );
                return Ok((Done::new(message, ""), thrown));
            }
        };
        let done = match (&self.now.rows[..], only_deleted) {
            ([one], true) => format!("{} silindi.", clean(&one.change.path)),
            ([one], _) => format!(
                "{} dosyasındaki değişiklik atıldı.",
                clean(&one.change.path)
            ),
            (all, true) => format!("{} yeni dosya silindi.", all.len()),
            (all, _) => format!("{} dosyadaki değişiklikler atıldı.", all.len()),
        };
        let message = match left.first() {
            None => done,
            Some(name) => format!(
                "Bazı dosyalar atılamadı, {} hâlâ listede. Başka bir program kullanıyor olabilir. {}",
                clean(name),
                error.unwrap_or_default()
            ),
        };
        Ok((Done::new(message.trim_end(), ""), thrown))
    }
}
/// A renamed file still has its permissions at the new name before the
/// discard. Group only files with matching permissions in each checkout.
fn checkout_groups<'a>(root: &Path, rows: &[Row], back: &[&'a str]) -> BTreeMap<u32, Vec<&'a str>> {
    #[cfg(unix)]
    let sources: BTreeMap<_, _> = rows
        .iter()
        .filter_map(|row| {
            let file = &row.change;
            (!file.from.is_empty()).then_some((file.from.as_str(), file.path.as_str()))
        })
        .collect();
    let mut groups = BTreeMap::<u32, Vec<&str>>::new();
    for &name in back {
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            let source = sources.get(name).copied().unwrap_or(name);
            root.join(source)
                .symlink_metadata()
                .ok()
                .filter(|meta| meta.is_file())
                .map_or(0o777, |meta| meta.permissions().mode() & 0o777)
        };
        #[cfg(not(unix))]
        let mode = {
            let _ = (root, rows);
            0o777
        };
        groups.entry(mode).or_default().push(name);
    }
    groups
}

/// The mask for a read-only file would also forbid Git from populating
/// any parent it creates. Create missing parents privately before checkout.
#[cfg(unix)]
fn prepare_parents(root: &Path, names: &[&str]) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    for name in names {
        for (end, _) in name.match_indices('/') {
            let dir = root.join(&name[..end]);
            match dir.symlink_metadata() {
                Ok(meta) if meta.is_dir() => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    fs::DirBuilder::new()
                        .mode(0o700)
                        .create(&dir)
                        .map_err(|e| e.to_string())?;
                }
                _ => return Err(CHANGED.into()),
            }
        }
    }
    Ok(())
}

/// Writes files as the index has them. Git LFS may download them.
fn written(root: &Path, names: &[&str], _mode: u32) -> Result<()> {
    #[cfg(unix)]
    if _mode & 0o300 != 0o300 {
        prepare_parents(root, names)?;
    }
    let list: String = names.iter().map(|name| format!("{name}\0")).collect();
    let limit = Limit {
        time: WRITING,
        cancel: &AtomicBool::new(false),
        hooks: true,
    };
    let mut git = run::local(root);
    #[cfg(unix)]
    crate::git::restrict_creation(&mut git, _mode);
    // The index was already committed under its own lock. Refreshing it
    // here would also apply the file's restrictive mask to the index.
    git.args(["checkout-index", "--force", "-z", "--stdin"]);
    match run::gather_within(&mut git, list.into(), limit) {
        Ok(answer) if answer.code == Some(0) => Ok(()),
        Ok(answer) => Err(run::explain(&answer.err)),
        Err(e) if e == run::LATE => Err(SLOW.into()),
        Err(e) => Err(e),
    }
}

/// Changes that were taken back and can be brought back.
#[derive(Clone, Debug)]
pub struct Thrown {
    root: PathBuf,
    before: Snapshot,
    blobs: Option<SavedBlobs>,
    /// A failed second snapshot must not make a later change the new baseline.
    after: std::result::Result<Snapshot, Vec<Trace>>,
    names: BTreeSet<String>,
    /// What the index was reset to when the discard ran.
    base: String,
    /// What the index had for them.
    staged: BTreeMap<String, Version>,
    /// These files were already put back before a failed index write.
    index_only: BTreeSet<String>,
}
impl Thrown {
    /// Of its files, those that are still in the list of changes, or are again.
    fn differing(&self) -> Result<Vec<String>> {
        let place = Place::find(&self.root)?;
        let mut found = Vec::new();
        scan(&place, true, &mut |row| {
            if self.names.contains(&row.change.path) {
                found.push(row.change.path.clone())
            }
            Take::Skip
        })?
        .ok_or(run::LATE)?;
        Ok(found)
    }
    /// The files, for a sentence.
    pub fn title(&self) -> String {
        match self.names.first() {
            Some(one) if self.names.len() == 1 => clean(one.rsplit('/').next().unwrap_or(one)),
            _ => format!("{} dosya", self.names.len()),
        }
    }
    /// Writes the files as they were. One that somebody has changed since stays as it is, and
    /// then what is left can be tried again.
    pub fn bring_back(
        mut self,
        store: &Store,
    ) -> (std::result::Result<Done, Failure>, Option<Self>) {
        match self.restore(store, Lock::apply) {
            Ok((done, left)) if left.is_empty() => (Ok(done), None),
            Ok((done, left)) => {
                let names = left;
                (Ok(done), Some(Self { names, ..self }))
            }
            Err(why) => (Err(why.into()), Some(self)),
        }
    }
    /// A failed index write leaves the working files in their original state.
    /// Refuse to retry over a fresh edit or stage, without checking them out again.
    fn check_retry(&self, store: &Store, index: &Edits) -> Result<()> {
        if self.index_only.is_empty() {
            return Ok(());
        }
        let now = record(store, &self.root)?;
        let changed = store.changes(&self.before, &now)?;
        let edits = changed
            .iter()
            .flat_map(|file| file.from.iter().chain([&file.path]));
        if edits.into_iter().any(|name| self.index_only.contains(name))
            || self.index_only.iter().any(|name| {
                index.contains_key(name)
                    || (!self.staged[name].starts_with(NONE) && displaced(index, name))
            })
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    fn restore(
        &mut self,
        store: &Store,
        apply: impl FnOnce(Lock, &str) -> Result<()>,
    ) -> Result<(Done, BTreeSet<String>)> {
        let after = match &self.after {
            Ok(after) => after.clone(),
            Err(observed) => {
                let unchanged = || traces(&self.root, &self.names) == *observed;
                if !unchanged() || !self.differing()?.is_empty() {
                    return Err(CHANGED.into());
                }
                let snapshot = record(store, &self.root)?;
                if !unchanged() {
                    return Err(CHANGED.into());
                }
                self.after = Ok(snapshot.clone());
                snapshot
            }
        };
        let selected = store.selected(&self.before, &after, &self.names)?;
        let changes = selected.changes();
        // A staged version can be the only surviving copy. Such a file is
        // absent from the snapshot diff when the worktree already matched HEAD.
        let mut back: BTreeSet<_> = self
            .staged
            .keys()
            .filter(|name| self.names.contains(*name))
            .cloned()
            .collect();
        let place = Place::find(&self.root)?;
        let lock = Lock::checked(&place)?;
        // Even a previously untracked file may now be staged and absent on
        // disk. Check every selected name against the index and its old base.
        let index = edits(run::local(&self.root).args(STAGED).arg(&self.base))?;
        self.check_retry(store, &index)?;
        let mut left: BTreeSet<_> = self.differing()?.into_iter().collect();
        left.retain(|name| !self.index_only.contains(name));
        for name in &self.names {
            let add = self.staged.get(name).is_some_and(|v| !v.starts_with(NONE));
            if index.contains_key(name) || (add && displaced(&index, name)) {
                left.insert(name.clone());
            }
        }
        if let Some(blobs) = &self.blobs
            && back.iter().any(|name| !left.contains(name))
        {
            blobs.ensure(&self.root)?;
        }
        let mut paths = Vec::new();
        for file in changes {
            let names = || file.from.iter().chain([&file.path]);
            if names().any(|name| self.index_only.contains(name)) {
                continue;
            }
            for name in names() {
                back.remove(name);
            }
            if !names().all(|name| self.names.contains(name)) {
                continue;
            }
            if names().any(|name| left.contains(name)) {
                left.extend(names().cloned());
            } else {
                paths.push(file.path.clone());
            }
        }
        back.retain(|name| !left.contains(name));
        let (mut count, mut rest) = (back.len(), None);
        if !paths.is_empty() {
            let plan = selected.look(&self.root, &paths)?;
            left.extend(plan.left().iter().map(|l| l.path.clone()));
            // A rename is one entry in the plan, but both names are needed
            // to try it again after a partial restore.
            for file in changes {
                if left.contains(&file.path) {
                    left.extend(file.from.iter().cloned());
                }
            }
            if !plan.files().is_empty() {
                let files = plan.files().iter();
                back.extend(files.flat_map(|f| f.from.iter().chain([&f.path]).cloned()));
                let (written, scratch) = plan.run()?;
                count += written;
                rest = scratch;
            }
        }
        let sample = left.first().map(|name| clean(name)).unwrap_or_default();
        if count == 0 {
            return Err(match left.len() {
                0 => "Geri gelecek bir değişiklik kalmamış.".into(),
                1 => format!("{sample} {AGAIN}. Kaybolmasın diye dosyaya dokunulmadı."),
                _ => format!("Bu dosyalar {AGAIN}. Kaybolmasın diye hiçbirine dokunulmadı."),
            });
        }
        let lines = self.staged.iter().filter(|(name, _)| back.contains(*name));
        let (gone, there): (Vec<_>, Vec<_>) = lines
            .map(|(name, version)| line(version, name))
            .partition(|line| line.starts_with(NONE));
        if let Err(why) = apply(lock, &[gone, there].concat().concat()) {
            self.index_only = back
                .into_iter()
                .filter(|name| self.staged.contains_key(name))
                .collect();
            left.extend(self.index_only.iter().cloned());
            self.names = left;
            return Err(why);
        }
        self.index_only.clear();
        let mut words = match left.len() {
            0 => format!("{count} dosyadaki değişiklik geri geldi."),
            n => format!(
                "{count} dosyadaki değişiklik geri geldi. {n} dosya aynı kaldı, çünkü {AGAIN}: {sample}."
            ),
        };
        if let Some(rest) = rest {
            words.push_str(&format!(
                " Geçici klasör silinemedi, onu elle sil: {}",
                rest.display()
            ))
        }
        Ok((Done::new(words, ""), left))
    }
}

#[cfg(test)]
mod tests;
