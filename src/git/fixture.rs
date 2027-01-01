//! Real repositories for the tests, in their own temporary folders and cut off from the
//! settings of the machine.
use super::{Path, PathBuf, bare};
use std::{
    env, fs,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const NOTHING: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
/// MinGit's shell can lose the Unicode working directory before it calls
/// Git's native submodule helper. Set up the same fixture directly there.
pub(crate) const ADD_MODULE: [&str; 3] = if cfg!(windows) {
    ["submodule--helper", "add", "--quiet"]
} else {
    ["submodule", "--quiet", "add"]
};

/// A name with a space, Turkish letters, a quote and a leading dash. Windows forbids `"`.
pub(super) const ODD: &str = if cfg!(windows) {
    "-tır'nak ışığı.txt"
} else {
    "-tır\"nak' ışığı.txt"
};

pub(super) fn isolate(git: &mut Command) {
    git.env("GIT_CONFIG_GLOBAL", NOTHING)
        .env("GIT_CONFIG_SYSTEM", NOTHING)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        // Git would read ignore rules and attributes of the user from here.
        .env("XDG_CONFIG_HOME", env::temp_dir().join("ortak-git-yok"));
    for name in [
        "EMAIL",
        "GIT_ASKPASS",
        "GIT_AUTHOR_DATE",
        "GIT_AUTHOR_EMAIL",
        "GIT_AUTHOR_NAME",
        "GIT_COMMITTER_DATE",
        "GIT_COMMITTER_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GIT_TRACE2_EVENT",
        "SSH_ASKPASS",
    ] {
        git.env_remove(name);
    }
}

pub(crate) struct Repo {
    base: PathBuf,
    pub dir: PathBuf,
}

/// A Windows Git child can keep its working directory open briefly after
/// its parent has returned. Retry only sharing violations on our own fixtures.
pub(crate) fn remove_project(dir: &Path) -> std::io::Result<()> {
    for delay in [10, 25, 50, 100, 200, 400] {
        match fs::remove_dir_all(dir) {
            Err(e) if cfg!(windows) && e.raw_os_error() == Some(32) => {
                if !dir.try_exists()? || fs::remove_dir(dir).is_ok() {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
    fs::remove_dir_all(dir)
}
impl Drop for Repo {
    fn drop(&mut self) {
        let _ = remove_project(&self.base);
    }
}
impl Repo {
    /// No commit yet. The folder name needs quoting as well.
    pub fn empty() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // Expand symlinks and Windows short names, keeping the form that Git uses.
        let temp = env::temp_dir().canonicalize().unwrap();
        #[cfg(windows)]
        let temp = PathBuf::from(crate::editors::plain(temp.to_str().unwrap()));
        // MinGit with BusyBox misquotes ASCII apostrophes when spawning
        // git-receive-pack for a local remote. ODD still covers those in files.
        let owner = if cfg!(windows) {
            "ortak’ın"
        } else {
            "ortak'ın"
        };
        let base = temp.join(format!(
            "{owner} git ışığı-{}-{}-{:x}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            crate::cache::hash(std::time::SystemTime::now())
        ));
        let repo = Self {
            dir: base.join("depo"),
            base,
        };
        fs::create_dir_all(&repo.dir).unwrap();
        repo.git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
        repo.settings();
        repo
    }
    /// One commit with `a.txt` and `alt/b.txt`, three lines each.
    pub fn new() -> Self {
        let repo = Self::empty();
        repo.write("a.txt", "bir\niki\nüç\n");
        repo.write("alt/b.txt", "bir\niki\nüç\n");
        repo.commit("ilk");
        repo
    }
    fn settings(&self) {
        for (key, value) in [
            ("user.name", "Deneme"),
            ("user.email", "deneme@example.invalid"),
            ("commit.gpgSign", "false"),
            ("core.autocrlf", "false"),
            ("gc.auto", "0"),
        ] {
            self.git(&["config", key, value]);
        }
    }
    pub fn try_git(&self, args: &[&str]) -> std::result::Result<String, String> {
        let out = bare(&self.dir).args(args).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
        if out.status.success() {
            Ok(text(&out.stdout))
        } else {
            Err(text(&out.stderr))
        }
    }
    pub fn git(&self, args: &[&str]) -> String {
        self.try_git(args)
            .unwrap_or_else(|e| panic!("git {args:?}\n{e}"))
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    pub fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }
    pub fn remove(&self, name: &str) {
        fs::remove_file(self.path(name)).unwrap();
    }
    /// Commits everything there is and returns the id.
    pub fn commit(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
        self.head()
    }
    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }
    pub fn hook(&self, name: &str, script: &str) {
        let path = self.path(".git/hooks").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    /// A folder next to the repository, for things that must not show up in it.
    pub fn beside(&self, name: &str) -> PathBuf {
        self.base.join(name)
    }
    /// An empty bare repository next to this one, added as `origin`.
    pub fn origin(&self) -> PathBuf {
        let bare = self.beside("uzak depo.git");
        let path = bare.to_str().unwrap();
        self.git(&[
            "-c",
            "init.defaultBranch=main",
            "init",
            "-q",
            "--bare",
            "--template=",
            path,
        ]);
        self.git(&["remote", "add", "origin", path]);
        bare
    }
    /// A second clone of `origin`, for commits that arrive from someone else. It lives inside
    /// the folder of this repository and goes away together with it.
    pub fn colleague(&self) -> Self {
        let base = self.beside("arkadaş");
        let origin = self.beside("uzak depo.git");
        let dir = base.join("kopya");
        fs::create_dir_all(&base).unwrap();
        self.git(&[
            "clone",
            "-q",
            "--template=",
            origin.to_str().unwrap(),
            dir.to_str().unwrap(),
        ]);
        let repo = Self { base, dir };
        repo.settings();
        repo
    }
    /// Everything that a refused or cancelled change must leave exactly as it was.
    pub fn state(&self) -> (Vec<u8>, String) {
        let git = |args: &[&str]| self.try_git(args).unwrap_or_else(|e| e);
        let index = fs::read(self.path(".git/index")).unwrap_or_default();
        let text = [
            git(&["symbolic-ref", "-q", "HEAD"]),
            git(&["for-each-ref"]),
            git(&["reflog", "show", "--no-decorate", "HEAD"]),
            git(&["config", "--local", "--list"]),
            git(&["--no-optional-locks", "status", "--porcelain=v2", "-uall"]),
        ];
        (index, text.join("\n--\n"))
    }
}

/// Where a test may look for a folder that is not a repository.
pub(super) fn plain(repo: &Repo) -> PathBuf {
    let dir = repo.beside("düz klasör");
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Paths compare as text in the lists, so the separators of Windows do not matter.
pub(super) fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize().unwrap() == b.canonicalize().unwrap()
}
