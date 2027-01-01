//! Whether something on disk is older than a snapshot. A turn can move a file here from an
//! ignored folder or from outside the project. No snapshot has it then, and undoing the turn
//! must not delete what can be the only copy.
use std::{path::Path, time::SystemTime};

#[cfg(all(target_os = "linux", target_env = "musl"))]
mod musl;

/// A moment in the life of a file system.
#[derive(Clone, Copy, Debug)]
pub(super) struct Moment {
    pub(super) time: SystemTime,
    /// macOS numbers its files in the order in which they were created. Times are no help there,
    /// because a copy can have those of its original.
    #[cfg(target_os = "macos")]
    last: Option<(u64, u64)>,
}

/// Whether a file keeps its number for as long as it exists. On FAT and exFAT the number is the
/// place of the content, so writing changes it. macOS shows such a disk by folders that have no
/// second link.
#[cfg(target_os = "macos")]
pub(super) fn steady(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    folder.metadata().is_ok_and(|m| m.nlink() > 1)
}
#[cfg(not(target_os = "macos"))]
pub(super) fn steady(_: &Path) -> bool {
    true
}

impl Moment {
    /// `mark` is the name of a file that may exist for an instant.
    #[cfg(target_os = "macos")]
    pub fn now(mark: &Path) -> Self {
        use std::{fs, os::unix::fs::MetadataExt};
        let time = SystemTime::now();
        let meta = fs::File::create_new(mark).and_then(|f| f.metadata());
        let _ = fs::remove_file(mark);
        let meta = meta.ok().filter(|_| mark.parent().is_some_and(steady));
        let last = meta.map(|m| (m.dev(), m.ino()));
        Self { time, last }
    }
    #[cfg(not(target_os = "macos"))]
    pub fn now(_: &Path) -> Self {
        let time = SystemTime::now();
        Self { time }
    }

    /// The last file that macOS knew, for whoever writes the moment down. Zeros: none.
    #[cfg(target_os = "macos")]
    pub fn numbers(&self) -> (u64, u64) {
        self.last.unwrap_or_default()
    }
    #[cfg(not(target_os = "macos"))]
    pub fn numbers(&self) -> (u64, u64) {
        (0, 0)
    }
    #[cfg(target_os = "macos")]
    pub fn with(time: SystemTime, numbers: (u64, u64)) -> Self {
        let last = Some(numbers).filter(|n| *n != (0, 0));
        Self { time, last }
    }
    #[cfg(not(target_os = "macos"))]
    pub fn with(time: SystemTime, _: (u64, u64)) -> Self {
        Self { time }
    }

    /// Whether a file or folder existed at this moment, under whatever name. None if the file
    /// system does not tell.
    pub fn knew(&self, path: &Path) -> Option<bool> {
        let meta = path.symlink_metadata().ok()?;
        #[cfg(target_os = "macos")]
        if let Some((disk, last)) = self.last {
            use std::os::unix::fs::MetadataExt;
            if meta.dev() == disk {
                return Some(meta.ino() < last);
            }
        }
        let created = meta.created().ok();
        #[cfg(all(target_os = "linux", target_env = "musl"))]
        let created = created.or_else(|| musl::birth(path, &meta));
        Some(created? < self.time)
    }

    /// Whether nobody wrote to a file since. Windows gives a new file the age of one with the
    /// same name that was just deleted, so there the age alone proves nothing.
    pub fn untouched(&self, path: &Path) -> bool {
        let time = path.symlink_metadata().and_then(|m| m.modified());
        time.is_ok_and(|t| t < self.time)
    }
}
