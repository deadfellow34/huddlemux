//! The sub-agents of a chat that runs in a terminal. Claude Code keeps a folder
//! beside the chat, Codex writes a separate thread for each child.
use super::{
    WINDOW,
    follow::{SILENCE, Sign, State, grown, said, speaks},
};
use crate::{
    agents::{Agent, MAX, Status, replace},
    chat::{self, Chat},
    connection::Connection,
    json::{self, Value},
    model::{Provider, Tokens},
    progress::{file_hint, safe_command, tool_name},
    stream::Tool,
    time,
};
use std::{
    cmp::Reverse,
    collections::HashMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
mod codex;
pub(super) use codex::Rollouts;

/// Logs that are asked for their length at one look: of agents that work, and of
/// others, which can be woken again.
const LIVE: usize = 24;
const REST: usize = 8;
/// Folders of workflows that are looked into at one look.
const RUNS: usize = 8;
/// What is read at one look. A long log is caught up with in steps.
const PORTION: u64 = 16 * WINDOW;
/// More than any real chat has.
pub(super) const KNOWN: usize = 4096;
/// A bounded set of usage snapshots per sub-agent, without any message text.
const CALLS: usize = 2048;
/// So long after its last change a folder may have got one more entry in the same tick.
const SETTLED: i64 = 3;
/// The most that the file about an agent can hold.
const ABOUT: u64 = 64 * 1024;

struct Folder {
    path: PathBuf,
    /// It holds the folders of the workflows, and no logs.
    runs: bool,
    /// Its time when it was listed.
    listed: Option<SystemTime>,
    /// The journal of a workflow was read up to here.
    journal: u64,
    seen: u64,
}
impl Folder {
    fn new(path: PathBuf, runs: bool) -> Self {
        Self {
            path,
            runs,
            listed: None,
            journal: 0,
            seen: 0,
        }
    }
}

pub(super) struct Crew {
    cwd: PathBuf,
    codex: Option<codex::Rollouts>,
    /// The one of the chat, the one with those of the workflows, and these.
    folders: Vec<Folder>,
    members: Vec<Member>,
    /// Where a member stands, by its provider id.
    places: HashMap<String, usize>,
    looks: u64,
    since: Option<i64>,
}
impl Crew {
    pub(super) fn beside(log: &Path, chat: &Chat, head: &[u8]) -> Option<Self> {
        let mut folders = Vec::new();
        let codex = match chat.connection {
            Connection::Codex => Some(codex::Rollouts::new(log, chat, head)?),
            Connection::Claude => {
                let folder = log.with_extension("").join("subagents");
                folders.push(Folder::new(folder.clone(), false));
                folders.push(Folder::new(folder.join("workflows"), true));
                None
            }
            _ => return None,
        };
        let mut crew = Self {
            cwd: chat.cwd.clone(),
            codex,
            folders,
            members: Vec::new(),
            places: HashMap::new(),
            looks: 0,
            since: None,
        };
        crew.list();
        Some(crew)
    }
    pub(super) fn needs_start(&self) -> bool {
        !self.members.is_empty() || self.codex.as_ref().is_some_and(codex::Rollouts::pending)
    }
    pub(super) fn member(&self, number: u64) -> Option<&Agent> {
        let mut members = self.members.iter().map(|m| &m.agent);
        members.find(|a| a.number == number)
    }
    /// When one of them last wrote something. None for a chat that has had none.
    pub(super) fn heard(&self) -> Option<i64> {
        self.members.iter().map(|m| m.written).max()
    }
    /// Those that worked since then, the running ones first. None while nothing
    /// new is known about them.
    pub(super) fn read(&mut self, since: Option<i64>) -> Option<Vec<Agent>> {
        let since = since.unwrap_or(0);
        self.looks += 1;
        let folders = self.list();
        self.measure();
        // One that was quiet for a while may still work. Older logs are never opened.
        let from = since.min(time::now() - SILENCE);
        self.catch_up(from);
        for n in folders {
            self.journal(n, from)
        }
        self.settle();
        let turned = self.since.replace(since) != Some(since);
        let had = self.members.iter().any(|m| m.told);
        let mut news = turned && had;
        for m in &mut self.members {
            m.shown = m.belongs(since) || m.told && m.fresh;
            news |= m.shown && m.fresh
        }
        news.then(|| self.rows(since))
    }
    fn rows(&mut self, since: i64) -> Vec<Agent> {
        let (mut rows, mut over) = (Vec::new(), Vec::new());
        for m in &mut self.members {
            m.told = m.belongs(since);
            if m.shown {
                m.fresh = false;
                let list = if m.works() { &mut rows } else { &mut over };
                list.push((m.begun, m.heard(), m.agent.clone()))
            }
        }
        rows.sort_by_key(|(begun, _, a)| (*begun, a.number));
        rows.truncate(MAX);
        // Those that ended first give way.
        over.sort_by_key(|(_, heard, _)| Reverse(*heard));
        over.truncate(MAX - rows.len());
        over.sort_by_key(|(begun, _, a)| (*begun, a.number));
        rows.extend(over);
        rows.into_iter().map(|(.., a)| a).collect()
    }
    /// Looks for new agents and gives the folders that were looked into. A folder
    /// that did not change is not read again.
    fn list(&mut self) -> Vec<usize> {
        if let Some(rollouts) = &mut self.codex {
            rollouts.list(&mut self.members, &mut self.places);
            return Vec::new();
        }
        let works = |n: usize| {
            let mut members = self.members.iter();
            members.any(|m| m.folder == n && m.works())
        };
        let mut runs: Vec<_> = (2..self.folders.len()).collect();
        runs.sort_by_key(|&n| (!works(n), self.folders[n].seen));
        runs.truncate(RUNS);
        let mut chosen = vec![0, 1];
        chosen.extend(runs);
        let known = self.folders.len();
        for &n in &chosen {
            self.enter(n)
        }
        let mut next = known;
        while next < self.folders.len() {
            self.enter(next);
            chosen.push(next);
            next += 1
        }
        chosen
    }
    fn enter(&mut self, n: usize) {
        self.folders[n].seen = self.looks;
        let Some(changed) = changed(&self.folders[n].path) else {
            return;
        };
        if self.folders[n].listed == Some(changed) {
            return;
        }
        let settled = time::now() - time::seconds(changed) > SETTLED;
        self.folders[n].listed = settled.then_some(changed);
        let Ok(entries) = fs::read_dir(&self.folders[n].path) else {
            return;
        };
        for entry in entries.flatten() {
            // A link is neither a file nor a folder here.
            let (name, Ok(kind)) = (entry.file_name(), entry.file_type()) else {
                continue;
            };
            let Some(name) = name.to_str() else {
                continue;
            };
            if self.folders[n].runs {
                let known = |f: &Folder| f.path == entry.path();
                let run = kind.is_dir() && name.starts_with("wf_");
                if run && self.folders.len() < KNOWN && !self.folders.iter().any(known) {
                    self.folders.push(Folder::new(entry.path(), false))
                }
                continue;
            }
            let id = name.strip_prefix("agent-");
            let id = id.and_then(|id| id.strip_suffix(".jsonl"));
            if let Some(id) = id.filter(|id| kind.is_file() && !self.places.contains_key(*id))
                && self.members.len() < KNOWN
            {
                self.places.insert(id.to_owned(), self.members.len());
                let number = self.members.len() as u64 + 1;
                let mut member = Member::new(entry.path(), n, number);
                member.agent.named(id);
                member.measure(entry.metadata().ok());
                self.members.push(member)
            }
        }
    }
    /// Asks some of the logs how long they are, each in its turn.
    fn measure(&mut self) {
        let mut order: Vec<_> = (0..self.members.len()).collect();
        order.sort_by_key(|&i| self.members[i].seen);
        let (live, rest): (Vec<_>, Vec<_>) =
            order.into_iter().partition(|&i| self.members[i].works());
        for i in live
            .into_iter()
            .take(LIVE)
            .chain(rest.into_iter().take(REST))
        {
            let m = &mut self.members[i];
            m.seen = self.looks;
            m.measure(fs::symlink_metadata(&m.path).ok().filter(|m| m.is_file()))
        }
    }
    /// Reads what is new in the logs that were written since then.
    fn catch_up(&mut self, since: i64) {
        let waits = |m: &Member| m.written >= since && !m.caught();
        let mut order: Vec<_> = (0..self.members.len())
            .filter(|&i| waits(&self.members[i]))
            .collect();
        order.sort_by_key(|&i| Reverse(self.members[i].written));
        let mut left = PORTION;
        for i in order {
            if left == 0 {
                break;
            }
            let m = &mut self.members[i];
            if !m.named {
                m.name()
            }
            left = m.read(&self.cwd, left)
        }
    }
    /// The journal of a workflow says which agents have given their result.
    fn journal(&mut self, n: usize, since: i64) {
        let from = self.folders[n].journal;
        let path = self.folders[n].path.join("journal.jsonl");
        let mut members = self.members.iter();
        if n < 2 || !members.any(|m| m.folder == n && m.written >= since) {
            return;
        }
        let len = fs::metadata(&path).map_or(0, |m| m.len());
        if len <= from {
            return;
        }
        let Ok(mut file) = File::open(&path) else {
            return;
        };
        for _ in 0..PORTION / WINDOW {
            let Ok(Some((bytes, next))) = grown(&mut file, self.folders[n].journal, len) else {
                break;
            };
            for row in bytes.split(|&b| b == b'\n').filter_map(json::parse) {
                let place = self.places.get(row["agentId"].text());
                if row["type"].text() == "result"
                    && let Some(&i) = place
                {
                    self.members[i].done = true
                }
            }
            self.folders[n].journal = next
        }
    }
    /// Says of each how it stands. Who waits for others is as quiet as they are.
    fn settle(&mut self) {
        let mut heard: Vec<_> = self.members.iter().map(Member::heard).collect();
        for i in 0..self.members.len() {
            let (mut up, last) = (i, heard[i]);
            for _ in 0..8 {
                let Some(&next) = self.places.get(&self.members[up].parent) else {
                    break;
                };
                heard[next] = heard[next].max(last);
                up = next
            }
        }
        let numbers = |parent: &str| self.places.get(parent).map(|&i| i as u64 + 1);
        for (m, heard) in self.members.iter_mut().zip(heard) {
            m.agent.parent = numbers(&m.parent);
            m.settle(heard)
        }
    }
}

struct Member {
    path: PathBuf,
    codex: Option<codex::Run>,
    folder: usize,
    /// Who started it, when that was a sub-agent too.
    parent: String,
    /// The file about it was read.
    named: bool,
    /// When the log changed last.
    written: i64,
    len: u64,
    /// Everything before it was read.
    at: u64,
    /// The length at which only the beginning of a line was left.
    torn: u64,
    begun: Option<i64>,
    last: Option<i64>,
    state: State,
    failed: bool,
    /// Its workflow has the result.
    done: bool,
    seen: u64,
    /// Something is known that nobody was told yet.
    fresh: bool,
    shown: bool,
    told: bool,
    calls: Option<HashMap<u64, (Tokens, bool)>>,
    parts: Tokens,
    incomplete: usize,
    agent: Agent,
}
impl Member {
    fn new(path: PathBuf, folder: usize, number: u64) -> Self {
        Self {
            path,
            codex: None,
            folder,
            parent: String::new(),
            named: false,
            written: 0,
            len: 0,
            at: 0,
            torn: 0,
            begun: None,
            last: None,
            state: State::Runs,
            failed: false,
            done: false,
            seen: 0,
            fresh: false,
            shown: false,
            told: false,
            calls: Some(HashMap::new()),
            parts: Tokens::default(),
            incomplete: 0,
            agent: Agent::new(number),
        }
    }
    fn measure(&mut self, meta: Option<fs::Metadata>) {
        if let Some(meta) = meta {
            self.len = meta.len();
            self.written = meta.modified().map_or(self.written, time::seconds)
        }
    }
    fn caught(&self) -> bool {
        self.at >= self.len || self.torn == self.len
    }
    fn works(&self) -> bool {
        self.at > 0 && self.agent.status.live()
    }
    fn heard(&self) -> i64 {
        self.last.unwrap_or(self.written)
    }
    /// It is one of those that worked since then, and all of it is known.
    fn belongs(&self, since: i64) -> bool {
        let known = self.named && self.at > 0 && self.caught();
        known && (self.agent.status.live() || self.heard() >= since)
    }
    /// Reads what it is for.
    fn name(&mut self) {
        let path = self.path.with_extension("meta.json");
        let file = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        let mut bytes = Vec::new();
        let read = File::open(&path).map(|file| file.take(ABOUT).read_to_end(&mut bytes));
        let Some(v) = json::parse(&bytes).filter(|_| file && read.is_ok()) else {
            return;
        };
        let a = &mut self.agent;
        replace(&mut a.title, v["description"].text());
        replace(&mut a.role, v["agentType"].text());
        // All agents of a workflow have the same type.
        replace(&mut a.role, v["workflowPhase"].text());
        a.settings(&v);
        a.depth = v["spawnDepth"].number();
        a.background = v["requestShape"].text() == "background" || v["inWorkflowRun"].yes();
        self.parent = v["parentAgentId"].text().chars().take(64).collect();
        (self.named, self.fresh) = (true, true)
    }
    /// Reads on, and gives how much more may be read.
    fn read(&mut self, cwd: &Path, mut left: u64) -> u64 {
        let Ok(mut file) = File::open(&self.path) else {
            return left;
        };
        while left > 0 && self.at < self.len {
            let Ok(Some((bytes, next))) = grown(&mut file, self.at, self.len) else {
                self.torn = self.len;
                break;
            };
            let lines = bytes.split(|&b| b == b'\n').filter(|line| speaks(line));
            for row in lines.filter_map(json::parse) {
                self.row(cwd, &row)
            }
            left = left.saturating_sub(next - self.at);
            self.at = next
        }
        left
    }
    fn row(&mut self, cwd: &Path, row: &Value<'_>) {
        if self.codex.is_some() {
            return self.codex_row(row);
        }
        let user = match row["type"].text() {
            _ if row["isMeta"].yes() => return,
            "user" => true,
            "assistant" => false,
            _ => return,
        };
        let at = chat::logged(row);
        self.begun = self.begun.or(at);
        self.last = at.or(self.last);
        self.fresh = true;
        match said(row, user) {
            Some(Sign::Ends(state)) => self.state = state,
            Some(_) => self.state = State::Runs,
            None => {}
        }
        self.failed = row["isApiErrorMessage"].yes();
        if !user && !self.failed {
            self.usage(row);
            self.tell(cwd, &row["message"])
        }
    }
    /// An assistant message can span several records. As in the ledger,
    /// replace the old snapshot for that call instead of counting each part.
    fn usage(&mut self, row: &Value<'_>) {
        let message = &row["message"];
        let Some(tokens) = Tokens::read(&message["usage"], Provider::Claude) else {
            return;
        };
        let id = [
            message["id"].text(),
            row["requestId"].text(),
            row["uuid"].text(),
        ]
        .into_iter()
        .find(|id| !id.is_empty() && id.len() <= 512);
        self.add_usage(
            id,
            tokens,
            message["usage"]["cache_read_input_tokens"].exists(),
        )
    }
    fn add_usage(&mut self, id: Option<&str>, tokens: Tokens, cache_known: bool) {
        let Some(calls) = self.calls.as_mut() else {
            return;
        };
        let mut previous = Tokens::default();
        if let Some(id) = id {
            let key = crate::cache::hash(id);
            if calls.len() >= CALLS && !calls.contains_key(&key) {
                // Never present a partial tally as the total of a very long run.
                self.calls = None;
                self.agent.tokens = None;
                self.agent.breakdown = None;
                return;
            }
            if let Some((old, known)) = calls.insert(key, (tokens, cache_known)) {
                previous = old;
                self.incomplete -= usize::from(!known);
            }
        }
        let total = self.agent.tokens.unwrap_or_default();
        let sum = total
            .saturating_sub(previous.total)
            .saturating_add(tokens.total);
        self.incomplete += usize::from(!cache_known);
        self.parts = self.parts.delta(previous);
        self.parts += tokens;
        self.agent.breakdown = (self.incomplete == 0
            && self.parts.total == sum
            && self.parts.read <= self.parts.input
            && self.parts.input.checked_add(self.parts.output) == Some(sum))
        .then_some(self.parts);
        self.agent.tokens = Some(sum);
    }
    fn tell(&mut self, cwd: &Path, message: &Value<'_>) {
        // Claude Code names what it says itself in angle brackets.
        let model = message["model"].text();
        if !model.starts_with('<') {
            self.agent.settings(message)
        }
        for part in message["content"].items() {
            match part["type"].text() {
                "tool_use" => {
                    self.agent.tools = Some(self.agent.tools.unwrap_or(0) + 1);
                    self.uses(cwd, part)
                }
                "text" => {
                    let mut lines = part["text"].text().lines().map(str::trim);
                    let line = lines.find(|line| !line.is_empty());
                    self.agent.note(line.unwrap_or_default())
                }
                _ => {}
            }
        }
    }
    fn uses(&mut self, cwd: &Path, part: &Value<'_>) {
        let args = &part["input"];
        let kind = tool_name(part["name"].text());
        let detail = match kind {
            "Bash" | "PowerShell" if args["description"].exists() => {
                args["description"].text().to_owned()
            }
            "Bash" | "PowerShell" => safe_command(args["command"].text()),
            "Read" | "Write" | "Edit" => file_hint(args["file_path"].text(), cwd),
            // The call of another sub-agent has no name.
            "" => args["description"].text().to_owned(),
            _ => String::new(),
        };
        let detail = crate::agents::public(&detail);
        let tool = Tool {
            kind: kind.into(),
            ..Default::default()
        };
        let words = match (kind, detail.as_str()) {
            ("", detail) => detail.to_owned(),
            (_, "") => tool.label().to_owned(),
            (_, detail) => format!("{}: {detail}", tool.label()),
        };
        self.agent.note(&words)
    }
    fn settle(&mut self, heard: i64) {
        let now = time::now();
        let status = match self.state {
            _ if self.done => Status::Complete,
            State::Runs if now - heard > SILENCE => Status::Lost,
            State::Runs => Status::Running,
            State::Done if self.failed => Status::Failed,
            State::Done => Status::Complete,
            State::Stopped => Status::Stopped,
            State::Lost => Status::Lost,
        };
        if self.at == 0 || status == self.agent.status && !self.fresh {
            return;
        }
        let last = self.heard();
        let end = if status.live() { now } else { last };
        let ms = (end - self.begun.unwrap_or(end)).max(0) * 1000;
        self.agent.set(status, Some(ms.unsigned_abs()));
        let quiet = Duration::from_secs((now - last).max(0).unsigned_abs());
        let then = Instant::now().checked_sub(quiet);
        self.agent.updated = then.unwrap_or(self.agent.updated);
        self.fresh = true
    }
}
fn changed(path: &Path) -> Option<SystemTime> {
    let meta = fs::metadata(path).ok().filter(|m| m.is_dir())?;
    meta.modified().ok()
}

#[cfg(test)]
mod tests;
