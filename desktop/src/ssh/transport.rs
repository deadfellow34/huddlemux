//! One OpenSSH exec channel. A watchdog owns Child, so Stop also works
//! while the pipe writer is blocked or SSH is waiting for the server.
use super::{Profile, follow};
use crate::remote::Channel;
use huddlemux_core::{
    remote::bridge::{
        MAX_FRAME, MAX_REQUEST, VERSION, copies, frame, roads, silence, slow, tree, turns,
    },
    system, tidy,
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// So long a command may take to end when there is nothing more to say to it.
const GRACE: Duration = Duration::from_secs(1);
const LOST: &str = "SSH bağlantısı kesildi. Son isteğin sonucunu geçmişten doğrula.";
const LATE: &str = "SSH yanıtı gecikti. Yeniden bağlanıp son durumu kontrol et.";
const VERSION_ERR: &str =
    "Uzak bilgisayardaki Huddlemux CLI bu sürümle konuşmuyor. Orada güncelleyip yeniden dene.";
const GREETS: &str = "Uzak bilgisayarın kabuğu bağlanırken metin yazdırıyor, bu da bağlantıyı bozuyor. Orada .bashrc veya .zshenv gibi dosyalarda etkileşimsiz kabuk için yazdırmayı kapatıp yeniden dene.";
/// So many lines and bytes a shell over there may print before the program answers.
const GREETING: (usize, usize) = (200, 64 * 1024);
pub type Cancel = Arc<AtomicBool>;
pub struct Pipe {
    stop: Cancel,
    queue: Arc<Dispatcher>,
}

pub(crate) const FULL: &str = "SSH istek sırası dolu. Birazdan yeniden dene.";
/// Nothing is wrong over there, only too much was asked at the same time.
pub(crate) fn crowded(why: &str) -> bool {
    why == FULL
}
/// What the program over there answers from its memory and from the logs, and how long it
/// may take for that. The line itself is watched by ssh, so only a program that hangs is late.
const QUICK: [&str; 21] = [
    silence::ALIVE,
    "hello",
    "select",
    "list",
    "read",
    "new",
    "send",
    "poll",
    "watch",
    "follow",
    "listen",
    "aide",
    huddlemux_core::remote::bridge::CHORE_LOG,
    huddlemux_core::remote::bridge::MCP,
    "ledger",
    "queue",
    "receipt",
    "runs",
    "cancel",
    "answer",
    "grant",
];
const SOON: Duration = Duration::from_secs(25);
/// For everything else other programs run over there: the hooks of a commit, a query, `gh`.
/// The longest that the host lets one run is 15 minutes.
const LATEST: Duration = Duration::from_secs(16 * 60);
fn patience(request: &Value) -> Duration {
    let quick = request["op"].as_str().is_some_and(|op| QUICK.contains(&op));
    if quick { SOON } else { LATEST }
}
type Reply = Result<Value, String>;
struct Job {
    request: Value,
    since: Instant,
    listeners: Vec<mpsc::SyncSender<Reply>>,
}
impl Job {
    fn urgent(&self) -> bool {
        matches!(
            self.request["op"].as_str(),
            Some("cancel" | "answer" | "grant")
        )
    }
    fn complete(self, result: Reply) {
        let mut listeners = self.listeners.into_iter();
        if let Some(first) = listeners.next() {
            for tx in listeners {
                let _ = tx.send(result.clone());
            }
            let _ = first.send(result);
        }
    }
}

#[derive(Default)]
struct Dispatcher {
    jobs: Mutex<Vec<Job>>,
    ready: Condvar,
    #[cfg(test)]
    waiting: Option<mpsc::Sender<()>>,
    sample: Mutex<Option<(u32, u32, i64)>>,
    /// After so long without a request the host hears that the window is still there. Empty for
    /// an older host, which does not ask for it.
    speaks: OnceLock<Duration>,
    /// Until when the request that is on its way has to be answered. The others wait for it.
    due: Mutex<Option<Instant>>,
}
impl Dispatcher {
    fn submit(
        &self,
        request: Value,
        tx: mpsc::SyncSender<Reply>,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let mut jobs = self.jobs.lock().map_err(|_| LOST)?;
        if matches!(
            request["op"].as_str(),
            Some("poll" | "list" | "runs" | "receipt")
        ) && let Some(job) = jobs.last_mut().filter(|j| j.request == request)
            && job.listeners.len() < 16
        {
            job.listeners.push(tx);
            return Ok(());
        }
        let job = Job {
            request,
            since: Instant::now(),
            listeners: vec![tx],
        };
        // Controls have already dismissed their UI. A verification poll collects
        // a running job and releases its server slot. Wait for local admission
        // in both cases, without replaying a request that went over the wire.
        let capacity = if job.urgent() { 16 } else { 12 };
        if jobs.len() >= capacity && !job.urgent() && job.request["op"] != "verify_poll" {
            return Err(FULL.into());
        }
        while jobs.len() >= capacity && !stop.load(Ordering::Acquire) {
            #[cfg(test)]
            if let Some(tx) = &self.waiting {
                let _ = tx.send(());
            }
            jobs = self
                .ready
                .wait_timeout(jobs, Duration::from_millis(100))
                .map_err(|_| LOST)?
                .0;
        }
        if stop.load(Ordering::Acquire) {
            return Err(LOST.into());
        }
        jobs.push(job);
        self.ready.notify_all();
        Ok(())
    }
    fn next(&self, stop: &AtomicBool) -> Option<Job> {
        let mut jobs = self.jobs.lock().ok()?;
        let since = Instant::now();
        while !stop.load(Ordering::Acquire) {
            let left = self.speaks.get().map(|n| n.saturating_sub(since.elapsed()));
            if !jobs.is_empty() {
                let index = jobs.iter().position(Job::urgent).unwrap_or(0);
                let job = jobs.remove(index);
                self.ready.notify_all();
                return Some(job);
            }
            if left.is_some_and(|left| left.is_zero()) {
                return Some(Job {
                    request: json!({"op":silence::ALIVE}),
                    since: Instant::now(),
                    listeners: Vec::new(),
                });
            }
            let pause = Duration::from_secs(1);
            jobs = self
                .ready
                .wait_timeout(jobs, left.map_or(pause, |left| left.min(pause)))
                .ok()?
                .0;
        }
        None
    }
    fn sent(&self, request: &Value) -> Instant {
        let now = Instant::now();
        if let Ok(mut due) = self.due.lock() {
            *due = Some(now + patience(request))
        }
        now
    }
    fn overdue(&self, now: Instant) -> bool {
        self.due
            .lock()
            .is_ok_and(|due| due.is_some_and(|at| now >= at))
    }
    fn answered(&self, job: &Job, sent: Instant) {
        if let Ok(mut due) = self.due.lock() {
            *due = None
        }
        let ms = |d: Duration| d.as_millis().min(u32::MAX as u128) as u32;
        if let Ok(mut sample) = self.sample.lock() {
            *sample = Some((
                ms(sent.duration_since(job.since)),
                ms(sent.elapsed()),
                huddlemux_core::time::now(),
            ));
        }
    }
}
impl Pipe {
    pub fn latency_ms(&self) -> Option<u32> {
        self.timing().map(|(q, r, _)| q.saturating_add(r))
    }
    pub(crate) fn timing(&self) -> Option<(u32, u32, i64)> {
        *self.queue.sample.lock().ok()?
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        self.close()
    }
}
pub(super) fn executable() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let path = {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
        }
        let mut buf = [0u16; 512];
        // SAFETY: the output buffer holds the supplied number of UTF-16 units.
        let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return Err("Windows sistem dizini bulunamadı.".into());
        }
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
            .join("OpenSSH")
            .join("ssh.exe")
    };
    #[cfg(not(windows))]
    let path = PathBuf::from("/usr/bin/ssh");
    #[cfg(all(feature = "visual-test", not(windows)))]
    let path = crate::visual::ssh_program().unwrap_or(path);
    if !system::valid(&path) {
        return Err("Sistem OpenSSH istemcisi bulunamadı. Windows İsteğe Bağlı Özellikler’den OpenSSH İstemcisi’ni kur.".into());
    }
    Ok(path)
}
/// What the connection itself writes into every request. Under one of these names a request
/// would lose what it asks for.
const OURS: [&str; 3] = ["id", "v", "server"];
const MISSING: &str = "SSH çalışıyor, ama uzak bilgisayarda Huddlemux CLI bulunamadı. Orada kur ve proje klasöründe huddlemux ssh çalıştır.";
const SHUT: &str = "SSH çalışıyor, ama oradaki hesap Huddlemux’u başlatmadı. Anahtarın ya da hesabın orada tek bir komutla kısıtlı olabilir.";
// Never interpolate a host, user, project, environment value or message into a command.
/// The program as the shell over there finds it, and where the installers put it, in the
/// words of each kind of shell. Older Ortak installations are also tried for compatibility.
const NAMED: &str = "huddlemux";
const LEGACY_NAMED: &str = "ortak";
const UNIX_USER: &str = r#""$HOME/.local/bin/huddlemux""#;
const LEGACY_UNIX_USER: &str = r#""$HOME/.local/bin/ortak""#;
const WINDOWS_CMD: &str = r#""%LOCALAPPDATA%\Programs\Huddlemux CLI\bin\huddlemux.exe""#;
const WINDOWS_PS: &str = r#"& "$env:LOCALAPPDATA\Programs\Huddlemux CLI\bin\huddlemux.exe""#;
/// The shell that comes with Git for Windows.
const WINDOWS_SH: &str = r#""$LOCALAPPDATA/Programs/Huddlemux CLI/bin/huddlemux.exe""#;
const LEGACY_WINDOWS_CMD: &str = r#""%LOCALAPPDATA%\Programs\Ortak CLI\bin\ortak.exe""#;
const LEGACY_WINDOWS_PS: &str = r#"& "$env:LOCALAPPDATA\Programs\Ortak CLI\bin\ortak.exe""#;
const LEGACY_WINDOWS_SH: &str = r#""$LOCALAPPDATA/Programs/Ortak CLI/bin/ortak.exe""#;

/// Why a command over there had no answer.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Fault {
    /// Words that stay as they are: of the program itself, or of this computer.
    Told(String),
    /// OpenSSH did not get there.
    Way(&'static str),
    /// No Ortak answered. `tries`: where else it may be.
    Nobody {
        reason: &'static str,
        tries: &'static [&'static str],
    },
}
impl From<String> for Fault {
    fn from(reason: String) -> Self {
        Self::Told(reason)
    }
}
impl From<&str> for Fault {
    fn from(reason: &str) -> Self {
        Self::Told(reason.into())
    }
}
impl Fault {
    /// By how the command ended. A shell says what it does not find in the language of its
    /// computer, so its words decide nothing.
    pub(super) fn of(code: Option<i32>, err: &[u8]) -> Self {
        // The name between the words of any language, also in the wide signs of Windows.
        let text: Vec<u8> = err.iter().filter(|b| **b != 0).copied().collect();
        let text = text.to_ascii_lowercase();
        let named = [NAMED, LEGACY_NAMED]
            .iter()
            .any(|name| text.windows(name.len()).any(|w| w == name.as_bytes()));
        let silent = text.trim_ascii().is_empty();
        let (reason, tries): (_, &[_]) = match code {
            // OpenSSH itself, or nobody waited for the end.
            None | Some(255) => return Self::Way(diagnose(err)),
            _ if refuses(err) => return Self::Told(VERSION_ERR.into()),
            // No shell ends like this when it finds nothing.
            Some(0) => (SHUT, &[]),
            // Every shell of Unix but csh ends with this, and none of Windows.
            Some(127) => (
                MISSING,
                &[
                    UNIX_USER,
                    WINDOWS_SH,
                    LEGACY_NAMED,
                    LEGACY_UNIX_USER,
                    LEGACY_WINDOWS_SH,
                ],
            ),
            _ if named || silent => (
                MISSING,
                &[
                    WINDOWS_CMD,
                    WINDOWS_PS,
                    UNIX_USER,
                    LEGACY_NAMED,
                    LEGACY_WINDOWS_CMD,
                    LEGACY_WINDOWS_PS,
                    LEGACY_UNIX_USER,
                ],
            ),
            // Perhaps a key or an account that may only run something else.
            _ => (
                SHUT,
                &[
                    WINDOWS_CMD,
                    WINDOWS_PS,
                    UNIX_USER,
                    LEGACY_NAMED,
                    LEGACY_WINDOWS_CMD,
                    LEGACY_WINDOWS_PS,
                    LEGACY_UNIX_USER,
                ],
            ),
        };
        Self::Nobody { reason, tries }
    }
    fn words(self) -> String {
        match self {
            Self::Told(reason) => reason,
            Self::Way(reason) | Self::Nobody { reason, .. } => reason.into(),
        }
    }
}
/// Whether a Huddlemux (or older Ortak) says no in its own words: `huddlemux · …` or
/// `ortak · …`. The dot is no ASCII in any code page, and what a shell says of the program
/// has none there.
fn refuses(err: &[u8]) -> bool {
    let mut lines = err.split(|b| *b == b'\n').map(<[u8]>::trim_ascii_start);
    lines.any(|l| {
        let rest = l
            .strip_prefix(b"huddlemux ".as_slice())
            .or_else(|| l.strip_prefix(b"ortak ".as_slice()));
        rest.is_some_and(|rest| rest.first().is_some_and(|b| !b.is_ascii()))
    })
}
/// Runs a command with the program as the shell finds it and, as long as none has answered,
/// from the fixed places. `run` gets nothing but our own constants. Says as well whether it
/// was one of those places.
pub(super) fn seek<T>(
    stop: &Cancel,
    mut run: impl FnMut(&'static str) -> Result<T, Fault>,
) -> Result<(T, bool), String> {
    let first = match run(NAMED) {
        Ok(answer) => return Ok((answer, false)),
        Err(fault) => fault,
    };
    if let Fault::Nobody { tries, .. } = first {
        for place in tries {
            if stop.load(Ordering::Acquire) {
                break;
            }
            match run(place) {
                Ok(answer) => return Ok((answer, true)),
                Err(Fault::Told(reason)) => return Err(reason),
                // A line for another kind of shell may end in any way.
                Err(_) => {}
            }
        }
    }
    Err(first.words())
}
/// OpenSSH on its way to this computer, with a fixed line for the shell over there.
pub(super) fn command(p: &Profile, line: &str) -> Result<Command, String> {
    let args = arguments(p, line)?;
    #[cfg(all(test, unix))]
    let args = super::install::tests::real::own_files(args);
    let mut cmd = Command::new(executable()?);
    cmd.args(args)
        .env_remove("SSH_ASKPASS")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("LC_ALL", "C")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}
impl Profile {
    /// OpenSSH with a port of this computer that leads to one over there, on the same way as
    /// the connection itself. `there` is one of the addresses that computer has for itself.
    pub(crate) fn tunnel(
        &self,
        local: u16,
        there: &'static str,
        remote: u16,
    ) -> Result<Command, String> {
        let args = self.tunnel_args(local, there, remote)?;
        let mut cmd = Command::new(executable()?);
        cmd.args(args)
            .env_remove("SSH_ASKPASS")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("LC_ALL", "C");
        Ok(cmd)
    }
    fn tunnel_args(&self, local: u16, there: &str, remote: u16) -> Result<Vec<String>, String> {
        let mut args = arguments(self, "")?;
        // There is no line for the shell over there, and this forwarding is meant.
        args.pop();
        let none = args
            .iter_mut()
            .find(|arg| *arg == "ClearAllForwardings=yes");
        *none.ok_or("Geçersiz tünel bağlantısı veya port.")? = "ExitOnForwardFailure=yes".into();
        let way = format!("127.0.0.1:{local}:{there}:{remote}");
        args.splice(0..0, ["-N".into(), "-L".into(), way]);
        Ok(args)
    }
}
fn arguments(p: &Profile, line: &str) -> Result<Vec<String>, String> {
    p.validate()?;
    let mut args = [
        "-T",
        "-F",
        "none",
        "-a",
        "-x",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ClearAllForwardings=yes",
        "-o",
        "ForwardAgent=no",
        "-o",
        "PermitLocalCommand=no",
        "-o",
        "ProxyCommand=none",
        "-o",
        "ProxyJump=none",
        "-o",
        "UpdateHostKeys=no",
        "-o",
        "ConnectTimeout=8",
        "-o",
        "ServerAliveInterval=8",
        "-o",
        "ServerAliveCountMax=2",
        "-o",
        "PreferredAuthentications=publickey",
        "-p",
    ]
    .map(str::to_string)
    .to_vec();
    args.extend([
        p.port.clone(),
        "-l".into(),
        p.user.clone(),
        p.host.clone(),
        line.into(),
    ]);
    Ok(args)
}
impl Profile {
    /// The same way for a person at a terminal: the program and what it is given. Nothing is
    /// looser than for Ortak itself, only that the other side has a terminal as well.
    pub(crate) fn seat(&self, line: &str) -> Result<(PathBuf, Vec<String>), String> {
        let mut args = arguments(self, line)?;
        args[0] = "-t".into();
        Ok((executable()?, args))
    }
}
const CHANGED: &str = "Uzak bilgisayarın kimliği değişti. Bağlantı durduruldu.";
pub(super) const UNKNOWN: &str =
    "Uzak bilgisayar henüz tanınmıyor. Kimliğini aşağıdaki adımlarla doğrula, sonra bağlan.";
const AUTH: &str = "Uzak bilgisayar girişi kabul etmedi. Kullanıcı adı doğruysa anahtarını aşağıdaki adımlarla oraya ekle. Anahtarın parolalıysa ssh-agent çalışıyor olmalı.";
const QUIET: &str = "Uzak bilgisayar yanıt vermedi. Açık ve aynı ağda olduğundan emin ol.";
/// Nothing of a sign-in was tried yet.
const AWAY: &str =
    "SSH bağlantısı kurulamadı. Adresi, portu ve uzak bilgisayardaki SSH sunucusunu kontrol et.";
/// What went wrong, for tests and pictures.
#[cfg(any(test, feature = "visual-test"))]
#[derive(Clone, Copy)]
pub(crate) enum Trouble {
    Changed,
    Unknown,
    Refused,
    Missing,
    Outdated,
}
#[cfg(any(test, feature = "visual-test"))]
impl Trouble {
    pub fn words(self) -> &'static str {
        match self {
            Self::Changed => CHANGED,
            Self::Unknown => UNKNOWN,
            Self::Refused => AUTH,
            Self::Missing => MISSING,
            Self::Outdated => VERSION_ERR,
        }
    }
}
pub(super) fn help_step(reason: &str) -> super::Step {
    match reason {
        UNKNOWN | CHANGED => super::Step::Verify,
        AUTH => super::Step::Key,
        _ => super::Step::Device,
    }
}
pub(super) fn changed(reason: &str) -> bool {
    reason == CHANGED
}
/// It did not accept the key, so whose it is has been checked before.
pub(super) fn refused(reason: &str) -> bool {
    reason == AUTH
}
/// What went wrong, with the address of the computer it is about.
pub(super) fn told(reason: &str, address: &str) -> String {
    match reason.strip_prefix("Uzak bilgisayar ") {
        Some(rest) => format!("{address} {rest}"),
        None => reason.to_owned(),
    }
}
/// Nothing went wrong: it is only the first time.
pub(super) fn unknown(reason: &str) -> bool {
    reason == UNKNOWN
}
/// The program over there does not know what was asked.
pub(super) fn outdated(reason: &str) -> bool {
    reason == VERSION_ERR
}
/// The key, or the account, runs something else than what is asked for.
pub(super) fn shut(reason: &str) -> bool {
    reason == SHUT
}
/// There is no Ortak over there.
pub(super) fn missing(reason: &str) -> bool {
    reason == MISSING
}
/// What OpenSSH itself says. It speaks English, see `command`.
pub(super) fn diagnose(bytes: &[u8]) -> &'static str {
    let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    if text.contains("identification has changed") || text.contains("offending ") {
        CHANGED
    } else if text.contains("host key verification") || text.contains("known for") {
        UNKNOWN
    } else if ["permission denied", "publickey", "authentication failures"]
        .iter()
        .any(|words| text.contains(words))
    {
        AUTH
    } else if text.contains("timed out") || text.contains("not responding") {
        QUIET
    } else if [
        "connect to host",
        "could not resolve hostname",
        "kex_exchange_identification",
        "banner exchange",
    ]
    .iter()
    .any(|words| text.contains(words))
    {
        AWAY
    } else {
        "SSH bağlantısı kurulamadı. Uzak bilgisayardaki SSH sunucusunu kontrol edip yeniden dene."
    }
}
#[cfg(any(test, feature = "visual-test"))]
pub(crate) fn asleep() -> &'static str {
    QUIET
}
/// Only the network was in the way, and nobody was asked to let the user in. That passes.
pub(super) fn passes(reason: &str) -> bool {
    [QUIET, AWAY, LOST, LATE].contains(&reason)
}
/// The next answer. Nothing but answers may come.
fn answer(out: &mut impl BufRead) -> Result<Value, &'static str> {
    let line = frame(out, MAX_FRAME).map_err(|_| VERSION_ERR)?;
    serde_json::from_slice(&line.ok_or(LOST)?).map_err(|_| VERSION_ERR)
}
/// The first one. The files of a shell can print something before the program begins.
/// `greeted` tells that this has happened.
fn first_answer(out: &mut impl BufRead, greeted: &AtomicBool) -> Result<Value, &'static str> {
    let (mut lines, mut bytes) = GREETING;
    loop {
        let line = frame(out, MAX_FRAME).map_err(|_| VERSION_ERR)?;
        let line = line.ok_or(LOST)?;
        if let Ok(v) = serde_json::from_slice::<Value>(&line)
            && v.is_object()
        {
            return Ok(v);
        }
        greeted.store(true, Ordering::Release);
        if lines == 0 || line.len() > bytes {
            return Err(GREETS);
        }
        (lines, bytes) = (lines - 1, bytes - line.len())
    }
}
impl Pipe {
    pub fn connect(p: &Profile, stop: Cancel) -> Result<(Arc<Self>, Value), String> {
        // Another channel is eligible only before hello, when no Ortak has answered.
        let open = |program: &str| Self::open(p, stop.clone(), program);
        let ((pipe, mut hello), placed) = seek(&stop, open)?;
        if placed {
            hello["user_install"] = json!(true)
        }
        Ok((pipe, hello))
    }
    fn open(p: &Profile, cancel: Cancel, program: &str) -> Result<(Arc<Self>, Value), Fault> {
        Self::over(command(p, &format!("{program} remote stdio"))?, cancel)
    }
    fn over(mut cmd: Command, cancel: Cancel) -> Result<(Arc<Self>, Value), Fault> {
        if cancel.load(Ordering::Acquire) {
            return Err(LOST.into());
        }
        let stop = Cancel::default();
        let mut child = system::background(cmd.stdin(Stdio::piped()))
            .spawn()
            .map_err(|_| "Sistem OpenSSH istemcisi başlatılamadı.")?;
        let mut stdin = child.stdin.take().ok_or(LOST)?;
        let mut stdout = BufReader::new(child.stdout.take().ok_or(LOST)?);
        let said = super::once::read(child.stderr.take().ok_or(LOST)?, 8192);
        let quit = stop.clone();
        let (tell, ended) = mpsc::channel();
        thread::spawn(move || {
            let code = loop {
                let gone = quit.load(Ordering::Acquire) || cancel.load(Ordering::Acquire);
                match child.try_wait() {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) if !gone => thread::sleep(Duration::from_millis(80)),
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                }
            };
            quit.store(true, Ordering::Release);
            let _ = tell.send(Fault::of(code, &said.join().unwrap_or_default()));
        });
        let queue = Arc::new(Dispatcher::default());
        let rx = queue.clone();
        let quit = stop.clone();
        let greeted = Cancel::default();
        let greets = greeted.clone();
        thread::spawn(move || {
            let mut nonce = String::new();
            let mut id = 1_u64;
            while let Some(mut job) = rx.next(&quit) {
                let mut request = job.request.take();
                if quit.load(Ordering::Acquire) {
                    break;
                }
                request["id"] = json!(id);
                request["v"] = json!(VERSION);
                request["server"] = json!(nonce);
                let Ok(wire) = serde_json::to_vec(&request) else {
                    job.complete(Err(LOST.into()));
                    break;
                };
                // Nothing went over the wire. Other chats may still be running
                // on this connection and the next request can use the same id.
                if wire.len() >= MAX_REQUEST {
                    job.complete(Err("SSH isteği boyut sınırını aştı.".into()));
                    continue;
                }
                let sent = rx.sent(&request);
                let response = (|| {
                    stdin
                        .write_all(&wire)
                        .and_then(|_| stdin.write_all(b"\n"))
                        .and_then(|_| stdin.flush())
                        .map_err(|_| LOST)?;
                    let mut v = match nonce.is_empty() {
                        true => first_answer(&mut stdout, &greets)?,
                        false => answer(&mut stdout)?,
                    };
                    let server = v["server"].as_str().ok_or(VERSION_ERR)?;
                    if v["v"] != VERSION
                        || v["seq"] != id
                        || v["id"] != id
                        || server.len() != 24
                        || (!nonce.is_empty() && server != nonce)
                        || v["key"].as_u64() != Some(request["key"].as_u64().unwrap_or(0))
                    {
                        return Err(VERSION_ERR);
                    }
                    if nonce.is_empty() {
                        nonce = server.to_owned()
                    }
                    Ok(v.take())
                })();
                rx.answered(&job, sent);
                let failed = response.is_err();
                job.complete(response.map_err(String::from));
                if failed {
                    break;
                }
                id += 1;
            }
            // How the command ends tells what went wrong, so it may end by itself.
            drop(stdin);
            let since = Instant::now();
            while !quit.load(Ordering::Acquire) && since.elapsed() < GRACE {
                thread::sleep(Duration::from_millis(20))
            }
            quit.store(true, Ordering::Release);
        });
        let peer = Arc::new(Self { stop, queue });
        let hello = match peer.exchange(super::ask::hello()) {
            Ok((_, hello)) => hello,
            // Nothing but the words of the shell came in all that time.
            Err(reason) if reason == LATE && greeted.load(Ordering::Acquire) => {
                return Err(GREETS.into());
            }
            Err(reason) if reason != LOST && !outdated(&reason) => return Err(reason.into()),
            Err(reason) => {
                let only_greeted = reason == LOST && greeted.load(Ordering::Acquire);
                return Err(match ended.recv_timeout(GRACE * 2) {
                    Ok(Fault::Nobody { tries: [], .. }) if only_greeted => GREETS.into(),
                    // It answered with something, but that may have been the shell.
                    Ok(Fault::Nobody { tries: [], .. }) if reason != LOST => VERSION_ERR.into(),
                    Ok(fault) => fault,
                    Err(_) => VERSION_ERR.into(),
                });
            }
        };
        if !hello["features"].as_array().is_some_and(|a| {
            ["list", "read", "send", "poll", "cancel"]
                .iter()
                .all(|cap| a.iter().any(|v| v == cap))
        }) || hello["scope"] != "read"
            || !hello["version"].is_string()
        {
            return Err(VERSION_ERR.into());
        }
        let mut known = hello["features"].as_array().into_iter().flatten();
        if known.any(|word| word == silence::FEATURE) {
            let _ = peer.queue.speaks.set(super::ask::SPEAKS);
        }
        Ok((peer, hello))
    }
    pub fn close(&self) {
        self.stop.store(true, Ordering::Release);
        self.queue.ready.notify_all();
    }
    pub fn closed(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}
#[cfg(any(test, feature = "visual-test"))]
impl Pipe {
    /// A pipe that ends in this process.
    pub(crate) fn to(
        mut answer: impl FnMut(Value) -> Result<Value, String> + Send + 'static,
    ) -> Arc<Self> {
        let queue = Arc::new(Dispatcher::default());
        let jobs = queue.clone();
        let stop = Cancel::default();
        let quit = stop.clone();
        thread::spawn(move || {
            let mut n = 0u64;
            while let Some(mut job) = jobs.next(&quit) {
                let sent = jobs.sent(&job.request);
                let reply_with = match answer(job.request.take()) {
                    Ok(data) => json!({"seq":n + 1,"data":data}),
                    Err(e) => json!({"seq":n + 1,"error":e}),
                };
                n += 1;
                jobs.answered(&job, sent);
                job.complete(Ok(reply_with));
            }
        });
        Arc::new(Self { stop, queue })
    }
}
impl Channel for Pipe {
    type Input = Value;
    type Output = (u64, Value);
    fn exchange(&self, req: Value) -> Result<(u64, Value), String> {
        let logs = req["op"] == "read" || req["op"] == follow::FEATURE;
        let (seq, mut v) = self.round_trip(req)?;
        if logs && let Some(v) = v.as_object_mut() {
            v.insert(follow::PLACE.into(), json!(seq));
        }
        Ok((seq, v))
    }
}

impl Pipe {
    /// Release our strong reference while a remote verification runs. Idle
    /// follow and history polls only run when the link owns the pipe alone.
    pub(crate) fn suite_request(self: Arc<Self>, req: Value) -> Result<(u64, Value), String> {
        // Its sender lives as long as the request, so nobody stops it.
        let (_goes_on, stop) = mpsc::channel();
        self.checked(req, &stop)
    }
    /// What may take minutes runs beside the other requests over there: an answer that is
    /// late would end the connection. `stop` ends it with a word, or when its sender is gone.
    pub(crate) fn checked(
        self: Arc<Self>,
        req: Value,
        stop: &mpsc::Receiver<()>,
    ) -> Result<(u64, Value), String> {
        self.ahead(req).collect(stop)
    }
    /// The same for one that has to be there before whatever is asked next: it is in the line
    /// when this returns.
    pub(crate) fn ahead(self: Arc<Self>, mut req: Value) -> Ahead {
        let long = match req["op"].as_str() {
            Some("verify" | "profile-hook") => true,
            Some("intel") => req["action"] == "bench",
            // They ask `gh`, Docker, a database or the assistants.
            Some("usage") => req["refresh"] == true,
            // Git reads the whole project.
            Some("checkpoint") => req["action"] == "capture",
            Some(tree::FEATURE) => req["action"] == "list",
            Some(turns::FEATURE) => true,
            Some(copies::FEATURE) => req["action"] != "place" && req["action"] != "keep",
            Some(op) if slow::knows(op) => true,
            Some(tidy::FEATURE) => true,
            // They run the hooks of the project.
            Some(roads::FEATURE) => {
                let action = req["action"].as_str().unwrap_or_default();
                action == "reviewed" || action == "commit" || roads::moves(action)
            }
            _ => false,
        };
        if long {
            req["background"] = json!(true)
        }
        Ahead {
            project: long.then(|| req["project"].clone()),
            first: self.put(req),
            pipe: self,
        }
    }
}
/// A request that is in the line already.
pub(crate) struct Ahead {
    pipe: Arc<Pipe>,
    first: Result<mpsc::Receiver<Reply>, String>,
    /// Of a request that takes long.
    project: Option<Value>,
}
impl Ahead {
    pub(crate) fn collect(self, stop: &mpsc::Receiver<()>) -> Result<(u64, Value), String> {
        let first = self.pipe.hear(&self.first?)?;
        // Legacy hosts return the completed result directly.
        let (Some(project), Some(check)) = (self.project, first.1["check"].as_str()) else {
            return Ok(first);
        };
        let weak = Arc::downgrade(&self.pipe);
        drop(self.pipe);
        let ask = |op: &str| {
            let pipe = weak.upgrade().filter(|p| !p.closed()).ok_or(LOST)?;
            pipe.round_trip(json!({"op":op,"project":project,"check":check}))
        };
        let mut wait = Duration::from_millis(50);
        loop {
            let next = ask("verify_poll")?;
            if next.1["pending"] != true {
                return Ok(next);
            }
            let pause = stop.recv_timeout(wait);
            wait = (wait * 2).min(Duration::from_millis(400));
            if !matches!(pause, Err(mpsc::RecvTimeoutError::Timeout)) {
                ask("verify_stop")?;
                return Err("Doğrulama durduruldu.".into());
            }
        }
    }
}

impl Pipe {
    fn round_trip(&self, req: Value) -> Result<(u64, Value), String> {
        self.hear(&self.put(req)?)
    }
    fn put(&self, req: Value) -> Result<mpsc::Receiver<Reply>, String> {
        debug_assert!(OURS.iter().all(|key| req[key].is_null()), "{req}");
        let (tx, rx) = mpsc::sync_channel(1);
        if self.closed() {
            return Err(LOST.into());
        }
        self.queue.submit(req, tx, &self.stop)?;
        Ok(rx)
    }
    fn hear(&self, rx: &mpsc::Receiver<Reply>) -> Result<(u64, Value), String> {
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(res) => {
                    let mut reply = res?;
                    if let Some(e) = reply["error"].as_str() {
                        return Err(huddlemux_core::model::clean(e));
                    }
                    return Ok((reply["seq"].as_u64().ok_or(LOST)?, reply["data"].take()));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(LOST.into()),
                Err(_) if self.closed() => return Err(LOST.into()),
                Err(_) if self.queue.overdue(Instant::now()) => {
                    self.close();
                    return Err(LATE.into());
                }
                _ => (),
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tunnel_goes_the_same_way_as_the_connection() {
        let p = Profile {
            name: "Ofis".into(),
            host: "ofis.local".into(),
            user: "ali".into(),
            port: "2222".into(),
            ..Profile::default()
        };
        // OpenSSH is an optional Windows component. Its absence must be
        // reported without hiding a mistake in the forwarding arguments.
        let words = p.tunnel_args(5173, "localhost", 3000).unwrap();
        let args: Vec<_> = words.iter().map(String::as_str).collect();
        let built = p.tunnel(5173, "localhost", 3000);
        match executable() {
            Ok(path) => {
                let cmd = built.unwrap();
                assert_eq!(cmd.get_program(), path);
                let effective: Vec<_> = cmd.get_args().map(|arg| arg.to_str().unwrap()).collect();
                assert_eq!(effective, args);
            }
            Err(why) => assert_eq!(built.unwrap_err(), why),
        }
        assert_eq!(args[..3], ["-N", "-L", "127.0.0.1:5173:localhost:3000"]);
        assert!(args.contains(&"ExitOnForwardFailure=yes") && args.contains(&"BatchMode=yes"));
        assert!(!args.iter().any(|a| a.contains("ClearAllForwardings")));
        assert_eq!(
            args[args.len() - 5..],
            ["-p", "2222", "-l", "ali", "ofis.local"]
        );
    }
    #[test]
    fn pending_reads_share_a_slot_and_controls_have_reserved_capacity() {
        let queue = Dispatcher::default();
        let stop = AtomicBool::new(false);
        let submit = |v| queue.submit(v, mpsc::sync_channel(1).0, &stop);
        for i in 0..12 {
            for _ in 0..2 {
                submit(json!({"op":"poll","key":i})).unwrap();
            }
        }
        assert_eq!(submit(json!({"op":"list"})).unwrap_err(), FULL);
        submit(json!({"op":"cancel"})).unwrap();
        submit(json!({"op":"answer"})).unwrap();
        submit(json!({"op":"grant","write":false})).unwrap();
        for op in ["cancel", "answer", "grant", "poll"] {
            assert_eq!(queue.next(&stop).unwrap().request["op"], op);
        }
    }

    #[test]
    fn saturated_controls_and_verification_polls_wait_for_admission_and_stop_on_disconnect() {
        for op in ["cancel", "answer", "grant", "verify_poll"] {
            let limit = if op == "verify_poll" { 12 } else { 16 };
            let (tx, blocked) = mpsc::channel();
            let queue = Dispatcher {
                waiting: Some(tx),
                ..Dispatcher::default()
            };
            let stop = AtomicBool::new(false);
            let submit = |v| queue.submit(v, mpsc::sync_channel(1).0, &stop);
            for key in 0..limit {
                let filler = if key < 12 { "poll" } else { "answer" };
                submit(json!({"op":filler,"key":key})).unwrap();
            }
            thread::scope(|scope| {
                let waiting = scope.spawn(|| submit(json!({"op":op,"token":"waiting"})));
                let entered = blocked.recv_timeout(Duration::from_secs(5));
                queue.next(&stop).unwrap();
                entered.expect("must block on admission before a slot opens");
                waiting.join().unwrap().unwrap();
            });
            let jobs = queue.jobs.lock().unwrap();
            assert_eq!(jobs.len(), limit);
            assert_eq!(jobs.last().unwrap().request["token"], "waiting");
            drop(jobs);
            stop.store(true, Ordering::Release);
            assert_eq!(submit(json!({"op":op})).unwrap_err(), LOST);
        }
    }

    #[test]
    fn a_long_request_ends_neither_the_connection_nor_the_requests_behind_it() {
        let (go, wait) = mpsc::channel::<()>();
        let (tell, begun) = mpsc::channel();
        let pipe = Pipe::to(move |v| {
            tell.send(()).unwrap();
            let _ = wait.recv();
            Ok(v["op"].clone())
        });
        let ask = |op: &'static str| {
            let pipe = pipe.clone();
            thread::spawn(move || pipe.exchange(json!({"op":op,"key":7})))
        };
        let late = || pipe.queue.overdue(Instant::now() + Duration::from_secs(60));
        assert!(!late(), "nothing was asked");
        // A commit whose hooks run, and the answer of a chat that is asked for meanwhile.
        let slow = ask("branches");
        begun.recv().unwrap();
        let poll = ask("poll");
        assert!(!late());
        go.send(()).unwrap();
        assert_eq!(slow.join().unwrap().unwrap().1, "branches");
        // A program over there that does not even answer this hangs.
        begun.recv().unwrap();
        assert!(late());
        go.send(()).unwrap();
        assert_eq!(poll.join().unwrap().unwrap().1, "poll");
        assert!(!late() && !pipe.closed());
        let hangs = ask("list");
        begun.recv().unwrap();
        *pipe.queue.due.lock().unwrap() = Some(Instant::now());
        assert!(hangs.join().unwrap().is_err() && pipe.closed());
    }
    #[test]
    fn an_idle_connection_lets_hear_of_itself_where_the_host_wants_that() {
        let stop = AtomicBool::new(false);
        let queue = Dispatcher::default();
        queue.speaks.set(Duration::from_millis(30)).unwrap();
        let job = queue.next(&stop).unwrap();
        assert_eq!(job.request, json!({"op":"alive"}));
        // Nobody waits for the answer.
        job.complete(Ok(json!({})));
        let (tx, _rx) = mpsc::sync_channel(1);
        queue.submit(json!({"op":"poll"}), tx, &stop).unwrap();
        assert_eq!(queue.next(&stop).unwrap().request["op"], "poll");
        // The host gives it time for a few that are late or lost.
        let hello = super::super::ask::hello();
        let most = Duration::from_secs(hello["alive"].as_u64().unwrap());
        assert!(super::super::ask::SPEAKS * 3 <= most);
    }
    #[cfg(unix)]
    #[test]
    fn only_a_host_that_knows_it_is_told_that_the_window_is_there() {
        for more in [None, Some(silence::FEATURE)] {
            let mut known = vec!["list", "read", "send", "poll", "cancel"];
            known.extend(more);
            let hello = json!({"v":VERSION,"seq":1,"id":1,"key":0,"server":"s".repeat(24),
                "data":{"features":known,"scope":"read","version":"0.23.3"}});
            let line = format!("read a; echo '{hello}'; cat >/dev/null");
            let cmd = shell("/bin/sh", "/".as_ref(), &line);
            let (pipe, _) = Pipe::over(cmd, Cancel::default()).unwrap();
            let speaks = pipe.queue.speaks.get().copied();
            assert_eq!(speaks, more.map(|_| super::super::ask::SPEAKS));
        }
    }
    #[test]
    fn a_long_check_does_not_hold_the_ssh_channel() {
        let mut polls = 0;
        let pipe = Pipe::to(move |v| {
            assert_eq!(v["project"], "here");
            match v["op"].as_str().unwrap() {
                "verify" => {
                    assert_eq!(v["background"], true);
                    Ok(json!({"check":"ticket"}))
                }
                "verify_poll" => {
                    assert_eq!(v["check"], "ticket");
                    polls += 1;
                    Ok(if polls == 1 {
                        json!({"pending":true})
                    } else {
                        json!({"ok":true})
                    })
                }
                _ => Err("unexpected".into()),
            }
        });
        let (sequence, result) = pipe
            .clone()
            .suite_request(json!({"op":"verify","project":"here","command":"build"}))
            .unwrap();
        assert_eq!(sequence, 3);
        assert_eq!(result["ok"], true);
    }

    #[test]
    fn hooks_and_comparisons_do_not_hold_the_channel_and_can_be_stopped() {
        for req in [
            json!({"op":"profile-hook","command":"x"}),
            json!({"op":"intel","action":"bench"}),
            json!({"op":"branches","action":"commit"}),
            json!({"op":"branches","action":"reviewed"}),
            json!({"op":"branches","action":"switch"}),
            json!({"op":"branches","action":"take"}),
            json!({"op":"github","action":"list"}),
            json!({"op":"ci","action":"runs"}),
            json!({"op":"services","action":"restart","name":"db"}),
            json!({"op":"db","action":"query","target":"x","sql":"select 1"}),
            json!({"op":"team","action":"status"}),
            json!({"op":"checkpoint","action":"capture","label":"Sepet"}),
            json!({"op":"usage","days":7,"refresh":true}),
        ] {
            let (tx, rx) = mpsc::channel();
            let pipe = Pipe::to(move |v| match v["op"].as_str().unwrap() {
                "verify_poll" => Ok(json!({"pending":true})),
                "verify_stop" => {
                    tx.send(v["check"].clone()).unwrap();
                    Ok(json!({}))
                }
                _ => {
                    assert_eq!(v["background"], true);
                    Ok(json!({"check":"ticket"}))
                }
            });
            let (goes_on, stop) = mpsc::channel();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(50));
                drop(goes_on)
            });
            assert!(pipe.clone().checked(req, &stop).is_err());
            assert_eq!(rx.try_recv().unwrap(), "ticket");
        }
        // Everything else is answered at once.
        let pipe = Pipe::to(|v| {
            assert!(v["background"].is_null());
            Ok(json!({"ok":true}))
        });
        // An older host answers like this whatever it is asked.
        for quick in [
            json!({"op":"intel","action":"deps"}),
            json!({"op":"usage","days":7,"refresh":false}),
        ] {
            assert_eq!(pipe.clone().suite_request(quick).unwrap().1["ok"], true);
        }
        let old = Pipe::to(|_| Ok(json!({"issues":[]})));
        let asked = old.clone().suite_request(json!({"op":"github"})).unwrap();
        assert!(asked.1["issues"].is_array());
    }

    #[test]
    fn controlled_ssh_args() {
        let mut p = Profile {
            host: "work.tail.ts.net".into(),
            user: "tester".into(),
            name: "Çalışma".into(),
            ..Default::default()
        };
        let args = arguments(&p, "huddlemux remote stdio").unwrap();
        assert_eq!(args.last().unwrap(), "huddlemux remote stdio");
        for fixed in [
            "-T",
            "StrictHostKeyChecking=yes",
            "ClearAllForwardings=yes",
            "BatchMode=yes",
            "ForwardAgent=no",
            "ProxyCommand=none",
            "PermitLocalCommand=no",
        ] {
            assert!(args.iter().any(|a| a == fixed))
        }
        for invalid in ["-V", "user@office", "a;b", "a\nb", "host -v", "../name", ""] {
            p.host = invalid.into();
            assert!(arguments(&p, "huddlemux").is_err())
        }
        assert!(diagnose(b"REMOTE HOST IDENTIFICATION HAS CHANGED").contains("değişti"));
        for (said, words) in [
            ("Permission denied (publickey)", AUTH),
            ("Host key verification failed", UNKNOWN),
            ("REMOTE HOST IDENTIFICATION HAS CHANGED", CHANGED),
        ] {
            assert_eq!(Fault::of(Some(255), said.as_bytes()), Fault::Way(words));
        }
    }
    #[cfg(unix)]
    #[test]
    fn a_terminal_goes_the_same_strict_way() {
        let mut p = Profile {
            host: "work.tail.ts.net".into(),
            user: "tester".into(),
            name: "Çalışma".into(),
            ..Default::default()
        };
        let (program, args) = p.seat("sh").unwrap();
        assert!(program.ends_with("ssh"));
        let usual = arguments(&p, "sh").unwrap();
        assert_eq!((args[0].as_str(), usual[0].as_str()), ("-t", "-T"));
        assert_eq!(args[1..], usual[1..]);
        p.host = "-oProxyCommand=x".into();
        assert!(p.seat("sh").is_err());
    }
    /// What a shell or a program over there ends with, and what is made of it.
    fn reason(code: i32, err: &[u8]) -> (String, usize) {
        let fault = Fault::of(Some(code), err);
        let tries = match &fault {
            Fault::Nobody { tries, .. } => tries.len(),
            _ => 0,
        };
        (fault.words(), tries)
    }
    #[test]
    fn a_missing_program_is_known_in_every_language() {
        for shell in [
            "bash: line 1: ortak: command not found",
            "bash: Zeile 1: ortak: Kommando nicht gefunden.",
            "bash: ligne 1: ortak : commande introuvable",
            "zsh:1: komut bulunamadı: ortak",
            "",
        ] {
            assert_eq!(
                reason(127, shell.as_bytes()),
                (MISSING.into(), 5),
                "{shell}"
            );
        }
        for shell in [
            &b"'huddlemux' is not recognized as an internal or external command"[..],
            b"'ortak' is not recognized as an internal or external command",
            b"Der Befehl \"huddlemux\" ist entweder falsch geschrieben oder konnte nicht gefunden werden.",
            // In the code page of a Turkish and of a French Windows.
            b"'huddlemux' i\x87 ya da d\x98\x9f komut olarak tan\x8dnm\x8dyor.",
            b"'huddlemux' n'est pas reconnu en tant que commande interne\r\nou externe",
            b"huddlemux : Die Benennung \"huddlemux\" wurde nicht als Name eines Cmdlet erkannt",
            b"h\0u\0d\0d\0l\0e\0m\0u\0x\0",
            b"o\0r\0t\0a\0k\0",
            b"huddlemux: Command not found.",
            b"huddlemux: /lib64/libc.so.6: version `GLIBC_2.39' not found (required by huddlemux)",
            b"  \r\n",
        ] {
            assert_eq!(reason(1, shell), (MISSING.into(), 7), "{shell:?}");
        }
        // The words of the program itself, whatever the console makes of the dot.
        for old in [
            "huddlemux · Paylaşım için etkileşimli terminal gerekli.".as_bytes(),
            "ortak · Paylaşım için etkileşimli terminal gerekli.".as_bytes(),
            b"motd\r\nhuddlemux \xfa Bilinmeyen komut",
            b"motd\r\nortak \xfa Bilinmeyen komut",
        ] {
            assert_eq!(reason(1, old), (VERSION_ERR.into(), 0));
        }
        // Something else ran. A quiet end is not asked again.
        assert_eq!(
            reason(1, b"This service allows sftp only."),
            (SHUT.into(), 7)
        );
        assert_eq!(reason(0, b""), (SHUT.into(), 0));
    }
    /// This computer in place of the other one: the line goes to a shell of its own.
    #[cfg(unix)]
    fn shell(shell: &str, home: &std::path::Path, line: &str) -> Command {
        let mut cmd = Command::new(shell);
        cmd.args(["-c", line])
            .env_clear()
            .env("HOME", home)
            .env("PATH", "/usr/bin:/bin")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // A login over SSH can be interrupted. Tests that run behind a script cannot, and
        // tcsh goes round in a circle then when it does not understand a line.
        unsafe extern "C" {
            fn signal(number: i32, action: usize) -> usize;
        }
        // SAFETY: signal may be called between fork and exec, and 0 is SIG_DFL.
        unsafe {
            use std::os::unix::process::CommandExt;
            cmd.pre_exec(|| {
                signal(2, 0);
                Ok(())
            })
        };
        cmd
    }
    #[cfg(unix)]
    #[test]
    fn a_local_size_error_keeps_other_turns_on_the_same_channel_alive() {
        let hello = json!({"v":VERSION,"seq":1,"id":1,"key":0,"server":"s".repeat(24),
            "data":{"features":["list","read","send","poll","cancel"],
                "scope":"read","version":"0.22.0"}});
        let poll = json!({"v":VERSION,"seq":2,"id":2,"key":7,"server":"s".repeat(24),
            "data":{"active":true}});
        // The rejected request never reaches the server. A subsequent malformed
        // reply still ends the channel.
        let line = format!(
            "read a; echo '{hello}'; read b; echo '{poll}'; read c; echo bad; cat >/dev/null"
        );
        let cmd = shell("/bin/sh", "/".as_ref(), &line);
        let (pipe, _) = Pipe::over(cmd, Cancel::default()).unwrap();
        let large = json!({"op":"send","key":1,"text":"x".repeat(MAX_REQUEST)});
        assert_eq!(
            pipe.exchange(large).unwrap_err(),
            "SSH isteği boyut sınırını aştı."
        );
        let ask = json!({"op":"poll","key":7});
        assert_eq!(
            pipe.exchange(ask.clone()).unwrap(),
            (2, json!({"active":true}))
        );
        assert_eq!(pipe.exchange(ask.clone()).unwrap_err(), VERSION_ERR);
        assert!(pipe.exchange(ask).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn what_a_shell_prints_before_the_first_answer_is_passed_over() {
        // The answer itself may be longer than all that a shell may say.
        let hello = json!({"v":VERSION,"seq":1,"id":1,"key":0,"server":"s".repeat(24),
            "data":{"features":["list","read","send","poll","cancel"],
                "scope":"read","version":"0.22.0","user":"x".repeat(100_000)}});
        let file = std::env::temp_dir().join(format!("huddlemux-hello-{}", std::process::id()));
        std::fs::write(&file, format!("{hello}\n")).unwrap();
        let line = format!(
            "echo Willkommen; echo; echo 7; read a; cat '{}'; read b; echo Willkommen; cat >/dev/null",
            file.display()
        );
        let cmd = shell("/bin/sh", "/".as_ref(), &line);
        let told = Pipe::over(cmd, Cancel::default());
        let _ = std::fs::remove_file(file);
        let (pipe, hello) = told.map_err(Fault::words).unwrap();
        assert_eq!(hello["version"], "0.22.0");
        // From then on nothing but answers may come.
        let ask = json!({"op":"poll","key":7});
        assert_eq!(pipe.exchange(ask).unwrap_err(), VERSION_ERR);
    }
    #[cfg(unix)]
    #[test]
    fn how_a_command_ends_tells_what_went_wrong() {
        let end = |line: &str| {
            let cmd = shell("/bin/sh", "/".as_ref(), line);
            let end = Pipe::over(cmd, Cancel::default());
            end.map(|_| ()).unwrap_err().words()
        };
        let lost = "echo 'Zeile 1: ortak: Kommando nicht gefunden.' >&2; exit 127";
        assert_eq!(end(lost), MISSING);
        // The shell greets first, or closes its output before it ends.
        assert_eq!(end(&format!("echo Willkommen; {lost}")), MISSING);
        assert_eq!(end(&format!("exec >&-; sleep 0.3; {lost}")), MISSING);
        assert_eq!(
            end("echo 'ortak · Bilinmeyen komut' >&2; exit 1"),
            VERSION_ERR
        );
        assert_eq!(
            end("echo 'Permission denied (publickey)' >&2; exit 255"),
            AUTH
        );
        assert_eq!(end("exit 0"), SHUT);
        // Only the shell has said something, or it says far too much.
        let much = "i=0; while [ $i -lt 300 ]; do echo Willkommen; i=$((i+1)); done";
        let long = "head -c 70000 /dev/zero | tr '\\0' x; echo";
        assert_eq!(end("echo Willkommen; read a"), GREETS);
        assert_eq!(end(&format!("{much}; cat > /dev/null")), GREETS);
        assert_eq!(end(&format!("{long}; cat > /dev/null")), GREETS);
        // Something that answers, but not as this window needs it.
        assert_eq!(
            end(r#"read a; echo '{"v":0}'; cat > /dev/null"#),
            VERSION_ERR
        );
        // Nobody waits any more.
        let since = Instant::now();
        let stop: Cancel = Arc::new(true.into());
        let cmd = shell("/bin/sh", "/".as_ref(), "exec sleep 30");
        assert!(Pipe::over(cmd, stop).is_err() && since.elapsed().as_secs() < 5);
    }
    #[cfg(unix)]
    #[test]
    fn a_program_outside_the_path_is_found_by_every_shell() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let home = format!("ortak yol-{}", std::process::id());
        let home = std::env::temp_dir().join(home);
        let place = home.join(".local/bin/huddlemux");
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        let hello = json!({"features":["list","read","send","poll","cancel"],
            "scope":"read","version":"0.12.0"});
        let answer = json!({"v":VERSION,"seq":1,"id":1,"key":0,"server":"s".repeat(24),
            "data":hello});
        let program = format!("#!/bin/sh\nread a; echo '{answer}'; cat > /dev/null\n");
        fs::write(&place, program).unwrap();
        fs::set_permissions(&place, fs::Permissions::from_mode(0o755)).unwrap();
        // csh ends with 1 when it finds nothing, as the shells of Windows do.
        for name in ["/bin/sh", "/bin/bash", "/bin/zsh", "/bin/dash", "/bin/tcsh"] {
            if !std::path::Path::new(name).exists() {
                continue;
            }
            let stop = Cancel::default();
            let open = |program: &str| {
                let line = format!("{program} remote stdio");
                Pipe::over(shell(name, &home, &line), stop.clone())
            };
            let ((_, hello), placed) = seek(&stop, open).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(placed && hello["version"] == "0.12.0", "{name}");
        }
        fs::remove_file(&place).unwrap();
        let stop = Cancel::default();
        let gone = seek(&stop, |program| {
            let line = format!("{program} remote stdio");
            Pipe::over(shell("/bin/sh", &home, &line), stop.clone())
        });
        assert_eq!(gone.map(|_| ()), Err(MISSING.into()));
        let _ = fs::remove_dir_all(&home);
    }
    #[test]
    fn it_is_looked_for_in_the_fixed_places_until_one_answers() {
        let nobody = |code| Fault::of(Some(code), b"huddlemux?");
        let all = [
            WINDOWS_CMD,
            WINDOWS_PS,
            UNIX_USER,
            LEGACY_NAMED,
            LEGACY_WINDOWS_CMD,
            LEGACY_WINDOWS_PS,
            LEGACY_UNIX_USER,
        ];
        let look = |answer: &dyn Fn(&str) -> Result<u8, Fault>, stopped: bool| {
            let mut asked = Vec::new();
            let stop: Cancel = Arc::new(stopped.into());
            let end = seek(&stop, |program| {
                asked.push(program);
                answer(program)
            });
            (end, asked)
        };
        // Where the shell finds it, nothing else is run.
        assert_eq!(look(&|_| Ok(7), false), (Ok((7, false)), vec![NAMED]));
        let (end, asked) = look(
            &|p| {
                if p == WINDOWS_PS {
                    Ok(7)
                } else {
                    Err(nobody(1))
                }
            },
            false,
        );
        assert_eq!(
            (end, asked),
            (Ok((7, true)), vec![NAMED, WINDOWS_CMD, WINDOWS_PS])
        );
        // Legacy Ortak is still found if Huddlemux is not installed yet.
        let (end, asked) = look(
            &|p| {
                if p == LEGACY_UNIX_USER {
                    Ok(9)
                } else {
                    Err(nobody(127))
                }
            },
            false,
        );
        assert_eq!(
            (end, asked),
            (
                Ok((9, true)),
                vec![NAMED, UNIX_USER, WINDOWS_SH, LEGACY_NAMED, LEGACY_UNIX_USER]
            )
        );
        // Nowhere, even when a line for another shell ends as if the way had broken.
        let (end, asked) = look(&|p| Err(nobody(if p == NAMED { 1 } else { 255 })), false);
        assert_eq!((end, &asked[1..]), (Err(MISSING.into()), &all[..]));
        let (end, asked) = look(&|_| Err(nobody(127)), false);
        assert_eq!(
            (end, asked),
            (
                Err(MISSING.into()),
                vec![
                    NAMED,
                    UNIX_USER,
                    WINDOWS_SH,
                    LEGACY_NAMED,
                    LEGACY_UNIX_USER,
                    LEGACY_WINDOWS_SH
                ]
            )
        );
        // One that is too old lies there.
        let old = |p: &str| match p {
            UNIX_USER => Err(Fault::of(
                Some(1),
                "huddlemux · Bilinmeyen komut".as_bytes(),
            )),
            _ => Err(nobody(127)),
        };
        assert_eq!(
            look(&old, false),
            (Err(VERSION_ERR.into()), vec![NAMED, UNIX_USER])
        );
        // Not after a key was refused, and not when nobody waits any more.
        let refused = |_: &str| Err(Fault::of(Some(255), b"Permission denied (publickey)"));
        assert_eq!(look(&refused, false), (Err(AUTH.into()), vec![NAMED]));
        assert_eq!(
            look(&|_| Err(nobody(1)), true),
            (Err(MISSING.into()), vec![NAMED])
        );
    }
}
