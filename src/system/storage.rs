//! Move the legacy directories in place. Copies would split open session locks
//! and leave queued attachments pointing at the wrong set of files.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

const DATA: &str = ".huddlemux";
const OLD_DATA: &str = ".ortak";

static MIGRATE: AtomicBool = AtomicBool::new(false);

/// Enable the one-time move only for application entry points. Merely
/// looking up a path from a library, test or diagnostic must not move data.
pub fn enable_storage_migration() {
    MIGRATE.store(true, Ordering::Release);
}

pub(super) fn data() -> Result<PathBuf, String> {
    for key in ["HUDDLEMUX_HOME", "ORTAK_HOME"] {
        if let Some(path) = env::var_os(key).filter(|p| !p.is_empty()) {
            return Ok(path.into());
        }
    }
    let home = crate::model::home().ok_or("HUDDLEMUX_HOME veya kullanıcı profili gerekli.")?;
    static LOCATION: OnceLock<PathBuf> = OnceLock::new();
    Ok(LOCATION
        .get_or_init(|| resolve(Path::new(&home), DATA, OLD_DATA))
        .clone())
}

pub(crate) fn cache() -> Option<PathBuf> {
    let parent = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| crate::model::home().map(|p| PathBuf::from(p).join(".cache")))?;
    static LOCATION: OnceLock<PathBuf> = OnceLock::new();
    Some(
        LOCATION
            .get_or_init(|| resolve(&parent, "huddlemux", "ortak"))
            .clone(),
    )
}

// A path that exists, even an empty directory or dangling link, is never
// replaced. Don't merge two profiles: their credentials and permissions differ.
fn absent(path: &Path) -> bool {
    matches!(path.symlink_metadata(), Err(e) if e.kind() == io::ErrorKind::NotFound)
}

fn resolve(parent: &Path, name: &str, previous: &str) -> PathBuf {
    let new = parent.join(name);
    let old = parent.join(previous);
    // This marker travels with the directory. A crash after the rename
    // must not strand attachments that still refer to their original paths.
    const MARKER: &str = ".huddlemux-upgrade-v1";
    if !MIGRATE.load(Ordering::Acquire) {
        return if absent(&new) && old.is_dir() {
            old
        } else {
            new
        };
    }
    let lock = parent.join(".huddlemux-migration.lock");
    if absent(&old) && absent(&lock) && (name != DATA || !new.join(MARKER).is_file()) {
        return new;
    }
    // A process may be between rename and link creation, or reverting a
    // failed junction. Only decide which directory is authoritative under
    // the same lock as the process performing that move.
    let Ok(_guard) = super::lock(&lock, true) else {
        return if absent(&new) && old.is_dir() {
            old
        } else {
            new
        };
    };
    if !absent(&new) {
        if name == DATA && absent(&old) && new.join(MARKER).is_file() {
            let _ = redirect(parent);
        }
        return new;
    }
    if !old.is_dir() {
        return new;
    }
    // Never move a user-managed link. When a directory cannot be renamed,
    // keep using the old location until a later launch.
    if !parent.is_absolute() || !old.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return old;
    }
    if name == DATA {
        let marker = old.join(MARKER);
        if !marker.is_file() && fs::File::create_new(marker).is_err() {
            return old;
        }
    }
    if fs::rename(&old, &new).is_err() {
        return old;
    }
    // Only the data directory has durable absolute references. The cache is
    // disposable and older versions can rebuild their own index if necessary.
    if name == DATA && redirect(parent).is_err() && absent(&old) && fs::rename(&new, &old).is_ok() {
        return old;
    }
    new
}

#[cfg(unix)]
fn redirect(parent: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(DATA, parent.join(OLD_DATA))
}

#[cfg(windows)]
fn redirect(parent: &Path) -> io::Result<()> {
    use std::{os::windows::process::CommandExt, process::Command};
    // A junction works without Developer Mode. Keep the shell input constant
    // and never interpolate a user-supplied home path into it.
    let cmd = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|root| root.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?
        .join("System32/cmd.exe");
    if !matches!(parent.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let result = Command::new(cmd)
        .current_dir(parent)
        .creation_flags(0x08000000)
        .args(["/d", "/c", "mklink", "/J", OLD_DATA, DATA])
        .output()?;
    if result.status.success() {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}
