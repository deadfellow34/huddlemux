//! The index file a snapshot starts from: a private copy of the user's one. Its stored file
//! times let Git skip every file that did not change since.
use super::{
    Fail, Inner, Outcome, Skip,
    index::{MODULE, Row, native, parse},
    place::{File, Place, write},
    record::Job,
    run,
};
use std::{
    collections::HashMap,
    fs,
    io::{ErrorKind, Read},
    path::Path,
    sync::Arc,
    time::SystemTime,
};

/// Tells whether the user's index is still the file that was copied. None if there is none.
pub(super) type Stamp = Option<(Option<SystemTime>, u64, u64)>;

pub(super) fn stamp(index: &Path) -> Stamp {
    let meta = fs::metadata(index).ok()?;
    #[cfg(unix)]
    let node = std::os::unix::fs::MetadataExt::ino(&meta);
    #[cfg(not(unix))]
    let node = 0;
    Some((meta.modified().ok(), meta.len(), node))
}

#[derive(Debug)]
pub(super) struct Seed {
    pub place: Arc<Place>,
    pub index: Arc<File>,
    /// Tracked files that Git was told not to look at. They have to be read again.
    pub forced: Vec<Vec<u8>>,
}

impl Inner {
    pub fn index(&self, place: &Place) -> Arc<File> {
        let path = place.path.join(format!("index-{}", self.number()));
        Arc::new(File { path })
    }
}

fn unwritten(e: std::io::Error) -> Fail {
    Fail::Text(format!(
        "Değişiklik kaydı yazılamadı. Disk alanını denetle. {e}"
    ))
}

/// The copy keeps the time of the original. Git looks closer at files that were written in the
/// same second as the index, and a newer time would hide a change made in that second.
fn save(path: &Path, data: &[u8], time: SystemTime) -> Outcome<()> {
    fs::write(path, data).map_err(unwritten)?;
    date(path, time)
}
pub(super) fn date(path: &Path, time: SystemTime) -> Outcome<()> {
    let file = fs::File::options().write(true).open(path);
    file.and_then(|f| f.set_modified(time)).map_err(unwritten)
}
pub(super) fn dated(path: &Path) -> Outcome<SystemTime> {
    let time = fs::metadata(path).and_then(|m| m.modified());
    time.map_err(unwritten)
}

impl Job<'_> {
    /// A copy of an older private index, so that the older snapshot keeps its own.
    pub fn copy(&self, place: &Place, from: &File) -> Outcome<Arc<File>> {
        let to = self.inner.index(place);
        let data = fs::read(&from.path).map_err(unwritten)?;
        save(&to.path, &data, dated(&from.path)?)?;
        Ok(to)
    }

    pub fn fresh(&self, place: Arc<Place>) -> Outcome<Seed> {
        let index = self.inner.index(&place);
        let rows = self.import(&place, &index)?;
        Ok(Seed {
            forced: self.overlooked(&rows),
            place,
            index,
        })
    }

    fn import(&self, place: &Place, index: &File) -> Outcome<Vec<Row>> {
        let git = |args: &[&str]| {
            let mut cmd = self.git(place, index, false);
            cmd.args(args);
            run::run(cmd, Vec::new(), 4096, self.until)
        };
        let Some((data, time)) = self.read(&self.site.index)? else {
            // A new repository has no index file. An empty one still has to exist, so that a
            // lost file is never taken for "no files".
            git(&["read-tree", "--empty"])?;
            return Ok(Vec::new());
        };
        save(&index.path, &data, time)?;
        let sha256 = self.site.settings.sha256;
        let shared = match parse(&data, sha256) {
            Some(found) if !found.partial => return Ok(found.rows),
            Some(found) => found.shared,
            None => None,
        };
        if let Some(name) = shared {
            let name = format!("sharedindex.{name}");
            let data = self.read(&self.site.index.with_file_name(&name))?;
            // Git just replaced both files. The next attempt finds the new ones.
            let (data, _) =
                data.ok_or("Git hazırlık alanı tam bu sırada değişti. Yeniden dene.")?;
            write(&place.path.join(name), &data, self.inner.number()).map_err(unwritten)?;
        }
        git(&[
            "update-index",
            "--index-version",
            "2",
            "--force-write-index",
        ])?;
        let data = fs::read(&index.path).map_err(unwritten)?;
        match parse(&data, sha256) {
            Some(found) if !found.partial => Ok(found.rows),
            _ => Err(
                "Git hazırlık alanının biçimi tanınmıyor. Huddlemux’u güncelleyip yeniden dene."
                    .into(),
            ),
        }
    }

    /// Git replaces its index as a whole, so one open file is always complete.
    fn read(&self, index: &Path) -> Outcome<Option<(Vec<u8>, SystemTime)>> {
        let failed = |e| {
            Fail::Text(format!(
                "Git hazırlık alanı okunamadı. Klasör izinlerini denetle. {e}"
            ))
        };
        let file = match fs::File::open(index) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(failed(e)),
        };
        let time = file.metadata().and_then(|m| m.modified()).map_err(failed)?;
        let limit = self.limits.index;
        let mut data = Vec::new();
        file.take(limit + 1)
            .read_to_end(&mut data)
            .map_err(failed)?;
        if data.len() as u64 > limit {
            return Err(Fail::Skip(Skip::TooManyFiles));
        }
        Ok(Some((data, time)))
    }

    /// Files marked as unchanged, also if they are missing now, and files that exist although
    /// they are marked as not checked out. People use both marks to keep local settings out of
    /// `git status`.
    fn overlooked(&self, rows: &[Row]) -> Vec<Vec<u8>> {
        let mut folders = HashMap::new();
        let mut exists = |path: &[u8]| {
            let parent = path.iter().rposition(|b| *b == b'/').unwrap_or(0);
            *folders.entry(path[..parent].to_vec()).or_insert_with(|| {
                native(&path[..parent]).is_some_and(|p| self.dir.join(p).is_dir())
            }) && native(path).is_some_and(|p| self.dir.join(p).symlink_metadata().is_ok())
        };
        rows.iter()
            .filter(|r| (r.trusted || r.absent) && r.entry.mode != MODULE)
            .filter_map(|r| Some((r, r.path.strip_prefix(self.site.prefix.as_slice())?)))
            .filter(|(r, path)| r.trusted || exists(path))
            .map(|(_, path)| path.to_vec())
            .collect()
    }
}
