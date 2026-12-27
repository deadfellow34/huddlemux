//! Compare the committed tips of sibling checkouts without switching, staging
//! or merging in any working directory. An incomplete check is never green.
use super::{Path, PathBuf, Result, Worktree};
use crate::git::{run, status};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeCheck {
    Clean,
    Conflict(Vec<String>),
    Dirty,
    Unknown(String),
}

#[derive(Debug, Clone)]
pub struct Impact {
    pub source_head: String,
    pub target: String,
    pub target_head: String,
    pub check: MergeCheck,
}

fn oid(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|c| c.is_ascii_hexdigit())
}

fn compare(root: &Path, base: &str, proposed: &str) -> Result<MergeCheck> {
    if !oid(base) || !oid(proposed) {
        return Err("Git kaydı doğrulanamadı.".into());
    }
    let answer = run::gather(
        run::local(root).args([
            "merge-tree",
            "--write-tree",
            "--name-only",
            "-z",
            "--no-messages",
            base,
            proposed,
        ]),
        vec![],
    )?;
    if answer.cut || run::complains(&answer.err) || !matches!(answer.code, Some(0 | 1)) {
        return Err(run::explain(&answer.err));
    }
    let bad = "Git kaydı doğrulanamadı.";
    let data = std::str::from_utf8(&answer.out).map_err(|_| bad)?;
    let mut fields = data.strip_suffix('\0').ok_or(bad)?.split('\0');
    if !fields.next().is_some_and(oid) {
        return Err(bad.into());
    }
    let files = fields.map(str::to_owned).collect::<Vec<_>>();
    match answer.code {
        Some(0) if files.is_empty() => Ok(MergeCheck::Clean),
        Some(1) if !files.is_empty() && files.iter().all(|f| !f.is_empty()) => {
            Ok(MergeCheck::Conflict(files))
        }
        _ => Err(bad.into()),
    }
}

fn dirty(root: &Path) -> Result<bool> {
    let answer = run::gather(
        run::local(root).args(["status", "--porcelain=v1", "--untracked-files=normal", "-z"]),
        vec![],
    )?;
    if answer.code != Some(0) || !answer.err.is_empty() {
        return Err(run::explain(&answer.err));
    }
    Ok(answer.cut || !answer.out.is_empty())
}

fn table(root: &Path) -> Result<String> {
    run::text(root, &["worktree", "list", "--porcelain", "-z"])
}

impl Worktree {
    /// Results describe only the displayed pair of commits. The worktree
    /// list is rechecked after Git finishes so a moved tip invalidates a scan.
    pub fn impact(&self) -> Result<Vec<Impact>> {
        run::bound(
            Instant::now() + Duration::from_secs(30),
            &Arc::default(),
            || {
                let listing = table(self.root())?;
                let (branch, head) = status::head(self.path())?;
                if branch.branch() != Some(self.branch())
                    || !oid(&head)
                    || self.path().is_symlink()
                    || !self
                        .path()
                        .join(".git")
                        .symlink_metadata()
                        .is_ok_and(|m| m.is_file())
                {
                    return Err("Dal veya hedef değişti. Yeniden dene.".into());
                }
                let source_dirty = dirty(self.path())?;
                let mut matched = false;
                let mut results = Vec::new();
                for block in listing.split("\0\0").filter(|s| !s.is_empty()) {
                    let field =
                        |prefix: &str| block.split('\0').find_map(|s| s.strip_prefix(prefix));
                    let dir = PathBuf::from(field("worktree ").ok_or("Git kökü doğrulanamadı.")?);
                    let target_head = field("HEAD ").unwrap_or_default();
                    let name = field("branch refs/heads/");
                    if dir == self.path() {
                        matched = name == Some(self.branch()) && target_head == head;
                        continue;
                    }
                    let check = (|| {
                        if !dir.is_absolute()
                            || dir.is_symlink()
                            || !oid(target_head)
                            || !dir.join(".git").exists()
                            || status::tip(&dir, "HEAD")?.as_deref() != Some(target_head)
                        {
                            return Err("Git kaydı doğrulanamadı.".into());
                        }
                        if source_dirty || dirty(&dir)? {
                            return Ok(MergeCheck::Dirty);
                        }
                        compare(self.root(), target_head, &head)
                    })()
                    .unwrap_or_else(MergeCheck::Unknown);
                    results.push((
                        dir.clone(),
                        Impact {
                            source_head: head.clone(),
                            target: name
                                .map(str::to_owned)
                                .unwrap_or_else(|| dir.display().to_string()),
                            target_head: target_head.to_owned(),
                            check,
                        },
                    ));
                }
                // A sibling can be edited during a long scan without moving HEAD.
                // Recheck its working files before reporting a clean merge.
                for (dir, result) in &mut results {
                    if matches!(result.check, MergeCheck::Clean | MergeCheck::Conflict(_)) {
                        match dirty(dir) {
                            Ok(true) => result.check = MergeCheck::Dirty,
                            Err(e) => result.check = MergeCheck::Unknown(e),
                            Ok(false) => {}
                        }
                    }
                }
                if !matched || table(self.root())? != listing || source_dirty != dirty(self.path())?
                {
                    return Err("Dal veya hedef değişti. Yeniden dene.".into());
                }
                Ok(results.into_iter().map(|(_, result)| result).collect())
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::fixture::Repo;
    use std::{fs, sync::atomic::AtomicBool};

    #[test]
    fn compare_commits_does_not_touch_worktrees_or_copy_local_files() {
        let r = Repo::new();
        r.write(".gitignore", ".env\n.worktreeinclude\n");
        r.commit("ignore");
        r.write(".worktreeinclude", ".env\n");
        r.write(".env", "sensitive");
        let make = |name: &str| {
            let tree = Worktree::isolated(&r.dir, name).unwrap();
            tree.create_isolated(&r.dir, &AtomicBool::new(false))
                .unwrap();
            assert!(!tree.path().join(".env").exists());
            tree
        };
        let a = make("a");
        let b = make("b");
        let prev = r.head();
        let commit = |w: &Worktree, line: &str| {
            fs::write(w.path().join("a.txt"), line).unwrap();
            r.git(&["-C", w.path().to_str().unwrap(), "commit", "-qam", "change"]);
        };
        commit(&a, "left\n");
        commit(&b, "right\n");
        let result = a.impact().unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(
            result.iter().find(|x| x.target == "main").unwrap().check,
            MergeCheck::Clean
        );
        assert_eq!(
            result.iter().find(|x| x.target == "b").unwrap().check,
            MergeCheck::Conflict(vec!["a.txt".into()])
        );
        fs::write(b.path().join("new"), "not committed").unwrap();
        assert_eq!(
            a.impact()
                .unwrap()
                .iter()
                .find(|x| x.target == "b")
                .unwrap()
                .check,
            MergeCheck::Dirty
        );
        assert!(compare(&r.dir, &prev, &"a".repeat(40)).is_err());
        assert_eq!(
            fs::read_to_string(a.path().join("a.txt")).unwrap(),
            "left\n"
        );
        assert_eq!(r.head(), prev);
        assert_eq!(r.read(".env"), "sensitive");
    }
}
