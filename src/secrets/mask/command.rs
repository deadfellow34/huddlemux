//! Passwords in a command: behind an option, or on their way into a program.
use super::{
    Spots,
    look::{count, hidden, made, stand_in},
    named::{Sort, sort},
    spoken::{Word, words},
};
use std::ops::Range;

/// A program with a letter that takes a password. Most programs mean something else by it.
struct Program {
    /// With a space between them.
    names: &'static str,
    /// What the program has to be told to do, if the letter depends on it.
    task: &'static str,
    letter: char,
    /// A long option that takes the same.
    long: &'static str,
    /// Letters without a value, which can stand in front of it: `zip -rP …`.
    flags: &'static str,
    /// The sign between an account and its password.
    account: Option<char>,
    /// Whether the next word can be the value. `mysql -p kargo` names a database.
    apart: bool,
    /// Whether it only counts right behind the name. What `sshpass` starts has a `-p` too.
    first: bool,
}
const fn takes(names: &'static str, letter: char) -> Program {
    Program {
        names,
        task: "",
        letter,
        long: "",
        flags: "",
        account: None,
        apart: true,
        first: false,
    }
}
const PROGRAMS: [Program; 15] = [
    Program {
        task: "login",
        ..takes("docker podman nerdctl buildah skopeo helm oc az", 'p')
    },
    takes(
        "mongosh mongo mongodump mongorestore mongoexport mongoimport cqlsh",
        'p',
    ),
    takes("redis-cli valkey-cli keydb-cli", 'a'),
    Program {
        first: true,
        ..takes("sshpass", 'p')
    },
    Program {
        apart: false,
        ..takes(
            "mysql mysqldump mysqladmin mariadb mariadb-dump 7z 7za 7zz",
            'p',
        )
    },
    Program {
        long: "--user",
        flags: "sSfLkvgiIjNnqaGO#0123456",
        account: Some(':'),
        ..takes("curl", 'u')
    },
    Program {
        long: "--proxy-user",
        flags: "sSfLkvgiIjNnqaGO#0123456",
        account: Some(':'),
        ..takes("curl", 'U')
    },
    Program {
        long: "--auth",
        account: Some(':'),
        ..takes("http https xh", 'a')
    },
    Program {
        flags: "erqjoxnuvyXDFT0123456789",
        ..takes("zip unzip", 'P')
    },
    Program {
        flags: "xLvZnc",
        ..takes(
            "ldapsearch ldapadd ldapmodify ldapdelete ldappasswd ldapwhoami",
            'w',
        )
    },
    takes("ssh-keygen", 'N'),
    takes("ssh-keygen sqlcmd bcp", 'P'),
    Program {
        task: "unlock-keychain",
        ..takes("security", 'p')
    },
    Program {
        task: "add-generic-password",
        ..takes("security", 'w')
    },
    Program {
        task: "add-internet-password",
        ..takes("security", 'w')
    },
];
impl Program {
    /// What is glued to the option. None if this is another one.
    fn glued<'a>(&self, option: &'a str) -> Option<&'a str> {
        let long = option
            .strip_prefix(self.long)
            .filter(|rest| !self.long.is_empty() && (rest.is_empty() || rest.starts_with('=')));
        let short = || {
            let group = option.strip_prefix('-')?;
            let (flags, rest) = group.split_once(self.letter)?;
            let own = flags.chars().all(|c| self.flags.contains(c));
            (own && (self.apart || !rest.is_empty())).then_some(rest)
        };
        long.or_else(short)
    }
}

/// The name of a program without its folder and what is glued to the front of it.
fn name(word: &str) -> &str {
    let apart = |c: char| "/\\|;&(\"'`=:".contains(c);
    let name = word.rsplit(apart).next().unwrap_or_default();
    name.strip_suffix(".exe").unwrap_or(name)
}
/// The program that takes a password by this option, and what is glued to the option.
fn asks<'a>(before: &[Word], option: &'a str) -> Option<(&'static Program, &'a str)> {
    /// Nobody writes so much between a program and its password.
    const NEAR: usize = 40;
    // Most options are none of them, and long texts have many.
    let takes = |program| Program::glued(program, option).map(|rest| (program, rest));
    let mut known = PROGRAMS.iter().filter_map(takes).peekable();
    known.peek()?;
    let known: Vec<_> = known.collect();
    for (n, word) in before.iter().enumerate().rev().take(NEAR) {
        let told = |task: &str| before[n + 1..].iter().any(|word| word.text == task);
        // `docker run --name mongo -p …`
        let named = n > 0 && before[n - 1].text == "--name";
        let name = name(word.text);
        let found = known
            .iter()
            .filter(|(program, _)| !named && program.names.split(' ').any(|own| own == name))
            .filter(|(program, _)| program.task.is_empty() || told(program.task))
            .find(|(program, _)| !program.first || n + 1 == before.len());
        if found.is_some() {
            return found.copied();
        }
        if word.whole.contains(['|', ';']) || word.whole.ends_with('&') {
            return None;
        }
    }
    None
}
/// `8080:80` and `127.0.0.1:443:443`
fn ports(value: &str) -> bool {
    value.contains(':')
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || ".:".contains(c))
}

/// Hides what stands from `from` on to `end`, or to the quote that closes it.
fn hide(spots: &mut Spots, from: usize, end: usize, line: usize) {
    let text = spots.text;
    let from = from + text[from..end].len() - text[from..end].trim_start_matches(['"', '\'']).len();
    let quote = text[..from].chars().next_back();
    let quote = quote.filter(|c| matches!(c, '"' | '\''));
    let close = quote.and_then(|quote| text[from..line].find(quote));
    let end = close.map_or(end, |n| from + n);
    let value = text[from..end].trim_end_matches('\\');
    if !value.starts_with('-') && !stand_in(value) && !hidden(value) {
        spots.hide(from..from + value.len())
    }
}

/// Hides them in every command of the text. One goes on behind a "\\" at the end of a line.
pub(super) fn commands(spots: &mut Spots) {
    let text = spots.text;
    let (mut start, mut end) = (0, 0);
    for line in text.split_inclusive('\n') {
        end += line.len();
        if line.trim_end().ends_with('\\') && end < text.len() {
            continue;
        }
        let command = start..start + text[start..end].trim_end().len();
        options(spots, command.clone());
        piped(spots, command.clone());
        kept(spots, command);
        start = end
    }
}
/// `--password …`, `docker login -p …`, `curl -u name:…` and `mysql -p…`.
fn options(spots: &mut Spots, line: Range<usize>) {
    let text = spots.text;
    if !text[line.clone()].contains(" -") && !text[line.clone()].contains("\"-") {
        return;
    }
    let words = words(text, line.clone());
    for (i, word) in words.iter().enumerate() {
        if !word.text.starts_with('-') {
            continue;
        }
        let next = words.get(i + 1);
        let end = word.spot().end;
        if let Some((program, glued)) = asks(&words[..i], word.text) {
            let (from, to) = match (glued.trim_start_matches('='), next) {
                ("", None) => continue,
                ("", Some(next)) => (next.at, next.spot().end),
                (glued, _) => (end - glued.len(), end),
            };
            let value = &text[from..to];
            let skip = match program.account {
                Some(sign) => value.find(sign).map(|at| at + 1),
                None => (!ports(value)).then_some(0),
            };
            if let Some(skip) = skip {
                hide(spots, from + skip, to, line.end)
            }
        } else if let Some(next) = next
            && let Some(skip) = long(word.text, next.text)
        {
            hide(spots, next.at + skip, next.spot().end, line.end)
        }
    }
}
/// Where the password begins in the word behind an option that is named after it.
fn long(option: &str, value: &str) -> Option<usize> {
    let name = option.trim_start_matches('-');
    // `openssl … -passin pass:…`
    if matches!(name, "pass" | "passin" | "passout") && value.starts_with("pass:") {
        return Some("pass:".len());
    }
    let hides = match sort(name, "").filter(|_| !name.contains('='))? {
        Sort::Word => true,
        Sort::Token => made(value, 4) && !count(value),
        _ => false,
    };
    hides.then_some(0)
}

/// What another program is given to read as a password: `echo … | sudo -S …`.
fn piped(spots: &mut Spots, line: Range<usize>) {
    let text = spots.text;
    let head = &text[..line.end];
    for (i, _) in head[line.start..].match_indices('|') {
        let at = line.start + i;
        if reads(first(&head[at + 1..]))
            && let Some(said) = said(&head[line.start..at])
        {
            let from = line.start + said.start;
            hide(spots, from, line.start + said.end, at)
        }
    }
    for (i, sign) in head[line.start..].match_indices("<<<") {
        let at = line.start + i;
        let command = head[line.start..at].rsplit(['|', ';']).next();
        let from = at + sign.len();
        let from = from + head[from..].len() - head[from..].trim_start().len();
        if command.is_some_and(reads) {
            let word = head[from..].split_whitespace().next().unwrap_or_default();
            hide(spots, from, from + word.len(), line.end)
        }
    }
}
/// Up to the next command of a line.
fn first(commands: &str) -> &str {
    let end = [commands.find(['|', ';']), commands.find("&&")];
    &commands[..end.into_iter().flatten().min().unwrap_or(commands.len())]
}
/// Whether a command takes a password from another one.
fn reads(command: &str) -> bool {
    const OPTIONS: [&str; 4] = [
        "--password-stdin",
        "--pass-stdin",
        "--passphrase-fd",
        "--with-token",
    ];
    let quotes = |c| "\"'`\\)".contains(c);
    let mut words = command
        .split_whitespace()
        .map(|word| word.trim_end_matches(quotes));
    while let Some(word) = words.next() {
        if OPTIONS.iter().any(|option| word.starts_with(option)) || name(word) == "chpasswd" {
            return true;
        }
        // Only the options of `sudo` itself, and not those of what it starts.
        while name(word) == "sudo"
            && let Some(option) = words.clone().next().and_then(|word| word.strip_prefix('-'))
        {
            words.next();
            if !option.starts_with('-') && option.contains('S') {
                return true;
            }
            if matches!(option, "u" | "g" | "p" | "h") {
                words.next();
            }
        }
    }
    false
}
/// Where the words stand that `echo` or `printf` says at the end of these commands.
fn said(commands: &str) -> Option<Range<usize>> {
    let begins = |name: &str| {
        let mut all = commands.rmatch_indices(name);
        let own = |at: usize| !commands[..at].ends_with(|c: char| c.is_alphanumeric() || c == '-');
        all.find(|(at, _)| own(*at)).map(|(at, _)| at + name.len())
    };
    let mut from = begins("echo ").max(begins("printf "))?;
    let formats = commands[..from].ends_with("printf ");
    loop {
        from += commands[from..].len() - commands[from..].trim_start().len();
        let word = commands[from..].split_whitespace().next()?;
        let option = word
            .strip_prefix('-')
            .is_some_and(|word| word.chars().all(|c| "neE".contains(c)));
        let format = formats
            && word.contains('%')
            && commands[from + word.len()..].contains(|c: char| !c.is_whitespace());
        if !option && !format {
            break;
        }
        from += word.len()
    }
    let words = &commands[from..];
    let quote = words.chars().next().filter(|c| matches!(c, '"' | '\''));
    let closed = quote.and_then(|quote| words[1..].find(quote));
    let rest = closed.map_or(words, |at| &words[at + 2..]);
    // Between them stands a command that has nothing to do with it.
    let other = rest.contains(';') || rest.contains("&&");
    let end = from + words.len() - rest.len() + rest.find('|').unwrap_or(rest.len());
    (!other).then(|| from..from + commands[from..end].trim_end().len())
}

/// `kubectl create secret … --from-literal=name=…`: every name in it is that of a secret.
fn kept(spots: &mut Spots, line: Range<usize>) {
    const OPTION: &str = "--from-literal";
    let text = spots.text;
    let head = &text[..line.end];
    for (i, _) in head[line.start..].match_indices(OPTION) {
        let at = line.start + i;
        let command = head[line.start..at].rsplit(['|', ';', '&']).next();
        if !command.is_some_and(|command| command.split_whitespace().any(|word| word == "secret")) {
            continue;
        }
        let rest = &head[at + OPTION.len()..];
        let rest = rest.trim_start_matches(['=', ' ', '"', '\'']);
        let word = rest.split_whitespace().next().unwrap_or_default();
        if let Some((name, _)) = word.split_once('=') {
            let from = line.end - rest.len();
            hide(spots, from + name.len() + 1, from + word.len(), line.end)
        }
    }
}
