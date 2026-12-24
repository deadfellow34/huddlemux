//! Code editors on this computer: which ones there are, and opening a project
//! or one of its files in them.
//!
//! No editor is started to find it, and none of their settings are read.
use crate::{model::home, system};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::mpsc::channel,
    thread::Builder,
    time::Duration,
};

mod find;
mod link;
pub use link::remote_link;

/// How long `open` watches for a start that fails.
const WATCH: Duration = Duration::from_secs(1);

/// An editor that `installed` has found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    /// Never changes, so it can be stored as the user's choice.
    pub id: &'static str,
    pub name: &'static str,
    family: Family,
    /// A program, a script that starts it, or on macOS an app.
    program: PathBuf,
}

/// Editors that take the same arguments and links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    /// VS Code and what is built on it, with the scheme of the links that open
    /// SSH hosts, where such links are known.
    Code(Option<&'static str>),
    Zed,
    /// With the product code that is used in links.
    JetBrains(&'static str),
}

/// What is known about an editor before it is looked for.
struct Kind {
    id: &'static str,
    name: &'static str,
    family: Family,
    /// Names of its command, the least ambiguous one first.
    commands: &'static [&'static str],
    /// Names of its app on macOS and of its folder on Windows. JetBrains puts
    /// editions and versions after them.
    apps: &'static [&'static str],
}

const fn kind(
    id: &'static str,
    name: &'static str,
    family: Family,
    commands: &'static [&'static str],
    apps: &'static [&'static str],
) -> Kind {
    Kind {
        id,
        name,
        family,
        commands,
        apps,
    }
}

/// In the order they are offered.
const KINDS: [Kind; 21] = {
    use Family::{Code, JetBrains, Zed};
    [
        kind(
            "vscode",
            "VS Code",
            Code(Some("vscode")),
            &["code"],
            &["Visual Studio Code", "Microsoft VS Code"],
        ),
        kind(
            "vscode-insiders",
            "VS Code Insiders",
            Code(Some("vscode-insiders")),
            &["code-insiders"],
            &[
                "Visual Studio Code - Insiders",
                "Microsoft VS Code Insiders",
            ],
        ),
        kind(
            "vscodium",
            "VSCodium",
            Code(Some("vscodium")),
            &["codium"],
            &["VSCodium"],
        ),
        kind(
            "cursor",
            "Cursor",
            Code(Some("cursor")),
            &["cursor"],
            &["Cursor"],
        ),
        kind(
            "zed",
            "Zed",
            Zed,
            &["zeditor", "zed"],
            &["Zed", "Zed Preview", "Zed Nightly", "Zed Dev"],
        ),
        kind(
            "antigravity",
            "Antigravity",
            Code(None),
            &["antigravity-ide", "agy-ide"],
            &["Antigravity IDE", "Antigravity"],
        ),
        kind("kiro", "Kiro", Code(None), &["kiro"], &["Kiro"]),
        kind("trae", "Trae", Code(None), &["trae"], &["Trae"]),
        kind("devin", "Devin", Code(None), &["devin-desktop"], &["Devin"]),
        kind(
            "idea",
            "IntelliJ IDEA",
            JetBrains("IU"),
            &["idea", "intellij-idea-ultimate", "intellij-idea-community"],
            &["IntelliJ IDEA"],
        ),
        kind(
            "pycharm",
            "PyCharm",
            JetBrains("PY"),
            &["pycharm", "pycharm-professional", "pycharm-community"],
            &["PyCharm"],
        ),
        kind(
            "webstorm",
            "WebStorm",
            JetBrains("WS"),
            &["webstorm"],
            &["WebStorm"],
        ),
        kind(
            "phpstorm",
            "PhpStorm",
            JetBrains("PS"),
            &["phpstorm"],
            &["PhpStorm"],
        ),
        kind(
            "rider",
            "Rider",
            JetBrains("RD"),
            &["rider"],
            &["Rider", "JetBrains Rider"],
        ),
        kind(
            "goland",
            "GoLand",
            JetBrains("GO"),
            &["goland"],
            &["GoLand"],
        ),
        kind("clion", "CLion", JetBrains("CL"), &["clion"], &["CLion"]),
        kind(
            "rustrover",
            "RustRover",
            JetBrains("RR"),
            &["rustrover"],
            &["RustRover"],
        ),
        kind(
            "rubymine",
            "RubyMine",
            JetBrains("RM"),
            &["rubymine"],
            &["RubyMine"],
        ),
        kind(
            "datagrip",
            "DataGrip",
            JetBrains("DB"),
            &["datagrip"],
            &["DataGrip"],
        ),
        kind(
            "dataspell",
            "DataSpell",
            JetBrains("DS"),
            &["dataspell"],
            &["DataSpell"],
        ),
        kind(
            "aqua",
            "Aqua",
            JetBrains("QA"),
            &["aqua"],
            &["Aqua", "JetBrains Aqua"],
        ),
    ]
};

/// The editors on this computer, always in the same order. An update can move
/// an editor, so ask again now and then instead of keeping the list.
///
/// This only looks at files and takes about a millisecond, but a slow disk can
/// hold it up, so it does not belong on the UI thread.
pub fn installed() -> Vec<Editor> {
    find::installed()
}

/// Opens the project `root`, and in it `file` at a line that counts from 1.
/// `file` is relative to `root` or absolute.
///
/// The editor runs on its own from then on. This waits up to a second to hear
/// of a start that fails, so this does not belong on the UI thread either.
pub fn open(
    editor: &Editor,
    root: &Path,
    file: Option<(&Path, Option<u32>)>,
) -> Result<(), String> {
    if !root.is_absolute() || !root.is_dir() {
        return Err(
            "Proje klasörü bulunamadı. Taşındıysa veya silindiyse projeyi yeniden seç.".into(),
        );
    }
    let root = usual(root);
    let path = file.map(|(path, _)| usual(&root.join(path)));
    if path.as_ref().is_some_and(|path| !path.is_file()) {
        // Editors would show an empty new file.
        return Err("Dosya bulunamadı. Taşınmış veya silinmiş olabilir, listeyi yenile.".into());
    }
    let line = file.and_then(|(_, line)| line);
    let file = path.as_deref().map(|path| (path, line));
    launch_in(editor, &root, editor.command(Some(&root), file))
}
/// Opens one file that belongs to no project of Ortak, without its folder. No
/// program out of `project` is started for it either.
pub fn open_alone(
    editor: &Editor,
    project: &Path,
    file: &Path,
    line: Option<u32>,
) -> Result<(), String> {
    let file = usual(file);
    if !file.is_absolute() || !file.is_file() {
        return Err("Dosya bulunamadı. Taşınmış veya silinmiş olabilir.".into());
    }
    let command = editor.command(None, Some((&file, line)));
    launch_in(editor, &usual(project), command)
}
fn launch_in(editor: &Editor, root: &Path, mut cmd: Command) -> Result<(), String> {
    let name = editor.name;
    if !editor.program.exists() {
        return Err(format!(
            "{name} bulunamadı. Kaldırıldıysa başka bir düzenleyici seç."
        ));
    }
    let project = !root.as_os_str().is_empty();
    if project && inside(&editor.program, root, home().as_deref().map(Path::new)) {
        return Err(format!(
            "{name} bu projenin içinde duruyor, güvenlik için başlatılmadı. Başka bir düzenleyici seç."
        ));
    }
    start(&mut cmd, WATCH)
        .map_err(|e| format!("{name} açılamadı. Bir kez kendin açıp yeniden dene. {e}"))
}

/// The PATH can lead into a project, and a project must not bring the program
/// that opens it. If it holds the home folder, programs in it are normal.
pub(crate) fn inside(program: &Path, root: &Path, home: Option<&Path>) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    let root = real(root);
    if home.is_some_and(|home| real(home).starts_with(&root)) {
        return false;
    }
    // The folder as well, because the program can be a link.
    let mut paths = program.ancestors().take(2);
    paths.any(|path| real(path).starts_with(&root))
}

/// Editors do not take `\\?\C:\…`, which `canonicalize` gives on Windows, and
/// names from Git come with slashes.
fn usual(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(text) if cfg!(windows) => plain(text).replace('/', "\\").into(),
        _ => path.into(),
    }
}
/// The folder without the long form that Windows gives for a real path.
pub fn plain(path: &str) -> String {
    match path.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).into(),
    }
}

impl Editor {
    /// One of the editors in the table without looking whether it is there,
    /// for tests and pictures of the interface.
    #[doc(hidden)]
    pub fn sample(id: &str) -> Option<Self> {
        let kind = KINDS.iter().find(|kind| kind.id == id)?;
        Some(Self {
            id: kind.id,
            name: kind.name,
            family: kind.family,
            program: PathBuf::from("/").join(kind.id),
        })
    }
    /// Every path in here is absolute, so none can be taken for an option.
    fn command(&self, root: Option<&Path>, file: Option<(&Path, Option<u32>)>) -> Command {
        let mut cmd = Command::new(&self.program);
        if self.program.extension().is_some_and(|end| end == "app") {
            // The way JetBrains describes. macOS then starts it like from the
            // Dock; as a child of Ortak it would ask for permissions in our name.
            cmd = Command::new("/usr/bin/open");
            cmd.args(["-n", "-a"]).arg(&self.program).arg("--args");
        }
        let line = file.and_then(|(_, line)| line).map(|n| n.max(1));
        let file = file.map(|(path, _)| path);
        match self.family {
            Family::JetBrains(_) => {
                cmd.args(root);
                if let Some(line) = line {
                    cmd.arg("--line").arg(line.to_string());
                }
                cmd.args(file);
            }
            Family::Zed => {
                let line = line.filter(|_| !file.is_some_and(colon));
                cmd.args(root).args(file.map(|path| at(path, line)));
            }
            Family::Code(_) => {
                if self.id == "cursor" {
                    // Or it may open among its agents.
                    cmd.arg("--classic");
                }
                let odd = root.is_some_and(colon) || file.is_some_and(colon);
                let line = line.filter(|_| !odd);
                // Or it may take the place of the project in another window.
                cmd.args(root.map(|_| "--new-window")).args(root);
                cmd.args(line.map(|_| "--goto"));
                cmd.args(file.map(|path| at(path, line)));
            }
        }
        cmd
    }
}

fn at(path: &Path, line: Option<u32>) -> OsString {
    let mut text = OsString::from(path);
    if let Some(line) = line {
        text.push(format!(":{line}"));
    }
    text
}

/// VS Code takes every number between colons for a position, also one inside a
/// name. Such a file is opened without a line.
fn colon(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let start = if link::drive(&text) { 2 } else { 0 };
    text[start..].contains(':')
}

/// Most of them hand over to the editor and are done, so a bad start shows quickly.
fn start(cmd: &mut Command, watch: Duration) -> Result<(), String> {
    match launch(cmd, watch)? {
        Some(status) if !status.success() => Err(match status.code() {
            Some(code) => format!("Çıkış kodu {code}."),
            None => "Program aniden kapandı.".into(),
        }),
        _ => Ok(()),
    }
}
/// Starts a program that outlives Ortak, and says how it ended if that was within `watch`.
pub fn launch(cmd: &mut Command, watch: Duration) -> Result<Option<ExitStatus>, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Set if an editor has started Ortak, and turns the next one into Node.
        .env_remove("ELECTRON_RUN_AS_NODE");
    if let Some(home) = home().filter(|home| Path::new(home).is_dir()) {
        // Windows looks for programs in the current folder first.
        cmd.current_dir(home);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = system::background(cmd).spawn().map_err(|e| e.to_string())?;
    let (tx, rx) = channel();
    // Somebody has to wait for it, or Unix keeps its entry until Ortak ends.
    let _ = Builder::new().name("editor".into()).spawn(move || {
        let _ = tx.send(child.wait());
    });
    Ok(rx.recv_timeout(watch).ok().and_then(Result::ok))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU32, Ordering::Relaxed},
    };

    /// A folder of its own for one test, removed even when the test fails.
    pub(super) struct Temp(pub PathBuf);
    impl Temp {
        pub fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "ortak-editors-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Relaxed)
            );
            // Scripts are given this path as text. In its long form Windows
            // would not take the slashes that follow.
            let dir = usual(&std::env::temp_dir().canonicalize().unwrap()).join(name);
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        pub fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
        pub fn program(&self, name: &str, text: &str) -> PathBuf {
            let path = self.file(name, text);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
            path
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn editor(id: &str, program: impl Into<PathBuf>) -> Editor {
        Editor {
            program: program.into(),
            ..Editor::sample(id).unwrap()
        }
    }
    /// The program and its arguments, with "|" in between.
    fn line(id: &str, program: &str, root: &str, file: Option<(&str, Option<u32>)>) -> String {
        let file = file.map(|(path, line)| (Path::new(path), line));
        let cmd = editor(id, program).command(Some(Path::new(root)), file);
        let text = |s: &std::ffi::OsStr| s.to_str().unwrap().to_owned();
        let mut all = vec![text(cmd.get_program())];
        all.extend(cmd.get_args().map(text));
        all.join("|")
    }

    #[test]
    fn every_family_gets_the_arguments_it_knows() {
        let file = Some(("/iş yeri/-tire \"a\".rs", Some(12)));
        for (id, folder, at_line, without) in [
            (
                "vscode",
                "/p|--new-window|/iş yeri",
                "/p|--new-window|/iş yeri|--goto|/iş yeri/-tire \"a\".rs:12",
                "/p|--new-window|/iş yeri|/iş yeri/-tire \"a\".rs",
            ),
            (
                "cursor",
                "/p|--classic|--new-window|/iş yeri",
                "/p|--classic|--new-window|/iş yeri|--goto|/iş yeri/-tire \"a\".rs:12",
                "/p|--classic|--new-window|/iş yeri|/iş yeri/-tire \"a\".rs",
            ),
            (
                "zed",
                "/p|/iş yeri",
                "/p|/iş yeri|/iş yeri/-tire \"a\".rs:12",
                "/p|/iş yeri|/iş yeri/-tire \"a\".rs",
            ),
            (
                "rider",
                "/p|/iş yeri",
                "/p|/iş yeri|--line|12|/iş yeri/-tire \"a\".rs",
                "/p|/iş yeri|/iş yeri/-tire \"a\".rs",
            ),
        ] {
            assert_eq!(line(id, "/p", "/iş yeri", None), folder);
            assert_eq!(line(id, "/p", "/iş yeri", file), at_line);
            let file = file.map(|(path, _)| (path, None));
            assert_eq!(line(id, "/p", "/iş yeri", file), without);
        }
        // Lines count from 1.
        let first = line("zed", "/p", "/a", Some(("/a/b", Some(0))));
        assert_eq!(first, "/p|/a|/a/b:1");
        assert_eq!(
            line(
                "idea",
                "/Applications/IntelliJ IDEA.app",
                "/a",
                Some(("/a/b", Some(3)))
            ),
            "/usr/bin/open|-n|-a|/Applications/IntelliJ IDEA.app|--args|/a|--line|3|/a/b"
        );
    }

    #[test]
    fn a_colon_in_a_name_is_not_a_line() {
        let open = |id: &str, root: &str, file: &str| line(id, "/p", root, Some((file, Some(12))));
        assert_eq!(
            open("vscode", "/a", "/a/saat:9.txt"),
            "/p|--new-window|/a|/a/saat:9.txt"
        );
        // With --goto the name of the project is taken apart too.
        assert_eq!(open("vscode", "/a:9", "/b"), "/p|--new-window|/a:9|/b");
        assert_eq!(open("zed", "/a:9", "/b"), "/p|/a:9|/b:12");
        assert_eq!(open("zed", "/a", "/a/saat:9.txt"), "/p|/a|/a/saat:9.txt");
        assert_eq!(open("idea", "/a", "/a/b:9"), "/p|/a|--line|12|/a/b:9");
        assert_eq!(
            open("vscode", r"C:\a", r"C:\a\b.rs"),
            r"/p|--new-window|C:\a|--goto|C:\a\b.rs:12"
        );
    }

    #[test]
    fn windows_paths_lose_their_long_form() {
        for (long, short) in [
            (r"\\?\C:\iş\a.rs", r"C:\iş\a.rs"),
            (r"\\?\UNC\sunucu\ev", r"\\sunucu\ev"),
            (r"\\sunucu\ev", r"\\sunucu\ev"),
            ("/ev/a", "/ev/a"),
        ] {
            assert_eq!(plain(long), short);
        }
        if cfg!(windows) {
            let path = usual(Path::new(r"\\?\C:\iş")).join("src/a.rs");
            assert_eq!(usual(&path).to_str(), Some(r"C:\iş\src\a.rs"));
        }
    }

    #[test]
    fn nothing_is_started_for_what_is_not_there() {
        let tmp = Temp::new();
        let program = tmp.program("programlar/code", "");
        let file = tmp.file("proje/a.txt", "");
        let root = file.parent().unwrap();
        let error = |program: &Path, root: &Path, file: &str| {
            let file = (!file.is_empty()).then_some((Path::new(file), Some(1)));
            open(&editor("vscode", program), root, file).unwrap_err()
        };
        for root in [Path::new("."), &tmp.0.join("yok"), &file] {
            assert!(error(&program, root, "").starts_with("Proje klasörü bulunamadı."));
        }
        for name in ["yok.txt", "../proje"] {
            assert!(error(&program, root, name).starts_with("Dosya bulunamadı."));
        }
        let gone = error(&tmp.0.join("yok"), root, "a.txt");
        assert!(gone.starts_with("VS Code bulunamadı."));
        // Its parent folder is the project.
        let own = error(&program, &tmp.0, "proje/a.txt");
        assert!(own.starts_with("VS Code bu projenin içinde"));
    }

    #[test]
    fn a_project_cannot_bring_its_own_editor() {
        let tmp = Temp::new();
        let program = tmp.program("ev/proje/bin/code", "");
        let other = tmp.program("programlar/code", "");
        let [home, project] = ["ev", "ev/proje"].map(|name| tmp.0.join(name));
        let inside = |program: &Path, root: &Path| inside(program, root, Some(&home));
        assert!(inside(&program, &project));
        assert!(!inside(&other, &project));
        assert!(!inside(&program, &project.join("src")));
        for root in [&home, &tmp.0] {
            assert!(!inside(&program, root));
        }
        #[cfg(unix)]
        {
            let link = project.join("zed");
            std::os::unix::fs::symlink(&other, &link).unwrap();
            assert!(inside(&link, &project));
            let link = tmp.0.join("programlar/zed");
            std::os::unix::fs::symlink(&program, &link).unwrap();
            assert!(inside(&link, &project));
            let link = tmp.0.join("kısayol");
            std::os::unix::fs::symlink(&project, &link).unwrap();
            assert!(inside(&program, &link));
        }
    }

    /// The "editor" is a script that writes down what it was given.
    #[cfg(unix)]
    #[test]
    fn arguments_arrive_as_they_are() {
        let tmp = Temp::new();
        let name = "-tire 'ş' \"$(touch ele)\" ; a.rs";
        tmp.file(&format!("iş yeri/{name}"), "");
        let program = tmp.0.join("araçlar/zed");
        // Written by another process: a file still open for writing here could
        // be inherited by a test that starts something, and then not be run.
        let script = "#!/bin/sh
            # Ctrl+C in the terminal of Ortak must not reach the editor.
            kill -0 -$$ && echo kendi grubu > \"$0.yeni\"
            printf '%s\\n' \"$@\" >> \"$0.yeni\"; mv \"$0.yeni\" \"$0.son\"\n";
        fs::create_dir(program.parent().unwrap()).unwrap();
        let done = Command::new("/bin/sh")
            .args(["-c", "printf %s \"$1\" > \"$2\"; chmod +x \"$2\"", "sh"])
            .arg(script)
            .arg(&program)
            .status();
        assert!(done.unwrap().success());
        let root = tmp.0.join("iş yeri");
        open(
            &editor("zed", &program),
            &root,
            Some((Path::new(name), Some(7))),
        )
        .unwrap();
        let result = tmp.0.join("araçlar/zed.son");
        for _ in 0..600 {
            if result.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let root = root.to_str().unwrap();
        assert_eq!(
            fs::read_to_string(result).unwrap(),
            format!("kendi grubu\n{root}\n{root}/{name}:7\n")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_start_is_an_error() {
        let tmp = Temp::new();
        let text = tmp.file("programlar/code", "");
        let root = tmp.0.join("proje");
        fs::create_dir(&root).unwrap();
        // Not allowed to run.
        let error = open(&editor("vscode", text), &root, None).unwrap_err();
        assert!(error.starts_with("VS Code açılamadı."), "{error}");
        // Runs, but does not know the options.
        let mut cmd = editor("vscode", "/bin/sh").command(Some(&root), None);
        let error = start(&mut cmd, Duration::from_secs(60)).unwrap_err();
        assert!(error.starts_with("Çıkış kodu "), "{error}");
        // Not in the folder Ortak was started in, and not told to be Node.
        let home = home().map(PathBuf::from).filter(|home| home.is_dir());
        assert_eq!(cmd.get_current_dir(), home.as_deref());
        let node = std::ffi::OsStr::new("ELECTRON_RUN_AS_NODE");
        assert!(cmd.get_envs().any(|env| env == (node, None)));
        // Nobody waits for an editor to be closed. This one ends with the test.
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "while [ -e \"$0\" ]; do sleep 0.1; done; exit 1"]);
        start(cmd.arg(&root), Duration::from_millis(1)).unwrap();
    }
}
