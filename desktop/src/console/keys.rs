//! Which lines wait for keys and draw on a whole screen. The console has neither, so they
//! go to a terminal.

/// They fill a screen, or ask for something that nobody else may read.
const SCREEN: &[&str] = &[
    "atop",
    "bashtop",
    "bpytop",
    "btop",
    "byobu",
    "emacs",
    "fzf",
    "gitui",
    "glances",
    "helix",
    "htop",
    "hx",
    "iftop",
    "iotop",
    "joe",
    "k9s",
    "lazydocker",
    "lazygit",
    "lf",
    "mc",
    "micro",
    "nano",
    "ncdu",
    "nethogs",
    "nmtui",
    "nnn",
    "nvim",
    "nvtop",
    "passwd",
    "pico",
    "ranger",
    "ssh-copy-id",
    "tig",
    "top",
    "vi",
    "vim",
    "watch",
    "yazi",
];
/// They talk with a person as long as nothing else is said to them.
const TALK: &[&str] = &[
    "agy",
    "bash",
    "claude",
    "cmd",
    "codex",
    "fish",
    "gemini",
    "ghci",
    "irb",
    "lua",
    "mongosh",
    "mysql",
    "node",
    "opencode",
    "powershell",
    "psql",
    "pwsh",
    "py",
    "python",
    "python3",
    "redis-cli",
    "screen",
    "sh",
    "sqlite3",
    "tmux",
    "zellij",
    "zsh",
];
/// They only lead to the program that is meant.
const BEFORE: &[&str] = &["&", "command", "env", "exec", "sudo", "time"];
/// With one of these nothing is drawn.
const QUIET: &[&str] = &["--version", "--help", "-V", "-h", "--headless", "--batch"];
/// How programs say that they have no terminal.
const MISSED: &[&str] = &[
    "a terminal is required",
    "error opening terminal",
    "failed tty get",
    "inappropriate ioctl for device",
    "interactive shell",
    "interactive terminal",
    "no tty",
    "not a terminal",
    "not a tty",
    "not from a terminal",
    "open terminal failed",
    "requires a terminal",
    "stdin isn't a terminal",
    "terminal is dumb",
    "the input device is not a tty",
];

/// The commands of a line, each with whether it reads what another one writes. Signs in
/// quotes are only letters.
fn commands(line: &str) -> Vec<(String, bool)> {
    let (mut all, mut quote, mut fed) = (Vec::new(), None, false);
    let mut now = String::new();
    let mut signs = line.chars().peekable();
    while let Some(c) = signs.next() {
        match (c, quote) {
            (c, Some(end)) if c == end => quote = None,
            ('\'' | '"', None) => quote = Some(c),
            (';' | '|' | '&', None) => {
                let twice = signs.next_if_eq(&c).is_some();
                // PowerShell has one in front of a program.
                if c == '&' && !twice && now.trim().is_empty() {
                    continue;
                }
                let pipe = c == '|' && !twice;
                // Its screen would be the next program.
                if !pipe {
                    all.push((std::mem::take(&mut now), fed))
                }
                now.clear();
                fed = pipe;
                continue;
            }
            _ => {}
        }
        now.push(c)
    }
    all.push((now, fed));
    all
}
/// The name of a program without its place, as it is written in the lists.
fn name(word: &str) -> String {
    let word = word.trim_matches(['"', '\'']);
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_ascii_lowercase();
    let short = [".exe", ".cmd"]
        .iter()
        .find_map(|end| name.strip_suffix(end));
    short.map(str::to_owned).unwrap_or(name)
}
fn draws(command: &str, fed: bool) -> bool {
    let set = |word: &&str| word.contains('=') && !word.starts_with(['-', '=', '\'', '"']);
    let mut words = command.split_whitespace().peekable();
    let mut led = false;
    let program = loop {
        let Some(word) = words.next() else {
            return false;
        };
        // "sudo -E htop"
        if set(&word) || led && word.starts_with('-') {
            continue;
        }
        let name = name(word);
        if !BEFORE.contains(&name.as_str()) {
            break name;
        }
        led = true
    };
    let rest: Vec<_> = words.collect();
    let has = |start: &str| rest.iter().any(|word| word.starts_with(start));
    if rest.iter().any(|word| QUIET.contains(word)) {
        return false;
    }
    match program.as_str() {
        // These print one page after the other.
        "top" => !has("-b") && !has("-l"),
        // With a command it prints what that prints.
        "ssh" => rest.iter().filter(|word| !word.starts_with('-')).count() == 1,
        "tmux" if !rest.is_empty() => match rest[0] {
            "a" | "at" | "attach" | "attach-session" => true,
            "new" | "new-session" => !has("-d"),
            _ => false,
        },
        name if SCREEN.contains(&name) => true,
        name => TALK.contains(&name) && rest.is_empty() && !fed,
    }
}
/// Whether a line needs a terminal, as far as its words tell.
pub(super) fn wanted(line: &str) -> bool {
    commands(line)
        .iter()
        .any(|(command, fed)| draws(command, *fed))
}
/// Whether a program has said that it needed one.
pub(super) fn missed(output: &str) -> bool {
    let mut last = output.lines().rev().take(20);
    last.any(|line| {
        let line = line.to_ascii_lowercase();
        MISSED.iter().any(|words| line.contains(words))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_with_a_screen_go_to_a_terminal() {
        for line in [
            "btop",
            " /opt/homebrew/bin/btop --utf-force",
            "sudo -E htop",
            "cd alt && vim a.txt",
            "TERM=xterm nano x",
            "& \"C:/Araç/btop.exe\"",
            "ls | fzf",
            "python3",
            "claude",
            "ssh -t sunucu",
            "tmux",
            "tmux attach -t bir",
            "top",
        ] {
            assert!(wanted(line), "{line}");
        }
    }
    #[test]
    fn all_other_lines_stay_where_they_are() {
        for line in [
            "",
            "ls -la",
            "git log --oneline | head",
            "echo 'a; vim b'",
            "btop --version",
            "python3 a.py",
            "echo 1 | python3",
            "claude mcp list",
            "ssh sunucu uptime",
            "tmux ls",
            "tmux new -d -s bir",
            "top -b -n 1",
            "top -l 1 | head",
            "less README.md",
            "grep vim a.txt",
            "sudo ls",
            "npm run watch",
        ] {
            assert!(!wanted(line), "{line}");
        }
    }
    #[test]
    fn a_program_that_missed_its_terminal_is_understood() {
        for told in [
            "[0;91mERROR: [1;97mNo tty detected!\nbtop++ needs an interactive shell to run.[0m",
            "sudo: a terminal is required to read the password; either use the -S option",
            "Error opening terminal: unknown.",
            "the input device is not a TTY",
            "open terminal failed: not a terminal",
        ] {
            assert!(missed(told), "{told}");
        }
        assert!(!missed("bitti\nkotayı aşmadı"));
    }
}
