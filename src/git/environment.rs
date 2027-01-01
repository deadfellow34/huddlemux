//! Platform-specific setup for Git child processes.
#[cfg(windows)]
use std::path::PathBuf;
#[cfg(unix)]
use std::process::Command;

/// Git for Windows interprets verbatim paths in GIT_DIR and GIT_INDEX_FILE
/// differently from the filesystem. Use an ordinary spelling only when it
/// resolves back to the same existing storage folder.
#[cfg(windows)]
pub(crate) fn storage_dir(dir: PathBuf) -> PathBuf {
    use std::path::{Component, Prefix};
    if let Some(Component::Prefix(prefix)) = dir.components().next()
        && matches!(
            prefix.kind(),
            Prefix::VerbatimDisk(_) | Prefix::VerbatimUNC(_, _)
        )
        && let Some(name) = dir.to_str()
    {
        let ordinary = PathBuf::from(crate::editors::plain(name));
        if ordinary.canonicalize().is_ok_and(|real| real == dir) {
            return ordinary;
        }
    }
    dir
}

/// Git can replace the inode when it writes a tracked file. Limit the child's
/// creation permissions from the start, including before the first write.
#[cfg(unix)]
pub(crate) fn restrict_creation(git: &mut Command, mode: u32) {
    use std::os::unix::process::CommandExt;
    #[cfg(any(
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "dragonfly"
    ))]
    type Mode = u16;
    #[cfg(not(any(
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "dragonfly"
    )))]
    type Mode = u32;
    unsafe extern "C" {
        fn umask(mask: Mode) -> Mode;
    }
    // Git tracks the owner's execute bit. An executable checkout must be
    // able to restore it even if only a group could still execute the file.
    // Preserve existing group/other restrictions on an executable script.
    let allowed = if mode & 0o111 == 0 {
        mode | ((mode & 0o444) >> 2)
    } else {
        mode | ((mode & 0o400) >> 2)
    };
    let deny = (!allowed & 0o777) as Mode;
    // SAFETY: umask is async-signal-safe. Only the forked child is affected;
    // the parent's mask is untouched and a stricter inherited mask still wins.
    unsafe {
        git.pre_exec(move || {
            let inherited = umask(0o777);
            umask(inherited | deny);
            Ok(())
        });
    }
}
