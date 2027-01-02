//! What one sub-agent did, read from the log that the assistant keeps of it: its task,
//! its steps and its answer. Claude Code writes that into a folder beside the log of the
//! chat, Codex keeps it as a chat of its own. Nothing here writes to them.
use super::{
    WINDOW,
    follow::{grown, speaks},
    story::{Entry, Reader, first},
    whole::Whole,
};
use crate::{
    agents::{MAX_ASSIGNMENT, assignment_text, placeholder},
    chat::{self, Chat},
    connection::Connection,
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
const FRAME: &str = "[Workflow harness";
/// So far up it is looked for the chat that a sub-agent of a sub-agent of Codex belongs to.
const DEEP: usize = 8;
const FRAMED: &str = "The computed task text follows:\n";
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
#[derive(Clone, Copy, PartialEq, Eq)]
enum Task {
    Unknown,
    Visible,
    Withheld,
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
    task: Task,
    whole: Option<Whole>,
}

/// The chat as the assistant sees it that keeps the log. Another one than that of the chat
/// does it when Huddlemux runs the sub-agent (`hands`).
pub fn kept_by(chat: &Chat, by: Option<Provider>) -> Chat {
    let mut chat = chat.clone();
    if by == Some(Provider::Codex) && chat.connection != Connection::Codex {
        (chat.connection, chat.account) = (Connection::Codex, Default::default());
        (chat.id, chat.source) = (None, None)
    }
    chat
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
            let homes = index.homes(Provider::Codex).into_iter();
            let mut logs = homes.filter(|(account, _)| *account == chat.account);
            logs.find_map(|(_, home)| thread(&home.join("sessions"), id, 0))
        }
        Provider::Acp(crate::connection::Profile::Antigravity) => {
            crate::chat::antigravity_transcript(id)
        }
        _ => None,
    }
}
/// The same by the name that a row told to another computer (`Agent::alias`), with the one
/// that the assistant gave it. Only the sub-agents of this very chat are looked at, also
/// those of its earlier turns.
pub fn find_alias(index: &Index, chat: &Chat, alias: &str) -> Option<(String, PathBuf)> {
    let own = chat.id.as_deref()?;
    match chat.connection.provider() {
        Provider::Claude if chat.connection.subscription() => {
            let log = index.transcript(Provider::Claude, own, &chat.cwd)?;
            let id = ids_beside(&log).find(|id| goes_by(id, alias))?;
            let path = beside(&log, &id)?;
            Some((id, path))
        }
        Provider::Codex if chat.connection.subscription() => {
            let homes = index.homes(Provider::Codex).into_iter();
            let mut logs = homes.filter(|(account, _)| *account == chat.account);
            logs.find_map(|(_, home)| thread_alias(&home.join("sessions"), alias, own))
        }
        _ => None,
    }
}
fn goes_by(id: &str, alias: &str) -> bool {
    safe_id(id) && crate::chores::alias(id) == alias
}
fn thread_alias(sessions: &Path, alias: &str, chat: &str) -> Option<(String, PathBuf)> {
    // The name of the log ends with the one of the thread, which has the same sign in it.
    let named = |stem: &str| {
        let mut ids = stem.match_indices('-').map(|(at, _)| &stem[at + 1..]);
        ids.find(|id| goes_by(id, alias)).map(str::to_owned)
    };
    let found = rollout(sessions, &named, 0);
    found.filter(|(id, path)| under(sessions, id, path, chat))
}
/// What the sub-agents of a chat of Claude Code are called.
fn ids_beside(log: &Path) -> impl Iterator<Item = String> + use<> {
    let folder = log.with_extension("").join("subagents");
    let runs = fs::read_dir(folder.join("workflows")).into_iter().flatten();
    let runs = runs.flatten().take(RUNS);
    let runs = runs.filter(|run| run.file_type().is_ok_and(|kind| kind.is_dir()));
    let folders = std::iter::once(folder).chain(runs.map(|run| run.path()));
    let logs = folders.flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten());
    logs.filter_map(|log| {
        let name = log.file_name();
        let id = name.to_str()?.strip_prefix("agent-")?;
        Some(id.strip_suffix(".jsonl")?.to_owned())
    })
}
/// A sub-agent of Codex works for this chat, or for another sub-agent of it.
fn under(sessions: &Path, id: &str, path: &Path, chat: &str) -> bool {
    let (mut id, mut path) = (id.to_owned(), path.to_owned());
    for _ in 0..DEEP {
        let head = File::open(&path).and_then(|mut file| first(&mut file));
        let head = head.unwrap_or_default();
        let parent = json::parse(&head)
            .and_then(|v| Some(crate::parse::codex_parent(&v["payload"], &id)?.to_owned()));
        let Some(parent) = parent.filter(|parent| safe_id(parent)) else {
            return false;
        };
        if parent == chat {
            return true;
        }
        let Some(next) = thread(sessions, &parent, 0) else {
            return false;
        };
        (id, path) = (parent, next)
    }
    false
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
    let named = |stem: &str| {
        let before = stem.strip_suffix(id)?;
        before.ends_with('-').then(|| id.to_owned())
    };
    rollout(dir, &named, depth).map(|(_, path)| path)
}
/// The same for one whose name is found in that of its log.
fn rollout(
    dir: &Path,
    named: &dyn Fn(&str) -> Option<String>,
    depth: u8,
) -> Option<(String, PathBuf)> {
    let mut folders = Vec::new();
    for item in fs::read_dir(dir).ok()?.flatten() {
        let Ok(kind) = item.file_type() else { continue };
        if kind.is_dir() && depth < 4 {
            folders.push(item.path());
            continue;
        }
        let name = item.file_name();
        let stem = name.to_str().and_then(|name| name.strip_suffix(".jsonl"));
        let id = stem.filter(|_| kind.is_file()).and_then(named);
        if let Some(id) = id.filter(|id| owned(&item.path(), id)) {
            return Some((id, item.path()));
        }
    }
    folders.sort_unstable();
    let mut folders = folders.iter().rev();
    folders.find_map(|dir| rollout(dir, named, depth + 1))
}
fn owned(path: &Path, id: &str) -> bool {
    let line = File::open(path).and_then(|mut file| first(&mut file));
    let line = line.unwrap_or_default();
    json::parse(&line).is_some_and(|v| {
        let p = &v["payload"];
        // One that a command of the chat has started is no sub-agent for Codex.
        let hired =
            p["thread_source"].text() == "subagent" || p["originator"].text() == "codex_exec";
        p["id"].text() == id && (hired || p["source"]["subagent"].exists())
    })
}

/// Plain strings next to protected content can be routing metadata.
fn protected(message: &Value<'_>) -> bool {
    let marked = |v: &Value<'_>| {
        v["encrypted_content"].exists()
            || v["encryptedContent"].exists()
            || matches!(v["type"].text(), "encrypted_content" | "encryptedContent")
    };
    marked(message) || message["content"].items().iter().any(marked)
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
            task: Task::Unknown,
            whole: Whole::beside(path, chat.connection.provider()),
        })
    }
    /// The log is so long that its middle was left out.
    pub fn cut(&self) -> bool {
        self.cut
    }
    /// The child log's initial instruction was not available as plain text.
    pub fn sealed(&self) -> bool {
        self.task == Task::Withheld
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
        let sealed = self.sealed();
        if self.at == 0 && len > WHOLE {
            self.begin(&mut file, len)?
        }
        while let Some((bytes, next)) = grown(&mut file, self.at, len)? {
            let bytes = match &mut self.whole {
                Some(whole) => whole.restore(bytes),
                None => bytes,
            };
            for line in bytes.split(|&b| b == b'\n').filter(|line| speaks(line)) {
                if let Some(row) = json::parse(line) {
                    self.row(row)
                }
            }
            self.at = next
        }
        self.len = len;
        let news = self.reader.news();
        Ok(match news.is_empty() && sealed == self.sealed() {
            true => Look::Same,
            false => Look::News(news),
        })
    }
    /// Takes only the task from the beginning of a long log and goes on near its end.
    fn begin(&mut self, file: &mut File, len: u64) -> io::Result<()> {
        // A fork may begin with several windows copied from its parent. Keep
        // the scan bounded even when the provider kept a very large history.
        self.at = len - END;
        let mut at = 0;
        let limit = if self.provider == Provider::Codex {
            END.min(self.at)
        } else {
            self.at
        };
        'head: while let Some((bytes, next)) = grown(file, at, limit)? {
            at = next;
            for row in bytes.split(|&b| b == b'\n').filter_map(json::parse) {
                if self.provider == Provider::Codex {
                    if !self.own(&row) {
                        continue;
                    }
                    let consumed = self.instruction(&row);
                    if self.task == Task::Unknown {
                        continue;
                    }
                    if !consumed {
                        self.reader.row(row);
                    }
                    break 'head;
                } else if row["type"].text() == "user" {
                    self.row(row);
                    break 'head;
                }
            }
            if self.provider != Provider::Codex {
                break;
            }
        }
        if self.provider == Provider::Codex && self.task == Task::Unknown {
            // A direction in the tail must not be promoted to the initial task.
            self.task = Task::Withheld;
        }
        self.cut = true;
        Ok(())
    }
    fn own(&self, row: &Value<'_>) -> bool {
        self.from == 0
            || row["ordinal"]
                .number::<u64>()
                .is_some_and(|n| n >= self.from)
    }
    /// Only the first instruction belongs at the top. A later agent message
    /// can be a follow-up, and mixed envelopes include routing text. True
    /// when this row has already been handled and must skip normal parsing.
    fn instruction(&mut self, row: &Value<'_>) -> bool {
        let p = &row["payload"];
        if row["type"].text() == "event_msg" {
            let message = match p["type"].text() {
                "user_message" => p,
                "item_completed" if p["item"]["type"].text() == "UserMessage" => &p["item"],
                _ => return false,
            };
            if protected(message) {
                if self.task == Task::Unknown {
                    self.task = Task::Withheld;
                }
                return true;
            }
            let mut hidden = false;
            chat::message(row, false, Provider::Codex, |user, text, _| {
                if user && !text.trim().is_empty() {
                    if self.task == Task::Unknown {
                        hidden = assignment_text(text).is_none();
                        self.task = if hidden {
                            Task::Withheld
                        } else {
                            Task::Visible
                        };
                    } else {
                        hidden = placeholder(text);
                    }
                }
            });
            return hidden;
        }
        if self.task != Task::Unknown
            || row["type"].text() != "response_item"
            || p["type"].text() != "agent_message"
        {
            return false;
        }
        let parts = p["content"].items();
        if protected(p) {
            self.task = Task::Withheld;
            return true;
        }
        if parts.is_empty() || !parts.iter().all(|c| c["type"].text() == "input_text") {
            return false;
        }
        let mut words = String::new();
        for part in parts {
            let text = part["text"].text();
            if words.len() + text.len() > MAX_ASSIGNMENT {
                self.task = Task::Withheld;
                return true;
            }
            words.push_str(text);
        }
        let Some(text) = assignment_text(&words) else {
            self.task = Task::Withheld;
            return true;
        };
        self.reader.assignment(&text, chat::logged(row));
        self.task = Task::Visible;
        true
    }
    fn row(&mut self, mut row: Value<'_>) {
        if !self.own(&row) {
            return;
        }
        if self.provider == Provider::Codex && self.instruction(&row) {
            return;
        }
        // Every row here is of the sub-agent. The reader would take them for those of
        // another chat.
        if let Value::Object(fields) = &mut row {
            fields.retain(|(name, _)| name != "isSidechain")
        }
        if self.provider == Provider::Claude {
            unframe(&mut row)
        }
        self.reader.row(row)
    }
}
/// A workflow of Claude Code tells its agents who has written their task, and moves each line
/// of it to the right. Whoever reads the log wants the task.
fn unframe(row: &mut Value<'_>) {
    let task = row["message"]["content"].text();
    let framed = row["type"].text() == "user" && task.starts_with(FRAME);
    let Some((_, task)) = task.split_once(FRAMED).filter(|_| framed) else {
        return;
    };
    let lines = task
        .lines()
        .map(|line| line.strip_prefix("  ").unwrap_or(line));
    let task = lines.collect::<Vec<_>>().join("\n");
    if let Some(content) = row.entry("message").and_then(|m| m.entry("content")) {
        *content = Value::String(task.into())
    }
}

#[cfg(test)]
mod tests;
