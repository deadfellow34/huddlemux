//! Bounded per-turn display state. Only public summaries and tool metadata belong here.
use crate::{
    chat::narration::Narration, json::Value, model::clean, subscription::codex_steps::script, time,
};
use std::{
    collections::{HashMap, VecDeque},
    time::Instant,
};

/// Each level shows what the one before it shows, and more.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Detail {
    Low,
    #[default]
    Medium,
    High,
    /// Thoughts, whole commands and what came back.
    Full,
}
impl Detail {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "off" | "low" => Ok(Self::Low),
            "on" | "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            "full" => Ok(Self::Full),
            _ => Err("Görünüm seviyesi off, on, low, medium, high veya full olmalı.".into()),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Full => "full",
        }
    }
}
pub const HISTORY: usize = 32;
pub const LIMIT: usize = 4096;
const RECONNECTS: &str = "Codex bağlantısı koptu, yeniden deneniyor";
pub struct Tool {
    pub name: String,
    pub started: Instant,
    pub bytes: usize,
}

pub struct Progress {
    pub agents: crate::agents::Roster,
    pub level: Detail,
    pub phase: String,
    pub summary: String,
    /// Bytes cut off the front of `summary` when it grew long, so its end keeps
    /// one position through the whole turn.
    pub summary_cut: usize,
    section: String,
    /// Where the section and its part begin, counted like the end of `summary`.
    section_at: usize,
    part_at: usize,
    claude_message: String,
    pub note: String,
    pub thinking: bool,
    claude_block: Option<u64>,
    /// The call that Claude writes right now.
    claude_call: Option<String>,
    claude_summarized: bool,
    /// What Claude Code tells in the block of a thought is none.
    narration: Narration,
    part: u64,
    pub active: HashMap<String, Tool>,
    pub finished: VecDeque<String>,
    pub tools: usize,
    pub failed: usize,
    pub elapsed: Option<u64>,
    /// Moves with every provider line of the turn, also the ones that change
    /// nothing shown (command output, reasoning at Detail::Low). Only its
    /// changes matter: a line may move it twice.
    pub events: u64,
}

/// Claude Code lines that belong to the turn (not account or limit traffic).
const CLAUDE_TURN: [&str; 6] = [
    "stream_event",
    "assistant",
    "user",
    "system",
    "tool_progress",
    "tool_use_summary",
];

fn name(text: &str) -> String {
    text.chars()
        .take(48)
        .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | ' '))
        .collect()
}
pub fn tool_name(s: &str) -> &'static str {
    if let Some(title) = crate::hands::tool_title(s) {
        return title;
    }
    match s {
        "Agent" | "Task" | "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" => "",
        "Bash" => "Bash",
        "PowerShell" => "PowerShell",
        "Read" => "Read",
        "Write" => "Write",
        "Edit" | "NotebookEdit" => "Edit",
        "Grep" => "Grep",
        "Glob" => "Glob",
        "WebSearch" => "search",
        "WebFetch" => "fetch",
        s if s.starts_with("mcp__") => "MCP",
        _ => "Araç",
    }
}
/// Only known argument combinations have a public rendering. Never echo an arbitrary argument.
pub fn safe_command(text: &str) -> String {
    if text.len() > 240 || text.chars().any(char::is_control) {
        return String::new();
    }
    let words = text.split_ascii_whitespace().collect::<Vec<_>>();
    match words.as_slice() {
        ["git", "status", ..]
            if words[2..]
                .iter()
                .all(|v| matches!(*v, "--short" | "-s" | "-b" | "--branch")) =>
        {
            words.join(" ")
        }
        ["git", "diff", ..]
            if words[2..]
                .iter()
                .all(|v| matches!(*v, "--stat" | "--check" | "--staged" | "--cached")) =>
        {
            words.join(" ")
        }
        ["cargo", "test" | "check" | "clippy" | "build" | "fmt", ..]
            if words[2..].iter().all(|v| {
                matches!(
                    *v,
                    "--locked"
                        | "--offline"
                        | "--release"
                        | "--all"
                        | "--all-targets"
                        | "--workspace"
                        | "--no-run"
                        | "--check"
                )
            }) =>
        {
            words.join(" ")
        }
        ["npm", "test"] | ["go", "test", "./..."] => words.join(" "),
        _ => String::new(),
    }
}
pub fn file_hint(raw: &str, cwd: &std::path::Path) -> String {
    let path = std::path::Path::new(raw);
    let rel = path.strip_prefix(cwd).unwrap_or(path);
    let Some(s) = rel.to_str() else {
        return String::new();
    };
    if s.len() > 128
        || s.starts_with('~')
        || s.contains([':', '?', '@', '#', '%', '&'])
        || s.contains("..")
        || rel.is_absolute()
        || !rel
            .components()
            .all(|x| matches!(x, std::path::Component::Normal(_)))
        || !matches!(
            rel.extension().and_then(|v| v.to_str()),
            Some(
                "rs" | "toml"
                    | "md"
                    | "tsx"
                    | "ts"
                    | "js"
                    | "py"
                    | "css"
                    | "html"
                    | "go"
                    | "java"
                    | "cpp"
                    | "c"
                    | "h"
                    | "swift"
                    | "yml"
                    | "yaml"
                    | "lock"
                    | "sh"
            )
        )
    {
        return String::new();
    }
    crate::agents::public(s)
}
fn command(text: &str) -> String {
    let hint = safe_command(text);
    if !hint.is_empty() {
        return format!("Komut · {hint}");
    }
    let word = text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    // Never show an arbitrary shell argument, token or environment assignment.
    if matches!(
        word,
        "cargo"
            | "rustc"
            | "rg"
            | "git"
            | "ls"
            | "cat"
            | "find"
            | "grep"
            | "sed"
            | "python3"
            | "node"
            | "npm"
            | "bash"
            | "sh"
            | "zsh"
            | "go"
            | "make"
            | "swift"
            | "docker"
    ) {
        format!("Komut · {word}")
    } else {
        "Komut".into()
    }
}
pub(crate) fn plan(entries: &[Value<'_>], field: &str) -> Vec<String> {
    let row = |e: &Value<'_>| plan_row(e["status"].text(), e[field].text());
    entries.iter().take(64).filter_map(row).collect()
}
pub(crate) fn plan_row(status: &str, text: &str) -> Option<String> {
    let title = clean(&text.chars().take(320).collect::<String>());
    if title.is_empty() {
        return None;
    }
    let prefix = match status {
        "completed" => "Tamamlandı · ",
        "in_progress" | "inProgress" => "Sürüyor · ",
        "pending" => "Bekliyor · ",
        _ => "",
    };
    Some(format!("{prefix}{title}"))
}

/// Whether the thinking of this Claude model reaches us only as a summary.
pub(crate) fn summarized_model(model: &str) -> bool {
    let Some((family, version)) = model
        .strip_prefix("claude-")
        .and_then(|s| s.split_once('-'))
    else {
        return false;
    };
    matches!(family, "sonnet" | "opus" | "haiku" | "fable" | "mythos")
        && version
            .split(['-', '.'])
            .next()
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| n >= 4)
}

/// Why Claude Code asks its server once more. Without a number there was no reply at all.
fn retries(v: &Value<'_>, now: i64) -> String {
    if let Some(at) = resets(v).filter(|at| *at > now && time::plausible(*at)) {
        return format!(
            "Claude kullanım sınırının yenilenmesini bekliyor: {}",
            until(at, now)
        );
    }
    match v["error_status"].number::<u16>() {
        None => "Claude bağlantısı koptu, yeniden deneniyor",
        Some(401 | 403) => "Claude oturumu doğrulanamadı, yeniden deneniyor",
        Some(429) => "Claude istek sınırına takıldı, yeniden deneniyor",
        Some(_) => "Claude sunucusu yanıt veremiyor, yeniden deneniyor",
    }
    .into()
}
/// When the usage limit is renewed that Claude Code waits for. It stands beside the name of
/// the limit, in the line itself or in a part of it.
fn resets(v: &Value<'_>) -> Option<i64> {
    let Value::Object(fields) = v else {
        return None;
    };
    let parts = fields.iter().map(|(_, part)| part);
    std::iter::once(v)
        .chain(parts)
        .find_map(|part| part["resets_at"].number())
}
/// The clock, with the date in front when it is not today.
fn until(at: i64, now: i64) -> String {
    let clock = time::clock(at);
    if time::day(at) == time::day(now) {
        return clock;
    }
    let (_, month, day) = time::civil(time::day(at));
    format!("{day:02}.{month:02} {clock}")
}

fn append(dst: &mut String, text: &str) -> usize {
    let mut dropped = 0;
    for c in text.chars() {
        if c == '\n' {
            if !dst.ends_with("\n\n") {
                dst.push(c)
            }
        } else if c.is_whitespace() {
            if !dst.ends_with([' ', '\n']) {
                dst.push(' ')
            }
        } else if !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
            dst.push(c);
        }
        if dst.len() > LIMIT {
            let cut = dst
                .char_indices()
                .find(|(i, _)| *i >= LIMIT / 2)
                .map_or(0, |(i, _)| i);
            dst.drain(..cut);
            dropped += cut;
        }
    }
    dropped
}

impl Progress {
    pub fn new(level: Detail) -> Self {
        Self {
            level,
            phase: "Bağlanıyor".into(),
            summary: String::new(),
            summary_cut: 0,
            section: String::new(),
            section_at: 0,
            part_at: 0,
            claude_message: String::new(),
            note: String::new(),
            thinking: false,
            claude_block: None,
            claude_call: None,
            claude_summarized: false,
            narration: Narration::default(),
            part: 0,
            active: HashMap::new(),
            finished: VecDeque::new(),
            tools: 0,
            agents: Default::default(),
            failed: 0,
            elapsed: None,
            events: 0,
        }
    }
    fn heard(&mut self) {
        self.events = self.events.wrapping_add(1)
    }
    pub fn thinking(&mut self) {
        self.heard();
        self.thinking = true;
        self.phase = "Düşünüyor".into();
    }
    pub fn summary_delta(&mut self, section: &str, s: &str) {
        self.part_delta(section, 0, s);
    }
    pub fn part_delta(&mut self, section: &str, part: u64, text: &str) {
        if self.level == Detail::Low || text.is_empty() {
            return;
        }
        let mut end = section.len().min(140);
        while !section.is_char_boundary(end) {
            end -= 1;
        }
        let section = &section[..end];
        if self.section != section || self.part != part || self.summary.is_empty() {
            if !self.summary.is_empty() {
                // Claude ends most of its thoughts with a blank line.
                let own = self.summary.len() - self.summary.trim_end_matches('\n').len();
                self.summary.push_str(&"\n\n"[own.min(2)..]);
            }
            if self.section != section || self.summary.is_empty() {
                self.section = section.to_owned();
                self.section_at = self.summary_cut + self.summary.len();
            }
            self.part_at = self.summary_cut + self.summary.len();
            self.part = part;
        }
        self.summary_cut += append(&mut self.summary, text);
    }
    /// Takes away what stands behind a position. Its front can be cut off already, and
    /// does not count twice when the text comes once more.
    fn back(&mut self, at: usize) {
        match at.checked_sub(self.summary_cut) {
            Some(n) => self.summary.truncate(n),
            None => {
                self.summary.clear();
                self.summary_cut = at
            }
        }
    }
    /// Whether the summary ends with these parts already.
    fn told<'t>(&self, parts: impl Iterator<Item = &'t str>) -> bool {
        let mut said = String::new();
        let mut cut = 0;
        for part in parts {
            if !said.is_empty() {
                said.push_str("\n\n")
            }
            cut += append(&mut said, part)
        }
        // Both keep only the end of a long one, but not the same length of it.
        let long = cut > 0 && self.summary.len() >= LIMIT / 2;
        self.summary.ends_with(said.trim_start()) || long && said.ends_with(&self.summary)
    }
    pub fn summary_text(&mut self, text: &str) {
        if self.level == Detail::Low || text.is_empty() {
            return;
        }
        self.summary.clear();
        self.summary_delta("summary", text);
    }
    /// A final snapshot replaces its own streamed text, keeping earlier items.
    pub(crate) fn part_done(&mut self, section: &str, part: u64, text: &str) {
        if self.level == Detail::Low || text.is_empty() {
            return;
        }
        if self.section == section && self.part == part {
            self.back(self.part_at);
        }
        self.part_delta(section, part, text);
    }
    fn replace_section(&mut self, section: &str) {
        if self.section == section {
            self.back(self.section_at);
            self.part_at = self.section_at;
            self.part = 0;
        }
    }
    pub(crate) fn commentary(&mut self, text: &str) {
        if self.level != Detail::Low {
            append(&mut self.note, text);
        }
        self.phase = "Ara açıklama".into();
    }
    pub fn note(&mut self, text: &str) {
        self.note.clear();
        if self.level != Detail::Low {
            let _ = append(&mut self.note, text);
        }
    }
    // The same block stream is used by Claude Code and the Messages API.
    // Only current Claude families publish summaries in thinking blocks.
    pub(crate) fn claude_event(&mut self, event: &Value<'_>) {
        self.heard();
        let index = event["index"].number::<u64>();
        match event["type"].text() {
            "message_start" => {
                self.claude_broke_off();
                self.claude_block = None;
                self.claude_message = name(event["message"]["id"].text());
                self.claude_summarized = summarized_model(event["message"]["model"].text());
            }
            "content_block_start" => {
                self.claude_broke_off();
                self.claude_block = None;
                let b = &event["content_block"];
                match b["type"].text() {
                    "tool_use" | "server_tool_use" => {
                        self.claude_call = Some(b["id"].text().into());
                        self.start(b["id"].text(), tool_name(b["name"].text()))
                    }
                    "thinking" if self.narration.here() => self.phase = "Yanıt yazılıyor".into(),
                    "thinking" => {
                        self.thinking();
                        if self.claude_summarized
                            && let Some(i) = index
                        {
                            self.claude_block = Some(i);
                            self.part_delta(&self.claude_message.clone(), i, b["thinking"].text());
                        }
                    }
                    "redacted_thinking" => self.thinking(),
                    "text" => self.phase = "Yanıt yazılıyor".into(),
                    _ => {}
                }
            }
            "content_block_delta"
                if index.is_some()
                    && self.claude_block == index
                    && event["delta"]["type"].text() == "thinking_delta" =>
            {
                self.part_delta(
                    &self.claude_message.clone(),
                    index.unwrap_or_default(),
                    event["delta"]["thinking"].text(),
                );
            }
            "content_block_stop" => {
                self.claude_block = None;
                self.claude_call = None
            }
            "message_stop" => {
                self.claude_block = None;
                self.claude_broke_off()
            }
            _ => {}
        }
    }
    /// The connection was lost while a call was being written. Nobody runs it, so it gets no
    /// result either.
    fn claude_broke_off(&mut self) {
        let Some(id) = self.claude_call.take() else {
            return;
        };
        if self.active.remove(&id).is_some() {
            self.tools = self.tools.saturating_sub(1);
            self.phase = "Yanıt bekleniyor".into()
        }
    }
    pub fn start(&mut self, id: &str, tool: &str) {
        self.heard();
        let tool = clean(&tool.chars().take(90).collect::<String>());
        if tool.is_empty() {
            return;
        }
        if id.is_empty() {
            return;
        }
        self.phase = format!("{tool} çalışıyor");
        if self.active.contains_key(id) {
            return;
        }
        self.tools += 1;
        if self.active.len() < 64 && id.len() <= 160 {
            self.active.insert(
                id.into(),
                Tool {
                    name: tool,
                    started: Instant::now(),
                    bytes: 0,
                },
            );
        }
    }
    pub fn describe(&mut self, id: &str, label: &str, hint: &str) {
        if !hint.is_empty()
            && let Some(tool) = self.active.get_mut(id)
        {
            tool.name = format!("{label} · {hint}")
        }
    }
    pub fn output(&mut self, id: &str, n: usize) {
        if let Some(t) = self.active.get_mut(id) {
            t.bytes = t.bytes.saturating_add(n)
        }
    }
    pub fn done(&mut self, id: &str, failed: bool, exit: Option<i64>, duration: Option<u64>) {
        self.heard();
        let Some(t) = self.active.remove(id) else {
            return;
        };
        if failed {
            self.failed += 1
        }
        let ms = duration.unwrap_or_else(|| t.started.elapsed().as_millis() as u64);
        let mut line = format!("{} {}  ·  {ms} ms", if failed { "×" } else { "✓" }, t.name);
        if self.level >= Detail::High {
            if let Some(code) = exit {
                line.push_str(&format!("  ·  çıkış {code}"))
            }
            if t.bytes > 0 {
                line.push_str(&format!("  ·  {} B", t.bytes))
            }
        }
        if self.finished.len() >= HISTORY {
            self.finished.pop_front();
        }
        self.finished.push_back(line);
        self.phase = if self.active.is_empty() {
            "Yanıt bekleniyor".into()
        } else {
            format!("{} araç çalışıyor", self.active.len())
        };
    }
    pub fn codex(&mut self, method: &str, p: &Value<'_>) {
        self.heard();
        let item = &p["item"];
        let id = item["id"].text();
        let kind = item["type"].text();
        match method {
            "item/started" => {
                let tool = match kind {
                    "reasoning" => {
                        self.thinking();
                        return;
                    }
                    "agentMessage" => {
                        self.phase = "Yanıt yazılıyor".into();
                        return;
                    }
                    "plan" => {
                        self.phase = "Plan hazırlanıyor".into();
                        return;
                    }
                    "commandExecution" => {
                        if self.level >= Detail::High {
                            let script = script(item["command"].text());
                            command(crate::chores::does(&script))
                        } else {
                            "Komut".into()
                        }
                    }
                    "fileChange" => {
                        format!("Dosya düzenleme · {} dosya", item["changes"].items().len())
                    }
                    "webSearch" => "Web araması".into(),
                    "imageView" => "Görsel inceleme".into(),
                    "imageGeneration" => "Görsel oluşturma".into(),
                    "contextCompaction" => "Bağlam sıkıştırma".into(),
                    "mcpToolCall" | "dynamicToolCall" | "collabAgentToolCall" => {
                        format!("Araç · {}", name(item["tool"].text()))
                    }
                    "hook" => "Hook".into(),
                    // It may take hours, and a running tool explains the silence.
                    "sleep" => {
                        self.start(id, "Bekleme");
                        self.phase = "Bekliyor".into();
                        return;
                    }
                    _ => return,
                };
                self.start(id, &tool)
            }
            "item/reasoning/summaryTextDelta" => {
                self.thinking();
                self.part_delta(
                    &name(p["itemId"].text()),
                    p["summaryIndex"].number().unwrap_or(0),
                    p["delta"].text(),
                );
            }
            "item/plan/delta" if self.level != Detail::Low => {
                append(&mut self.note, p["delta"].text());
            }
            "turn/plan/updated" => {
                if let Some(step) = p["plan"]
                    .items()
                    .iter()
                    .find(|s| s["status"].text() == "inProgress")
                {
                    self.note(step["step"].text())
                }
            }
            "item/commandExecution/outputDelta" | "item/fileChange/outputDelta" => {
                self.output(p["itemId"].text(), p["delta"].text().len())
            }
            "item/completed" if kind == "reasoning" => {
                if self.level != Detail::Low
                    && item["summary"].items().iter().any(|s| !s.text().is_empty())
                {
                    self.thinking = true;
                    self.replace_section(&name(id));
                    for (i, section) in item["summary"].items().iter().enumerate() {
                        self.part_delta(&name(id), i as u64, section.text());
                    }
                }
            }
            "item/completed" if kind == "plan" => self.note(item["text"].text()),
            // Without a network Codex tries again until there is one.
            "error" if p["willRetry"].yes() => self.phase = RECONNECTS.into(),
            "item/completed" => {
                let exit = item["exitCode"].number::<i64>();
                let failed = exit.is_some_and(|n| n != 0)
                    || matches!(
                        item["status"].text(),
                        "failed" | "declined" | "cancelled" | "canceled"
                    )
                    || item["error"].exists();
                self.done(id, failed, exit, item["durationMs"].number())
            }
            _ => {}
        }
    }
    /// The thoughts of a line of Claude Code with a whole block.
    fn claude_thoughts(&mut self, v: &Value<'_>) {
        let message = &v["message"];
        let told = self.narration.whole(v);
        let mut key = name(message["id"].text());
        if key.is_empty() {
            key.clone_from(&self.claude_message);
        }
        if self.narration.hidden(v) {
            if self.section == key && !key.is_empty() {
                self.replace_section(&key);
            }
            self.claude_block = None;
            return;
        }
        if self.level == Detail::Low || !summarized_model(message["model"].text()) {
            return;
        }
        if !told.is_empty() {
            self.claude_told(&key)
        }
        let parts = message["content"].items().iter().enumerate();
        let parts = parts.filter(|(i, _)| told.iter().all(|(n, _)| n != i));
        let visible: Vec<_> = parts
            .filter(|(_, p)| p["type"].text() == "thinking" && !p["thinking"].text().is_empty())
            .collect();
        let texts = visible.iter().map(|(_, p)| p["thinking"].text());
        // Each block comes in a copy of its own, so one that was streamed
        // must not take the place of the blocks before it.
        if visible.is_empty() || self.told(texts) {
            return;
        }
        self.thinking = true;
        self.replace_section(&key);
        for (i, part) in visible {
            self.part_delta(&key, i as u64, part["thinking"].text());
        }
    }
    /// What stands in this block is said to the user. As the first one of its message it
    /// looked like a thought until now.
    fn claude_told(&mut self, message: &str) {
        self.phase = "Yanıt yazılıyor".into();
        let shown = self.claude_block.take() == Some(self.part) && self.section == message;
        if shown && self.claude_message == message && !message.is_empty() {
            self.back(self.part_at)
        }
    }
    pub fn claude(&mut self, v: &Value<'_>) {
        if CLAUDE_TURN.contains(&v["type"].text()) {
            self.heard()
        }
        let root = !v["parent_tool_use_id"].exists();
        match v["type"].text() {
            "stream_event" if root => {
                self.narration.stream(v);
                if self.narration.hidden(v) {
                    self.claude_block = None;
                    if v["event"]["content_block"]["type"].text() == "thinking" {
                        self.thinking();
                        return;
                    }
                }
                self.claude_event(&v["event"])
            }
            "assistant" | "user" => {
                if root && v["type"].text() == "assistant" {
                    self.claude_thoughts(v)
                }
                for part in v["message"]["content"].items() {
                    match part["type"].text() {
                        "tool_use" | "server_tool_use" => {
                            self.start(part["id"].text(), tool_name(part["name"].text()))
                        }
                        "tool_result" | "web_search_tool_result" => self.done(
                            part["tool_use_id"].text(),
                            part["is_error"].yes(),
                            None,
                            None,
                        ),
                        _ => {}
                    }
                }
            }
            "tool_progress" => {
                self.start(v["tool_use_id"].text(), tool_name(v["tool_name"].text()))
            }
            "system" if root && v["subtype"].text() == "api_retry" => {
                self.phase = retries(v, time::now())
            }
            "tool_use_summary" if root && !v["summary"].text().is_empty() => {
                self.note(v["summary"].text());
                self.phase = "Araç özeti".into()
            }
            _ => {}
        }
    }
    pub fn counts(&self) -> String {
        let mut text = format!("{} araç", self.tools);
        if self.failed > 0 {
            text.push_str(&format!(" · {} hata", self.failed))
        }
        text
    }
}

#[cfg(test)]
mod public_updates {
    use super::*;
    #[test]
    fn every_level_has_a_name_and_shows_more_than_the_one_before() {
        use Detail::{Full, High, Low, Medium};
        let all = [Low, Medium, High, Full];
        assert!(all.is_sorted());
        for level in all {
            assert_eq!(Detail::parse(level.name()), Ok(level))
        }
        assert!(Detail::parse("tam").is_err());
    }
    #[test]
    fn public_delta_snapshot_and_tool_summary_never_capture_raw_thinking() {
        let mut p = Progress::new(Detail::Medium);
        let data =
            crate::json::parse(br#"{"delta":"visible","itemId":"a","summaryIndex":0}"#).unwrap();
        p.codex("item/reasoning/summaryTextDelta", &data);
        assert_eq!(p.summary, "visible");
        p.codex(
            "item/reasoning/textDelta",
            &crate::json::parse(br#"{"delta":"private"}"#).unwrap(),
        );
        p.summary_text("visible");
        assert_eq!(p.summary, "visible");
        p.claude(
            &crate::json::parse(br#"{"type":"tool_use_summary","summary":"checked"}"#).unwrap(),
        );
        p.claude(&crate::json::parse(br#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"redacted_thinking","data":"private"}}}"#).unwrap());
        assert_eq!(p.summary, "visible");
        assert_eq!(p.note, "checked");
        // What is cut off the front is counted, so the end keeps its position.
        let mut written = p.summary.len() + 2;
        for _ in 0..500 {
            p.summary_delta("x", "İşlem · Türkçe");
            written += "İşlem · Türkçe".len();
        }
        assert!(p.summary.len() <= LIMIT + 4);
        assert_eq!(p.summary_cut + p.summary.len(), written);
    }
}

#[cfg(test)]
mod summaries {
    use super::*;
    use crate::json::parse;

    #[test]
    fn codex_preserves_sections_across_plan_and_completion() {
        let mut p = Progress::new(Detail::Medium);
        for (method, json) in [
            (
                "item/reasoning/summaryTextDelta",
                r#"{"itemId":"r","summaryIndex":0,"delta":"Dosyalar"}"#,
            ),
            (
                "item/reasoning/summaryTextDelta",
                r#"{"itemId":"r","summaryIndex":1,"delta":"Testler"}"#,
            ),
            ("item/reasoning/textDelta", r#"{"delta":"PRIVATE"}"#),
            (
                "item/completed",
                r#"{"item":{"id":"r","type":"reasoning","content":["PRIVATE"],"summary":["Dosyalar","Testler"]}}"#,
            ),
            (
                "turn/plan/updated",
                r#"{"plan":[{"step":"Derle","status":"inProgress"}]}"#,
            ),
        ] {
            p.codex(method, &parse(json.as_bytes()).unwrap());
        }
        assert_eq!(p.summary, "Dosyalar\n\nTestler");
    }

    #[test]
    fn a_command_of_codex_is_not_named_by_the_shell_that_runs_it() {
        for (command, name) in [
            ("/bin/zsh -lc 'cargo test'", "Komut · cargo test"),
            // The value stays here, and so does what the command is told.
            (
                "/bin/zsh -lc 'export TOKEN=PRIVATE; npm run PRIVATE'",
                "Komut · npm",
            ),
            ("/bin/zsh -lc 'TOKEN=PRIVATE make'", "Komut"),
            ("/bin/zsh", "Komut · zsh"),
        ] {
            let item = format!(
                r#"{{"item":{{"id":"c","type":"commandExecution","command":{}}}}}"#,
                crate::json::quote(command)
            );
            let mut p = Progress::new(Detail::High);
            p.codex("item/started", &parse(item.as_bytes()).unwrap());
            assert_eq!(p.active["c"].name, name, "{command}");
        }
    }

    #[test]
    fn snapshots_replace_only_their_own_streamed_text() {
        let mut p = Progress::new(Detail::Medium);
        p.part_delta("first", 0, "Dosyalar");
        p.part_delta("second", 0, "Test");
        p.part_done("second", 0, "Testler");
        p.part_done("second", 0, "Testler");
        p.part_delta("second", 1, "Son");
        p.part_done("second", 1, "Sonuç");
        assert_eq!(p.summary, "Dosyalar\n\nTestler\n\nSonuç");
        p.codex(
            "item/completed",
            &parse(br#"{"item":{"id":"second","type":"reasoning","summary":["End"]}}"#).unwrap(),
        );
        assert_eq!(p.summary, "Dosyalar\n\nEnd");
        p.part_delta("third", 0, &"İ".repeat(6000));
        p.part_done("third", 0, "Test");
        assert_eq!(p.summary, "Test");
    }
    #[test]
    fn a_final_copy_leaves_the_end_of_a_long_thought_where_it_was() {
        let long = "uzun bir düşünce ".repeat(700);
        let end = |p: &Progress| p.summary_cut + p.summary.len();
        let mut p = Progress::new(Detail::Medium);
        p.part_delta("first", 0, "Dosyalar");
        p.part_delta("second", 0, &long);
        let before = (end(&p), p.summary.clone());
        p.part_done("second", 0, &long);
        assert_eq!(end(&p), before.0);
        assert!(before.1.ends_with(&p.summary) || p.summary.ends_with(&before.1));
        p.codex(
            "item/completed",
            &parse(
                format!(r#"{{"item":{{"id":"second","type":"reasoning","summary":["{long}"]}}}}"#)
                    .as_bytes(),
            )
            .unwrap(),
        );
        assert_eq!(end(&p), before.0);
    }
    #[test]
    fn a_later_thought_of_a_message_does_not_take_the_place_of_the_first() {
        let mut p = Progress::new(Detail::Medium);
        let think = |i: u8, text: &str| {
            [
                format!(
                    r#"{{"type":"stream_event","event":{{"type":"content_block_start","index":{i},"content_block":{{"type":"thinking"}}}}}}"#
                ),
                format!(
                    r#"{{"type":"stream_event","event":{{"type":"content_block_delta","index":{i},"delta":{{"type":"thinking_delta","thinking":"{text}"}}}}}}"#
                ),
                // The copy holds one block, whatever its number was.
                format!(
                    r#"{{"type":"assistant","message":{{"id":"m","model":"claude-opus-5-6","content":[{{"type":"thinking","thinking":"{text}"}}]}}}}"#
                ),
            ]
        };
        let start = r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m","model":"claude-opus-5-6"}}}"#;
        p.claude(&parse(start.as_bytes()).unwrap());
        for line in [think(0, "Önce  oku."), think(2, "Sonra yaz.")].concat() {
            p.claude(&parse(line.as_bytes()).unwrap())
        }
        assert_eq!(p.summary, "Önce oku.\n\nSonra yaz.");
    }
    #[test]
    fn claude_scopes_summary_to_model_block_and_parent() {
        let mut p = Progress::new(Detail::Medium);
        let mut lines = [
          r#"{"type":"stream_event","event":{"type":"message_start","message":{"model":"claude-sonnet-4-6"}}}"#,
          r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}}"#,
          r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"İlk "}}}"#,
          r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"thinking_delta","thinking":"PRIVATE"}}}"#,
          r#"{"type":"stream_event","parent_tool_use_id":"x","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"PRIVATE"}}}"#,
          r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"özet"}}}"#,
          r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"PRIVATE"}}}"#,
          r#"{"type":"stream_event","event":{"type":"content_block_stop","index":0}}"#,
          r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"PRIVATE"}}}"#,
          r#"{"type":"assistant","message":{"model":"claude-sonnet-4-6","content":[{"type":"thinking","thinking":"İlk özet","signature":"PRIVATE"}]}}"#,
          r#"{"type":"assistant","message":{"model":"claude-3-7-sonnet","content":[{"type":"thinking","thinking":"PRIVATE"}]}}"#,
          r#"{"type":"assistant","message":{"model":"claude-opus-4-7","content":[{"type":"redacted_thinking","data":"PRIVATE"}]}}"#,
        ].into_iter();
        for s in lines.by_ref().take(6) {
            p.claude(&parse(s.as_bytes()).unwrap())
        }
        assert_eq!(p.summary, "İlk özet");
        for s in lines {
            p.claude(&parse(s.as_bytes()).unwrap())
        }
        assert_eq!(p.summary, "İlk özet");
    }
}

#[cfg(test)]
mod events;
