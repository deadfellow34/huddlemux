//! Lightweight per-turn file checkpoints using a private temporary Git index
//! (`GIT_INDEX_FILE` + `git write-tree`) so HEAD, branches, and the user's staging area
//! are never modified. Works both locally and over SSH.
use crate::{
    cache::hash,
    json::{self, Value, quote},
    model::{clean, safe_id},
    system, time,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MAX_CHECKPOINTS: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: String,
    pub at: i64,
    pub label: String,
    /// Git tree OID captured with a private index.
    pub tree: String,
}

impl Checkpoint {
    fn store_path(base: &Path, dir: &Path) -> PathBuf {
        let canon = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        base.join("checkpoints").join(format!(
            "{:016x}.json",
            hash(canon.to_string_lossy().as_ref())
        ))
    }

    pub fn list(dir: &Path) -> Vec<Self> {
        let Ok(base) = system::own() else {
            return Vec::new();
        };
        Self::list_in(&base, dir)
    }

    pub fn list_in(base: &Path, dir: &Path) -> Vec<Self> {
        let Ok(data) = fs::read(Self::store_path(base, dir)) else {
            return Vec::new();
        };
        let Some(v) = json::parse(&data) else {
            return Vec::new();
        };
        decode_list(&v)
    }

    /// Captures a clean Git tree snapshot of the working tree without touching HEAD or `.git/index`.
    pub fn capture(dir: &Path, label: &str) -> Result<Self, String> {
        let base = system::own()?;
        Self::capture_in(&base, dir, label)
    }

    pub fn capture_in(base: &Path, dir: &Path, label: &str) -> Result<Self, String> {
        let top = git_root(dir)?;
        let cp_dir = base.join("checkpoints");
        system::private(&cp_dir).map_err(|e| e.to_string())?;
        let now = time::now();
        let id = format!("cp-{now}-{:08x}", hash((&top, label, now)) as u32);
        let tmp_index = cp_dir.join(format!("{id}.idx"));

        // Populate private index from HEAD (if any), then stage working tree files.
        let _ = git_cmd(&top, &tmp_index, &["read-tree", "HEAD"]);
        let add = git_cmd(&top, &tmp_index, &["add", "-A"]);
        let tree_res = if add.is_ok() {
            git_cmd(&top, &tmp_index, &["write-tree"])
        } else {
            add
        };
        let _ = fs::remove_file(&tmp_index);
        let tree = tree_res?.trim().to_owned();
        if tree.len() < 7 || !tree.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Geçersiz anlık görüntü ağacı.".into());
        }
        let cp = Self {
            id,
            at: now,
            label: clean(label).chars().take(120).collect(),
            tree,
        };
        let mut all = Self::list_in(base, dir);
        all.insert(0, cp.clone());
        all.truncate(MAX_CHECKPOINTS);
        system::atomic(&Self::store_path(base, dir), encode_list(&all).as_bytes())
            .map_err(|e| e.to_string())?;
        Ok(cp)
    }

    /// Restores working tree files back to the captured checkpoint tree (without changing HEAD).
    pub fn restore(dir: &Path, id: &str) -> Result<Checkpoint, String> {
        let base = system::own()?;
        Self::restore_in(&base, dir, id)
    }

    pub fn restore_in(base: &Path, dir: &Path, id: &str) -> Result<Checkpoint, String> {
        if !safe_id(id) {
            return Err("Geçersiz anlık görüntü kimliği.".into());
        }
        let all = Self::list_in(base, dir);
        let cp = all
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| "Anlık görüntü bulunamadı.".to_owned())?;
        let top = git_root(dir)?;
        let cp_dir = base.join("checkpoints");
        system::private(&cp_dir).map_err(|e| e.to_string())?;
        let tmp_index = cp_dir.join(format!("restore-{id}.idx"));
        let res = git_cmd(&top, &tmp_index, &["read-tree", &cp.tree])
            .and_then(|_| git_cmd(&top, &tmp_index, &["checkout-index", "-a", "-f"]));
        let _ = fs::remove_file(&tmp_index);
        res?;
        Ok(cp)
    }
}

fn git_root(dir: &Path) -> Result<PathBuf, String> {
    let mut cmd = Command::new("git");
    system::background(&mut cmd)
        .current_dir(dir)
        .args(["rev-parse", "--show-toplevel"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cmd
        .output()
        .map_err(|e| format!("Git çalıştırılamadı: {e}"))?;
    if !out.status.success() {
        return Err("Anlık görüntü için klasör bir Git deposu olmalı.".into());
    }
    let root = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    Ok(PathBuf::from(root))
}

fn git_cmd(root: &Path, index: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    system::background(&mut cmd)
        .current_dir(root)
        .env("GIT_INDEX_FILE", index)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cmd
        .output()
        .map_err(|e| format!("Git çalıştırılamadı: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Git hatası: {}", clean(&err)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn encode_list(items: &[Checkpoint]) -> String {
    let rows = items
        .iter()
        .map(|c| {
            format!(
                r#"{{"id":{},"at":{},"label":{},"tree":{}}}"#,
                quote(&c.id),
                c.at,
                quote(&c.label),
                quote(&c.tree)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"items":[{rows}]}}"#)
}

pub fn decode_list(v: &Value<'_>) -> Vec<Checkpoint> {
    v["items"]
        .items()
        .iter()
        .take(MAX_CHECKPOINTS)
        .filter_map(|x| {
            let id = x["id"].text().to_owned();
            let tree = x["tree"].text().to_owned();
            (!id.is_empty() && !tree.is_empty()).then(|| Checkpoint {
                id,
                at: x["at"].number().unwrap_or(0),
                label: clean(x["label"].text()),
                tree,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_and_restores_working_tree_without_touching_head() {
        let root = std::env::temp_dir().join(format!("huddlemux-cp-{}", std::process::id()));
        let base = root.join("store");
        let repo = root.join("repo");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&repo).unwrap();

        let run = |args: &[&str]| {
            let s = Command::new("git")
                .current_dir(&repo)
                .args(args)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .status()
                .unwrap();
            assert!(s.success());
        };
        run(&["init", "-q"]);
        // Keep this LF fixture independent of Git for Windows' checkout defaults.
        run(&["config", "core.autocrlf", "false"]);
        fs::write(repo.join("a.txt"), "v1\n").unwrap();
        run(&["add", "a.txt"]);
        run(&["commit", "-q", "-m", "init"]);

        fs::write(repo.join("a.txt"), "v2\n").unwrap();
        let cp = Checkpoint::capture_in(&base, &repo, "Önceki hal").unwrap();
        assert_eq!(Checkpoint::list_in(&base, &repo).len(), 1);

        fs::write(repo.join("a.txt"), "v3 broken\n").unwrap();
        Checkpoint::restore_in(&base, &repo, &cp.id).unwrap();
        assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "v2\n");

        let _ = fs::remove_dir_all(&root);
    }
}
