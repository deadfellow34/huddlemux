//! Which changes belong to a commit, and what their files held when the user decided.
use super::super::super::run::{self, Place};
use super::super::super::status::lines::{Moves, join, renames};
use super::super::super::status::{Kind, Listing, Row, Take, base, scan, tip};
use super::{Path, PathBuf, Result};
use crate::model::clean;
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    hash::{DefaultHasher, Hasher},
    io::{ErrorKind, Read},
};

/// Up to here the content decides whether a file changed, beyond it the time.
const HASHED: u64 = 8 * 1024 * 1024;
const HASHED_TOTAL: u64 = 128 * 1024 * 1024;
pub(in super::super) type Names<'a> = BTreeSet<&'a str>;

/// The current changes for the given names, or the reason why they cannot be committed.
pub(super) fn chosen(place: &Place, paths: &[String]) -> Result<Listing> {
    let wanted = paths.iter().map(String::as_str).collect::<Names<'_>>();
    let (mut list, clash) = find(place, &wanted)?;
    let found = list.rows.iter();
    let found = found.flat_map(|r| [&*r.change.path, &*r.change.from]);
    let found = found.collect::<HashSet<_>>();
    if let Some(name) = wanted.iter().find(|name| !found.contains(**name)) {
        return Err(format!(
            "{} değişiklik listesinde yok. Listeyi yenile, sonra tekrar seç.",
            clean(name)
        ));
    }
    if let Some(name) = found.iter().find(|name| name.ends_with('/')) {
        return Err(format!(
            "{} ayrı bir Git deposu. Onun değişikliklerini kendi klasöründe commit et.",
            clean(name)
        ));
    }
    if let Some(name) = clash {
        return Err(format!(
            "{name} dosyasını da seç, çünkü yerini seçtiğin dosyalardan biri aldı."
        ));
    }
    // Staged and then deleted: neither HEAD nor the disk knows it.
    let empty = |r: &Row| r.head == 0 && r.change.kind == Kind::Deleted;
    if list.rows.iter().all(empty) {
        return Err("Seçtiğin dosyalar artık yok. Commit edilecek bir şey kalmadı.".into());
    }
    list.rows
        .sort_unstable_by(|a, b| a.change.path.cmp(&b.change.path));
    Ok(list)
}

/// The rows of the chosen files, and the name of one that cannot stay out.
pub(in super::super) fn find(
    place: &Place,
    wanted: &Names<'_>,
) -> Result<(Listing, Option<String>)> {
    let above = wanted.iter().flat_map(|p| parents(p));
    let above = above.collect::<HashSet<_>>();
    // A folder took the place of a file or the other way round. There is room for only one of
    // them, so the file that left belongs to the same commit.
    let displaced = |name: &str| above.contains(name) || parents(name).any(|p| wanted.contains(p));
    let (mut moves, mut clash) = (Moves::new(), None);
    let base = base(&place.root, &tip(&place.root, "HEAD")?.unwrap_or_default())?;
    renames(&place.root, &base, &mut |from, to| {
        if wanted.contains(to) {
            moves.insert(to.into(), from.into());
        } else if displaced(from) {
            clash = Some(clean(to));
        }
    })?;
    let old = moves.values().map(String::as_str).collect::<HashSet<_>>();
    let mut take = |row: &Row| {
        let c = &row.change;
        if c.kind == Kind::Conflict || wanted.contains(&*c.path) || old.contains(&*c.path) {
            return Take::Keep;
        }
        if c.kind == Kind::Deleted && displaced(&c.path) {
            clash.get_or_insert_with(|| clean(&c.path));
        }
        Take::Skip
    };
    let mut list = scan(place, true, &mut take)?.ok_or(run::LATE)?;
    list.solved()?;
    join(&mut list.rows, &moves);
    // An old name is still a row of its own when its file is still there. Nobody chose it.
    list.rows.retain(|r| wanted.contains(&*r.change.path));
    Ok((list, clash))
}
/// `a/b/c` lies in `a/b` and in `a`.
fn parents(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(i, _)| &path[..i])
}

/// What a file held when the user decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) enum Print {
    Gone,
    Link(PathBuf),
    File {
        len: u64,
        runs: bool,
        mark: u64,
    },
    /// For a submodule the commit it is on.
    Folder(String),
}

pub(in super::super) fn look(root: &Path, rows: &[Row]) -> Result<Vec<Print>> {
    let mut left = HASHED_TOTAL;
    let prints = rows.iter().map(|row| {
        if row.change.kind == Kind::Deleted && row.index == 0 {
            // It only leaves the index. The file on disk is not part of the commit.
            return Ok(Print::Gone);
        }
        print(root, row, &mut left)
    });
    prints.collect()
}
fn print(root: &Path, row: &Row, left: &mut u64) -> Result<Print> {
    let path = root.join(&row.change.path);
    let error = |e| {
        format!(
            "{} okunamadı. Dosyanın izinlerini kontrol et. {e}",
            clean(&row.change.path)
        )
    };
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(Print::Gone);
        }
        Err(e) => return Err(error(e)),
    };
    if meta.is_symlink() {
        return Ok(Print::Link(fs::read_link(&path).map_err(error)?));
    }
    if meta.is_dir() {
        let submodule = [row.head, row.index, row.tree].contains(&0o160000);
        let commit = if submodule { tip(&path, "HEAD")? } else { None };
        return Ok(Print::Folder(commit.unwrap_or_default()));
    }
    #[cfg(unix)]
    let runs = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let runs = false;
    let mark = if meta.is_file() && meta.len() <= HASHED.min(*left) {
        *left -= meta.len();
        hash(&path).map_err(error)?
    } else {
        crate::cache::hash(meta.modified().ok())
    };
    Ok(Print::File {
        len: meta.len(),
        runs,
        mark,
    })
}
fn hash(path: &Path) -> std::io::Result<u64> {
    let mut hasher = DefaultHasher::new();
    let mut file = fs::File::open(path)?.take(HASHED + 1);
    let mut buf = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buf)? {
            0 => return Ok(hasher.finish()),
            n => hasher.write(&buf[..n]),
        }
    }
}
