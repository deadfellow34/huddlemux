//! Whether files can be written back from a snapshot, asked before anybody changes them.
use super::{Snapshot, compare::entries, index::MODULE};
use std::path::Path;

impl Snapshot {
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
