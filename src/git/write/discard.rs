//! Takes changed files back to how the last commit has them, and can bring the changes back.
//!
//! This is the one step that can destroy work. So a copy of every file is recorded first, and
//! without it nothing is touched. The copies live as long as the [`Store`] they are in.
use super::super::branch::SLOW;
use super::super::run::{self, Limit, Place};
use super::super::snapshot::{Attempt, Restore, Snapshot, Store};
use super::super::status::{Kind, Row, Take, base, head, scan, settled};
use super::commit::choice::{Names, Print, find, look};
use super::index::{INFO, NONE, STAGED, Version, edits, line};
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

/// Size and time of whatever has this name.
type Trace = Option<(u64, Option<SystemTime>)>;
/// The present state of the chosen files.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Now {
    oid: String,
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
        let traces = rows.iter().flat_map(names).map(|name| {
            let meta = place.root.join(name).symlink_metadata().ok()?;
            Some((meta.len(), meta.modified().ok()))
        });
        Ok(Self {
            traces: traces.collect(),
            prints: look(&place.root, &rows)?,
            oid: list.oid,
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
fn names(row: &Row) -> impl Iterator<Item = &str> {
    let both = [&*row.change.path, &*row.change.from];
    both.into_iter().filter(|name| !name.is_empty())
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
        let before = record(store, &place.root).map_err(|why| {
            format!("Dosyaların kopyası alınamadığı için hiçbir şey atılmadı. {why}")
        })?;
        let all = now.rows.iter().flat_map(names);
        if let Some(name) = before.lacks(&place.root, all)? {
            return Err(format!(
                "{} geri getirilebilecek şekilde saklanamıyor, bu yüzden buradan atılamaz.",
                clean(name)
            ));
        }
        // Nobody wrote to a file while it was recorded.
        if Now::read(&place, &wanted)? != now {
            return Err(CHANGED.into());
        }
        Ok(Self { place, now, before })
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
        let root = &self.place.root;
        let wanted: Names<'_> = self.now.rows.iter().map(|r| &*r.change.path).collect();
        if Now::read(&self.place, &wanted)? != self.now {
            return Err(CHANGED.into());
        }
        let (gone, back) = self.now.sides();
        room(root, &gone, &back)?;
        let own: BTreeSet<String> = gone.iter().chain(&back).map(ToString::to_string).collect();
        let base = base(root, &self.now.oid)?;
        let mut staged = edits(run::local(root).args(STAGED).arg(&base))?;
        staged.retain(|name, _| own.contains(name));
        let none = format!("{NONE}{}", "0".repeat(base.len()));
        // A file has to leave before a folder of the same name can come. Nothing on disk was
        // touched if this fails.
        let drop = gone.iter().map(|name| line(&none, name));
        let heads = staged.iter().filter(|(name, _)| back.contains(&&***name));
        let heads = heads.map(|(name, (old, _))| line(old, name));
        let lines: String = drop.chain(heads).collect();
        run::feed(run::local(root).args(INFO), lines.into())?;
        for name in &gone {
            // What is still there is found below.
            if deleted(&root.join(name)).is_ok() {
                swept(root, name)
            }
        }
        let error = written(root, &back).err();
        let thrown = Thrown {
            root: root.clone(),
            before: self.before,
            after: record(store, root).ok(),
            names: own,
            staged: staged
                .into_iter()
                .map(|(name, (_, new))| (name, new))
                .collect(),
        };
        let left = thrown.differing()?;
        let done = match (&self.now.rows[..], back.is_empty()) {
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
/// Writes files as the index has them. Git LFS may download them.
fn written(root: &Path, names: &[&str]) -> Result<()> {
    if names.is_empty() {
        return Ok(());
    }
    let list: String = names.iter().map(|name| format!("{name}\0")).collect();
    let limit = Limit {
        time: WRITING,
        cancel: &AtomicBool::new(false),
        hooks: true,
    };
    let mut git = run::local(root);
    git.args(["checkout-index", "--force", "--index", "-z", "--stdin"]);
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
    /// None: the folder could not be recorded once more.
    after: Option<Snapshot>,
    names: BTreeSet<String>,
    /// What the index had for them.
    staged: BTreeMap<String, Version>,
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
    pub fn bring_back(self, store: &Store) -> (std::result::Result<Done, Failure>, Option<Self>) {
        match self.restore(store) {
            Ok((done, left)) if left.is_empty() => (Ok(done), None),
            Ok((done, left)) => {
                let names = left;
                (Ok(done), Some(Self { names, ..self }))
            }
            Err(why) => (Err(why.into()), Some(self)),
        }
    }
    fn restore(&self, store: &Store) -> Result<(Done, BTreeSet<String>)> {
        let after = match &self.after {
            Some(after) => after.clone(),
            None if self.differing()?.is_empty() => record(store, &self.root)?,
            None => return Err(format!("Bu dosyalar {AGAIN}. Hiçbirine dokunulmadı.")),
        };
        let changes = store.changes(&self.before, &after)?;
        let own = |file: &&super::super::snapshot::FileChange| {
            let mut names = file.from.iter().chain([&file.path]);
            names.all(|name| self.names.contains(name))
        };
        let paths: Vec<_> = changes.iter().filter(own).map(|f| f.path.clone()).collect();
        if paths.is_empty() {
            return Err("Geri gelecek bir değişiklik kalmamış.".into());
        }
        let plan = Restore::look(store, &self.root, &self.before, &after, &paths)?;
        let left: BTreeSet<_> = plan.left().iter().map(|l| l.path.clone()).collect();
        let sample = left.first().map(|name| clean(name)).unwrap_or_default();
        if plan.files().is_empty() {
            return Err(match left.len() {
                1 => format!("{sample} {AGAIN}. Kaybolmasın diye dosyaya dokunulmadı."),
                _ => format!("Bu dosyalar {AGAIN}. Kaybolmasın diye hiçbirine dokunulmadı."),
            });
        }
        let back = plan.files().iter();
        let back = back.flat_map(|f| f.from.iter().chain([&f.path]).cloned());
        let back: BTreeSet<String> = back.collect();
        let (count, rest) = plan.run()?;
        self.stage(&back);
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
    /// Prepares again what was prepared for a commit, where nobody did something else since.
    /// The files themselves are back, so a failure here loses nothing.
    fn stage(&self, back: &BTreeSet<String>) {
        let again = || -> Result<()> {
            let place = Place::find(&self.root)?;
            let base = base(&place.root, &head(&place.root)?.1)?;
            let now = edits(run::local(&place.root).args(STAGED).arg(&base))?;
            let lines = self.staged.iter();
            let lines = lines.filter(|(name, _)| back.contains(*name) && !now.contains_key(*name));
            let (gone, there): (Vec<_>, Vec<_>) = lines
                .map(|(name, version)| line(version, name))
                .partition(|line| line.starts_with(NONE));
            let lines = [gone, there].concat().concat();
            if lines.is_empty() {
                return Ok(());
            }
            run::feed(run::local(&place.root).args(INFO), lines.into())
        };
        let _ = again();
    }
}

#[cfg(test)]
mod tests;
