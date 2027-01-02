//! Bounded, read-only provider agent roster. One roster belongs to one
//! authenticated provider connection and root turn. Never a process handle.
use crate::{
    json::{Value, quote},
    model::{Provider, Tokens, clean, safe, safe_id},
};
use std::{
    collections::{HashMap, VecDeque},
    fmt,
    sync::Arc,
    time::{Duration, Instant},
};
mod codex;
mod flow;
mod hired;
mod lead;
mod name;
pub(crate) use hired::Hired;
/// Their names in the list begin like this.
pub(crate) const HIRED: &str = "hands-";
pub const MAX: usize = 64;
pub(crate) const MAX_ASSIGNMENT: usize = 32 * 1024;

/// Keep the task out of shared roster data and diagnostics. The local detail
/// sheet and an explicit SSH request for that sheet can read it.
#[derive(Clone)]
struct Assignment(Arc<str>);

impl fmt::Debug for Assignment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<assignment>")
    }
}

/// Accept only a bounded, readable provider field. Some versions put an
/// opaque envelope in the very same string field as an ordinary prompt.
pub fn assignment_text(text: &str) -> Option<String> {
    if text.len() > MAX_ASSIGNMENT {
        return None;
    }
    let text = safe(text.trim());
    let lower = text.to_ascii_lowercase();
    let opaque = text.len() >= 64
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/_=-".contains(c));
    if text.trim().is_empty()
        || placeholder(&text)
        || lower.contains("\"encrypted_content\"")
        || lower.contains("\"encryptedcontent\"")
        || opaque
    {
        return None;
    }
    Some(text)
}

/// Later user messages are normal transcript entries with their own size limits.
pub(crate) fn placeholder(text: &str) -> bool {
    let text = text.trim();
    ["[encrypted]", "[redacted]", "<encrypted>", "<redacted>"]
        .iter()
        .any(|p| text.eq_ignore_ascii_case(p))
        || text.split_once(':').is_some_and(|(prefix, value)| {
            ["encrypted", "enc", "base64"]
                .iter()
                .any(|p| prefix.eq_ignore_ascii_case(p))
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/_=-:.".contains(&b))
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Waiting,
    Running,
    Complete,
    Failed,
    Stopped,
    Lost,
    Idle,
}
impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Bekliyor",
            Self::Running => "Çalışıyor",
            Self::Complete => "Tamamlandı",
            Self::Failed => "Hata",
            Self::Stopped => "Durduruldu",
            Self::Lost => "Son durum bilinemiyor",
            Self::Idle => "Boşta",
        }
    }
    pub fn live(self) -> bool {
        matches!(self, Self::Waiting | Self::Running)
    }
    pub(crate) fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "running" | "started" | "interacted" => Self::Running,
            "pendingInit"
            | "pending"
            | "requires_action"
            | "waiting_for_permission"
            | "waiting_for_approval"
            | "permission_required" => Self::Waiting,
            "idle" => Self::Idle,
            "failed" | "errored" => Self::Failed,
            "completed" => Self::Complete,
            "interrupted" | "killed" | "shutdown" | "stopped" | "cancelled" | "canceled" => {
                Self::Stopped
            }
            "lost" | "notFound" | "unknown" => Self::Lost,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug)]
pub struct Agent {
    pub number: u64,
    /// Another assistant than the one of the chat does the work (`hands`).
    pub by: Option<Provider>,
    /// Where it works, if that is another folder than the one of the chat. Only this computer
    /// is told.
    pub place: Option<std::path::PathBuf>,
    /// A program that the assistant has started with a command. It goes on without the
    /// assistant and without this program, and nobody here can end it.
    pub outside: bool,
    pub parent: Option<u64>,
    pub role: String,
    pub title: String,
    pub model: String,
    /// Without a choice for the child this is the one its chat had when it began.
    pub effort: String,
    /// Spawn parameters are requests. Activity events report the actual values.
    pub model_requested: bool,
    pub effort_requested: bool,
    pub status: Status,
    pub permission_wait: bool,
    pub background: bool,
    /// Cumulative tokens reported for this agent. Missing is distinct from zero.
    pub tokens: Option<u64>,
    /// A matching cumulative snapshot. Cached input is part of input.
    pub breakdown: Option<Tokens>,
    /// What all its calls have processed, counted from its log. `tokens` can be another number
    /// that the assistant reports, so nothing may add this to it.
    pub steps: Option<Tokens>,
    pub tools: Option<u64>,
    pub history: VecDeque<String>,
    pub updated: Instant,
    pub depth: Option<u64>,
    since: Instant,
    base: u64,
    run: String,
    aliases: Vec<String>,
    id: String,
    /// The `alias` that another computer has told.
    alias: String,
    flow: String,
    /// The model and the effort were only taken over from the chat.
    assumed: (bool, bool),
    assignment: Option<Assignment>,
}
impl Agent {
    /// Only for this agent's expanded detail view.
    pub fn assignment(&self) -> Option<&str> {
        self.assignment.as_ref().map(|task| task.0.as_ref())
    }
    fn assigned(&mut self, item: &Value<'_>) {
        if self.assignment.is_some() || self.id.is_empty() {
            return;
        }
        let text = ["prompt", "task"]
            .into_iter()
            .find_map(|field| assignment_text(item[field].text()));
        self.assignment = text.map(|text| Assignment(text.into()));
    }
    /// Snapshots may be repeated by the provider or arrive out of order.
    /// A new run gets a fresh Agent in Roster::get.
    fn usage(&mut self, total: Option<u64>) -> bool {
        if total <= self.tokens {
            return false;
        }
        self.tokens = total;
        self.breakdown = None;
        if self.status.live() {
            self.updated = Instant::now();
        }
        true
    }
    pub(crate) fn settings(&mut self, v: &Value<'_>) {
        self.apply_settings(v, false);
    }
    fn apply_settings(&mut self, v: &Value<'_>, requested: bool) {
        let update = |name: &mut String, marks: (&mut bool, &mut bool), value: &str| {
            let (provisional, assumed) = marks;
            if requested && !name.is_empty() && !*assumed {
                return;
            }
            let value = public(value);
            if !value.is_empty() {
                *name = value;
                (*provisional, *assumed) = (requested, false);
            }
        };
        let (model, effort) = &mut self.assumed;
        update(
            &mut self.model,
            (&mut self.model_requested, model),
            v["model"].text(),
        );
        update(
            &mut self.effort,
            (&mut self.effort_requested, effort),
            effort_level(v),
        );
    }
    fn codex_snapshot(&mut self, v: &Value<'_>) -> bool {
        let changed = self.usage(reported_total(v));
        let total = &v["tokenUsage"]["total"];
        if self.breakdown.is_none()
            && let Some(parts) = breakdown(total, total["totalTokens"].number())
            && Some(parts.total) == self.tokens
        {
            self.breakdown = Some(parts);
            return true;
        }
        changed
    }
    /// The name of its log, by which it can also be ended. Empty while it is not known.
    /// It never leaves this computer.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// What another computer calls its log when it asks for that. It says nothing about the
    /// log. None while that is not known, and for one of another assistant: nothing in such a
    /// log tells which chat it belongs to.
    pub fn alias(&self) -> Option<String> {
        let known = match self.id.is_empty() {
            true => self.alias.clone(),
            false => crate::chores::alias(&self.id),
        };
        Some(known).filter(|alias| self.by.is_none() && !alias.is_empty())
    }
    /// How it is named to whoever ends it. One that `hands` runs has no thread at first.
    pub fn handle(&self) -> &str {
        let hired = |name: &&String| self.by.is_some() && name.starts_with(HIRED);
        let name = self.aliases.iter().find(hired);
        match name.filter(|_| self.id.is_empty()) {
            Some(name) => name,
            None => &self.id,
        }
    }
    pub(crate) fn named(&mut self, id: &str) {
        if safe_id(id) {
            self.id = id.to_owned()
        }
    }
    pub fn millis(&self) -> u64 {
        self.base.saturating_add(if self.status.live() {
            self.since.elapsed().as_millis() as u64
        } else {
            0
        })
    }
    /// It works, and ends with the assistant.
    pub fn bound(&self) -> bool {
        self.status.live() && !self.outside
    }
    pub fn lost(&mut self) {
        if self.status.live() {
            self.set(Status::Lost, None)
        }
    }
    pub(crate) fn set(&mut self, status: Status, ms: Option<u64>) {
        let now = Instant::now();
        self.base = ms.unwrap_or_else(|| self.millis());
        self.since = now;
        self.updated = now;
        self.status = status;
        self.permission_wait = false;
    }
    fn wait_reason(&mut self, state: &Value<'_>) {
        self.permission_wait = self.status == Status::Waiting
            && [
                "status",
                "kind",
                "state",
                "waiting_reason",
                "waitingReason",
                "reason",
            ]
            .iter()
            .any(|field| {
                matches!(
                    state[*field].text(),
                    "waiting_for_permission"
                        | "waiting_for_approval"
                        | "permission_required"
                        | "permission"
                        | "approval"
                )
            });
    }
    pub(crate) fn note(&mut self, text: &str) {
        let text = public(text);
        if text.is_empty() || self.history.back() == Some(&text) {
            return;
        }
        if self.history.len() == 6 {
            self.history.pop_front();
        }
        self.history.push_back(text)
    }
    pub(crate) fn new(n: u64) -> Self {
        let now = Instant::now();
        Self {
            number: n,
            by: None,
            place: None,
            outside: false,
            parent: None,
            role: "Ajan".into(),
            title: format!("Alt ajan {n}"),
            model: String::new(),
            effort: String::new(),
            model_requested: false,
            effort_requested: false,
            status: Status::Waiting,
            permission_wait: false,
            background: false,
            tokens: None,
            breakdown: None,
            steps: None,
            tools: None,
            history: VecDeque::new(),
            updated: now,
            depth: None,
            since: now,
            base: 0,
            run: String::new(),
            aliases: vec![],
            id: String::new(),
            alias: String::new(),
            flow: String::new(),
            assumed: (false, false),
            assignment: None,
        }
    }
    /// Another process of this program on the same computer knows the name of its log.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn call(&mut self, id: &str) {
        self.id = id.into()
    }
    pub fn encode(&self) -> String {
        let history = self
            .history
            .iter()
            .map(|s| quote(s))
            .collect::<Vec<_>>()
            .join(",");
        let opt = |n: Option<u64>| n.map_or("null".into(), |n| n.to_string());
        let usage = self
            .breakdown
            .filter(|t| Some(t.total) == self.tokens)
            .map(|t| {
                format!(
                    r#""inputTokens":{},"cachedInputTokens":{},"outputTokens":{},"#,
                    t.input, t.read, t.output
                )
            })
            .unwrap_or_default();
        let usage = usage + &self.steps.map(told_steps).unwrap_or_default();
        // Only of one that got lost it is said when it was last heard.
        let quiet = match self.status {
            Status::Waiting if self.permission_wait => r#""permission_wait":true,"#.into(),
            Status::Lost => format!(r#""quiet":{},"#, self.updated.elapsed().as_secs()),
            _ => String::new(),
        };
        let flow = match self.flow.is_empty() {
            true => String::new(),
            false => format!(r#""flow":"{}","#, crate::chores::alias(&self.flow)),
        };
        let alias = self.alias().map(|name| format!(r#""alias":"{name}","#));
        let alias = alias.unwrap_or_default();
        let by = match self.by {
            Some(by) => format!(r#""by":"{}","#, by.bin()),
            None => String::new(),
        };
        let outside = if self.outside {
            r#""outside":true,"#
        } else {
            ""
        };
        format!(
            r#"{{{by}{outside}{quiet}{alias}{flow}{usage}"number":{},"parent":{},"role":{},"model":{},"effort":{},"model_requested":{},"effort_requested":{},"title":{},"status":{},"background":{},"tokens":{},"tools":{},"ms":{},"history":[{history}]}}"#,
            self.number,
            opt(self.parent),
            quote(&self.role),
            quote(&self.model),
            quote(&self.effort),
            self.model_requested,
            self.effort_requested,
            quote(&self.title),
            quote(self.status.label()),
            self.background,
            opt(self.tokens),
            opt(self.tools),
            self.millis()
        )
    }
    pub fn decode(v: &Value<'_>) -> Option<Self> {
        use Status::*;
        let mut a = Self::new(v["number"].number()?);
        a.parent = v["parent"].number();
        a.role = public(v["role"].text());
        a.title = public(v["title"].text());
        a.settings(v);
        a.model_requested = !a.model.is_empty() && v["model_requested"].yes();
        a.effort_requested = !a.effort.is_empty() && v["effort_requested"].yes();
        a.status = [Running, Waiting, Failed, Complete, Stopped, Lost, Idle]
            .into_iter()
            .find(|x| x.label() == v["status"].text())?;
        a.permission_wait = a.status == Waiting && v["permission_wait"].yes();
        a.background = v["background"].yes();
        a.by = Provider::parse(v["by"].text()).ok();
        a.outside = v["outside"].yes();
        let flow = v["flow"].text();
        if crate::chores::is_alias(flow) {
            a.flow = flow.into()
        }
        let alias = v["alias"].text();
        if crate::chores::is_alias(alias) {
            a.alias = alias.into()
        }
        a.tokens = v["tokens"].number();
        a.breakdown = breakdown(v, a.tokens);
        a.steps = steps(&v["steps"]);
        a.tools = v["tools"].number();
        a.base = v["ms"].number()?;
        let quiet = v["quiet"].number().map(Duration::from_secs);
        a.updated = quiet
            .and_then(|quiet| a.updated.checked_sub(quiet))
            .unwrap_or(a.updated);
        for h in v["history"].items().iter().take(6) {
            a.note(h.text())
        }
        Some(a)
    }
}
/// A provider description may contain pasted environment or command data.
/// Reject the whole fragment on sensitive patterns instead of guessing boundaries.
pub fn public(text: &str) -> String {
    let sample = text.chars().take(512).collect::<String>();
    let lower = sample.to_ascii_lowercase();
    if sample.chars().any(char::is_control)
        || [
            "sk-",
            "bearer",
            "cookie",
            "token=",
            "secret",
            "private",
            "password",
            "api_key",
            "authorization",
            "https:",
            "http:",
            "/users/",
            "/home/",
            "\\users\\",
            "ssh-",
            "key=",
            ".env",
            "-----begin",
            "$",
            "credential",
        ]
        .iter()
        .any(|s| lower.contains(s))
        || sample
            .split_whitespace()
            .any(|p| p.len() > 60 || p.contains('='))
    {
        return String::new();
    }
    clean(&sample).chars().take(156).collect()
}
pub fn encode(rows: &[Agent]) -> String {
    rows.iter()
        .take(MAX)
        .map(Agent::encode)
        .collect::<Vec<_>>()
        .join(",")
}
pub fn count(rows: &[Agent]) -> String {
    let mut counts = [0; 7];
    for a in rows {
        counts[a.status as usize] += 1
    }
    if !rows.is_empty() && counts[Status::Running as usize] == rows.len() {
        return if rows.iter().all(|a| a.background) {
            format!("Arka planda {} ajan başlatıldı", rows.len())
        } else {
            format!("{} alt ajan · {} çalışıyor", rows.len(), rows.len())
        };
    }
    use Status::*;
    [Running, Complete, Failed, Waiting, Stopped, Lost, Idle]
        .into_iter()
        .filter_map(|s| {
            let n = counts[s as usize];
            (n != 0).then(|| format!("{n} {}", s.label().to_lowercase()))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
fn effort_level<'a>(v: &'a Value<'_>) -> &'a str {
    ["reasoningEffort", "reasoning_effort", "effort"]
        .into_iter()
        .map(|key| v[key].text().trim())
        .find(|s| !s.is_empty() && s.len() <= 64)
        .unwrap_or_default()
}

#[derive(Default, Clone, Debug)]
struct Pending {
    status: Option<Status>,
    description: String,
    tokens: Option<u64>,
    model: String,
    effort: String,
}

#[derive(Default, Clone, Debug)]
pub struct Roster {
    pub rows: Vec<Agent>,
    // Only validated, bounded state patches can wait for task_started.
    pending: HashMap<String, Pending>,
    ignored: Vec<(u64, String)>,
    serial: u64,
    threads: codex::Threads,
    flows: flow::Flows,
    lead: lead::Lead,
}
fn key(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}
impl Roster {
    fn find(&self, id: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| r.aliases.iter().any(|a| a == id))
    }
    pub fn contains(&self, id: &str) -> bool {
        self.find(id).is_some()
    }
    /// One works that ends with the assistant.
    pub fn running(&self) -> bool {
        self.rows.iter().any(Agent::bound)
    }
    /// One works, whoever it ends with.
    pub fn live(&self) -> bool {
        self.rows.iter().any(|a| a.status.live())
    }
    /// How one stands that was started with a command. `start`: it gets a row if it has none.
    pub(crate) fn outside(&mut self, now: &Agent, start: bool) -> bool {
        let Some(a) = self.get(&[now.id()], "", start, "") else {
            return false;
        };
        let aliases = std::mem::take(&mut a.aliases);
        *a = Agent {
            number: a.number,
            aliases,
            ..now.clone()
        };
        true
    }
    /// None of those that work has given a sign of life for so long.
    pub(crate) fn silent(&self, limit: Duration) -> bool {
        let mut live = self.rows.iter().filter(|a| a.bound());
        live.all(|a| a.updated.elapsed() >= limit)
    }
    pub fn disconnected(&mut self) {
        for a in self.rows.iter_mut().filter(|a| a.bound()) {
            a.set(Status::Lost, None)
        }
    }
    /// A new message begins on the same connection: only what still works comes along.
    pub fn move_on(&mut self) {
        self.rows.retain(|a| a.status.live());
        if self.rows.is_empty() {
            *self = Self {
                flows: std::mem::take(&mut self.flows),
                lead: std::mem::take(&mut self.lead),
                ..Self::default()
            }
        }
    }
    /// The user stopped the turn and everything that worked for it.
    pub(crate) fn stopped(&mut self) {
        for a in self.rows.iter_mut().filter(|a| a.bound()) {
            a.set(Status::Stopped, None)
        }
    }
    /// The call that began an agent has come back. Nobody else tells of one that never
    /// started, and a row that works for ever would keep its assistant. True when that is new.
    pub(crate) fn returned(&mut self, v: &Value<'_>) -> bool {
        if v["type"].text() != "user" {
            return false;
        }
        let mut new = false;
        for part in v["message"]["content"].items() {
            let result = part["type"].text() == "tool_result";
            let Some(to) = result_status(v, part) else {
                continue;
            };
            let row = self.find(part["tool_use_id"].text()).filter(|_| result);
            let row = row.map(|i| &mut self.rows[i]);
            if let Some(a) = row.filter(|a| a.status.live()) {
                a.set(to, None);
                new = true
            }
        }
        new
    }
    /// The running agent that goes by this name, and can be ended by it.
    pub(crate) fn works(&self, id: &str) -> bool {
        let named = |a: &Agent| a.id == id && a.bound() && a.flow.is_empty();
        self.rows.iter().any(named)
    }
    /// Whether an agent runs that goes by none of the known names.
    pub(crate) fn stray(&self, known: impl Fn(&str) -> bool) -> bool {
        let mut running = self.rows.iter().filter(|a| a.bound());
        running.any(|a| !a.aliases.iter().any(|id| known(id)))
    }
    pub fn merge(&mut self, agent: Agent) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.number == agent.number) {
            *row = agent
        } else if self.rows.len() < MAX {
            self.rows.push(agent)
        }
    }
    /// Whether one more fits in. The oldest that has ended gives way to it: one that works
    /// without a row would count as nothing, and its assistant could be ended under it.
    fn room(&mut self) -> bool {
        if self.rows.len() < MAX {
            return true;
        }
        let over = self.rows.iter().position(|a| !a.status.live());
        over.map(|i| self.rows.remove(i)).is_some()
    }
    fn get(&mut self, ids: &[&str], run: &str, start: bool, parent: &str) -> Option<&mut Agent> {
        let pos = ids.iter().find_map(|x| self.find(x));
        if pos.is_none() && (!start || !ids.iter().any(|v| key(v)) || !self.room()) {
            return None;
        }
        let parent = self.find(parent).map(|i| self.rows[i].number);
        let idx = pos.unwrap_or_else(|| {
            self.serial += 1;
            self.rows.push(Agent::new(self.serial));
            self.rows.len() - 1
        });
        let a = &mut self.rows[idx];
        if key(run) && self.ignored.iter().any(|(n, s)| *n == a.number && s == run) {
            return None;
        }
        if key(run) && a.run != run {
            if !a.run.is_empty() {
                if !start || self.ignored.len() >= 128 {
                    return None;
                }
                self.ignored.push((a.number, a.run.clone()));
                let mut fresh = Agent::new(a.number);
                fresh.aliases = std::mem::take(&mut a.aliases);
                fresh.id = std::mem::take(&mut a.id);
                fresh.role.clone_from(&a.role);
                fresh.title.clone_from(&a.title);
                fresh.parent = a.parent;
                *a = fresh;
            }
            a.run = run.into()
        }
        for &id in ids {
            if key(id) && a.aliases.len() < 8 && !a.aliases.iter().any(|s| s == id) {
                a.aliases.push(id.into())
            }
        }
        if a.parent.is_none() {
            a.parent = parent
        }
        Some(a)
    }
    pub fn claude(&mut self, v: &Value<'_>) {
        if v["ambient"].yes() || v["patch"]["ambient"].yes() {
            return;
        }
        let parent = v["parent_tool_use_id"].text();
        if v["type"].text() == "assistant" {
            if !parent.is_empty() && !self.contains(parent) {
                return;
            }
            for part in v["message"]["content"].items() {
                if part["type"].text() != "tool_use"
                    || !matches!(part["name"].text(), "Agent" | "Task")
                {
                    continue;
                }
                let input = &part["input"];
                if input["ambient"].yes() {
                    continue;
                }
                if let Some(a) = self.get(&[part["id"].text()], "", true, parent) {
                    replace(&mut a.title, input["description"].text());
                    replace(&mut a.role, input["subagent_type"].text());
                    a.apply_settings(input, true);
                    a.background |= input["run_in_background"].yes();
                }
                if let Some(i) = self.find(part["id"].text()) {
                    self.follow(i);
                }
            }
            return;
        }
        if v["type"].text() != "system" {
            return;
        }
        let kind = v["subtype"].text();
        if !matches!(
            kind,
            "task_started" | "task_progress" | "task_updated" | "task_notification"
        ) {
            return;
        }
        if self.tells_flow(v) {
            return self.flow(kind, v);
        }
        let ty = v["task_type"].text();
        if !matches!(ty, "" | "local_agent" | "agent" | "subagent") {
            return;
        }
        let task = v["task_id"].text();
        let run = v["run_id"].text();
        let ids = [task, v["agent_id"].text(), v["tool_use_id"].text()];
        let start = kind == "task_started"
            && (!ty.is_empty()
                || !v["subagent_type"].text().is_empty()
                || ids.iter().any(|id| self.contains(id)));
        let patch = if kind == "task_updated" {
            &v["patch"]
        } else {
            v
        };
        let status = Status::parse(patch["status"].text());
        let total = patch["usage"]["total_tokens"]
            .number()
            .or_else(|| v["usage"]["total_tokens"].number());
        let combined = format!("{task}:{run}");
        if !start && !ids.iter().any(|id| self.contains(id)) {
            if key(task)
                && run.len() <= 256
                && (self.pending.len() < MAX || self.pending.contains_key(&combined))
                && (status.is_some() || kind == "task_updated")
            {
                let pending = self.pending.entry(combined).or_default();
                pending.status = status.or(pending.status);
                pending.tokens = total.max(pending.tokens);
                replace(&mut pending.description, patch["description"].text());
                replace(&mut pending.model, v["model"].text());
                replace(&mut pending.effort, effort_level(v));
                if kind == "task_updated" {
                    replace(&mut pending.model, patch["model"].text());
                    replace(&mut pending.effort, effort_level(patch));
                }
            }
            return;
        }
        let pending = self.pending.remove(&combined);
        let parent = if !v["parent_task_id"].text().is_empty() {
            v["parent_task_id"].text()
        } else {
            parent
        };
        let Some(a) = self.get(&ids, run, start, parent) else {
            return;
        };
        a.named(task);
        a.settings(v);
        if kind == "task_updated" {
            a.settings(patch);
        }
        a.usage(total);
        if !a.status.live() && !matches!(a.status, Status::Idle | Status::Lost) {
            return;
        }
        if let Value::Bool(b) = patch["is_backgrounded"] {
            a.background = b
        }
        replace(&mut a.role, v["subagent_type"].text());
        if kind != "task_progress" {
            replace(&mut a.title, patch["description"].text())
        }
        if kind == "task_notification" {
            a.note(v["summary"].text())
        }
        a.depth = v["spawn_depth"].number().or(a.depth);
        let u = &v["usage"];
        a.tools = u["tool_uses"].number().or(a.tools);
        let permission_wait = a.permission_wait;
        a.set(
            status.unwrap_or(if kind == "task_updated" {
                a.status
            } else {
                Status::Running
            }),
            u["duration_ms"].number(),
        );
        a.wait_reason(patch);
        if kind == "task_updated" && status.is_none() && permission_wait {
            a.permission_wait = true;
        }
        if kind == "task_progress" {
            a.note(v["last_tool_name"].text());
            a.note(v["description"].text());
            a.note(v["summary"].text());
        }
        if let Some(pending) = pending {
            a.usage(pending.tokens);
            if let Some(state) = pending.status {
                a.set(state, None);
            }
            if !pending.model.is_empty() {
                a.model = pending.model;
                (a.model_requested, a.assumed.0) = (false, false);
            }
            if !pending.effort.is_empty() {
                a.effort = pending.effort;
                (a.effort_requested, a.assumed.1) = (false, false);
            }
            replace(&mut a.title, &pending.description)
        }
        if let Some(i) = ids.iter().find_map(|id| self.find(id)) {
            self.follow(i);
        }
    }
    /// A thread's last context is not its cumulative usage. Only accept
    /// totals from children that this connection has already seen spawned.
    pub(crate) fn codex_usage(&mut self, root: &str, p: &Value<'_>) -> bool {
        let id = p["threadId"].text();
        if id == root {
            return false;
        }
        let Some(i) = self.find(id) else {
            return false;
        };
        self.rows[i].codex_snapshot(p)
    }
    /// Messages from a sibling may update status, but cannot change the
    /// original parent or supply an assignment on its behalf.
    fn codex_child(
        &mut self,
        sender: &str,
        id: &str,
        start: bool,
        task: Option<&Value<'_>>,
    ) -> Option<&mut Agent> {
        let parent = self.find(sender).map(|p| self.rows[p].number);
        let child = match self.find(id) {
            Some(i) => &mut self.rows[i],
            None => self.get(&[id], "", start, sender)?,
        };
        child.named(id);
        if let Some(item) = task
            && child.parent == parent
            && safe_id(sender)
            && safe_id(id)
        {
            child.assigned(item);
        }
        Some(child)
    }
    pub fn codex(&mut self, root: &str, p: &Value<'_>) {
        let sender = p["threadId"].text();
        if sender != root && !self.contains(sender) {
            return;
        }
        let item = &p["item"];
        match item["type"].text() {
            "collabAgentToolCall" if item["senderThreadId"].text() == sender => {
                let spawn = item["tool"].text() == "spawnAgent";
                let receivers = item["receiverThreadIds"].items();
                for receiver in receivers.iter().take(MAX) {
                    let id = receiver.text();
                    if id == root || id == sender || !key(id) {
                        continue;
                    }
                    let task = (spawn && receivers.len() == 1).then_some(item);
                    let Some(a) = self.codex_child(sender, id, spawn, task) else {
                        self.spoken_to(id, sender, "");
                        continue;
                    };
                    if spawn {
                        a.apply_settings(item, true);
                    }
                    let state = &item["agentsStates"][id];
                    a.settings(state);
                    a.codex_snapshot(state);
                    if let Some(status) = Status::parse(state["status"].text())
                        && a.status.live()
                    {
                        a.set(status, None);
                        a.wait_reason(state)
                    }
                    if let Some(i) = self.find(id) {
                        self.follow(i);
                    }
                }
            }
            "subAgentActivity" => {
                let id = item["agentThreadId"].text();
                if id == root || id == sender || !key(id) {
                    return;
                }
                let Some(status) = Status::parse(item["kind"].text()) else {
                    return;
                };
                let started = item["kind"].text() == "started";
                if !started && !self.contains(id) {
                    if status == Status::Running {
                        self.spoken_to(id, sender, item["agentPath"].text())
                    }
                    return;
                }
                let late = self.threads.earlier(id, item);
                let own =
                    !item["senderThreadId"].exists() || item["senderThreadId"].text() == sender;
                let task = (started && own).then_some(item);
                if let Some(a) = self.codex_child(sender, id, started, task) {
                    replace(&mut a.title, item["agentPath"].text());
                    a.settings(item);
                    a.codex_snapshot(item);
                    if a.status.live() && !late {
                        a.set(status, None);
                        a.wait_reason(item)
                    }
                }
                if let Some(i) = self.find(id) {
                    self.follow(i);
                }
            }
            _ => (),
        }
    }
    pub fn acp(&mut self, u: &Value<'_>) {
        let id = u["sessionId"].text();
        if let Some(a) = self.get(&[id], "", true, "") {
            replace(&mut a.title, u["title"].text());
            a.settings(u);
            a.settings(&u["state"]);
            a.note(u["description"].text());
            a.usage(reported_total(u).or_else(|| reported_total(&u["state"])));
            if let Some(status) = Status::parse(u["state"]["state"].text()) {
                a.set(status, None);
                a.wait_reason(&u["state"])
            }
        }
    }
}

/// A background launch itself is not completion. Non-execution metadata
/// belongs to one tool call, even in a message carrying several results.
pub(crate) fn result_status(v: &Value<'_>, part: &Value<'_>) -> Option<Status> {
    let id = part["tool_use_id"].text();
    if part["is_error"].yes() {
        return Some(Status::Failed);
    }
    if !id.is_empty()
        && v["tool_result_meta"]
            .items()
            .iter()
            .any(|m| m["id"].text() == id && m["non_execution_kind"].exists())
    {
        return Some(Status::Stopped);
    }
    Status::parse(v["tool_use_result"]["status"].text()).filter(|s| !s.live())
}
/// Do not present absent or inconsistent fields as zeroes. Reasoning is
/// already included in output, just as cached input is included in input.
fn breakdown(v: &Value<'_>, total: Option<u64>) -> Option<Tokens> {
    let total = total?;
    let input = v["inputTokens"].number::<u64>()?;
    let read = v["cachedInputTokens"].number::<u64>()?;
    let output = v["outputTokens"].number::<u64>()?;
    (read <= input && input.checked_add(output) == Some(total)).then_some(Tokens {
        input,
        read,
        output,
        total,
        ..Tokens::default()
    })
}
/// Apart from the parts of the reported number, which an older window takes only with its sum.
fn told_steps(t: Tokens) -> String {
    format!(
        r#""steps":{{"inputTokens":{},"cachedInputTokens":{},"outputTokens":{}}},"#,
        t.input, t.read, t.output
    )
}
fn steps(v: &Value<'_>) -> Option<Tokens> {
    let input = v["inputTokens"].number::<u64>()?;
    breakdown(v, input.checked_add(v["outputTokens"].number()?))
}
/// Only explicit agent-level totals. Context occupancy and cached inputs
/// are not additional tokens to add here.
fn reported_total(v: &Value<'_>) -> Option<u64> {
    v["tokenUsage"]["total"]["totalTokens"]
        .number()
        .or_else(|| v["usage"]["totalTokens"].number())
        .or_else(|| v["usage"]["total_tokens"].number())
        .or_else(|| v["totalTokens"].number())
}
pub(crate) fn replace(s: &mut String, value: &str) {
    let text = public(value);
    if !text.is_empty() {
        *s = text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn send(r: &mut Roster, s: &str) {
        r.claude(&crate::json::parse(s.as_bytes()).unwrap())
    }
    #[test]
    fn assignment_text_ignores_opaque_and_oversized_values() {
        for text in [
            "",
            "  ",
            "[encrypted]",
            "base64:AAAA",
            r#"{"encryptedContent":"AAA"}"#,
            "enc:v1:0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF",
        ] {
            assert!(assignment_text(text).is_none());
        }
        assert!(assignment_text(&"ok ".repeat(12_000)).is_none());
        assert!(assignment_text(&"A".repeat(96)).is_none());
        for words in ["Base64: düzelt", "Base64: review", "enc:çalıştır"] {
            assert_eq!(assignment_text(words).as_deref(), Some(words));
        }
        let path = "Update /workspace/src/dashboard/very_long_component_name_for_dashboard_refresh_view/index.rs";
        assert_eq!(assignment_text(path).as_deref(), Some(path));
        assert_eq!(
            assignment_text("  Birinci adım\nİkinci \u{202e}adım  ").as_deref(),
            Some("Birinci adım\nİkinci adım")
        );
    }
    #[test]
    fn assignments_are_private_to_the_explicit_spawn_target() {
        let mut roster = Roster::default();
        let spawn = |r: &mut Roster, sender: &str, tool: &str, recipients: &str, task: &str| {
            let data = format!(
                r#"{{"threadId":"root","item":{{"type":"collabAgentToolCall","senderThreadId":"{sender}","tool":"{tool}","receiverThreadIds":{recipients},"prompt":"{task}"}}}}"#
            );
            r.codex("root", &crate::json::parse(data.as_bytes()).unwrap());
        };
        let child = r#"["child"]"#;
        spawn(&mut roster, "wrong", "spawnAgent", child, "wrong sender");
        assert!(roster.rows.is_empty());
        spawn(
            &mut roster,
            "root",
            "spawnAgent",
            r#"["child","other"]"#,
            "ambiguous",
        );
        spawn(&mut roster, "root", "sendInput", child, "direction");
        let sibling = br#"{"threadId":"other","item":{"type":"subAgentActivity","agentThreadId":"child","kind":"started","task":"wrong parent"}}"#;
        for _ in 0..2 {
            roster.codex("root", &crate::json::parse(sibling).unwrap());
        }
        assert_eq!(roster.rows[0].parent, None);
        assert!(roster.rows.iter().all(|a| a.assignment().is_none()));
        spawn(&mut roster, "root", "spawnAgent", child, "Private task");
        spawn(&mut roster, "root", "spawnAgent", child, "late duplicate");
        assert_eq!(roster.rows[0].clone().assignment(), Some("Private task"));
        assert!(roster.rows[1].assignment().is_none());
        assert!(!format!("{roster:?}").contains("Private task"));
        assert!(!encode(&roster.rows).contains("Private task"));
    }
    #[test]
    fn activity_only_shares_explicit_assignments_when_started() {
        let mut roster = Roster::default();
        for (kind, task) in [
            ("started", "[encrypted]"),
            ("interacted", "follow-up"),
            ("started", "read the files"),
        ] {
            let data = format!(
                r#"{{"threadId":"root","item":{{"type":"subAgentActivity","kind":"{kind}","agentThreadId":"child","task":"{task}"}}}}"#
            );
            roster.codex("root", &crate::json::parse(data.as_bytes()).unwrap());
        }
        assert_eq!(roster.rows[0].assignment(), Some("read the files"));
    }
    #[test]
    fn child_usage_breakdown_is_a_snapshot_and_settings_belong_to_the_child() {
        let mut r = Roster::default();
        let start = br#"{"threadId":"root","item":{"type":"subAgentActivity","agentThreadId":"child","kind":"started","model":"gpt-6.3-astra","reasoningEffort":"ultra"}}"#;
        r.codex("root", &crate::json::parse(start).unwrap());
        let sample = br#"{"threadId":"child","tokenUsage":{"total":{"totalTokens":678763,"inputTokens":678388,"cachedInputTokens":663963,"outputTokens":375,"reasoningOutputTokens":128},"last":{"totalTokens":12000}}}"#;
        let sample = crate::json::parse(sample).unwrap();
        assert!(r.codex_usage("root", &sample));
        assert!(!r.codex_usage("root", &sample));
        let wire = r.rows[0].encode();
        let copy = Agent::decode(&crate::json::parse(wire.as_bytes()).unwrap()).unwrap();
        assert_eq!((&*copy.model, &*copy.effort), ("gpt-6.3-astra", "ultra"));
        assert_eq!(copy.tokens, Some(678763));
        let usage = copy.breakdown.unwrap();
        assert_eq!(
            (usage.input - usage.read, usage.read, usage.output),
            (14425, 663963, 375)
        );
        let bad = br#"{"threadId":"child","tokenUsage":{"total":{"totalTokens":700000,"inputTokens":699999,"cachedInputTokens":700001,"outputTokens":1}}}"#;
        assert!(r.codex_usage("root", &crate::json::parse(bad).unwrap()));
        assert!(r.rows[0].breakdown.is_none());
        assert!(!r.codex_usage("root", &sample));
        assert!(r.rows[0].breakdown.is_none());
    }
    #[test]
    fn the_sum_of_all_steps_goes_beside_the_reported_number() {
        let mut a = Agent::new(1);
        (a.tokens, a.status) = (Some(286_797), Status::Running);
        let old = a.encode();
        assert!(!old.contains("steps") && !old.contains("inputTokens"));
        let copy = |wire: &str| Agent::decode(&crate::json::parse(wire.as_bytes()).unwrap());
        assert_eq!(copy(&old).unwrap().steps, None);
        a.steps = Some(Tokens {
            input: 4_763_322,
            read: 4_702_118,
            output: 49_008,
            total: 4_812_330,
            ..Tokens::default()
        });
        let wire = a.encode();
        let there = copy(&wire).unwrap();
        assert_eq!((there.tokens, there.steps), (Some(286_797), a.steps));
        assert_eq!(there.breakdown, None);
        // An older window looks only for parts beside the number itself.
        let v = crate::json::parse(wire.as_bytes()).unwrap();
        assert!(!v["inputTokens"].exists());
        let bad = wire.replace("4702118", "9702118");
        assert_eq!(copy(&bad).unwrap().steps, None);
    }
    #[test]
    fn actual_settings_win_in_either_event_order() {
        let requested = br#"{"threadId":"root","item":{"type":"collabAgentToolCall","tool":"spawnAgent","senderThreadId":"root","receiverThreadIds":["a"],"model":"large","reasoningEffort":"low"}}"#;
        let resolved = br#"{"threadId":"root","item":{"type":"subAgentActivity","agentThreadId":"a","kind":"started","model":"small","reasoningEffort":"high"}}"#;
        for events in [
            [requested.as_slice(), resolved.as_slice()],
            [resolved, requested],
        ] {
            let mut r = Roster::default();
            for item in events {
                r.codex("root", &crate::json::parse(item).unwrap());
            }
            let a = &r.rows[0];
            assert_eq!((&*a.model, &*a.effort), ("small", "high"));
            assert!(!a.model_requested && !a.effort_requested);
        }
    }
    #[test]
    fn only_explicit_agent_settings_survive_partial_updates() {
        let mut r = Roster::default();
        for item in [
            r#"{"type":"collabAgentToolCall","tool":"spawnAgent","senderThreadId":"root","receiverThreadIds":["a"],"model":"small","reasoningEffort":"low"}"#,
            r#"{"type":"subAgentActivity","agentThreadId":"a","kind":"completed","model":null,"reasoningEffort":null}"#,
            r#"{"type":"subAgentActivity","agentThreadId":"b","kind":"started"}"#,
        ] {
            let p = format!(r#"{{"threadId":"root","item":{item}}}"#);
            r.codex("root", &crate::json::parse(p.as_bytes()).unwrap());
        }
        assert_eq!(r.rows[0].model, "small");
        assert_eq!(r.rows[0].effort, "low");
        let encoded = r.rows[0].encode();
        let a = Agent::decode(&crate::json::parse(encoded.as_bytes()).unwrap()).unwrap();
        assert!(a.model_requested && a.effort_requested);
        assert!(r.rows[1].effort.is_empty() && r.rows[1].model.is_empty());
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_started","task_type":"local_agent","task_id":"c","model":"opus","effort":"high"}"#,
        );
        assert_eq!(r.rows[2].effort, "high");
        assert_eq!(r.rows[2].model, "opus");
    }
    #[test]
    fn codex_child_totals_are_cumulative_scoped_and_survive_ssh() {
        let mut r = Roster::default();
        let start = br#"{"threadId":"root","item":{"type":"subAgentActivity","agentThreadId":"child","kind":"started"}}"#;
        r.codex("root", &crate::json::parse(start).unwrap());
        for (id, total, changed) in [
            ("root", 32000, false),
            ("other", 91000, false),
            ("child", 12000, true),
            ("child", 12000, false),
            ("child", 8000, false),
        ] {
            let data = format!(
                r#"{{"threadId":"{id}","tokenUsage":{{"total":{{"totalTokens":{total}}},"last":{{"totalTokens":800}}}}}}"#
            );
            assert_eq!(
                r.codex_usage("root", &crate::json::parse(data.as_bytes()).unwrap()),
                changed
            );
        }
        assert_eq!(r.rows.len(), 1);
        let data = r.rows[0].encode();
        let copy = Agent::decode(&crate::json::parse(data.as_bytes()).unwrap()).unwrap();
        assert_eq!(copy.tokens, Some(12000));
    }
    #[test]
    fn acp_uses_explicit_totals_and_ignores_context_occupancy() {
        let mut r = Roster::default();
        for (data, expected) in [
            (r#"{"sessionId":"a","usage":{"used":400}}"#, None),
            (
                r#"{"sessionId":"a","state":{"usage":{"totalTokens":0}}}"#,
                Some(0),
            ),
            (
                r#"{"sessionId":"a","usage":{"totalTokens":7500}}"#,
                Some(7500),
            ),
            (
                r#"{"sessionId":"a","state":{"state":"completed"}}"#,
                Some(7500),
            ),
        ] {
            r.acp(&crate::json::parse(data.as_bytes()).unwrap());
            assert_eq!(r.rows[0].tokens, expected);
        }
    }
    #[test]
    fn late_notification_nested_same_names_and_restarts() {
        let mut r = Roster::default();
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_updated","task_id":"1","run_id":"a1","patch":{"effort":"high"}}"#,
        );
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_notification","task_id":"1","run_id":"a1","status":"completed","model":"opus","usage":{"total_tokens":165}}"#,
        );
        for i in 0..5 {
            send(
                &mut r,
                &format!(
                    r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"Agent","id":"t{i}","input":{{"prompt":"PRIVATE","description":"Araştır"}}}}]}}}}"#
                ),
            );
            send(
                &mut r,
                &format!(
                    r#"{{"type":"system","subtype":"task_started","task_id":"{i}","run_id":"a{i}","tool_use_id":"t{i}","task_type":"local_agent","parent_task_id":"{}"}}"#,
                    if i == 4 { "2" } else { "" }
                ),
            );
        }
        for ty in ["local_bash", "remote_agent_not_supported"] {
            send(
                &mut r,
                &format!(
                    r#"{{"type":"system","subtype":"task_started","task_id":"x","task_type":"{ty}"}}"#
                ),
            )
        }
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_started","task_id":"other","ambient":true,"task_type":"local_agent"}"#,
        );
        for n in [3, 7, 7] {
            send(
                &mut r,
                &format!(
                    r#"{{"type":"system","subtype":"task_progress","task_id":"2","run_id":"a2","usage":{{"total_tokens":{n},"duration_ms":157000}}}}"#
                ),
            )
        }
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_updated","task_id":"2","patch":{"is_backgrounded":true}}"#,
        );
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_notification","task_id":"0","status":"completed"}"#,
        );
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_notification","task_id":"3","status":"failed"}"#,
        );
        assert_eq!(r.rows.len(), 5);
        assert_eq!(count(&r.rows), "2 çalışıyor · 2 tamamlandı · 1 hata");
        assert_eq!(r.rows[4].parent, Some(3));
        assert_eq!(r.rows[4].tokens, None);
        assert_eq!(r.rows[1].tokens, Some(165));
        assert_eq!((&*r.rows[1].model, &*r.rows[1].effort), ("opus", "high"));
        assert_eq!(r.rows[2].tokens, Some(7));
        assert!(r.rows[2].background && r.rows[2].millis() >= 157000);
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_started","task_id":"3","task_type":"local_agent","run_id":"b3"}"#,
        );
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_notification","task_id":"3","status":"failed","run_id":"a3"}"#,
        );
        assert_eq!(r.rows[3].status, Status::Running);
        r.disconnected();
        assert_eq!(r.rows[3].status, Status::Lost);
        let wire = format!("[{}]", encode(&r.rows));
        assert!(!wire.contains("PRIVATE") && !wire.contains("b3"));
        let other = crate::json::parse(wire.as_bytes())
            .unwrap()
            .items()
            .iter()
            .filter_map(Agent::decode)
            .collect::<Vec<_>>();
        assert_eq!(count(&other), count(&r.rows))
    }
    #[test]
    fn collab_cannot_count_unrelated_threads_or_finish_on_spawn() {
        let mut r = Roster::default();
        for (thread, tool) in [
            ("wrong", "spawnAgent"),
            ("root", "spawnAgent"),
            ("root", "wait"),
            ("root", "sendInput"),
        ] {
            let v = format!(
                r#"{{"threadId":"{thread}","item":{{"type":"collabAgentToolCall","id":"a","tool":"{tool}","senderThreadId":"{thread}","receiverThreadIds":["child"],"status":"completed","agentsStates":{{"child":{{"status":"running"}}}}}}}}"#
            );
            r.codex("root", &crate::json::parse(v.as_bytes()).unwrap());
            if thread == "wrong" {
                assert!(r.rows.is_empty())
            }
        }
        assert_eq!(r.rows.len(), 1);
        assert_eq!(r.rows[0].status, Status::Running);
        r.codex("root",&crate::json::parse(br#"{"threadId":"root","item":{"type":"subAgentActivity","agentThreadId":"child","kind":"completed","agentPath":"workspace"}} "#).unwrap());
        assert_eq!(r.rows[0].status, Status::Complete);
        let msg = crate::json::parse(
            br#"{"sessionId":"agyChild","title":"Review","state":{"state":"running"}}"#,
        )
        .unwrap();
        r.acp(&msg);
        r.acp(&msg);
        assert_eq!(r.rows.len(), 2)
    }
    #[test]
    fn a_row_knows_the_name_of_its_log_and_tells_it_to_nobody() {
        let mut r = Roster::default();
        send(
            &mut r,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Agent","id":"toolu_1","input":{"description":"Ara"}}]}}"#,
        );
        assert_eq!((r.rows[0].id(), r.works("toolu_1")), ("", false));
        send(
            &mut r,
            r#"{"type":"system","subtype":"task_started","task_id":"a41f","tool_use_id":"toolu_1","task_type":"local_agent"}"#,
        );
        assert_eq!((r.rows[0].id(), r.works("a41f")), ("a41f", true));
        assert!(!r.rows[0].encode().contains("a41f"));
        let bad = r#"{"type":"system","subtype":"task_started","task_id":"../a","task_type":"local_agent"}"#;
        send(&mut r, bad);
        assert_eq!(r.rows[1].id(), "");
    }
    #[test]
    fn another_computer_gets_an_alias_of_the_log_and_hands_it_on() {
        let mut row = Agent::new(1);
        assert!(row.alias().is_none() && !row.encode().contains("alias"));
        row.call("a41f");
        let alias = crate::chores::alias("a41f");
        let read = |row: &Agent| {
            let wire = row.encode();
            Agent::decode(&crate::json::parse(wire.as_bytes()).unwrap()).unwrap()
        };
        let there = read(&read(&row));
        assert_eq!((there.id(), there.alias()), ("", Some(alias)));
        row.by = Some(Provider::Codex);
        assert!(row.alias().is_none() && read(&row).alias().is_none());
    }
    #[test]
    fn the_oldest_that_have_ended_make_room_for_those_that_work() {
        let mut r = Roster::default();
        let tell = |r: &mut Roster, id: usize, kind: &str| {
            let item = format!(
                r#"{{"threadId":"d","item":{{"type":"subAgentActivity","agentThreadId":"c{id}","agentPath":"/root/a{id}","kind":"{kind}"}}}}"#
            );
            r.codex("d", &crate::json::parse(item.as_bytes()).unwrap());
        };
        (0..MAX).for_each(|id| tell(&mut r, id, "started"));
        tell(&mut r, MAX, "started");
        assert!(!r.works(&format!("c{MAX}")), "all of them work");
        (1..MAX).for_each(|id| tell(&mut r, id, "completed"));
        tell(&mut r, MAX, "started");
        assert!(r.works("c0") && r.works(&format!("c{MAX}")));
        assert!(r.rows.len() == MAX && !r.contains("c1") && r.contains("c2"));
        assert_eq!(r.rows.last().unwrap().number, MAX as u64 + 1);
    }
    #[test]
    fn a_thread_of_codex_that_was_told_to_stop_says_so() {
        let mut r = Roster::default();
        let item = r#"{"threadId":"d","item":{"type":"subAgentActivity","agentThreadId":"c1","agentPath":"/root/ara","kind":"started"}}"#;
        r.codex("d", &crate::json::parse(item.as_bytes()).unwrap());
        assert!(r.works("c1"));
        let mut over = |thread: &str, status: &str| {
            let line = format!(
                r#"{{"method":"turn/completed","params":{{"threadId":"{thread}","turn":{{"id":"t","status":"{status}"}}}}}}"#
            );
            r.codex_turn("d", &crate::json::parse(line.as_bytes()).unwrap())
        };
        assert!(!over("d", "interrupted") && !over("c1", "completed"));
        assert!(over("c1", "interrupted") && !over("c1", "interrupted"));
        assert_eq!(r.rows[0].status, Status::Stopped);
    }
}
