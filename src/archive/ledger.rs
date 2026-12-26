//! What a chat has used so far, as the logs tell that the assistant keeps of it and of its
//! sub-agents: tokens, what they would cost, the tools and the time at work, for all of the
//! chat and for each of its turns. Logs only grow, so each look goes on where the last one
//! ended.
use super::{
    deeds::{crew, log_of},
    lines,
    story::injected,
};
use crate::{
    chat::{self, Chat},
    index::Stats,
    json::{self, Value},
    model::{Provider, clean},
    parse::Calls,
};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// A record that is longer holds pictures or files. Only its time is read.
const RECORD: usize = 4 * 1024 * 1024;
/// No picture is longer.
const LINE: usize = 64 * 1024 * 1024;
/// So many calls of tools are remembered of a log, and so many different names.
const TOOLS: usize = 200_000;
const NAMES: usize = 200;
/// Letters of a name that are kept.
const NAME: usize = 60;
/// So many chats are remembered.
const CHATS: usize = 6;
/// A question of Codex stands in its log twice, one right after the other.
const TWICE: i64 = 2;
/// The assistant does not work while it waits for the answer to these.
const WAITS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];

/// One question and what was done until the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turn {
    /// When the question was logged, in Unix seconds.
    pub at: i64,
    pub stats: Stats,
    pub tools: u64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ledger {
    /// Of the chat and its sub-agents. `sub` is the share of those.
    pub stats: Stats,
    /// The names of the tools and how often each was called, the most used first.
    pub tools: Vec<(String, u64)>,
    /// How many sub-agents left a log.
    pub agents: u64,
    /// Seconds in which the assistant was at work.
    pub seconds: u64,
    /// Earlier entries omitted when a remote response is bounded.
    pub skipped_turns: usize,
    pub turns: Vec<Turn>,
    /// The logs were read to their ends.
    pub whole: bool,
}
impl Ledger {
    pub fn calls(&self) -> u64 {
        self.tools.iter().map(|(_, count)| count).sum()
    }
}

/// The chat that was looked at last comes last.
#[derive(Default)]
pub struct Ledgers(Vec<Known>);
struct Known {
    log: PathBuf,
    logs: HashMap<PathBuf, Log>,
}
impl Ledgers {
    /// None for a chat that has not begun, or that no assistant keeps a log of. It stops after
    /// about so much time, and the next look goes on from there.
    pub fn look(&mut self, chat: &Chat, time: Duration) -> Option<Ledger> {
        let agy = chat.connection
            == crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity);
        let id = if agy {
            chat.remote.as_deref().or(chat.id.as_deref())?
        } else {
            chat.id
                .as_deref()
                .filter(|_| chat.connection.subscription())?
        };
        let mut known = self.0.iter().map(|known| &known.log);
        let known = known.find(|log| log.to_string_lossy().contains(id) && log.is_file());
        let log = known.cloned().or_else(|| log_of(chat))?;
        self.read(&log, chat, time).ok()
    }
    pub fn read(&mut self, log: &Path, chat: &Chat, time: Duration) -> io::Result<Ledger> {
        let over = Instant::now() + time;
        let known = self.0.iter().position(|known| known.log == log);
        let known = known.map(|at| self.0.remove(at));
        if self.0.len() >= CHATS {
            self.0.remove(0);
        }
        self.0.push(known.unwrap_or_else(|| Known {
            log: log.to_owned(),
            logs: HashMap::new(),
        }));
        let logs = &mut self.0.last_mut().expect("it was just added").logs;
        let provider = chat.connection.provider();
        let mut whole = logs
            .entry(log.to_owned())
            .or_insert_with(|| Log::new(log, provider, false))
            .read(log, over)?;
        if provider == Provider::Claude {
            for path in crew(&log.with_extension("").join("subagents")) {
                whole &= Instant::now() < over;
                if !whole {
                    break;
                }
                let fresh = || Log::new(&path, provider, true);
                let known = logs.entry(path.clone()).or_insert_with(fresh);
                // One of a sub-agent can go away.
                whole &= known.read(&path, over).unwrap_or(true)
            }
        }
        Ok(sum(&logs[log], logs, whole))
    }
}
/// Adds up what is known. `main` is the log of the chat itself, which is among `logs`.
fn sum(main: &Log, logs: &HashMap<PathBuf, Log>, whole: bool) -> Ledger {
    let mut turns: Vec<Turn> = main.starts.iter().map(|&at| Turn::of(at)).collect();
    let mut stats = Stats::default();
    let mut tools: HashMap<&str, u64> = HashMap::new();
    let mut seen = HashSet::new();
    let subs = logs.values().filter(|log| log.sub);
    for log in std::iter::once(main).chain(subs) {
        for call in log.calls.all().iter().rev() {
            if call.key.is_some_and(|key| !seen.insert(key)) {
                continue;
            }
            let turn = turn_at(&mut turns, call.at).map(|turn| &mut turn.stats);
            for stats in std::iter::once(&mut stats).chain(turn) {
                stats.record(&call.model, call.tokens);
                if log.sub {
                    stats.sub = stats.sub.saturating_add(call.tokens.total)
                }
            }
        }
        for &(at, name) in &log.used {
            *tools.entry(&log.names[name]).or_default() += 1;
            if let Some(turn) = turn_at(&mut turns, at) {
                turn.tools += 1
            }
        }
    }
    let mut tools: Vec<_> = tools.into_iter().map(|(n, c)| (n.to_owned(), c)).collect();
    tools.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ledger {
        stats,
        tools,
        agents: logs.values().filter(|log| log.sub).count() as u64,
        seconds: main.busy,
        skipped_turns: 0,
        turns,
        whole,
    }
}
fn turn_at(turns: &mut [Turn], at: i64) -> Option<&mut Turn> {
    let after = turns.partition_point(|turn| turn.at <= at);
    turns.get_mut(after.checked_sub(1)?)
}
impl Turn {
    fn of(at: i64) -> Self {
        Self {
            at,
            ..Self::default()
        }
    }
}

/// What was read of one log.
struct Log {
    provider: Provider,
    sub: bool,
    /// Everything before it was read.
    at: u64,
    calls: Calls,
    names: Vec<String>,
    /// When a tool was called, and the place of its name.
    used: Vec<(i64, usize)>,
    /// When the user asked something.
    starts: Vec<i64>,
    /// The time of the last record, and whether the assistant waits for the user since.
    last: Option<i64>,
    waits: bool,
    busy: u64,
}
impl Log {
    fn new(path: &Path, provider: Provider, sub: bool) -> Self {
        let id = path.file_stem().unwrap_or_default().to_string_lossy();
        // Codex says in the log whose it is.
        let id = if provider == Provider::Codex { "" } else { &id };
        Self {
            provider,
            sub,
            at: 0,
            calls: Calls::new(provider, id, sub),
            names: Vec::new(),
            used: Vec::new(),
            starts: Vec::new(),
            last: None,
            waits: false,
            busy: 0,
        }
    }
    /// True when nothing is left to read.
    fn read(&mut self, path: &Path, over: Instant) -> io::Result<bool> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        if len < self.at {
            // It was written anew.
            *self = Self::new(path, self.provider, self.sub)
        }
        if len == self.at {
            return Ok(true);
        }
        file.seek(SeekFrom::Start(self.at))?;
        let mut file = BufReader::with_capacity(1024 * 1024, file);
        let mut line = Vec::new();
        while let Some(read) = lines::next(&mut file, &mut line, LINE, over)? {
            self.at += read;
            if let Ok(line) = std::str::from_utf8(&line) {
                self.line(line)
            }
        }
        Ok(Instant::now() < over)
    }
    fn line(&mut self, line: &str) {
        let has = |mark: &str| line.contains(mark);
        // Whether the row can say something, and whether work goes on with it.
        let (tells, works) = match self.provider {
            Provider::Codex => {
                let head = has("\"session_meta\"") || has("\"turn_context\"");
                let usage = has("\"token_usage_record\"") || has("\"token_count\"");
                let asked = has("\"user_message\"") || has("\"UserMessage\"");
                (head || usage || asked || has("_call\""), true)
            }
            Provider::Acp(crate::connection::Profile::Antigravity) => {
                let user = has("\"USER_INPUT\"");
                let reply = has("\"PLANNER_RESPONSE\"");
                (user || reply, reply)
            }
            _ => {
                let answer = has("\"type\":\"assistant\"");
                let result = has("\"tool_use_id\":\"");
                let asked = has("\"type\":\"user\"") || has("\"queued_command\"");
                (answer || asked && !result, answer || asked)
            }
        };
        if !tells {
            if works && let Some(at) = stamp(line) {
                self.passes(at, true)
            }
            return;
        }
        let row = (line.len() <= RECORD).then(|| json::parse(line.as_bytes()));
        if let Some(row) = row.flatten()
            && let Some(at) = chat::logged(&row)
        {
            self.row(&row, at)
        }
    }
    fn row(&mut self, row: &Value<'_>, at: i64) {
        self.calls.row(row, at);
        let codex = self.provider == Provider::Codex;
        let agy = self.provider == Provider::Acp(crate::connection::Profile::Antigravity);
        let kind = row["type"].text();
        let mut asked = false;
        if !self.sub && !injected(row) {
            chat::message(row, false, self.provider, |user, text, _| {
                asked |= user && !text.trim().is_empty()
            })
        }
        let again = self.starts.last().is_some_and(|last| at - last <= TWICE);
        let asked = asked && !(codex && again);
        let rests = match (codex, agy) {
            (true, _) => asked || kind == "turn_context",
            (_, true) => kind == "USER_INPUT",
            // What was written while it worked did not begin anything.
            (false, false) => kind == "user",
        };
        self.passes(at, !rests);
        if asked {
            self.starts.push(at)
        }
        if agy {
            if kind == "PLANNER_RESPONSE" {
                for call in row["tool_calls"].items() {
                    let name = call["name"].text();
                    if name == "update_steps" {
                        continue;
                    }
                    self.waits |= name == "ask_question";
                    self.uses(name, at);
                }
            }
            return;
        }
        if codex {
            let p = &row["payload"];
            let name = match p["type"].text() {
                "function_call" | "custom_tool_call" => p["name"].text(),
                "local_shell_call" => "shell",
                "web_search_call" => "web_search",
                _ => return,
            };
            return self.uses(name, at);
        }
        for part in row["message"]["content"].items() {
            if kind == "assistant" && part["type"].text() == "tool_use" {
                let name = part["name"].text();
                self.waits |= WAITS.contains(&name);
                self.uses(name, at)
            }
        }
    }
    /// The time of a record. `works` is off when nobody was at work before it.
    fn passes(&mut self, at: i64, works: bool) {
        let waited = std::mem::take(&mut self.waits);
        let since = self.last.map_or(0, |last| at.saturating_sub(last));
        if works && !waited {
            self.busy += u64::try_from(since).unwrap_or(0)
        }
        self.last = Some(self.last.map_or(at, |last| last.max(at)))
    }
    fn uses(&mut self, name: &str, at: i64) {
        // A tool of an MCP server has the name of the server before its own.
        let own = name.strip_prefix("mcp__").and_then(|n| n.split_once("__"));
        let name = own.map_or(name, |(_, own)| own);
        let name: String = clean(name).chars().take(NAME).collect();
        if name.is_empty() || self.used.len() >= TOOLS {
            return;
        }
        let known = self.names.iter().position(|known| *known == name);
        let place = known.unwrap_or(self.names.len());
        if known.is_none() {
            if self.names.len() >= NAMES {
                return;
            }
            self.names.push(name)
        }
        self.used.push((at, place))
    }
}
/// The time of a record that is not read. Letters of a text have a stroke before each quote.
fn stamp(line: &str) -> Option<i64> {
    let (_, rest) = line
        .split_once("\"timestamp\":\"")
        .or_else(|| line.split_once("\"created_at\":\""))?;
    crate::time::parse(rest.split_once('"')?.0)
}

#[cfg(test)]
mod tests;
