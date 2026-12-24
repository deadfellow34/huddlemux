//! Files under a filter, like those of Git LFS, that are too large to read before a turn. A
//! change is seen, the content is not. Git is told not to look at them: it reads a file that is
//! as old as its index, and without the filter the content never fits. So this looks at their
//! size and time instead.
use super::{
    Outcome,
    compare::{Entries, listed},
    index::{Entry, native},
    plan::Plan,
    record::Job,
    run,
    seed::{Seed, date, dated},
};
use std::{
    collections::HashSet,
    fs::Metadata,
    io::ErrorKind,
    time::{Duration, UNIX_EPOCH},
};

impl Entry {
    /// This version with what Git would note about the file that lies there now.
    fn seen(&self, meta: &Metadata) -> Self {
        let time = meta.modified().ok();
        let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        let time: Duration = time.unwrap_or_default();
        #[cfg(unix)]
        let node = std::os::unix::fs::MetadataExt::ino(meta) as u32;
        #[cfg(not(unix))]
        let node = self.node;
        Self {
            size: meta.len() as u32,
            mtime: (time.as_secs() as u32, time.subsec_nanos()),
            node,
            ..self.clone()
        }
    }
    /// Whether nobody wrote to the file in between. Not every program and disk knows all parts
    /// of a second.
    fn unwritten(&self, now: &Self) -> bool {
        let rough = |fine: u32, rough: u32| {
            let units = [1, 1_000, 1_000_000, 1_000_000_000];
            units.iter().any(|unit| fine / unit * unit == rough)
        };
        let (a, b) = (self.mtime, now.mtime);
        self.size == now.size && a.0 == b.0 && (rough(a.1, b.1) || rough(b.1, a.1))
    }
}

impl Job<'_> {
    /// Hides large files from Git. One that was written since the user's Git looked at it is
    /// read after all, because the stored form then says nothing about it.
    pub fn watch(&self, seed: &mut Seed, large: Vec<Vec<u8>>) -> Outcome<Entries> {
        let mut known = listed(&seed.index, self.site)?;
        for path in &seed.forced {
            known.remove(path);
        }
        let mut found = Entries::new();
        for path in large {
            let meta = native(&path).map(|p| self.dir.join(p).symlink_metadata());
            let (Some(old), Some(Ok(meta))) = (known.remove(&path), meta) else {
                continue;
            };
            let now = old.seen(&meta);
            if old.unwritten(&now) {
                found.insert(path, now);
            } else {
                seed.forced.push(path);
            }
        }
        let rows = found.iter().flat_map(|(path, e)| {
            let head = format!("{:o} {}\t", e.mode, e.id).into_bytes();
            [&head, &*self.site.prefix, path, b"\0"].concat()
        });
        // The entry gets no time, so it is never as old as the index.
        let mut cmd = self.git(&seed.place, &seed.index, false);
        cmd.args(["-c", "core.ignoreStat=true"]);
        cmd.args(["update-index", "-z", "--index-info"]);
        let time = dated(&seed.index.path)?;
        run::run(cmd, rows.collect(), 4096, self.until)?;
        date(&seed.index.path, time)?;
        Ok(found)
    }

    /// Adds the watched files that changed to the plan. `known` are paths that it already has.
    pub fn recheck<'l>(
        &self,
        plan: &mut Plan<'l>,
        watched: &'l Entries,
        known: &HashSet<&[u8]>,
    ) -> Outcome<()> {
        for (path, old) in watched {
            let Some(name) = native(path).filter(|_| !known.contains(path.as_slice())) else {
                continue;
            };
            match self.dir.join(name).symlink_metadata() {
                Ok(meta) if old.unwritten(&old.seen(&meta)) => {}
                Ok(meta) if !meta.is_dir() => {
                    // Git reads a file that it must not look at only if it is a new one.
                    plan.gone.push(path);
                    self.consider(plan, path, true)?;
                }
                // A closed folder hides it.
                Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
                _ => plan.gone.push(path),
            }
        }
        Ok(())
    }
}
