//! A command line with all the lines in it: those that a shell in it is given as a word, as its
//! input or by another command, each of them as every shell reads it.
use super::{GAP, Rule, follows, joined, leads, letters, stands};
use crate::rules::{
    room::Room,
    shell::{self, Command, Doubts, How, SHELLS, Way, Word, program},
};
use std::{cell::Cell, collections::HashMap};

/// So deep lines in lines are looked at.
const DEEP: usize = 5;
/// These run what comes through a pipe or from `$(`. For a rule each stands for all of them. The
/// first ones are programs, and the others words of a shell.
pub(super) const RUNS: [&str; PROGRAMS + 3] = [
    "sh", "bash", "zsh", "dash", "ksh", "ash", "csh", "tcsh", "eval", "source", ".",
];
const PROGRAMS: usize = 8;
/// These write their own words.
const SAYS: [&str; 3] = ["echo", "printf", "print"];
/// They start a program in another place.
const FAR: [&str; 6] = ["ssh", "docker", "podman", "kubectl", "wsl", "su"];

pub(in crate::rules) struct Line {
    text: String,
    low: String,
    lines: Lines,
    /// Too much stood between two words of a rule.
    lost: Cell<bool>,
}
impl Line {
    pub fn new(line: &str) -> Self {
        let text = joined(line);
        let mut lines = Lines {
            all: Vec::new(),
            guess: false,
            seen: HashMap::new(),
            room: Room::new(line.len()),
        };
        lines.gather(line, DEEP + usize::from(wrapped(line)), true);
        Self {
            low: text.to_lowercase(),
            text,
            lines,
            lost: Cell::new(false),
        }
    }
    /// A rule that stands there as it is counts everywhere, also within a text.
    pub fn has(&self, rule: &Rule) -> bool {
        let stands = match rule.exact {
            true => stands(&self.text, &rule.text),
            false => stands(&self.low, &rule.text.to_lowercase()),
        };
        !rule.text.is_empty() && (stands || self.reads(rule, false))
    }
    fn reads(&self, rule: &Rule, guess: bool) -> bool {
        let mut all = self.lines.all.iter().filter(|r| r.guess == guess);
        all.any(|Reading { commands: all, .. }| {
            (0..all.len()).any(|at| follows(&rule.parts, all, at, &self.lost))
        })
    }
    /// Whether nobody can say that none of these rules stands there: a part of the line was not
    /// compared with them, or one stands where not every shell sees a command. They must have
    /// been looked for.
    pub fn tangled(&self, rules: &[Rule]) -> bool {
        let guessed = rules.iter().any(|rule| self.reads(rule, true));
        let room = &self.lines.room;
        let numbers = room.numbers && rules.iter().any(|rule| rule.digits);
        guessed || numbers || room.tangled || self.lost.get()
    }
}

/// Whether the line is only the shell that an assistant puts around each of its commands. Such a
/// one takes no level away from the command.
fn wrapped(line: &str) -> bool {
    let mut given = [" -lc ", " -c ", " -Command "]
        .into_iter()
        .filter_map(|with| line.split_once(with));
    let shell = |name: &str| {
        let name = name.trim_matches('"').to_lowercase();
        !name.contains([' ', '\'']) && SHELLS.contains(&program(&name))
    };
    given.any(|(name, _)| shell(name))
}

/// One way to read a line.
struct Reading {
    commands: Vec<Command>,
    /// No shell is known to read it like this. It only shows what could stand there.
    guess: bool,
}
struct Lines {
    all: Vec<Reading>,
    /// Whether all that is read now is a guess.
    guess: bool,
    /// Where the readings of a line stand that was looked at before, and how deep.
    seen: HashMap<Key, (usize, Vec<usize>)>,
    room: Room,
}
/// A line, whether a shell reads it, and whether that is a guess.
type Key = (String, bool, bool);
impl Lines {
    /// Reads a line in every way that can make a difference. Gives the places of the readings.
    /// `sure` is a line that a shell reads.
    fn gather(&mut self, line: &str, deep: usize, sure: bool) -> Vec<usize> {
        let key = (line.to_owned(), sure, self.guess);
        if let Some((_, known)) = self.seen.get(&key).filter(|(at, _)| *at >= deep) {
            return known.clone();
        }
        if !self.all.is_empty() && !self.room.take(line.len(), sure) {
            return Vec::new();
        }
        // A word with one backtick is the line itself again.
        self.seen.insert(key.clone(), (deep, Vec::new()));
        let text: Vec<_> = line.chars().collect();
        let (all, mut doubts) = shell::read(&text, Way::Loose, deep, sure, &mut self.room);
        let mut firsts = Vec::new();
        let mut list = self.add(all, deep, sure, &mut firsts);
        if sure {
            for way in [Way::Bash, Way::Zsh, Way::Dash] {
                if wanted(way, doubts) && self.room.take(line.len(), sure) {
                    let (all, more) = shell::read(&text, way, deep, sure, &mut self.room);
                    doubts.add(more);
                    list.extend(self.add(all, deep, sure, &mut firsts))
                }
            }
            if doubts.flat && self.room.take(line.len(), sure) {
                let text = shell::flat(&text);
                let (all, _) = shell::read(&text, Way::Loose, deep, sure, &mut self.room);
                list.extend(self.guessed(|lines| lines.add(all, deep, sure, &mut firsts)))
            }
        }
        self.seen.insert(key, (deep, list.clone()));
        list
    }
    fn guessed<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::replace(&mut self.guess, true);
        let read = read(self);
        self.guess = before;
        read
    }
    /// One reading, also with the words that braces stand for and without the redirects.
    /// `firsts` are the readings of the same line that are there.
    fn add(
        &mut self,
        all: Vec<Command>,
        deep: usize,
        sure: bool,
        firsts: &mut Vec<usize>,
    ) -> Vec<usize> {
        if firsts.iter().any(|at| self.all[*at].commands == all) {
            return Vec::new();
        }
        let written = shell::written_out(&all, sure, &mut self.room);
        let bare = shell::bare(written.as_ref().unwrap_or(&all));
        let mut list = Vec::new();
        for one in [Some(all), written, bare].into_iter().flatten() {
            self.inside(&one, deep, sure);
            list.push(self.all.len());
            self.push(one)
        }
        firsts.extend(list.first());
        list
    }
    fn push(&mut self, commands: Vec<Command>) {
        self.all.push(Reading {
            commands,
            guess: self.guess,
        })
    }
    /// The lines within one line.
    fn inside(&mut self, all: &[Command], deep: usize, sure: bool) {
        let mut given_to = vec![Vec::new(); all.len()];
        for command in all {
            if let Some(place) = command.inside {
                given_to[place.of].push((command, place))
            }
        }
        for (at, command) in all.iter().enumerate() {
            let sure = sure && !command.text;
            let names = |w: &Word| SHELLS.contains(&program(&w.low));
            let shell = command.words.iter().position(names);
            let shell = shell.or_else(|| shell::sourced(&command.words));
            let runner = Runner::of(&command.words);
            // A rule names the shell and its options, and not the script behind them.
            let own = runner.as_ref().map_or(0, |r| r.file);
            let own = &command.words[..own.min(command.words.len())];
            let runs = |place, how| runner.as_ref().is_some_and(|r| r.takes(place, how));
            for text in &command.quoted {
                self.deeper(text, deep, sure);
            }
            for (i, word) in command.words.iter().enumerate() {
                let blank = |c: char| c.is_whitespace() || ";&|{".contains(c);
                let runs_some = word.raw.contains("$(") || word.raw.contains('`');
                if !shell.is_some_and(|at| i > at) {
                    // Within single quotes it is up to the program whether anything runs.
                    if runs_some {
                        self.guessed(|lines| lines.deeper(&word.raw, deep, false));
                    }
                    continue;
                }
                if !runs_some && !word.raw.contains(blank) {
                    continue;
                }
                let list = self.deeper(&word.raw, deep, sure);
                if runs(i, How::Output) {
                    // In a text for another program it is no script of this shell.
                    let whole = |c: &&Command| {
                        let place = c.inside.map(|p| (p.after, p.how));
                        !c.text && place == Some((0, How::Output))
                    };
                    let inner = list.iter().flat_map(|at| &self.all[*at].commands);
                    let inner: Vec<_> = inner.filter(whole).cloned().collect();
                    self.feed(own, inner.iter(), deep, sure)
                }
            }
            for (inner, place) in &given_to[at] {
                match place.how {
                    How::Group if command.piped && place.after == 0 => {
                        self.feed(&command.words, [*inner].into_iter(), deep, sure)
                    }
                    How::Group => {}
                    how if runs(place.after, how) => {
                        self.feed(own, [*inner].into_iter(), deep, sure)
                    }
                    _ => {}
                }
            }
            if let Some(words) = split(&command.words) {
                self.started(words, deep, sure)
            }
            if command.piped && listens(&command.words) {
                self.heard(all, at, deep, sure)
            }
        }
    }
    fn deeper(&mut self, line: &str, deep: usize, sure: bool) -> Vec<usize> {
        match deep.checked_sub(1) {
            Some(deep) => self.gather(line, deep, sure),
            None => {
                self.room.lost(sure);
                Vec::new()
            }
        }
    }
    /// `sh -c "$(curl x)"` does the same as `curl x | sh`.
    fn feed<'a>(
        &mut self,
        shell: &[Word],
        inner: impl Iterator<Item = &'a Command>,
        deep: usize,
        sure: bool,
    ) {
        let signs = |words: &[Word]| words.iter().map(|w| w.raw.len() + 8).sum::<usize>();
        for command in inner {
            if !self.room.take(signs(&command.words) + signs(shell), sure) {
                return;
            }
            let first = Command {
                words: command.words.clone(),
                ..Default::default()
            };
            let then = Command {
                words: shell.to_vec(),
                from: Some(0),
                piped: true,
                ..Default::default()
            };
            self.push(vec![first, then]);
            if let Some(text) = said(command) {
                self.script(&text, deep, sure)
            }
        }
    }
    /// What the commands before it in a pipe say to a shell: `echo x | sh`.
    fn heard(&mut self, all: &[Command], mut at: usize, deep: usize, sure: bool) {
        for _ in 0..GAP {
            let Some(before) = all[at].from.filter(|_| all[at].piped) else {
                return;
            };
            if let Some(text) = said(&all[before]) {
                return self.script(&text, deep, sure);
            }
            at = before
        }
        self.room.lost(sure)
    }
    /// A script as it stands there, and with what `\n` and the like mean for `printf`.
    fn script(&mut self, text: &str, deep: usize, sure: bool) {
        self.deeper(text, deep, sure);
        if text.contains('\\') {
            let signs: Vec<_> = text.chars().collect();
            let mut plain = String::with_capacity(text.len());
            let mut at = 0;
            while let Some(&c) = signs.get(at) {
                let sign = (c == '\\').then_some(at + 1);
                let sign = sign.and_then(|at| shell::escape(&signs[at..]));
                let (sign, more) = sign.unwrap_or((c, 0));
                plain.push(sign);
                at += 1 + more
            }
            self.deeper(&plain, deep, sure);
        }
    }
    /// A command that another one starts with these words.
    fn started(&mut self, words: Vec<Word>, deep: usize, sure: bool) {
        let signs = words.iter().map(|w| w.raw.len() + 8).sum();
        match deep.checked_sub(1) {
            Some(deep) if self.room.take(signs, sure) => {
                let command = Command {
                    words,
                    ..Default::default()
                };
                self.add(vec![command], deep, sure, &mut Vec::new());
            }
            _ => self.room.lost(sure),
        }
    }
}
fn wanted(way: Way, doubts: Doubts) -> bool {
    match way {
        Way::Loose => true,
        Way::Bash => doubts.bash,
        Way::Zsh => doubts.zsh,
        Way::Dash => doubts.dash,
    }
}

/// What `echo` and `printf` write, or what `<<<` gives to another program. `cat` and `tee` write
/// the text that they read.
fn said(command: &Command) -> Option<String> {
    let words = &command.words;
    let says = |w: &Word| SAYS.contains(&program(&w.low));
    let at = words.iter().position(says);
    if let Some(at) = at.filter(|at| leads(&words[..*at])) {
        let all: Vec<_> = words[at + 1..].iter().map(|w| &*w.raw).collect();
        return Some(all.join(" "));
    }
    if let Some(given) = words.iter().position(|w| w.raw == "<<<") {
        return words.get(given + 1).map(|w| w.raw.clone());
    }
    let keeps = |w: &Word| matches!(program(&w.low), "cat" | "tee");
    command.reads.clone().filter(|_| words.iter().any(keeps))
}
/// The words of the command that `env -S 'x y' z` starts.
fn split(words: &[Word]) -> Option<Vec<Word>> {
    let env = words.iter().position(|w| program(&w.low) == "env")?;
    if !leads(&words[..env]) {
        return None;
    }
    let mut value = false;
    for (at, word) in words.iter().enumerate().skip(env + 1) {
        let (raw, given) = (&*word.raw, std::mem::take(&mut value));
        let own = |from: usize, text: &str| {
            let text = shell::commands(text, 0).into_iter().flat_map(|c| c.words);
            Some(text.chain(words.iter().skip(from).cloned()).collect())
        };
        let next = words.get(at + 1).map_or("", |w| &w.raw);
        if let Some(long) = raw.strip_prefix("--") {
            let (name, text) = long.split_once('=').unwrap_or((long, ""));
            if name.starts_with('s') && "split-string".starts_with(name) {
                return match text {
                    "" => own(at + 2, next),
                    text => own(at + 1, text),
                };
            }
        } else if let Some(short) = raw.strip_prefix('-') {
            match short.split_once('S') {
                Some((_, "")) => return own(at + 2, next),
                Some((_, text)) => return own(at + 1, text),
                None => value = matches!(short, "u" | "C" | "P"),
            }
        } else if !given && !raw.contains('=') {
            return None;
        }
    }
    None
}
/// Whether it is a shell that runs what comes through a pipe: `bash -s` and `ssh x sh` do, and
/// `sh x`, `sh -c x` and `ssh x cat` read it as any other program.
fn listens(words: &[Word]) -> bool {
    if shell::sourced(words).is_some() {
        return true;
    }
    let shell = |w: &Word| RUNS[..PROGRAMS].contains(&program(&w.low));
    let far = |w: &Word| FAR.contains(&program(&w.low));
    let place = words.iter().position(far).filter(|at| leads(&words[..*at]));
    if let Some(at) = words.iter().position(shell) {
        if place.is_none_or(|place| place > at) && !leads(&words[..at]) {
            return false;
        }
        let rest = &words[at + 1..];
        let short = |w: &Word, letter: char| letters(&w.raw).is_some_and(|l| l.contains(letter));
        let mut files = rest.iter().enumerate().filter(|(i, w)| {
            let value = *i > 0 && short(&rest[i - 1], 'o');
            !w.raw.starts_with(['-', '+']) && !value && !shell::is_input(w)
        });
        return !rest.iter().any(|w| short(w, 'c'))
            && (files.next().is_none() || rest.iter().any(|w| short(w, 's')));
    }
    let Some(at) = place else {
        return false;
    };
    let rest = &words[at + 1..];
    match program(&words[at].low) {
        // Behind the place stands a command, and without one it is a shell.
        "ssh" => shell::remote(rest).is_none(),
        "su" | "wsl" => !rest
            .iter()
            .any(|w| letters(&w.raw).is_some_and(|l| l.contains('c'))),
        _ => false,
    }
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
