//! What a chat has used so far, as the logs tell that the assistant keeps of it and of its
//! sub-agents: tokens, what they would cost, the tools and the time at work, for all of the
//! chat and for each of its turns. Logs only grow, so each look goes on where the last one
//! ended.
use super::{
    crew::Rollouts,
    deeds::{crew, log_of},
    lines,
    story::{first, injected},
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

/// A record that is longer holds pictures or files. Only its time and its words are read.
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
/// So long a message waits until what the chat has used before is counted.
const SOON: Duration = Duration::from_secs(2);
/// The turns that used the most are told with what was asked, as far as it has no more
/// letters than that.
pub const HEAVY: usize = 5;
const WORDS: usize = 8000;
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
    /// What was asked in the turns that used the most, by their times. A window may not have
    /// loaded them.
    pub words: Vec<(i64, String)>,
    /// The discovery budget omitted possible child logs. Unlike an unfinished
    /// read, a hard limit should not cause the client to poll again immediately.
    pub partial_coverage: bool,
    /// The logs were read to their ends.
    pub whole: bool,
}
impl Ledger {
    pub fn calls(&self) -> u64 {
        self.tools.iter().map(|(_, count)| count).sum()
    }
}
/// The places of the turns that used the most, the first one of equals before the others.
pub fn heaviest(turns: &[Turn], most: usize) -> Vec<usize> {
    let total = |i: usize| turns[i].stats.tokens.total;
    let mut top: Vec<usize> = Vec::with_capacity(most.min(turns.len()) + 1);
    for i in (0..turns.len()).filter(|&i| total(i) > 0) {
        let at = top.partition_point(|&t| total(t) >= total(i));
        if at < most {
            top.insert(at, i);
            top.truncate(most)
        }
    }
    top
}
/// What the user wrote, without what was handed over with it.
fn opening(text: &str) -> String {
    asked_words(crate::handoff::own(crate::handoff::new_message(text)))
}
/// A question with its lines, as it can be shown.
pub fn asked_words(text: &str) -> String {
    let plain = |c: char| match c {
        '\n' | '\t' => Some(c),
        '\r' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => None,
        c if c.is_control() => Some(' '),
        c => Some(c),
    };
    let mut signs = text.trim().chars().filter_map(plain);
    let mut words: String = signs.by_ref().take(WORDS).collect();
    if signs.next().is_some() {
        words.push('…')
    }
    words
}
/// The text in a record that is too long to be read as a whole, because of its pictures.
fn beside_pictures(line: &str, provider: Provider) -> Option<String> {
    let mark = match provider {
        Provider::Codex => r#""message":""#,
        _ => r#""type":"text","text":""#,
    };
    let (_, rest) = line.split_once(mark)?;
    let mut hidden = false;
    let end = rest.bytes().position(|b| {
        let ends = b == b'"' && !hidden;
        hidden = b == b'\\' && !hidden;
        ends
    })?;
    let quoted = format!("\"{}\"", &rest[..end]);
    let Value::String(text) = json::parse(quoted.as_bytes())? else {
        return None;
    };
    Some(text.into_owned())
}

/// The chat that was looked at last comes last.
#[derive(Default)]
pub struct Ledgers(Vec<Known>);
struct Known {
    log: PathBuf,
    session: Option<String>,
    logs: HashMap<PathBuf, Log>,
    rollouts: Option<Rollouts>,
    children: HashMap<String, PathBuf>,
}
fn session_id(chat: &Chat) -> Option<&str> {
    if chat.connection.profile() == Some(crate::connection::Profile::Antigravity) {
        chat.remote.as_deref().or(chat.id.as_deref())
    } else {
        chat.id
            .as_deref()
            .filter(|_| chat.connection.subscription())
    }
}
impl Ledgers {
    /// None for a chat that has not begun, or that no assistant keeps a log of. It stops after
    /// about so much time, and the next look goes on from there.
    pub fn look(&mut self, chat: &Chat, time: Duration) -> Option<Ledger> {
        let id = session_id(chat)?;
        let provider = chat.connection.provider();
        let known = self.0.iter().find(|entry| {
            entry.session.as_deref() == Some(id)
                && entry
                    .logs
                    .get(&entry.log)
                    .is_some_and(|main| main.provider == provider)
                && entry.log.is_file()
        });
        let log = known
            .map(|entry| entry.log.clone())
            .or_else(|| log_of(chat))?;
        self.read(&log, chat, time).ok()
    }
    pub fn read(&mut self, log: &Path, chat: &Chat, time: Duration) -> io::Result<Ledger> {
        let over = Instant::now() + time;
        let known = self
            .0
            .iter()
            .position(|known| known.log == log && known.session.as_deref() == session_id(chat));
        let known = known.map(|at| self.0.remove(at));
        if self.0.len() >= CHATS {
            self.0.remove(0);
        }
        self.0.push(known.unwrap_or_else(|| Known {
            log: log.to_owned(),
            session: session_id(chat).map(str::to_owned),
            logs: HashMap::new(),
            rollouts: None,
            children: HashMap::new(),
        }));
        let Known {
            logs,
            rollouts,
            children,
            ..
        } = self.0.last_mut().expect("it was just added");
        let provider = chat.connection.provider();
        let main = logs
            .entry(log.to_owned())
            .or_insert_with(|| Log::new(log, provider, false));
        let mut whole = main.read(log, over)?;
        if whole && provider == Provider::Codex {
            if rollouts.is_none() {
                let head = first(&mut File::open(log)?)?;
                *rollouts = Rollouts::new(log, chat, &head);
            }
            if let Some(scanner) = rollouts {
                whole &= scanner.accounting(&main.activity_days, over, children);
            }
        }
        let claude = if provider == Provider::Claude {
            crew(&log.with_extension("").join("subagents"))
        } else {
            Vec::new()
        };
        for path in claude.iter().chain(children.values()) {
            if Instant::now() >= over {
                whole = false;
                break;
            }
            // Child logs can disappear, or be replaced by a link after discovery.
            if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
                continue;
            }
            let known = logs
                .entry(path.clone())
                .or_insert_with(|| Log::new(path, provider, true));
            whole &= known.read(path, over).unwrap_or(true);
        }
        let partial = rollouts.as_ref().is_some_and(|scanner| scanner.truncated)
            || logs[log].activity_days.len() == super::crew::KNOWN;
        Ok(sum(&logs[log], logs, whole, partial))
    }
}
/// A list that was read quickly does not know what a chat has used. This counts it when the
/// chat goes on, so that the next answers add to the right sum.
pub fn catch_up(chat: &mut Chat) {
    if chat.stats.tokens.total > 0 || session_id(chat).is_none() {
        return;
    }
    let log = chat.source.clone().filter(|log| log.is_file());
    let Some(log) = log.or_else(|| log_of(chat)) else {
        return;
    };
    let ledger = match chat.connection.provider() {
        // It tells its own sum with each answer, and there the sub-agents are not in it.
        Provider::Codex => {
            let mut main = Log::new(&log, Provider::Codex, false);
            let whole = main.read(&log, Instant::now() + SOON);
            whole.map(|whole| sum(&main, &HashMap::new(), whole, false))
        }
        _ => Ledgers::default().read(&log, chat, SOON),
    };
    // A part of it would look like all of it.
    if let Ok(ledger) = ledger
        && ledger.whole
    {
        chat.stats = ledger.stats
    }
}
/// Adds up what is known. `main` is the log of the chat itself, which is among `logs`.
fn sum(main: &Log, logs: &HashMap<PathBuf, Log>, whole: bool, partial_coverage: bool) -> Ledger {
    let mut turns: Vec<Turn> = main.starts.iter().map(|(at, _)| Turn::of(*at)).collect();
    let mut stats = Stats::default();
    let mut tools: HashMap<&str, u64> = HashMap::new();
    let mut seen = HashSet::new();
    let mut called = HashSet::new();
    let subs = logs.values().filter(|log| log.sub);
    for log in std::iter::once(main).chain(subs) {
        for call in log.calls.all().iter().rev() {
            if call.key.is_some_and(|key| !seen.insert(key)) {
                continue;
            }
            let turn = turn_at(&mut turns, call.at).map(|turn| &mut turn.stats);
            let cost = crate::hud::estimate(&call.model, call.tokens);
            for stats in std::iter::once(&mut stats).chain(turn) {
                stats.add(call.tokens, cost, log.sub);
            }
        }
        for &(at, name, key) in &log.used {
            // A sub-agent can begin with a copy of the chat.
            if key.is_some_and(|key| !called.insert(key)) {
                continue;
            }
            *tools.entry(&log.names[name]).or_default() += 1;
            if let Some(turn) = turn_at(&mut turns, at) {
                turn.tools += 1
            }
        }
    }
    let mut tools: Vec<_> = tools.into_iter().map(|(n, c)| (n.to_owned(), c)).collect();
    tools.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let words = heaviest(&turns, HEAVY)
        .into_iter()
        .map(|i| main.starts[i].clone());
    let words = words.filter(|(_, words)| !words.is_empty()).collect();
    Ledger {
        stats,
        tools,
        agents: logs.values().filter(|log| log.sub).count() as u64,
        seconds: main.busy,
        skipped_turns: 0,
        turns,
        words,
        partial_coverage,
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
    /// When a tool was called, the place of its name, and what tells one call from another.
    used: Vec<(i64, usize, Option<u64>)>,
    /// When the user asked something, and how it begins.
    starts: Vec<(i64, String)>,
    /// Local dates with parent activity, including turns that run for days.
    activity_days: Vec<i64>,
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
            activity_days: Vec::new(),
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
        if line.len() > RECORD {
            return self.long(line, works);
        }
        if let Some(row) = json::parse(line.as_bytes()) {
            if let Some(at) = chat::logged(&row) {
                self.row(&row, at);
            } else if self.provider == Provider::Codex {
                // Headers can be untimed. Preserve thread ownership and fork
                // boundaries without inventing turn times or working hours.
                self.calls.row(&row, 0);
            }
        }
    }
    /// A record with pictures or files, which is not read. A question begins its turn all the same.
    fn long(&mut self, line: &str, works: bool) {
        let Some(at) = stamp(line) else { return };
        let has = |mark: &str| line.contains(mark);
        let codex = self.provider == Provider::Codex;
        let asked = match self.provider {
            Provider::Codex => has("\"user_message\""),
            Provider::Claude => {
                let own = ["\"isMeta\":true", "\"isCompactSummary\":true"];
                has("\"type\":\"user\"") && !own.into_iter().any(has)
            }
            Provider::Acp(_) => false,
        };
        let asked = asked && !self.sub && !(codex && self.again(at));
        self.passes(at, works && !asked);
        if asked {
            let words = beside_pictures(line, self.provider);
            let words = words.map(|text| opening(&text)).unwrap_or_default();
            self.starts.push((at, words))
        }
    }
    /// The question stands there already.
    fn again(&self, at: i64) -> bool {
        let last = self.starts.last();
        last.is_some_and(|(last, _)| at - last <= TWICE)
    }
    fn row(&mut self, row: &Value<'_>, at: i64) {
        if !self.calls.row(row, at) {
            return;
        }
        let codex = self.provider == Provider::Codex;
        let agy = self.provider == Provider::Acp(crate::connection::Profile::Antigravity);
        let kind = row["type"].text();
        let (mut asked, mut words) = (false, String::new());
        if !self.sub && !injected(row) && kind != "CHECKPOINT" {
            chat::message(row, false, self.provider, |user, text, _| {
                asked |= user && !text.trim().is_empty();
                if user && words.is_empty() {
                    words = opening(text)
                }
            })
        }
        let asked = asked && !(codex && self.again(at));
        let rests = match (codex, agy) {
            (true, _) => asked || kind == "turn_context",
            (_, true) => kind == "USER_INPUT",
            // What was written while it worked did not begin anything.
            (false, false) => kind == "user",
        };
        self.passes(at, !rests);
        if asked {
            self.starts.push((at, words))
        }
        if agy {
            if kind == "PLANNER_RESPONSE" {
                for call in row["tool_calls"].items() {
                    let name = call["name"].text();
                    if name == "update_steps" {
                        continue;
                    }
                    self.waits |= name == "ask_question";
                    self.uses(name, at, None);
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
            return self.uses(name, at, None);
        }
        for part in row["message"]["content"].items() {
            if kind == "assistant" && part["type"].text() == "tool_use" {
                let name = part["name"].text();
                self.waits |= WAITS.contains(&name);
                let id = part["id"].text();
                self.uses(name, at, (!id.is_empty()).then(|| crate::cache::hash(id)))
            }
        }
    }
    /// The time of a record. `works` is off when nobody was at work before it.
    fn passes(&mut self, at: i64, works: bool) {
        if self.provider == Provider::Codex
            && !self.sub
            && self.activity_days.len() < super::crew::KNOWN
        {
            let date = crate::time::day(at);
            if self.activity_days.last() != Some(&date) {
                self.activity_days.push(date);
            }
        }
        let waited = std::mem::take(&mut self.waits);
        let since = self.last.map_or(0, |last| at.saturating_sub(last));
        if works && !waited {
            self.busy += u64::try_from(since).unwrap_or(0)
        }
        self.last = Some(self.last.map_or(at, |last| last.max(at)))
    }
    fn uses(&mut self, name: &str, at: i64, key: Option<u64>) {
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
        self.used.push((at, place, key))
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
