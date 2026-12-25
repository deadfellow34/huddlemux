//! What one sub-agent did, read from the log that the assistant keeps of it: its task,
//! its steps and its answer. Claude Code writes that into a folder beside the log of the
//! chat, Codex keeps it as a chat of its own. Nothing here writes to them.
use super::{
    WINDOW,
    follow::{grown, speaks},
    story::{Entry, Reader, first},
};
use crate::{
    chat::Chat,
    index::Index,
    json::{self, Value},
    model::{Provider, safe_id},
};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

/// Of a longer log only the task and the end are read.
const WHOLE: u64 = 24 * WINDOW;
const END: u64 = 8 * WINDOW;
/// Folders with the logs of workflows that are looked into.
const RUNS: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Same,
    /// New entries, and steps of which more is known now.
    News(Vec<Entry>),
    /// The log was written anew. What was read before does not count.
    Anew,
}
pub struct Aide {
    path: PathBuf,
    provider: Provider,
    /// Codex copies what the chat had said before into the log. The rows of the
    /// sub-agent begin with this number.
    from: u64,
    /// Everything before it was read.
    at: u64,
    /// The length of the log at the last look.
    len: u64,
    reader: Reader,
    cut: bool,
    sealed: bool,
}

/// The log of a sub-agent of this chat, by the name that the assistant gave it.
pub fn find(index: &Index, chat: &Chat, id: &str) -> Option<PathBuf> {
    if !safe_id(id) {
        return None;
    }
    match chat.connection.provider() {
        Provider::Claude if chat.connection.subscription() => {
            let log = index.transcript(Provider::Claude, chat.id.as_deref()?, &chat.cwd)?;
            beside(&log, id)
        }
        Provider::Codex if chat.connection.subscription() => {
            thread(&index.home(Provider::Codex).join("sessions"), id, 0)
        }
        Provider::Acp(crate::connection::Profile::Antigravity) => {
            crate::chat::antigravity_transcript(id)
        }
        _ => None,
    }
}
/// Beside the log of a chat of Claude Code. A link is no log here.
pub fn beside(log: &Path, id: &str) -> Option<PathBuf> {
    if !safe_id(id) {
        return None;
    }
    let name = format!("agent-{id}.jsonl");
    let folder = log.with_extension("").join("subagents");
    let there = |dir: &Path| Some(dir.join(&name)).filter(|path| file(path));
    there(&folder).or_else(|| {
        let runs = fs::read_dir(folder.join("workflows")).ok()?;
        let runs = runs.flatten().take(RUNS);
        let mut runs = runs.filter(|run| run.file_type().is_ok_and(|kind| kind.is_dir()));
        runs.find_map(|run| there(&run.path()))
    })
}
fn file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}
/// The newest log of Codex with this name, if it is the one of a sub-agent.
fn thread(dir: &Path, id: &str, depth: u8) -> Option<PathBuf> {
    let mut folders = Vec::new();
    for item in fs::read_dir(dir).ok()?.flatten() {
        let Ok(kind) = item.file_type() else { continue };
        if kind.is_dir() && depth < 4 {
            folders.push(item.path());
            continue;
        }
        let name = item.file_name();
        let stem = name.to_str().and_then(|name| name.strip_suffix(".jsonl"));
        let named = stem.and_then(|stem| stem.strip_suffix(id));
        if kind.is_file() && named.is_some_and(|s| s.ends_with('-')) && owned(&item.path(), id) {
            return Some(item.path());
        }
    }
    folders.sort_unstable();
    let mut folders = folders.iter().rev();
    folders.find_map(|dir| thread(dir, id, depth + 1))
}
fn owned(path: &Path, id: &str) -> bool {
    let line = File::open(path).and_then(|mut file| first(&mut file));
    let line = line.unwrap_or_default();
    json::parse(&line).is_some_and(|v| {
        let p = &v["payload"];
        p["id"].text() == id && p["source"]["subagent"].exists()
    })
}

impl Aide {
    /// `chat` is the one that the sub-agent works for.
    pub fn open(path: &Path, chat: &Chat) -> io::Result<Self> {
        let head = first(&mut File::open(path)?)?;
        let start = |v: Value<'_>| v["payload"]["subagent_history_start_ordinal"].number();
        Ok(Self {
            path: path.to_owned(),
            provider: chat.connection.provider(),
            from: json::parse(&head).and_then(start).unwrap_or(0),
            at: 0,
            len: 0,
            reader: Reader::within(chat, &head),
            cut: false,
            sealed: false,
        })
    }
    /// The log is so long that its middle was left out.
    pub fn cut(&self) -> bool {
        self.cut
    }
    /// The assistant keeps the task in a form that nobody else can read.
    pub fn sealed(&self) -> bool {
        self.sealed
    }
    /// Asks only for the length of the log while nothing was added to it.
    pub fn read(&mut self) -> io::Result<Look> {
        let len = fs::metadata(&self.path)?.len();
        if len < self.at {
            return Ok(Look::Anew);
        }
        if len == self.len {
            return Ok(Look::Same);
        }
        let mut file = File::open(&self.path)?;
        if self.at == 0 && len > WHOLE {
            self.begin(&mut file, len)?
        }
        while let Some((bytes, next)) = grown(&mut file, self.at, len)? {
            for line in bytes.split(|&b| b == b'\n').filter(|line| speaks(line)) {
                if let Some(row) = json::parse(line) {
                    self.row(row)
                }
            }
            self.at = next
        }
        self.len = len;
        let news = self.reader.news();
        Ok(match news.is_empty() {
            true => Look::Same,
            false => Look::News(news),
        })
    }
    /// Takes only the task from the beginning of a long log and goes on near its end.
    fn begin(&mut self, file: &mut File, len: u64) -> io::Result<()> {
        if let Some((bytes, _)) = grown(file, 0, len)? {
            for row in bytes.split(|&b| b == b'\n').filter_map(json::parse) {
                self.sealed |= self.seals(&row);
                if row["type"].text() == "user" {
                    self.row(row);
                    break;
                }
            }
        }
        (self.at, self.cut) = (len - END, true);
        Ok(())
    }
    fn seals(&self, row: &Value<'_>) -> bool {
        let p = &row["payload"];
        let own = row["ordinal"]
            .number::<u64>()
            .is_none_or(|n| n >= self.from);
        let mut parts = p["content"].items().iter();
        self.provider == Provider::Codex
            && own
            && p["type"].text() == "agent_message"
            && parts.any(|part| part["encrypted_content"].exists())
    }
    fn row(&mut self, mut row: Value<'_>) {
        if row["ordinal"]
            .number::<u64>()
            .is_some_and(|n| n < self.from)
        {
            return;
        }
        self.sealed |= self.seals(&row);
        // Every row here is of the sub-agent. The reader would take them for those of
        // another chat.
        if let Value::Object(fields) = &mut row {
            fields.retain(|(name, _)| name != "isSidechain")
        }
        self.reader.row(row)
    }
}

#[cfg(test)]
mod tests;
