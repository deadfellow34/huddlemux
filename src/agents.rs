//! Bounded, read-only provider agent roster. One roster belongs to one
//! authenticated provider connection and root turn. Never a process handle.
use crate::{
    json::{Value, quote},
    model::{clean, safe_id},
};
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};
pub const MAX: usize = 64;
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
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "running" | "started" | "interacted" => Self::Running,
            "pendingInit" | "pending" | "requires_action" => Self::Waiting,
            "idle" => Self::Idle,
            "failed" | "errored" => Self::Failed,
            "completed" => Self::Complete,
            "interrupted" | "killed" | "shutdown" | "stopped" => Self::Stopped,
            "lost" | "notFound" | "unknown" => Self::Lost,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug)]
pub struct Agent {
    pub number: u64,
    pub parent: Option<u64>,
    pub role: String,
    pub title: String,
    pub model: String,
    pub status: Status,
    pub background: bool,
    /// Cumulative tokens reported for this agent. Missing is distinct from zero.
    pub tokens: Option<u64>,
    pub tools: Option<u64>,
    pub history: VecDeque<String>,
    pub updated: Instant,
    pub depth: Option<u64>,
    since: Instant,
    base: u64,
    run: String,
    aliases: Vec<String>,
    id: String,
}
impl Agent {
    /// Snapshots may be repeated by the provider or arrive out of order.
    /// A new run gets a fresh Agent in Roster::get.
    fn usage(&mut self, total: Option<u64>) -> bool {
        if total <= self.tokens {
            return false;
        }
        self.tokens = total;
        if self.status.live() {
            self.updated = Instant::now();
        }
        true
    }
    /// The name of its log, by which it can also be ended. Empty while it is not known.
    /// It never leaves this computer.
    pub fn id(&self) -> &str {
        &self.id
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
            parent: None,
            role: "Ajan".into(),
            title: format!("Alt ajan {n}"),
            model: String::new(),
            status: Status::Waiting,
            background: false,
            tokens: None,
            tools: None,
            history: VecDeque::new(),
            updated: now,
            depth: None,
            since: now,
            base: 0,
            run: String::new(),
            aliases: vec![],
            id: String::new(),
        }
    }
    pub fn encode(&self) -> String {
        let history = self
            .history
            .iter()
            .map(|s| quote(s))
            .collect::<Vec<_>>()
            .join(",");
        let opt = |n: Option<u64>| n.map_or("null".into(), |n| n.to_string());
        // Only of one that got lost it is said when it was last heard.
        let quiet = match self.status {
            Status::Lost => format!(r#""quiet":{},"#, self.updated.elapsed().as_secs()),
            _ => String::new(),
        };
        format!(
            r#"{{{quiet}"number":{},"parent":{},"role":{},"model":{},"title":{},"status":{},"background":{},"tokens":{},"tools":{},"ms":{},"history":[{history}]}}"#,
            self.number,
            opt(self.parent),
            quote(&self.role),
            quote(&self.model),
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
        a.model = public(v["model"].text());
        a.status = [Running, Waiting, Failed, Complete, Stopped, Lost, Idle]
            .into_iter()
            .find(|x| x.label() == v["status"].text())?;
        a.background = v["background"].yes();
        a.tokens = v["tokens"].number();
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
#[derive(Default, Clone, Debug)]
pub struct Roster {
    pub rows: Vec<Agent>,
    // Only validated, bounded state patches can wait for task_started.
    pending: HashMap<String, (Status, String, Option<u64>)>,
    ignored: Vec<(u64, String)>,
    serial: u64,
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
    pub fn running(&self) -> bool {
        self.rows.iter().any(|a| a.status.live())
    }
    pub fn disconnected(&mut self) {
        for a in &mut self.rows {
            if a.status.live() {
                a.set(Status::Lost, None)
            }
        }
    }
    /// A new message begins on the same connection: only what still works comes along.
    pub fn move_on(&mut self) {
        self.rows.retain(|a| a.status.live());
        if self.rows.is_empty() {
            *self = Self::default()
        }
    }
    /// The user stopped the turn and everything that worked for it.
    pub(crate) fn stopped(&mut self) {
        for a in self.rows.iter_mut().filter(|a| a.status.live()) {
            a.set(Status::Stopped, None)
        }
    }
    /// Codex ended the turn of a sub-agent because it was told to. True when that is new.
    pub(crate) fn interrupted(&mut self, v: &Value<'_>) -> bool {
        let p = &v["params"];
        let told =
            v["method"].text() == "turn/completed" && p["turn"]["status"].text() == "interrupted";
        let row = self.find(p["threadId"].text()).filter(|_| told);
        let row = row.map(|i| &mut self.rows[i]);
        let row = row.filter(|a| a.status.live());
        let new = row.is_some();
        if let Some(a) = row {
            a.set(Status::Stopped, None)
        }
        new
    }
    /// The running agent that goes by this name.
    pub(crate) fn works(&self, id: &str) -> bool {
        self.rows.iter().any(|a| a.id == id && a.status.live())
    }
    /// Whether an agent runs that goes by none of the known names.
    pub(crate) fn stray(&self, known: impl Fn(&str) -> bool) -> bool {
        let mut running = self.rows.iter().filter(|a| a.status.live());
        running.any(|a| !a.aliases.iter().any(|id| known(id)))
    }
    pub fn merge(&mut self, agent: Agent) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.number == agent.number) {
            *row = agent
        } else if self.rows.len() < MAX {
            self.rows.push(agent)
        }
    }
    fn get(&mut self, ids: &[&str], run: &str, start: bool, parent: &str) -> Option<&mut Agent> {
        let pos = ids.iter().find_map(|x| self.find(x));
        if pos.is_none() && (!start || self.rows.len() >= MAX || !ids.iter().any(|v| key(v))) {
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
                    replace(&mut a.model, input["model"].text());
                    a.background |= input["run_in_background"].yes();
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
                && self.pending.len() < 64
                && let Some(state) = status
            {
                self.pending.insert(
                    combined,
                    (state, public(patch["description"].text()), total),
                );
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
        a.set(
            status.unwrap_or(if kind == "task_updated" {
                a.status
            } else {
                Status::Running
            }),
            u["duration_ms"].number(),
        );
        if kind == "task_progress" {
            a.note(v["last_tool_name"].text());
            a.note(v["description"].text());
            a.note(v["summary"].text());
        }
        if let Some((state, desc, tokens)) = pending {
            a.usage(tokens);
            a.set(state, None);
            replace(&mut a.title, &desc)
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
        self.rows[i].usage(p["tokenUsage"]["total"]["totalTokens"].number())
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
                for receiver in item["receiverThreadIds"].items().iter().take(MAX) {
                    let id = receiver.text();
                    if id == root || id == sender || !key(id) {
                        continue;
                    }
                    let Some(a) = self.get(&[id], "", spawn, sender) else {
                        continue;
                    };
                    a.named(id);
                    replace(&mut a.model, item["model"].text());
                    let state = &item["agentsStates"][id];
                    a.usage(reported_total(state));
                    if let Some(status) = Status::parse(state["status"].text())
                        && a.status.live()
                    {
                        a.set(status, None)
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
                if let Some(a) = self.get(&[id], "", item["kind"].text() == "started", sender) {
                    a.named(id);
                    replace(&mut a.title, item["agentPath"].text());
                    replace(&mut a.model, item["model"].text());
                    a.usage(reported_total(item));
                    if a.status.live() {
                        a.set(status, None)
                    }
                }
            }
            _ => (),
        }
    }
    pub fn acp(&mut self, u: &Value<'_>) {
        let id = u["sessionId"].text();
        if let Some(a) = self.get(&[id], "", true, "") {
            replace(&mut a.title, u["title"].text());
            a.note(u["description"].text());
            a.usage(reported_total(u).or_else(|| reported_total(&u["state"])));
            if let Some(status) = Status::parse(u["state"]["state"].text()) {
                a.set(status, None)
            }
        }
    }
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
            r#"{"type":"system","subtype":"task_notification","task_id":"1","run_id":"a1","status":"completed","usage":{"total_tokens":165}}"#,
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
    fn a_thread_of_codex_that_was_told_to_stop_says_so() {
        let mut r = Roster::default();
        let item = r#"{"threadId":"d","item":{"type":"subAgentActivity","agentThreadId":"c1","agentPath":"/root/ara","kind":"started"}}"#;
        r.codex("d", &crate::json::parse(item.as_bytes()).unwrap());
        assert!(r.works("c1"));
        let mut over = |thread: &str, status: &str| {
            let line = format!(
                r#"{{"method":"turn/completed","params":{{"threadId":"{thread}","turn":{{"id":"t","status":"{status}"}}}}}}"#
            );
            r.interrupted(&crate::json::parse(line.as_bytes()).unwrap())
        };
        assert!(!over("d", "interrupted") && !over("c1", "completed"));
        assert!(over("c1", "interrupted") && !over("c1", "interrupted"));
        assert_eq!(r.rows[0].status, Status::Stopped);
    }
}
