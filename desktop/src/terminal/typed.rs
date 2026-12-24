//! A line that the user has typed, on its way to a terminal here or on another computer. It
//! goes there in letters and digits only, so nothing on the way reads a sign of it: neither
//! Windows Terminal, which takes a ";" for the end of an order and puts quotes around words
//! without a look at those in them, nor the shell of the account over there. The folder goes
//! the same way.
use huddlemux_core::picture::encode;

/// `cmd.exe` over there takes no longer line.
const MOST: usize = 8000;
const LONG: &str = "Komut terminal için çok uzun.";
/// The usual places of programs, for a shell that was not told of them, and letters beyond
/// ASCII, which most programs of a terminal refuse to start without.
const BEGIN: &str = r#"unset IFS
set +f
PATH=$PATH:/usr/local/bin:/opt/homebrew/bin:$HOME/.local/bin
if [ -z "$LC_ALL$LC_CTYPE$LANG" ]; then
case $(uname) in Darwin) LANG=en_US.UTF-8;; *) LANG=C.UTF-8;; esac
export LANG
fi
s=${SHELL:-/bin/sh}
"#;

fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    encode(bytes, &mut out);
    out
}
/// A script for any shell of Unix, without a sign that Windows Terminal would read.
fn carried(script: &str) -> String {
    let script = base64(script.as_bytes());
    // Without quotes the words would be taken apart and names of files be looked for.
    format!(
        "IFS= && set -f && eval $(echo {script}|base64 -d 2>/dev/null||echo {script}|base64 -D)"
    )
}
/// How PowerShell gets a line in one word.
pub(super) fn power(line: &str) -> [String; 6] {
    let wide: Vec<u8> = line.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [
        "-NoLogo".into(),
        "-NoExit".into(),
        // It refuses every script file until somebody allows them, also those of npm.
        "-ExecutionPolicy".into(),
        "RemoteSigned".into(),
        "-EncodedCommand".into(),
        base64(&wide),
    ]
}
/// For a bash on this computer, which stays open after the line.
#[cfg(any(windows, test))]
pub(super) fn bash(line: &str) -> String {
    carried(&format!(
        "unset IFS\nset +f\n{line}\nexec bash --login -i\n"
    ))
}
/// For the Linux on this computer.
#[cfg(any(windows, test))]
pub(super) fn linux(line: &str) -> String {
    carried(&format!("{BEGIN}{}\nexec \"$s\" -l\n", runs(line)))
}
/// The line in the shell of the account, with all that it knows. A shell gives its place to
/// the last program of a line, and nobody would take the terminal back from that: the shell
/// after it would end at once. So the last one is no program.
fn runs(line: &str) -> String {
    format!("\"$s\" -l -i -c {}", quoted(&format!("{line}\n:")))
}
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}
/// What the other computer is asked to do: a shell in the folder that stays open, after the
/// line if there is one. `shell` is the key of the one that was chosen over there. A folder
/// that is not there stops the line, which might do harm somewhere else.
pub(super) fn order(dir: &str, line: Option<&str>, shell: &str) -> Result<String, String> {
    let order = match dir.starts_with('/') {
        true => format!("sh -c '{}'", carried(&unix(dir, line, shell))),
        false => windows(dir, line, shell),
    };
    match order.len() <= MOST {
        true => Ok(order),
        false => Err(LONG.into()),
    }
}
fn unix(dir: &str, line: Option<&str>, shell: &str) -> String {
    let own = match shell {
        "zsh" | "bash" | "fish" | "sh" => format!("s=$(command -v {shell} || echo \"$s\")\n"),
        _ => String::new(),
    };
    let runs = line.map(|line| format!(" && {}", runs(line)));
    format!(
        "{BEGIN}{own}cd {}{}\nexec \"$s\" -l\n",
        quoted(dir),
        runs.unwrap_or_default()
    )
}
fn windows(dir: &str, line: Option<&str>, shell: &str) -> String {
    // PowerShell takes several signs for a quote, so the folder has none at all.
    let go = format!(
        "Set-Location -ErrorAction Stop -LiteralPath ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{}')))",
        base64(dir.as_bytes())
    );
    let script = match line {
        Some(line) => format!("{go}\n{line}"),
        None => go,
    };
    let program = if shell == "pwsh" {
        "pwsh"
    } else {
        "powershell"
    };
    format!("{program} {}", power(&script).join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_on_the_way_can_read_the_folder_or_the_line() {
        let plain = |c: char| c.is_ascii_alphanumeric() || " '&|$()+/=>-".contains(c);
        for dir in ["/iş/a b; 'c' $(x)", r"D:\11 EKİM ’C’; $(x)"] {
            for line in [None, Some(r#"echo "a; b" && ls 'c' | cat; vim %PATH%"#)] {
                let order = order(dir, line, "").unwrap();
                assert!(order.chars().all(plain), "{order}");
                // The two apostrophes of "sh -c".
                assert!([0, 2].contains(&order.matches('\'').count()));
            }
        }
        assert!(order("/a", Some(&"a".repeat(9000)), "").is_err());
    }
    #[test]
    fn powershell_gets_folder_and_line_whole() {
        let order = windows(r"D:\İş ’a’", Some("echo “a”; btop"), "pwsh");
        let words: Vec<_> = order.split(' ').collect();
        assert_eq!(words[..2], ["pwsh", "-NoLogo"]);
        assert_eq!((words.len(), words[5]), (7, "-EncodedCommand"));
        let script = base64_of(words[6]);
        let wide = script.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let script = String::from_utf16(&wide.collect::<Vec<_>>()).unwrap();
        let (go, line) = script.split_once('\n').unwrap();
        assert_eq!(line, "echo “a”; btop");
        let dir = go.split('\'').nth(1).unwrap();
        assert_eq!(base64_of(dir), r"D:\İş ’a’".as_bytes());
        assert!(windows("D:/", None, "cmd").starts_with("powershell -NoLogo"));
    }
    fn base64_of(text: &str) -> Vec<u8> {
        const SIGNS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let (mut out, mut bits, mut n) = (Vec::new(), 0u32, 0);
        for sign in text.bytes().filter(|b| *b != b'=') {
            bits = bits << 6 | SIGNS.iter().position(|s| *s == sign).unwrap() as u32;
            n += 6;
            if n >= 8 {
                n -= 8;
                out.push((bits >> n) as u8);
            }
        }
        out
    }
    /// No terminal is needed to see where the line runs and what it is.
    #[cfg(unix)]
    #[test]
    fn every_shell_runs_the_line_in_the_folder_and_stays() {
        use std::{
            fs,
            process::{Command, Stdio},
        };
        let home = std::env::temp_dir().join(format!("ortak-typed-{}", std::process::id()));
        let dir = home.join("a b;  'c' * $(x)");
        fs::create_dir_all(&dir).unwrap();
        fs::write(home.join("nerede"), "").unwrap();
        let line = r#"printf '%s|' "a;  b" 'c'"'"'d' "$((1+1))" * ; pwd"#;
        let run = |outer: &str, own: &str, order: &str| {
            let mut cmd = Command::new(outer);
            cmd.args(["-c", order]).current_dir("/").env_clear();
            cmd.env("PATH", "/usr/bin:/bin").env("HOME", &home);
            cmd.env("SHELL", own).stdin(Stdio::null());
            let out = cmd.output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let shells = ["/bin/sh", "/bin/bash", "/bin/zsh", "/bin/dash"];
        let shells = shells
            .into_iter()
            .filter(|s| std::path::Path::new(s).is_file());
        fs::write(dir.join("dosya"), "").unwrap();
        for shell in shells {
            let at = dir.to_str().unwrap();
            let told = run(shell, shell, &order(at, Some(line), "").unwrap());
            let place = "a b;  'c' * $(x)";
            assert!(told.contains("a;  b|c'd|2|dosya|"), "{shell}: {told}");
            assert!(told.trim_end().ends_with(place), "{shell}: {told}");
            let told = run("/bin/sh", shell, &order(at, Some(line), "sh").unwrap());
            assert!(told.contains("a;  b|c'd|2|dosya|"), "{shell}: {told}");
            // Not anywhere else.
            let told = run(shell, shell, &order("/yok/yok", Some(line), "").unwrap());
            assert!(!told.contains("a;  b"), "{shell}: {told}");
            for own in [bash(line), linux(line)] {
                let told = run(shell, shell, &own);
                assert!(told.contains("a;  b|c'd|2|"), "{shell}: {told}");
            }
        }
        fs::remove_dir_all(home).unwrap();
    }
}
