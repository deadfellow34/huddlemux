//! Which commits and which open changes are the work of one chat. Git does not know that, so
//! it is told by what the chat ran and when: a commit was made by it when it is named in a
//! command, or when it came into being while such a command ran. A file is its own when the
//! chat was the last to write it.
use super::{
    Path, Result,
    log::{self, Entry},
    status::{Change, Kind, Status},
};
use std::{
    collections::HashMap,
    path::{Component, PathBuf},
    time::UNIX_EPOCH,
};

/// A commit can follow this long after its command, which then goes on in the background.
const LATE: i64 = 6 * 60 * 60;
/// Of a command that ran longer only the commits count that it names: others may have made
/// some of their own meanwhile.
const SHORT: i64 = 15 * 60;
/// The clock of the log and the one of the files differ by this much at most.
const SLACK: i64 = 2;
/// So many letters of a first line are looked for in a command, and as many it needs.
const LONG: usize = 60;
const LEAST: usize = 12;

/// Something that the chat did, with the seconds in which it did it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Act {
    pub from: i64,
    /// None while it runs, and when its end was never logged.
    pub to: Option<i64>,
    /// The command.
    pub words: String,
    /// Ids that its output names. Only of a command that is about a commit.
    pub ids: Vec<String>,
    /// Files that a tool for files wrote.
    pub files: Vec<String>,
    /// The folder in which it began, when the log tells it.
    pub dir: String,
    /// The log says that the command ran and did not fail. One that nobody allowed did not.
    pub ran: bool,
}
impl Act {
    fn end(&self) -> i64 {
        self.to.unwrap_or(self.from + 60)
    }
    fn during(&self, at: i64) -> bool {
        (self.from - SLACK..=self.end() + SLACK).contains(&at)
    }
    /// It says how a commit begins that somebody wrote after it had started. Letters that a
    /// shell writes otherwise are passed over.
    fn names(&self, commit: &Entry, first: i64) -> bool {
        let near = (self.from - SLACK..=self.end() + LATE).contains(&first);
        if !near || commit.subject.chars().count() < LEAST {
            return false;
        }
        let mut rest = self.words.as_str();
        opening(&commit.subject)
            .split(|c| "\"'`\\$!".contains(c))
            .all(|part| {
                let found = rest.find(part);
                rest = found.map_or("", |at| &rest[at + part.len()..]);
                found.is_some()
            })
    }
    /// It told the id of what it made, as `git commit` does. Whoever waits for the commit of
    /// another chat tells it as well, but such a command does not speak of one.
    fn prints(&self, commit: &Entry) -> bool {
        self.during(commit.at)
            && self.words.contains("commit")
            && self.ids.iter().any(|id| commit.id.starts_with(id.as_str()))
    }
}

/// What a chat has done, as far as it can still be seen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mine {
    /// Newest first.
    pub commits: Vec<Entry>,
    /// Files that are not committed, by their path from the root of the repository.
    pub files: Vec<String>,
}

/// `acts` in any order, `status` as it was just read. The repository can be in a folder below
/// `dir`, the one of the chat.
pub fn mine(dir: &Path, status: &Status, acts: &[Act]) -> Result<Mine> {
    let Some(from) = acts.iter().map(|act| act.from).min() else {
        return Ok(Mine::default());
    };
    let mut commits = log::recent(&status.root, from - SLACK)?;
    let mut own = own(acts, &commits).into_iter();
    commits.retain(|_| own.next() == Some(true));
    // A rebase leaves the old one on another branch.
    let mut known = std::collections::HashSet::new();
    commits.retain(|(entry, first)| known.insert((entry.subject.clone(), *first)));
    let wrote = written(dir, &status.root, acts);
    let when = |change: &Change| {
        let wrote = wrote.get(&change.path).copied();
        wrote.or_else(|| removed(change, acts))
    };
    let changes = status.changes.iter();
    let mut own: HashMap<&str, i64> = changes.filter_map(|c| Some((&*c.path, when(c)?))).collect();
    let paths: Vec<_> = own.keys().copied().collect();
    // What was committed since then, by whomever, is no longer open.
    for (path, at) in log::committed(&status.root, from - SLACK, &paths)? {
        if own.get(&*path).is_some_and(|wrote| *wrote <= at) {
            own.remove(&*path);
        }
    }
    let files = status.changes.iter();
    let files = files.filter(|c| own.contains_key(&*c.path) || touched(&status.root, c, acts));
    Ok(Mine {
        files: files.map(|change| change.path.clone()).collect(),
        commits: commits.into_iter().map(|(entry, _)| entry).collect(),
    })
}
/// Which of the commits these acts have made.
fn own(acts: &[Act], commits: &[(Entry, i64)]) -> Vec<bool> {
    let mut own = vec![false; commits.len()];
    for act in acts.iter().filter(|act| act.words.contains("git")) {
        let named = |(entry, first): &(Entry, i64)| act.names(entry, *first) || act.prints(entry);
        let mut found: Vec<usize> = (0..commits.len()).filter(|i| named(&commits[*i])).collect();
        if found.is_empty() && commits_with(&act.words) && act.end() - act.from <= SHORT {
            let during = |i: &usize| act.during(commits[*i].0.at);
            found = (0..commits.len()).filter(during).collect()
        }
        for i in found {
            own[i] = true
        }
    }
    own
}
/// The start of a first line. More of it would find no other one.
fn opening(subject: &str) -> &str {
    let end = subject.char_indices().nth(LONG);
    end.map_or(subject, |(at, _)| &subject[..at])
}
/// Whether a command makes a commit: "git commit", also with options between the words.
fn commits_with(words: &str) -> bool {
    const DEEDS: [&str; 5] = ["commit", "merge", "cherry-pick", "revert", "am"];
    words.lines().any(|line| {
        let mut left = 0u8;
        line.split_whitespace().any(|word| {
            let word = word.trim_matches(|c: char| "\"'`();&|$".contains(c));
            if word == "git" || word.ends_with("/git") || word.ends_with("git.exe") {
                left = 8;
                return false;
            }
            let near = left > 0;
            left = left.saturating_sub(1);
            near && DEEDS.contains(&word)
        })
    })
}
/// The files of the repository that a tool wrote, by their path from its root, and when it
/// did so last. A tool tells a whole path, or one from the folder of the chat.
fn written(dir: &Path, root: &Path, acts: &[Act]) -> HashMap<String, i64> {
    let mut places: HashMap<&str, Option<String>> = HashMap::new();
    let mut wrote = HashMap::new();
    for act in acts {
        for file in &act.files {
            let place = places
                .entry(file)
                .or_insert_with(|| within(dir, root, file));
            if let Some(path) = place {
                let at = wrote.entry(path.clone()).or_insert(i64::MIN);
                *at = act.end().max(*at)
            }
        }
    }
    wrote
}
fn within(dir: &Path, root: &Path, file: &str) -> Option<String> {
    let whole = plain(&dir.join(file));
    // The folder can have been opened through a link.
    let real = |path: &Path| path.canonicalize().ok();
    let below = below(&whole, root).or_else(|| {
        let folder = whole.ancestors().skip(1).find_map(real)?;
        let depth = whole
            .ancestors()
            .skip(1)
            .position(|path| real(path).is_some())?;
        let names: Vec<_> = whole.components().collect();
        let rest: PathBuf = names[names.len().checked_sub(depth + 1)?..]
            .iter()
            .collect();
        self::below(&folder.join(rest), &real(root)?)
    })?;
    let names = below.iter().map(|name| name.to_string_lossy());
    Some(names.collect::<Vec<_>>().join("/")).filter(|path| !path.is_empty())
}
/// "a/../b" is "b".
fn plain(path: &Path) -> PathBuf {
    let mut whole = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                whole.pop();
            }
            Component::CurDir => {}
            part => whole.push(part),
        }
    }
    whole
}
/// What stands behind `root`. Windows and macOS do not tell large letters from small ones.
fn below(path: &Path, root: &Path) -> Option<PathBuf> {
    let mut rest = path.components();
    for part in root.components() {
        let here = rest.next()?;
        let same = |a: Component<'_>, b: Component<'_>| {
            let small = |part: Component<'_>| part.as_os_str().to_string_lossy().to_lowercase();
            a == b || cfg!(any(windows, target_os = "macos")) && small(a) == small(b)
        };
        if !same(here, part) {
            return None;
        }
    }
    Some(rest.as_path().to_owned())
}
/// The commands that name a file. The time tells which file of that name was meant.
fn naming<'a>(change: &'a Change, acts: &'a [Act]) -> impl Iterator<Item = &'a Act> {
    let name = change.path.rsplit('/').next().unwrap_or_default();
    acts.iter().filter(move |act| act.words.contains(name))
}
/// When a command took the file away. Nothing is left that could have a time.
fn removed(change: &Change, acts: &[Act]) -> Option<i64> {
    let removes = |act: &&Act| {
        let mut words = act.words.split_whitespace();
        words.any(|word| matches!(word, "rm" | "mv"))
    };
    let acts = naming(change, acts).filter(|_| change.kind == Kind::Deleted);
    acts.filter(removes).map(Act::end).max()
}
/// A command that names the file ran when it changed.
fn touched(root: &Path, change: &Change, acts: &[Act]) -> bool {
    let about = root.join(&change.path).symlink_metadata();
    let written = about.and_then(|about| about.modified()).ok();
    let written = written.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    written.is_some_and(|at| naming(change, acts).any(|act| act.during(at.as_secs() as i64)))
}

#[cfg(test)]
mod tests;
