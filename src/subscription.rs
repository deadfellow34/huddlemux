//! A single stdio protocol connection per active subscription chat. The terminal
//! always belongs to Ortak; no provider UI inherits stdin, stdout or stderr.
use crate::{
    agents::Roster,
    chat::Chat,
    chores::{self, Chores},
    failure::{Failure, Kind},
    foreign, fork,
    json::{self, Value, quote},
    mode::Mode,
    model::{Provider, Tokens, clean, safe, safe_id},
    patience, persona,
    picture::{self, Picture},
    progress::Detail,
    quiet::{self, Child},
    quota::Quota,
    rules::Rules,
    stream::{CommandInfo, Event, Sink, pieces::Pieces},
};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    process::Stdio,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

mod ahead;
mod claude;
mod claude_ask;
mod claude_full;
mod claude_live;
mod claude_mode;
mod claude_patch;
pub(crate) mod claude_plan;
mod claude_steer;
pub(crate) mod claude_steps;
mod claude_usage;
mod codex_ask;
mod codex_commands;
mod codex_compact;
mod codex_mode;
mod codex_plan;
pub(crate) mod codex_steps;
mod codex_stop;
mod edits;
mod in_force;
mod questions;
mod steer;
pub(crate) mod trace;
#[cfg(test)]
pub(crate) mod window;
use claude_ask::End;
pub(crate) use codex_compact::told as summary_told;
pub use codex_compact::{UNSUMMED, unsummed};
pub(crate) use codex_stop::Winding;
#[cfg(all(test, unix))]
pub(crate) use codex_stop::tests::scripted;
use trace::Past;

const STOPPED: &str = "İstek durduruldu.";
/// So long one look between two turns reads. An assistant whose lines nobody takes stands
/// still, and all of its sub-agents with it.
const DRAIN: Duration = Duration::from_millis(60);
/// The reader hands over a few lines at a time and needs a moment for the next ones.
const REFILL: Duration = Duration::from_millis(2);
/// A turn that Claude Code began by itself and never ended is forgotten after this.
const UNENDED: Duration = Duration::from_secs(30 * 60);
pub(crate) const CLOSED: &str = "Abonelik bağlantısı kapandı.";
pub(crate) const TIMEOUT: &str = "Abonelik bağlantısı zaman aşımına uğradı.";
const UNPROVEN: &str = "Claude aboneliği doğrulanamadı. API’ye geçilmedi.";
pub(crate) const ENDED: &str = concat!(
    "Abonelik süreci sonlandı. Oturum açma durumunu, ",
    "CLI sürümünü ve proje ayarlarını kontrol et."
);
/// Claude Code said that it failed before it had a session, and not why.
pub(crate) const UNBEGUN: &str = "Claude oturumu başlamadı.";
/// What Claude Code says about a turn that failed. Some kinds of trouble only stand in a list
/// beside the empty result.
fn reason(v: &Value<'_>) -> String {
    let errors = v["errors"].items().iter().map(Value::text);
    let words: Vec<_> = std::iter::once(v["result"].text())
        .chain(errors)
        .map(str::trim)
        .filter(|words| !words.is_empty())
        .take(4)
        .collect();
    clean(&words.join(" · ")).chars().take(2000).collect()
}
#[test]
fn a_failed_claude_turn_says_why() {
    let told = |v: &str| reason(&json::parse(v.as_bytes()).unwrap());
    let gone = r#"{"subtype":"error_during_execution","errors":["No conversation found with session ID: x",""]}"#;
    assert_eq!(told(gone), "No conversation found with session ID: x");
    assert_eq!(told(r#"{"result":"Login expired"}"#), "Login expired");
}
fn claude_window(usage: &Value<'_>, model: &str) -> Option<u64> {
    fn normalized(s: &str) -> &str {
        s.get(s.len().saturating_sub(4)..)
            .filter(|x| x.eq_ignore_ascii_case("[1m]"))
            .map_or(s, |_| &s[..s.len() - 4])
    }
    let Value::Object(fields) = usage else {
        return None;
    };
    let mut matches = fields
        .iter()
        .filter(|(id, _)| normalized(id) == normalized(model));
    let (_, candidate) = matches.next()?;
    let key = if usage[model].exists() {
        &usage[model]
    } else if matches.next().is_none() {
        candidate
    } else {
        return None;
    };
    key["contextWindow"].number::<u64>().filter(|n| *n > 0)
}
/// Hands a remark over unless the user chose to see no summaries.
fn remark(reply: &mut dyn Sink, text: &str) {
    if reply.state().progress.level != Detail::Low {
        reply.event(Event::Remark(safe(text)))
    }
}
use crate::stream::Steering;

#[derive(Default)]
struct Direction {
    serial: u32,
    waiting: Option<String>,
}
impl Direction {
    fn poll(
        &mut self,
        pipe: &mut Pipe,
        sink: &mut dyn Sink,
        thread: &str,
        turn: &str,
    ) -> Result<(), String> {
        if !pipe.offers.steer || turn.is_empty() || self.waiting.is_some() || thread.is_empty() {
            return Ok(());
        }
        let Some((text, pictures)) = sink.take_direction_with_pictures() else {
            return Ok(());
        };
        // A file may have changed in the queue. Leave the entire instruction
        // with the sender and keep the running turn alive if it cannot go.
        let input = crate::queue::validate(&text)
            .and_then(|()| picture::again(&pictures))
            .and_then(|pictures| picture::codex(&text, &pictures));
        let Ok(input) = input else {
            sink.steering(Steering::Unconfirmed);
            return Ok(());
        };
        self.serial += 1;
        let id = format!("huddlemux-steer-{}-{}", turn, self.serial);
        pipe.send(&format!(
            r#"{{"method":"turn/steer","id":{},"params":{{"threadId":{},"expectedTurnId":{},"input":{input}}}}}"#,
            quote(&id),
            quote(thread),
            quote(turn)
        ))?;
        self.waiting = Some(id);
        Ok(())
    }
    fn acknowledge(&mut self, line: &Value<'_>, turn: &str) -> Option<Steering> {
        if self.waiting.as_deref() != Some(line["id"].text()) || line["method"].exists() {
            return None;
        }
        self.waiting = None;
        Some(
            if !line["error"].exists()
                && !turn.is_empty()
                && line["result"]["turnId"].text() == turn
            {
                Steering::Accepted
            } else {
                Steering::Unconfirmed
            },
        )
    }
}
pub(crate) struct Pipe {
    offers: steer::Offers,
    /// Claude Code tells its quota beside a turn.
    usage: bool,
    probe: Option<(crate::discovery::LaunchSpec, std::path::PathBuf)>,
    account: Option<u64>,
    child: Child,
    /// The child leads a group of its own, and all of it ends with this pipe.
    #[cfg(unix)]
    leads: bool,
    #[cfg(windows)]
    _tree: Option<crate::process_tree::Tree>,
    input: Option<Box<dyn Write + Send>>,
    pub(crate) lines: Receiver<Result<Vec<u8>, String>>,
    ahead: ahead::Ahead,
    serial: u32,
    /// Whose rules for commands count.
    dir: std::path::PathBuf,
}
impl Pipe {
    /// A deny rule of the user stands in the command that this input runs.
    fn refuses(&self, input: &crate::json::Value<'_>) -> bool {
        Rules::for_project(&self.dir).refuses_input(input)
    }
    fn spawn(chat: &Chat, check: bool, more: &[&str]) -> Result<Self, String> {
        let spec = crate::discovery::resolve(chat.connection.provider(), &chat.cwd)?;
        Self::start(spec, chat, check, more)
    }
    pub(crate) fn start(
        spec: crate::discovery::LaunchSpec,
        chat: &Chat,
        check: bool,
        more: &[&str],
    ) -> Result<Self, String> {
        let mut cmd = spec.command(&chat.cwd)?;
        let provider = chat.connection.provider();
        if !check
            && !chat.background
            && chat.connection == crate::connection::Connection::Codex
            && let Some(window) = chat.requested_window
        {
            cmd.arg("-c").arg(format!("model_context_window={window}"));
        }
        if !check
            && !chat.background
            && let Some(limit) = chat.subagent_limit
        {
            match chat.connection {
                crate::connection::Connection::Codex => {
                    cmd.arg("-c")
                        .arg(format!("agents.max_concurrent_threads_per_session={limit}"));
                }
                crate::connection::Connection::Claude => {
                    cmd.env("CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS", limit.to_string());
                }
                _ => {}
            }
        }
        let memory = (!check).then(|| persona::memory(&persona::of(chat), provider));
        let memory = memory.flatten();
        match provider {
            Provider::Acp(_) => return Err("ACP bağlantısı gerekli.".into()),
            Provider::Codex => {
                if let Some(profile) = &chat.native {
                    cmd.arg("--profile").arg(profile);
                }
                if let Some(on) = memory {
                    cmd.args(["-c", &format!("features.memories={on}")]);
                }
                cmd.args(["app-server", "--listen", "stdio://"]);
            }
            Provider::Claude => {
                cmd.args([
                    "--print",
                    "--verbose",
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--include-partial-messages",
                    "--permission-prompts",
                    "host",
                    "--permission-prompt-tool",
                    "stdio",
                ]);
                let deny = Rules::for_project(&chat.cwd).for_claude();
                if let Some(settings) = claude::settings(chat, memory, &deny, check) {
                    cmd.args(["--settings", &settings]);
                }
                if chat.background {
                    cmd.env(foreign::AS_WRITTEN.0, foreign::AS_WRITTEN.1);
                    cmd.args([
                        "--safe-mode",
                        "--strict-mcp-config",
                        "--permission-mode",
                        "dontAsk",
                        "--tools",
                        "Read,Glob,Grep",
                        "--disable-slash-commands",
                    ]);
                }
                cmd.args(more);
                if check {
                    cmd.arg("--no-session-persistence");
                }
                if let Some(id) = &chat.id {
                    cmd.arg("--resume").arg(id);
                } else if let Some(from) = chat.fork.as_ref().filter(|_| !check) {
                    cmd.args(fork::flags(from, &spec, chat)?);
                }
                if let Some(agent) = &chat.native {
                    cmd.arg("--agent").arg(agent);
                }
                if let Some(effort) = claude::effort(chat) {
                    cmd.arg("--effort").arg(effort);
                }
                if let Some(model) = &chat.model {
                    cmd.arg("--model").arg(model);
                }
            }
        }
        // A worker takes everything along that its task started. The proof of a sign-in for a
        // task runs in the app itself.
        #[cfg(unix)]
        let leads = check && chat.background;
        #[cfg(unix)]
        if leads {
            std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        }
        // A chat may have to open a browser for its sign-in. A check has nothing to show.
        let child = if check {
            quiet::spawn(&mut cmd, true, false)
        } else {
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map(Child::from)
        };
        let child = child.map_err(|e| {
            format!(
                "{} abonelik bağlantısı başlatılamadı. {e}",
                chat.connection.provider()
            )
        })?;
        let mut pipe = Self::from_child(child)?;
        pipe.dir = chat.cwd.clone();
        #[cfg(unix)]
        {
            pipe.leads = leads;
        }
        if !check && !chat.background && chat.connection.provider() == Provider::Codex {
            pipe.probe = Some((spec, chat.cwd.clone()));
        }
        Ok(pipe)
    }
    pub(crate) fn from_child(child: impl Into<Child>) -> Result<Self, String> {
        let mut child = child.into();
        let input = child.input();
        let output = child.output().ok_or("Arka plan çıkışı alınamadı.")?;
        let (tx, lines) = mpsc::sync_channel(4);
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                match reader
                    .by_ref()
                    .take(16 * 1024 * 1024 + 1)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) => break,
                    Ok(n) if n <= 16 * 1024 * 1024 => {
                        if tx.send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    _ => {
                        let _ = tx.send(Err("Arka plan yanıtı okunamadı veya çok büyük.".into()));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            #[cfg(windows)]
            _tree: crate::process_tree::Tree::attach(&child),
            #[cfg(unix)]
            leads: false,
            offers: Default::default(),
            usage: false,
            probe: None,
            account: None,
            child,
            input,
            lines,
            ahead: Default::default(),
            serial: 0,
            dir: Default::default(),
        })
    }
    pub(crate) fn send(&mut self, line: &str) -> Result<(), String> {
        let input = self.input.as_mut().ok_or("Abonelik süreci kapandı.")?;
        writeln!(input, "{line}")
            .and_then(|_| input.flush())
            .map_err(|_| CLOSED.into())
    }
    fn read(
        &mut self,
        reply: Option<&mut (dyn Sink + '_)>,
        timeout: u64,
    ) -> Result<Vec<u8>, String> {
        self.read_poll(reply, Some(timeout), |_, _| Ok(()))
    }
    fn read_poll(
        &mut self,
        mut reply: Option<&mut (dyn Sink + '_)>,
        // None: a turn, which may be silent for as long as `patience` says.
        timeout: Option<u64>,
        mut poll: impl FnMut(&mut Pipe, &mut dyn Sink) -> Result<(), String>,
    ) -> Result<Vec<u8>, String> {
        let start = std::time::Instant::now();
        loop {
            let limit = match (timeout, reply.as_deref_mut()) {
                (None, Some(out)) => patience::limit(&out.state().progress, false),
                (timeout, _) => Duration::from_secs(timeout.unwrap_or(600)),
            };
            if let Some(out) = reply.as_deref_mut() {
                out.refresh();
                if out.cancelled() {
                    return Err(STOPPED.into());
                }
                poll(self, out)?;
            }
            let interval = if reply.is_some() {
                Duration::from_millis(24)
            } else {
                limit
            };
            match self.next(interval) {
                Ok(r) => return r,
                Err(mpsc::RecvTimeoutError::Timeout) if start.elapsed() < limit => {
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Timeout) if timeout.is_none() => {
                    return Err(patience::SILENT.into());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(TIMEOUT.into());
                }
                Err(_) => return Err(ENDED.into()),
            }
        }
    }
}
impl Pipe {
    /// The program is gone, and with it all that it had begun.
    pub(crate) fn ended(&mut self) -> bool {
        self.child.try_wait().is_ok_and(|status| status.is_some())
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        drop(self.input.take());
        for _ in 0..25 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        #[cfg(unix)]
        if self.leads {
            unsafe extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            // SAFETY: the child is not reaped yet and leads a group of its own.
            unsafe {
                kill(-(self.child.id() as i32), 9);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn rpc(
    pipe: &mut Pipe,
    id: u32,
    method: &str,
    params: &str,
    mut reply: Option<&mut (dyn Sink + '_)>,
) -> Result<Vec<u8>, String> {
    let deadline = std::time::Instant::now();
    pipe.send(&format!(
        r#"{{"method":"{method}","id":{id},"params":{params}}}"#
    ))?;
    loop {
        let wait = if reply.is_none() { 6 } else { 90 };
        if deadline.elapsed().as_secs() >= wait {
            return Err(TIMEOUT.into());
        }
        let line = pipe.read(
            reply.as_deref_mut(),
            wait - deadline.elapsed().as_secs().min(wait),
        )?;
        let Some(v) = json::parse(&line) else {
            continue;
        };
        if v["method"].exists() && v["id"].exists() {
            codex_ask::control(pipe, &v, None, None)?;
            continue;
        }
        if v["id"].number::<u32>() != Some(id) {
            continue;
        }
        if v["error"].exists() {
            if let Some(s) = reply.as_deref_mut() {
                s.event(Event::Failure(Failure::provider(&v["error"])));
            }
            return Err(format!(
                "Codex {method} başarısız. {}",
                clean(v["error"]["message"].text())
            ));
        }
        return Ok(line);
    }
}

fn empty_limits(v: &Value<'_>) -> bool {
    matches!(&v["rateLimitsByLimitId"],Value::Object(items) if items.is_empty())
        && !v["rateLimits"].exists()
}
/// Asks the program of a subscription what is left. This sends no message.
pub(crate) fn limits(chat: &Chat) -> Result<Vec<crate::allowance::Card>, String> {
    let mut pipe = Pipe::spawn(chat, true, &[])?;
    if chat.connection.provider() == Provider::Claude {
        return claude_usage::ask(&mut pipe);
    }
    codex_account(&mut pipe, false, None)?;
    let line = rpc(&mut pipe, 3, "account/rateLimits/read", "{}", None)?;
    let v = json::parse(&line).ok_or("Yanıt okunamadı.")?;
    let mut cards = crate::allowance::codex(&v["result"], crate::time::now());
    if cards.is_empty() && !empty_limits(&v["result"]) {
        return Err("Kota yanıtı okunamadı.".into());
    }
    for c in &mut cards {
        c.account = c.account.or(pipe.account);
        c.complete = true;
    }
    Ok(cards)
}
pub fn check(chat: &Chat) -> Result<(), String> {
    signed_in(Pipe::spawn(chat, true, &[])?, chat, None)
}
/// `reply` can end the wait.
pub(crate) fn signed_in(
    mut pipe: Pipe,
    chat: &Chat,
    reply: Option<&mut (dyn Sink + '_)>,
) -> Result<(), String> {
    match chat.connection.provider() {
        Provider::Acp(_) => Err("ACP bağlantısı gerekli.".into()),
        Provider::Codex => codex_account(&mut pipe, false, reply),
        Provider::Claude => claude_start(&mut pipe, None, reply),
    }
}

// An authenticated process without an account identifier can correlate
// its own events only. Never reuse its identity for another process or cache.
fn authenticated(account: &Value<'_>) -> Option<u64> {
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    Some(crate::allowance::account(account).unwrap_or_else(|| {
        crate::cache::hash((
            "pipe",
            SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ))
    }))
}
fn codex_account(
    pipe: &mut Pipe,
    chats: bool,
    mut reply: Option<&mut (dyn Sink + '_)>,
) -> Result<(), String> {
    // Plan mode and the user's own permission profiles need this. The lists of
    // messages and requests are the same with it.
    let more = r#","capabilities":{"experimentalApi":true}"#;
    let init = format!(
        r#"{{"clientInfo":{{"name":"huddlemux","title":"Huddlemux","version":"{}"}}{}}}"#,
        env!("CARGO_PKG_VERSION"),
        if chats { more } else { "" }
    );
    let hello = rpc(pipe, 1, "initialize", &init, reply.as_deref_mut())?;
    if let (Some((spec, cwd)), Some(v)) = (pipe.probe.take(), json::parse(&hello)) {
        let stop = || reply.as_deref().is_some_and(|out| out.cancelled());
        pipe.offers = steer::offers(&v["result"], &spec, &cwd, &stop)
    }
    pipe.send(r#"{"method":"initialized"}"#)?;
    let line = rpc(pipe, 2, "account/read", r#"{"refreshToken":false}"#, reply)?;
    let v = json::parse(&line).ok_or("Hesap bilgisi okunamadı.")?;
    if !matches!(
        v["result"]["account"]["type"].text(),
        "chatgpt" | "chatgptAuthTokens"
    ) {
        return Err(
            "ChatGPT oturumu doğrulanamadı. Abonelik modunda API anahtarı kullanılmaz.".into(),
        );
    }
    pipe.account = authenticated(&v["result"]["account"]);
    Ok(())
}
fn codex_start(
    pipe: &mut Pipe,
    chat: &Chat,
    past: Past,
    reply: &mut (dyn Sink + '_),
) -> Result<(String, codex_mode::Modes), String> {
    codex_account(pipe, !chat.background, Some(reply))?;
    let mut fields = vec![
        format!(r#""cwd":{}"#, quote(&chat.cwd.to_string_lossy())),
        r#""modelProvider":"openai""#.to_owned(),
        if chat.background {
            r#""approvalPolicy":"never""#.to_owned()
        } else {
            r#""approvalPolicy":"on-request""#.to_owned()
        },
    ];
    if let Some(model) = &chat.model {
        fields.push(format!(r#""model":{}"#, quote(model)))
    }
    if chat.background {
        fields.push(r#""sandbox":"read-only""#.into());
    }
    if let Some(words) = persona::of(chat).words() {
        let words = codex_mode::beside_own(pipe, &chat.cwd, &words, reply)?;
        fields.push(format!(r#""developerInstructions":{}"#, quote(&words)));
    }
    let method = if let Some(id) = &chat.id {
        fields.push(format!(r#""threadId":{},"excludeTurns":true"#, quote(id)));
        if let Some(word) = past.word.as_ref().filter(|_| !chat.background) {
            let known = past.codex.is_some();
            fields.push(codex_mode::resume(pipe, &chat.cwd, word, known, reply)?)
        }
        "thread/resume"
    } else if let Some(from) = &chat.fork {
        fields.push(fork::fields(from, chat, pipe.offers.fork)?);
        if let Some(word) = past.word.as_ref().filter(|_| !chat.background) {
            fields.push(codex_mode::resume(pipe, &chat.cwd, word, false, reply)?)
        }
        "thread/fork"
    } else {
        "thread/start"
    };
    let line = rpc(
        pipe,
        3,
        method,
        &format!("{{{}}}", fields.join(",")),
        Some(reply),
    )?;
    let hud = reply.state();
    let v = json::parse(&line).ok_or("Codex oturumu okunamadı.")?;
    if !matches!(v["result"]["modelProvider"].text(), "" | "openai") {
        return Err("ChatGPT bağlantısı için OpenAI sağlayıcısı gerekli.".into());
    }
    let name = clean(v["result"]["model"].text());
    if !name.is_empty() {
        hud.model_changed(name)
    }
    if chat.effort.is_none() && !v["result"]["reasoningEffort"].text().is_empty() {
        hud.effort = clean(v["result"]["reasoningEffort"].text())
    }
    let id = v["result"]["thread"]["id"].text();
    if id.is_empty() {
        return Err("Codex oturum kimliği dönmedi.".into());
    }
    if let Some(from) = chat.fork.as_ref().filter(|_| chat.id.is_none()) {
        fork::proven(from, chat, &v["result"])?
    }
    Ok((id.into(), codex_mode::Modes::new(&v["result"], past)))
}

/// Whether this Codex can copy a thread up to one of its turns.
pub(crate) fn whole_turns(spec: &crate::discovery::LaunchSpec, cwd: &std::path::Path) -> bool {
    steer::schema(spec, cwd, &|| false).is_some_and(|offers| offers.fork)
}
/// `words`: what the user has told all assistants. Claude Code puts it behind its own
/// instructions, and keeps it with the chat.
fn claude_start(
    pipe: &mut Pipe,
    words: Option<&str>,
    mut reply: Option<&mut (dyn Sink + '_)>,
) -> Result<(), String> {
    let deadline = std::time::Instant::now();
    let words = words.map(|words| format!(r#","appendSystemPrompt":{}"#, quote(words)));
    pipe.send(&format!(
        r#"{{"type":"control_request","request_id":"huddlemux","request":{{"subtype":"initialize"{}}}}}"#,
        words.unwrap_or_default()
    ))?;
    loop {
        let wait = if reply.is_none() { 6 } else { 90 };
        if deadline.elapsed().as_secs() >= wait {
            return Err(TIMEOUT.into());
        }
        let line = pipe.read(
            reply.as_deref_mut(),
            wait - deadline.elapsed().as_secs().min(wait),
        )?;
        let Some(v) = json::parse(&line) else {
            continue;
        };
        if v["type"].text() == "control_request" {
            // A handshake or account check has no user turn to approve.
            claude_ask::control(pipe, &v, None)?;
            continue;
        }
        if v["type"].text() != "control_response"
            || v["response"]["request_id"].text() != "huddlemux"
        {
            continue;
        }
        let acct = &v["response"]["response"]["account"];
        let plan = acct["subscriptionType"].text().to_ascii_lowercase();
        if acct["apiProvider"].text() != "firstParty"
            || acct["apiKeySource"].exists()
            || plan.is_empty()
            || plan.contains("api")
            || plan.contains("console")
        {
            return Err(UNPROVEN.into());
        }
        pipe.account = authenticated(acct);
        let mut can = v["response"]["response"]["capabilities"].items().iter();
        pipe.usage = can.any(|name| name.text() == claude_usage::BESIDE);
        let commands = &v["response"]["response"]["commands"];
        if let (Some(out), Value::Array(_)) = (reply, commands) {
            out.event(Event::Commands(CommandInfo::list(commands)))
        }
        return Ok(());
    }
}

/// Whether a connection can take the next message of a chat.
pub(crate) enum Ready {
    Yes,
    /// Only a new process can do what the chat asks for now.
    Restart,
    /// Not with these settings, and why. The connection is still good.
    No(String),
}
/// A turn that Claude Code began by itself, between two messages.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Own {
    #[default]
    None,
    /// Its first words are kept for `listen`.
    Waits,
    /// Nobody hears it. It is read and left out until its end.
    Unheard,
}
/// The deny rules that only the process itself keeps, where it asks nobody.
fn denied(chat: &Chat) -> Vec<String> {
    match chat.connection.provider() {
        Provider::Claude if !chat.background => Rules::for_project(&chat.cwd).for_claude(),
        _ => Vec::new(),
    }
}
pub struct Backend {
    pub(crate) reported_diff: String,
    pipe: Pipe,
    pub id: Option<String>,
    provider: Provider,
    cwd: std::path::PathBuf,
    turn: u32,
    requested_window: Option<u64>,
    subagent_limit: Option<std::num::NonZeroU8>,
    effort: Option<String>,
    model: Option<String>,
    plan: claude_plan::Plan,
    modes: codex_mode::Modes,
    rights: claude_mode::Modes,
    mail: claude_steer::Mail,
    turns: codex_stop::Turns,
    commands: codex_commands::Commands,
    background: bool,
    pub(crate) chores: Chores,
    /// Somebody shows what Claude Code begins to say by itself between two turns.
    pub(crate) heeded: bool,
    own: Own,
    /// When the last line between two turns was read.
    quiet: Instant,
    /// The process has ended.
    gone: bool,
    /// The deny rules it was started with.
    deny: Vec<String>,
    /// The lock file of the session, for a mode that changes during a turn.
    pub(crate) lock: Option<std::sync::Arc<crate::system::Lock>>,
}
/// How a command that runs on is ended, or a sub-agent. Codex keeps a turn for each of
/// those; Claude Code knows them by the same names as its commands.
fn way(from: Running<'_>, crew: &Roster, id: &str) -> Option<chores::End> {
    let (provider, all, turns) = from;
    all.end(id).or_else(|| match provider {
        _ if !crew.works(id) => None,
        Provider::Claude => Some(chores::End::task(id)),
        Provider::Codex => turns.end(id),
        Provider::Acp(_) => None,
    })
}
/// What is known of the work on a connection.
type Running<'a> = (Provider, &'a Chores, &'a codex_stop::Turns);
fn end(way: Option<chores::End>, pipe: &mut Pipe) -> Result<(), String> {
    match way {
        Some(chores::End::Line(line)) => pipe.send(&line),
        Some(chores::End::Request(request)) => pipe.request(&request).map(drop),
        // It has ended by itself meanwhile.
        None => Ok(()),
    }
}
/// The same for what the user ends while a turn runs.
fn end_asked(from: Running<'_>, pipe: &mut Pipe, out: &mut dyn Sink) -> Result<(), String> {
    while let Some(id) = out.take_end() {
        end(way(from, &out.state().progress.agents, &id), pipe)?
    }
    Ok(())
}
impl Backend {
    pub(crate) fn connect(
        chat: &Chat,
        past: Past,
        reply: &mut (dyn Sink + '_),
    ) -> Result<Self, String> {
        Self::open(chat, past, reply).map_err(|why| fork::failed(chat, why, reply))
    }
    fn open(chat: &Chat, past: Past, reply: &mut (dyn Sink + '_)) -> Result<Self, String> {
        let mut pipe = Pipe::spawn(chat, false, &claude_mode::flags(chat, &past))?;
        let mut modes = codex_mode::Modes::default();
        let mut rights = claude_mode::Modes::default();
        let mut commands = codex_commands::Commands::default();
        let id = match chat.connection.provider() {
            Provider::Acp(_) => return Err("ACP bağlantısı gerekli.".into()),
            Provider::Codex => {
                let id;
                (id, modes) = codex_start(&mut pipe, chat, past, reply)?;
                commands.load(&mut pipe, &chat.cwd, reply)?;
                Some(id)
            }
            Provider::Claude => {
                let words = persona::of(chat).words();
                claude_start(&mut pipe, words.as_deref(), Some(reply))
                    .map_err(|why| claude_mode::unfit(chat, why, reply))?;
                rights = claude_mode::Modes::new(chat, past);
                chat.id.clone()
            }
        };
        Ok(Self {
            pipe,
            id,
            provider: chat.connection.provider(),
            cwd: chat.cwd.clone(),
            reported_diff: String::new(),
            turn: 3,
            requested_window: chat.requested_window,
            subagent_limit: chat.subagent_limit,
            effort: chat.effort.clone(),
            model: chat.model.clone(),
            plan: Default::default(),
            modes,
            rights,
            mail: Default::default(),
            turns: Default::default(),
            commands,
            background: chat.background,
            chores: Default::default(),
            heeded: false,
            own: Own::None,
            quiet: Instant::now(),
            gone: false,
            lock: None,
            deny: denied(chat),
        })
    }
    /// What the next connection of this session has to know.
    pub(crate) fn past(&self) -> Past {
        let claude = self.provider == Provider::Claude;
        Past {
            word: self.trace().map(str::to_owned),
            codex: self.modes.own(),
            claude: self.rights.own(),
            watch: if claude {
                self.rights.watch()
            } else {
                self.modes.watch()
            },
        }
    }
    /// The way back from the settings that the session has now. None when they are
    /// the user's own.
    pub(crate) fn trace(&self) -> Option<&'static str> {
        self.modes.trace().or(self.rights.trace())
    }
    /// What the user picked during the last turn.
    pub(crate) fn picked(&mut self) -> Option<Mode> {
        self.rights.taken()
    }
    /// Whether something of the last turn can still go on.
    pub(crate) fn loose(&self) -> bool {
        self.mail.loose()
    }
    /// Settles how the next message is sent. A background chat never asks.
    pub(crate) fn prepare(&mut self, chat: &Chat, out: &mut dyn Sink) -> Result<Ready, String> {
        match self.provider {
            _ if chat.background => Ok(Ready::Yes),
            Provider::Codex => {
                self.codex_skills(out)?;
                self.codex_ready(chat.rights(), out)
            }
            Provider::Claude => {
                if !self.claude_adapts(chat, out)? {
                    return Ok(Ready::Restart);
                }
                self.claude_ready(chat.rights(), out)
            }
            Provider::Acp(_) => Ok(Ready::Yes),
        }
    }
    /// Whether the connection can go on with the model and the effort of the chat.
    pub fn reconfigure(&mut self, chat: &Chat) -> bool {
        // Both CLIs read their concurrency limit at startup. Resume this same
        // session with the new setting before sending the next message.
        if self.subagent_limit != chat.subagent_limit
            || self.requested_window != chat.requested_window
            || self.deny != denied(chat)
        {
            return false;
        }
        if chat.effort == self.effort && chat.model == self.model {
            return true;
        }
        if self.provider == Provider::Claude {
            // It is told about them before the next message.
            let now = (self.model.as_deref(), self.effort.as_deref());
            return claude_live::fits(now, chat);
        }
        if (self.effort.is_some() && chat.effort.is_none())
            || (self.model.is_some() && chat.model.is_none())
        {
            return false;
        }
        self.effort = chat.effort.clone();
        self.model = chat.model.clone();
        true
    }
    pub fn send(
        &mut self,
        text: &str,
        pictures: &[Picture],
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        reply.state().progress.phase = "Yanıt bekleniyor".into();
        match self.provider {
            Provider::Acp(_) => Err("ACP bağlantısı gerekli.".into()),
            Provider::Codex => self.codex_send(text, pictures, reply),
            Provider::Claude => self.claude_turn(text, &picture::claude(text, pictures)?, reply),
        }
    }
    /// Something can still come before the next message.
    pub(crate) fn attends(&self) -> bool {
        !self.gone && (self.provider == Provider::Claude || !self.chores.rows().is_empty())
    }
    /// Claude Code answers although nobody has asked, as after a command that it left
    /// running. `listen` reads that.
    pub(crate) fn speaks(&self) -> bool {
        self.own == Own::Waits
    }
    /// It answers by itself, whether anybody hears that or not. One that broke off without
    /// an end does not count for ever.
    pub(crate) fn talks(&self) -> bool {
        self.own != Own::None && self.quiet.elapsed() < UNENDED
    }
    /// Nobody has come to listen. The rest of what it says is read and left out: it stands in
    /// the log, and an assistant that nobody reads would stop working.
    pub(crate) fn unheard(&mut self) {
        if self.own == Own::Waits {
            self.own = Own::Unheard
        }
    }
    /// Ends a command that runs on by itself, or one of these sub-agents.
    pub(crate) fn end(&mut self, id: &str, crew: &Roster) -> Result<(), String> {
        let way = way((self.provider, &self.chores, &self.turns), crew, id);
        end(way, &mut self.pipe)
    }
    /// Reads what Claude Code has begun to say by itself, as a turn.
    pub(crate) fn listen(&mut self, reply: &mut (dyn Sink + '_)) -> Result<(), String> {
        reply.state().progress.phase = "Yanıt bekleniyor".into();
        self.own = Own::None;
        self.mail.listen();
        self.claude_lines(reply)
    }
    /// A line of Claude Code that nobody waits for. False when the next turn has to see it.
    fn aside(&mut self, v: &Value<'_>) -> bool {
        let kind = v["type"].text();
        let nested = !v["parent_tool_use_id"].text().is_empty();
        let own = self.id.as_deref().unwrap_or_default();
        if nested || ![own, ""].contains(&v["session_id"].text()) {
            return true;
        }
        if !self.hears() {
            match kind {
                "assistant" | "stream_event" => self.own = Own::Unheard,
                "result" => self.own = Own::None,
                _ => (),
            }
            return true;
        }
        if matches!(kind, "assistant" | "stream_event" | "result") {
            self.own = Own::Waits
        }
        false
    }
    /// What it says by itself is kept for somebody who listens.
    fn hears(&self) -> bool {
        self.heeded && self.own != Own::Unheard
    }
    /// While the editor is idle this worker remains the only consumer of the pipe.
    pub fn idle(&mut self, r: &mut Roster) -> bool {
        use mpsc::TryRecvError;
        let mut changed = false;
        let begun = Instant::now();
        let mut wait = Duration::ZERO;
        while begun.elapsed() < DRAIN {
            if self.own == Own::Waits {
                break;
            }
            let next = if self.hears() {
                self.pipe.fresh(wait)
            } else {
                self.pipe.try_next(wait)
            };
            wait = REFILL;
            let line = match next {
                Ok(Ok(line)) => line,
                Err(TryRecvError::Empty) => break,
                _ => {
                    let ran = r.running();
                    r.disconnected();
                    self.gone = true;
                    self.own = Own::None;
                    self.chores.clear();
                    return ran || changed;
                }
            };
            self.quiet = Instant::now();
            let id = self.id.as_deref().unwrap_or_default();
            let Some(v) = json::parse(&line) else {
                continue;
            };
            if self.provider == Provider::Codex {
                self.turns.see(&v);
                self.commands.see(&v, None);
                self.chores.codex(&v);
                changed |= r.interrupted(&v);
            }
            let mut keep = false;
            match self.provider {
                Provider::Claude if self.chores.claude(&v) => (),
                Provider::Claude if v["type"].text() == "control_request" => {
                    let _ = claude_ask::control(&mut self.pipe, &v, None);
                }
                Provider::Claude
                    if v["type"].text() == "system"
                        && (v["session_id"].text().is_empty() || v["session_id"].text() == id)
                        && ["task_id", "tool_use_id", "agent_id"]
                            .iter()
                            .any(|k| r.contains(v[*k].text())) =>
                {
                    r.claude(&v);
                    changed = true
                }
                // Sub-agents in the background can still change the task list.
                Provider::Claude => {
                    if [id, ""].contains(&v["session_id"].text()) {
                        let _ = self.plan.observe(&v);
                    }
                    let aside = self.aside(&v);
                    if aside {
                        // Nobody reads it, but the agents that it starts work all the same.
                        let known = r.rows.len();
                        if v["type"].text() == "assistant" {
                            r.claude(&v)
                        }
                        changed |= r.returned(&v) || r.rows.len() != known
                    }
                    keep = !aside
                }
                // The quota, and replies that came late.
                Provider::Codex
                    if self.heeded
                        && (v["method"].text().starts_with("account/")
                            || v["id"].exists() && !v["method"].exists()) =>
                {
                    keep = true
                }
                Provider::Codex if v["id"].exists() && v["method"].exists() => {
                    let _ = codex_ask::control(&mut self.pipe, &v, None, None);
                }
                Provider::Codex if v["method"].text() == "thread/tokenUsage/updated" => {
                    changed |= r.codex_usage(id, &v["params"]);
                }
                Provider::Codex
                    if matches!(v["method"].text(), "item/started" | "item/completed") =>
                {
                    let p = &v["params"];
                    let i = &p["item"];
                    if r.contains(i["agentThreadId"].text())
                        || i["receiverThreadIds"]
                            .items()
                            .iter()
                            .any(|k| r.contains(k.text()))
                    {
                        r.codex(id, p);
                        changed = true
                    }
                }
                _ => (),
            }
            if keep {
                self.pipe.keep(line)
            }
        }
        changed
    }
    /// `input` is the message in the blocks of the App Server.
    fn codex_turn(&mut self, input: &str, reply: &mut (dyn Sink + '_)) -> Result<(), String> {
        let cwd = self.cwd.clone();
        let mut steps = codex_steps::Steps::new(&cwd);
        let result = self.codex_lines(input, &mut steps, reply);
        // Finished, stopped or broken off: what was printed before still counts.
        for tool in steps.due(true) {
            reply.event(Event::Tool(tool))
        }
        result
    }
    fn codex_lines(
        &mut self,
        input: &str,
        steps: &mut codex_steps::Steps<'_>,
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        self.turn += 1;
        let id = &*self.id.clone().ok_or("Codex kimliği eksik.")?;
        if self.turn == 4 {
            self.pipe.send(
                r#"{"method":"account/rateLimits/read","id":"huddlemux-limits","params":{}}"#,
            )?;
        }
        let mut opt = self
            .effort
            .as_deref()
            .map_or_else(String::new, |e| format!(r#","effort":{}"#, quote(e)));
        if let Some(model) = &self.model {
            opt.push_str(&format!(r#","model":{}"#, quote(model)))
        }
        // App Server carries the previous summary setting into subsequent turns.
        if reply.state().progress.level == crate::progress::Detail::Low
            || reply.state().effort == "none"
        {
            opt.push_str(r#","summary":"none""#);
        } else {
            opt.push_str(r#","summary":"auto""#);
        }
        opt.push_str(self.modes.fields());
        self.turns.sent();
        self.pipe.send(&format!(
            r#"{{"method":"turn/start","id":{},"params":{{"threadId":{}{opt},"input":{input}}}}}"#,
            self.turn,
            quote(id)
        ))?;
        let mut turn = String::new();
        let mut patches = HashMap::new();
        let mut commands = std::collections::HashSet::new();
        let mut decisions = std::collections::HashSet::new();
        let mut commentary = String::new();
        let mut remarked = false;
        let mut streamed = false;
        let mut pieces = Pieces::default();
        let mut direction = Direction::default();
        let mut draft = codex_plan::Draft::default();
        loop {
            let result = self.pipe.read_poll(Some(reply), None, |pipe, sink| {
                for tool in steps.due(false) {
                    sink.event(Event::Tool(tool))
                }
                end_asked((self.provider, &self.chores, &self.turns), pipe, sink)?;
                direction.poll(pipe, sink, id, &turn)
            });
            if reply.cancelled() {
                self.codex_stop()
            }
            let line = result?;
            let Some(v) = json::parse(&line) else {
                continue;
            };
            self.turns.see(&v);
            if self.chores.codex(&v) {
                reply.event(Event::Chores(self.chores.rows().to_vec()))
            }
            self.commands.see(&v, Some(&mut *reply));
            if reply.state().progress.agents.interrupted(&v) {
                reply.agents()
            }
            if let Some(status) = direction.acknowledge(&v, &turn) {
                reply.steering(status);
                continue;
            }
            if v["id"].text() == "huddlemux-limits"
                || v["method"].text() == "account/rateLimits/updated"
            {
                let limits = if v["result"].exists() {
                    &v["result"]
                } else {
                    &v["params"]
                };
                let mut cards = crate::allowance::codex(limits, crate::time::now());
                for c in &mut cards {
                    c.account = c.account.or(self.pipe.account)
                }
                if v["error"].exists() {
                    continue;
                }
                let full = v["id"].text() == "huddlemux-limits"
                    && (!cards.is_empty() || empty_limits(limits));
                reply.limits(cards, full);
                if let Some(mut q) = Quota::live(&limits["rateLimitsByLimitId"]["codex"])
                    .or_else(|| Quota::live(&limits["rateLimits"]))
                {
                    q.account = q.account.or(self.pipe.account);
                    reply.state().quota = Some(q);
                    reply.refresh();
                }
                continue;
            }
            if v["id"].exists() {
                if v["method"].exists() {
                    let p = &v["params"];
                    let active = codex_ask::ours(&v, id, &turn, &commands)
                        && decisions.len() < 2048
                        && decisions.insert(v["id"].encode());
                    let diff = patches.get(p["itemId"].text()).map(String::as_str);
                    let active = active.then_some(&mut *reply);
                    let refused = codex_ask::control(&mut self.pipe, &v, active, diff)?;
                    // A request of an MCP server can come without a turn.
                    let ours = !turn.is_empty()
                        && p["threadId"].text() == id
                        && (p["turnId"].text() == turn || !p["turnId"].exists());
                    if ours && let Some(tool) = refused.and_then(|why| steps.refused(&v, why)) {
                        reply.event(Event::Tool(tool))
                    }
                } else if v["id"].number::<u32>() == Some(self.turn) {
                    if v["error"].exists() {
                        let failure = Failure::provider(&v["error"]);
                        let unclear = failure.kind == Kind::Unknown;
                        reply.event(Event::Failure(failure));
                        if let Some(mode) = self.modes.picked().filter(|_| unclear) {
                            reply.event(Event::Notice(codex_mode::refused(mode)))
                        }
                        return Err(format!(
                            "İstek reddedildi. {}",
                            clean(v["error"]["message"].text())
                        ));
                    }
                    turn = v["result"]["turn"]["id"].text().into();
                    self.turns.named(&turn);
                    reply.event(Event::Mark(fork::Fork::new(id, Some(&turn))));
                    self.modes.accepted();
                    if self.pipe.offers.steer && !turn.is_empty() {
                        reply.steering(Steering::Ready)
                    }
                }
                continue;
            }
            let p = &v["params"];
            // One that an earlier turn has begun can end in this one.
            let crew = &reply.state().progress.agents;
            let known = [&p["threadId"], &p["item"]["agentThreadId"]];
            let known = known.iter().any(|thread| crew.contains(thread.text()));
            if matches!(v["method"].text(), "item/started" | "item/completed")
                && matches!(
                    p["item"]["type"].text(),
                    "collabAgentToolCall" | "subAgentActivity"
                )
                && ((p["threadId"].text() == id && !turn.is_empty() && p["turnId"].text() == turn)
                    || known)
            {
                reply.state().progress.agents.codex(id, p);
                reply.agents();
                continue;
            }
            if p["threadId"].text() != id {
                if v["method"].text() == "thread/tokenUsage/updated"
                    && reply.state().progress.agents.codex_usage(id, p)
                {
                    reply.agents();
                }
                continue;
            }
            let other = p["turnId"].text();
            if !turn.is_empty() && !other.is_empty() && other != turn || self.turns.late(other) {
                continue;
            }
            match v["method"].text() {
                method @ ("item/started" | "item/completed") => {
                    let (item, done) = (&p["item"], method == "item/completed");
                    if let Some(tool) = steps.item(done, item) {
                        if tool.kind == "commandExecution" && other == turn && !turn.is_empty() {
                            if done {
                                commands.remove(&tool.id);
                            } else if commands.len() < 256 {
                                commands.insert(tool.id.clone());
                            }
                        }
                        reply.event(Event::Tool(tool))
                    }
                }
                "item/commandExecution/outputDelta" => steps.delta(p),
                _ => {}
            }
            if v["method"].text() == "turn/plan/updated" {
                reply.event(Event::Plan(crate::progress::plan(
                    p["plan"].items(),
                    "step",
                )));
            }
            // Only the explicitly public commentary phase belongs in progress.
            let method = v["method"].text();
            if matches!(method, "item/started" | "item/completed")
                && p["item"]["type"].text() == "agentMessage"
                && (p["item"]["phase"].text() == "commentary"
                    || (!commentary.is_empty() && p["item"]["id"].text() == commentary))
            {
                if method == "item/started" {
                    commentary = p["item"]["id"].text().into();
                    reply.state().progress.note("");
                    remark(reply, "");
                    remarked = false;
                } else {
                    let text = p["item"]["text"].text();
                    if !text.is_empty() {
                        reply.state().progress.note(text);
                        if !remarked {
                            remark(reply, text)
                        }
                    }
                    commentary.clear();
                }
                reply.refresh();
                continue;
            }
            if method == "item/agentMessage/delta"
                && !commentary.is_empty()
                && p["itemId"].text() == commentary
            {
                reply.state().progress.commentary(p["delta"].text());
                remark(reply, p["delta"].text());
                remarked = true;
                reply.refresh();
                continue;
            }
            reply.state().progress.codex(method, p);
            if let Some(plan) = draft.read(method, p) {
                reply.event(Event::Proposal(plan))
            }
            reply.refresh();
            match v["method"].text() {
                "item/started" | "item/fileChange/patchUpdated"
                    if !turn.is_empty() && other == turn =>
                {
                    let (key, changes) = if p["item"]["type"].text() == "fileChange" {
                        (p["item"]["id"].text(), &p["item"]["changes"])
                    } else {
                        (p["itemId"].text(), &p["changes"])
                    };
                    if !key.is_empty() {
                        patches.remove(key);
                        if !changes.items().is_empty()
                            && patches.len() < 64
                            && changes.items().iter().all(|c| {
                                !c["path"].text().is_empty() && !c["diff"].text().is_empty()
                            })
                        {
                            let diff = changes.encode();
                            if diff.len() <= 8192 {
                                patches.insert(key.to_owned(), diff);
                            }
                        }
                    }
                }
                "item/completed" if p["item"]["type"].text() == "fileChange" => {
                    patches.remove(p["item"]["id"].text());
                }
                "item/agentMessage/delta" => {
                    let s = p["delta"].text();
                    if !s.is_empty() {
                        reply.push(&pieces.next(s));
                        streamed = true
                    }
                }
                "item/completed" if p["item"]["type"].text() == "agentMessage" => {
                    if !streamed {
                        reply.push(&pieces.next(p["item"]["text"].text()));
                    }
                    reply.push(&pieces.next("\n"));
                    pieces.split();
                    streamed = false;
                }
                "turn/diff/updated" if !turn.is_empty() && other == turn => {
                    self.reported_diff.clear();
                    let diff = p["diff"].text();
                    if diff.len() <= 90 * 1024 {
                        self.reported_diff.push_str(diff)
                    }
                }
                "thread/settings/updated" => self.modes.report(&p["threadSettings"], reply),
                "turn/started" => self.modes.begun(reply),
                "thread/compacted" => {
                    reply.state().invalidate();
                    reply.refresh();
                }
                "item/completed" if p["item"]["type"].text() == "contextCompaction" => {
                    reply.state().invalidate();
                    reply.refresh();
                }
                "thread/tokenUsage/updated" if !turn.is_empty() && other == turn => {
                    reply.state().codex_usage(&p["tokenUsage"]);
                    reply.refresh();
                }
                "turn/completed" if !turn.is_empty() && p["turn"]["id"].text() == turn => {
                    if p["turn"]["status"].text() == "completed" {
                        return Ok(());
                    }
                    reply.event(Event::Failure(Failure::provider(&p["turn"]["error"])));
                    return Err(format!(
                        "Codex turu tamamlanmadı. {}",
                        clean(p["turn"]["error"]["message"].text())
                    ));
                }
                _ => {}
            }
        }
    }

    /// `content` is the message in JSON, `text` what the user wrote in it.
    fn claude_turn(
        &mut self,
        text: &str,
        content: &str,
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        let session = self.id.as_deref().unwrap_or_default();
        let line = self.mail.begin(session, text, content, self.background);
        self.own = Own::None;
        self.pipe.send(&line)?;
        if self.pipe.usage && !self.background {
            self.pipe.send(claude_usage::ASK)?
        }
        self.claude_lines(reply)
    }
    fn claude_lines(&mut self, reply: &mut (dyn Sink + '_)) -> Result<(), String> {
        let mut streamed = false;
        let mut pieces = Pieces::default();
        let mut edits = edits::Edits::default();
        let mut steps = claude_steps::Steps::default();
        let mut refused = false;
        self.plan.begin();
        loop {
            // Nobody watches a task in the background.
            let limit = self.background.then_some(600);
            let result = self.pipe.read_poll(Some(reply), limit, |pipe, sink| {
                if self.background {
                    return Ok(());
                }
                end_asked((self.provider, &self.chores, &self.turns), pipe, sink)?;
                let id = self.id.as_deref();
                self.rights.poll(pipe, &mut self.lock, id, sink)?;
                self.mail.poll(pipe, id.unwrap_or_default(), sink)
            });
            if self.mail.over() {
                return Ok(());
            }
            if reply.cancelled() {
                let _=self.pipe.send(r#"{"type":"control_request","request_id":"huddlemux-stop","request":{"subtype":"interrupt"}}"#);
            }
            let line = result?;
            let Some(v) = json::parse(&line) else {
                continue;
            };
            if self.rights.answered(&v, &mut self.pipe, reply)? {
                continue;
            }
            if claude_usage::answers(&v) {
                let cards = claude_usage::read(&v, self.pipe.account).unwrap_or_default();
                if !cards.is_empty() {
                    reply.limits(cards, true)
                }
                continue;
            }
            if self.mail.see(&v, reply) {
                self.rights.begun(reply)?
            }
            if self.chores.claude(&v) {
                reply.event(Event::Chores(self.chores.rows().to_vec()));
                continue;
            }
            let source = v["session_id"].text();
            let other = !source.is_empty() && self.id.as_deref().is_some_and(|id| id != source);
            let nested = !v["parent_tool_use_id"].text().is_empty();
            if (other || nested) && v["type"].text() == "control_request" {
                claude_ask::control(&mut self.pipe, &v, None)?;
                continue;
            }
            if other
                && v["type"].text() != "result"
                && !reply
                    .state()
                    .progress
                    .agents
                    .contains(v["parent_tool_use_id"].text())
            {
                continue;
            }
            let task = v["type"].text() == "system" && v["subtype"].text().starts_with("task_");
            if task
                || v["type"].text() == "assistant"
                    && v["message"]["content"]
                        .items()
                        .iter()
                        .any(|b| matches!(b["name"].text(), "Agent" | "Task"))
            {
                reply.state().progress.agents.claude(&v);
                reply.agents();
            }
            if reply.state().progress.agents.returned(&v) {
                reply.agents()
            }
            // Also from sub-agents: they share the task list of the session.
            if !other && let Some(rows) = self.plan.observe(&v) {
                reply.event(Event::Plan(rows))
            }
            if (other && v["type"].text() != "result") || nested || task {
                continue;
            }
            edits.observe(&self.cwd, &v, &mut self.reported_diff);
            let report = if v["usage_report"].exists() {
                &v["usage_report"]
            } else {
                &v
            };
            let full = matches!(report["rate_limits"]["limits"], Value::Array(_))
                && (v["type"].text() == "usage_report" || v["usage_report"].exists());
            if v["type"].text() == "rate_limit_event" {
                refused = claude_full::refuses(&v["rate_limit_info"])
            }
            if full || v["type"].text() == "rate_limit_event" {
                let mut cards = if full {
                    crate::allowance::claude_report(report, crate::time::now())
                } else {
                    crate::allowance::claude_event(&v["rate_limit_info"], crate::time::now())
                };
                for c in &mut cards {
                    c.account = c.account.or(self.pipe.account)
                }
                if !cards.is_empty() || (full && report["rate_limits"]["limits"].items().is_empty())
                {
                    reply.limits(cards, full);
                }
            }
            reply.state().progress.claude(&v);
            // What Claude Code says about the steps it has just finished.
            if v["type"].text() == "tool_use_summary" {
                remark(reply, "");
                remark(reply, v["summary"].text())
            }
            for part in v["message"]["content"].items() {
                if let Some(tool) = steps.part(&self.cwd, &v, part)
                    && !reply.state().progress.agents.contains(&tool.id)
                {
                    let progress = &mut reply.state().progress;
                    progress.describe(&tool.id, &tool.kind, &tool.detail);
                    reply.event(Event::Tool(tool))
                }
            }
            reply.refresh();
            match v["type"].text() {
                "control_request" => {
                    self.rights.planned(&v, reply);
                    let active = Some(&mut *reply);
                    let (line, end) = claude_ask::answer(&mut self.pipe, &v, active);
                    if let End::Edits = end {
                        let id = self.id.as_deref();
                        self.rights.allowed(&mut self.lock, id, reply)
                    }
                    self.pipe.send(&line)?;
                    if let End::Refused(why) = end
                        && let Some(tool) = steps.refused(&v["request"], why)
                    {
                        reply.event(Event::Tool(tool))
                    }
                }
                "system" if v["subtype"].text() == "init" => {
                    let model = clean(v["model"].text());
                    if !model.is_empty() {
                        reply.state().model_changed(model)
                    }
                    if !source.is_empty() && self.id.as_deref() != Some(source) {
                        self.id = Some(source.into());
                        if safe_id(source) {
                            reply.event(Event::Session(source.into()))
                        }
                    }
                    self.claude_named(reply)?;
                    self.rights.opened(&v, self.mail.ours(), reply)?
                }
                "system" if v["subtype"].text() == "status" => self.rights.report(&v, reply),
                // The first list can be partial while extensions still load.
                "system" if v["subtype"].text() == "commands_changed" => {
                    reply.event(Event::Commands(CommandInfo::list(&v["commands"])))
                }
                "system" if v["subtype"].text() == "compact_boundary" => {
                    reply.event(Event::Mark(None));
                    reply.state().invalidate();
                    reply.refresh();
                }
                "assistant" => {
                    let said = v["message"]["content"].items().iter();
                    if said
                        .into_iter()
                        .any(|p| !p["text"].text().trim().is_empty())
                        && let Some(at) = self
                            .id
                            .as_deref()
                            .and_then(|id| fork::Fork::new(id, Some(v["uuid"].text())))
                    {
                        reply.event(Event::Mark(Some(at)))
                    }
                    let h = reply.state();
                    let model = clean(v["message"]["model"].text());
                    if !model.is_empty() {
                        h.model_changed(model)
                    }
                    let u = &v["message"]["usage"];
                    if u["input_tokens"].number::<u64>().is_some()
                        && let Some(t) = Tokens::read(u, Provider::Claude)
                    {
                        h.context = Some(t.input);
                        h.estimated = true;
                        h.measured = Some(crate::time::now());
                    }
                    reply.refresh();
                }
                "stream_event" if !v["parent_tool_use_id"].exists() => {
                    if v["event"]["content_block"]["type"].text() == "text" {
                        pieces.split()
                    }
                    let delta = &v["event"]["delta"];
                    if delta["type"].text() == "text_delta" {
                        reply.state().progress.phase = "Yanıt yazılıyor".into();
                        reply.push(&pieces.next(delta["text"].text()));
                        streamed = true
                    }
                }
                "result" if self.mail.superseded(&v) => continue,
                "result" if self.mail.other(&v) => {
                    streamed = false;
                    pieces.split()
                }
                "result" => {
                    let id = v["session_id"].text();
                    // Some versions break off what they say for a direction.
                    let cut = v["terminal_reason"].text().starts_with("aborted_");
                    let failed = v["is_error"].yes() || v["subtype"].text() != "success";
                    // What fails before it has begun leaves no session behind.
                    if !id.is_empty() && self.id.is_none() && !failed {
                        self.id = Some(id.into())
                    }
                    if failed && !(cut && self.mail.unread()) {
                        let failure = claude_full::judge(&v, refused);
                        let unbegun = self.id.is_none() && failure.kind == Kind::Unknown;
                        reply.event(Event::Failure(failure));
                        let what = if unbegun {
                            UNBEGUN
                        } else {
                            "Claude yanıtı alınamadı."
                        };
                        return Err(format!("{what} {}", reason(&v)));
                    }
                    if !streamed {
                        reply.push(&pieces.next(v["result"].text()))
                    }
                    let h = reply.state();
                    if let Some(t) = Tokens::read(&v["usage"], Provider::Claude) {
                        h.stats.record(&h.model, t);
                    }
                    if let Some(d) = claude_window(&v["modelUsage"], &h.model) {
                        h.capacity = Some(d)
                    }
                    if !source.is_empty() && self.id.as_deref() == Some(source) {
                        let c = &v["context_window"];
                        let u = &c["current_usage"];
                        let used = u["input_tokens"]
                            .number::<u64>()
                            .and_then(|_| Tokens::read(u, Provider::Claude).map(|t| t.input))
                            .or_else(|| c["total_input_tokens"].number());
                        if let (Some(n), Some(d)) = (
                            used,
                            c["context_window_size"].number::<u64>().filter(|n| *n > 0),
                        ) {
                            h.context = Some(n);
                            h.capacity = Some(d);
                            h.estimated = false;
                            h.measured = Some(crate::time::now());
                        }
                    }
                    reply.refresh();
                    if self.mail.done() {
                        return Ok(());
                    }
                    reply.state().progress.phase = "Yanıt bekleniyor".into();
                    streamed = false;
                    pieces.split()
                }
                _ => {}
            }
        }
    }
}
