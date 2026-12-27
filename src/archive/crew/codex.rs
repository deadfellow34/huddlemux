//! A rollout file shares its folder with unrelated conversations. Only the
//! first record can establish a child link. Forks can copy whole parent logs.
use super::*;
use crate::{
    archive::{follow, story},
    model::safe_id,
};
use std::collections::{HashSet, VecDeque};

pub(in crate::archive) struct Rollouts {
    root: String,
    folder: PathBuf,
    sessions: Option<PathBuf>,
    listed: HashMap<PathBuf, SystemTime>,
    seen: HashSet<PathBuf>,
    queue: VecDeque<PathBuf>,
    /// Historical activity dates already checked by the ledger.
    checked: usize,
    /// A hard cap is distinct from an unfinished scan that can be resumed.
    pub(in crate::archive) truncated: bool,
    /// A grandchild can be found before its parent. Keep just the path until
    /// the parent joins this tree, then check the header again.
    waiting: HashMap<String, Vec<PathBuf>>,
}

impl Rollouts {
    pub(in crate::archive) fn new(log: &Path, chat: &Chat, head: &[u8]) -> Option<Self> {
        let header = json::parse(head)?;
        let p = &header["payload"];
        let id = p["id"].text();
        if header["type"].text() != "session_meta"
            || !safe_id(id)
            || chat.id.as_deref().is_some_and(|expected| id != expected)
            || crate::parse::codex_parent(p, id).is_some()
        {
            return None;
        }
        let folder = log.parent()?.to_owned();
        let sessions = folder
            .ancestors()
            .nth(3)
            .filter(|path| path.ends_with("sessions"))
            .map(Path::to_owned);
        Some(Self {
            root: id.to_owned(),
            folder,
            sessions,
            listed: HashMap::new(),
            seen: HashSet::from([log.to_owned()]),
            queue: VecDeque::new(),
            checked: 0,
            truncated: false,
            waiting: HashMap::new(),
        })
    }

    pub(super) fn pending(&self) -> bool {
        !self.queue.is_empty()
    }

    /// A resumed chat stays under its original date. Children started today
    /// get today's date. Include yesterday for a turn that spans midnight.
    fn folders(&self) -> Vec<PathBuf> {
        let mut folders = vec![self.folder.clone()];
        if let Some(sessions) = &self.sessions {
            let today = time::day(time::now());
            for date in [today - 1, today] {
                let (y, m, d) = time::civil(date);
                let folder = sessions.join(format!("{y:04}/{m:02}/{d:02}"));
                if folder != self.folder {
                    folders.push(folder)
                }
            }
        }
        folders
    }

    fn enter(&mut self, folder: PathBuf) {
        let Some(stamp) = changed(&folder) else {
            return;
        };
        if self.listed.get(&folder) == Some(&stamp) {
            return;
        }
        if self.seen.len() >= KNOWN {
            self.truncated = true;
            return;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            return;
        };
        if time::now() - time::seconds(stamp) > SETTLED {
            self.listed.insert(folder, stamp);
        }
        let mut new = Vec::new();
        for (index, entry) in entries.take(KNOWN + 1).enumerate() {
            if index == KNOWN {
                self.truncated = true;
                break;
            }
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "jsonl")
                && !self.seen.contains(&path)
                && entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                new.push(path);
            }
        }
        // Rollout names start with their creation time. Check recent ones first.
        new.sort_unstable();
        self.truncated |= new.len() > KNOWN - self.seen.len();
        for path in new.into_iter().rev().take(KNOWN - self.seen.len()) {
            self.seen.insert(path.clone());
            self.queue.push_back(path);
        }
    }

    pub(super) fn list(&mut self, members: &mut Vec<Member>, places: &mut HashMap<String, usize>) {
        for folder in self.folders() {
            self.enter(folder);
        }
        self.scan(LIVE, WINDOW, None, |this, path, meta, row| {
            this.join(path, meta, row, members, places);
        });
    }

    /// Inspect each active day and the following calendar day. A spawned
    /// child's first record can fall after midnight, even on a silent parent.
    /// Avoid visiting every idle day between resumed turns.
    pub(in crate::archive) fn accounting(
        &mut self,
        days: &[i64],
        over: Instant,
        paths: &mut HashMap<String, PathBuf>,
    ) -> bool {
        for folder in self.folders() {
            self.enter(folder);
        }
        if let Some(sessions) = self.sessions.clone() {
            let mut last = None;
            // Revisit the latest date as it can still acquire children.
            if self.checked > days.len() {
                self.checked = 0;
            }
            for (i, &date) in days.iter().enumerate().skip(self.checked.saturating_sub(1)) {
                if Instant::now() >= over {
                    return false;
                }
                self.checked = i + 1;
                for day in [date, date + 1] {
                    if last.replace(day) == Some(day) {
                        continue;
                    }
                    let (y, m, d) = time::civil(day);
                    self.enter(sessions.join(format!("{y:04}/{m:02}/{d:02}")));
                }
            }
        }
        self.scan(KNOWN, PORTION, Some(over), |this, path, _, row| {
            let p = &row["payload"];
            let id = p["id"].text();
            let Some(parent) = crate::parse::codex_parent(p, id) else {
                return;
            };
            let Some(path) = this.link(path, row, parent, paths) else {
                return;
            };
            paths.insert(id.into(), path);
        })
    }

    /// Only an unfinished header is pending when this returns true. It will
    /// be checked on a later poll without spinning on an unrelated empty file.
    fn scan(
        &mut self,
        limit: usize,
        mut left: u64,
        over: Option<Instant>,
        mut visit: impl FnMut(&mut Self, PathBuf, fs::Metadata, &Value<'_>),
    ) -> bool {
        let mut incomplete = Vec::new();
        for _ in 0..limit {
            if over.is_some_and(|end| Instant::now() >= end) {
                break;
            }
            let Some(path) = self.queue.pop_front() else {
                break;
            };
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let Ok(line) = File::open(&path).and_then(|mut f| story::first(&mut f)) else {
                continue;
            };
            let len = line.len() as u64;
            if len < WINDOW && !line.ends_with(b"\n") {
                incomplete.push(path);
            } else if let Some(row) = json::parse(&line) {
                visit(self, path, meta, &row);
            }
            left = left.saturating_sub(len);
            if left == 0 {
                break;
            }
        }
        let caught_up = self.queue.is_empty();
        self.queue.extend(incomplete);
        caught_up
    }

    /// Accept a child only once its parent is reachable. A cycle without a
    /// root never joins. Wake pending descendants only once per accepted ID.
    fn link<T>(
        &mut self,
        path: PathBuf,
        row: &Value<'_>,
        parent: &str,
        places: &HashMap<String, T>,
    ) -> Option<PathBuf> {
        let id = row["payload"]["id"].text();
        if row["type"].text() != "session_meta"
            || !safe_id(id)
            || !safe_id(parent)
            || id == self.root
            || id == parent
            || places.contains_key(id)
        {
            return None;
        }
        if parent != self.root && !places.contains_key(parent) {
            self.waiting.entry(parent.into()).or_default().push(path);
            return None;
        }
        if let Some(children) = self.waiting.remove(id) {
            self.queue.extend(children);
        }
        Some(path)
    }

    fn join(
        &mut self,
        path: PathBuf,
        meta: fs::Metadata,
        row: &Value<'_>,
        members: &mut Vec<Member>,
        places: &mut HashMap<String, usize>,
    ) {
        let p = &row["payload"];
        let spawn = &p["source"]["subagent"]["thread_spawn"];
        let (id, parent) = (p["id"].text(), spawn["parent_thread_id"].text());
        let Some(path) = self.link(path, row, parent, places) else {
            return;
        };
        let mut member = Member::new(path, 0, members.len() as u64 + 1);
        member.agent.named(id);
        member.agent.settings(p);
        for v in [p, spawn] {
            replace(&mut member.agent.title, v["agent_path"].text());
            replace(&mut member.agent.title, v["agent_nickname"].text());
            replace(&mut member.agent.role, v["agent_role"].text());
        }
        member.agent.depth = spawn["depth"].number();
        member.parent = parent.into();
        member.codex = Some(Run {
            from: p["subagent_history_start_ordinal"].number().unwrap_or(0),
            ..Run::default()
        });
        member.named = true;
        member.fresh = true;
        member.measure(Some(meta));
        places.insert(id.into(), members.len());
        members.push(member);
    }
}

#[derive(Default)]
pub(super) struct Run {
    from: u64,
    turn: String,
    turns: HashSet<u64>,
    records: bool,
    tools: HashSet<u64>,
}

impl Member {
    pub(super) fn codex_row(&mut self, row: &Value<'_>) {
        let run = self.codex.as_mut().unwrap();
        let kind = row["type"].text();
        let p = &row["payload"];
        let owner = p["thread_id"].text();
        let record = kind == "token_usage_record";
        if kind == "session_meta" || !owner.is_empty() && owner != self.agent.id() {
            return;
        }
        // Copied history can contain model settings, completions and usage.
        // Unnumbered usage records can establish their own thread identity.
        if run.from > 0
            && row["ordinal"]
                .number::<u64>()
                .map_or(!(record && owner == self.agent.id()), |n| n < run.from)
        {
            return;
        }
        let turn = p["turn_id"].text();
        let late = !turn.is_empty() && !run.turn.is_empty() && turn != run.turn;
        match follow::codex(row) {
            Some(Sign::Begins) => {
                run.turn = turn.chars().take(128).collect();
                if !turn.is_empty() && run.turns.len() < CALLS {
                    run.turns.insert(crate::cache::hash(turn));
                }
                self.state = State::Runs;
                self.failed = false;
            }
            _ if late && !(record && run.turns.contains(&crate::cache::hash(turn))) => return,
            Some(Sign::Ends(state)) => self.state = state,
            _ => {}
        }
        let at = chat::logged(row);
        self.begun = self.begun.or(at);
        self.last = at.or(self.last);
        self.fresh = true;
        match kind {
            "turn_context" => self.agent.settings(p),
            "token_usage_record" => {
                let Some(tokens) = Tokens::read(&p["usage"], Provider::Codex) else {
                    return;
                };
                if !run.records {
                    self.agent.tokens = None;
                    self.agent.breakdown = None;
                    run.records = true;
                }
                if !late {
                    self.agent.settings(p);
                }
                let id = p["response_id"].text();
                self.add_usage(
                    (!id.is_empty() && id.len() <= 512).then_some(id),
                    tokens,
                    p["usage"]["cached_input_tokens"].exists(),
                );
            }
            "event_msg" if !run.records && p["type"].text() == "token_count" => {
                let usage = &p["info"]["total_token_usage"];
                if let Some(total) = Tokens::read(usage, Provider::Codex)
                    && Some(total.total) >= self.agent.tokens
                {
                    self.agent.tokens = Some(total.total);
                    self.agent.breakdown = (usage["cached_input_tokens"].exists()
                        && total.read <= total.input
                        && total.input.checked_add(total.output) == Some(total.total))
                    .then_some(total);
                }
            }
            "event_msg" if p["type"].text() == "error" => {
                self.failed = true;
                self.state = State::Done;
            }
            "event_msg" | "response_item" => {
                if let Some((id, kind)) = tool(kind, p)
                    && run.tools.len() < CALLS
                    && run.tools.insert(crate::cache::hash(id))
                {
                    let tool = Tool {
                        kind: kind.into(),
                        ..Default::default()
                    };
                    self.agent.tools = Some(run.tools.len() as u64);
                    self.agent.note(tool.label());
                }
            }
            _ => {}
        }
    }
}

/// Only generic tool labels go into the roster. Commands, arguments, prompts
/// and replies stay in the child log for the separate detail view.
fn tool<'a>(kind: &str, p: &'a Value<'_>) -> Option<(&'a str, &'static str)> {
    let item = if p["type"].text() == "item_completed" {
        &p["item"]
    } else {
        p
    };
    let id = [item["call_id"].text(), item["id"].text()]
        .into_iter()
        .find(|id| !id.is_empty() && id.len() <= 512)?;
    let name = match kind {
        "response_item" => match item["type"].text() {
            "local_shell_call" => "commandExecution",
            "function_call" | "custom_tool_call" => match item["name"].text() {
                "exec_command" | "shell_command" | "shell" | "unified_exec" => "commandExecution",
                "apply_patch" => "fileChange",
                "view_image" => "imageView",
                "write_stdin" => return None,
                _ => "dynamicToolCall",
            },
            "web_search_call" => "webSearch",
            "image_generation_call" => "imageGeneration",
            _ => return None,
        },
        _ if item["source"].text() == "unified_exec_interaction" => return None,
        _ => story::tool_kind(item)?.0,
    };
    Some((id, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaching_the_discovery_limit_is_not_an_unfinished_read() {
        let chat = Chat::new(Provider::Codex, None).unwrap();
        let path = std::env::temp_dir().join("rollout-root.jsonl");
        let header = br#"{"type":"session_meta","payload":{"id":"root"}}"#;
        let mut rollouts = Rollouts::new(&path, &chat, header).unwrap();
        // Simulate a full path budget without creating thousands of files.
        rollouts
            .seen
            .extend((1..KNOWN).map(|n| PathBuf::from(n.to_string())));
        let mut paths = HashMap::new();
        assert!(rollouts.accounting(&[], Instant::now() + Duration::from_secs(1), &mut paths));
        assert!(rollouts.truncated && !rollouts.pending());
    }
}
