//! One persistent JSON-RPC peer per foreground chat. Requests in the two directions
//! have independent ID spaces. No filesystem or terminal capabilities are advertised.
mod detail;
mod ledger;
mod left;
mod options;
mod own;
mod permission;
mod question;
#[cfg(test)]
pub(crate) use permission::asked;
#[cfg(all(test, unix))]
mod tests;
use crate::{
    chat::Chat,
    connection::{Capabilities, Profile},
    failure::{self, Failure},
    json::{self, Value, quote},
    mode::Mode,
    model::{Provider, Tokens, clean, title},
    picture::{self, Picture},
    quiet, refusal,
    registry::{self, Entry},
    stream::{CommandInfo, Event, OptionList, Settings, Sink, Steering, Tool, pieces::Pieces},
    subscription::Pipe,
    system, takeover, time,
};
pub(crate) use detail::COMMAND;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Mutex, mpsc::RecvTimeoutError},
    thread,
    time::{Duration, Instant, SystemTime},
};
type Result<T> = std::result::Result<T, String>;
pub(crate) const BAD: &str = "Geçersiz ACP JSON-RPC iletisi.";
pub(crate) const TIMEOUT: &str = "Zaman aşımı. Programı ve bağlantıyı denetle.";
pub(crate) const EOF: &str =
    "ACP bağlantısı kapandı. Gönderim durumunu denetle. Otomatik tekrar yapılmadı.";
const INIT: &str = concat!(
    r#"{"protocolVersion":1,"clientCapabilities":{"subagents":{}},"clientInfo":{"name":"huddlemux","version":""#,
    env!("CARGO_PKG_VERSION"),
    r#""}}"#
);
/// Stands for the end of a prompt that the next one takes over.
const JOINED: &[u8] = br#"{"result":{"stopReason":"end_turn"}}"#;
const STOPPED: &str = "Durduruldu. Yapılan dosya değişiklikleri korunur.";
/// So many steps of a turn are followed at once.
const STEPS: usize = 128;
/// Longer files are not searched for the place of a change.
const SEARCHED: u64 = 2 * 1024 * 1024;

fn works(t: &Tool) -> bool {
    matches!(&*t.status, "Çalışıyor" | "İzin bekliyor" | "İzin verildi")
}
/// How many lines stand above a change. Some agents send only the passage, before or after
/// it is written. Nothing when it stands there twice, or is the whole file.
fn place(dir: &Path, path: &str, old: &str, new: &str) -> u64 {
    if old.is_empty() || crate::stream::diff::name(dir, path).is_none() {
        return 0;
    }
    let file = dir.join(path);
    let fits = |m: std::fs::Metadata| m.is_file() && m.len() <= SEARCHED;
    if !file.symlink_metadata().is_ok_and(fits) {
        return 0;
    }
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let once = |part: &str| {
        let mut found = text.match_indices(part).map(|(at, _)| at);
        found.next().filter(|_| found.next().is_none())
    };
    let at = once(old).or_else(|| Some(new).filter(|n| !n.is_empty()).and_then(once));
    at.map_or(0, |at| text[..at].matches('\n').count() as u64)
}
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
    cmd.args(args);
    answer_of(cmd, only_stdout, Duration::from_secs(6))
}
/// What a program says that ends by itself in this time.
pub(crate) fn answer_of(
    mut cmd: std::process::Command,
    only_stdout: bool,
    limit: Duration,
) -> Result<String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = quiet::spawn(&mut cmd, false, true).map_err(|e| e.to_string())?;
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
        if start.elapsed() > limit {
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
    /// agy takes it into a turn that waits for a command. A cancel would stop the command.
    Joining(String),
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
    /// Their names, the oldest first.
    order: VecDeque<String>,
    live: detail::Live,
    pending: HashMap<u64, permission::Pending>,
    seen: HashSet<String>,
    pieces: Pieces,
    usage: Option<Tokens>,
    /// Stats snapshot at the start of the current turn so live updates never double-count.
    base_stats: Option<crate::index::Stats>,
    ledger: ledger::Ledger,
    /// Throttle for peeking Antigravity's on-disk transcript for live token/context usage.
    last_peek: Option<Instant>,
    steered: Option<Direction>,
    closed: bool,
    /// The user gave it full access: Ortak agrees to every step without a card.
    free: bool,
    /// A step was turned down, and nothing has come from the agent since.
    down: bool,
    /// The mode that was picked while it answered.
    picked: Option<Mode>,
    /// What the user has told all assistants, until it went along with a message.
    words: Option<String>,
    own: own::Own,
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
            order: VecDeque::new(),
            live: Default::default(),
            pending: HashMap::new(),
            seen: HashSet::new(),
            pieces: Default::default(),
            usage: None,
            base_stats: None,
            ledger: Default::default(),
            last_peek: None,
            steered: None,
            closed: false,
            free: false,
            down: false,
            picked: None,
            words: None,
            own: Default::default(),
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
    fn cancel(&mut self) -> Result<()> {
        self.pipe.send(&format!(
            r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":{}}}}}"#,
            quote(&self.remote)
        ))
    }
    /// What the user has chosen since the last look: another mode, or an answer to a card.
    fn decide(&mut self, out: &mut dyn Sink) -> Result<()> {
        if let Some(mode) = out.take_mode() {
            self.picked = Some(mode);
            self.free = mode == Mode::Full;
            self.let_go(out)?
        }
        self.settle(out)
    }
    fn settle(&mut self, out: &mut dyn Sink) -> Result<()> {
        if !self.pending.is_empty() {
            while let Some((k, answer)) = out.decision() {
                self.answer(k, Some(answer), out)?
            }
            if let Some((&k, _)) = self.pending.iter().find(|(_, v)| v.late(out)) {
                self.answer(k, None, out)?
            }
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
            if prompt {
                self.peek_transcript(out)
            }
            if out.cancelled() && !cancelling {
                if !prompt {
                    return Err("Durduruldu.".into());
                }
                self.cancel()?;
                self.cancel_permissions(out)?;
                cancelling = true;
                deadline = Instant::now() + Duration::from_secs(3);
            }
            if prompt && !cancelling {
                let waits = self.ledger.left.awaited();
                if heard.elapsed() > crate::patience::limit(&out.state().progress, waits) {
                    self.closed = true;
                    return Err(crate::patience::SILENT.into());
                }
            } else if Instant::now() > deadline {
                self.closed = true;
                return Err(TIMEOUT.into());
            }
            if prompt && !cancelling && self.steered.is_none() && self.pending.is_empty() {
                let joins = self.only_waits();
                let busy = match self.ledger.left.awaited() {
                    true => !joins,
                    false => self.tools.values().any(works),
                };
                if !busy && let Some(dir) = out.take_direction() {
                    if joins {
                        self.steered = Some(Direction::Joining(dir));
                        return Ok(JOINED.into());
                    }
                    self.steered = Some(Direction::Cancelling(dir));
                    self.cancel()?;
                    self.cancel_permissions(out)?;
                    cancelling = true;
                    deadline = Instant::now() + Duration::from_secs(5);
                }
            }
            if prompt {
                self.decide(out)?
            } else {
                self.settle(out)?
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
                    if !prompt && !replay && agent_step(update) {
                        // It speaks by itself while the user changes a setting.
                        self.own.keep(line.clone(), true)
                    } else {
                        self.update(update, prompt, replay && history, out)
                    }
                }
                continue;
            }
            if v["id"].number::<u64>() != Some(id) {
                continue;
            }
            self.cancel_permissions(out)?;
            if v["error"].exists() {
                let error = &v["error"];
                failure::tell(Failure::agent(error), &failure::words(error), out);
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
    /// What Antigravity has written about the tokens of this turn, for an answer that comes
    /// without a report about them.
    fn turn_transcript_usage(&mut self) -> Option<Tokens> {
        let path = self.transcript()?;
        while self.ledger.read(&path) {}
        self.ledger.sum()
    }
    fn transcript(&self) -> Option<PathBuf> {
        if self.profile != Profile::Antigravity || self.remote.is_empty() {
            return None;
        }
        #[cfg(test)]
        if let Some(own) = Some(self.dir.join("transcript.jsonl")).filter(|p| p.is_file()) {
            return Some(own);
        }
        crate::chat::antigravity_transcript(&self.remote)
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
    /// Agents often name a chat after their answer, when nobody reads any more.
    /// Takes the name from what has come in since then.
    fn save_late_title(&mut self) {
        let mut name = std::mem::take(&mut self.own.title);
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
        limit: Option<String>,
        out: &mut dyn Sink,
    ) -> Result<()> {
        if self.closed {
            return Err(EOF.into());
        }
        // A command of the agent stands alone. The first real message brings the words.
        let words = self.words.take_if(|_| !text.trim_start().starts_with('/'));
        // agy ACP has no switch for sub-agents. Keep the preference separate from user text.
        let profile = self.profile;
        let request = |text: &str, pictures: &[Picture], words: Option<String>| {
            let mut words = words;
            if profile == Profile::Antigravity
                && !text.trim_start().starts_with('/')
                && let Some(note) = &limit
            {
                match &mut words {
                    Some(s) => {
                        s.push('\n');
                        s.push_str(note);
                    }
                    None => words = Some(note.clone()),
                }
            }
            picture::acp(text, pictures, words.as_deref())
        };
        let mut prompt = request(text, pictures, words)?;
        let line = loop {
            self.tools.clear();
            self.order.clear();
            self.pieces = Default::default();
            self.base_stats = Some(out.state().stats);
            self.usage = None;
            self.down = false;
            let log = self.transcript();
            self.ledger.next_turn(log.as_deref());
            out.state().progress.phase = "Yanıt bekleniyor".into();
            self.catch_up(out);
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
                    // The turn goes on, and so does what it waits for.
                    Direction::Joining(text) if saved.is_ok() => {
                        prompt = request(&text, &[], None)
                            .inspect_err(|_| out.steering(Steering::Unconfirmed))?;
                        self.steered = Some(Direction::AwaitingReceipt);
                        self.ledger.left.told();
                        continue;
                    }
                    Direction::Cancelling(text)
                        if matches!(stop, "cancelled" | "end_turn")
                            && saved.is_ok()
                            && !self.closed
                            && !out.cancelled() =>
                    {
                        prompt = request(&text, &[], None)
                            .inspect_err(|_| out.steering(Steering::Unconfirmed))?;
                        self.steered = Some(Direction::AwaitingReceipt);
                        self.left_after_turn(out);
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
        self.left_after_turn(out);
        let r = &json::parse(&line).ok_or(BAD)?["result"];
        let status = match r["stopReason"].text() {
            "end_turn" => "Tamamlandı",
            "cancelled" => STOPPED,
            "max_tokens" => "Token sınırına ulaşıldı.",
            "max_turn_requests" => "Tur istek sınırına ulaşıldı.",
            "refusal" => "Asistan isteği reddetti.",
            _ => return Err(BAD.into()),
        };
        if self.down && status == "Tamamlandı" {
            out.event(Event::Notice(refusal::ENDED.into()))
        }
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

    /// Whether a step can be followed. The oldest one that is over makes room for a new one:
    /// a card must show the latest change, however long the turn is.
    fn room(&mut self, id: &str) -> bool {
        if self.tools.contains_key(id) {
            return true;
        }
        if self.tools.len() >= STEPS {
            let over = |id: &String| !self.tools.get(id).is_some_and(works);
            let Some(old) = self.order.iter().position(over) else {
                return false;
            };
            if let Some(id) = self.order.remove(old) {
                self.tools.remove(&id);
            }
        }
        self.order.push_back(id.into());
        true
    }
    fn tool(&mut self, u: &Value<'_>, out: &mut dyn Sink) {
        let id = u["toolCallId"].text();
        if id.is_empty() || !self.room(id) {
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
            // agy tells a step that was turned down as one that goes on and then fails.
            let refused = t.status == "Reddedildi";
            t.status = match u["status"].text() {
                "completed" => "Tamamlandı",
                _ if refused => "Reddedildi",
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
                let before = place(&self.dir, path, old_text, new_text);
                diff.compare(before, old_text, new_text);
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
            "Tamamlandı" | "Hata" | "Durduruldu" | "Reddedildi" => {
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
                    self.down = false;
                    out.state().progress.phase = "Yanıt yazılıyor".into();
                    out.push(&self.pieces.next(&text))
                }
            }
            "tool_call" if replay => self.pieces.split(),
            "tool_call" | "tool_call_update" if prompt => {
                if !self.tools.contains_key(u["toolCallId"].text()) {
                    self.down = false;
                    self.pieces.split()
                }
                if let Some(questions) = question::asked(u) {
                    out.event(Event::Standing(questions))
                }
                self.tool(u, out);
                self.peek_transcript(out)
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
            // Between two prompts too: the lines come in their order, so the newest one counts.
            own::USE => {
                let h = out.state();
                if let Some(n) = u["used"].number() {
                    self.caps.context = true;
                    h.measured = Some(time::now());
                    h.context = Some(n)
                }
                if let Some(n) = u["size"].number() {
                    h.capacity = Some(n).filter(|&n| n > 0)
                }
                if prompt && let Some(t) = usage(u) {
                    self.apply_live_usage(t, out);
                }
                out.refresh()
            }
            _ => {}
        }
    }
}
fn usage(v: &Value<'_>) -> Option<Tokens> {
    let count = |name: &str| v[name].number::<u64>();
    let (input, output, total) = (
        count("inputTokens"),
        count("outputTokens"),
        count("totalTokens"),
    );
    let read = count("cachedReadTokens").unwrap_or_default();
    let write = count("cachedWriteTokens").unwrap_or_default();
    let said = input
        .unwrap_or_default()
        .saturating_add(output.unwrap_or_default());
    // agy and others tell the cached ones beside the input. Here they are a part of it.
    let cached = read.saturating_add(write);
    let beside = total.is_none_or(|total| total >= said.saturating_add(cached));
    let input = input.map(|n| n.saturating_add(if beside { cached } else { 0 }));
    Some(Tokens {
        total: total.or_else(|| Some(input?.saturating_add(output?)))?,
        input: input.unwrap_or_default(),
        output: output.unwrap_or_default(),
        read,
        write,
        hour: 0,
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
