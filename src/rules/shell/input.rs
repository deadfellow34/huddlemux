//! What a command does with its input: a shell runs it, and `cat` only keeps it.
use super::{Command, SHELLS, Word, commands, program};
use crate::rules::words::{leads, letters};

/// What these read is a text.
const TEXTS: [&str; 5] = ["cat", "tee", "git", "gh", "glab"];
/// These read nothing.
const BESIDE: [&str; 3] = ["cd", "mkdir", "chmod"];
/// The input under the name of a file.
const FILES: [&str; 3] = ["/dev/stdin", "/dev/fd/0", "/proc/self/fd/0"];

pub(in crate::rules) fn is_input(word: &Word) -> bool {
    FILES.contains(&&*word.raw)
}
/// Where the `.` stands of `. /dev/stdin`, with which a shell runs its own input. As a folder it
/// stands in many lines.
pub(in crate::rules) fn sourced(words: &[Word]) -> Option<usize> {
    let sources = |w: &Word| matches!(program(&w.low), "." | "source");
    let at = words.iter().position(sources)?;
    (leads(&words[..at]) && words.get(at + 1).is_some_and(is_input)).then_some(at)
}
/// Whether a shell in it may run what comes in.
pub(super) fn runs(command: &Command) -> bool {
    let words = &command.words;
    names(words, &SHELLS) && !stores(command) || sourced(words).is_some()
}
pub(super) fn keeps(command: &Command) -> bool {
    names(&command.words, &TEXTS) || stores(command)
}
fn names(words: &[Word], programs: &[&str]) -> bool {
    words.iter().any(|w| programs.contains(&program(&w.low)))
}
/// Where the command begins that `ssh` is given, in the words behind it. Its options may stand on
/// both sides of the place, and without a command a shell starts there.
pub(in crate::rules) fn remote<'a>(words: impl IntoIterator<Item = &'a Word>) -> Option<usize> {
    const VALUES: &str = "BbcDEeFIiJLlmOoPpQRSWw";
    let (mut place, mut value) = (false, false);
    words.into_iter().position(|word| {
        if std::mem::take(&mut value) {
            return false;
        }
        if let Some(letters) = word.raw.strip_prefix('-') {
            // What stands behind such a letter is its value: `-p22`.
            let takes = letters.find(|c| VALUES.contains(c));
            value = takes.is_some_and(|at| at + 1 == letters.len());
            return false;
        }
        std::mem::replace(&mut place, true)
    })
}
/// The line that a shell in the command has already, as in `sh -c x` and `ssh ofis x`.
fn line(words: &[&Word]) -> Option<String> {
    let [before @ .., last] = words else {
        return None;
    };
    let shell = |w: &&Word| SHELLS.contains(&program(&w.low));
    let at = before.iter().rposition(shell)?;
    if program(&before[at].low) == "ssh" {
        let rest = &words[at + 1..];
        let begin = remote(rest.iter().copied())?;
        // It puts them together itself.
        let line: Vec<_> = rest[begin..].iter().map(|w| &*w.raw).collect();
        return Some(line.join(" "));
    }
    let code = |w: &&Word| letters(&w.raw).is_some_and(|all| all.ends_with('c'));
    before.last().is_some_and(code).then(|| last.raw.clone())
}
/// `ssh x 'cat > y'` and `sh -c 'cat > y'`: only where nothing in that line could run what
/// comes in.
fn stores(command: &Command) -> bool {
    let words = command.words.iter().enumerate();
    let words = words.filter(|(at, _)| command.aside.binary_search(at).is_err());
    let words: Vec<_> = words.map(|(_, w)| w).collect();
    let Some(line) = line(&words).filter(|line| !line.contains(['$', '`'])) else {
        return false;
    };
    let all = commands(&line, 0);
    let first = |c: &Command| {
        let mut names = c.words.iter().map(|w| program(&w.low));
        names.find(|name| *name != "sudo").map(str::to_owned)
    };
    let all: Vec<_> = all.iter().filter_map(first).collect();
    let within = |name: &String, list: &[&str]| list.contains(&&**name);
    all.iter().any(|name| within(name, &TEXTS))
        && all
            .iter()
            .all(|name| within(name, &TEXTS) || within(name, &BESIDE))
}
