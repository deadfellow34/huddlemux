//! A copy that the user names, for an explicitly approved /worktree request.
use super::{Path, PathBuf, Result, branch::fresh, copy, read, run::Place};
use crate::model::clean;
use std::sync::atomic::AtomicBool;

mod impact;
pub use impact::{Impact, MergeCheck};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    root: PathBuf,
    destination: PathBuf,
    head: String,
    /// The branch it begins at. None: the project itself is on no branch.
    branch: Option<String>,
    subject: String,
    name: String,
    /// Local files that come along, because the project names them.
    along: Vec<String>,
}
/// The long form that Windows gives for a real path is not for Git and not for
/// people.
fn usual(path: PathBuf) -> PathBuf {
    let Some(rest) = path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) else {
        return path;
    };
    match rest.strip_prefix(r"UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None => PathBuf::from(rest),
    }
}
impl Worktree {
    /// The new folder.
    pub fn path(&self) -> &Path {
        &self.destination
    }
    /// The repository it comes from, and the commit it begins with.
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn head(&self) -> &str {
        &self.head
    }
    /// The new branch.
    pub fn branch(&self) -> &str {
        &self.name
    }
    /// Files that Git ignores and that come along all the same.
    pub fn along(&self) -> &[String] {
        &self.along
    }
    /// Where it begins, for people: the branch and the first line of its last commit.
    pub fn start(&self) -> String {
        let id: String = self.head.chars().take(10).collect();
        let at = self.branch.as_ref().unwrap_or(&id);
        match self.subject.as_str() {
            "" => at.clone(),
            subject => format!("{at}, “{subject}”"),
        }
    }
    pub fn prepare(dir: &Path, name: &str) -> Result<Self> {
        Self::plan(dir, name, true)
    }
    /// A writer gets only tracked files at the pinned commit. Neither reading
    /// nor creating this checkout consults the project's local include list.
    pub fn isolated(dir: &Path, name: &str) -> Result<Self> {
        let tree = Self::plan(dir, name, false)?;
        if tree.root.canonicalize().ok() != Some(dir.canonicalize().map_err(|e| e.to_string())?) {
            return Err("Git deposunun kök klasörünü aç.".into());
        }
        Ok(tree)
    }
    pub fn create_isolated(&self, dir: &Path, cancel: &AtomicBool) -> Result<()> {
        if Self::isolated(dir, &self.name)? != *self {
            return Err("Dal veya hedef değişti. Yeniden dene.".into());
        }
        copy::add(
            &self.root,
            &self.destination,
            &self.name,
            &self.head,
            cancel,
        )
    }
    /// A setup command could have replaced the checkout, or switched branches.
    pub fn attached(&self) -> Result<bool> {
        let common = |p: &Path| {
            let path = super::run::text(p, &["rev-parse", "--git-common-dir"])?;
            p.join(path).canonicalize().map_err(|e| e.to_string())
        };
        Ok(!self.path().is_symlink()
            && self
                .path()
                .join(".git")
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
            && common(self.path())? == common(self.root())?
            && super::status::head(self.path())?.0.branch() == Some(self.branch()))
    }
    fn plan(dir: &Path, name: &str, include_local: bool) -> Result<Self> {
        if name.is_empty()
            || name.len() > 64
            || name.starts_with(['.', '-'])
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err("Ad yalnızca harf, rakam, - ve _ içerebilir.".into());
        }
        let root = PathBuf::from(
            read(dir, &["rev-parse", "--show-toplevel"])?.trim_end_matches(['\r', '\n']),
        );
        if !root.is_absolute() {
            return Err("Git kökü göreli.".into());
        }
        let root = root.canonicalize().map_err(|_| "Git kökü doğrulanamadı.")?;
        if !dir.canonicalize().is_ok_and(|d| d.starts_with(&root)) {
            return Err("Proje kökü doğrulanamadı.".into());
        }
        let root = usual(root);
        let head = read(&root, &["rev-parse", "--verify", "HEAD^{commit}"])?
            .trim()
            .to_owned();
        if !matches!(head.len(), 40 | 64) || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Git kaydı doğrulanamadı.".into());
        }
        let branch = super::status::head(&root)?.0.branch().map(Into::into);
        let last = super::log::log(&root, 0, 1)?.pop();
        let subject = last.map(|entry| entry.subject).unwrap_or_default();
        let destination = copy::beside(&root, name)?;
        if destination.symlink_metadata().is_ok() {
            return Err("Bu adda bir klasör var. Başka bir ad seç.".into());
        }
        fresh(&Place::find(&root)?, name)?;
        read(&root, &["worktree", "list", "--porcelain"])?;
        let along = include_local
            .then(|| copy::local(&root))
            .transpose()?
            .filter(|local| local.listed);
        Ok(Self {
            along: along.map(|local| local.files).unwrap_or_default(),
            root,
            destination,
            head,
            branch,
            subject,
            name: name.into(),
        })
    }
    pub fn detail(&self) -> String {
        let along = match &*self.along {
            [] => String::new(),
            all => format!(
                "\nBirlikte gelen yerel dosyalar · {}",
                clean(&all.join(", "))
            ),
        };
        format!(
            "Yeni Git çalışma ağacı · {}\nYeni dal · {}\nKaynak · {}\nBaşlangıç · {}\nHEAD · {}{along}\nCommit edilmemiş değişiklikler ve öteki izlenmeyen dosyalar taşınmaz. Ana klasördeki dosyalar korunur. Git proje filtrelerini çalıştırabilir.",
            self.destination.display(),
            self.name,
            self.root.display(),
            self.start(),
            self.head
        )
    }
    pub fn apply(self, dir: &Path) -> Result<String> {
        if Self::prepare(dir, &self.name)? != self {
            return Err("Dal veya hedef değişti. Yeniden dene.".into());
        }
        let on = &AtomicBool::new(false);
        copy::add(&self.root, &self.destination, &self.name, &self.head, on)?;
        let along = copy::bring(&self.root, &self.destination, &[]);
        let trouble = match &*along.trouble {
            "" => String::new(),
            why => format!("\n{why}"),
        };
        Ok(format!(
            "Çalışma ağacı hazır: {}{trouble}\nYeni bir sohbet için bu klasörü seç.",
            self.destination.display()
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_long_path_of_windows_is_written_as_people_do() {
        let usual = |path: &str| usual(path.into()).to_str().unwrap().to_owned();
        assert_eq!(usual(r"\\?\C:\iş\proje"), r"C:\iş\proje");
        assert_eq!(usual(r"\\?\UNC\ev\ortak"), r"\\ev\ortak");
        assert_eq!(usual("/srv/proje"), "/srv/proje");
    }
    #[test]
    fn requires_a_fresh_sibling_and_rechecks_head() {
        use std::{fs, process::Command};
        let tmp = std::env::temp_dir().join(format!("ortak-tree-{}", std::process::id()));
        let repo = tmp.join("src");
        fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .current_dir(&repo)
                    .args([
                        "-c",
                        "user.name=T",
                        "-c",
                        "user.email=t@example.invalid",
                        "-c",
                        "commit.gpgSign=false",
                        "-c",
                        "core.hooksPath=/dev/null"
                    ])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            )
        };
        git(&["init", "-q"]);
        git(&["commit", "--allow-empty", "-qm", "one"]);
        assert!(Worktree::prepare(&repo, "../foo").is_err());
        let old = Worktree::prepare(&repo, "yeni").unwrap();
        assert!(old.start().ends_with(", “one”"), "{}", old.start());
        git(&["checkout", "-q", "--detach"]);
        let none = Worktree::prepare(&repo, "yeni").unwrap().start();
        assert_eq!(none, format!("{}, “one”", &old.head()[..10]));
        git(&["checkout", "-q", "-"]);
        git(&["commit", "--allow-empty", "-qm", "two"]);
        assert!(old.apply(&repo).is_err());
        fs::write(repo.join("draft"), "koru").unwrap();
        Worktree::prepare(&repo, "yeni")
            .unwrap()
            .apply(&repo)
            .unwrap();
        assert!(tmp.join("src-yeni/.git").is_file());
        assert!(Worktree::prepare(&repo, "yeni").is_err());
        let on = read(&tmp.join("src-yeni"), &["symbolic-ref", "--short", "HEAD"]);
        assert_eq!(on.unwrap().trim(), "yeni");
        // A branch of that name is somebody's work.
        git(&["branch", "eski"]);
        let why = Worktree::prepare(&repo, "eski").unwrap_err();
        assert!(why.contains("eski adında bir dal"), "{why}");
        assert_eq!(fs::read_to_string(repo.join("draft")).unwrap(), "koru");
        fs::remove_dir_all(tmp).unwrap();
    }
}
