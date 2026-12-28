//! Whether a deny rule stands in a command line, also when other words stand between its own:
//! `git push --force` is in `git push origin main --force` as well, and `rm -rf` in `rm -r -f`.
use super::shell::{self, Command, PATH, Word, program};
use std::cell::Cell;

mod lines;
pub(super) use lines::Line;
use lines::RUNS;

/// So many words may stand between a program and what it is told to do, and so many commands
/// between two that a pipe joins. Behind more of them nobody looks, and for such a line the user is asked.
const GAP: usize = 64;
/// These are told more than one thing to do, one after the other.
const BUILDERS: [&str; 13] = [
    "make", "gmake", "mvn", "mvnw", "gradle", "gradlew", "just", "ant", "rake", "task", "ninja",
    "nmake", "msbuild",
];
/// These start the program after them, as some words of a shell do.
pub(super) const STARTERS: [&str; 23] = [
    "sudo",
    "doas",
    "env",
    "command",
    "builtin",
    "exec",
    "nohup",
    "time",
    "nice",
    "ionice",
    "timeout",
    "stdbuf",
    "xargs",
    "{",
    "!",
    "do",
    "then",
    "else",
    "if",
    "while",
    "arch",
    "setsid",
    "caffeinate",
];

/// The letters of `-rf`. None for any other word.
pub(super) fn letters(word: &str) -> Option<&str> {
    let letters = word.strip_prefix('-')?;
    let all = !letters.is_empty() && letters.bytes().all(|b| b.is_ascii_alphabetic());
    all.then_some(letters)
}
pub(super) fn short(word: &str) -> Option<&str> {
    letters(word).filter(|all| all.len() <= 3)
}
/// `git branch -D` is another thing than `-d`. Only `rm` and PowerShell take both for the same.
pub(super) fn blind(rule: &[Word]) -> bool {
    cmdlet(rule) || names(rule, "rm")
}
/// `Remove-Item` and the like.
pub(super) fn cmdlet(rule: &[Word]) -> bool {
    let first = rule.first().map(|w| &*w.low);
    first.is_some_and(|w| !w.starts_with('-') && w.contains('-'))
}
pub(super) fn names(rule: &[Word], name: &str) -> bool {
    rule.iter().any(|w| program(&w.low) == name)
}
/// `-R` is the short form of `--recursive` for these, and `-r` is something else.
pub(super) fn owns(rule: &[Word]) -> bool {
    ["chmod", "chown", "chgrp"]
        .iter()
        .any(|name| names(rule, name))
}
/// A flag that is written in a large letter on purpose.
pub(super) fn large(word: &Word) -> bool {
    short(&word.raw).is_some() && word.raw != word.low
}
/// `-f` is the short form of `--force` for these two.
pub(super) fn forces(rule: &[Word]) -> bool {
    names(rule, "rm") || names(rule, "git")
}
/// `git commit -n` leaves the hooks out. For other commands of Git it is something else.
pub(super) fn commits(rule: &[Word]) -> bool {
    names(rule, "git") && names(rule, "commit")
}

/// A rule, taken apart like a line.
pub(super) struct Rule {
    text: String,
    parts: Vec<Command>,
    exact: bool,
    pub digits: bool,
}
impl Rule {
    pub fn new(rule: &str) -> Self {
        let text = joined(rule);
        // With these it is more than one command after the other, and stands there as it is or
        // not at all.
        let mut parts = match text.contains(['(', ')', '`', '#']) {
            true => Vec::new(),
            false => shell::commands(&text, 0),
        };
        while parts.pop_if(|part| part.words.is_empty()).is_some() {}
        let exact = |part: &Command| !blind(&part.words) && part.words.iter().any(large);
        // `dd` is the program and not `DD/MM/YYYY`. As a program it is found by its parts.
        let alone = matches!(&parts[..], [part] if part.words.len() == 1);
        let exact = alone || parts.iter().any(exact);
        let digits = text.contains(|c: char| c.is_ascii_digit());
        Self {
            text,
            parts,
            exact,
            digits,
        }
    }
}
pub(super) fn joined(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether it stands there and is no part of a longer word: `dd` is not in `git add`.
fn stands(text: &str, rule: &str) -> bool {
    let sign = |c: char| c.is_alphanumeric() || c == '_';
    let begins = rule.chars().next().is_some_and(char::is_alphanumeric);
    let ends = rule.chars().next_back().is_some_and(char::is_alphanumeric);
    text.match_indices(rule).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + rule.len()..].chars().next();
        !(begins && before.is_some_and(|c| sign(c) || c == '-'))
            && !(ends && after.is_some_and(sign))
    })
}
/// The last part of the rule is this command, and the others are those before it. More commands
/// may stand between two that a pipe joins.
fn follows(rule: &[Command], all: &[Command], mut at: usize, lost: &Cell<bool>) -> bool {
    let Some((last, before)) = rule.split_last() else {
        return false;
    };
    let mut wanted = last;
    if !within(last, &all[at].words, lost) {
        return false;
    }
    for part in before.iter().rev() {
        let mut steps = if wanted.piped { GAP } else { 1 };
        loop {
            let joined = all[at].piped == wanted.piped;
            let before = all[at].from.filter(|_| joined);
            if steps == 0 {
                lost.set(lost.get() || wanted.piped && before.is_some())
            }
            let Some(before) = before.filter(|_| steps > 0) else {
                return false;
            };
            (at, steps) = (before, steps - 1);
            if within(part, &all[at].words, lost) {
                break;
            }
        }
        wanted = part
    }
    true
}

fn same(word: &Word, wanted: &Word, blind: bool) -> bool {
    if !blind && large(wanted) {
        return word.raw == wanted.raw;
    }
    // A shell leaves the sign out: `r\m` is `rm`.
    word.low == wanted.low
        || word.low.len() <= PATH
            && word.low.contains('\\')
            && word.low.replace('\\', "") == wanted.low
}
/// Git and the GNU programs take the begin of a long option for all of it, and PowerShell that of
/// any one. Those that are an option of their own do not count.
fn shortened(word: &Word, wanted: &str, any: bool) -> bool {
    const WHOLE: [&str; 9] = [
        "--",
        "--no",
        "--all",
        "--cache",
        "--delete",
        "--force",
        "--no-cache",
        "--prune",
        "--text",
    ];
    let name = word.low.split('=').next().unwrap_or_default();
    let long = name.starts_with("--") || any && name.starts_with('-') && name.len() > 1;
    long && !WHOLE.contains(&name) && wanted.starts_with(name)
}
/// A flag can stand anywhere, by itself or together with others.
fn flag(wanted: &Word, rule: &[Word], words: &[Word]) -> bool {
    let (blind, rm, git) = (blind(rule), names(rule, "rm"), names(rule, "git"));
    let given = |w: &Word| {
        let rest = w.low.strip_prefix(&*wanted.low);
        let set = !large(wanted) && rest.is_some_and(|rest| rest.starts_with('='));
        same(w, wanted, blind) || set || shortened(w, &wanted.low, cmdlet(rule))
    };
    if words.iter().any(given) {
        return true;
    }
    // `rm -Force` of PowerShell is one flag and not five.
    let known = |all: &&str| !rm || all.bytes().all(|b| b"rRfidvPWxI".contains(&b));
    let among = |letter: char| {
        let large = !blind && letter.is_uppercase();
        words.iter().any(|w| match large {
            true => letters(&w.raw).is_some_and(|all| all.contains(letter)),
            false => letters(&w.raw).filter(known).is_some_and(|all| {
                let small = all.to_ascii_lowercase();
                small.contains(letter.to_ascii_lowercase())
            }),
        })
    };
    let named = |name: &str| {
        words
            .iter()
            .any(|w| w.low == name || shortened(w, name, false))
    };
    // Two more ways of Git to overwrite what others have pushed.
    let push = |w: &Word| {
        w.low.starts_with("--force-w")
            || names(rule, "push") && w.raw.len() > 1 && w.raw.starts_with('+')
    };
    let force = || named("--force") || rm && named("-force") || git && words.iter().any(push);
    let recursive = || named("--recursive") || rm && named("-recurse");
    match &*wanted.raw {
        "--no-verify" | "-n" if commits(rule) => return named("--no-verify") || hookless(words),
        _ => {}
    }
    match &*wanted.low {
        "--force" => return forces(rule) && (among('f') || force()),
        "--recursive" if rm => return among('r') || recursive(),
        "--recursive" if owns(rule) => return among('R'),
        _ => {}
    }
    let long = |letter: char| match letter {
        'f' => forces(rule) && force(),
        'F' => rm && force(),
        'R' => (rm || owns(rule)) && recursive(),
        'r' => rm && recursive(),
        _ => false,
    };
    short(&wanted.raw).is_some_and(|all| all.chars().all(|letter| among(letter) || long(letter)))
}
/// `-n` of `git commit`, also as in `-an`. What stands after some of its letters is their value:
/// `-uno` is another thing.
fn hookless(words: &[Word]) -> bool {
    words.iter().filter_map(|w| letters(&w.raw)).any(|all| {
        let own = all.find(['m', 'F', 'C', 'c', 't', 'u', 'S']);
        all[..own.unwrap_or(all.len())].contains('n')
    })
}
/// Whether an option of the program is followed by a value of its own.
pub(super) fn takes(program: &str, option: &str) -> bool {
    match program {
        "git" => matches!(
            option,
            "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--config-env" | "--attr-source"
        ),
        "cargo" => matches!(option, "-c" | "-z" | "--config" | "--color"),
        "npm" | "pnpm" | "yarn" | "bun" => matches!(
            option,
            "-c" | "-w"
                | "-f"
                | "--prefix"
                | "--workspace"
                | "--dir"
                | "--cwd"
                | "--filter"
                | "--registry"
                | "--tag"
                | "--otp"
                | "--access"
                | "--loglevel"
                | "--userconfig"
                | "--cache"
        ),
        _ => !option.contains('='),
    }
}
/// What comes after this word when only options stand before it: `git stash push` is no
/// `git push`, but `git -C x push` is one. `make clean deploy` does both.
fn told<'a>(
    first: &Word,
    wanted: &Word,
    mut words: &'a [Word],
    lost: &Cell<bool>,
) -> Option<&'a [Word]> {
    let named = program(&first.low);
    for _ in 0..GAP {
        let (word, rest) = words.split_first()?;
        if same(word, wanted, false) || program(&word.low) == wanted.low {
            return Some(rest);
        }
        let option = word.low.starts_with('-');
        // `cargo +nightly publish` and `make V=1 deploy`.
        let set = word.low.starts_with('+') || word.low.contains('=');
        if !option && !set && !BUILDERS.contains(&named) {
            return None;
        }
        let given = |w: &Word| w.low != wanted.low && !w.low.starts_with('-');
        let value = option && takes(named, &word.low) && rest.first().is_some_and(given);
        words = rest.get(usize::from(value)..)?
    }
    lost.set(true);
    None
}
/// A word that names what the program shall do, and no file or address.
pub(super) fn names_task(word: &Word) -> bool {
    let fits = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':');
    !word.raw.starts_with('-') && word.raw.chars().all(fits)
}
/// Whether the program after these words is the one that runs: it is in `sudo -u x sh`, and it
/// is not in `grep sh`.
pub(super) fn leads(before: &[Word]) -> bool {
    let mut option = false;
    before.iter().all(|w| {
        let value = std::mem::replace(&mut option, w.raw.starts_with('-'));
        let number = w.raw.starts_with(|c: char| c.is_ascii_digit());
        let starts = STARTERS.contains(&program(&w.low));
        value || option || number || starts || w.raw.contains('=')
    })
}
/// The words of the rule stand in this order in the command, and its flags anywhere.
fn within(part: &Command, words: &[Word], lost: &Cell<bool>) -> bool {
    let rule = &part.words;
    let Some((first, rest)) = rule.split_first() else {
        return false;
    };
    let runs = |name: &str| part.piped && RUNS.contains(&name);
    let task = rest.first().filter(|w| names_task(w));
    let rest = &rest[usize::from(task.is_some())..];
    for (at, word) in words.iter().enumerate() {
        let named = program(&word.low);
        if !same(word, first, false) && named != first.low && !(runs(&first.low) && runs(named)) {
            continue;
        }
        if part.piped && !leads(&words[..at]) {
            return false;
        }
        let after = &words[at + 1..];
        let mut next = match task {
            Some(task) => match told(first, task, after, lost) {
                Some(rest) => rest.iter(),
                None => continue,
            },
            None => after.iter(),
        };
        // What is not found from here on is not found from a later place either.
        return rest.iter().all(|wanted| match wanted.low.starts_with('-') {
            true => flag(wanted, rule, after),
            false => next.any(|w| same(w, wanted, false)),
        });
    }
    false
}

#[cfg(test)]
mod tests;
