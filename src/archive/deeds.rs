//! What a chat did on its computer, as the logs tell that the assistant keeps of it and of
//! its sub-agents: the commands it ran, when, and which files it wrote. `git::mine` finds
//! out what became of that. Logs only grow, so each look goes on where the last one ended.
use super::lines;
use crate::{
    chat::{Chat, logged},
    git::{
        mine::{self, Act, Mine},
        nested::{self, Nested},
        status::Status,
    },
    index::Index,
    json::{self, Value},
    model::Provider,
};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Logs of sub-agents that are read, and folders with those of workflows.
const LOGS: usize = 4096;
/// Bytes of a command that are kept, ids of its output, and files of a patch.
const WORDS: usize = 32 * 1024;
const IDS: usize = 64;
const FILES: usize = 1000;
/// A record that is longer holds pictures. Only its time is read.
const RECORD: usize = 1024 * 1024;
/// Together they are what is remembered of a chat.
const ACTS: usize = 50_000;
/// No picture is longer.
const LINE: usize = 64 * 1024 * 1024;
/// So many chats are remembered.
const CHATS: usize = 8;
/// A host answers nobody else meanwhile. The next look goes on from there.
const PATIENCE: Duration = Duration::from_secs(10);

/// The chat that was looked at last comes last.
#[derive(Default)]
pub struct Deeds(Vec<Known>);
/// What is known of a chat, by its log and those of its sub-agents.
struct Known {
    log: PathBuf,
    logs: HashMap<PathBuf, Log>,
}
#[derive(Default)]
struct Log {
    /// Everything before it was read.
    at: u64,
    acts: Vec<Act>,
    /// Commands without a result, by the id of their call.
    open: HashMap<String, usize>,
}

impl Deeds {
    /// What the chat has committed and what it left open in its folder, or in a repository below
    /// it, whose state was just read. A chat that has not begun has done nothing.
    pub fn mine(&mut self, chat: &Chat, status: &Status) -> Result<Mine, String> {
        match self.acts(chat)? {
            Some(acts) => mine::mine(&chat.cwd, status, &acts),
            None => Ok(Mine::default()),
        }
    }
    /// The repositories below the folder of the chat, those that it has worked in first.
    pub fn nested(&mut self, chat: &Chat) -> Vec<Nested> {
        // Without a log they are only in another order.
        let acts = self.acts(chat).ok().flatten().unwrap_or_default();
        nested::nested(&chat.cwd, &acts)
    }
    /// None for a chat that has not begun, or that no assistant keeps a log of.
    fn acts(&mut self, chat: &Chat) -> Result<Option<Vec<Act>>, String> {
        const GONE: &str = "Bu sohbetin kaydı bulunamadı, bu yüzden neyi değiştirdiği bilinmiyor.";
        const LONG: &str =
            "Bu sohbetin kaydı çok uzun, henüz bir kısmı okundu. Yenileyince kaldığı yerden sürer.";
        let agy = chat.connection
            == crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity);
        let key = if agy {
            chat.remote.as_deref().or(chat.id.as_deref())
        } else {
            chat.id
                .as_deref()
                .filter(|_| chat.connection.subscription())
        };
        let Some(id) = key else {
            return Ok(None);
        };
        let mut known = self.0.iter().map(|known| &known.log);
        let known = known.find(|log| log.to_string_lossy().contains(id) && log.is_file());
        let log = known.cloned().or_else(|| log_of(chat)).ok_or(GONE)?;
        let acts = self.read(&log, chat).map_err(|e| match e.kind() {
            io::ErrorKind::TimedOut => LONG,
            _ => GONE,
        })?;
        Ok(Some(acts))
    }
    /// Everything that the chat with this log has done so far.
    pub fn read(&mut self, log: &Path, chat: &Chat) -> io::Result<Vec<Act>> {
        self.until(log, chat, Instant::now() + PATIENCE)
    }
    fn until(&mut self, log: &Path, chat: &Chat, over: Instant) -> io::Result<Vec<Act>> {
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
        let mut paths = vec![log.to_owned()];
        if provider == Provider::Claude {
            paths.extend(crew(&log.with_extension("").join("subagents")))
        }
        for path in &paths {
            let known = logs.entry(path.clone()).or_default();
            let read = known.read(path, provider, over);
            if Instant::now() >= over {
                return Err(io::ErrorKind::TimedOut.into());
            }
            // One of a sub-agent can go away. The chat has to be there.
            if path == log {
                read?
            }
        }
        let acts = logs.values().flat_map(|log| &log.acts);
        Ok(acts.take(ACTS).cloned().collect())
    }
}
/// The log that the assistant keeps of a chat.
pub fn log_of(chat: &Chat) -> Option<PathBuf> {
    if chat.connection
        == crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity)
    {
        return chat.source.clone().filter(|p| p.is_file()).or_else(|| {
            chat.remote
                .as_deref()
                .and_then(crate::chat::antigravity_transcript)
        });
    }
    let id = chat.id.as_deref()?;
    let index = Index::new().ok()?;
    index.transcript(chat.connection.provider(), id, &chat.cwd)
}
/// The logs of the sub-agents, also of those that a workflow started. A link is none, nor is
/// the journal of the workflow.
pub(super) fn crew(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![(folder.to_owned(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        for item in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(kind) = item.file_type() else { continue };
            let path = item.path();
            if kind.is_dir() && depth < 2 {
                folders.push((path, depth + 1))
            } else if kind.is_file()
                && path.extension().is_some_and(|ext| ext == "jsonl")
                && item.file_name().to_string_lossy().starts_with("agent-")
            {
                found.push(path)
            }
            if found.len() + folders.len() >= LOGS {
                return found;
            }
        }
    }
    found
}

impl Log {
    fn read(&mut self, path: &Path, provider: Provider, over: Instant) -> io::Result<()> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        if len < self.at {
            // It was written anew.
            *self = Self::default()
        }
        if len == self.at {
            return Ok(());
        }
        file.seek(SeekFrom::Start(self.at))?;
        let mut file = BufReader::with_capacity(RECORD, file);
        let mut line = Vec::new();
        while let Some(read) = lines::next(&mut file, &mut line, LINE, over)? {
            self.at += read;
            if let Ok(line) = std::str::from_utf8(&line) {
                self.line(line, provider)
            }
        }
        Ok(())
    }
    fn line(&mut self, line: &str, provider: Provider) {
        if provider == Provider::Acp(crate::connection::Profile::Antigravity) {
            if line.len() <= RECORD
                && line.contains("\"PLANNER_RESPONSE\"")
                && line.contains("\"tool_calls\"")
            {
                let Some(row) = json::parse(line.as_bytes()) else {
                    return;
                };
                let Some(at) = logged(&row) else { return };
                for call in row["tool_calls"].items() {
                    let act = agy_call(call);
                    if self.acts.len() < ACTS && (!act.words.is_empty() || !act.files.is_empty()) {
                        self.acts.push(Act {
                            from: at,
                            to: Some(at),
                            ran: true,
                            ..act
                        });
                    }
                }
            }
            return;
        }
        let codex = provider == Provider::Codex;
        let (call, result) = match codex {
            true => ("_call\"", "_call_output\""),
            false => ("\"tool_use\"", "\"tool_use_id\":\""),
        };
        if line.contains(result) {
            self.ends(line, codex)
        } else if line.len() <= RECORD && line.contains(call) {
            let Some(row) = json::parse(line.as_bytes()) else {
                return;
            };
            let Some(at) = logged(&row) else { return };
            if codex {
                let p = &row["payload"];
                self.begins(p["call_id"].text(), at, codex_call(p))
            }
            for part in row["message"]["content"].items() {
                if part["type"].text() == "tool_use" {
                    let mut act = claude_call(part);
                    act.dir = row["cwd"].text().to_owned();
                    self.begins(part["id"].text(), at, act)
                }
            }
        }
    }
    fn begins(&mut self, id: &str, at: i64, act: Act) {
        if self.acts.len() >= ACTS || act.words.is_empty() && act.files.is_empty() {
            return;
        }
        // Real ids are short.
        if id.len() <= 512 {
            self.open.insert(id.to_owned(), self.acts.len());
        }
        self.acts.push(Act { from: at, ..act })
    }
    fn ends(&mut self, line: &str, codex: bool) {
        let mark = if codex {
            "\"call_id\":\""
        } else {
            "\"tool_use_id\":\""
        };
        let mut rest = line;
        while let Some((_, after)) = rest.split_once(mark) {
            let (id, more) = after.split_once('"').unwrap_or((after, ""));
            rest = more;
            let Some(act) = self.open.remove(id).and_then(|at| self.acts.get_mut(at)) else {
                continue;
            };
            let compared = line.contains("\"bashEditDiff\"");
            let git = act.words.contains("git") || act.words.contains("commit");
            let told = git || !act.files.is_empty() || compared;
            let row = (told && line.len() <= RECORD).then(|| json::parse(line.as_bytes()));
            match row.flatten() {
                Some(row) => {
                    act.to = logged(&row);
                    let answer = answer(&row, id, codex);
                    if !act.files.is_empty() && failed(answer, codex) {
                        act.files.clear()
                    }
                    act.ran = ran(answer, codex);
                    // What a command changed, as Claude Code compared the files.
                    let changed = row["toolUseResult"]["bashEditDiff"]["changedFiles"].items();
                    let changed = changed.iter().filter(|_| compared && !codex);
                    act.files
                        .extend(changed.take(FILES).map(|file| file.text().to_owned()));
                    let answer = if codex { answer } else { &answer["content"] };
                    if act.words.contains("commit") {
                        each_text(answer, &mut |text| ids(text, &mut act.ids))
                    }
                }
                // Letters of a text have a stroke before each quote, so this is the time
                // of the record.
                None => {
                    act.to = after_mark(line, "\"timestamp\":\"").and_then(crate::time::parse);
                    // Only a command that ran tells so much.
                    act.ran = told
                }
            }
        }
    }
}
fn after_mark<'a>(line: &'a str, mark: &str) -> Option<&'a str> {
    let (_, rest) = line.split_once(mark)?;
    rest.split_once('"').map(|(text, _)| text)
}
/// What came back from a call.
fn answer<'v>(row: &'v Value<'v>, id: &str, codex: bool) -> &'v Value<'v> {
    if codex {
        return &row["payload"]["output"];
    }
    let mut parts = row["message"]["content"].items().iter();
    let part = parts.find(|part| part["tool_use_id"].text() == id);
    part.unwrap_or(&Value::Null)
}
/// A tool for files that failed, or that nobody allowed, has written nothing.
fn failed(answer: &Value<'_>, codex: bool) -> bool {
    if !codex {
        return answer["is_error"].yes();
    }
    let mut failed = false;
    each_text(answer, &mut |text| {
        let code = after(text, "\"exit_code\":").or_else(|| text.strip_prefix("Exit code:"));
        let code = code.map(|code| code.trim_start().starts_with('0'));
        failed |= code == Some(false) || text.starts_with("apply_patch verification failed")
    });
    failed
}
/// A command ran to its end and did not fail. One that nobody allowed has an answer as well.
fn ran(answer: &Value<'_>, codex: bool) -> bool {
    if !codex {
        return answer.exists() && !failed(answer, codex);
    }
    let mut ran = false;
    each_text(answer, &mut |text| {
        let code = after(text, "\"exit_code\":")
            .or_else(|| text.strip_prefix("Exit code:"))
            .or_else(|| after(text, "Process exited with code "));
        let code = code.map(|code| code.trim_start());
        ran |= code.is_some_and(|code| {
            let number: String = code.chars().take_while(char::is_ascii_digit).collect();
            number == "0"
        })
    });
    ran
}
fn after<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    text.split_once(mark).map(|(_, rest)| rest)
}
fn each_text(answer: &Value<'_>, each: &mut dyn FnMut(&str)) {
    each(answer.text());
    for part in answer.items() {
        each(part["text"].text())
    }
}
/// Words that can be the id of a commit.
fn ids(text: &str, found: &mut Vec<String>) {
    for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if found.len() >= IDS {
            return;
        }
        let hex = word.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if hex && (7..=64).contains(&word.len()) && !found.iter().any(|known| known == word) {
            found.push(word.to_owned())
        }
    }
}
fn kept(words: &str) -> String {
    let mut end = words.len().min(WORDS);
    while !words.is_char_boundary(end) {
        end -= 1
    }
    words[..end].to_owned()
}
fn agy_unquote(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        if let Some(v) = json::parse(s.as_bytes()) {
            let inner = v.text();
            if !inner.is_empty() {
                return inner.to_owned();
            }
        }
        return s[1..s.len() - 1].to_owned();
    }
    s.to_owned()
}
fn agy_call(call: &Value<'_>) -> Act {
    let args = &call["args"];
    match call["name"].text() {
        "edit_file" | "write_file" => {
            let path = agy_unquote(args["Path"].text());
            let files = (!path.is_empty()).then_some(path).into_iter().collect();
            Act {
                files,
                ..Act::default()
            }
        }
        "run_command" => {
            let cmd = agy_unquote(args["CommandLine"].text());
            Act {
                words: kept(&cmd),
                ..Act::default()
            }
        }
        _ => Act::default(),
    }
}
fn claude_call(part: &Value<'_>) -> Act {
    let input = &part["input"];
    let files = match part["name"].text() {
        "Edit" | "Write" | "MultiEdit" => input["file_path"].text(),
        "NotebookEdit" => input["notebook_path"].text(),
        _ => "",
    };
    let files = (!files.is_empty()).then(|| files.to_owned());
    Act {
        words: kept(input["command"].text()),
        files: files.into_iter().collect(),
        ..Act::default()
    }
}
fn codex_call(p: &Value<'_>) -> Act {
    let given = json::parse(p["arguments"].text().as_bytes()).unwrap_or(Value::Null);
    let places = [
        &p["input"],
        &p["action"]["command"],
        &given["command"],
        &given["cmd"],
        &given["input"],
    ];
    let mut words = String::new();
    for place in places {
        for word in std::iter::once(place).chain(place.items()) {
            if !word.text().is_empty() {
                words.push_str(word.text());
                words.push(' ')
            }
        }
    }
    let files = patched(&words);
    // A patch is no command: what it writes can name anything.
    let words = if files.is_empty() {
        kept(&words)
    } else {
        String::new()
    };
    Act {
        words,
        files,
        dir: given["workdir"].text().to_owned(),
        ..Act::default()
    }
}
/// The files of a patch in the form of Codex.
fn patched(words: &str) -> Vec<String> {
    const HEADS: [&str; 4] = [
        "*** Add File: ",
        "*** Update File: ",
        "*** Delete File: ",
        "*** Move to: ",
    ];
    let named = |line: &str| {
        let name = HEADS.iter().find_map(|head| line.strip_prefix(head))?;
        Some(name.trim().to_owned()).filter(|name| !name.is_empty())
    };
    words.lines().filter_map(named).take(FILES).collect()
}

#[cfg(test)]
mod tests;
