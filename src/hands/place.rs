//! Where a sub-agent may work: in the project of the chat, or in another worktree of the same
//! repository. Codex may write in its folder, so one that the assistant names must not lead
//! out of what the user has opened.
use crate::{editors, git};
use std::path::{Component, Path, PathBuf, Prefix};

/// The folder, without a link in it that could lead somewhere else later.
pub(super) fn folder(project: &Path, asked: &str) -> Result<PathBuf, String> {
    if asked.is_empty() {
        return Ok(project.to_owned());
    }
    let path = Path::new(asked);
    let up = path.components().any(|part| part == Component::ParentDir);
    if !path.is_absolute() || up {
        return Err("`folder` must be an absolute path without `..`.".into());
    }
    let out = "`folder` must be in the project or in one of its Git worktrees.";
    // Windows would sign in at the other computer only to look.
    if !near(project, path) {
        return Err(out.into());
    }
    let real = |path: &Path| path.canonicalize().ok().filter(|path| path.is_dir());
    let folder = real(path).ok_or("`folder` does not exist.")?;
    let top = real(project).ok_or("The folder of the chat is gone.")?;
    if let Ok(rest) = folder.strip_prefix(&top) {
        return Ok(match rest.as_os_str().is_empty() {
            true => project.to_owned(),
            false => project.join(rest),
        });
    }
    if !sibling(&top, &folder) {
        return Err(out.into());
    }
    Ok(folder.to_str().map(editors::plain).ok_or(out)?.into())
}
/// On a disk of this computer, or where the project is as well.
fn near(project: &Path, path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(at)) => {
            let disk = matches!(at.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_));
            disk || project.components().next() == Some(Component::Prefix(at))
        }
        _ => true,
    }
}
/// Whether the folder is in a worktree that was made beside the repository of the project.
/// The folder has to say so itself: what the project says can have come with a download.
fn sibling(project: &Path, folder: &Path) -> bool {
    let (Some(ours), Some(theirs)) = (Repo::of(project), Repo::of(folder)) else {
        return false;
    };
    // Whoever has opened a part of a repository has not opened all of it.
    let beside = theirs.own != theirs.common && !project.starts_with(&theirs.top);
    beside && theirs.common == ours.common && ours.listed() && theirs.listed()
}
struct Repo {
    /// The folder of Git for this worktree, and the one that all of them share.
    own: PathBuf,
    common: PathBuf,
    top: PathBuf,
}
impl Repo {
    /// Whether the repository knows this folder. Any folder can say that it belongs to one.
    fn listed(&self) -> bool {
        let git = self.top.join(".git");
        if self.own == self.common {
            let here = git.symlink_metadata().is_ok_and(|it| it.is_dir());
            return here && git.canonicalize().is_ok_and(|git| git == self.common);
        }
        let known = || {
            let told = std::fs::read_to_string(self.own.join("gitdir")).ok()?;
            let told = self.own.join(told.trim_end()).canonicalize().ok()?;
            Some(told == git.canonicalize().ok()?)
        };
        self.own.starts_with(self.common.join("worktrees")) && known() == Some(true)
    }
    fn of(dir: &Path) -> Option<Self> {
        let one = |what: &str| {
            let out = git::command(dir)
                .args(["rev-parse", "--path-format=absolute", what])
                .output();
            let out = out.ok().filter(|out| out.status.success())?;
            let path = String::from_utf8(out.stdout).ok()?;
            let path = path.strip_suffix('\n')?;
            Path::new(path).canonicalize().ok()
        };
        Some(Self {
            own: one("--git-dir")?,
            common: one("--git-common-dir")?,
            top: one("--show-toplevel")?,
        })
    }
}
