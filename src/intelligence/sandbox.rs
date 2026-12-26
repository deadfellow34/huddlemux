//! Sandboxes are linked Git worktrees. Preview and apply the very same base-to-disk
//! diff, including new files, without changing either user's index.
use super::run_git;
use crate::{cache::hash, git, json::quote, system, time};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

#[derive(Clone, Debug)]
pub struct SandboxInfo {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub changed_files: usize,
}

const ROOT: &str = ".huddlemux-sandbox";
const BASE_FILE: &str = "huddlemux-base";

fn name(raw: &str) -> Result<&str, String> {
    let name = raw.trim();
    if name.is_empty()
        || name.len() > 40
        || name.starts_with('-')
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("Sandbox adı harf, rakam, - ve _ içerebilir (en çok 40 karakter).".into());
    }
    Ok(name)
}

fn git_path(dir: &Path, args: &[&str]) -> Result<PathBuf, String> {
    let out = run_git(dir, args)?;
    let path = PathBuf::from(out.trim_end_matches(['\r', '\n']));
    if !path.is_absolute() {
        return Err("Git klasörü bulunamadı.".into());
    }
    Ok(path)
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize().map_err(|e| e.to_string())
}

fn root(dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    let top = git_path(dir, &["rev-parse", "--show-toplevel"])?;
    if canonical(&top)? != canonical(dir)? {
        return Err("Sandbox için projenin Git kökünü aç.".into());
    }
    let common = git_path(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    Ok((top, common))
}

fn directory(path: &Path) -> Result<(), String> {
    if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(format!(
            "Geçerli bir Sandbox klasörü bulunamadı. {}",
            path.display()
        ));
    }
    Ok(())
}

fn exclude(common: &Path) -> Result<(), io::Error> {
    let folder = common.join("info");
    fs::create_dir_all(&folder)?;
    let file = folder.join("exclude");
    let previous = match fs::symlink_metadata(&file) {
        Ok(meta) if meta.is_file() => fs::read(&file)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        _ => return Err(io::Error::other("Git exclude dosyası doğrulanamadı.")),
    };
    if !previous
        .split(|b| *b == b'\n')
        .any(|s| s.trim_ascii() == b".huddlemux-sandbox/")
    {
        fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(file)?
            .write_all(b"\n.huddlemux-sandbox/\n")?;
    }
    Ok(())
}

pub fn sandbox_create(dir: &Path, raw: &str) -> Result<SandboxInfo, String> {
    let name = if raw.trim().is_empty() {
        format!("deney-{}", time::now() % 100_000)
    } else {
        name(raw)?.to_owned()
    };
    let (top, common) = root(dir)?;
    let base = run_git(&top, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let folder = top.join(ROOT);
    if let Err(e) = fs::create_dir(&folder)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e.to_string());
    }
    directory(&folder)?;
    let path = folder.join(&name);
    if path.symlink_metadata().is_ok() {
        return Err(format!("“{name}” sandbox’ı zaten var."));
    }
    exclude(&common).map_err(|e| format!("Git’in yerel dışlama listesi güncellenemedi. {e}"))?;
    let branch = format!("sandbox/{name}");
    let path_str = path.to_str().ok_or("Geçersiz proje yolu.")?;
    run_git(
        &top,
        &["worktree", "add", "-b", &branch, path_str, base.trim()],
    )?;
    let meta = git_path(&path, &["rev-parse", "--absolute-git-dir"])?;
    system::atomic(&meta.join(BASE_FILE), base.as_bytes())
        .map_err(|e| format!("Sandbox oluşturuldu ancak başlangıç kaydı yazılamadı. {e}"))?;
    Ok(SandboxInfo {
        name,
        path: path_str.to_owned(),
        branch,
        changed_files: 0,
    })
}

struct Sandbox {
    path: PathBuf,
    common: PathBuf,
    branch: String,
    base: String,
}

impl Sandbox {
    fn open(dir: &Path, raw: &str) -> Result<Self, String> {
        let name = name(raw)?;
        let (top, common) = root(dir)?;
        let folder = top.join(ROOT);
        directory(&folder)?;
        let path = folder.join(name);
        directory(&path)?;
        let (_, linked) = root(&path)?;
        let meta = git_path(&path, &["rev-parse", "--absolute-git-dir"])?;
        let branch = format!("sandbox/{name}");
        if canonical(&common)? != canonical(&linked)?
            || !canonical(&meta)?.starts_with(canonical(&common)?.join("worktrees"))
            || run_git(&path, &["symbolic-ref", "HEAD"])?.trim() != format!("refs/heads/{branch}")
        {
            return Err("Sandbox’ın deposu veya dalı değişti. Çalışma ağacını kontrol et.".into());
        }
        let base = match fs::read_to_string(meta.join(BASE_FILE)) {
            Ok(base) => base,
            // Older worktrees predate the marker. Use the common ancestor, never HEAD..HEAD.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                run_git(&top, &["merge-base", "HEAD", &branch])?
            }
            Err(e) => return Err(e.to_string()),
        };
        let base = base.trim().to_owned();
        if !matches!(base.len(), 40 | 64) || !base.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Sandbox başlangıcı doğrulanamadı.".into());
        }
        Ok(Self {
            path,
            common,
            branch,
            base,
        })
    }

    fn count(&self, base: &str, end: Option<&str>) -> Result<usize, String> {
        let mut args = vec![
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--name-only",
            "-z",
            base,
        ];
        args.extend(end);
        args.push("--");
        Ok(run_git(&self.path, &args)?.matches('\0').count())
    }

    fn new_files(&self) -> Result<usize, String> {
        Ok(run_git(
            &self.path,
            &["ls-files", "-z", "--others", "--exclude-standard"],
        )?
        .matches('\0')
        .count())
    }

    fn review(&self) -> Result<Review, String> {
        if !run_git(&self.path, &["ls-files", "--unmerged", "-z"])?.is_empty() {
            return Err("Önce Sandbox içindeki Git çakışmalarını çöz.".into());
        }
        let head = run_git(&self.path, &["rev-parse", "HEAD"])?;
        let scratch = Scratch::new().map_err(|e| e.to_string())?;
        let new = self.new_files()?;
        // A private index includes files Git has not seen. Keep even the empty
        // blob used by add -N outside the project for read-only SSH previews.
        let command = || -> Result<Command, String> {
            let mut cmd = git::command(&self.path);
            if new > 0 {
                let objects =
                    env::join_paths([self.common.join("objects")]).map_err(|e| e.to_string())?;
                cmd.env("GIT_INDEX_FILE", scratch.0.join("index"))
                    .env("GIT_OBJECT_DIRECTORY", &scratch.0)
                    .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects)
                    .args(["-c", "core.splitIndex=false"]);
            }
            Ok(cmd)
        };
        if new > 0 {
            let index = git_path(
                &self.path,
                &["rev-parse", "--path-format=absolute", "--git-path", "index"],
            )?;
            fs::copy(index, scratch.0.join("index")).map_err(|e| e.to_string())?;
            check(command()?.args(["add", "-N", "--", "."]))?;
        }
        let patch = scratch.0.join("changes.patch");
        check(
            command()?
                .args([
                    "diff",
                    "--binary",
                    "--full-index",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--src-prefix=a/",
                    "--dst-prefix=b/",
                    "--output",
                ])
                .arg(&patch)
                .args([&self.base, "--"]),
        )?;
        if fs::metadata(&patch).map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
            return Err("Sandbox farkı 32 MiB’tan büyük. Dosyaları Git ile incele.".into());
        }
        let bytes = fs::read(&patch).map_err(|e| e.to_string())?;
        let revision = format!("{:016x}", hash((&self.path, &self.base, &head, &bytes)));
        let committed = self.count(&self.base, Some("HEAD"))?;
        let pending = self.count("HEAD", None)?;
        Ok(Review {
            _scratch: scratch,
            patch,
            bytes,
            revision,
            committed,
            pending,
            new,
        })
    }
}

fn check(cmd: &mut Command) -> Result<(), String> {
    let result = cmd.output().map_err(|e| e.to_string())?;
    if !result.status.success() {
        let err = String::from_utf8_lossy(&result.stderr);
        return Err(format!("Git işlemi başarısız. {}", err.trim()));
    }
    Ok(())
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> io::Result<Self> {
        let path = env::temp_dir().join(format!(
            "hmx-sandbox-{}-{:x}",
            std::process::id(),
            hash(SystemTime::now())
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Review {
    _scratch: Scratch,
    patch: PathBuf,
    bytes: Vec<u8>,
    revision: String,
    committed: usize,
    pending: usize,
    new: usize,
}

impl Review {
    fn text(&self) -> String {
        if self.bytes.is_empty() {
            return "(Henüz değişiklik yok)".into();
        }
        let mut body = String::from_utf8_lossy(&self.bytes)
            .chars()
            .take(12_000)
            .collect::<String>();
        if body.len() < self.bytes.len() {
            body.push_str("\n… Önizleme kısaltıldı. Uygulamada tüm fark kullanılır.");
        }
        body
    }
    fn verify(&self, revision: Option<&str>) -> Result<(), String> {
        if revision.is_some_and(|old| old != self.revision) {
            return Err("Sandbox değişti. Farkı yeniden incele.".into());
        }
        Ok(())
    }
}

pub(super) fn list(dir: &Path) -> Result<Vec<SandboxInfo>, String> {
    let folder = dir.join(ROOT);
    if !folder.try_exists().map_err(|e| e.to_string())? {
        return Ok(Vec::new());
    }
    directory(&folder)?;
    let mut list = Vec::new();
    for entry in fs::read_dir(folder).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        // A directory may belong to another tool or a user may have switched
        // the branch in one worktree. Keep the remaining experiments visible.
        let Ok(sb) = Sandbox::open(dir, &name) else {
            continue;
        };
        list.push(SandboxInfo {
            name,
            path: sb.path.to_string_lossy().into_owned(),
            branch: sb.branch.clone(),
            changed_files: sb.count(&sb.base, None)? + sb.new_files()?,
        });
    }
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list)
}

pub fn sandbox_list(dir: &Path) -> Vec<SandboxInfo> {
    list(dir).unwrap_or_default()
}

pub fn sandbox_diff(dir: &Path, raw: &str) -> Result<String, String> {
    Ok(Sandbox::open(dir, raw)?.review()?.text())
}

pub(super) fn preview(dir: &Path, raw: &str) -> Result<String, String> {
    let review = Sandbox::open(dir, raw)?.review()?;
    Ok(format!(
        r#"{{"diff":{},"revision":{},"committed":{},"pending":{},"new":{},"changed":{}}}"#,
        quote(&review.text()),
        quote(&review.revision),
        review.committed,
        review.pending,
        review.new,
        !review.bytes.is_empty()
    ))
}

pub fn sandbox_apply(dir: &Path, raw: &str) -> Result<String, String> {
    apply(dir, raw, None)
}
pub(super) fn apply(dir: &Path, raw: &str, revision: Option<&str>) -> Result<String, String> {
    let sb = Sandbox::open(dir, raw)?;
    let review = sb.review()?;
    review.verify(revision)?;
    if review.bytes.is_empty() {
        return Err("Sandbox’ta ana projeye uygulanacak değişiklik yok.".into());
    }
    // Never leave conflicts in the user's index. Overlapping edits must be
    // resolved explicitly before a new preview.
    let apply = || {
        let mut cmd = git::command(dir);
        cmd.args(["apply", "--binary", "--whitespace=nowarn"]);
        cmd
    };
    check(apply().arg("--check").arg(&review.patch))?;
    check(apply().arg(&review.patch))?;
    Ok(format!("“{raw}” değişiklikleri ana projeye uygulandı."))
}

pub fn sandbox_remove(dir: &Path, raw: &str) -> Result<String, String> {
    remove(dir, raw, None)
}
pub(super) fn remove(dir: &Path, raw: &str, revision: Option<&str>) -> Result<String, String> {
    let sb = Sandbox::open(dir, raw)?;
    if !run_git(
        &sb.path,
        &[
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=normal",
            "--ignored=matching",
        ],
    )?
    .is_empty()
    {
        return Err(
            "Sandbox’ta commit edilmemiş veya yoksayılan dosyalar var. Önce kaydet veya taşı."
                .into(),
        );
    }
    if revision.is_some() {
        sb.review()?.verify(revision)?;
    }
    check(
        git::command(dir)
            .args(["worktree", "remove", "--"])
            .arg(&sb.path),
    )?;
    Ok(format!(
        "Çalışma ağacı kaldırıldı. Kurtarma dalı korundu: {}",
        sb.branch
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::fixture::Repo;

    fn setup() -> (Repo, PathBuf) {
        let repo = Repo::new();
        let sandbox = sandbox_create(&repo.dir, "deney").unwrap();
        (repo, PathBuf::from(sandbox.path))
    }

    #[test]
    fn apply_includes_working_tree_new_files_and_commits_but_preserves_staging() {
        let (repo, sb) = setup();
        fs::write(sb.join("a.txt"), "committed\n").unwrap();
        run_git(&sb, &["commit", "-qam", "sandbox"]).unwrap();
        fs::write(sb.join("a.txt"), "pending\n").unwrap();
        fs::write(sb.join("staged"), "stage").unwrap();
        run_git(&sb, &["add", "staged"]).unwrap();
        fs::write(sb.join("büyük yeni.txt"), "yes\n").unwrap();
        fs::write(sb.join("b.bin"), [0, 0, 1, 255]).unwrap();
        fs::write(sb.join("empty"), []).unwrap();
        repo.write("other", "staged");
        repo.git(&["add", "other"]);
        repo.git(&["commit", "-qm", "other"]);
        repo.write("other", "yet another");
        repo.git(&["add", "other"]);
        let index = run_git(&sb, &["ls-files", "--stage"]).unwrap();
        let main_index = repo.git(&["ls-files", "--stage"]);
        assert_eq!(list(&repo.dir).unwrap()[0].changed_files, 5);
        let review = Sandbox::open(&repo.dir, "deney").unwrap().review().unwrap();
        assert_eq!((review.committed, review.pending, review.new), (1, 2, 3));
        assert!(review.text().contains("+pending"));
        assert!(review.text().contains("+yes"));
        apply(&repo.dir, "deney", Some(&review.revision)).unwrap();
        assert_eq!(repo.read("a.txt"), "pending\n");
        assert_eq!(repo.read("büyük yeni.txt"), "yes\n");
        assert_eq!(repo.read("empty"), "");
        assert_eq!(fs::read(repo.path("b.bin")).unwrap(), [0, 0, 1, 255]);
        assert_eq!(repo.read("staged"), "stage");
        assert_eq!(index, run_git(&sb, &["ls-files", "--stage"]).unwrap());
        assert_eq!(main_index, repo.git(&["ls-files", "--stage"]));
    }

    #[test]
    fn conflicting_main_change_and_stale_preview_leave_files_untouched() {
        let (repo, sb) = setup();
        let before = Sandbox::open(&repo.dir, "deney").unwrap().review().unwrap();
        fs::write(sb.join("a.txt"), "other\n").unwrap();
        fs::write(sb.join("new.txt"), "new").unwrap();
        assert!(apply(&repo.dir, "deney", Some(&before.revision)).is_err());
        assert_eq!(repo.read("a.txt"), "bir\niki\nüç\n");
        repo.write("a.txt", "mine\n");
        assert!(sandbox_apply(&repo.dir, "deney").is_err());
        assert_eq!(repo.read("a.txt"), "mine\n");
        assert!(!repo.path("new.txt").exists());
        assert!(repo.git(&["ls-files", "-u"]).is_empty());
    }

    #[test]
    fn dirty_or_ignored_files_block_removal_and_clean_commits_are_recoverable() {
        let (repo, sb) = setup();
        fs::write(sb.join("new.txt"), "new").unwrap();
        assert!(sandbox_remove(&repo.dir, "deney").is_err());
        assert!(sb.join("new.txt").is_file());
        fs::write(sb.join(".gitignore"), "private\n").unwrap();
        run_git(&sb, &["add", "-A"]).unwrap();
        run_git(&sb, &["commit", "-qm", "snapshot"]).unwrap();
        fs::write(sb.join("private"), "private").unwrap();
        assert!(sandbox_remove(&repo.dir, "deney").is_err());
        fs::remove_file(sb.join("private")).unwrap();
        assert_eq!(list(&repo.dir).unwrap()[0].changed_files, 2);
        assert!(sandbox_diff(&repo.dir, "deney").unwrap().contains("+new"));
        sandbox_apply(&repo.dir, "deney").unwrap();
        assert_eq!(repo.read("new.txt"), "new");
        sandbox_remove(&repo.dir, "deney").unwrap();
        assert!(!sb.exists());
        assert_eq!(repo.git(&["show", "sandbox/deney:new.txt"]), "new");
    }

    #[test]
    fn ordinary_folders_and_switched_worktrees_are_never_removed() {
        let (repo, sb) = setup();
        repo.write(".huddlemux-sandbox/other/keep", "keep");
        let visible = list(&repo.dir).unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].name, "deney");
        assert!(sandbox_remove(&repo.dir, "other").is_err());
        assert_eq!(repo.read(".huddlemux-sandbox/other/keep"), "keep");
        assert!(sandbox_remove(&repo.dir, "../deney").is_err());
        run_git(&sb, &["checkout", "-q", "-b", "switched"]).unwrap();
        assert!(sandbox_remove(&repo.dir, "deney").is_err());
        assert!(sb.is_dir());
    }
}
