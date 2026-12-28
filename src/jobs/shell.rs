//! A line that begins with "!" is given to a shell, so pipes, variables and redirections
//! work. The user sees the whole line before it runs, as with every other command.
use super::{Plan, beside, starts};
use crate::json::quote;
use std::{
    env,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub mod choice;

/// Before the line of a shell.
pub const SIGN: char = '!';
/// The name of the shell of this computer.
pub const NAME: &str = if cfg!(windows) { "PowerShell" } else { "kabuk" };
/// PowerShell writes in the code page of the console, which loses letters, and draws the
/// progress of its commands into the output.
const BEFORE: &str = "try{[Console]::OutputEncoding=New-Object Text.UTF8Encoding $false}catch{};$ProgressPreference='SilentlyContinue';";

/// The shell of this computer: the newer PowerShell when there is one, else the one that
/// comes with Windows.
fn find(windows: bool) -> Option<PathBuf> {
    if !windows {
        return Some("/bin/sh".into()).filter(|p: &PathBuf| p.is_file());
    }
    let path = env::var_os("PATH").unwrap_or_default();
    let newer = env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join("pwsh.exe"));
    let own = PathBuf::from(env::var_os("SystemRoot")?);
    let own = own.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    newer.chain([own]).find(|p| starts(p, true))
}
/// The PowerShell that comes with Windows. The newer one is `pwsh.exe`.
fn older(exe: &Path) -> bool {
    let name = exe.file_name().unwrap_or_default();
    name.eq_ignore_ascii_case("powershell.exe")
}
/// The shell that reads a line with a sign: the chosen one, or else the usual one.
pub fn reader() -> Option<choice::Shell> {
    choice::chosen().or_else(|| {
        let exe = find(cfg!(windows))?;
        let (id, name) = match (cfg!(windows), older(&exe)) {
            (false, _) => ("sh", "sh"),
            (_, true) => ("powershell", "Windows PowerShell"),
            (_, false) => ("pwsh", "PowerShell 7"),
        };
        Some(choice::Shell { id, name, exe })
    })
}
/// Why this shell does not understand the line at all.
fn unknown(exe: &Path, line: &str) -> Option<&'static str> {
    if !older(exe) {
        return None;
    }
    let mut quoted = None;
    let mut signs = line.chars().peekable();
    while let Some(c) = signs.next() {
        match (c, quoted) {
            // The next letter is only a letter.
            ('`', None | Some('"')) => drop(signs.next()),
            (c, Some(end)) if c == end => quoted = None,
            ('\'' | '"', None) => quoted = Some(c),
            ('&' | '|', None) if signs.peek() == Some(&c) => {
                return Some(
                    "Bu bilgisayardaki PowerShell 5.1 && ve || işaretlerini tanımaz. “a && b” yerine “a; if ($?) { b }” yaz ya da PowerShell 7 kur.",
                );
            }
            _ => {}
        }
    }
    None
}
/// The same for the shell of this computer. The card of a command asks with every frame.
pub fn refuses(line: &str) -> Option<&'static str> {
    static SHELL: OnceLock<Option<PathBuf>> = OnceLock::new();
    match choice::now() {
        Some("powershell") => return unknown(Path::new("powershell.exe"), line),
        Some(_) => return None,
        None => {}
    }
    unknown(SHELL.get_or_init(|| find(cfg!(windows))).as_ref()?, line)
}
/// The name of the program and what it is given. `id` is the shell that was chosen.
fn args(exe: &Path, line: &str, id: Option<&str>, windows: bool) -> Vec<String> {
    let name = exe.file_name().unwrap_or_default().to_string_lossy();
    let mut all = vec![name.into_owned()];
    let own = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    match id {
        // Its own code page loses letters. The rest is given as it stands, see `raw`.
        Some("cmd") => {
            all.extend(own(&["/d", "/s", "/c"]));
            all.push(format!("chcp 65001>nul & {line}"))
        }
        // With `--` the shell of the distribution would read the line first and fill in `$1`.
        Some("wsl") => all.extend(own(&["-e", "sh", "-c", line])),
        Some("bash") => all.extend(own(&["-c", line])),
        _ if windows => {
            all.extend(own(&["-NoLogo", "-NoProfile"]));
            // It refuses every script file until somebody allows them, also those that npm
            // puts beside its programs. This holds for the one line that the user has
            // confirmed.
            if older(exe) {
                all.extend(own(&["-ExecutionPolicy", "RemoteSigned"]))
            }
            all.push("-Command".into());
            all.push(format!("{BEFORE}{line}"));
        }
        _ => all.extend(own(&["-c", line])),
    }
    all
}
pub(super) fn plan(dir: &Path, line: &str) -> Result<Plan, String> {
    let line = line.trim();
    if line.is_empty() {
        return Err("Ünlemden sonra çalışacak satırı yaz.".into());
    }
    if line.chars().any(char::is_control) {
        return Err("Komut tek satır olmalı.".into());
    }
    let own = choice::chosen();
    let id = own.as_ref().map(|shell| shell.id);
    let exe = own.map(|shell| shell.exe).or_else(|| find(cfg!(windows)));
    let exe = exe.ok_or_else(|| format!("{NAME} bulunamadı."))?;
    if let Some(why) = unknown(&exe, line) {
        return Err(why.into());
    }
    let args = args(&exe, line, id, cfg!(windows));
    let argv = args.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
    let detail = format!(
        r#"{{"program":{},"cwd":{},"argv":[{argv}],"writes":[]}}"#,
        quote(&exe.to_string_lossy()),
        quote(&dir.to_string_lossy())
    );
    if detail.len() > 8192 {
        return Err("Komut önizlemesi 8 KiB sınırını geçti.".into());
    }
    Ok(Plan {
        targets: Vec::new(),
        exe,
        dir: dir.into(),
        more: beside(dir),
        raw: id == Some("cmd"),
        args,
        line: format!("{SIGN}{line}"),
        detail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_with_a_sign_goes_to_the_shell_as_it_stands() {
        let line = r#"git log --oneline | Select-String "hata" > $env:TEMP\a.txt"#;
        let all = args(Path::new("C:/x/pwsh.exe"), line, None, true);
        assert_eq!(all[..4], ["pwsh.exe", "-NoLogo", "-NoProfile", "-Command"]);
        assert!(all[4].ends_with(&format!(";{line}")) && all.len() == 5);
        assert_eq!(
            args(Path::new("/bin/sh"), line, None, false),
            ["sh", "-c", line]
        );
        for wrong in ["!", "!  ", "!a\nb"] {
            assert!(Plan::new(&env::temp_dir(), wrong).is_err(), "{wrong:?}");
        }
    }
    #[test]
    fn the_powershell_of_windows_runs_scripts_of_npm_and_names_what_it_does_not_know() {
        let old = Path::new("C:/x/PowerShell.exe");
        let all = args(old, "npm test", None, true);
        let how = ["-NoProfile", "-ExecutionPolicy", "RemoteSigned", "-Command"];
        assert_eq!(all[2..6], how);
        assert!(all[6].ends_with(";npm test") && all.len() == 7);
        for line in ["npm ci && npm run build", "a || b", r#"echo "a" && b"#] {
            assert!(unknown(old, line).is_some(), "{line}");
            assert!(unknown(Path::new("C:/x/pwsh.exe"), line).is_none());
        }
        let known = [
            r#"echo "a && b""#,
            "echo 'a || b'",
            "git log | Select-String x",
            "& a.exe",
        ];
        for line in known {
            assert!(unknown(old, line).is_none(), "{line}");
        }
    }
    #[test]
    fn every_shell_gets_the_line_in_its_own_way() {
        let of = |exe: &str, id| args(Path::new(exe), "a && b", Some(id), true);
        let cmd = of("C:/x/cmd.exe", "cmd");
        let line = "chcp 65001>nul & a && b";
        assert_eq!(cmd, ["cmd.exe", "/d", "/s", "/c", line]);
        assert_eq!(of("C:/x/bash.exe", "bash"), ["bash.exe", "-c", "a && b"]);
        let wsl = ["wsl.exe", "-e", "sh", "-c", "a && b"];
        assert_eq!(of("C:/x/wsl.exe", "wsl"), wsl);
        assert_eq!(of("C:/x/pwsh.exe", "pwsh")[..2], ["pwsh.exe", "-NoLogo"]);
    }
    #[cfg(unix)]
    #[test]
    fn the_chosen_shell_runs_the_line() {
        choice::tests::at("runs", || {
            let program = |line: &str| Plan::new(&env::temp_dir(), line).unwrap().exe;
            assert_eq!(program("!ls"), Path::new("/bin/sh"));
            assert_eq!(reader().unwrap().exe, Path::new("/bin/sh"));
            choice::choose("bash").unwrap();
            assert!(program("!ls").ends_with("bash"));
            assert!(!program("ls").ends_with("bash"));
            assert_eq!(reader().unwrap().id, "bash");
        })
    }
    #[cfg(unix)]
    #[test]
    fn pipes_and_variables_work_and_the_line_is_listed_as_typed() {
        let mut jobs = super::super::Jobs::default();
        let plan = Plan::new(
            &env::temp_dir(),
            "! A=üç; printf 'bir\\niki\\n' | grep k; echo $A",
        );
        let plan = plan.unwrap();
        assert!(plan.shell() && !Plan::new(&env::temp_dir(), "ls").unwrap().shell());
        jobs.run(plan).unwrap();
        for _ in 0..500 {
            jobs.poll();
            if jobs.running() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(jobs.jobs[0].text().trim(), "iki\nüç");
        let brief = jobs.jobs[0].brief();
        assert!(brief.line.starts_with("!A=üç") && brief.title.starts_with("A=üç"));
    }
}
