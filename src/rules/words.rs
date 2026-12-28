//! Whether a deny rule stands in a command line, also when other words stand between its own:
//! `git push --force` is in `git push origin main --force` as well, and `rm -rf` in `rm -r -f`.
use super::shell::{self, Command, How, SHELLS, Word, program};

/// So deep lines in lines are looked at.
const DEEP: usize = 4;
/// So many words may stand between a program and what it is told to do.
const GAP: usize = 32;
/// So many commands whose output a shell is given are looked at for each shell.
const FED: usize = 16;
/// These run what comes through a pipe or from `$(`. For a rule each stands for all of them.
const RUNS: [&str; 8] = ["sh", "bash", "zsh", "dash", "ksh", "eval", "source", "."];
/// These are told more than one thing to do, one after the other.
const BUILDERS: [&str; 13] = [
    "make", "gmake", "mvn", "mvnw", "gradle", "gradlew", "just", "ant", "rake", "task", "ninja",
    "nmake", "msbuild",
];
/// These start the program after them, as some words of a shell do.
const STARTERS: [&str; 23] = [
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
        Self { text, parts, exact }
    }
}
pub(super) fn joined(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A command line with all the lines in it.
pub(super) struct Line {
    text: String,
    low: String,
    all: Vec<Vec<Command>>,
}
impl Line {
    pub fn new(line: &str) -> Self {
        let mut all = Vec::new();
        gather(line, DEEP, &mut all);
        let text = joined(line);
        let low = text.to_lowercase();
        Self { text, low, all }
    }
    /// A rule that stands there as it is counts everywhere, also within a text.
    pub fn has(&self, rule: &Rule) -> bool {
        let stands = match rule.exact {
            true => stands(&self.text, &rule.text),
            false => stands(&self.low, &rule.text.to_lowercase()),
        };
        let chain = |all: &Vec<Command>| (0..all.len()).any(|at| follows(&rule.parts, all, at));
        !rule.text.is_empty() && (stands || self.all.iter().any(chain))
    }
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
fn gather(line: &str, deep: usize, lines: &mut Vec<Vec<Command>>) {
    let all = shell::commands(line, deep);
    let mut given_to = vec![Vec::new(); all.len()];
    for command in &all {
        if let Some(place) = command.inside.filter(|p| given_to[p.of].len() < FED) {
            given_to[place.of].push((command, place))
        }
    }
    for (at, command) in all.iter().enumerate().filter(|_| deep > 0) {
        let names = |w: &Word| SHELLS.contains(&program(&w.low));
        let shell = command.words.iter().position(names);
        let runner = Runner::of(&command.words);
        let runs = |place, how| runner.as_ref().is_some_and(|r| r.takes(place, how));
        let mut room = FED;
        for (i, word) in command.words.iter().enumerate() {
            let more = |c: char| c.is_whitespace() || ";&|".contains(c);
            let given = shell.is_some_and(|at| i > at) && word.raw.contains(more);
            if given || word.raw.contains("$(") || word.raw.contains('`') {
                gather(&word.raw, deep - 1, lines);
                let inner = lines.pop().unwrap_or_default();
                if runs(i, How::Output) {
                    let whole = |c: &&Command| {
                        let place = c.inside.map(|p| (p.after, p.how));
                        place == Some((0, How::Output))
                    };
                    feed(command, inner.iter().filter(whole), &mut room, lines)
                }
                lines.push(inner)
            }
        }
        let given = given_to[at].iter().filter(|(_, place)| match place.how {
            How::Group => command.piped && place.after == 0,
            how => runs(place.after, how),
        });
        feed(command, given.map(|(inner, _)| *inner), &mut room, lines)
    }
    lines.push(all)
}
/// A command that runs what others write.
struct Runner<'a> {
    name: &'a str,
    at: usize,
    /// The word after `-c`, and the first one that is no option.
    code: Option<usize>,
    file: usize,
}
impl<'a> Runner<'a> {
    fn of(words: &'a [Word]) -> Option<Self> {
        let runs = |w: &Word| RUNS.contains(&program(&w.low));
        let at = words.iter().position(runs)?;
        let rest = &words[at + 1..];
        let code = |w: &Word| letters(&w.raw).is_some_and(|all| all.ends_with('c'));
        let option = |w: &Word| w.raw.starts_with('-') || w.raw == "<";
        let options = rest.iter().take_while(|w| option(w)).count();
        leads(&words[..at]).then(|| Self {
            name: program(&words[at].low),
            at,
            code: rest.iter().position(code).map(|c| at + c + 2),
            file: at + options + 1,
        })
    }
    /// Whether it runs what stands at this place: `sh -c "$(curl x)"` and `sh <(curl x)` do, and
    /// `sh -c "a=$(curl x)"` and `sh x $(curl y)` do not.
    fn takes(&self, place: usize, how: How) -> bool {
        match (self.name, how) {
            ("eval", _) => how == How::Output && place > self.at,
            ("source" | ".", _) => how == How::File && place == self.at + 1,
            (_, How::Output) => self.code == Some(place),
            (_, How::File) => place > self.at && place <= self.file,
            _ => false,
        }
    }
}
/// `sh -c "$(curl x)"` does the same as `curl x | sh`.
fn feed<'a>(
    shell: &Command,
    inner: impl Iterator<Item = &'a Command>,
    room: &mut usize,
    lines: &mut Vec<Vec<Command>>,
) {
    for command in inner.take(*room) {
        *room -= 1;
        let first = Command {
            words: command.words.clone(),
            ..Default::default()
        };
        let then = Command {
            words: shell.words.clone(),
            from: Some(0),
            piped: true,
            ..Default::default()
        };
        lines.push(vec![first, then])
    }
}
/// The last part of the rule is this command, and the others are those before it. More commands
/// may stand between two that a pipe joins.
fn follows(rule: &[Command], all: &[Command], mut at: usize) -> bool {
    let Some((last, before)) = rule.split_last() else {
        return false;
    };
    let mut wanted = last;
    if !within(last, &all[at].words) {
        return false;
    }
    for part in before.iter().rev() {
        let mut steps = if wanted.piped { GAP } else { 1 };
        loop {
            let joined = steps > 0 && all[at].piped == wanted.piped;
            let Some(before) = all[at].from.filter(|_| joined) else {
                return false;
            };
            (at, steps) = (before, steps - 1);
            if within(part, &all[at].words) {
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
    word.low == wanted.low || word.low.contains('\\') && word.low.replace('\\', "") == wanted.low
}
/// A flag can stand anywhere, by itself or together with others.
fn flag(wanted: &Word, rule: &[Word], words: &[Word]) -> bool {
    let (blind, rm, git) = (blind(rule), names(rule, "rm"), names(rule, "git"));
    let given = |w: &Word| {
        let rest = w.low.strip_prefix(&*wanted.low);
        let set = !large(wanted) && rest.is_some_and(|rest| rest.starts_with('='));
        same(w, wanted, blind) || set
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
    let named = |name: &str| words.iter().any(|w| w.low == name);
    // Two more ways of Git to overwrite what others have pushed.
    let push = |w: &Word| {
        w.low.starts_with("--force-with-lease")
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
fn takes(program: &str, option: &str) -> bool {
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
fn told<'a>(first: &Word, wanted: &Word, mut words: &'a [Word]) -> Option<&'a [Word]> {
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
    None
}
/// A word that names what the program shall do, and no file or address.
pub(super) fn names_task(word: &Word) -> bool {
    let fits = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':');
    !word.raw.starts_with('-') && word.raw.chars().all(fits)
}
/// Whether the program after these words is the one that runs: it is in `sudo -u x sh`, and it
/// is not in `grep sh`.
fn leads(before: &[Word]) -> bool {
    let mut option = false;
    before.iter().all(|w| {
        let value = std::mem::replace(&mut option, w.raw.starts_with('-'));
        let number = w.raw.starts_with(|c: char| c.is_ascii_digit());
        let starts = STARTERS.contains(&program(&w.low));
        value || option || number || starts || w.raw.contains('=')
    })
}
/// The words of the rule stand in this order in the command, and its flags anywhere.
fn within(part: &Command, words: &[Word]) -> bool {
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
            Some(task) => match told(first, task, after) {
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
