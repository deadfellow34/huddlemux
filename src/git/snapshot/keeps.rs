//! Whether files can be written back from a snapshot, asked before anybody changes them.
use super::{Fail, SavedBlobs, Skip, Snapshot, Store, compare::entries, index::MODULE, run};
use std::{collections::BTreeSet, fs, path::Path, time::Instant};

impl Snapshot {
    /// Names whose recorded worktree already had the given Git mode and blob.
    pub(in crate::git) fn matching<'a>(
        &self,
        versions: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Result<BTreeSet<&'a str>, String> {
        let known = entries(&self.0)?;
        let same = versions.filter_map(|(name, version)| {
            let entry = known.get(name.as_bytes())?;
            let recorded = format!("{:06o} {}", entry.mode, entry.id);
            (recorded == version).then_some(name)
        });
        Ok(same.collect())
    }

    /// The first of these files whose present content is not in here. A name without a file
    /// has nothing to lose. `dir` is the recorded folder.
    pub fn lacks<'a>(
        &self,
        dir: &Path,
        paths: impl Iterator<Item = &'a str>,
    ) -> Result<Option<&'a str>, String> {
        let known = entries(&self.0)?;
        let kept = |path: &str| {
            let name = path.as_bytes();
            // Of a watched file only the size and the time were recorded.
            let read = !self.0.opaque.contains_key(name);
            read && known.get(name).is_some_and(|e| e.mode != MODULE)
        };
        let mut lost = paths.filter(|path| {
            let meta = dir.join(path).symlink_metadata();
            meta.is_ok_and(|meta| !meta.is_dir()) && !kept(path)
        });
        Ok(lost.next())
    }
}

impl Store {
    /// Removing the last index entry can leave an uncommitted blob unreachable.
    /// Pack just the selected versions in the private store before that happens.
    pub(in crate::git) fn save_blobs(
        &self,
        before: &Snapshot,
        ids: String,
    ) -> Result<Option<SavedBlobs>, String> {
        if ids.is_empty() {
            return Ok(None);
        }
        let record = &before.0;
        let pack = self.0.index(&record.place);
        let failed = |e| format!("Değişiklik kaydı yazılamadı. Disk alanını denetle. {e}");
        let file = fs::File::create_new(&pack.path).map_err(failed)?;
        let mut cmd = record.place.command(
            &record.site,
            &record.site.root,
            &record.index.path,
            &[&record.site.objects],
            &self.0.env,
        );
        cmd.args([
            "pack-objects",
            "-q",
            "--stdout",
            "--window=0",
            "--no-reuse-object",
        ]);
        let limits = self.0.limits;
        let room = limits.bytes.min(limits.total.saturating_sub(self.0.used()));
        let until = Instant::now() + limits.time;
        run::start(cmd, ids.as_bytes().to_vec(), room, Some(file))
            .and_then(|running| running.finish(until))
            .and_then(run::Reply::data)
            .map_err(|e| match e {
                Fail::Skip(Skip::TooManyFiles) => Skip::TooLarge.message().into(),
                _ => e.text(),
            })?;
        record
            .place
            .grow(pack.path.metadata().map_err(failed)?.len());
        Ok(Some(SavedBlobs {
            pack,
            ids: ids.into(),
        }))
    }
}

impl SavedBlobs {
    /// Missing objects must be put back before restoring the index. Git's
    /// update-index accepts missing IDs and would report a false success.
    pub(in crate::git) fn ensure(&self, root: &Path) -> Result<(), String> {
        use super::super::run::{feed, gather, local};
        let mut check = local(root);
        check.env("GIT_NO_LAZY_FETCH", "1").args([
            "--no-replace-objects",
            "cat-file",
            "--batch-check=%(objecttype)",
        ]);
        let answer = gather(&mut check, self.ids.as_bytes().to_vec())?;
        if answer.code == Some(0) && answer.out == b"blob\n".repeat(self.ids.lines().count()) {
            return Ok(());
        }
        let data = fs::read(&self.pack.path)
            .map_err(|e| format!("Hazırlık alanı okunamadı. Tekrar dene. {e}"))?;
        feed(local(root).args(["unpack-objects", "-q", "--strict"]), data)
    }
}
