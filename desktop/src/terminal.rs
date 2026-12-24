//! A terminal in the folder of the project, with the command that goes on with a chat there,
//! with a line of the user, or to sign in to a program. For a chat over SSH it stands on the
//! other computer. Only Windows has it, elsewhere the commands are copied.
use crate::{
    app::{App, Msg, blocking},
    kit::{Look, press, tip},
    platform,
    toast::Toast,
    view::El,
};
use huddlemux_core::{
    connection::Connection,
    discovery::{self, Entry},
    model::Provider,
};
use iced::{Task, widget::tooltip::Position};
use std::path::{Path, PathBuf};
#[cfg(test)]
mod tests;
mod typed;

pub const HERE: &str = "Terminalde aç";
pub const RESUME: &str = "Sohbeti terminalde sürdür";
/// Longer names than this are not ours.
const WORD: usize = 260;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// In the folder of the project.
    Here,
    /// Goes on with this chat in the program of its assistant.
    Resume,
    /// Signs in to a program with this command of it.
    Login(Connection, &'static str),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Terminal(act)
    }
}
/// What runs in it.
#[derive(Debug, PartialEq)]
enum Run {
    /// A command of ours, and whose program it is.
    Ours(String, Provider),
    /// A line of the user, which a shell reads as it stands.
    Typed(String),
}
/// Where it opens.
#[derive(Debug, PartialEq)]
enum Seat {
    Here(PathBuf, Option<Run>),
    /// OpenSSH, and what it is given.
    There(PathBuf, Vec<String>),
}
/// Whether this computer can open one from here.
pub const fn offered() -> bool {
    cfg!(any(windows, test, feature = "visual-test"))
}

/// One way to a terminal: a program and what it is given.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq)]
struct Way {
    bin: PathBuf,
    args: Vec<std::ffi::OsString>,
    /// It is a program of the console and needs a window of its own.
    console: bool,
}
/// The shell with a line of the user in it. None where `usual_ways` does it.
#[cfg(any(windows, test))]
fn typed_args(id: &str, line: &str) -> Option<Vec<std::ffi::OsString>> {
    let own = |words: &[&str]| words.iter().map(Into::into).collect();
    Some(match id {
        "pwsh" | "powershell" => typed::power(line).map(Into::into).into(),
        "bash" => own(&["--login", "-i", "-c", &typed::bash(line)]),
        "wsl" => own(&["-e", "sh", "-c", &typed::linux(line)]),
        _ => return None,
    })
}
/// What the shell that the user chose is given. None where it cannot take the line: a
/// program of Windows is not found by a Linux.
#[cfg(any(windows, test))]
fn own_args(id: &str, line: Option<&str>) -> Option<Vec<std::ffi::OsString>> {
    let Some(line) = line else {
        return Some(match id {
            "bash" => vec!["--login".into(), "-i".into()],
            _ => Vec::new(),
        });
    };
    Some(match id {
        // It refuses every script file until somebody allows them, also those of npm.
        "pwsh" | "powershell" => {
            let how = ["-NoExit", "-ExecutionPolicy", "RemoteSigned", "-Command"];
            how.map(Into::into)
                .into_iter()
                .chain([line.into()])
                .collect()
        }
        "bash" => {
            let line = line.replace('\\', "/");
            let line = format!("{line}; exec bash --login -i");
            vec!["--login".into(), "-i".into(), "-c".into(), line.into()]
        }
        _ => return None,
    })
}
/// The best way first; Windows 10 may have no Windows Terminal. `own` is the shell that the
/// user chose, by its key and its place.
#[cfg(any(windows, test))]
fn ways(
    alias: Option<PathBuf>,
    system: &Path,
    dir: &Path,
    line: Option<&str>,
    own: Option<(&str, &Path)>,
) -> Vec<Way> {
    let own = own.and_then(|(id, bin)| Some((bin, own_args(id, line)?)));
    let first = own.map(|(bin, args)| both(alias.clone(), dir, bin, args));
    let usual = usual_ways(alias, system, dir, line);
    first.into_iter().flatten().chain(usual).collect()
}
/// A program in Windows Terminal, and without it.
#[cfg(any(windows, test))]
fn both(alias: Option<PathBuf>, dir: &Path, bin: &Path, args: Vec<std::ffi::OsString>) -> Vec<Way> {
    let tab = alias.map(|alias| {
        let words = args.iter().map(|arg| escaped(&arg.to_string_lossy()));
        let place = escaped(&dir.to_string_lossy());
        // Without the name of the order it would take the "-F" of OpenSSH for its own.
        let head = ["new-tab".into(), "-d".into(), place, bin.to_owned().into()];
        Way {
            bin: alias,
            args: head.into_iter().chain(words).collect(),
            console: false,
        }
    });
    let console = Way {
        bin: bin.to_owned(),
        args,
        console: true,
    };
    tab.into_iter().chain([console]).collect()
}
/// The same for a line of the user. The shell that reads it is the one of "Komut satırı".
#[cfg(any(windows, test))]
fn typed_ways(
    alias: Option<PathBuf>,
    system: &Path,
    dir: &Path,
    line: &str,
    (id, bin): (&str, &Path),
) -> Vec<Way> {
    match typed_args(id, line) {
        Some(args) => both(alias, dir, bin, args),
        None => usual_ways(alias, system, dir, Some(line)),
    }
}
/// Windows Terminal takes a ";" for the end of an order, also inside of a name.
#[cfg(any(windows, test))]
fn escaped(word: &str) -> std::ffi::OsString {
    word.replace(';', "\\;").into()
}
#[cfg(any(windows, test))]
fn usual_ways(alias: Option<PathBuf>, system: &Path, dir: &Path, line: Option<&str>) -> Vec<Way> {
    let shell = system.join("cmd.exe");
    // A program of the same name in the project must not run instead.
    let line = line.map(|line| format!("set NoDefaultCurrentDirectoryInExePath=1&{line}"));
    let run = line.map(|line| ["/k".into(), line.into()]);
    let mut all = Vec::new();
    if let Some(bin) = alias {
        let mut args = vec!["-d".into(), escaped(&dir.to_string_lossy())];
        if let Some(run) = &run {
            let words = run.iter().map(|word: &std::ffi::OsString| {
                // What the user has typed may hold one.
                escaped(&word.to_string_lossy())
            });
            args.push(shell.clone().into());
            args.extend(words)
        }
        all.push(Way {
            bin,
            args,
            console: false,
        })
    }
    if run.is_none() {
        all.push(Way {
            bin: ["WindowsPowerShell", "v1.0", "powershell.exe"]
                .iter()
                .fold(system.to_owned(), |path, part| path.join(part)),
            args: Vec::new(),
            console: true,
        })
    }
    all.push(Way {
        bin: shell,
        args: run.map_or(Vec::new(), Vec::from),
        console: true,
    });
    all
}
/// No sign that a shell or the terminal reads in its own way.
fn plain(word: &str) -> bool {
    let fits = |c: char| c.is_alphanumeric() || "\\/:._-~".contains(c);
    !word.is_empty() && word.len() <= WORD && word.chars().all(fits)
}
/// The command with the program that Ortak itself uses in front, if its place
/// can be written without quotes. It need not be in the PATH then.
fn spelled(line: &str, program: Option<&Path>) -> Option<String> {
    let mut words: Vec<_> = line.split(' ').collect();
    let place = program.and_then(Path::to_str).filter(|p| plain(p));
    if let Some(first) = words.first_mut() {
        *first = place.unwrap_or(first)
    }
    words
        .iter()
        .all(|word| plain(word))
        .then(|| words.join(" "))
}
/// Without the `\\?\` that some logs put in front of a folder: no shell starts there.
fn usual(dir: PathBuf) -> PathBuf {
    let rest = dir.to_str().and_then(|dir| dir.strip_prefix(r"\\?\"));
    let rest = rest.filter(|rest| !rest.starts_with("UNC"));
    rest.map(PathBuf::from).unwrap_or(dir)
}
/// Runs on a worker.
fn open(seat: Seat) -> Result<(), String> {
    let (dir, run) = match seat {
        Seat::There(bin, args) => return start_far(&bin, &args),
        Seat::Here(dir, run) => (dir, run),
    };
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("Klasör bulunamadı.".into());
    }
    let dir: PathBuf = usual(dir).components().collect();
    let line = match run {
        Some(Run::Typed(line)) => return start_typed(&dir, &line),
        Some(Run::Ours(line, provider)) => {
            let found = discovery::resolve(provider, &dir).ok();
            let own = found.filter(|spec| spec.entry == Entry::Native);
            let line = spelled(&line, own.as_ref().map(|spec| spec.exe.as_path()));
            Some(line.ok_or("Bu komut terminalde açılamıyor. Kopyalayıp kendin çalıştır.")?)
        }
        None => None,
    };
    start(&dir, line.as_deref())
}
/// Windows Terminal, if it is here, and the folder with the programs of Windows.
#[cfg(windows)]
fn places() -> Result<(Option<PathBuf>, PathBuf), String> {
    use std::env;
    let root = env::var_os("SystemRoot").ok_or("Windows yolu bulunamadı.")?;
    // It is no file that can be read, only a name that Windows can start.
    let alias = env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Microsoft\\WindowsApps\\wt.exe"))
        .filter(|alias| alias.symlink_metadata().is_ok());
    Ok((alias, PathBuf::from(root).join("System32")))
}
/// The first way that opens.
#[cfg(windows)]
fn go(ways: Vec<Way>, dir: &Path) -> Result<(), String> {
    use std::{os::windows::process::CommandExt, process::Command};
    const NEW_CONSOLE: u32 = 0x10;
    let opens = |way: Way| {
        let mut cmd = Command::new(&way.bin);
        cmd.current_dir(dir);
        match &way.args[..] {
            // It knows no sign before a quote, and takes the outer ones away itself.
            [how, line] if way.console && how == "/k" => {
                cmd.raw_arg("/k")
                    .raw_arg(format!("\"{}\"", line.to_string_lossy()));
            }
            args => {
                cmd.args(args);
            }
        }
        if way.console {
            cmd.creation_flags(NEW_CONSOLE);
        }
        cmd.spawn().is_ok()
    };
    match ways.into_iter().any(opens) {
        true => Ok(()),
        false => Err("Terminal açılamadı.".into()),
    }
}
#[cfg(windows)]
fn start(dir: &Path, line: Option<&str>) -> Result<(), String> {
    let (alias, system) = places()?;
    let own = huddlemux_core::jobs::shells::chosen();
    let own = own.as_ref().map(|shell| (shell.id, shell.exe.as_path()));
    go(ways(alias, &system, dir, line, own), dir)
}
#[cfg(windows)]
fn start_typed(dir: &Path, line: &str) -> Result<(), String> {
    let (alias, system) = places()?;
    let own = huddlemux_core::jobs::shell_reader().ok_or("PowerShell bulunamadı.")?;
    let own = (own.id, own.exe.as_path());
    go(typed_ways(alias, &system, dir, line, own), dir)
}
#[cfg(windows)]
fn start_far(bin: &Path, args: &[String]) -> Result<(), String> {
    let (alias, system) = places()?;
    let dir = platform::home().unwrap_or(system);
    let args = args.iter().map(Into::into).collect();
    go(both(alias, &dir, bin, args), &dir)
}
#[cfg(not(windows))]
const ONLY: &str = "Terminal buradan yalnızca Windows’ta açılıyor.";
#[cfg(not(windows))]
fn start_typed(_: &Path, _: &str) -> Result<(), String> {
    Err(ONLY.into())
}
#[cfg(not(windows))]
fn start_far(_: &Path, _: &[String]) -> Result<(), String> {
    Err(ONLY.into())
}
#[cfg(not(windows))]
fn start(_: &Path, _: Option<&str>) -> Result<(), String> {
    Err(ONLY.into())
}
/// The first reason that holds.
fn first<const N: usize>(reasons: [(bool, &'static str); N]) -> Option<&'static str> {
    let found = reasons.into_iter().find(|(holds, _)| *holds);
    found.map(|(_, why)| why)
}

impl App {
    /// Why no terminal can be opened in the folder of the project.
    pub(crate) fn no_terminal(&self) -> Option<&'static str> {
        let t = self.current();
        let far = t.ssh.is_some();
        let reasons = [
            (!offered(), "Yalnızca Windows’ta var"),
            (far && self.ssh_link().is_none(), "Önce bağlan"),
            (!far && t.chat.cwd.as_os_str().is_empty(), "Önce klasör aç"),
        ];
        first(reasons)
    }
    /// The same for going on with the chat there.
    pub(crate) fn no_resume(&self) -> Option<&'static str> {
        let t = self.current();
        let known = matches!(t.chat.connection, Connection::Codex | Connection::Claude);
        let reasons = [
            (!known, "Bu asistanda yok"),
            (self.resume().is_none(), "Sohbet henüz boş"),
            (t.busy || t.waiting(), "Yanıt sürüyor"),
            (t.runs_there(), "Zaten terminalde çalışıyor"),
        ];
        self.no_terminal().or_else(|| first(reasons))
    }
    pub(crate) fn terminal(&mut self, act: Act) -> Task<Msg> {
        let refused = match act {
            Act::Here => self.no_terminal(),
            Act::Resume => self.no_resume(),
            Act::Login(..) => None,
        };
        if let Some(why) = refused {
            return self.toast(Toast::error(format!("{why}.")));
        }
        let seat = match act {
            Act::Here => self.terminal_seat(None),
            Act::Resume => {
                let provider = self.current().chat.connection.provider();
                self.terminal_seat(self.resume().map(|line| Run::Ours(line, provider)))
            }
            // To sign in belongs to no project.
            Act::Login(conn, line) => {
                let home = platform::home();
                let home = home.unwrap_or_else(|| self.current().chat.cwd.clone());
                let run = Run::Ours(line.to_owned(), conn.provider());
                Ok(Seat::Here(home, Some(run)))
            }
        };
        blocking(
            move || seat.and_then(open),
            |done| match done {
                Ok(()) => Msg::Seen,
                Err(e) => Msg::Say(Toast::error(e)),
            },
        )
    }
    /// Opens one with a line that the user has typed.
    pub(crate) fn terminal_runs(
        &self,
        line: String,
        done: impl Fn(Result<(), String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let seat = match line.chars().any(char::is_control) {
            true => Err("Komut tek satır olmalı.".into()),
            false => self.terminal_seat(Some(Run::Typed(line))),
        };
        blocking(move || seat.and_then(open), done)
    }
    /// Where the open chat has its terminal.
    fn terminal_seat(&self, run: Option<Run>) -> Result<Seat, String> {
        if self.current().ssh.is_none() {
            return Ok(Seat::Here(self.current().chat.cwd.clone(), run));
        }
        let link = self.ssh_link().ok_or("Önce bağlan.")?;
        let line = run.as_ref().map(|run| match run {
            Run::Ours(line, _) | Run::Typed(line) => line.as_str(),
        });
        let shell = self.shell_of(&link.computer());
        let order = typed::order(&link.place(), line, shell)?;
        let (bin, args) = link.profile.seat(&order)?;
        Ok(Seat::There(bin, args))
    }
    /// The button under the command that goes on with the chat.
    pub(crate) fn resume_button(&self) -> Option<El<'_>> {
        if !offered() {
            return None;
        }
        let why = self.no_resume();
        let msg = why.is_none().then_some(Act::Resume.into());
        let face = press("Terminalde sürdür", Look::Outline, msg);
        let hint = match why {
            Some(why) => why.to_owned(),
            None if self.current().ssh.is_some() => "Uzak bilgisayarda bir terminal açar ve komutu çalıştırır.\nOrada yazdıkların burada da görünür.".into(),
            None => "Bu klasörde bir terminal açar ve komutu çalıştırır.\nOrada yazdıkların burada da görünür.".into(),
        };
        Some(tip(face, hint, Position::Top))
    }
}
