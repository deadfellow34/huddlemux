//! Project files for "@" mentions in the message field: what there is, what
//! the typed letters find, and the text that goes into the message.
//!
//! Folders are useful targets too ("@src/git/ için test yaz"). Every folder on
//! the way to a listed file is offered with a slash at its end. That slash is
//! what tells the two apart, nothing has to be looked up on disk.
use std::path::Path;

pub mod pack;
mod scan;
mod search;
pub use search::{Match, search};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Files {
    /// Relative to the listed folder, with forward slashes, in byte order.
    /// Folders end with a slash and come before what they hold.
    pub paths: Vec<String>,
    /// Entries were left out to stay within the limits.
    pub truncated: bool,
}

/// In a Git repository the tracked files and the untracked ones it does not
/// ignore, as far as they are on disk. Submodules and repositories inside this
/// one are listed as folders. Elsewhere everything but dependencies, caches and
/// build output.
///
/// A large or slow project gives a shorter list, never an error. This can take
/// about two seconds, so it does not belong on the UI thread.
pub fn list(dir: &Path) -> Result<Files, String> {
    scan::Scan::new(dir).run()
}

/// Puts the names in order and adds the folders they are in.
fn tidy(mut names: Vec<String>, truncated: bool, limit: usize) -> Files {
    // A file with a merge conflict is in the index up to three times.
    names.sort_unstable();
    names.dedup();
    let mut paths: Vec<String> = Vec::with_capacity(names.len() + names.len() / 4);
    for name in names {
        // Sorted names keep a folder together, so it is new if the path before
        // this one is not in it.
        let last = paths.last().map_or("", String::as_str);
        let same = last.bytes().zip(name.bytes()).take_while(|(a, b)| a == b);
        let same = same.count();
        let folders: Vec<String> = (name.match_indices('/'))
            .map(|(i, _)| i + 1)
            .filter(|end| *end > same && *end < name.len())
            .map(|end| name[..end].to_owned())
            .collect();
        paths.extend(folders);
        paths.push(name);
    }
    let truncated = truncated || paths.len() > limit;
    shorten(&mut paths, limit);
    Files { paths, truncated }
}
/// Leaves out the deepest names when there are more than `limit`.
fn shorten(paths: &mut Vec<String>, limit: usize) {
    if paths.len() > limit {
        paths.sort_by_cached_key(|p| p.trim_end_matches('/').matches('/').count());
        paths.truncate(limit);
        paths.sort_unstable();
    }
}

/// What stands for `path` in a message: `@src/git.rs`, or in quotes
/// `@"Proje Notları/iş planı.md"`.
///
/// Claude Code finds both forms in a message and attaches the file. Without
/// quotes it has to guess where the path ends, so that form is only used for
/// letters, digits and the signs its own composer accepts, and only if the last
/// letter is a plain one: a rule made for ASCII would cut "yazı" to "yaz". A
/// name like "agent-x" would call a subagent, and "~/x" is a file in the home
/// folder unless "./" stands before it. Codex, ACP agents and the APIs pass the
/// text on as it is; there the model reads it, and quotes show it where the
/// path ends as well.
///
/// It counts only at the beginning of a word, so put a blank before and after.
pub fn mention(path: &str) -> String {
    let here = if path.starts_with('~') { "./" } else { "" };
    let path = &format!("{here}{path}");
    let plain = |c: char| c.is_alphanumeric() || "_-./()[]~".contains(c);
    let end = path.strip_suffix('/').unwrap_or(path).chars().next_back();
    let bare = path.chars().all(plain)
        && end.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        && !path.starts_with("agent-");
    if bare || path.contains('"') && !path.contains(char::is_whitespace) {
        // No quoted form can hold a quote.
        return format!("@{path}");
    }
    format!("@\"{}\"", path.replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::{scan::Scan, *};
    use std::{
        fs,
        path::PathBuf,
        process::Command,
        sync::atomic::{AtomicU32, Ordering::Relaxed},
        time::Duration,
    };

    /// A folder of its own for one test, removed even when the test fails.
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "ortak-files-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Relaxed)
            );
            let dir = std::env::temp_dir().canonicalize().unwrap().join(name);
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn write(&self, names: &[&str]) {
            for name in names {
                let path = self.0.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, "x").unwrap();
            }
        }
        fn git(&self, args: &[&str]) {
            let done = git(&self.0).args(args).output().unwrap();
            let error = String::from_utf8_lossy(&done.stderr);
            assert!(done.status.success(), "{args:?} {error}");
        }
        /// A repository with one commit of everything written so far.
        fn repository(&self) {
            self.git(&["init", "-q"]);
            self.git(&["config", "user.name", "Deneme"]);
            self.git(&["config", "user.email", "deneme@example.invalid"]);
            self.git(&["add", "-A"]);
            self.git(&["commit", "-qm", "ilk"]);
        }
        /// Limits that a busy machine keeps as well.
        fn scan(&self) -> Scan {
            Scan {
                home: None,
                git,
                time: Duration::from_secs(60),
                grace: Duration::from_secs(60),
                ..Scan::new(&self.0)
            }
        }
        fn list(&self) -> Vec<String> {
            let files = self.scan().run().unwrap();
            assert!(!files.truncated);
            files.paths
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Git without the settings of whoever runs the tests.
    fn git(dir: &Path) -> Command {
        let empty = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let mut git = crate::git::command(dir);
        git.env("GIT_CONFIG_GLOBAL", empty)
            .env("GIT_CONFIG_SYSTEM", empty)
            .env("GIT_CONFIG_NOSYSTEM", "1");
        git
    }

    #[test]
    fn a_repository_lists_what_is_on_disk_and_not_ignored() {
        let tmp = Temp::new();
        tmp.write(&[
            "-tire.txt",
            "silinen.txt",
            "src/iç/ödeme.rs",
            "src/İşlem'in Günlüğü.md",
            #[cfg(unix)]
            "tırnak\"lı.txt",
            "yok/tek.txt",
        ]);
        fs::write(tmp.0.join(".gitignore"), "*.log\n/gizli/\n").unwrap();
        tmp.repository();
        tmp.write(&["yeni klasör/ılık.txt", "gizli/anahtar.pem", "src/a.log"]);
        fs::remove_file(tmp.0.join("silinen.txt")).unwrap();
        fs::remove_dir_all(tmp.0.join("yok")).unwrap();
        let expected = [
            "-tire.txt",
            ".gitignore",
            "src/",
            "src/iç/",
            "src/iç/ödeme.rs",
            "src/İşlem'in Günlüğü.md",
            #[cfg(unix)]
            "tırnak\"lı.txt",
            "yeni klasör/",
            "yeni klasör/ılık.txt",
        ];
        assert_eq!(tmp.list(), expected);
        let list = |dir: PathBuf| Scan { dir, ..tmp.scan() }.run().unwrap().paths;
        // Relative to the listed folder, not to the repository.
        let part = ["iç/", "iç/ödeme.rs", "İşlem'in Günlüğü.md"];
        assert_eq!(list(tmp.0.join("src")), part);
        #[cfg(unix)]
        {
            // Still in the repository when it is reached through a link.
            let other = Temp::new();
            let link = other.0.join("bağ");
            std::os::unix::fs::symlink(tmp.0.join("src"), &link).unwrap();
            assert_eq!(list(link), part);
        }
        // Git has nothing to say about an ignored folder, but it was chosen.
        assert_eq!(list(tmp.0.join("gizli")), ["anahtar.pem"]);
        // That is still so if something in it only looks like a repository.
        fs::create_dir(tmp.0.join("gizli/.git")).unwrap();
        assert_eq!(list(tmp.0.join("gizli")), ["anahtar.pem"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_a_repository_is_a_file() {
        let tmp = Temp::new();
        tmp.write(&["a/b.txt"]);
        for (to, name) in [("a", "bağ"), ("yok", "kopuk")] {
            std::os::unix::fs::symlink(to, tmp.0.join(name)).unwrap();
        }
        tmp.repository();
        assert_eq!(tmp.list(), ["a/", "a/b.txt", "bağ", "kopuk"]);
    }

    /// Git calls the top of such a repository ignored until a file is tracked.
    #[test]
    fn a_new_repository_that_only_lets_some_files_in_is_followed() {
        let tmp = Temp::new();
        tmp.write(&["src/a.rs", "src/a.log", "veri/x.bin"]);
        fs::write(tmp.0.join(".gitignore"), "*\n!*/\n!*.rs\n").unwrap();
        tmp.git(&["init", "-q"]);
        assert_eq!(tmp.list(), ["src/", "src/a.rs"]);
        tmp.git(&["add", "-A"]);
        assert_eq!(tmp.list(), ["src/", "src/a.rs"]);
    }

    #[test]
    fn a_repository_inside_is_a_folder_and_a_conflict_is_one_file() {
        let tmp = Temp::new();
        tmp.write(&["a.txt", "z.txt"]);
        tmp.repository();
        for (branch, text) in [("yan", "yan"), ("-", "ana")] {
            let new: &[&str] = if branch == "-" { &[] } else { &["-b"] };
            tmp.git(&[&["checkout", "-q"], new, &[branch]].concat());
            fs::write(tmp.0.join("a.txt"), text).unwrap();
            tmp.git(&["commit", "-qam", text]);
        }
        let merge = git(&tmp.0).args(["merge", "-q", "yan"]).output().unwrap();
        assert!(!merge.status.success());
        // A submodule as the index knows it, and a repository it does not know.
        let link = format!("160000,{},alt/modül", "1".repeat(40));
        tmp.git(&["update-index", "--add", "--cacheinfo", &link]);
        fs::create_dir_all(tmp.0.join("alt/modül")).unwrap();
        tmp.write(&["komşu/b.txt"]);
        let inner = git(&tmp.0.join("komşu")).args(["init", "-q"]).status();
        assert!(inner.unwrap().success());
        let expected = ["a.txt", "alt/", "alt/modül/", "komşu/", "z.txt"];
        assert_eq!(tmp.list(), expected);
    }

    #[test]
    fn files_outside_a_sparse_checkout_are_not_offered() {
        let tmp = Temp::new();
        tmp.write(&["burada.txt", "uzak/yok.txt"]);
        tmp.repository();
        tmp.git(&["update-index", "--skip-worktree", "uzak/yok.txt"]);
        fs::remove_dir_all(tmp.0.join("uzak")).unwrap();
        assert_eq!(tmp.list(), ["burada.txt"]);
    }

    #[test]
    fn without_a_repository_dependencies_and_caches_are_left_out() {
        let tmp = Temp::new();
        tmp.write(&[
            ".DS_Store",
            ".env",
            "build/çıktı.txt",
            "iç/a.txt",
            "iç/target/debug/x",
            "node_modules/a/index.js",
            "notlar.md",
            "ortam/lib/x.py",
            "ortam/pyvenv.cfg",
            "önbellek/CACHEDIR.TAG",
            "önbellek/x",
        ]);
        fs::create_dir(tmp.0.join("boş")).unwrap();
        let expected = [
            ".env",
            "boş/",
            "build/",
            "build/çıktı.txt",
            "iç/",
            "iç/a.txt",
            #[cfg(unix)]
            "iç/döngü",
            "notlar.md",
        ];
        #[cfg(unix)]
        {
            // A way back to the top, a name for two lines and a socket.
            std::os::unix::fs::symlink("..", tmp.0.join("iç/döngü")).unwrap();
            tmp.write(&["iki\nsatır.txt"]);
            std::os::unix::net::UnixListener::bind(tmp.0.join("s")).unwrap();
        }
        // On a Mac without developer tools a question to Git opens a dialog.
        let git = |_: &Path| -> Command { panic!("nothing to ask here") };
        let files = Scan { git, ..tmp.scan() }.run().unwrap();
        assert_eq!(files.paths, expected);
        // The same without Git, and with a repository that Git refuses.
        fs::create_dir(tmp.0.join(".git")).unwrap();
        assert_eq!(tmp.list(), expected);
        let git = |_: &Path| Command::new("ortak-olmayan-git");
        let files = Scan { git, ..tmp.scan() }.run().unwrap();
        assert_eq!(files.paths, expected);
        // Nothing is left out because of the chosen folder itself.
        let dir = tmp.0.join("ortam");
        let files = Scan { dir, ..tmp.scan() }.run().unwrap();
        assert_eq!(files.paths, ["lib/", "lib/x.py", "pyvenv.cfg"]);
    }

    #[test]
    fn a_very_deep_folder_is_cut() {
        let tmp = Temp::new();
        tmp.write(&[&format!("{}x.txt", "a/".repeat(40))]);
        let files = tmp.scan().run().unwrap();
        assert_eq!(files.paths.last(), Some(&"a/".repeat(33)));
        assert!(files.truncated);
    }

    #[test]
    fn the_home_folder_is_not_searched_through() {
        let tmp = Temp::new();
        let private = if cfg!(target_os = "macos") {
            "Documents"
        } else {
            "AppData"
        };
        let inside = format!("{private}/a.txt");
        tmp.write(&[".ayar/a.txt", ".profil", "kod/a.txt", &inside]);
        let folder = format!("{private}/");
        let expected = [".ayar/", ".profil", &folder, "kod/", "kod/a.txt"];
        let check = || {
            // The same folder by a longer way.
            let home = Some(tmp.0.join("kod/.."));
            let files = Scan { home, ..tmp.scan() }.run().unwrap();
            assert_eq!(files.paths, expected);
            assert!(files.truncated);
            // The names mean nothing anywhere else.
            assert!(tmp.list().contains(&inside));
        };
        check();
        // Git would look everywhere for untracked files.
        tmp.repository();
        check();
    }

    #[test]
    fn the_shallowest_entries_stay_when_there_are_too_many() {
        let tmp = Temp::new();
        tmp.write(&["a.txt", "b/c.txt", "b/d/e.txt", "b/d/f.txt", "z.txt"]);
        let first = |count| {
            let files = Scan {
                count,
                ..tmp.scan()
            }
            .run()
            .unwrap();
            assert!(files.truncated);
            files.paths
        };
        let check = || {
            assert_eq!(first(4), ["a.txt", "b/", "b/c.txt", "z.txt"]);
            // The folder is known, but there was no room to open it.
            assert_eq!(first(2), ["a.txt", "b/"]);
            assert_eq!(tmp.list().len(), 7);
        };
        check();
        tmp.repository();
        check();
    }

    #[test]
    fn a_folder_that_was_not_read_to_the_end_says_so() {
        let tmp = Temp::new();
        tmp.write(&["dist/a", "target/a", "venv/a"]);
        assert!(tmp.list().is_empty());
        let scan = Scan {
            count: 1,
            ..tmp.scan()
        };
        assert!(scan.run().unwrap().truncated);
    }

    /// Git, but where its arguments match `when` this script runs instead.
    #[cfg(unix)]
    fn odd_git(dir: &Path, when: &str, script: &str) -> Command {
        let mut sh = Command::new("/bin/sh");
        let script = format!("case \"$*\" in {when}) {script};; esac; exec git \"$@\"");
        sh.args(["-c", &script, "sh"]).current_dir(dir);
        for (key, value) in git(dir).get_envs() {
            match value {
                Some(value) => sh.env(key, value),
                None => sh.env_remove(key),
            };
        }
        sh.stdout(std::process::Stdio::piped());
        sh.stderr(std::process::Stdio::piped());
        sh
    }

    /// Both would take a minute if they waited for Git.
    #[cfg(unix)]
    #[test]
    fn a_git_that_hangs_is_stopped() {
        fn hangs(dir: &Path, when: &str) -> Command {
            let script = "echo $$ >> .git/pid; printf 'yeni.txt\\0yar'; exec sleep 60";
            odd_git(dir, when, script)
        }
        let tmp = Temp::new();
        tmp.write(&["a.txt", "b/c.txt"]);
        tmp.repository();
        tmp.write(&["d.txt"]);
        let start = std::time::Instant::now();
        let scan = |time, git| Scan {
            git,
            time: Duration::from_millis(time),
            grace: Duration::from_secs(20),
            ..tmp.scan()
        };
        // Not even the first question is answered, so the folder is read.
        let files = scan(100, |dir| hangs(dir, "*")).run().unwrap();
        assert_eq!(files.paths, ["a.txt", "b/", "b/c.txt", "d.txt"]);
        // The search for untracked files stops after the first one.
        let files = scan(3000, |dir| hangs(dir, "*--others*")).run().unwrap();
        assert_eq!(files.paths, ["a.txt", "b/", "b/c.txt", "yeni.txt"]);
        assert!(files.truncated);
        // Neither of the two is left running.
        let running = || {
            let script = "while read -r pid; do kill -0 $pid && exit; done < .git/pid; exit 1";
            let mut sh = Command::new("/bin/sh");
            let done = sh.args(["-c", script]).current_dir(&tmp.0).output();
            done.unwrap().status.success()
        };
        while running() {
            assert!(start.elapsed() < Duration::from_secs(50));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// What it has said until then counts, and nobody has to read its errors.
    #[cfg(unix)]
    #[test]
    fn a_git_that_fails_gives_a_shorter_list() {
        let tmp = Temp::new();
        tmp.write(&["a.txt", "b.txt"]);
        tmp.repository();
        tmp.write(&["d.txt"]);
        let git = |dir: &Path| {
            let script = "head -c 200000 /dev/zero >&2; printf 'a.txt\\0'; exit 3";
            odd_git(dir, "*--cached*", script)
        };
        let files = Scan { git, ..tmp.scan() }.run().unwrap();
        assert_eq!(files.paths, ["a.txt", "d.txt"]);
        assert!(files.truncated);
    }

    #[test]
    fn a_folder_that_cannot_be_opened_is_an_error() {
        let tmp = Temp::new();
        tmp.write(&["dosya.txt"]);
        let error = |name: &str| {
            let dir = tmp.0.join(name);
            assert!(list(&dir).is_err());
            Scan { dir, ..tmp.scan() }.run().unwrap_err()
        };
        assert!(error("yok").contains("bulunamadı"));
        assert!(error("dosya.txt").contains("klasör değil"));
    }

    #[test]
    fn mentions_show_where_the_path_ends() {
        for (path, text) in [
            ("src/git.rs", "@src/git.rs"),
            ("src/git/", "@src/git/"),
            ("-tire.txt", "@-tire.txt"),
            ("src/iç/ödeme.rs", "@src/iç/ödeme.rs"),
            ("app/(shop)/[id]/page.tsx", "@app/(shop)/[id]/page.tsx"),
            ("İş Notları/plan.md", "@\"İş Notları/plan.md\""),
            ("yeni klasör/", "@\"yeni klasör/\""),
            // Endings that an ASCII word boundary would cut off.
            ("yazı", "@\"yazı\""),
            ("yazı/", "@\"yazı/\""),
            ("kopya(1)", "@\"kopya(1)\""),
            ("routes/+page.svelte", "@\"routes/+page.svelte\""),
            ("agent-runner.ts", "@\"agent-runner.ts\""),
            // A folder of the project with this name, not the home folder.
            ("~/.ssh/config", "@./~/.ssh/config"),
            ("~/iş yeri/", "@\"./~/iş yeri/\""),
            ("a~1/b~.txt", "@a~1/b~.txt"),
            ("ne\"li.txt", "@ne\"li.txt"),
            ("ne \"li\".txt", "@\"ne \\\"li\\\".txt\""),
        ] {
            assert_eq!(mention(path), text);
        }
    }
}
