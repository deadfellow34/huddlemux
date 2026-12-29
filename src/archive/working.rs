//! How many sub-agents of a chat of Claude Code are at work, for a list that does not
//! follow the chat. Its own log is silent while they go on after the answer, so the list
//! would call it idle.
use super::{
    WINDOW,
    follow::{End, SILENCE},
};
use crate::{chat, json, time};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// So long after its last message a chat can still have sub-agents that work.
pub const PATIENCE: i64 = 12 * 60 * 60;
/// Folders of workflows that are looked into, the newest ones.
const RUNS: usize = 8;
/// Logs of one chat that are looked into, the newest ones.
const MOST: usize = 128;
/// What is read of a journal, and of the first line of a log.
const JOURNAL: u64 = 4 * WINDOW;
const LINE: u64 = 64 * 1024;

/// The sub-agents of one chat that work now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Crew {
    pub agents: usize,
    /// When the oldest of them began, in Unix seconds.
    pub since: Option<i64>,
    /// When one of them last wrote something.
    pub heard: i64,
}
impl Crew {
    /// The same news for a reader of the list, whatever they wrote meanwhile.
    fn like(&self, other: &Self) -> bool {
        (self.agents, self.since) == (other.agents, other.since)
    }
}
struct Seen {
    len: u64,
    runs: bool,
    begun: Option<i64>,
}
/// What is known from the last look, so that a log that did not grow is not read again.
#[derive(Default)]
pub struct Working {
    logs: HashMap<PathBuf, Seen>,
    /// Who has given a result, by the journal of a workflow.
    done: HashMap<PathBuf, (u64, HashSet<String>)>,
    told: HashMap<PathBuf, Crew>,
}
impl Working {
    /// The sub-agents of the chat with this log.
    pub fn of(&mut self, log: &Path) -> Crew {
        let base = log.with_extension("").join("subagents");
        let from = time::now() - SILENCE;
        let mut logs = Vec::new();
        for folder in folders(&base) {
            self.list(&folder, from, &mut logs)
        }
        logs.sort_by_key(|(_, _, written)| std::cmp::Reverse(*written));
        logs.truncate(MOST);
        let mut crew = Crew::default();
        for (path, len, written) in logs {
            let seen = self.look(&path, len);
            if seen.runs {
                crew.agents += 1;
                crew.heard = crew.heard.max(written);
                crew.since = match (crew.since, seen.begun) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                }
            }
        }
        crew
    }
    /// Keeps these for the next look and says whether something is new about them.
    pub fn tell(&mut self, all: HashMap<PathBuf, Crew>) -> bool {
        let same = |(path, crew): (&PathBuf, &Crew)| {
            self.told.get(path).copied().unwrap_or_default().like(crew)
        };
        let none = Crew::default();
        let gone = |(path, crew): (&PathBuf, &Crew)| !all.contains_key(path) && !crew.like(&none);
        let new = !all.iter().all(same) || self.told.iter().any(gone);
        let home = |path: &Path| {
            all.keys()
                .any(|log| path.starts_with(log.with_extension("")))
        };
        self.logs.retain(|path, _| home(path));
        self.done.retain(|path, _| home(path));
        self.told = all;
        new
    }
    fn list(&mut self, folder: &Path, from: i64, logs: &mut Vec<(PathBuf, u64, i64)>) {
        let mut found = Vec::new();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(agent) else {
                continue;
            };
            // A link is no log here, and its metadata would be that of the link.
            let Some(meta) = entry.metadata().ok().filter(|m| m.is_file()) else {
                continue;
            };
            let written = meta.modified().map_or(0, time::seconds);
            if written >= from {
                found.push((id.to_owned(), entry.path(), meta.len(), written))
            }
        }
        if found.is_empty() {
            return;
        }
        let done = self.results(&folder.join("journal.jsonl"));
        let left = found.into_iter().filter(|(id, ..)| !done.contains(id));
        logs.extend(left.map(|(_, path, len, written)| (path, len, written)))
    }
    /// The journal of a workflow names those that have given their result.
    fn results(&mut self, path: &Path) -> &HashSet<String> {
        let len = fs::symlink_metadata(path)
            .ok()
            .filter(|m| m.is_file())
            .map_or(0, |m| m.len());
        let known = self.done.entry(path.to_owned()).or_default();
        if known.0 != len {
            *known = (len, read(path, len).unwrap_or_default())
        }
        &known.1
    }
    fn look(&mut self, path: &Path, len: u64) -> &Seen {
        let old = self.logs.get(path);
        if old.is_none_or(|old| old.len != len) {
            let before = old.map(|old| {
                let end = End {
                    runs: old.runs,
                    answered: None,
                };
                (old.len, end)
            });
            let before = before.filter(|(old, _)| *old <= len);
            let runs = End::of_aide(path, before).is_ok_and(|end| end.runs);
            let begun = old.and_then(|old| old.begun).or_else(|| begun(path));
            self.logs.insert(path.to_owned(), Seen { len, runs, begun });
        }
        &self.logs[path]
    }
}
/// The folder of the chat and those of its newest workflows.
fn folders(base: &Path) -> Vec<PathBuf> {
    let Ok(true) = fs::symlink_metadata(base).map(|m| m.is_dir()) else {
        return Vec::new();
    };
    let runs = fs::read_dir(base.join("workflows")).into_iter().flatten();
    let mut runs: Vec<_> = runs
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("wf_"))
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| m.is_dir())?;
            Some((meta.modified().map_or(0, time::seconds), e.path()))
        })
        .collect();
    runs.sort_by(|a, b| b.cmp(a));
    let runs = runs.into_iter().take(RUNS).map(|(_, path)| path);
    std::iter::once(base.to_owned()).chain(runs).collect()
}
fn agent(name: &str) -> Option<&str> {
    name.strip_prefix("agent-")?.strip_suffix(".jsonl")
}
fn read(path: &Path, len: u64) -> std::io::Result<HashSet<String>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(len.saturating_sub(JOURNAL)))?;
    let mut bytes = Vec::new();
    file.take(JOURNAL).read_to_end(&mut bytes)?;
    let rows = bytes.split(|&b| b == b'\n').filter_map(json::parse);
    let results = rows.filter(|row| row["type"].text() == "result");
    Ok(results
        .map(|row| row["agentId"].text().to_owned())
        .collect())
}
/// The time of its first message.
fn begun(path: &Path) -> Option<i64> {
    let mut line = Vec::new();
    let file = BufReader::new(File::open(path).ok()?);
    file.take(LINE).read_until(b'\n', &mut line).ok()?;
    chat::logged(&json::parse(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, time::Duration};

    struct Place(PathBuf);
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Place {
        fn new(name: &str) -> Self {
            let name = format!("ortak-working-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("a/subagents/workflows/wf_1")).unwrap();
            Self(dir)
        }
        fn log(&self) -> PathBuf {
            self.0.join("a.jsonl")
        }
        fn add(&self, file: &str, row: &str) -> PathBuf {
            let path = self.0.join("a/subagents").join(file);
            let mut open = File::options().create(true).append(true).open(&path);
            writeln!(open.as_mut().unwrap(), "{row}").unwrap();
            path
        }
    }
    fn row(kind: &str, minute: u8, message: &str) -> String {
        format!(
            r#"{{"type":"{kind}","isSidechain":true,"timestamp":"2026-12-20T07:{minute}:00.000Z","message":{message}}}"#
        )
    }
    const ASKED: &str = r#"{"content":"Bak"}"#;
    const DONE: &str = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"Bitti"}]}"#;

    #[test]
    fn those_that_still_work_are_counted_from_the_first_one_on() {
        let p = Place::new("count");
        let mut w = Working::default();
        assert_eq!(w.of(&p.log()), Crew::default());
        p.add("agent-1.jsonl", &row("user", 41, ASKED));
        p.add("agent-2.jsonl", &row("user", 40, ASKED));
        p.add("agent-2.meta.json", "{}");
        p.add("workflows/wf_1/agent-3.jsonl", &row("user", 45, ASKED));
        let crew = w.of(&p.log());
        assert_eq!((crew.agents, crew.since), (3, Some(1_797_752_400)));
        assert!(crew.heard > crew.since.unwrap());
        // The second one has its answer, the third one gave a result to its workflow.
        p.add("agent-2.jsonl", &row("assistant", 46, DONE));
        let result = r#"{"type":"result","agentId":"3"}"#;
        p.add("workflows/wf_1/journal.jsonl", result);
        let crew = w.of(&p.log());
        assert_eq!((crew.agents, crew.since), (1, Some(1_797_752_460)));
    }
    #[test]
    fn one_that_was_silent_for_long_is_no_longer_counted() {
        let p = Place::new("silent");
        let path = p.add("agent-1.jsonl", &row("user", 40, ASKED));
        let mut w = Working::default();
        assert_eq!(w.of(&p.log()).agents, 1);
        let ago = Duration::from_secs(SILENCE as u64 + 60);
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::now() - ago)
            .unwrap();
        assert_eq!(w.of(&p.log()).agents, 0);
    }
    #[test]
    fn only_a_new_number_is_news() {
        let mut w = Working::default();
        let one = |agents, heard| {
            let crew = Crew {
                agents,
                since: (agents > 0).then_some(5),
                heard,
            };
            HashMap::from([(PathBuf::from("/a.jsonl"), crew)])
        };
        assert!(!w.tell(one(0, 0)));
        assert!(w.tell(one(2, 10)));
        assert!(!w.tell(one(2, 20)));
        assert!(w.tell(HashMap::new()));
        assert!(!w.tell(HashMap::new()));
    }
}
