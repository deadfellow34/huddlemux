//! Finds editors by their files: apps in the folders of the system, scripts of
//! JetBrains Toolbox, and commands. An app opened from the Dock does not have
//! the PATH of the shell, so commands alone would not do.
use super::{Editor, Family, KINDS, Kind};
use crate::{discovery, json, model::home, system};
use std::{
    cmp::Reverse,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

/// Most that is read of a script, and of the file that names an editor.
const SCRIPT: u64 = 64 * 1024;
const PRODUCT: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Os {
    Mac,
    Windows,
    /// And everything else.
    Linux,
}
const HERE: Os = if cfg!(target_os = "macos") {
    Os::Mac
} else if cfg!(windows) {
    Os::Windows
} else {
    Os::Linux
};

pub(super) fn installed() -> Vec<Editor> {
    let mut dirs: Vec<_> = discovery::dirs().into_iter().map(|(dir, _)| dir).collect();
    if HERE == Os::Linux {
        dirs.push("/snap/bin".into());
    }
    Places::here().editors(&|name| which(HERE, &dirs, name))
}

/// Every program called `name`, in the order of the folders.
fn which(os: Os, dirs: &[PathBuf], name: &str) -> Vec<PathBuf> {
    let ends: &[&str] = match os {
        Os::Windows => &[".exe", ".cmd", ".bat"],
        _ => &[""],
    };
    dirs.iter()
        .flat_map(|dir| ends.iter().map(move |end| dir.join(format!("{name}{end}"))))
        .filter(|path| runs(path))
        .collect()
}

fn runs(path: &Path) -> bool {
    if cfg!(windows) {
        path.is_file()
    } else {
        system::valid(path)
    }
}

/// The folders of one computer. Tests lay out all three systems in one of
/// their own.
struct Places {
    os: Os,
    /// Where apps are installed, the user's own folder first.
    apps: Vec<PathBuf>,
    /// Where JetBrains Toolbox puts a script for every product.
    toolbox: Option<PathBuf>,
}
impl Places {
    fn here() -> Self {
        let var = |key: &str| env::var_os(key).map(PathBuf::from);
        let at = |dir: &Option<PathBuf>, path: &str| dir.as_ref().map(|dir| dir.join(path));
        let home = home().map(PathBuf::from);
        let (apps, data) = match HERE {
            Os::Mac => (
                vec![at(&home, "Applications"), Some("/Applications".into())],
                at(&home, "Library/Application Support"),
            ),
            Os::Windows => {
                let local = var("LOCALAPPDATA");
                let (files, old) = (var("ProgramFiles"), var("ProgramFiles(x86)"));
                let programs = at(&local, "Programs");
                let jetbrains = (at(&files, "JetBrains"), at(&old, "JetBrains"));
                (vec![programs, jetbrains.0, files, jetbrains.1, old], local)
            }
            Os::Linux => (
                vec![Some("/opt".into())],
                var("XDG_DATA_HOME").or_else(|| at(&home, ".local/share")),
            ),
        };
        let absolute = |dir: &PathBuf| dir.is_absolute();
        Self {
            os: HERE,
            apps: apps.into_iter().flatten().filter(absolute).collect(),
            toolbox: at(&data.filter(absolute), "JetBrains/Toolbox/scripts"),
        }
    }

    /// `lookup` gives all programs with the name of a command.
    fn editors(&self, lookup: &dyn Fn(&str) -> Vec<PathBuf>) -> Vec<Editor> {
        let folders = self.folders();
        let program = |kind: &Kind| {
            let app = || match kind.family {
                Family::JetBrains(_) => self.product(kind, &folders),
                _ => self.app(kind),
            };
            let script = || self.script(kind);
            let command = || self.command(kind, lookup);
            match self.os {
                // What lies in /opt can be years old, a command is in use.
                Os::Linux => command().or_else(script).or_else(app),
                _ => app().or_else(script).or_else(command),
            }
        };
        let found = KINDS.iter().filter_map(|kind| {
            Some(Editor {
                id: kind.id,
                name: kind.name,
                family: kind.family,
                program: direct(program(kind)?),
            })
        });
        found.collect()
    }

    /// The command that an app carries in its own folder. The names go by
    /// preference, so Zed comes before a preview of it in any folder.
    fn app(&self, kind: &Kind) -> Option<PathBuf> {
        let zed = kind.family == Family::Zed;
        // Some that are built on VS Code still have the name from there.
        let names = || kind.commands.iter().chain(&["code"]);
        let inside: Vec<String> = match self.os {
            Os::Mac if zed => vec![".app/Contents/MacOS/cli".into()],
            Os::Mac => names()
                .map(|name| format!(".app/Contents/Resources/app/bin/{name}"))
                .collect(),
            Os::Windows if zed => vec!["/bin/zed.exe".into(), "/zed.exe".into()],
            Os::Windows => ["bin", "resources/app/bin"]
                .iter()
                .flat_map(|dir| names().map(move |name| format!("/{dir}/{name}.cmd")))
                .collect(),
            Os::Linux => return None,
        };
        for app in kind.apps {
            for dir in &self.apps {
                let mut paths = inside.iter().map(|end| dir.join(format!("{app}{end}")));
                if let Some(path) = paths.find(|path| runs(path)) {
                    return Some(path);
                }
            }
        }
        None
    }

    /// Everything in the app folders.
    fn folders(&self) -> Vec<PathBuf> {
        let mut all = Vec::new();
        for dir in &self.apps {
            let mut names: Vec<_> = fs::read_dir(dir)
                .into_iter()
                .flat_map(|entries| entries.flatten().take(4096))
                .map(|entry| entry.path())
                .collect();
            names.sort();
            all.extend(names);
        }
        all
    }

    /// JetBrains puts edition and version into the name of the folder, and
    /// several can be installed. The newest is taken, the free edition last.
    fn product(&self, kind: &Kind, folders: &[PathBuf]) -> Option<PathBuf> {
        let command = kind.commands[0];
        let found = folders.iter().filter_map(|dir| {
            let name = dir.file_name()?.to_str()?;
            let (name, program) = match self.os {
                Os::Mac => (
                    name.strip_suffix(".app")?,
                    format!("Contents/MacOS/{command}"),
                ),
                Os::Windows => (name, format!("bin/{command}64.exe")),
                Os::Linux => (name, format!("bin/{command}.sh")),
            };
            // The archives for Linux are called "idea-IU-261.1234", "GoLand-2026.1".
            let named = self.os == Os::Linux
                || kind.apps.iter().any(|app| {
                    name.strip_prefix(app)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
                });
            let program = dir.join(program);
            (named && runs(&program)).then(|| {
                // On macOS the app is opened, not the program in it.
                let start = if self.os == Os::Mac {
                    dir.clone()
                } else {
                    program
                };
                let free = |word| ["CE", "IC", "Community", "community"].contains(&word);
                let free = name.split([' ', '-']).any(free);
                ((Reverse(version(name)), free), start)
            })
        });
        found.min_by(|a, b| a.0.cmp(&b.0)).map(|(_, start)| start)
    }

    /// A second product of the same name gets `idea1`, and keeps it when the
    /// first one is removed.
    fn script(&self, kind: &Kind) -> Option<PathBuf> {
        let Family::JetBrains(_) = kind.family else {
            return None;
        };
        let dir = self.toolbox.as_ref()?;
        let end = if self.os == Os::Windows { ".cmd" } else { "" };
        let mut paths = ["", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
            .iter()
            .map(|n| dir.join(format!("{}{n}{end}", kind.commands[0])));
        paths.find(|path| runs(path))
    }

    fn command(&self, kind: &Kind, lookup: &dyn Fn(&str) -> Vec<PathBuf>) -> Option<PathBuf> {
        let jetbrains = matches!(kind.family, Family::JetBrains(_));
        let mut names: Vec<String> = kind.commands.iter().map(|name| (*name).into()).collect();
        match self.os {
            // `idea.bat` beside it opens a console window for every line.
            Os::Windows if jetbrains => names = vec![format!("{}64", kind.commands[0])],
            Os::Linux if jetbrains => names.push(format!("{}.sh", kind.commands[0])),
            _ => {}
        }
        let mut paths = names.iter().flat_map(|name| lookup(name));
        paths.find(|path| genuine(kind, path))
    }
}

/// Other programs share some of the names. OpenZFS has a daemon called `zed`,
/// the terminal agents of Cursor and Kiro bring a `cursor` and a `kiro`, `aqua`
/// also installs command line tools, and Cursor offers to be `code`.
fn genuine(kind: &Kind, command: &Path) -> bool {
    let real = command.canonicalize().unwrap_or_else(|_| command.into());
    let near = |path: &str| real.parent().is_some_and(|dir| dir.join(path).exists());
    if let Some(name) = application(&real) {
        // An unknown name is fine, there are other builds of VS Code.
        let other = |k: &Kind| k.id != kind.id && k.commands.contains(&name.as_str());
        return !KINDS.iter().any(other);
    }
    match kind.id {
        // Distributions avoid the daemon with the name `zeditor`.
        "zed" if command.ends_with("zed") => {
            real.ends_with("Contents/MacOS/cli")
                || near("../libexec/zed-editor")
                || near("../lib/zed/zed-editor")
        }
        "aqua" if command.ends_with("aqua") => near("../product-info.json"),
        "cursor" => wraps_cursor(&real),
        "kiro" => false,
        _ => true,
    }
}

/// What an editor built on VS Code calls itself, seen from its command.
fn application(command: &Path) -> Option<String> {
    let dir = command.parent()?.parent()?;
    ["product.json", "resources/app/product.json"]
        .iter()
        .find_map(|path| {
            let bytes = read(&dir.join(path), PRODUCT)?;
            let name = json::parse(&bytes)?["applicationName"].text().to_owned();
            (!name.is_empty()).then_some(name)
        })
}

/// Cursor for Linux is also a single file, an AppImage, and some distributions
/// start it with a script of theirs.
fn wraps_cursor(command: &Path) -> bool {
    let Some(head) = read(command, SCRIPT) else {
        return false;
    };
    if head.get(8..10) == Some(b"AI") {
        return true;
    }
    let text = String::from_utf8_lossy(&head)
        .replace('\\', "/")
        .to_lowercase();
    let script = text.starts_with("#!") || batch(command);
    script
        && !text.contains("cursor-agent")
        && !command.to_string_lossy().contains("cursor-agent")
        && (text.contains("resources/app") || text.contains(".appimage"))
}

fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    // Opening a pipe would wait for its other end.
    if !path.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let file = fs::File::open(path).ok()?;
    file.take(limit).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The digits of the last number in a name. Without one it is the copy that is
/// kept up to date, so it counts as the newest.
fn version(name: &str) -> Vec<u32> {
    let number = |c: char| c.is_ascii_digit() || c == '.';
    let mut parts = name.split(|c| !number(c));
    match parts.rfind(|part| part.starts_with(|c: char| c.is_ascii_digit())) {
        Some(part) => part.split('.').map_while(|n| n.parse().ok()).collect(),
        None => vec![u32::MAX],
    }
}

fn batch(path: &Path) -> bool {
    path.extension()
        .is_some_and(|end| end.eq_ignore_ascii_case("cmd") || end.eq_ignore_ascii_case("bat"))
}

/// The program behind a Windows script, which has no console window and gets
/// the paths without a command processor in between. If it cannot be told, the
/// script stays; the standard library knows how to quote for it.
fn direct(path: PathBuf) -> PathBuf {
    let mut script = path.clone();
    // Package managers have scripts that call the script of the editor.
    for _ in 0..3 {
        if !batch(&script) {
            return script;
        }
        let Some(next) = target(&script) else {
            break;
        };
        script = next;
    }
    path
}

/// The first program that a script names in quotes.
fn target(script: &Path) -> Option<PathBuf> {
    let bytes = read(script, SCRIPT)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut quoted = text
        .lines()
        .flat_map(|line| line.split('"').skip(1).step_by(2));
    quoted.find_map(|name| {
        // `%~dp0` is the folder of the script.
        let path = match name.get(..5) {
            Some(start) if start.eq_ignore_ascii_case("%~dp0") => {
                beside(script.parent()?, &name[5..])
            }
            _ => name.into(),
        };
        let exe = path
            .extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("exe"));
        ((exe || batch(&path)) && path.is_absolute() && path.is_file()).then_some(path)
    })
}

fn beside(dir: &Path, name: &str) -> PathBuf {
    let mut path = dir.to_path_buf();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => _ = path.pop(),
            part => path.push(part),
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::{super::tests::Temp, *};

    /// Lays these files out in a folder and searches it. Next to every file is
    /// the editor that has to be started through it, or nothing.
    fn check(os: Os, apps: &[&str], dirs: &[&str], files: &[(&str, &str, &str)]) {
        let tmp = Temp::new();
        for (_, path, text) in files {
            // Scripts can name others by their full path.
            tmp.program(path, &text.replace("{tmp}", tmp.0.to_str().unwrap()));
        }
        search(&tmp, os, apps, dirs, files);
    }
    fn search(tmp: &Temp, os: Os, apps: &[&str], dirs: &[&str], files: &[(&str, &str, &str)]) {
        let at = |names: &[&str]| names.iter().map(|name| tmp.0.join(name)).collect();
        let dirs: Vec<PathBuf> = at(dirs);
        let places = Places {
            os,
            apps: at(apps),
            toolbox: Some(tmp.0.join("Toolbox/scripts")),
        };
        let found = places.editors(&|name| which(os, &dirs, name));
        let order = |id: &str| KINDS.iter().position(|kind| kind.id == id);
        let mut expected: Vec<_> = files.iter().filter(|(id, ..)| !id.is_empty()).collect();
        expected.sort_by_key(|(id, ..)| order(id));
        let ids: Vec<_> = expected.iter().map(|(id, ..)| *id).collect();
        assert_eq!(found.iter().map(|e| e.id).collect::<Vec<_>>(), ids);
        for (editor, (_, path, _)) in found.iter().zip(expected) {
            // JetBrains apps on macOS are opened as a whole.
            let app = os == Os::Mac && matches!(editor.family, Family::JetBrains(_));
            let path = match path.split_once(".app/") {
                Some((name, _)) if app => format!("{name}.app"),
                _ => (*path).into(),
            };
            assert_eq!(editor.program, tmp.0.join(path));
        }
    }

    #[test]
    fn mac_apps_are_found_without_any_command() {
        let code = "Contents/Resources/app/bin";
        let vscode = format!("Applications/Visual Studio Code.app/{code}/code");
        let insiders = "Applications/Visual Studio Code - Insiders.app";
        let insiders = format!("{insiders}/{code}/code-insiders");
        let kiro = format!("ev/Applications/Kiro.app/{code}/code");
        check(
            Os::Mac,
            &["ev/Applications", "Applications"],
            &["bin"],
            &[
                ("vscode", &vscode, ""),
                ("vscode-insiders", &insiders, ""),
                ("kiro", &kiro, ""),
                // A preview does not hide the real one.
                ("", "ev/Applications/Zed Preview.app/Contents/MacOS/cli", ""),
                ("zed", "Applications/Zed.app/Contents/MacOS/cli", ""),
                // This one manages agents, the editor is "Antigravity IDE".
                (
                    "",
                    "Applications/Antigravity.app/Contents/MacOS/Antigravity",
                    "",
                ),
                (
                    "",
                    "ev/Applications/WebStorm 2025.3.app/Contents/MacOS/webstorm",
                    "",
                ),
                (
                    "webstorm",
                    "Applications/WebStorm 2026.1.2.app/Contents/MacOS/webstorm",
                    "",
                ),
                (
                    "",
                    "Applications/WebStorm 2026.1.app/Contents/MacOS/webstorm",
                    "",
                ),
                (
                    "",
                    "Applications/IntelliJ IDEA CE.app/Contents/MacOS/idea",
                    "",
                ),
                (
                    "idea",
                    "Applications/IntelliJ IDEA Ultimate.app/Contents/MacOS/idea",
                    "",
                ),
                (
                    "",
                    "Applications/Aqua Data Studio.app/Contents/MacOS/Aqua Data Studio",
                    "",
                ),
                ("goland", "Toolbox/scripts/goland1", ""),
                ("vscodium", "bin/codium", ""),
                // Not needed, the app is there.
                ("", "bin/code", ""),
            ],
        );
    }

    #[test]
    fn windows_programs_are_started_without_their_scripts() {
        let code = "@echo off\r\nset \"X=%~1\"\r\n\"%~dp0..\\Code.exe\" \"%~dp0..\\cli.js\" %*\r\n";
        check(
            Os::Windows,
            &["Programs", "Files/JetBrains", "Files"],
            &["shims", "clion/bin"],
            &[
                ("", "Programs/Microsoft VS Code/bin/code.cmd", code),
                ("vscode", "Programs/Microsoft VS Code/Code.exe", ""),
                (
                    "",
                    "Programs/Cursor/resources/app/bin/cursor.cmd",
                    r#""%~DP0..\..\..\Cursor.exe" "%~dp0..\out\cli.js" %*"#,
                ),
                ("cursor", "Programs/Cursor/Cursor.exe", ""),
                // Its program is not where it says.
                (
                    "trae",
                    "Programs/Trae/bin/trae.cmd",
                    r#""%~dp0..\Yok.exe" %*"#,
                ),
                ("zed", "Programs/Zed/bin/zed.exe", ""),
                ("", "Programs/Zed/zed.exe", ""),
                ("", "Files/JetBrains/PyCharm 2025.3/bin/pycharm64.exe", ""),
                (
                    "pycharm",
                    "Files/JetBrains/PyCharm 2026.1/bin/pycharm64.exe",
                    "",
                ),
                ("", "Files/JetBrains/PyCharm 2026.1/bin/pycharm.bat", ""),
                (
                    "",
                    "Toolbox/scripts/rider.cmd",
                    r#"start "" %w% "{tmp}/Rider/bin/rider64.exe" %a%"#,
                ),
                ("rider", "Rider/bin/rider64.exe", ""),
                // The way of the package manager Scoop.
                (
                    "",
                    "shims/codium.cmd",
                    r#"@"{tmp}/scoop/codium/bin/codium.cmd" %*"#,
                ),
                (
                    "",
                    "scoop/codium/bin/codium.cmd",
                    r#""%~dp0..\VSCodium.exe" "%~dp0..\cli.js" %*"#,
                ),
                ("vscodium", "scoop/codium/VSCodium.exe", ""),
                ("", "clion/bin/clion.bat", ""),
                ("clion", "clion/bin/clion64.exe", ""),
                // Not from JetBrains.
                ("", "shims/aqua.exe", ""),
                // Of two in one folder the one that needs no script.
                ("", "shims/devin-desktop.cmd", ""),
                ("devin", "shims/devin-desktop.exe", ""),
            ],
        );
    }

    #[test]
    fn linux_commands_scripts_and_archives_are_found() {
        check(
            Os::Linux,
            &["opt", "yok"],
            &["ev/bin", "yok", "usr/bin", "snap/bin"],
            &[
                ("vscode", "usr/bin/code", ""),
                ("zed", "usr/bin/zeditor", ""),
                ("idea", "snap/bin/intellij-idea-community", ""),
                ("pycharm", "ev/bin/pycharm.sh", ""),
                ("clion", "Toolbox/scripts/clion", ""),
                ("", "opt/clion-2022.1/bin/clion.sh", ""),
                ("", "opt/GoLand-2025.3.1/bin/goland.sh", ""),
                ("goland", "opt/GoLand-2026.1/bin/goland.sh", ""),
                ("", "opt/baska/bin/baska.sh", ""),
            ],
        );
    }

    #[test]
    fn programs_with_the_name_of_an_editor_are_left_out() {
        let ide = "resources/app/product.json";
        let named = |name: &str| format!(r#"{{"nameShort":"X","applicationName":"{name}"}}"#);
        for (id, command, near, text) in [
            // The daemon of OpenZFS.
            ("", "bin/zed", "etc/zed.rc", ""),
            ("zed", "bin/zed", "libexec/zed-editor", ""),
            ("zed", "bin/zed", "lib/zed/zed-editor", ""),
            ("", "bin/aqua", "readme.md", ""),
            ("aqua", "bin/aqua", "product-info.json", ""),
            ("", "bin/kiro", "readme.md", ""),
            ("kiro", "bin/kiro", ide, &named("kiro")),
            ("cursor", "resources/app/bin/cursor", ide, &named("cursor")),
            // Cursor as `code`, and VS Code built by others.
            ("", "resources/app/bin/code", ide, &named("cursor")),
            ("vscode", "bin/code", ide, &named("code-oss")),
            ("vscode", "bin/code", ide, "bozuk"),
        ] {
            let (dir, _) = command.rsplit_once('/').unwrap();
            check(
                Os::Linux,
                &[],
                &[dir],
                &[(id, command, ""), ("", near, text)],
            );
        }
        for (first, text) in [
            (false, "#!/bin/sh\nexit 1"),
            (
                false,
                "#!/bin/sh\n[ $1 = agent ] && cursor-agent || /opt/Cursor/resources/app/bin/cursor",
            ),
            (
                true,
                "#!/bin/sh\nexec electron /usr/share/cursor/resources/app/out/cli.js \"$@\"",
            ),
            (true, "#!/bin/sh\nexec ~/Cursor-2.1.AppImage \"$@\""),
            (true, "\x7fELF\x02\x01\x01\0AI\x02"),
            (false, "\x7fELF\x02\x01\x01\0\0\0\0resources/app"),
        ] {
            // The real one can come later on the PATH.
            let ids = if first {
                ["cursor", ""]
            } else {
                ["", "cursor"]
            };
            check(
                Os::Linux,
                &[],
                &["bin", "ide/bin"],
                &[
                    (ids[0], "bin/cursor", text),
                    (ids[1], "ide/bin/cursor", ""),
                    ("", "ide/resources/app/product.json", &named("cursor")),
                ],
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_command_can_be_a_link_into_the_app() {
        let tmp = Temp::new();
        let cursor = "Masa/Cursor.app/Contents/Resources/app";
        tmp.program("Masa/Zed.app/Contents/MacOS/cli", "");
        tmp.program(&format!("{cursor}/bin/code"), "");
        tmp.file(
            &format!("{cursor}/product.json"),
            r#"{"applicationName":"cursor"}"#,
        );
        // Without the permission to run it, it is no program.
        tmp.file("bin/trae", "");
        for (name, path) in [
            ("zed", "Masa/Zed.app/Contents/MacOS/cli"),
            ("code", &format!("{cursor}/bin/code")),
            ("cursor", &format!("{cursor}/bin/code")),
            ("codium", "silinen"),
        ] {
            std::os::unix::fs::symlink(tmp.0.join(path), tmp.0.join("bin").join(name)).unwrap();
        }
        let found = [("cursor", "bin/cursor", ""), ("zed", "bin/zed", "")];
        search(&tmp, Os::Mac, &["Applications"], &["bin"], &found);
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert_eq!(version("WebStorm 2026.10.1"), [2026, 10, 1]);
        assert!(version("WebStorm 2026.10") > version("WebStorm 2026.9.4"));
        assert_eq!(version("IntelliJ IDEA 2026.1 EAP"), [2026, 1]);
        assert_eq!(version("idea-IU-261.22158.277"), [261, 22158, 277]);
        assert!(version("WebStorm") > version("WebStorm 2099.9"));
        assert_eq!(version("X 99999999999.1"), []);
    }

    #[test]
    fn this_computer_can_be_searched() {
        let places = Places::here();
        assert!(!places.apps.is_empty());
        let mut dirs = places.apps.iter().chain(&places.toolbox);
        assert!(dirs.all(|dir| dir.is_absolute()));
        let mut order = KINDS.iter().map(|kind| kind.id);
        for editor in installed() {
            assert!(order.any(|id| id == editor.id), "{editor:?}");
            assert!(editor.program.is_absolute() && editor.program.exists());
        }
    }
}
