use crate::{
    json::{self, Value},
    model::{Call, Log, Provider, Tokens, safe_id, title},
    naming,
    quota::Quota,
    time,
};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

const MAX_LINE: u64 = 16 * 1024 * 1024;
/// Letters of a first message that are kept until it is clear that the chat has no name.
const FIRST: usize = 8000;
/// Of the positions of a chat of Claude: the row with which somebody took it over from the
/// program that had begun it. For Codex the same place names its quota.
const TAKEN: usize = 3;

/// Skip oversized records without ever collecting their entire contents.
pub fn lines(path: &Path, visit: impl FnMut(u64, &[u8])) -> io::Result<usize> {
    lines_from(File::open(path)?, visit)
}
pub fn lines_from(reader: impl Read, mut visit: impl FnMut(u64, &[u8])) -> io::Result<usize> {
    let mut file = BufReader::with_capacity(128 * 1024, reader);
    let mut line = Vec::new();
    let mut skipped = 0;
    let mut offset = 0;
    loop {
        line.clear();
        let n = file
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        if n as u64 > MAX_LINE {
            if !line.ends_with(b"\n") {
                offset += file.skip_until(b'\n')? as u64;
            }
            skipped += 1;
        } else if !line.iter().all(u8::is_ascii_whitespace) {
            visit(offset + 1, &line);
        }
        offset += n as u64;
    }
    Ok(skipped)
}

// Large tool outputs, attachments and request bodies dwarf the accounting records.
// Only use this fast path for known, compact JSONL prefixes.
fn skip(line: &[u8], provider: Provider, has_title: bool) -> bool {
    if line.len() < 384 {
        return false;
    }
    let prefix = String::from_utf8_lossy(&line[..384]);
    match provider {
        Provider::Acp(_) => false,
        Provider::Codex => {
            if !prefix.starts_with(r#"{"timestamp":"#) {
                return false;
            }
            let Some((_, kind)) = prefix.split_once(r#""type":""#) else {
                return false;
            };
            if kind.starts_with("response_item\"") {
                return has_title || !kind.contains(r#""role":"user""#);
            }
            if let Some((_, event)) = kind
                .strip_prefix("event_msg\"")
                .and_then(|x| x.split_once(r#""type":""#))
            {
                return !(event.starts_with("token_count\"")
                    || !has_title
                        && (event.starts_with("user_message\"")
                            || event.starts_with("item_completed\"")
                                && event.contains("\"UserMessage\"")));
            }
            kind.starts_with("world_state\"")
                || kind.starts_with("compacted\"")
                || kind.starts_with("inter_agent_communication_metadata\"")
        }
        Provider::Claude => {
            if prefix.starts_with(r#"{"type":"#) {
                return [
                    "api-request",
                    "api-request-blob",
                    "api-request-route",
                    "api-request-shape",
                    "attachment",
                    "file-history-snapshot",
                    "file-history-delta",
                    "data-flow-records",
                    "progress",
                ]
                .iter()
                .any(|t| {
                    prefix.as_bytes().get(9..).is_some_and(|s| {
                        s.starts_with(t.as_bytes()) && s.get(t.len()) == Some(&b'"')
                    })
                });
            }
            if !prefix.starts_with(r#"{"parentUuid":"#) {
                return false;
            }
            prefix.contains(r#""type":"attachment""#)
                || prefix.contains(r#""type":"progress""#)
                || (prefix.contains(r#""role":"user""#)
                    && (has_title || prefix.contains(r#""type":"tool_result""#)))
        }
    }
}

fn content<'a>(v: &'a Value<'_>) -> &'a str {
    if !v.text().is_empty() {
        return v.text();
    }
    v.items()
        .iter()
        .filter(|i| matches!(i["type"].text(), "text" | "input_text"))
        .map(|i| i["text"].text().trim())
        .find(|s| !s.is_empty() && !s.starts_with('<') && !s.starts_with("# AGENTS.md"))
        .unwrap_or("")
}
fn update_model(log: &mut Log, model: &str) {
    if !model.is_empty() && model != "<synthetic>" && model != log.model {
        log.model = title(model);
    }
}

fn key(id: &str) -> Option<u64> {
    (!id.is_empty() && id.len() <= 512).then(|| crate::cache::hash(id))
}

#[derive(Default)]
struct Codex {
    previous: Tokens,
    legacy: Vec<Call>,
    fallback_title: String,
    meta: bool,
    own_from: u64,
    /// When a chat began with the history of another one and no number tells where its own
    /// rows start. The copies are written all at once.
    forked: Option<i64>,
    /// The next cumulative counter is the first one of its own.
    afresh: bool,
    /// The log has a record of its own for each response. Then no counter is needed.
    modern: bool,
}
/// Seconds in which the rows of another chat are copied into a new one.
const COPIED: i64 = 2;

/// The first session header establishes the same accounting owner in the
/// full usage index and the incrementally read chat ledger.
pub(crate) fn codex_parent<'a>(p: &'a Value<'_>, id: &str) -> Option<&'a str> {
    let source = &p["source"];
    if p["thread_source"].text() != "subagent"
        && !source["subagent"].exists()
        && source.text() != "subagent"
    {
        return None;
    }
    let root = p["session_id"].text();
    Some(if !root.is_empty() && root != id {
        root
    } else {
        source["subagent"]["thread_spawn"]["parent_thread_id"].text()
    })
}

impl Codex {
    /// A fork can start with its parent's history. Its cumulative counter
    /// starts afresh, so copied snapshots must not seed the child's delta.
    fn inherited(&self, log: &Log, row: &Value<'_>) -> bool {
        if self.own_from == 0 {
            return false;
        }
        if let Some(n) = row["ordinal"].number::<u64>() {
            return n < self.own_from;
        }
        // Modern usage records can establish ownership without a sequence number.
        row["type"].text() != "token_usage_record"
            || log.id.is_empty()
            || row["payload"]["thread_id"].text() != log.id
    }

    fn event(&mut self, log: &mut Log, row: &Value<'_>, at: i64, pos: u64) {
        let p = &row["payload"];
        let kind = p["type"].text();
        match row["type"].text() {
            "session_meta" if !self.meta => {
                // Forks can contain additional session_meta records from their ancestors.
                self.meta = true;
                log.id = p["id"].text().to_owned();
                if log.id.is_empty() {
                    log.id = p["session_id"].text().to_owned();
                }
                log.cwd = p["cwd"].text().into();
                // `codex exec` is how a script or another assistant puts Codex to work.
                log.program = p["originator"].text() == "codex_exec";
                if let Some(parent) = codex_parent(p, &log.id) {
                    self.own_from = p["subagent_history_start_ordinal"].number().unwrap_or(0);
                    log.parent = Some(parent.to_owned());
                }
                if self.own_from == 0 && !p["forked_from_id"].text().is_empty() {
                    self.forked = Some(at)
                }
                update_model(log, p["model"].text());
            }
            "turn_context" => {
                if log.cwd.as_os_str().is_empty() {
                    log.cwd = p["cwd"].text().into();
                }
                update_model(log, p["model"].text());
            }
            "token_usage_record" => {
                self.modern = true;
                let owner = p["thread_id"].text();
                if !owner.is_empty() && owner != log.id {
                    return;
                }
                if let Some(tokens) = Tokens::read(&p["usage"], Provider::Codex) {
                    update_model(log, p["model"].text());
                    if log.calls.is_empty() {
                        // An older Codex wrote what stands before it, without such records. The
                        // counter can also come before the record of the same response.
                        self.legacy.pop_if(|call| call.tokens == tokens);
                        log.calls.append(&mut self.legacy)
                    }
                    log.calls.push(Call {
                        at,
                        model: log.model.clone(),
                        key: key(p["response_id"].text()),
                        tokens,
                    });
                }
            }
            "event_msg" if kind == "token_count" => {
                let info = &p["info"];
                if self.forked.is_some_and(|began| at <= began + COPIED) {
                    self.afresh = true;
                    return;
                }
                if let Some(q) = Quota::codex(&p["rate_limits"], at)
                    && log.quota.as_ref().is_none_or(|old| old.rank() <= q.rank())
                {
                    log.quota = Some(q);
                    log.positions[3] = pos;
                }
                if self.modern {
                    return;
                }
                let last = Tokens::read(&info["last_token_usage"], Provider::Codex);
                let tokens = if let Some(total) =
                    Tokens::read(&info["total_token_usage"], Provider::Codex)
                {
                    if std::mem::take(&mut self.afresh)
                        && let Some(last) = last
                    {
                        // The counter can go on from that of the other chat.
                        self.previous = total.delta(last)
                    }
                    if total.total <= self.previous.total {
                        return;
                    }
                    let delta = total.delta(self.previous);
                    self.previous = total;
                    delta
                } else if let Some(t) = last {
                    t
                } else {
                    return;
                };
                self.legacy.push(Call {
                    at,
                    model: log.model.clone(),
                    key: None,
                    tokens,
                });
            }
            "event_msg" if log.title.is_empty() && kind == "user_message" => {
                (log.title, log.first) = naming::both(p["message"].text())
            }
            "event_msg"
                if log.title.is_empty()
                    && kind == "item_completed"
                    && p["item"]["type"].text() == "UserMessage" =>
            {
                (log.title, log.first) = naming::both(content(&p["item"]["content"]));
            }
            "response_item" if self.fallback_title.is_empty() && p["role"].text() == "user" => {
                self.fallback_title = content(&p["content"]).chars().take(FIRST).collect();
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct Claude {
    rank: u8,
    /// Who began the chat is known.
    begun: bool,
}
impl Claude {
    fn event(&mut self, log: &mut Log, row: &Value<'_>, at: i64) {
        let kind = row["type"].text();
        let id = row["sessionId"].text();
        if log.parent.is_none() && !id.is_empty() && id != log.id {
            return;
        }
        if log.cwd.as_os_str().is_empty() && !row["cwd"].text().is_empty() {
            log.cwd = row["cwd"].text().into();
        }
        let entry = row["entrypoint"].text();
        if !entry.is_empty() {
            // Whoever goes on with it in a terminal has made it a chat of their own.
            let first = !std::mem::replace(&mut self.begun, true);
            log.program = entry.starts_with("sdk") && (first || log.program)
        }
        let message = &row["message"];
        let (rank, label): (u8, std::borrow::Cow<'_, str>) = match kind {
            "custom-title" => (3, row["customTitle"].text().into()),
            "ai-title" => (2, row["aiTitle"].text().into()),
            "user"
                if self.rank == 0
                    && !row["isMeta"].yes()
                    && !row["isSidechain"].yes()
                    && !crate::chat::injected(row) =>
            {
                match crate::chat::told(true, content(&message["content"])) {
                    // A new chat of the terminal begins with this line, and it says nothing.
                    Some((true, text)) if text != "/clear" => (1, text),
                    _ => return,
                }
            }
            "assistant" => {
                update_model(log, message["model"].text());
                if let Some(tokens) = Tokens::read(&message["usage"], Provider::Claude) {
                    let id = key(message["id"].text())
                        .or_else(|| key(row["requestId"].text()))
                        .or_else(|| key(row["uuid"].text()));
                    log.calls.push(Call {
                        at,
                        model: log.model.clone(),
                        key: id,
                        tokens,
                    });
                }
                return;
            }
            _ => return,
        };
        if rank >= self.rank && !label.is_empty() {
            match rank {
                // Only the words of the user are too long for a name.
                1 => (log.title, log.first) = naming::both(&label),
                _ => log.title = title(&label),
            }
            self.rank = rank;
        }
    }
}

/// Parses one Antigravity `PLANNER_RESPONSE` record into a billable/countable `Call`.
pub(crate) fn antigravity_call(row: &Value<'_>, at: i64, default_model: &str) -> Option<Call> {
    if row["type"].text() != "PLANNER_RESPONSE" {
        return None;
    }
    let input_raw = row["input_tokens"].number::<u64>().unwrap_or(0);
    let read = row["cache_read_tokens"].number::<u64>().unwrap_or(0);
    let output = row["output_tokens"].number::<u64>().unwrap_or(0);
    let input = input_raw.saturating_add(read);
    let total = input.saturating_add(output);
    if total == 0 {
        return None;
    }
    let raw_model = row["model"].text();
    let model = if !raw_model.is_empty() {
        title(raw_model)
    } else {
        default_model.to_owned()
    };
    // After a step back in the chat the numbers of its steps come again.
    let step_key = row["step_index"]
        .number::<u64>()
        .map(|n| crate::cache::hash(format!("agy-step-{n}-{at}")));
    Some(Call {
        at,
        model,
        key: step_key,
        tokens: Tokens {
            input,
            output,
            read,
            write: 0,
            total,
            hour: 0,
        },
    })
}

/// Reads all model calls, latest model name, and latest timestamp from an Antigravity
/// on-disk `transcript.jsonl`.
pub(crate) fn antigravity_calls(path: &Path) -> io::Result<(Vec<Call>, String, i64)> {
    let mut calls = Vec::new();
    let mut model = String::new();
    let mut last = 0i64;
    lines(path, |_, line| {
        if !line.windows(16).any(|w| w == b"PLANNER_RESPONSE") {
            return;
        }
        let Some(row) = json::parse(line) else {
            return;
        };
        let at = crate::chat::logged(&row).unwrap_or(0);
        if at > last {
            last = at;
        }
        if let Some(call) = antigravity_call(&row, at, &model) {
            if !call.model.is_empty() {
                model.clone_from(&call.model);
            }
            calls.push(call);
        }
    })?;
    Ok((calls, model, last))
}

/// Finds the calls to the model in the rows of a log that is read as it grows.
pub(crate) struct Calls {
    log: Log,
    codex: Codex,
    claude: Claude,
}
impl Calls {
    /// `id` is the chat that the log is of, or the sub-agent of a chat.
    pub(crate) fn new(provider: Provider, id: &str, sub: bool) -> Self {
        let mut log = Log::empty(provider);
        log.id = id.to_owned();
        log.parent = sub.then(String::new);
        Self {
            log,
            codex: Codex::default(),
            claude: Claude::default(),
        }
    }
    /// False for inherited rows, which must not contribute tool counts either.
    pub(crate) fn row(&mut self, row: &Value<'_>, at: i64) -> bool {
        match self.log.connection.provider() {
            Provider::Codex if self.codex.inherited(&self.log, row) => return false,
            Provider::Codex => self.codex.event(&mut self.log, row, at, 0),
            Provider::Claude => self.claude.event(&mut self.log, row, at),
            Provider::Acp(crate::connection::Profile::Antigravity) => {
                if let Some(call) = antigravity_call(row, at, &self.log.model) {
                    if !call.model.is_empty() {
                        self.log.model.clone_from(&call.model);
                    }
                    self.log.calls.push(call);
                }
            }
            Provider::Acp(_) => {}
        }
        true
    }
    /// A call can stand there more than once with the same key. The last one is right.
    pub(crate) fn all(&self) -> &[Call] {
        match self.log.calls.is_empty() {
            true => &self.codex.legacy,
            false => &self.log.calls,
        }
    }
}

// Read only enough of a newly created transcript to prove its identity.
// Bound the total bytes even if a provider hasn't written a header yet.
pub fn belongs_to(path: &Path, provider: Provider, id: &str, cwd: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut reader = BufReader::new(file.take(MAX_LINE));
    let mut buf = Vec::new();
    let mut log = Log::empty(provider);
    let mut cx = Codex::default();
    loop {
        buf.clear();
        if !matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            return false;
        }
        let Some(row) = json::parse(&buf) else {
            continue;
        };
        let dir = match provider {
            Provider::Acp(_) => return false,
            Provider::Codex => {
                if !matches!(row["type"].text(), "session_meta" | "turn_context") {
                    continue;
                }
                cx.event(&mut log, &row, 0, 0);
                if !cx.meta {
                    continue;
                }
                if log.parent.is_some() || log.id != id {
                    return false;
                }
                log.cwd.as_path()
            }
            Provider::Claude => {
                let session = row["sessionId"].text();
                if session.is_empty() || row["isSidechain"].yes() {
                    continue;
                }
                if session != id {
                    return false;
                }
                Path::new(row["cwd"].text())
            }
        };
        if !dir.as_os_str().is_empty() {
            return dir == cwd
                || dir.is_absolute()
                    && dir
                        .canonicalize()
                        .is_ok_and(|d| cwd.canonicalize().is_ok_and(|c| c == d));
        }
    }
}

/// Whether others stood before the last call.
fn last_only(calls: &mut Vec<Call>) -> bool {
    let others = calls.len().saturating_sub(1);
    calls.drain(..others);
    others > 0
}

pub fn read(
    path: &Path,
    provider: Provider,
    modified: i64,
    root: Option<&str>,
    cache: Option<crate::cache::Cached>,
    preview: bool,
) -> io::Result<Log> {
    let mut log = Log::empty(provider);
    log.source = crate::connection::Source::File(path.into());
    if provider == Provider::Claude {
        log.id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_owned();
        log.parent = root.map(str::to_owned);
    }
    let mut cx = Codex::default();
    let mut cl = Claude::default();
    let mut visit = |pos: u64, line: &[u8]| {
        if skip(
            line,
            provider,
            !log.title.is_empty() || log.parent.is_some(),
        ) {
            return;
        }
        let Some(row) = json::parse(line) else {
            log.skipped += 1;
            return;
        };
        if provider == Provider::Codex && cx.inherited(&log, &row) {
            return;
        }
        let stamp = time::parse(row["timestamp"].text());
        if let Some(t) = stamp {
            log.last = log.last.max(t);
        }
        let at = stamp.unwrap_or(modified);
        let program = log.program;
        let before = (
            !cx.meta,
            log.cwd.as_os_str().is_empty(),
            log.title.is_empty(),
            cx.fallback_title.is_empty(),
        );
        match provider {
            Provider::Acp(_) => return,
            Provider::Codex => cx.event(&mut log, &row, at, pos),
            Provider::Claude => cl.event(&mut log, &row, at),
        }
        if preview {
            // The last call says how full the chat is, and that something was said at all.
            log.partial |= last_only(&mut log.calls) | last_only(&mut cx.legacy);
        }
        if before.0 && cx.meta {
            log.positions[0] = pos;
        }
        if before.1 && !log.cwd.as_os_str().is_empty() {
            log.positions[1] = pos;
        }
        let new_title = before.2 && !log.title.is_empty();
        let fallback = before.3 && !cx.fallback_title.is_empty() && log.title.is_empty();
        let edited = match row["type"].text() {
            "custom-title" => !row["customTitle"].text().is_empty(),
            "ai-title" => cl.rank <= 2 && !row["aiTitle"].text().is_empty(),
            _ => false,
        };
        if new_title || fallback || edited {
            log.positions[2] = pos;
        }
        if program && !log.program {
            log.positions[TAKEN] = pos;
        }
    };
    if let Some(saved) = cache {
        let mut points = saved.positions;
        // Where somebody has gone on with a chat of a program. That it is there says it all.
        let taken = provider == Provider::Claude && std::mem::take(&mut points[TAKEN]) != 0;
        points.sort_unstable();
        let mut f = BufReader::new(File::open(path)?);
        let mut prev = 0;
        let mut line = Vec::new();
        for pos in points {
            if pos == prev {
                continue;
            }
            prev = pos;
            f.seek(SeekFrom::Start(pos - 1))?;
            line.clear();
            f.by_ref().take(MAX_LINE + 1).read_until(b'\n', &mut line)?;
            visit(pos, &line);
        }
        log.calls = saved.calls;
        log.partial = saved.partial;
        log.last = saved.last;
        log.model = saved.model;
        log.positions = saved.positions;
        log.program &= !taken;
    } else {
        let oversized = lines(path, visit)?;
        log.skipped += oversized;
    }
    if log.last == 0 {
        log.last = modified
    }
    if provider == Provider::Codex {
        if log.calls.is_empty() {
            log.calls = cx.legacy
        }
        if log.title.is_empty() {
            (log.title, log.first) = naming::both(&cx.fallback_title)
        }
    }
    if !safe_id(&log.id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Oturum kimliği eksik veya geçersiz",
        ));
    }
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calls(rows: &str) -> Calls {
        let mut calls = Calls::new(Provider::Codex, "", true);
        for line in rows.lines() {
            calls.row(&json::parse(line.as_bytes()).unwrap(), 1);
        }
        calls
    }

    #[test]
    fn child_counts_only_its_own_legacy_snapshots() {
        let child = calls(
            r#"{"type":"session_meta","payload":{"id":"child","thread_source":"subagent","subagent_history_start_ordinal":4,"model":"helper"}}
{"ordinal":1,"type":"turn_context","payload":{"model":"parent","cwd":"/parent"}}
{"ordinal":2,"type":"event_msg","payload":{"type":"user_message","message":"parent question"}}
{"ordinal":3,"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":900}}}}
{"ordinal":4,"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":23}}}}
{"ordinal":5,"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":23}}}}
{"ordinal":6,"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":31}}}}"#,
        );
        assert_eq!(child.all().len(), 2);
        assert_eq!(child.all()[0].tokens.total, 23);
        assert_eq!(child.all()[1].tokens.total, 8);
        assert_eq!(child.all()[0].model, "helper");
        assert!(child.log.title.is_empty() && child.log.cwd.as_os_str().is_empty());
    }

    #[test]
    fn an_explicit_child_usage_record_does_not_need_an_ordinal() {
        let child = calls(
            r#"{"type":"session_meta","payload":{"id":"child","source":{"subagent":{}},"subagent_history_start_ordinal":5}}
{"type":"token_usage_record","payload":{"thread_id":"parent","usage":{"total_tokens":500}}}
{"type":"token_usage_record","payload":{"thread_id":"child","usage":{"total_tokens":15}}}"#,
        );
        assert_eq!(child.all().len(), 1);
        assert_eq!(child.all()[0].tokens.total, 15);
    }

    #[test]
    fn it_is_known_whether_a_program_began_the_chat() {
        let row = |entry: &str, text: &str| {
            format!(
                r#"{{"type":"user","sessionId":"s1","cwd":"/p",{entry}"message":{{"role":"user","content":"{text}"}}}}"#
            )
        };
        let [typed, run] = ["cli", "sdk-cli"].map(|by| format!(r#""entrypoint":"{by}","#));
        let dir = std::env::temp_dir().join(format!("hmux-began-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s1.jsonl");
        for (rows, program) in [
            (vec![row(&run, "Bir")], true),
            (vec![row(&typed, "Bir"), row(&run, "İki")], false),
            // Somebody went on with it in a terminal, and a program after them.
            (vec![row(&run, "Bir"), row(&typed, "İki")], false),
            (
                vec![row(&run, "Bir"), row(&typed, "İki"), row(&run, "Üç")],
                false,
            ),
            (vec![row(&run, "Bir"), row(&run, "İki")], true),
            // Older versions do not say it.
            (vec![row("", "Bir")], false),
        ] {
            std::fs::write(&path, rows.join("\n") + "\n").unwrap();
            let log = read(&path, Provider::Claude, 1, None, None, false).unwrap();
            assert_eq!(log.program, program);
            // Of a chat that is known already only a few rows are read again.
            let known = crate::cache::Cached {
                positions: log.positions,
                model: log.model,
                last: log.last,
                calls: log.calls,
                partial: log.partial,
            };
            let again = read(&path, Provider::Claude, 1, None, Some(known), false).unwrap();
            assert_eq!(again.program, program);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_run_of_codex_exec_was_begun_by_a_program() {
        let dir = std::env::temp_dir().join(format!("hmux-exec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rollout.jsonl");
        for (originator, program) in [
            ("codex_exec", true),
            ("codex-tui", false),
            ("huddlemux", false),
        ] {
            let row = format!(
                r#"{{"type":"session_meta","payload":{{"id":"s1","cwd":"/p","originator":"{originator}"}}}}"#
            );
            std::fs::write(&path, row + "\n").unwrap();
            let log = read(&path, Provider::Codex, 1, None, None, false).unwrap();
            assert_eq!(log.program, program, "{originator}");
            let known = crate::cache::Cached {
                positions: log.positions,
                model: log.model,
                last: log.last,
                calls: log.calls,
                partial: log.partial,
            };
            let again = read(&path, Provider::Codex, 1, None, Some(known), false).unwrap();
            assert_eq!(again.program, program, "{originator}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_chat_that_begins_with_clear_is_named_by_its_first_message() {
        let row = |text: &str| {
            let text = json::quote(text);
            format!(
                r#"{{"type":"user","sessionId":"s1","cwd":"/p","message":{{"role":"user","content":{text}}}}}"#
            )
        };
        let clear = "<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>";
        let review = "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>src</command-args>";
        let printed = "<local-command-stdout>Tamam</local-command-stdout>";
        let dir = std::env::temp_dir().join(format!("hmux-clear-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s1.jsonl");
        for (rows, name) in [
            (
                vec![clear, printed, "Testleri düzelt", "Sağ ol"],
                "Testleri düzelt",
            ),
            (vec![review, "Sağ ol"], "/review src"),
        ] {
            let rows: Vec<_> = rows.into_iter().map(row).collect();
            std::fs::write(&path, rows.join("\n") + "\n").unwrap();
            let log = read(&path, Provider::Claude, 1, None, None, false).unwrap();
            assert_eq!(log.title, name);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
