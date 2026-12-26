//! One persistent JSON-RPC peer per foreground chat. Requests in the two directions
//! have independent ID spaces. No filesystem or terminal capabilities are advertised.
mod detail;
mod options;
mod permission;
#[cfg(all(test, unix))]
mod tests;
use crate::{
    chat::Chat,
    connection::{Capabilities, Profile},
    json::{self, Value, quote},
    mode::Mode,
    model::{Provider, Tokens, clean, title},
    picture::{self, Picture},
    quiet,
    registry::{self, Entry},
    stream::{CommandInfo, Event, OptionList, Settings, Sink, Steering, Tool, pieces::Pieces},
    subscription::Pipe,
    system, takeover, time,
};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Mutex, mpsc::RecvTimeoutError},
    thread,
    time::{Duration, Instant, SystemTime},
};
type Result<T> = std::result::Result<T, String>;
pub(crate) const BAD: &str = "Geçersiz ACP JSON-RPC iletisi.";
const TIMEOUT: &str = "Zaman aşımı. Programı ve bağlantıyı denetle.";
pub(crate) const EOF: &str =
    "ACP bağlantısı kapandı. Gönderim durumunu denetle. Otomatik tekrar yapılmadı.";
const INIT: &str = concat!(
    r#"{"protocolVersion":1,"clientCapabilities":{"subagents":{}},"clientInfo":{"name":"huddlemux","version":""#,
    env!("CARGO_PKG_VERSION"),
    r#""}}"#
);
pub(crate) fn probe(
    path: &crate::discovery::LaunchSpec,
    cwd: &Path,
    args: &[&str],
) -> Result<String> {
    run_probe(path, cwd, args, false)
}
/// An answer that only changes with the program is asked for once, as long as the file of
/// the program stays the same.
pub(crate) fn remembered(
    path: &crate::discovery::LaunchSpec,
    cwd: &Path,
    args: &[&str],
) -> Result<String> {
    type Asked = (PathBuf, u64, SystemTime, String);
    static KNOWN: Mutex<Vec<(Asked, String)>> = Mutex::new(Vec::new());
    let file = match path.entry {
        crate::discovery::Entry::Native => path.exe.metadata().ok(),
        // What a script runs can change without it.
        crate::discovery::Entry::Node(_) => None,
    };
    let Some((size, Ok(time))) = file.map(|m| (m.len(), m.modified())) else {
        return probe(path, cwd, args);
    };
    let asked = (path.exe.clone(), size, time, args.join(" "));
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, answer)) = known().iter().find(|(a, _)| *a == asked) {
        return Ok(answer.clone());
    }
    let answer = probe(path, cwd, args)?;
    let mut all = known();
    all.retain(|((exe, _, _, args), _)| (exe, args) != (&asked.0, &asked.3));
    all.push((asked, answer.clone()));
    Ok(answer)
}
pub(crate) fn run_probe(
    path: &crate::discovery::LaunchSpec,
    cwd: &Path,
    args: &[&str],
    only_stdout: bool,
) -> Result<String> {
    let mut cmd = path.command(cwd)?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = quiet::spawn(cmd.args(args), false, true).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let _tree = crate::process_tree::Tree::attach(&child);
    let (tx, rx) = std::sync::mpsc::channel();
    let capture = |reader: Box<dyn Read + Send>, stdout: bool| {
        let tx = tx.clone();
        thread::spawn(move || {
            let mut reader = reader.take(256 * 1024);
            let mut part = [0; 8192];
            while let Ok(n @ 1..) = reader.read(&mut part) {
                if tx.send((stdout, part[..n].to_vec())).is_err() {
                    break;
                }
            }
        });
    };
    capture(child.output().ok_or(EOF)?, true);
    capture(child.errors().ok_or(EOF)?, false);
    drop(tx);
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            if !status.success() {
                return Err("ACP desteklenmiyor. CLI sürümünü güncelle.".into());
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(6) {
            #[cfg(unix)]
            {
                unsafe extern "C" {
                    fn kill(pid: i32, sig: i32) -> i32;
                }
                // SAFETY: the unreaped probe owns the dedicated process group.
                unsafe {
                    kill(-(child.id() as i32), 9);
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(TIMEOUT.into());
        }
        thread::sleep(Duration::from_millis(15));
    }
    // All it wrote is there by now. Another process that was started in the same moment can
    // hold the ends open, so nobody waits for them to close.
    let ended = Instant::now();
    let (mut data, mut errors) = (Vec::new(), Vec::new());
    while ended.elapsed() < Duration::from_secs(1)
        && let Ok((stdout, part)) = rx.recv_timeout(Duration::from_millis(200))
    {
        if stdout { &mut data } else { &mut errors }.extend(part)
    }
    if !only_stdout {
        data.extend(errors)
    }
    if only_stdout {
        return String::from_utf8(data).map_err(|_| "JSON okunamadı.".into());
    }
    Ok(clean(&String::from_utf8_lossy(&data)))
}
/// ACP has no in-turn steering RPC. Cancelling the previous prompt tells us
/// nothing about delivery of the one that follows it.
enum Direction {
    Cancelling(String),
    AwaitingReceipt,
}

/// Session metadata, counters and late updates about old tools can arrive
/// between prompts. Only a new step from the agent confirms the next one.
fn agent_step(update: &Value<'_>) -> bool {
    match update["sessionUpdate"].text() {
        "agent_message_chunk" | "agent_thought_chunk" => {
            !update["content"]["text"].text().is_empty()
        }
        "tool_call" => !update["toolCallId"].text().is_empty(),
        "plan" => !update["entries"].items().is_empty(),
        _ => false,
    }
}

pub struct Client {
    pipe: Pipe,
    profile: Profile,
    dir: PathBuf,
    base: PathBuf,
    remote: String,
    /// The agent's own name for the session, kept in the registry.
    title: String,
    guard: Option<system::Lock>,
    pub caps: Capabilities,
    pub settings: Settings,
    pub version: String,
    next: u64,
    tools: HashMap<String, Tool>,
    live: detail::Live,
    pending: HashMap<u64, permission::Pending>,
    seen: HashSet<String>,
    pieces: Pieces,
    usage: Option<Tokens>,
    /// Stats snapshot at the start of the current turn so live updates never double-count.
    base_stats: Option<crate::index::Stats>,
    /// Byte offset of Antigravity's `transcript.jsonl` at the start of the current turn so
    /// live peeking only counts records written during this turn (never previous turns).
    turn_log_offset: u64,
    /// Throttle for peeking Antigravity's on-disk transcript for live token/context usage.
    last_peek: Option<Instant>,
    steered: Option<Direction>,
    closed: bool,
    /// The user gave it full access: Ortak agrees to every step without a card.
    free: bool,
    /// The mode that was picked while it answered.
    picked: Option<Mode>,
    /// What the user has told all assistants, until it went along with a message.
    words: Option<String>,
}
fn advertised(v: &Value<'_>) -> bool {
    matches!(v, Value::Object(_) | Value::Bool(true))
}
impl Client {
    /// Asks the program what it can do. No chat follows, so none of its windows is shown.
    pub fn initialize(profile: Profile, cwd: &Path, out: &mut dyn Sink) -> Result<Self> {
        Self::start(profile, cwd, out, true)
    }
    fn start(profile: Profile, cwd: &Path, out: &mut dyn Sink, check: bool) -> Result<Self> {
        let dir = cwd
            .canonicalize()
            .map_err(|e| format!("Proje dizini bulunamadı. {e}"))?;
        let path = crate::discovery::resolve(Provider::Acp(profile), &dir)?;
        let mut version = String::new();
        if profile == Profile::Antigravity {
            version = remembered(&path, &dir, &["--version"])?;
            if !remembered(&path, &dir, &["acp", "--help"])?
                .to_lowercase()
                .contains("acp")
            {
                return Err("ACP desteklenmiyor. agy sürümünü güncelle.".into());
            }
        }
        if out.cancelled() {
            return Err("Durduruldu.".into());
        }
        let mut cmd = path.command(&dir)?;
        cmd.args(profile.args());
        // The sign-in of a chat may open a browser.
        let child = if check {
            quiet::spawn(&mut cmd, true, false)
        } else {
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map(Into::into)
        };
        let child = child.map_err(|e| format!("ACP süreci açılamadı. {e}"))?;
        let mut c = Self {
            pipe: Pipe::from_child(child)?,
            profile,
            dir,
            base: system::own()?,
            remote: String::new(),
            title: String::new(),
            guard: None,
            caps: Capabilities::default(),
            settings: Settings::default(),
            version,
            next: 0,
            tools: HashMap::new(),
            live: Default::default(),
            pending: HashMap::new(),
            seen: HashSet::new(),
            pieces: Default::default(),
            usage: None,
            base_stats: None,
            turn_log_offset: 0,
            last_peek: None,
            steered: None,
            closed: false,
            free: false,
            picked: None,
            words: None,
        };
        let line = c.rpc("initialize", INIT, out)?;
        let r = &json::parse(&line).ok_or(BAD)?["result"];
        if r["protocolVersion"].number::<u32>() != Some(1) {
            return Err("ACP v1 desteklenmiyor. CLI sürümünü denetle.".into());
        }
        let a = &r["agentCapabilities"];
        if !matches!(a, Value::Object(_)) {
            return Err(BAD.into());
        }
        let s = &a["sessionCapabilities"];
        c.caps = Capabilities {
            load: a["loadSession"].yes(),
            list: advertised(&s["list"]),
            resume: advertised(&s["resume"]),
            close: advertised(&s["close"]),
            pictures: a["promptCapabilities"]["image"].yes(),
            stream: true,
            cancel: true,
            ..Default::default()
        };
        if !r["agentInfo"]["version"].text().is_empty() {
            c.version = clean(r["agentInfo"]["version"].text())
        }
        Ok(c)
    }
    pub fn status(&self) -> String {
        format!(
            "{} · Protokol hazır (ACP v1) · Hesap türü bilinmiyor · liste {} / geçmiş {} / devam {}",
            self.version, self.caps.list, self.caps.load, self.caps.resume
        )
    }
    fn error(&self, e: &Value<'_>) -> String {
        match e["code"].number::<i64>() {
            Some(-32000) => format!("Giriş gerekiyor. {}", self.profile.login()),
            Some(-32002) => "Oturum bulunamadı. Oturumları yenile veya doğru hesabı aç.".into(),
            Some(-32601) => "Bu CLI sürümü istenen ACP özelliğini desteklemiyor.".into(),
            code => {
                format!("ACP isteği başarısız. Kod {code:?}. Hesabı ve CLI sürümünü denetle.")
            }
        }
    }
    fn cancel_permissions(&mut self, out: &mut dyn Sink) -> Result<()> {
        while let Some(&k) = self.pending.keys().next() {
            self.answer(k, None, out)?
        }
        Ok(())
    }
    fn rpc(&mut self, method: &str, params: &str, out: &mut dyn Sink) -> Result<Vec<u8>> {
        self.rpc_with_history(method, params, false, out)
    }
    fn rpc_with_history(
        &mut self,
        method: &str,
        params: &str,
        history: bool,
        out: &mut dyn Sink,
    ) -> Result<Vec<u8>> {
        let prompt = method == "session/prompt";
        let replay = method == "session/load";
        if prompt && out.cancelled() {
            return Err("Durduruldu.".into());
        }
        self.next += 1;
        let id = self.next;
        self.pipe.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":{},"params":{params}}}"#,
            quote(method)
        ))?;
        if prompt && self.steered.is_none() {
            out.steering(Steering::Ready);
        }
        let mut deadline = Instant::now()
            + Duration::from_secs(if replay {
                90
            } else if method == "session/close" {
                1
            } else {
                20
            });
        let mut cancelling = false;
        // A turn may take as long as it needs. Only its silence is timed.
        let mut heard = Instant::now();
        loop {
            // The agent is timed, not the user who thinks about its request.
            if !self.pending.is_empty() {
                heard = Instant::now()
            }
            out.refresh();
            self.flush(false, out);
            if out.cancelled() && !cancelling {
                if !prompt {
                    return Err("Durduruldu.".into());
                }
                self.pipe.send(&format!(
                    r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":{}}}}}"#,
                    quote(&self.remote)
                ))?;
                self.cancel_permissions(out)?;
                cancelling = true;
                deadline = Instant::now() + Duration::from_secs(3);
            }
            if prompt && !cancelling {
                if heard.elapsed() > crate::patience::limit(&out.state().progress) {
                    self.closed = true;
                    return Err(crate::patience::SILENT.into());
                }
            } else if Instant::now() > deadline {
                self.closed = true;
                return Err(TIMEOUT.into());
            }
            if prompt && !cancelling && self.steered.is_none() && self.pending.is_empty() {
                let busy_tool = self.tools.values().any(|t| {
                    matches!(
                        t.status.as_str(),
                        "Çalışıyor" | "İzin bekliyor" | "İzin verildi"
                    )
                });
                if !busy_tool && let Some(dir) = out.take_direction() {
                    self.steered = Some(Direction::Cancelling(dir));
                    self.pipe.send(&format!(
                        r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":{}}}}}"#,
                        quote(&self.remote)
                    ))?;
                    self.cancel_permissions(out)?;
                    cancelling = true;
                    deadline = Instant::now() + Duration::from_secs(5);
                }
            }
            if prompt && let Some(mode) = out.take_mode() {
                self.picked = Some(mode);
                self.free = mode == Mode::Full;
                self.let_go(out)?
            }
            if !self.pending.is_empty() {
                while let Some((k, answer)) = out.decision() {
                    self.answer(k, Some(answer), out)?
                }
                if let Some((&k, _)) = self.pending.iter().find(|(_, v)| v.late(out)) {
                    self.answer(k, None, out)?
                }
            }
            let line = match self.pipe.lines.recv_timeout(Duration::from_millis(20)) {
                Ok(l) => l?,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(_) => {
                    self.closed = true;
                    return Err(EOF.into());
                }
            };
            heard = Instant::now();
            let v = json::parse(&line).ok_or(BAD)?;
            if v["jsonrpc"].text() != "2.0" {
                return Err(BAD.into());
            }
            if v["method"].exists() {
                if v["id"].exists() {
                    if !matches!(v["id"], Value::Number(_) | Value::String(_)) {
                        return Err(BAD.into());
                    }
                    let asked = Instant::now();
                    self.request(&v, prompt && !cancelling, out)?;
                    deadline += asked.elapsed()
                } else if v["method"].text() == "session/update"
                    && !self.remote.is_empty()
                    && v["params"]["sessionId"].text() == self.remote
                {
                    let update = &v["params"]["update"];
                    if prompt
                        && !cancelling
                        && matches!(self.steered, Some(Direction::AwaitingReceipt))
                        && agent_step(update)
                        && !out.cancelled()
                    {
                        self.steered = None;
                        out.steering(Steering::Accepted);
                    }
                    self.update(update, prompt, replay && history, out)
                }
                continue;
            }
            if v["id"].number::<u64>() != Some(id) {
                continue;
            }
            self.cancel_permissions(out)?;
            if v["error"].exists() {
                out.event(Event::Failure(crate::failure::Failure::provider(
                    &v["error"],
                )));
                return Err(self.error(&v["error"]));
            }
            if !v["result"].exists() && method != "session/close" {
                return Err(BAD.into());
            }
            return Ok(line);
        }
    }
    pub fn sync(&mut self, all: bool, out: &mut dyn Sink) -> Result<usize> {
        if !self.caps.list {
            return Err("Asistan oturum listelemeyi desteklemiyor.".into());
        }
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut cursor = String::new();
        loop {
            let mut params = vec![];
            if !all {
                params.push(format!(r#""cwd":{}"#, quote(&self.dir.to_string_lossy())))
            }
            if !cursor.is_empty() {
                params.push(format!(r#""cursor":{}"#, quote(&cursor)))
            }
            let line = self.rpc("session/list", &format!("{{{}}}", params.join(",")), out)?;
            let r = &json::parse(&line).ok_or(BAD)?["result"];
            for row in r["sessions"].items() {
                let path = PathBuf::from(row["cwd"].text());
                let id = row["sessionId"].text();
                if id.is_empty() || !path.is_absolute() {
                    continue;
                }
                let path = path.canonicalize().unwrap_or(path);
                if !all && path != self.dir {
                    continue;
                }
                entries.push(Entry {
                    profile: self.profile,
                    remote: id.into(),
                    dir: path,
                    updated: time::parse(row["updatedAt"].text()).unwrap_or(0),
                    model: String::new(),
                    name: title(row["title"].text()),
                    usage: vec![],
                });
            }
            cursor = r["nextCursor"].text().to_string();
            if cursor.is_empty() || !seen.insert(cursor.clone()) {
                break;
            }
            if seen.len() > 1000 || entries.len() > 100000 {
                return Err("Oturum listeleme sınırı aşıldı.".into());
            }
        }
        let n = entries.len();
        registry::merge(&self.base, entries)?;
        Ok(n)
    }
    fn entry(&self) -> Entry {
        Entry {
            profile: self.profile,
            remote: self.remote.clone(),
            dir: self.dir.clone(),
            updated: time::now(),
            model: self.settings.model.current.clone(),
            name: self.title.clone(),
            usage: vec![],
        }
    }
    fn save(&mut self, out: &mut dyn Sink) -> Result<()> {
        let mut e = self.entry();
        // Open, resume and config changes can replay usage from the old
        // session. Only a prompt starts a new accounting interval.
        let reported = self.usage.take();
        if let Some(base) = self.base_stats.take()
            && let Some(t) = reported.or_else(|| self.turn_transcript_usage())
        {
            self.caps.usage = true;
            out.state().stats = base;
            out.state().stats.record(&e.model, t);
            e.usage.push((time::now(), t, e.model.clone()));
        }
        registry::merge(&self.base, vec![e])
    }
    /// Summarizes Antigravity `transcript.jsonl` token delta since `self.turn_log_offset`
    /// as a fallback when ACP `session/prompt` completes without a usage payload.
    fn turn_transcript_usage(&self) -> Option<Tokens> {
        if self.profile != Profile::Antigravity || self.remote.is_empty() {
            return None;
        }
        let path = crate::chat::antigravity_transcript(&self.remote)?;
        let mut file = std::fs::File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        if len <= self.turn_log_offset {
            return None;
        }
        let start = self
            .turn_log_offset
            .max(len.saturating_sub(2 * 1024 * 1024));
        std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(start)).ok()?;
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut buf).ok()?;
        let mut sum = Tokens::default();
        for line in buf.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
            let Some(v) = json::parse(line) else {
                continue;
            };
            if v["type"].text() != "PLANNER_RESPONSE" {
                continue;
            }
            let input = v["input_tokens"].number::<u64>().unwrap_or(0);
            let read = v["cache_read_tokens"].number::<u64>().unwrap_or(0);
            let output = v["output_tokens"].number::<u64>().unwrap_or(0);
            let ctx = input.saturating_add(read);
            sum.input = sum.input.saturating_add(ctx);
            sum.read = sum.read.saturating_add(read);
            sum.output = sum.output.saturating_add(output);
            sum.total = sum.input.saturating_add(sum.output);
        }
        (sum.total > 0).then_some(sum)
    }
    /// Applies live turn token usage onto `out.state().stats` without double-counting.
    fn apply_live_usage(&mut self, t: Tokens, out: &mut dyn Sink) {
        self.usage = Some(t);
        self.caps.usage = true;
        if let Some(base) = self.base_stats {
            let model = self.settings.model.current.clone();
            let h = out.state();
            h.stats = base;
            h.stats.record(&model, t);
        }
    }
    /// Reads records appended to Antigravity's `transcript.jsonl` since the start of the
    /// current turn so live context and cumulative turn tokens update after every tool step
    /// without double-counting previous turns or mutating `self.usage` before the turn ends.
    fn peek_transcript_usage(&mut self, out: &mut dyn Sink) {
        if self.profile != Profile::Antigravity || self.remote.is_empty() {
            return;
        }
        if self
            .last_peek
            .is_some_and(|at| at.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.last_peek = Some(Instant::now());
        let Some(path) = crate::chat::antigravity_transcript(&self.remote) else {
            return;
        };
        let Ok(mut file) = std::fs::File::open(path) else {
            return;
        };
        let Ok(len) = file.metadata().map(|m| m.len()) else {
            return;
        };
        if len <= self.turn_log_offset {
            return;
        }
        // Cap read to last 512 KiB of the current turn so large turns stay fast.
        let start = self.turn_log_offset.max(len.saturating_sub(512 * 1024));
        if std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(start)).is_err() {
            return;
        }
        let mut buf = Vec::new();
        if std::io::Read::read_to_end(&mut file, &mut buf).is_err() {
            return;
        }
        let mut last_ctx: Option<u64> = None;
        let mut sum = Tokens::default();
        for line in buf.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
            let Some(v) = json::parse(line) else {
                continue;
            };
            if v["type"].text() != "PLANNER_RESPONSE" {
                continue;
            }
            let input = v["input_tokens"].number::<u64>().unwrap_or(0);
            let read = v["cache_read_tokens"].number::<u64>().unwrap_or(0);
            let output = v["output_tokens"].number::<u64>().unwrap_or(0);
            let ctx = input.saturating_add(read);
            if ctx > 0 {
                last_ctx = Some(ctx);
            }
            sum.input = sum.input.saturating_add(ctx);
            sum.read = sum.read.saturating_add(read);
            sum.output = sum.output.saturating_add(output);
            sum.total = sum.input.saturating_add(sum.output);
        }
        if let Some(ctx) = last_ctx {
            let h = out.state();
            self.caps.context = true;
            h.measured = Some(time::now());
            h.context = Some(ctx);
        }
        // Preview cumulative turn tokens on HUD without clobbering official `self.usage`.
        if sum.total > 0
            && self.usage.is_none_or(|old| sum.total >= old.total)
            && let Some(base) = self.base_stats
        {
            let model = self.settings.model.current.clone();
            let h = out.state();
            h.stats = base;
            h.stats.record(&model, sum);
        }
        out.refresh();
    }
    /// Agents often name a chat after their answer, when nobody reads any more.
    /// Takes the name from what has come in since then.
    fn save_late_title(&mut self) {
        let mut name = String::new();
        let end = Instant::now() + Duration::from_millis(500);
        // Only a few lines are read ahead, so the next one needs a moment.
        while Instant::now() < end
            && let Ok(Ok(line)) = self.pipe.lines.recv_timeout(Duration::from_millis(50))
        {
            let Some(v) = json::parse(&line) else {
                continue;
            };
            let p = &v["params"];
            let u = &p["update"];
            if p["sessionId"].text() == self.remote
                && u["sessionUpdate"].text() == "session_info_update"
                && !u["title"].text().is_empty()
            {
                name = title(u["title"].text())
            }
        }
        if !self.remote.is_empty() && !name.is_empty() {
            // Closing a chat is not using it: the registry keeps the later time.
            let entry = Entry {
                updated: 0,
                name,
                ..self.entry()
            };
            let _ = registry::merge(&self.base, vec![entry]);
        }
    }
    /// The initial personal instructions only exist on this client until the
    /// first non-command message. A fresh process cannot recover them.
    pub fn can_resume_after_idle(&self) -> bool {
        self.words.is_none() && (self.caps.resume || self.caps.load)
    }
    /// The chat that this process keeps for itself.
    pub(crate) fn holds(&self) -> Option<u64> {
        self.guard.as_ref().map(system::Lock::key)
    }
    pub fn open(chat: &mut Chat, history: bool, out: &mut dyn Sink) -> Result<Self> {
        let profile = chat.connection.profile().ok_or("ACP profili gerekli.")?;
        let mut c = Self::start(profile, &chat.cwd, out, false)?;
        let mut params = format!(
            r#""cwd":{},"mcpServers":[]"#,
            quote(&c.dir.to_string_lossy())
        );
        let method = if let Some(remote) = &chat.remote {
            c.remote = remote.clone();
            let key = takeover::key(chat.connection, remote);
            c.guard = Some(takeover::take(key, out, || {
                system::session_lock(chat.connection, remote)
            })?);
            params.push_str(&format!(r#","sessionId":{}"#, quote(remote)));
            if c.caps.load && (history || !c.caps.resume) {
                "session/load"
            } else if c.caps.resume {
                if history {
                    out.event(Event::Notice(
                        "Asistan geçmişi aktarmıyor. Gerçek oturumdan devam ediliyor.".into(),
                    ))
                }
                "session/resume"
            } else {
                return Err("Asistan bu oturuma devam etmeyi desteklemiyor.".into());
            }
        } else if chat.id.is_some() {
            return Err("Gerçek oturum kimliği yok.".into());
        } else {
            "session/new"
        };
        // Load-only providers replay the session even when the window already
        // has the transcript. Keep the longer load timeout but do not append it twice.
        let line = c.rpc_with_history(method, &format!("{{{params}}}"), history, out)?;
        let r = &json::parse(&line).ok_or(BAD)?["result"];
        if method == "session/new" {
            let remote = r["sessionId"].text();
            if remote.is_empty() || remote.len() > 4096 {
                return Err(BAD.into());
            }
            c.remote = remote.into();
            c.words = crate::persona::of(chat).words();
            c.guard = Some(system::session_lock(chat.connection, remote)?);
            chat.remote = Some(c.remote.clone());
            chat.id = Some(c.entry().id())
        } else if r["sessionId"].exists() && r["sessionId"].text() != c.remote {
            return Err(BAD.into());
        }
        c.options(r);
        c.publish(out);
        c.save(out)?;
        Ok(c)
    }
    /// What the user picked for the chat counts for this message.
    pub(crate) fn rule(&mut self, mode: Mode) {
        self.picked = None;
        self.free = mode == Mode::Full
    }
    /// What was picked during the last turn.
    pub(crate) fn picked(&mut self) -> Option<Mode> {
        self.picked.take()
    }
    pub fn send(&mut self, text: &str, pictures: &[Picture], out: &mut dyn Sink) -> Result<()> {
        self.send_with_limit(text, pictures, None, out)
    }
    pub(crate) fn send_with_limit(
        &mut self,
        text: &str,
        pictures: &[Picture],
        limit: Option<std::num::NonZeroU8>,
        out: &mut dyn Sink,
    ) -> Result<()> {
        if self.closed {
            return Err(EOF.into());
        }
        // A command of the agent stands alone. The first real message brings the words.
        let words = self.words.take_if(|_| !text.trim_start().starts_with('/'));
        // agy ACP has no concurrency switch. Keep the preference separate from user text.
        let profile = self.profile;
        let request = |text: &str, pictures: &[Picture], words: Option<String>| {
            let mut words = words;
            if profile == Profile::Antigravity
                && !text.trim_start().starts_with('/')
                && let Some(n) = limit
            {
                let note = format!(
                    "For this request, if you delegate, keep at most {n} subagents running at once across this conversation. Wait for a slot before starting another."
                );
                match &mut words {
                    Some(s) => {
                        s.push('\n');
                        s.push_str(&note);
                    }
                    None => words = Some(note),
                }
            }
            picture::acp(text, pictures, words.as_deref())
        };
        let mut prompt = request(text, pictures, words)?;
        let line = loop {
            self.tools.clear();
            self.pieces = Default::default();
            self.base_stats = Some(out.state().stats);
            self.usage = None;
            self.turn_log_offset = if self.profile == Profile::Antigravity {
                crate::chat::antigravity_transcript(&self.remote)
                    .and_then(|p| std::fs::metadata(p).ok())
                    .map_or(0, |m| m.len())
            } else {
                0
            };
            out.state().progress.phase = "Yanıt bekleniyor".into();
            let result = self.rpc(
                "session/prompt",
                &format!(
                    r#"{{"sessionId":{},"prompt":{prompt}}}"#,
                    quote(&self.remote)
                ),
                out,
            );
            self.flush(true, out);
            // Usage updates are snapshots. Prefer the final report, including on cancellation.
            let response = result.as_deref().ok().and_then(json::parse);
            if let Some(v) = &response
                && let Some(t) = usage(&v["result"]["usage"])
            {
                self.apply_live_usage(t, out);
            }
            let saved = self.save(out);
            if let Some(direction) = self.steered.take() {
                let stop = response
                    .as_ref()
                    .map_or("", |v| v["result"]["stopReason"].text());
                match direction {
                    Direction::Cancelling(text)
                        if matches!(stop, "cancelled" | "end_turn")
                            && saved.is_ok()
                            && !self.closed
                            && !out.cancelled() =>
                    {
                        prompt = request(&text, &[], None)
                            .inspect_err(|_| out.steering(Steering::Unconfirmed))?;
                        self.steered = Some(Direction::AwaitingReceipt);
                        continue;
                    }
                    // Some agents answer without streaming a single step.
                    Direction::AwaitingReceipt if stop == "end_turn" && !out.cancelled() => {
                        out.steering(Steering::Accepted)
                    }
                    _ => out.steering(Steering::Unconfirmed),
                }
            }
            let line = result?;
            saved?;
            break line;
        };
        let r = &json::parse(&line).ok_or(BAD)?["result"];
        let status = match r["stopReason"].text() {
            "end_turn" => "Tamamlandı",
            "cancelled" => "Durduruldu. Yapılan dosya değişiklikleri korunur.",
            "max_tokens" => "Token sınırına ulaşıldı.",
            "max_turn_requests" => "Tur istek sınırına ulaşıldı.",
            "refusal" => "Asistan isteği reddetti.",
            _ => return Err(BAD.into()),
        };
        if r["stopReason"].text() != "end_turn" {
            out.event(Event::Failure(crate::failure::Failure::of(
                match r["stopReason"].text() {
                    "cancelled" => crate::failure::Kind::Cancelled,
                    "refusal" => crate::failure::Kind::Refused,
                    _ => crate::failure::Kind::Length,
                },
            )));
        }
        out.event(Event::Stop(status.into()));
        Ok(())
    }

    fn tool(&mut self, u: &Value<'_>, out: &mut dyn Sink) {
        let id = u["toolCallId"].text();
        // Known steps are followed past the limit: a card must show the latest change.
        if id.is_empty() || (self.tools.len() > 128 && !self.tools.contains_key(id)) {
            return;
        }
        let t = self.tools.entry(id.into()).or_insert_with(|| Tool {
            id: id.into(),
            ..Default::default()
        });
        let outline = |t: &Tool| (t.name.clone(), t.kind.clone(), t.status.clone());
        let before = outline(t);
        if !u["title"].text().is_empty() {
            t.name = crate::stream::visible(u["title"].text())
        }
        if !u["kind"].text().is_empty() {
            t.kind = u["kind"].text().to_owned()
        }
        if u["status"].exists() || t.status.is_empty() {
            t.status = match u["status"].text() {
                "completed" => "Tamamlandı",
                "failed" => "Hata",
                "cancelled" => "Durduruldu",
                _ => "Çalışıyor",
            }
            .into()
        }
        let mut changed = detail::fill(t, u);
        if u["content"]
            .items()
            .iter()
            .any(|c| c["type"].text() == "diff")
        {
            changed = true;
            // One permission covers the entire operation. Invalid fragments invalidate it.
            t.patch.clear();
            for c in u["content"]
                .items()
                .iter()
                .filter(|x| x["type"].text() == "diff")
            {
                if c["path"].text().is_empty()
                    || !matches!(c["newText"], Value::String(_))
                    || (c["oldText"].exists() && !matches!(c["oldText"], Value::String(_)))
                {
                    t.patch.clear();
                    break;
                }
                let path = c["path"].text();
                let old_text = c["oldText"].text();
                let new_text = c["newText"].text();
                // ACP distinguishes a missing original from an empty file.
                // An empty replacement is still a file.
                let has_old = c["oldText"].exists();
                let mut diff = crate::stream::diff::Diff::new(
                    &self.dir,
                    has_old.then_some(path),
                    Some(path),
                    256 * 1024,
                );
                diff.compare(old_text, new_text);
                let part = if has_old { diff.text() } else { diff.named() };
                if !part.is_empty() {
                    if !t.patch.is_empty() {
                        t.patch.push('\n');
                    }
                    t.patch.push_str(&part);
                }
                if t.patch.len() > 1024 * 1024 {
                    t.patch.clear();
                    break;
                }
            }
            self.caps.diff |= !t.patch.is_empty()
        }
        let progress = &mut out.state().progress;
        match t.status.as_str() {
            "Tamamlandı" | "Hata" | "Durduruldu" => {
                progress.done(&t.id, t.status != "Tamamlandı", None, None)
            }
            _ => progress.start(&t.id, t.label()),
        }
        changed |= before != outline(t);
        self.caps.tools = true;
        self.show(id, !changed, out)
    }
    fn update(&mut self, u: &Value<'_>, prompt: bool, replay: bool, out: &mut dyn Sink) {
        match u["sessionUpdate"].text() {
            "subagent_update" if prompt && !replay => {
                out.state().progress.agents.acp(u);
                out.agents();
            }
            // ACP marks this payload as internal. Only expose the phase.
            "agent_thought_chunk" if prompt && !replay => {
                out.state().progress.thinking();
                out.refresh()
            }
            "agent_message_chunk" | "user_message_chunk"
                if u["content"]["type"].text() == "text" =>
            {
                let text = crate::model::safe(u["content"]["text"].text());
                let user = u["sessionUpdate"].text() == "user_message_chunk";
                if user {
                    self.pieces = Default::default()
                }
                if replay {
                    let text = if user {
                        crate::persona::bare(text)
                    } else {
                        self.pieces.next(&text).into_owned()
                    };
                    if !text.is_empty() {
                        out.event(Event::History(user, text))
                    }
                } else if prompt && !user {
                    out.state().progress.phase = "Yanıt yazılıyor".into();
                    out.push(&self.pieces.next(&text))
                }
            }
            "tool_call" if replay => self.pieces.split(),
            "tool_call" | "tool_call_update" if prompt => {
                if !self.tools.contains_key(u["toolCallId"].text()) {
                    self.pieces.split()
                }
                self.tool(u, out);
                self.peek_transcript_usage(out)
            }
            "plan" if prompt && !replay => {
                let steps = crate::progress::plan(u["entries"].items(), "content");
                out.event(Event::Plan(steps))
            }
            "available_commands_update" => {
                out.event(Event::Commands(CommandInfo::list(&u["availableCommands"])))
            }
            "session_info_update" if !u["title"].text().is_empty() => {
                self.title = title(u["title"].text())
            }
            "config_option_update" | "current_mode_update" => {
                self.options(u);
                self.publish(out)
            }
            "usage_update" if prompt => {
                let h = out.state();
                if let Some(n) = u["used"].number() {
                    self.caps.context = true;
                    h.measured = Some(time::now());
                    h.context = Some(n)
                }
                if let Some(n) = u["size"].number() {
                    h.capacity = Some(n).filter(|&n| n > 0)
                }
                if let Some(t) = usage(u) {
                    self.apply_live_usage(t, out);
                }
                out.refresh()
            }
            _ => {}
        }
    }
}
fn usage(v: &Value<'_>) -> Option<Tokens> {
    let input = v["inputTokens"].number::<u64>();
    let output = v["outputTokens"].number::<u64>();
    let total = v["totalTokens"].number::<u64>();
    let read = v["cachedReadTokens"].number().unwrap_or_default();
    Some(Tokens {
        total: total.or_else(|| Some(input?.saturating_add(output?)))?,
        input: input.unwrap_or_default(),
        output: output.unwrap_or_default(),
        read,
        write: 0,
    })
}
impl Drop for Client {
    fn drop(&mut self) {
        self.save_late_title();
        if !self.closed && !self.remote.is_empty() && self.caps.close {
            let _=self.pipe.send(&format!(r#"{{"jsonrpc":"2.0","id":{},"method":"session/close","params":{{"sessionId":{}}}}}"#,self.next+1,quote(&self.remote)));
        }
    }
}
