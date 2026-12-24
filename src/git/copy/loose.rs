//! Work that no commit has, for a new copy of the project. It is copied and stays where it is.
//!
//! Only ordinary files inside of the project go along, never a link and never through one, and
//! nothing that Git ignores (see along.rs for those).
use super::super::{
    Path, Result,
    run::Place,
    status::{Kind, Row, Take, scan, settled},
};
use super::along::{size, write};
use crate::model::clean;
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    path::Component,
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

/// Files that come along, and their bytes together.
const FILES: usize = if cfg!(test) { 40 } else { 5_000 };
const BYTES: u64 = 200 * 1024 * 1024;
/// Bytes of a file that Git does not know yet. A larger one is hardly work.
const NEW: u64 = if cfg!(test) { 4096 } else { 10 * 1024 * 1024 };
/// Names of files that stay behind.
const NAMES: usize = 20;

/// The work of a project that no commit has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loose {
    /// Files that can come along. A deleted one counts, for it is deleted in the copy too.
    pub files: usize,
    /// Those that stay behind, and how many more there are: links, large new files, what
    /// left Git and is ignored now, and whatever cannot be read.
    pub left: Vec<String>,
    pub more: usize,
}
impl Loose {
    fn stays(&mut self, name: &str) {
        match self.left.len() < NAMES {
            true => self.left.push(clean(name)),
            false => self.more += 1,
        }
    }
    /// All that is changed, whether it can come along or not.
    pub fn all(&self) -> usize {
        self.files + self.left.len() + self.more
    }
}
/// What was done in the copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Done {
    pub name: String,
    /// The file as it was written. None: it was deleted.
    stamp: Option<(u64, SystemTime)>,
}
enum Step {
    Write(String),
    Delete(String),
}

/// A name from Git that stays below the folder and out of Git's own.
fn inside(name: &str) -> bool {
    let own = |part: &std::ffi::OsStr| part.eq_ignore_ascii_case(".git");
    // Git writes strokes, and only Windows takes the other sign for one.
    let strange = cfg!(windows) && name.contains('\\');
    let mut parts = Path::new(name).components();
    let mut below = || parts.all(|part| matches!(part, Component::Normal(part) if !own(part)));
    !name.is_empty() && !strange && below()
}
fn sort(root: &Path) -> Result<(Vec<Step>, Loose)> {
    let place = Place::find(root)?;
    // Half of a merge is no work that could go on without the other half.
    settled(&place)?;
    let (mut steps, mut loose, mut bytes) = (Vec::new(), Loose::default(), 0);
    let mut conflict = false;
    // Out of Git but still on disk. Such a file is told once more as a new one, unless Git
    // ignores it now.
    let mut unlisted = BTreeSet::new();
    let whole = scan(&place, true, &mut |row: &Row| {
        let (name, kind) = (&row.change.path, row.change.kind);
        conflict |= kind == Kind::Conflict;
        let size = size(root, name).filter(|_| inside(name));
        if kind == Kind::Deleted && size.is_some() {
            unlisted.insert(name.clone());
            return Take::Skip;
        }
        let known = unlisted.remove(name);
        let most = match row.head == 0 && row.index == 0 && !known {
            true => NEW,
            false => BYTES,
        };
        let room = steps.len() < FILES && inside(name);
        match size.filter(|_| room) {
            Some(size) if size <= most && bytes + size <= BYTES => {
                bytes += size;
                steps.push(Step::Write(name.clone()))
            }
            None if room && kind == Kind::Deleted => steps.push(Step::Delete(name.clone())),
            _ => loose.stays(name),
        }
        Take::Skip
    })?;
    if whole.is_none() {
        return Err("Git değişen dosyaları zamanında söyleyemedi.".into());
    }
    if conflict {
        return Err("Çözülmemiş çakışma var.".into());
    }
    // Where names differ only in their case, the old one still finds a renamed file.
    let new = steps.iter().filter_map(|step| match step {
        Step::Write(name) => Some(name.to_lowercase()),
        Step::Delete(_) => None,
    });
    let new: HashSet<_> = new.collect();
    let gone = |name: &&String| !new.contains(&name.to_lowercase());
    unlisted
        .iter()
        .filter(gone)
        .for_each(|name| loose.stays(name));
    loose.files = steps.len();
    Ok((steps, loose))
}
/// Looks what could come along. Nothing is read but names and sizes.
pub(super) fn count(root: &Path) -> Result<Loose> {
    sort(root).map(|(_, loose)| loose)
}
fn stamp(top: &Path, name: &str) -> Option<(u64, SystemTime)> {
    size(top, name)?;
    let meta = top.join(name).symlink_metadata().ok()?;
    Some((meta.len(), meta.modified().ok()?))
}
/// Takes a file of the copy away, or a link, but never through a link. True when none is there.
fn clear(top: &Path, name: &str) -> bool {
    let mut path = top.to_owned();
    let parts: Vec<_> = name.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        path.push(part);
        let last = i + 1 == parts.len();
        match path.symlink_metadata() {
            Err(_) => return true,
            Ok(meta) if last => return !meta.is_dir() && fs::remove_file(&path).is_ok(),
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return false,
        }
    }
    false
}
/// Goes on up from a file that is gone, as Git does: a folder without files is none.
fn prune(top: &Path, name: &str) {
    let path = top.join(name);
    let above = path.ancestors().skip(1);
    for folder in above.take_while(|folder| *folder != top) {
        if fs::remove_dir(folder).is_err() {
            break;
        }
    }
}
/// Brings the work of the project `root` into its new copy `top`. The names that did not get
/// there are told.
pub(super) fn bring(
    root: &Path,
    top: &Path,
    cancel: &AtomicBool,
) -> Result<(Vec<Done>, Vec<String>, Loose)> {
    let (steps, loose) = sort(root)?;
    let (mut done, mut lost) = (Vec::new(), Vec::new());
    // A folder can stand where a file was, so what is gone goes first.
    let (gone, new): (Vec<_>, Vec<_>) = steps
        .into_iter()
        .partition(|step| matches!(step, Step::Delete(_)));
    for step in gone.into_iter().chain(new) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let (name, stamp) = match step {
            Step::Delete(name) => {
                let gone = clear(top, &name);
                gone.then(|| prune(top, &name));
                (name, gone.then_some(None))
            }
            Step::Write(name) => {
                // Not before the file can be read: the copy keeps what it has otherwise.
                let there = fs::File::open(root.join(&name)).is_ok() && clear(top, &name);
                let new = there.then(|| write(root, top, &name)).flatten();
                let stamp = new.and_then(|()| stamp(top, &name));
                (name, stamp.map(Some))
            }
        };
        match stamp {
            Some(stamp) => done.push(Done { name, stamp }),
            None => lost.push(clean(&name)),
        }
    }
    Ok((done, lost, loose))
}
/// Nobody has touched the copy since this work came into it.
pub(super) fn untouched(top: &Path, done: &[Done]) -> Result<bool> {
    let same = |one: &Done| stamp(top, &one.name) == one.stamp;
    if !done.iter().all(same) {
        return Ok(false);
    }
    let known: HashSet<_> = done.iter().map(|one| one.name.as_str()).collect();
    let mut own = true;
    let whole = scan(&Place::find(top)?, true, &mut |row: &Row| {
        own &= known.contains(row.change.path.as_str());
        if own { Take::Skip } else { Take::Stop }
    })?;
    Ok(own && whole.is_some())
}

#[cfg(test)]
mod tests;
