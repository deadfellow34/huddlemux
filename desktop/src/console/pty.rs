//! A program with a terminal of its own: a pseudo console of Windows, and elsewhere the
//! terminal of the core.
use std::{collections::BTreeMap, ffi::OsString, path::PathBuf};

#[cfg(windows)]
mod windows;
#[cfg(unix)]
pub(super) use huddlemux_core::pty::Session;
#[cfg(windows)]
pub(super) use windows::Session;

/// What runs in a terminal, and where.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Program {
    pub bin: PathBuf,
    pub args: Vec<OsString>,
    pub dir: PathBuf,
    /// What it runs cannot be seen from here: it is on another computer, or in WSL.
    pub blind: bool,
}
/// What programs ask to know which signs a terminal understands.
const OWN: [(&str, &str); 4] = [
    ("TERM", "xterm-256color"),
    ("COLORTERM", "truecolor"),
    ("TERM_PROGRAM", "Huddlemux"),
    ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION")),
];
/// Signs of the terminal or the assistant that this window was started from. A program would
/// take itself for one that runs there.
const FOREIGN: [&str; 14] = [
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "ITERM_SESSION_ID",
    "KITTY_WINDOW_ID",
    "LC_TERMINAL",
    "LC_TERMINAL_VERSION",
    "STY",
    "TERMCAP",
    "TERM_SESSION_ID",
    "TMUX",
    "TMUX_PANE",
    "VTE_VERSION",
    "WT_PROFILE_ID",
    "WT_SESSION",
];
/// The variables that a program gets, from those of this one.
fn vars(from: impl Iterator<Item = (OsString, OsString)>) -> BTreeMap<OsString, OsString> {
    let known = |name: &OsString| {
        let name = name.to_string_lossy();
        let is = |other: &str| match cfg!(windows) {
            true => name.eq_ignore_ascii_case(other),
            false => name == other,
        };
        FOREIGN.iter().any(|one| is(one)) || OWN.iter().any(|(one, _)| is(one))
    };
    let own = OWN.map(|(name, value)| (name.into(), value.into()));
    let mut all: BTreeMap<_, _> = from.filter(|(name, _)| !known(name)).collect();
    // A window that was not started from a shell knows no language, and then many programs
    // write no letter beyond ASCII.
    let speaks = ["LANG", "LC_ALL", "LC_CTYPE"].map(OsString::from);
    if cfg!(unix) && !speaks.iter().any(|name| all.contains_key(name)) {
        let words = match cfg!(target_os = "macos") {
            true => "en_US.UTF-8",
            false => "C.UTF-8",
        };
        all.insert("LANG".into(), words.into());
    }
    all.extend(own);
    // What a test types is no history of the user.
    if cfg!(test) {
        all.insert("HISTFILE".into(), "/dev/null".into());
    }
    all
}

/// Starts it. Whoever does has to read what it writes and to wait for its end.
#[cfg(unix)]
pub(super) fn open(p: &Program, columns: u16, rows: u16) -> Result<Session, String> {
    let mut cmd = std::process::Command::new(&p.bin);
    cmd.args(&p.args)
        .current_dir(&p.dir)
        .env_clear()
        .envs(vars(std::env::vars_os()));
    Session::start(cmd, columns, rows)
}
#[cfg(windows)]
pub(super) fn open(p: &Program, columns: u16, rows: u16) -> Result<Session, String> {
    Session::start(p, &vars(std::env::vars_os()), columns, rows)
}

/// One program of a terminal.
#[cfg(any(windows, test))]
#[derive(Clone, Debug)]
struct One {
    pid: u32,
    /// The one that started it.
    parent: u32,
    /// It has windows of its own.
    windowed: bool,
    /// Its file, in small letters.
    name: String,
}
/// Which of them end with the terminal. A program with windows was only started from here, as
/// an editor is with "code .", and may hold work that nobody has saved. It stays, and so does
/// what it has started itself. The `first` one is the terminal's own, whatever it is.
#[cfg(any(windows, test))]
fn doomed(all: &[One], first: u32) -> Vec<&One> {
    let find = |pid| all.iter().find(|one| one.pid == pid);
    let stays = |one: &One| {
        let mut now = Some(one);
        // Numbers are given again, so two may each claim to be the parent of the other.
        for _ in 0..all.len() {
            match now {
                Some(one) if one.pid == first => return false,
                Some(one) if one.windowed => return true,
                Some(one) => now = find(one.parent),
                None => return false,
            }
        }
        false
    };
    all.iter().filter(|one| !stays(one)).collect()
}
/// Whether something runs beside the shell. The bash of Git is two programs: a small one that
/// starts the real one and waits for it.
#[cfg(any(windows, test))]
fn works(all: &[One], first: u32) -> bool {
    const BASH: &str = "bash.exe";
    let begins = all.iter().any(|one| one.pid == first && one.name == BASH);
    let own = |one: &One| {
        let second = begins && one.parent == first && one.name == BASH;
        one.pid == first || second
    };
    doomed(all, first).into_iter().any(|one| !own(one))
}
/// Whether the file of a program says that it has windows and no console. None when that
/// cannot be read from its beginning.
#[cfg(any(windows, test))]
fn windowed(head: &[u8]) -> Option<bool> {
    let number = |at: usize, wide: usize| {
        let bytes = head.get(at..at.checked_add(wide)?)?;
        Some(bytes.iter().rev().fold(0, |sum, b| sum << 8 | *b as usize))
    };
    let start = number(0x3c, 4).filter(|_| head.starts_with(b"MZ"))?;
    let signed = head.get(start..)?.starts_with(b"PE\0\0");
    // Behind the sign (4) and the header of the file (20) the field stands in both kinds of
    // optional headers at the same place.
    let kind = number(start.checked_add(4 + 20 + 68)?, 2)?;
    signed.then_some(kind == 2)
}
/// The words of a command as one line, in the way in which programs of Windows take it apart
/// again.
#[cfg(any(windows, test))]
fn line(words: impl IntoIterator<Item = String>) -> String {
    let mut out = String::new();
    for word in words {
        if !out.is_empty() {
            out.push(' ')
        }
        let plain = !word.is_empty() && !word.contains([' ', '\t', '"']);
        if plain {
            out.push_str(&word);
            continue;
        }
        out.push('"');
        let mut slashes = 0;
        for c in word.chars() {
            match c {
                '\\' => slashes += 1,
                // Those before a quote count twice, and the quote needs one itself.
                '"' => {
                    out.extend(std::iter::repeat_n('\\', slashes + 1));
                    slashes = 0
                }
                _ => slashes = 0,
            }
            out.push(c)
        }
        out.extend(std::iter::repeat_n('\\', slashes));
        out.push('"')
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(pid: u32, parent: u32, windowed: bool, name: &str) -> One {
        One {
            pid,
            parent,
            windowed,
            name: name.into(),
        }
    }
    #[test]
    fn a_program_is_told_which_terminal_it_has() {
        let from = [
            ("TERM", "dumb"),
            ("TMUX", "/tmp/a"),
            ("HOME", "/ev"),
            ("LC_ALL", "tr_TR.UTF-8"),
        ];
        let from = from.map(|(name, value)| (name.into(), value.into()));
        let all = vars(from.into_iter());
        let is = |name: &str| all.get(&OsString::from(name)).and_then(|v| v.to_str());
        assert_eq!(is("TERM"), Some("xterm-256color"));
        assert_eq!(is("COLORTERM"), Some("truecolor"));
        assert_eq!((is("HOME"), is("TMUX")), (Some("/ev"), None));
        assert_eq!(is("LANG"), None);
        let none = vars(std::iter::empty());
        assert_eq!(none.contains_key(&OsString::from("LANG")), cfg!(unix));
    }
    #[test]
    fn an_editor_that_was_started_here_stays_with_all_it_has_started() {
        // A shell with a server, and an editor with two helpers.
        let all = [
            one(10, 1, false, "pwsh.exe"),
            one(11, 10, false, "npm.exe"),
            one(12, 11, false, "node.exe"),
            one(20, 10, true, "code.exe"),
            one(21, 20, true, "code.exe"),
            one(22, 21, false, "git.exe"),
        ];
        let ends = |all: &[One], first| -> Vec<u32> {
            let ends = doomed(all, first).into_iter();
            ends.map(|one| one.pid).collect()
        };
        assert_eq!(ends(&all, 10), [10, 11, 12]);
        assert!(works(&all, 10) && !works(&all[..1], 10));
        // Two that each claim to be the parent of the other.
        let ring = [one(1, 2, false, "a.exe"), one(2, 1, false, "b.exe")];
        assert_eq!(ends(&ring, 9), [1, 2]);
        assert!(ends(&[], 1).is_empty() && !works(&[], 1));
        // A shell whose file nobody could read.
        let all = [one(10, 1, true, "pwsh.exe"), one(11, 10, false, "git.exe")];
        assert_eq!(ends(&all, 10), [10, 11]);
    }
    #[test]
    fn the_bash_of_git_is_two_programs_and_no_work() {
        let all = [
            one(10, 1, false, "bash.exe"),
            one(11, 10, false, "bash.exe"),
            one(12, 11, false, "vim.exe"),
        ];
        assert!(!works(&all[..2], 10) && works(&all, 10));
        // Work of PowerShell in the background has the name of the shell too.
        let all = [
            one(10, 1, false, "pwsh.exe"),
            one(11, 10, false, "pwsh.exe"),
        ];
        assert!(works(&all, 10));
    }
    #[test]
    fn the_file_of_a_program_says_whether_it_has_windows() {
        let file = |kind: u8| {
            let mut head = vec![0; 256];
            head[..2].copy_from_slice(b"MZ");
            head[0x3c] = 0x80;
            head[0x80..0x84].copy_from_slice(b"PE\0\0");
            head[0x80 + 92] = kind;
            head
        };
        assert_eq!(windowed(&file(2)), Some(true));
        assert_eq!(windowed(&file(3)), Some(false));
        assert_eq!(windowed(&file(3)[..0x90]), None);
        assert_eq!(windowed(b"#!/bin/sh"), None);
        let mut far = file(2);
        far[0x3c..0x40].fill(0xff);
        assert_eq!(windowed(&far), None);
    }
    #[test]
    fn words_become_one_line_that_can_be_taken_apart_again() {
        let of = |words: &[&str]| line(words.iter().map(|w| w.to_string()));
        assert_eq!(of(&[r"C:\a b\x.exe", "-t", ""]), r#""C:\a b\x.exe" -t """#);
        assert_eq!(of(&[r#"a"b"#]), r#""a\"b""#);
        assert_eq!(of(&[r"C:\a b\"]), r#""C:\a b\\""#);
        assert_eq!(of(&[r#"x\" y"#]), r#""x\\\" y""#);
        assert_eq!(of(&[r"C:\a\"]), r"C:\a\");
    }
}
