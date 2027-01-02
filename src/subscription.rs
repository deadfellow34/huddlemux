//! A single stdio protocol connection per active subscription chat. The terminal
//! always belongs to Ortak; no provider UI inherits stdin, stdout or stderr.
use crate::{
    agents::Roster,
    chat::Chat,
    chores::{self, Chores},
    failure::{self, Failure, Kind},
    foreign, fork,
    hands::{self, Hands},
    json::{self, Value, quote},
    mode::Mode,
    model::{Provider, Tokens, clean, safe, safe_id},
    patience, persona,
    picture::{self, Picture},
    progress::Detail,
    quiet::{self, Child},
    rules::{Rules, Ruling},
    servers::{Order, Server},
    stream::{Answer, Ask, Event, Sink, Steering, Tool},
};
use std::{
    io::{BufRead, BufReader, Read},
    process::Stdio,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

mod ahead;
mod beside;
mod claude;
mod claude_ask;
mod claude_clear;
mod claude_compact;
mod claude_crew;
mod claude_full;
mod claude_live;
mod claude_mode;
mod claude_patch;
pub(crate) mod claude_plan;
mod claude_stead;
mod claude_steer;
pub(crate) mod claude_steps;
mod claude_text;
mod claude_usage;
mod codex_answer;
mod codex_ask;
mod codex_commands;
mod codex_compact;
pub mod codex_crew;
mod codex_limits;
mod codex_mode;
mod codex_model;
mod codex_own;
mod codex_plan;
mod codex_steer;
pub(crate) mod codex_steps;
mod codex_stop;
mod codex_waits;
mod codex_work;
mod edits;
mod helpers;
mod hired;
mod hooks;
mod in_force;
#[cfg(all(test, unix))]
mod outside_tests;
mod questions;
mod servers;
mod steer;
pub(crate) mod trace;
#[cfg(test)]
pub(crate) mod window;
pub use beside::Told;
pub(crate) use beside::{WORDS, shown, told as beside_told, told_of_servers};
use claude_ask::End;
pub(crate) use claude_clear::told as clear_told;
pub(crate) use codex_compact::told as summary_told;
pub use codex_compact::{UNSUMMED, unsummed};
pub(crate) use codex_stop::Winding;
#[cfg(all(test, unix))]
pub(crate) use codex_stop::tests::scripted;
use trace::Past;

const STOPPED: &str = "İstek durduruldu.";
/// The longest line of a provider. Claude Code reads PDF files of up to 20 MB, and hands each
/// over twice in one line, in letters that take a third more.
const LINE: u64 = 64 * 1024 * 1024;
/// So long one look between two turns reads. An assistant whose lines nobody takes stands
/// still, and all of its sub-agents with it.
const DRAIN: Duration = Duration::from_millis(60);
/// The reader hands over a few lines at a time and needs a moment for the next ones.
const REFILL: Duration = Duration::from_millis(2);
/// A turn that Claude Code began by itself and never ended is forgotten after this.
pub(crate) const UNENDED: Duration = Duration::from_secs(30 * 60);
pub(crate) const CLOSED: &str = "Abonelik bağlantısı kapandı.";
pub(crate) const TIMEOUT: &str = "Abonelik bağlantısı zaman aşımına uğradı.";
pub(crate) const UNPROVEN: &str = "Claude aboneliği doğrulanamadı. API’ye geçilmedi.";
pub(crate) const SIGNED_OUT: &str =
    "ChatGPT oturumu doğrulanamadı. Abonelik modunda API anahtarı kullanılmaz.";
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
pub(crate) struct Pipe {
    offers: steer::Offers,
    /// The version of Codex, for what only the newer ones can do.
    version: Option<(u32, u32)>,
    /// Claude Code tells its quota beside a turn.
    usage: bool,
    /// The commands with which it leaves the session of the chat.
    clears: Vec<&'static str>,
    probe: Option<(crate::discovery::LaunchSpec, std::path::PathBuf)>,
    account: Option<u64>,
    child: Child,
    /// The child leads a group of its own, and all of it ends with this pipe.
    #[cfg(unix)]
    leads: bool,
    #[cfg(windows)]
    tree: Option<crate::process_tree::Tree>,
    /// Holds the tree instead when what a script has started may outlive the child.
    #[cfg(windows)]
    apart: Option<crate::process_tree::Apart>,
    input: hired::Mouth,
    /// The sub-agents that Huddlemux runs for this chat.
    hands: Option<Hands>,
    pub(crate) lines: Receiver<Result<Vec<u8>, String>>,
    ahead: ahead::Ahead,
    serial: u32,
    /// Whose rules for commands count.
    dir: std::path::PathBuf,
    /// What the chat was told about settings and servers. None: nobody reads that here.
    told: Option<Told>,
    servers: servers::Board,
    /// Whether it was started with the browser of the user.
    chrome: Option<bool>,
}
impl Pipe {
    /// What the deny rules of the user say to the command that this input runs. Where they
    /// cannot be read nobody knows it.
    fn ruling(&self, tool: &str, input: &crate::json::Value<'_>) -> Ruling {
        let rules = Rules::for_project(&self.dir);
        rules.map_or(Ruling::Unsure, |rules| rules.ruling_of_tool(tool, input))
    }
    /// Shows the card of a command until its answer counts, because the rules of the user can
    /// change while it is open. None: the command is blocked by now. When nobody can judge it any
    /// more, the card comes once again, for the user alone.
    fn judged(
        &mut self,
        out: &mut dyn Sink,
        ask: &mut Ask,
        input: &crate::json::Value<'_>,
        over: &dyn Fn(&crate::json::Value<'_>) -> bool,
    ) -> Option<Answer> {
        loop {
            let answer = self.ask(out, ask, over);
            if !matches!(answer, Answer::Allow | Answer::Session) {
                return Some(answer);
            }
            match self.ruling(&ask.action, input) {
                Ruling::Blocked => return None,
                Ruling::Unsure if !ask.unsure => ask.unsure = true,
                _ => return Some(answer),
            }
        }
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
        crate::accounts::enter(&mut cmd, provider, chat.account)?;
        if !check && !chat.background {
            crate::context_size::tell(&mut cmd, chat);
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
        if !check && !chat.background && crate::subagents::codex_off(chat) {
            cmd.args(["-c", crate::subagents::CODEX]);
        }
        let memory = (!check).then(|| persona::memory(&persona::of(chat), provider));
        let memory = memory.flatten();
        let chrome = persona::chrome(chat).filter(|_| !check);
        let lends = !check && hands::wanted(chat);
        match provider {
            Provider::Acp(_) => return Err("ACP bağlantısı gerekli.".into()),
            Provider::Codex => {
                if let Some(profile) = &chat.native {
                    cmd.arg("--profile").arg(profile);
                }
                if !check {
                    crate::accounts::prepare(chat)?;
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
                let deny = if check { Vec::new() } else { denied(chat)? };
                if let Some(settings) = claude::settings(chat, memory, &deny, check) {
                    cmd.args(["--settings", &settings]);
                }
                if lends {
                    cmd.args(hands::flags());
                }
                // A check needs no browser, and starting with one takes longer.
                match chrome {
                    Some(true) => _ = cmd.arg("--chrome"),
                    Some(false) => _ = cmd.arg("--no-chrome"),
                    None => {}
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
                    // From the archive of old chats, if it went there.
                    crate::storage::back(chat.account, id)?;
                    cmd.arg("--resume").arg(id);
                } else if let Some(from) = chat.fork.as_ref().filter(|_| !check) {
                    cmd.args(fork::flags(from, &spec, chat)?);
                }
                if !check {
                    cmd.args(crate::accounts::prepare(chat)?);
                }
                cmd.args(crate::accounts::flags(&spec, chat));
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
        let mut pipe = Self::joined(child, lends.then_some(chat))?;
        // A sub-agent can work in another folder, and the rules of the chat count there too.
        pipe.dir = chat.hired.as_ref().unwrap_or(&chat.cwd).clone();
        pipe.chrome = chrome;
        pipe.told = (!check && !chat.background).then(|| chat.told.clone());
        #[cfg(unix)]
        {
            pipe.leads = leads;
        }
        #[cfg(windows)]
        if provider == Provider::Claude && !leads {
            let tree = pipe.tree.take();
            pipe.apart = tree.map(|tree| crate::process_tree::Apart::new(tree, &pipe.child));
        }
        if !check && !chat.background && chat.connection.provider() == Provider::Codex {
            pipe.probe = Some((spec, chat.cwd.clone()));
        }
        Ok(pipe)
    }
    pub(crate) fn from_child(child: impl Into<Child>) -> Result<Self, String> {
        Self::joined(child.into(), None)
    }
    /// `lead`: the chat for which Huddlemux runs sub-agents of another assistant.
    fn joined(mut child: Child, lead: Option<&Chat>) -> Result<Self, String> {
        let input = hired::Mouth::new(child.input());
        let output = child.output().ok_or("Arka plan çıkışı alınamadı.")?;
        let (hands, ear) = hired::open(lead, &input)?;
        let (tx, lines) = mpsc::sync_channel(4);
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                match reader.by_ref().take(LINE + 1).read_until(b'\n', &mut line) {
                    Ok(0) => break,
                    Ok(_) if ear.as_ref().is_some_and(|ear| ear.takes(&line)) => (),
                    Ok(n) if n as u64 <= LINE => {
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
            tree: crate::process_tree::Tree::attach(&child),
            #[cfg(windows)]
            apart: None,
            #[cfg(unix)]
            leads: false,
            chrome: None,
            offers: Default::default(),
            version: None,
            usage: false,
            clears: vec![],
            probe: None,
            account: None,
            child,
            input,
            hands,
            lines,
            ahead: Default::default(),
            serial: 0,
            dir: Default::default(),
            told: None,
            servers: Default::default(),
        })
    }
    pub(crate) fn send(&mut self, line: &str) -> Result<(), String> {
        self.input.say(line)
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
        drop(self.hands.take());
        for _ in 0..25 {
            self.input.close();
            if self.child.try_wait().ok().flatten().is_some() {
                #[cfg(windows)]
                if let Some(apart) = self.apart.take() {
                    apart.release()
                }
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        #[cfg(windows)]
        if let Some(apart) = self.apart.take() {
            apart.end()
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

/// Huddlemux ends, and whoever had to end the assistants has had the time for it. Agents that
/// their scripts have started live on, which Windows needs to be told.
pub fn quits() {
    #[cfg(windows)]
    crate::process_tree::Apart::end_all()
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
        if let Some(out) = reply.as_deref_mut() {
            pipe.hear_servers(&v, None, out);
            if pipe.warned(&v, out) {
                continue;
            }
        }
        if v["id"].number::<u32>() != Some(id) {
            continue;
        }
        if v["error"].exists() {
            if let Some(s) = reply.as_deref_mut() {
                let error = &v["error"];
                failure::tell(Failure::provider(error), &failure::words(error), s);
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
        Provider::Claude => claude_start(&mut pipe, None, false, reply),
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
    let hello = json::parse(&hello).unwrap_or(Value::Null);
    let hello = &hello["result"];
    pipe.version = codex_crew::version(hello["userAgent"].text());
    if let Some((spec, cwd)) = pipe.probe.take().filter(|_| hello.exists()) {
        let stop = || reply.as_deref().is_some_and(|out| out.cancelled());
        pipe.offers = steer::offers(hello, &spec, &cwd, &stop)
    }
    pipe.send(r#"{"method":"initialized"}"#)?;
    let line = rpc(pipe, 2, "account/read", r#"{"refreshToken":false}"#, reply)?;
    let v = json::parse(&line).ok_or("Hesap bilgisi okunamadı.")?;
    if !matches!(
        v["result"]["account"]["type"].text(),
        "chatgpt" | "chatgptAuthTokens"
    ) {
        return Err(SIGNED_OUT.into());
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
    let shows = !chat.background && reply.questions();
    let waits = codex_waits::wish(pipe.version, shows);
    if let Some(words) = codex_waits::beside(persona::of(chat).words(), waits.as_ref()) {
        let words = codex_mode::beside_own(pipe, &chat.cwd, &words, reply)?;
        fields.push(format!(r#""developerInstructions":{}"#, quote(&words)));
    }
    let mut settings: Vec<_> = waits.iter().map(|wish| wish.switch.to_owned()).collect();
    if codex_crew::takes(pipe.version) && !chat.background && chat.hired.is_none() {
        settings.extend(codex_crew::wish(pipe, &chat.cwd, reply)?)
    }
    if !settings.is_empty() {
        fields.push(format!(r#""config":{{{}}}"#, settings.join(",")))
    }
    if chat.hired.is_some() && chat.id.is_none() {
        // So no list of chats shows it.
        fields.push(r#""threadSource":"subagent""#.into())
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
/// instructions, and keeps it with the chat. `suggests`: it is asked for what the user could
/// write next. An older one does not know that and goes on without.
fn claude_start(
    pipe: &mut Pipe,
    words: Option<&str>,
    suggests: bool,
    mut reply: Option<&mut (dyn Sink + '_)>,
) -> Result<(), String> {
    let deadline = std::time::Instant::now();
    let words = words.map(|words| format!(r#","appendSystemPrompt":{}"#, quote(words)));
    let next = if suggests {
        r#","promptSuggestions":true"#
    } else {
        ""
    };
    pipe.send(&format!(
        r#"{{"type":"control_request","request_id":"huddlemux","request":{{"subtype":"initialize"{}{next}{}}}}}"#,
        words.unwrap_or_default(),
        pipe.hands.as_ref().map_or("", Hands::hello)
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
        pipe.clears = claude_clear::words(commands);
        if let (Some(out), Value::Array(_)) = (reply, commands) {
            out.event(Event::Commands(claude_clear::without(commands)))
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
/// A turn that the assistant began by itself, between two messages.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Own {
    #[default]
    None,
    /// Its first words are kept for `listen`.
    Waits,
    /// Nobody hears it. It is read and left out until its end.
    Unheard,
    /// No turn, only a sub-agent that asks for a permission. `listen` shows that.
    Asks,
}
/// The deny rules that only the process itself keeps, where it asks nobody. So it must not
/// start without them.
fn denied(chat: &Chat) -> Result<Vec<String>, String> {
    match chat.connection.provider() {
        Provider::Claude if !chat.background => {
            let mut all = Rules::for_project(&chat.cwd)?.for_claude();
            all.extend(crate::subagents::claude_off(chat));
            Ok(all)
        }
        _ => Ok(Vec::new()),
    }
}
pub struct Backend {
    pub(crate) reported_diff: String,
    pipe: Pipe,
    pub id: Option<String>,
    provider: Provider,
    account: crate::accounts::Account,
    cwd: std::path::PathBuf,
    turn: u32,
    /// The window does not know yet under which name the new chat is on the disk.
    unnamed: bool,
    requested_window: Option<u64>,
    subagent_limit: Option<std::num::NonZeroU8>,
    no_agents: bool,
    effort: Option<String>,
    model: Option<String>,
    plan: claude_plan::Plan,
    modes: codex_mode::Modes,
    rights: claude_mode::Modes,
    mail: claude_steer::Mail,
    /// What the sub-agents of Claude Code run with.
    crew: claude_crew::Crew,
    /// The runs of Codex that its commands have started.
    pub(crate) outside: crate::archive::crew::Outside,
    turns: codex_stop::Turns,
    goal: codex_own::Goal,
    stead: codex_model::Stead,
    commands: codex_commands::Commands,
    background: bool,
    pub(crate) chores: Chores,
    /// Somebody shows what the assistant begins to say by itself between two turns.
    pub(crate) heeded: bool,
    own: Own,
    helpers: helpers::Helpers,
    /// What Claude Code said of its mode between two turns.
    ruled: Vec<Vec<u8>>,
    /// What it thinks that the user could write next.
    next: Option<String>,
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
        if pipe.hands.as_ref().is_some_and(|hands| hands.end(&id)) {
            continue;
        }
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
        Self::open(chat, past, reply).map_err(|why| {
            chat.told.forget();
            fork::failed(chat, why, reply)
        })
    }
    fn open(chat: &Chat, past: Past, reply: &mut (dyn Sink + '_)) -> Result<Self, String> {
        // Read before the start: a rule that comes meanwhile then counts as a new one.
        let deny = denied(chat)?;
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
                let suggests = chat.suggests && !chat.background;
                claude_start(&mut pipe, words.as_deref(), suggests, Some(reply))
                    .map_err(|why| claude_mode::unfit(chat, why, reply))?;
                rights = claude_mode::Modes::new(chat, past);
                chat.id.clone()
            }
        };
        Ok(Self {
            pipe,
            id,
            provider: chat.connection.provider(),
            account: chat.account,
            cwd: chat.cwd.clone(),
            reported_diff: String::new(),
            turn: 3,
            unnamed: chat.id.is_none(),
            requested_window: chat.requested_window,
            subagent_limit: chat.subagent_limit,
            no_agents: crate::subagents::codex_off(chat),
            effort: chat.effort.clone(),
            model: chat.model.clone(),
            plan: Default::default(),
            modes,
            rights,
            mail: Default::default(),
            crew: Default::default(),
            outside: Default::default(),
            turns: Default::default(),
            commands,
            background: chat.background,
            chores: Default::default(),
            heeded: false,
            own: Own::None,
            helpers: Default::default(),
            ruled: Vec::new(),
            next: None,
            goal: Default::default(),
            stead: Default::default(),
            quiet: Instant::now(),
            gone: false,
            lock: None,
            deny,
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
    /// The user has picked another mode between two turns. Claude Code keeps the one that it
    /// has in what it does by itself, until it is told. Codex takes one only with a message.
    pub(crate) fn rule(&mut self, mode: Mode) {
        if self.provider == Provider::Claude && !self.background {
            self.rights.rule(mode)
        }
        self.rule_hands()
    }
    /// Between two turns: tells Claude Code of such a mode, and hears its answer. A pipe that
    /// is broken is noticed by the next look.
    pub(crate) fn pass_on(&mut self, out: &mut dyn Sink) {
        self.goal.tell(out);
        if self.provider != Provider::Claude {
            return;
        }
        if let Some(next) = self.next.take() {
            out.event(Event::Next(next))
        }
        for line in std::mem::take(&mut self.ruled) {
            if let Some(v) = json::parse(&line)
                && !self
                    .rights
                    .answered(&v, &mut self.pipe, out)
                    .unwrap_or(true)
            {
                self.rights.report(&v, out)
            }
        }
        // While it waits to be heard nobody reads what it answers.
        if !(self.speaks() && self.rights.changing()) {
            let id = self.id.as_deref();
            let _ = self.rights.poll(&mut self.pipe, &mut self.lock, id, out);
        }
    }
    /// The mode that counts for what it says by itself.
    pub(crate) fn heard_with(&mut self, mode: Mode) {
        if self.provider == Provider::Claude && !self.background {
            self.rights.heard_with(mode)
        }
    }
    /// Whether something of the last turn can still go on.
    pub(crate) fn loose(&self) -> bool {
        self.mail.loose()
    }
    /// The process is gone, so the next message needs a new one.
    pub(crate) fn ended(&mut self) -> bool {
        self.gone || self.pipe.ended()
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
                if let Some(hands) = &self.pipe.hands {
                    hands.lead(chat)
                }
                self.claude_ready(chat.rights(), out)
            }
            Provider::Acp(_) => Ok(Ready::Yes),
        }
    }
    /// Whether the connection can go on with the model and the effort of the chat. `crew`: its
    /// sub-agents still work.
    pub fn reconfigure(&mut self, chat: &Chat, crew: bool) -> bool {
        // Both CLIs read their concurrency limit at startup. Resume this same
        // session with the new setting before sending the next message.
        if self.account != chat.account
            || self.subagent_limit != chat.subagent_limit
            || self.no_agents != crate::subagents::codex_off(chat)
            // Another size is no reason to end sub-agents or to hold the message back. It
            // comes with the first message after them.
            || self.requested_window != chat.requested_window && !crew
            // While they cannot be read, it goes on with those that it has.
            || denied(chat).is_ok_and(|deny| deny != self.deny)
            || self.pipe.chrome != persona::chrome(chat)
            || self.pipe.hands.is_some() != hands::wanted(chat)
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
    /// Why this message cannot go to the assistant. The connection is still good.
    pub(crate) fn keeps(&self, text: &str) -> Option<&'static str> {
        claude_clear::refused(text, &self.pipe.clears)
    }
    pub fn send(
        &mut self,
        text: &str,
        pictures: &[Picture],
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        reply.state().progress.phase = "Yanıt bekleniyor".into();
        let result = match self.provider {
            Provider::Acp(_) => Err("ACP bağlantısı gerekli.".into()),
            Provider::Codex => self.codex_send(text, pictures, reply),
            Provider::Claude => picture::claude(text, pictures)
                .and_then(|content| self.claude_turn(text, &content, reply)),
        };
        self.pipe.behind();
        result
    }
    /// Something can still come before the next message.
    pub(crate) fn attends(&self) -> bool {
        !self.gone
            && (self.provider == Provider::Claude
                || !self.chores.rows().is_empty()
                || self.goal.active()
                || self.own != Own::None)
    }
    /// The assistant answers although nobody has asked, as after a command that it left
    /// running or for a goal. `listen` reads that.
    pub(crate) fn speaks(&self) -> bool {
        matches!(self.own, Own::Waits | Own::Asks)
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
            self.own = Own::Unheard;
            self.chores.unheard()
        } else if self.own == Own::Asks {
            self.unanswered()
        }
    }
    /// Ends a command that runs on by itself, or one of these sub-agents.
    pub(crate) fn end(&mut self, id: &str, crew: &Roster) -> Result<(), String> {
        if self.pipe.hands.as_ref().is_some_and(|hands| hands.end(id)) {
            return Ok(());
        }
        let way = way((self.provider, &self.chores, &self.turns), crew, id);
        end(way, &mut self.pipe)
    }
    /// The MCP servers that it has. None any more when its process is gone.
    pub(crate) fn servers(&self) -> &[Server] {
        if self.gone {
            &[]
        } else {
            self.pipe.servers.rows()
        }
    }
    /// Something about them is still to be asked or answered.
    pub(crate) fn tends(&self) -> bool {
        !self.gone && self.pipe.servers.busy()
    }
    /// What the user wants of one of them between two turns.
    pub(crate) fn order_server(&mut self, order: Order) -> Result<(), String> {
        let line = self.pipe.servers.order(order, self.provider);
        line.map_or(Ok(()), |line| self.pipe.send(&line))
    }
    /// Reads what the assistant has begun to say by itself, as a turn.
    pub(crate) fn listen(&mut self, reply: &mut (dyn Sink + '_)) -> Result<(), String> {
        reply.state().progress.phase = "Yanıt bekleniyor".into();
        self.hear_requests(reply)?;
        if self.own == Own::None {
            // Nothing was said after that.
            self.tell_refused(reply);
            return Ok(());
        }
        let result = if self.provider == Provider::Codex {
            self.codex_turn(None, reply)
        } else {
            self.own = Own::None;
            self.mail.listen();
            self.claude_lines(reply)
        };
        self.pipe.behind();
        result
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
        self.chores.comes();
        // Whether the program is still there is seen by the lines below.
        let thread = self.id.clone().unwrap_or_default();
        let _ = self.pipe.tend_servers(self.provider, &thread);
        if self.lonely() {
            self.unheard()
        }
        changed |= self.look_at_hands(r);
        let begun = Instant::now();
        let mut wait = Duration::ZERO;
        while begun.elapsed() < DRAIN {
            if self.speaks() {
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
                    if let Some(hands) = self.pipe.hands.take() {
                        hands.over(r)
                    }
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
                self.goal.see(&v, id);
                self.commands.see(&v, None);
                self.chores.codex(&v);
                changed |= self.helpers.codex(id, &v, r);
            } else {
                // A sub-agent or a turn that nobody has asked for can start one, too.
                self.outside.hear(&v);
                self.chores.details(&v);
            }
            let (mut keep, mut asks) = (false, false);
            if self.provider == Provider::Codex {
                let kept = self.hears() && beside::about(&v);
                self.pipe.servers.codex(&v, Some(id), kept);
            }
            match self.provider {
                _ if self.pipe.servers.heard(&v).is_some() => (),
                Provider::Claude if self.chores.claude(&v) => (),
                Provider::Claude if v["type"].text() == "prompt_suggestion" => {
                    let next = clean(v["suggestion"].text());
                    let ours = [id, ""].contains(&v["session_id"].text());
                    self.next = Some(next).filter(|next| ours && next.len() <= 4096)
                }
                Provider::Claude if v["type"].text() == "control_request" => {
                    asks = self.may_ask(&v, r);
                    if !asks {
                        self.turn_down(&v)
                    }
                }
                Provider::Claude
                    if v["type"].text() == "system"
                        && (v["session_id"].text().is_empty() || v["session_id"].text() == id)
                        && (["task_id", "tool_use_id", "agent_id"]
                            .iter()
                            .any(|k| r.contains(v[*k].text()))
                            | r.tells_flow(&v)) =>
                {
                    r.claude(&v);
                    self.crew.look(self.id.as_deref(), &self.cwd, r);
                    changed = true
                }
                Provider::Claude
                    if self.crew.answered(&v, r).is_some_and(|new| {
                        changed |= new;
                        true
                    }) => {}
                Provider::Claude if self.rights.concerns(&v) => self.ruled.push(line.clone()),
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
                        changed |= r.returned(&v) | r.spoke(&v) || r.rows.len() != known
                    }
                    keep = !aside
                }
                Provider::Codex
                    if codex_own::turn(&v, id).is_some_and(|turn| !self.turns.late(turn)) =>
                {
                    keep = self.own.codex(&v, self.heeded)
                }
                // The quota, what the user should know, and replies that came late. While
                // nobody hears, a line that is kept would come back at once and for ever.
                Provider::Codex
                    if self.hears()
                        && (v["method"].text().starts_with("account/")
                            || beside::about(&v)
                            || v["id"].exists() && !v["method"].exists()) =>
                {
                    keep = true
                }
                Provider::Codex if v["id"].exists() && v["method"].exists() => {
                    asks = self.may_ask(&v, r);
                    if !asks {
                        self.turn_down(&v)
                    }
                }
                _ => (),
            }
            if asks {
                self.waits(line)
            } else if keep {
                self.pipe.keep(line)
            }
        }
        changed
    }
    /// `input` is the message in the blocks of the App Server. Without one this reads a turn
    /// that Codex has begun by itself.
    fn codex_turn(
        &mut self,
        input: Option<&str>,
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        self.own = Own::None;
        let cwd = self.cwd.clone();
        let mut answer = codex_answer::Answer::default();
        let mut direction = codex_steer::Direction::default();
        loop {
            self.stead.over(self.model.as_deref(), reply.state());
            let mut steps = codex_steps::Steps::new(&cwd);
            let late = direction.late();
            let input = late.as_deref().or(input);
            let result = self.codex_lines(input, &mut steps, &mut answer, &mut direction, reply);
            // Finished, stopped or broken off: what was printed before still counts.
            for tool in steps.due(true) {
                reply.event(Event::Tool(tool))
            }
            if result.is_err() || !direction.goes_on(reply) {
                direction.back(reply);
                return result;
            }
            reply.state().progress.phase = "Yanıt bekleniyor".into();
        }
    }
    fn codex_begin(
        &mut self,
        id: &str,
        input: &str,
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        self.turn += 1;
        if self.turn == 4 {
            self.ask_limits()?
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
        ))
    }
    fn codex_lines(
        &mut self,
        input: Option<&str>,
        steps: &mut codex_steps::Steps<'_>,
        answer: &mut codex_answer::Answer,
        direction: &mut codex_steer::Direction,
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        let id = &*self.id.clone().ok_or("Codex kimliği eksik.")?;
        if let Some(input) = input {
            self.codex_begin(id, input, reply)?
        }
        let mut turn = String::new();
        let mut patches = codex_work::Patches::new();
        let mut commands = std::collections::HashSet::new();
        let mut decisions = std::collections::HashSet::new();
        let mut commentary = String::new();
        let mut remarked = false;
        let mut draft = codex_plan::Draft::default();
        // What the turn before this one has changed, when a message came too late for that.
        let earlier = self.reported_diff.len();
        self.tell_refused(reply);
        loop {
            let result = self.pipe.read_poll(Some(reply), None, |pipe, sink| {
                for tool in steps.due(false) {
                    sink.event(Event::Tool(tool))
                }
                end_asked((self.provider, &self.chores, &self.turns), pipe, sink)?;
                pipe.servers_asked(Provider::Codex, id, sink)?;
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
            // A message can go into a step for a goal that runs already. What that says before
            // Codex names it counts as well. It is not `turn` yet: it can still end without it.
            let here = match &*turn {
                "" => self.turns.runs_in(id),
                turn => turn,
            };
            self.goal.see(&v, id);
            self.goal.tell(reply);
            if self.chores.codex(&v) {
                reply.event(Event::Chores(self.chores.rows().to_vec()))
            }
            self.commands.see(&v, Some(&mut *reply));
            if reply.state().progress.agents.codex_turn(id, &v) {
                reply.agents()
            }
            if direction.settle(&v, &turn, reply) {
                continue;
            }
            self.pipe.hear_servers(&v, Some(id), reply);
            if self.limits(&v, reply)
                || self.pipe.warned(&v, reply)
                || self.pipe.servers_heard(&v, reply)
            {
                continue;
            }
            if v["id"].exists() {
                if v["method"].exists() {
                    let p = &v["params"];
                    let theirs = reply.state().progress.agents.contains(p["threadId"].text());
                    let asks = codex_ask::ours(&v, id, here, &commands)
                        || theirs && self.helpers.crew.asks(&v);
                    let active =
                        asks && decisions.len() < 2048 && decisions.insert(v["id"].encode());
                    let diff = if theirs {
                        self.helpers.crew.patch(p)
                    } else {
                        patches.get(p["itemId"].text()).map(String::as_str)
                    };
                    let active = active.then_some(&mut *reply);
                    let refused = codex_ask::control(&mut self.pipe, &v, active, diff)?;
                    // A request of an MCP server can come without a turn.
                    let ours = !here.is_empty()
                        && (theirs
                            || p["threadId"].text() == id
                                && (p["turnId"].text() == here || !p["turnId"].exists()));
                    let told = refused.filter(|_| ours).and_then(|why| {
                        let step = steps.refused(&v, why);
                        step.or_else(|| codex_work::refused(&v, why).filter(|_| theirs))
                    });
                    if let Some(tool) = told {
                        reply.event(Event::Tool(tool))
                    }
                } else if v["id"].number::<u32>() == Some(self.turn) {
                    if v["error"].exists() {
                        let unclear = self.codex_failed(&v["error"], reply) == Kind::Unknown;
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
                    self.modes.accepted();
                    direction.begun(reply);
                    self.codex_named(id, &turn, reply)
                }
                continue;
            }
            let p = &v["params"];
            // One that an earlier turn has begun can end in this one.
            let all = &reply.state().progress.agents;
            let known = [&p["threadId"], &p["item"]["agentThreadId"]];
            let known = known.iter().any(|thread| all.contains(thread.text()));
            if matches!(v["method"].text(), "item/started" | "item/completed")
                && matches!(
                    p["item"]["type"].text(),
                    "collabAgentToolCall" | "subAgentActivity"
                )
                && ((p["threadId"].text() == id && !here.is_empty() && p["turnId"].text() == here)
                    || known)
            {
                let hud = reply.state();
                hud.progress.agents.led(&hud.model, &hud.effort);
                hud.progress.agents.codex(id, p);
                reply.agents();
                continue;
            }
            if p["threadId"].text() != id {
                if reply.state().progress.agents.contains(p["threadId"].text()) {
                    self.helpers.crew.see(v["method"].text(), p)
                }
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
                        if tool.kind == "commandExecution" && other == here && !here.is_empty() {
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
            let method = v["method"].text();
            if method == "item/completed"
                && let Some(list) = questions::standing(&p["item"])
            {
                reply.event(Event::Standing(list))
            }
            // Only the explicitly public commentary phase belongs in progress.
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
                    if !here.is_empty() && other == here =>
                {
                    codex_work::keep(&mut patches, p)
                }
                "item/completed" if p["item"]["type"].text() == "fileChange" => {
                    patches.remove(p["item"]["id"].text());
                }
                "error" if p["willRetry"].yes() => answer.broke(),
                "item/agentMessage/delta" => {
                    answer.delta(p["itemId"].text(), p["delta"].text(), reply)
                }
                "item/completed" if p["item"]["type"].text() == "agentMessage" => {
                    answer.done(p["item"]["id"].text(), p["item"]["text"].text(), reply)
                }
                "turn/diff/updated" if !here.is_empty() && other == here => {
                    self.reported_diff.truncate(earlier);
                    let diff = p["diff"].text();
                    if earlier + diff.len() <= 90 * 1024 {
                        self.reported_diff.push_str(diff)
                    }
                }
                "thread/settings/updated" => self.modes.report(&p["threadSettings"], reply),
                "turn/started" => {
                    if input.is_none() && turn.is_empty() {
                        turn = p["turn"]["id"].text().into();
                        self.codex_named(id, &turn, reply)
                    }
                    self.modes.begun(reply)
                }
                "model/rerouted" if !p["toModel"].text().is_empty() => {
                    self.stead.put(p["toModel"].text(), reply)
                }
                "hook/completed" => {
                    if let Some(news) = hooks::codex(&p["run"]) {
                        reply.event(Event::Notice(news))
                    }
                }
                "thread/compacted" => {
                    reply.state().invalidate();
                    reply.refresh();
                }
                "item/completed" if p["item"]["type"].text() == "contextCompaction" => {
                    reply.state().invalidate();
                    reply.refresh();
                }
                "thread/tokenUsage/updated" if !here.is_empty() && other == here => {
                    reply.state().codex_usage(&p["tokenUsage"]);
                    reply.refresh();
                }
                "turn/completed" if !turn.is_empty() && p["turn"]["id"].text() == turn => {
                    if p["turn"]["status"].text() == "completed" {
                        direction.wait(&mut self.pipe, &turn, reply);
                        return Ok(());
                    }
                    self.codex_failed(&p["turn"]["error"], reply);
                    return Err(format!(
                        "Codex turu tamamlanmadı. {}",
                        clean(p["turn"]["error"]["message"].text())
                    ));
                }
                _ => {}
            }
        }
    }
    /// Now a message can go into the turn, and a copy of the chat can end with it.
    fn codex_named(&mut self, id: &str, turn: &str, reply: &mut (dyn Sink + '_)) {
        // Its log grows from now on. Whoever shows this chat has to know that it is this one.
        if std::mem::take(&mut self.unnamed) && safe_id(id) {
            reply.event(Event::Session(id.into()))
        }
        reply.event(Event::Mark(fork::Fork::new(id, Some(turn))));
        if self.pipe.offers.steer && !turn.is_empty() {
            reply.steering(Steering::Ready)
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
        let mut words = claude_text::Words::default();
        let mut edits = edits::Edits::default();
        let mut steps = claude_steps::Steps::default();
        let mut refused = false;
        let mut summary = claude_compact::Summary::default();
        // The error that Claude Code named last.
        let mut named = String::new();
        let mut safety = claude_full::Safety::default();
        self.plan.begin();
        self.crew.begin();
        self.tell_refused(reply);
        loop {
            // Nobody watches a task in the background.
            let limit = self.background.then_some(600);
            let result = self.pipe.read_poll(Some(reply), limit, |pipe, sink| {
                if self.background {
                    return Ok(());
                }
                end_asked((self.provider, &self.chores, &self.turns), pipe, sink)?;
                pipe.servers_asked(Provider::Claude, "", sink)?;
                let id = self.id.as_deref();
                self.rights.poll(pipe, &mut self.lock, id, sink)?;
                pipe.hear_hands(&self.rights, sink);
                let crew = &mut sink.state().progress.agents;
                if self.outside.look(crew) | self.crew.count(id, &self.cwd, crew) {
                    sink.agents()
                }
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
            self.outside.hear(&v);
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
            if let Some(new) = self.crew.answered(&v, &mut reply.state().progress.agents) {
                if new {
                    reply.agents()
                }
                continue;
            }
            if self.pipe.servers_heard(&v, reply) {
                continue;
            }
            if self.mail.see(&v, reply) {
                self.rights.begun(reply)?
            }
            let came = self.chores.comes() | self.chores.details(&v);
            if self.chores.plans(&v) || came {
                reply.event(Event::Chores(self.chores.rows().to_vec()))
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
                self.claude_crew(&v, reply)?;
                reply.agents();
            }
            let crew = &mut reply.state().progress.agents;
            if crew.returned(&v) | crew.spoke(&v) {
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
            safety.observe(&v);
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
            if let Some(news) = hooks::claude(&v).or_else(|| claude_stead::read(&v)) {
                reply.event(Event::Notice(news))
            }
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
                    self.pipe.missing(&v, reply);
                    if self.pipe.servers.claude(&v) {
                        self.pipe.tell_servers(reply)
                    }
                    self.claude_named(reply)?;
                    self.rights.opened(&v, self.mail.ours(), reply)?
                }
                "system" if v["subtype"].text() == "status" => {
                    self.rights.report(&v, reply);
                    summary.see(&v, reply)
                }
                // The first list can be partial while extensions still load.
                "system" if v["subtype"].text() == "commands_changed" => {
                    reply.event(Event::Commands(claude_clear::without(&v["commands"])))
                }
                "system" if v["subtype"].text() == "compact_boundary" => summary.see(&v, reply),
                "assistant" => {
                    let told = words.whole(&v, reply);
                    let mut parts = v["message"]["content"].items().iter();
                    if (told || parts.any(|p| !p["text"].text().trim().is_empty()))
                        && let Some(at) = self
                            .id
                            .as_deref()
                            .and_then(|id| fork::Fork::new(id, Some(v["uuid"].text())))
                    {
                        reply.event(Event::Mark(Some(at)))
                    }
                    named = v["error"].text().into();
                    if !claude_full::written(&v["message"]) {
                        continue;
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
                    if v["event"]["delta"]["type"].text() == "text_delta" {
                        reply.state().progress.phase = "Yanıt yazılıyor".into()
                    }
                    words.event(&v, reply)
                }
                "result" if self.mail.superseded(&v) => continue,
                "result" if self.mail.other(&v) => words.next(),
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
                        let failure = claude_full::judge(&v, &named, refused, &safety);
                        let unbegun = self.id.is_none() && failure.kind == Kind::Unknown;
                        let why = reason(&v);
                        failure::tell(failure, &why, reply);
                        let what = if unbegun {
                            UNBEGUN
                        } else {
                            "Claude yanıtı alınamadı."
                        };
                        return Err(format!("{what} {why}"));
                    }
                    words.end(summary.answer(v["result"].text()), reply);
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
                    reply.state().progress.phase = "Yanıt bekleniyor".into()
                }
                _ => {}
            }
        }
    }
}
