//! Folders of the ordinary account that a further one reads as well.
use super::Left;
use std::{fs, io, path::Path};

/// More skills than this nobody has.
const MOST: usize = 2000;

/// Folders in which the assistant itself writes nothing.
pub(super) fn whole(usual: &Path, home: &Path, names: &[&str], left: &mut Left) {
    for name in names {
        if one(&usual.join(name), &home.join(name)).is_err() {
            left.folders.push((*name).into())
        }
    }
}
/// The folders in this folder one by one: the assistant puts some of its own beside them.
pub(super) fn each(usual: &Path, home: &Path, name: &str, left: &mut Left) {
    let (from, to) = (usual.join(name), home.join(name));
    tidy(&from, &to);
    let mut wrong = false;
    let items = fs::read_dir(&from)
        .into_iter()
        .flatten()
        .flatten()
        .take(MOST);
    for item in items {
        let own = item.file_name();
        if own.to_string_lossy().starts_with('.') || !item.path().is_dir() {
            continue;
        }
        let made = crate::system::private(&to).and_then(|()| one(&item.path(), &to.join(own)));
        wrong |= made.is_err()
    }
    if wrong {
        left.folders.push(name.into())
    }
}
/// Links that led to a folder which is gone.
fn tidy(from: &Path, to: &Path) {
    for item in fs::read_dir(to).into_iter().flatten().flatten().take(MOST) {
        gone(from, &item.path())
    }
}
fn gone(from: &Path, link: &Path) {
    let Ok(target) = fs::read_link(link) else {
        return;
    };
    if target.starts_with(from) && !target.exists() {
        // Only the link goes, never what it leads to.
        let _ = fs::remove_file(link).or_else(|_| fs::remove_dir(link));
    }
}
/// What stands there already stays, whatever it is.
fn one(target: &Path, at: &Path) -> io::Result<()> {
    gone(target, at);
    if !target.is_dir() || fs::symlink_metadata(at).is_ok() {
        return Ok(());
    }
    link(target, at)
}
#[cfg(unix)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}
/// A link needs a right that most users of Windows do not have. A junction needs none, but
/// only a program of the system makes one. No path of the user goes into its line: only the
/// way from one folder to the other, and only where that is made of plain signs.
#[cfg(windows)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    use std::{os::windows::process::CommandExt, process::Command};
    // A filesystem can accept the request without providing a usable
    // directory. Only report success for the requested account folder.
    let expected = target.canonicalize()?;
    let connected = || at.canonicalize().is_ok_and(|path| path == expected);
    if std::os::windows::fs::symlink_dir(target, at).is_ok() && connected() {
        return Ok(());
    }
    let (dir, name) = at
        .parent()
        .zip(at.file_name())
        .ok_or(io::ErrorKind::NotFound)?;
    let way = way(dir, target).ok_or(io::ErrorKind::Unsupported)?;
    let name = name
        .to_str()
        .filter(|name| plain(name))
        .ok_or(io::ErrorKind::Unsupported)?;
    let cmd = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|root| root.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?
        .join("System32/cmd.exe");
    let done = Command::new(cmd)
        .current_dir(dir)
        .creation_flags(0x0800_0000)
        .args(["/d", "/c", "mklink", "/J", name, &way])
        .output()?;
    match done.status.success() && connected() {
        true => Ok(()),
        false => Err(io::ErrorKind::PermissionDenied.into()),
    }
}
#[cfg(any(windows, test))]
fn plain(name: &str) -> bool {
    let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    !name.is_empty() && name.chars().all(good) && !name.starts_with('-')
}
/// The way from a folder to another one. None where a name in it has other than plain signs.
#[cfg(any(windows, test))]
fn way(from: &Path, to: &Path) -> Option<String> {
    let (from, to): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if same == 0 || same == to.len() {
        return None;
    }
    let mut way = vec![".."; from.len() - same];
    for part in &to[same..] {
        way.push(part.as_os_str().to_str().filter(|name| plain(name))?)
    }
    Some(way.join("\\"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[cfg(windows)]
    #[test]
    fn a_folder_is_reported_as_connected_only_if_it_can_be_read() {
        let place = crate::accounts::tests::Place::new("check-link");
        let usual = place.dir.join("usual");
        let home = place.dir.join("second");
        fs::create_dir_all(usual.join("agents")).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(usual.join("agents/ready"), b"test").unwrap();
        let mut left = Left::default();
        whole(&usual, &home, &["agents"], &mut left);
        let actual = fs::read(home.join("agents/ready")).is_ok_and(|data| data == b"test");
        assert_eq!(left.folders.is_empty(), actual);
        if !actual {
            assert_eq!(left.folders, ["agents"]);
        }
        assert_eq!(fs::read(usual.join("agents/ready")).unwrap(), b"test");
    }

    #[test]
    fn only_a_plain_way_goes_into_the_line_of_a_program() {
        let own = PathBuf::from("/u/Ayşe Nur & co/.huddlemux/accounts/claude-1/home");
        let way = |to: &str| way(&own, Path::new(to));
        let usual = "/u/Ayşe Nur & co/.claude/agents";
        assert_eq!(way(usual).as_deref(), Some(r"..\..\..\..\.claude\agents"));
        assert_eq!(way("/u/Ayşe Nur & co/.claude/a&b"), None);
        assert_eq!(way("/v/x y/.claude/agents"), None);
        assert_eq!(way("/u/Ayşe Nur & co/%PATH%"), None);
        assert_eq!(way("relative"), None);
    }
}
