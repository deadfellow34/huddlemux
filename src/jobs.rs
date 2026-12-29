//! Application-wide supervisor. Only its owner touches process handles.
use crate::{
    catalog::Catalog,
    chat::Chat,
    fork::Fork,
    hud::Hud,
    index::Index,
    json::quote,
    model::safe,
    model::{Provider, clean},
};
use std::{
    collections::VecDeque,
    env,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

mod aside;
mod bare;
mod brief;
mod shell;
pub mod wait;
pub use aside::KNOWS;
pub(crate) use bare::bare;
pub use brief::{Brief, State};
pub use shell::{
    NAME as SHELL, SIGN as SHELL_SIGN, choice as shells, reader as shell_reader,
    refuses as shell_refuses,
};

const OUTPUT: usize = 128 * 1024;
const MAX_TASKS: usize = 32;
const MAX_ACTIVE: usize = 6;

#[derive(Default)]
pub struct Buffer {
    bytes: VecDeque<u8>,
    dropped: bool,
    pub revision: u64,
}
impl Buffer {
    fn push(&mut self, bytes: &[u8]) {
        let n = (self.bytes.len() + bytes.len()).saturating_sub(OUTPUT);
        self.dropped |= n > 0;
        self.bytes.drain(..n.min(self.bytes.len()));
        self.bytes
            .extend(&bytes[bytes.len().saturating_sub(OUTPUT)..]);
        self.revision += 1;
    }
    fn content(&mut self) -> String {
        let mut text = if self.dropped {
            "… Önceki çıktı kısaltıldı.\n".to_owned()
        } else {
            String::new()
        };
        text.push_str(
            &safe(&bare(&String::from_utf8_lossy(
                self.bytes.make_contiguous(),
            )))
            .replace('\t', "    "),
        );
        text
    }
}
pub type Sink = Arc<Mutex<Buffer>>;
fn capture(mut source: impl Read + Send + 'static, sink: Sink) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0; 8192];
        loop {
            match source.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => sink.lock().unwrap().push(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    sink.lock()
                        .unwrap()
                        .push(format!("\nÇıktı okunamadı. {e}").as_bytes());
                    break;
                }
            }
        }
    })
}

pub struct Job {
    pub id: usize,
    name: String,
    /// The command as it was typed. Only this computer sees it.
    line: String,
    pub dir: PathBuf,
    pub child: Option<Child>,
    readers: Vec<thread::JoinHandle<()>>,
    pub started: Instant,
    pub finished: Option<Duration>,
    pub state: String,
    pub output: Sink,
    local: bool,
    leases: Vec<crate::system::Lock>,
    #[cfg(windows)]
    tree: Option<crate::process_tree::Tree>,
}
impl Job {
    pub fn summary(&self) -> String {
        let secs = self
            .finished
            .unwrap_or_else(|| self.started.elapsed())
            .as_secs();
        format!(
            "#{}  {}  ·  {} sn  ·  {}",
            self.id, self.state, secs, self.name
        )
    }
    fn finish(&mut self, state: String) {
        #[cfg(windows)]
        drop(self.tree.take());
        self.child = None;
        self.leases.clear();
        self.state = state;
        self.finished = Some(self.started.elapsed());
    }
    fn poll(&mut self) -> bool {
        self.poll_status().is_ok_and(|status| status.is_some())
    }
    /// Return the real exit status once, without parsing translated job summaries.
    pub fn poll_status(&mut self) -> Result<Option<std::process::ExitStatus>, String> {
        let Some(child) = &mut self.child else {
            return Ok(None);
        };
        let status = match child.try_wait() {
            Ok(None) => return Ok(None),
            Ok(Some(s)) => s,
            Err(e) => {
                self.state = format!("Durum hatası {e}");
                return Err(self.state.clone());
            }
        };
        // Give the output pipes a chance to drain, without waiting on descendants.
        for _ in 0..10 {
            if self.readers.iter().all(thread::JoinHandle::is_finished) {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        self.finish(if status.success() {
            "Bitti · çıkış 0".to_owned()
        } else {
            format!("Hata {}", status.code().unwrap_or(-1))
        });
        Ok(Some(status))
    }
    fn stop(&mut self) {
        if self.poll() {
            return;
        }
        if let Some(child) = self.child.as_mut() {
            #[cfg(unix)]
            {
                unsafe extern "C" {
                    fn kill(pid: i32, sig: i32) -> i32;
                }
                // SAFETY: spawn put this unreaped child in a fresh process group.
                if let Ok(pid) = i32::try_from(child.id())
                    && pid > 1
                {
                    unsafe {
                        kill(-pid, 15);
                    }
                    // The worker gets a short grace period to reap its provider.
                    // Keep the group leader unreaped until the last group signal.
                    for _ in 0..60 {
                        if self.readers.iter().all(thread::JoinHandle::is_finished) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                    // SAFETY: no wait/try_wait between the two group signals.
                    unsafe {
                        kill(-pid, 9);
                    }
                }
            }
            #[cfg(windows)]
            if self.tree.take().is_none() {
                let _ = crate::system::background(&mut Command::new(
                    std::path::PathBuf::from(env::var_os("SystemRoot").unwrap_or_default())
                        .join("System32/taskkill.exe"),
                ))
                .args(["/F", "/T", "/PID", &child.id().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            }
            let _ = child.kill();
            let _ = child.wait();
            self.finish("Durduruldu".into());
        }
    }
    pub fn text(&self) -> String {
        self.output.lock().unwrap().content()
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Default)]
pub struct Jobs {
    pub jobs: Vec<Job>,
    serial: usize,
    changed: Vec<PathBuf>,
}

impl Jobs {
    pub fn poll(&mut self) -> Option<String> {
        let mut notice = None;
        for job in &mut self.jobs {
            if job.poll() {
                if job.local && !self.changed.contains(&job.dir) {
                    self.changed.push(job.dir.clone())
                }
                notice = Some(format!("{}  ·  /agents", job.summary()));
            }
        }
        notice
    }
    pub fn has_changes(&self, dir: &Path) -> bool {
        self.changed.iter().any(|d| d == dir)
    }
    pub fn stop_at(&mut self, at: usize) {
        let j = &mut self.jobs[at];
        if j.local && j.child.is_some() && !self.changed.contains(&j.dir) {
            self.changed.push(j.dir.clone());
        }
        j.stop();
    }
    pub fn changed(&mut self, dir: &Path) -> bool {
        let Some(i) = self.changed.iter().position(|d| d == dir) else {
            return false;
        };
        self.changed.swap_remove(i);
        true
    }
    pub fn waiting(&self, target: Option<usize>) -> bool {
        self.jobs
            .iter()
            .any(|j| j.child.is_some() && target.is_none_or(|id| id == j.id))
    }
    pub fn running(&self) -> usize {
        self.jobs.iter().filter(|j| j.child.is_some()).count()
    }
    fn spawn(
        &mut self,
        cmd: &mut Command,
        dir: &Path,
        name: String,
        prompt: Option<&str>,
    ) -> Result<(), String> {
        self.poll();
        if self.running() >= MAX_ACTIVE {
            return Err(format!(
                "Aynı anda en fazla {MAX_ACTIVE} görev çalışabilir."
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        crate::system::background(cmd)
            .current_dir(dir)
            .env("PWD", dir)
            .env("NO_COLOR", "1")
            .env("TERM", "dumb");
        let mut child = cmd
            .stdin(if prompt.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Görev başlatılamadı. {e}"))?;
        let sink = Sink::default();
        let readers = vec![
            capture(child.stdout.take().unwrap(), sink.clone()),
            capture(child.stderr.take().unwrap(), sink.clone()),
        ];
        self.serial += 1;
        let mut job = Job {
            id: self.serial,
            name,
            line: String::new(),
            dir: dir.into(),
            child: None,
            readers,
            started: Instant::now(),
            finished: None,
            state: "Çalışıyor".into(),
            output: sink,
            local: prompt.is_none(),
            leases: vec![],
            #[cfg(windows)]
            tree: crate::process_tree::Tree::attach(&child),
        };
        let input = child.stdin.take();
        job.child = Some(child);
        if let (Some(prompt), Some(mut pipe)) = (prompt, input) {
            pipe.write_all(prompt.as_bytes())
                .map_err(|e| format!("Görev gönderilemedi. {e}"))?;
        }
        if self.jobs.len() >= MAX_TASKS
            && let Some(i) = self.jobs.iter().position(|j| j.child.is_none())
        {
            self.jobs.remove(i);
        }
        self.jobs.push(job);
        Ok(())
    }
    pub fn agent(
        &mut self,
        chat: &Chat,
        provider: Provider,
        api: bool,
        prompt: &str,
        review: bool,
    ) -> Result<(), String> {
        self.begin(chat, provider, api, prompt, review, None)
    }
    fn begin(
        &mut self,
        chat: &Chat,
        provider: Provider,
        api: bool,
        prompt: &str,
        review: bool,
        from: Option<&Fork>,
    ) -> Result<(), String> {
        if matches!(provider, Provider::Acp(_)) {
            return Err(
                "ACP için doğrulanmış salt okunur kısıt yok. Ön plan sohbetini kullan.".into(),
            );
        }
        if prompt.is_empty() || prompt.len() > 96 * 1024 {
            return Err("Görev metni 1 bayt ile 96 KiB arasında olmalı.".into());
        }
        if api && env::var_os(provider.key()).is_none_or(|s| s.is_empty()) {
            return Err(format!("{} tanımlı değil.", provider.key()));
        }
        let mut cmd = Command::new(crate::system::program().map_err(|e| e.to_string())?);
        cmd.args(aside::args(chat, provider, api, from));
        for key in [
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "CODEX_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
        ] {
            if !api || provider.key() != key {
                cmd.env_remove(key);
            }
        }
        let title = if review {
            "Kod incelemesi".to_owned()
        } else {
            clean(&prompt.chars().take(68).collect::<String>())
        };
        let name = format!("{provider}{}  ·  {title}", if api { " API" } else { "" });
        self.spawn(&mut cmd, &chat.cwd, name, Some(prompt))
    }
    pub fn run(&mut self, plan: Plan) -> Result<(), String> {
        self.poll();
        let leases = if plan.targets.is_empty() {
            vec![]
        } else {
            crate::write_targets::acquire(&crate::system::own()?, &plan.targets)?
        };
        let mut cmd = plan.command();
        self.spawn(
            &mut cmd,
            &plan.dir,
            format!("Yerel  ·  {}", clean(&plan.args[0])),
            None,
        )?;
        let job = self.jobs.last_mut().expect("spawned job");
        (job.leases, job.line) = (leases, plan.line);
        Ok(())
    }
    pub fn index(&self, arg: &str) -> Result<usize, String> {
        let id = arg
            .trim_start_matches('#')
            .parse::<usize>()
            .map_err(|_| "Görev numarası gerekli.")?;
        self.jobs
            .iter()
            .position(|j| j.id == id)
            .ok_or_else(|| "Görev bulunamadı.".into())
    }
}
#[derive(Clone, Debug)]
pub struct Plan {
    targets: Vec<PathBuf>,
    exe: PathBuf,
    dir: PathBuf,
    /// Folders that come after those of PATH.
    more: Vec<PathBuf>,
    args: Vec<String>,
    /// The last word is a line that the program reads itself, without the marks that
    /// Windows puts around words.
    #[cfg_attr(not(windows), allow(dead_code))]
    raw: bool,
    /// The command as it was typed.
    pub line: String,
    pub detail: String,
}
impl Plan {
    /// Prepare the selected executable, Windows arguments and local project environment.
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.exe);
        self.gives(&mut cmd);
        crate::system::local(&mut cmd, &self.dir);
        if !self.more.is_empty() {
            // npm looks for node, and a script for what it calls.
            let path = env::var_os("PATH").unwrap_or_default();
            let path = env::split_paths(&path).filter(|d| !d.as_os_str().is_empty());
            if let Ok(path) = env::join_paths(path.chain(self.more.iter().cloned())) {
                cmd.env("PATH", path);
            }
        }
        cmd
    }
    fn gives(&self, cmd: &mut Command) {
        let rest = &self.args[1..];
        #[cfg(windows)]
        if let Some((line, before)) = rest.split_last().filter(|_| self.raw) {
            use std::os::windows::process::CommandExt;
            cmd.args(before).raw_arg(format!("\"{line}\""));
            return;
        }
        cmd.args(rest);
    }
    /// Where it runs.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    /// The program that was found for the name.
    pub fn program(&self) -> &Path {
        &self.exe
    }
    /// The name of the program and what it is given.
    pub fn args(&self) -> &[String] {
        &self.args
    }
    /// The files it will write, as far as they are known.
    pub fn writes(&self) -> &[PathBuf] {
        &self.targets
    }
    /// The line runs in a shell.
    pub fn shell(&self) -> bool {
        self.line.starts_with(SHELL_SIGN)
    }
    pub fn new(dir: &Path, arg: &str) -> Result<Self, String> {
        if let Some(line) = arg.trim_start().strip_prefix(SHELL_SIGN) {
            return shell::plan(dir, line);
        }
        let mut args = words(arg)?;
        let targets = crate::write_targets::parse(dir, &mut args)?;
        let writes = targets
            .iter()
            .map(|p| quote(&p.to_string_lossy()))
            .collect::<Vec<_>>()
            .join(",");
        let more = beside(dir);
        let bin = Path::new(&args[0]);
        let exe = if bin.components().count() > 1 {
            dir.join(bin)
                .canonicalize()
                .ok()
                .filter(|p| starts(p, cfg!(windows)))
        } else {
            env::split_paths(&env::var_os("PATH").unwrap_or_default())
                .filter(|d| d.is_absolute())
                .chain(more.iter().cloned())
                .flat_map(|d| names(bin, cfg!(windows)).map(move |name| d.join(name)))
                .find(|p| starts(p, cfg!(windows)))
        }
        .ok_or("Program bulunamadı. Çalıştırılabilir dosyanın yolunu yaz.")?;
        let argv = args.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
        let detail = format!(
            r#"{{"program":{},"cwd":{},"argv":[{argv}],"writes":[{writes}]}}"#,
            quote(&exe.to_string_lossy()),
            quote(&dir.to_string_lossy())
        );
        if detail.len() > 8192 {
            return Err("Komut önizlemesi 8 KiB sınırını geçti.".into());
        }
        Ok(Self {
            line: arg.trim().to_owned(),
            exe,
            raw: false,
            targets,
            dir: dir.into(),
            more,
            args,
            detail,
        })
    }
}
/// The folders in which the assistants are found too, without those of PATH. An
/// app that was not opened from a terminal has a short PATH, without npm or
/// cargo. A folder of the project is none of them.
fn beside(dir: &Path) -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let path: Vec<_> = env::split_paths(&path).collect();
    let all = crate::discovery::dirs()
        .into_iter()
        .map(|(folder, _)| folder);
    all.filter(|d| !path.contains(d) && !d.starts_with(dir) && d.is_dir())
        .collect()
}
/// The files a name can stand for. On Windows npm, npx and many others are
/// batch files, which a shell finds without their ending.
fn names(bin: &Path, windows: bool) -> impl Iterator<Item = PathBuf> + use<> {
    let bare = windows && bin.extension().is_none();
    let endings: &[&str] = if bare { &["exe", "cmd", "bat"] } else { &[""] };
    let bin = bin.to_owned();
    endings.iter().map(move |ending| match *ending {
        "" => bin.clone(),
        ending => bin.with_extension(ending),
    })
}
/// A command can start it. The standard library quotes what a batch file is
/// given, and refuses to start it with something that cannot be quoted.
fn starts(path: &Path, windows: bool) -> bool {
    let batch = path.extension().is_some_and(|e| {
        ["cmd", "bat"]
            .iter()
            .any(|kind| e.eq_ignore_ascii_case(kind))
    });
    crate::system::valid(path) || windows && batch && path.is_absolute() && path.is_file()
}
pub(crate) fn words(s: &str) -> Result<Vec<String>, String> {
    let (mut args, mut word, mut quote, mut escape, mut active) =
        (Vec::new(), String::new(), None, false, false);
    for c in s.chars() {
        if c.is_control() {
            return Err("Komut tek satır olmalı.".into());
        }
        if escape {
            word.push(c);
            escape = false;
        } else if c == '\\' && quote != Some('\'') && !cfg!(windows) {
            escape = true;
            active = true;
        } else if quote == Some(c) {
            quote = None;
        } else if quote.is_some() {
            word.push(c);
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            active = true;
        } else if c.is_whitespace() {
            if active {
                args.push(std::mem::take(&mut word));
                active = false;
            }
        } else {
            word.push(c);
            active = true;
        }
    }
    if escape || quote.is_some() {
        return Err("Eksik tırnak veya kaçış karakteri.".into());
    }
    if active {
        args.push(word)
    }
    if args.first().is_none_or(String::is_empty) {
        return Err("/run PROGRAM [ARGÜMANLAR] veya /run !KABUK SATIRI".into());
    }
    Ok(args)
}

static CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn cancelled() -> bool {
    CANCELLED.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(unix)]
fn on_termination() {
    extern "C" fn request_stop(_: i32) {
        CANCELLED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    unsafe extern "C" {
        fn signal(sig: i32, handler: Option<extern "C" fn(i32)>) -> usize;
    }
    // SAFETY: the worker is a separate process. This signal handler only
    // touches a lock-free static and is reset to the default on provider exec.
    unsafe {
        signal(15, Some(request_stop));
    }
}

// A provider may start helpers of its own. In minimal containers pid 1
// need not reap them. Scope adoption to the dedicated worker process.
#[cfg(target_os = "linux")]
struct Descendants;

#[cfg(target_os = "linux")]
impl Descendants {
    fn adopt() -> Option<Self> {
        unsafe extern "C" {
            fn prctl(option: i32, ...) -> i32;
        }
        const PR_SET_CHILD_SUBREAPER: i32 = 36;
        // SAFETY: prctl takes integer arguments for this operation.
        (unsafe { prctl(PR_SET_CHILD_SUBREAPER, 1usize, 0usize, 0usize, 0usize) } == 0)
            .then_some(Self)
    }
}
#[cfg(target_os = "linux")]
impl Drop for Descendants {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
        }
        const WNOHANG: i32 = 1;
        let deadline = Instant::now() + Duration::from_millis(100);
        while Instant::now() < deadline {
            // SAFETY: the direct provider has been waited on and a null
            // status pointer is permitted. This does not wait on other jobs.
            match unsafe { waitpid(-1, std::ptr::null_mut(), WNOHANG) } {
                -1 => break,
                0 => thread::sleep(Duration::from_millis(5)),
                _ => {}
            }
        }
    }
}

// One prompt on stdin, never a chat command stream. Output belongs to the
// parent only. A background worker cannot interact with a permission prompt.
struct Worker<'a> {
    hud: Hud,
    output: &'a mut dyn Write,
}
impl crate::stream::Sink for Worker<'_> {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, text: &str) {
        let _ = self.output.write_all(safe(text).as_bytes());
        let _ = self.output.flush();
    }
    fn cancelled(&self) -> bool {
        cancelled()
    }
}
pub fn worker(
    args: &[String],
    input: impl Read,
    output: &mut dyn Write,
    transport: Option<fn() -> Box<dyn crate::http::Transport>>,
) -> Result<u8, String> {
    const BAD: &str = "Arka plan görevi geçersiz.";
    let from = aside::origin(args).ok_or(BAD)?;
    if !matches!(args[1].as_str(), "api" | "sub") {
        return Err(BAD.into());
    }
    #[cfg(unix)]
    on_termination();
    let mut prompt = String::new();
    input
        .take(96 * 1024 + 1)
        .read_to_string(&mut prompt)
        .map_err(|e| e.to_string())?;
    if prompt.trim().is_empty() || prompt.len() > 96 * 1024 {
        return Err("Geçersiz görev boyutu.".into());
    }
    let data = Index::new()?;
    let cat = Catalog::load(&data);
    let (provider, account) = aside::who(&args[0]).ok_or(BAD)?;
    let mut chat = Chat::new(provider, None)?;
    (chat.background, chat.fork, chat.account) = (true, from, account);
    chat.connection =
        crate::connection::Connection::resolve(chat.connection.provider(), Some(args[1] == "api"))?;
    let option = |i| args.get(i).filter(|v: &&String| !v.is_empty()).cloned();
    chat.select(option(2), option(3))?;
    cat.validate(&chat)?;
    let mut reply = Worker {
        hud: Hud::new(&chat, &cat),
        output,
    };
    if cancelled() {
        return Err("Görev durduruldu.".into());
    }
    #[cfg(target_os = "linux")]
    let _descendants = Descendants::adopt();
    let mut engine = crate::engine::Engine::default();
    engine.transport = transport;
    engine.send(&mut chat, &data.own, &prompt, &mut reply)?;
    Ok(0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn local_drive_and_unicode_paths_are_preserved() {
        assert_eq!(
            words(r#""C:\Test dizini\uygulama.exe" "özel ad""#).unwrap(),
            [r"C:\Test dizini\uygulama.exe", "özel ad"]
        );
    }
    #[cfg(unix)]
    #[test]
    fn argv_does_not_expand_shell_text() {
        assert_eq!(
            words(r#"echo "a b" '' $HOME '*' '|' a\ b"#).unwrap(),
            ["echo", "a b", "", "$HOME", "*", "|", "a b"]
        );
        assert!(words("echo 'broken").is_err());
        assert!(words("echo hi\nsecond").is_err());
    }
    #[test]
    fn background_output_is_bounded_and_cannot_control_terminal() {
        let mut b = Buffer::default();
        b.push(&vec![b'X'; OUTPUT + 100]);
        b.push(b"\x1b[2Jend");
        assert!(b.dropped && b.bytes.len() == OUTPUT);
        let text = b.content();
        assert!(!text.contains('\x1b') && text.ends_with("end"));
    }
    #[test]
    fn a_name_stands_for_batch_files_on_windows_only() {
        let all = |bin: &str, windows| -> Vec<_> {
            names(Path::new(bin), windows)
                .map(|p| p.to_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(all("npm", false), ["npm"]);
        assert_eq!(all("npm", true), ["npm.exe", "npm.cmd", "npm.bat"]);
        assert_eq!(all("araç.py", true), ["araç.py"]);
        let dir = env::temp_dir().join(format!("ortak-batch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| {
            let path = dir.join(name);
            std::fs::write(&path, "@echo off").unwrap();
            path
        };
        let (npm, notes) = (file("npm.CMD"), file("not.txt"));
        assert!(starts(&npm, true) && !starts(&notes, true));
        assert!(!starts(&dir.join("yok.cmd"), true));
        assert!(!starts(Path::new("npm.cmd"), true));
        #[cfg(unix)]
        assert!(!starts(&npm, false));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn a_short_path_still_leads_to_the_programs_of_the_user() {
        use std::os::unix::fs::PermissionsExt;
        const KEY: &str = "ORTAK_TEST_SHORT_PATH";
        if let Some(root) = env::var_os(KEY).map(PathBuf::from) {
            let plan = Plan::new(&root.join("proje"), "dene").unwrap();
            assert_eq!(plan.program(), root.join(".local/bin/dene"));
            let mut jobs = Jobs::default();
            jobs.run(plan).unwrap();
            for _ in 0..500 {
                jobs.poll();
                if jobs.running() == 0 {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            // The program found its helper, which stands beside it.
            assert!(jobs.jobs[0].text().contains("yardım geldi"));
            // A program that lies in the project is not taken for one of the user.
            assert!(Plan::new(&root, "dene").is_err());
            return;
        }
        let root = env::temp_dir().join(format!("ortak-short-path-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".local/bin")).unwrap();
        std::fs::create_dir_all(root.join("proje")).unwrap();
        for (name, text) in [
            ("dene", "#!/usr/bin/env ortak-yardimci\n"),
            ("ortak-yardimci", "#!/bin/sh\necho yardım geldi\n"),
        ] {
            let file = root.join(".local/bin").join(name);
            std::fs::write(&file, text).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let test = "jobs::tests::a_short_path_still_leads_to_the_programs_of_the_user";
        let status = Command::new(env::current_exe().unwrap())
            .args(["--exact", test])
            .env(KEY, &root)
            .env("HOME", &root)
            .env("ORTAK_HOME", root.join(".ortak"))
            .env("PATH", "/usr/bin:/bin")
            .status()
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();
        assert!(status.success())
    }
    #[cfg(unix)]
    #[test]
    fn a_command_is_listed_as_it_was_typed() {
        let run = |line: &str| {
            let mut jobs = Jobs::default();
            jobs.run(Plan::new(&env::temp_dir(), line).unwrap())
                .unwrap();
            let running = jobs.jobs[0].brief();
            assert_eq!((running.state, running.agent()), (State::Running, false));
            for _ in 0..500 {
                jobs.poll();
                if jobs.running() == 0 {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            // What other computers see names only the program.
            assert!(!jobs.jobs[0].summary().contains("exit"));
            jobs.jobs[0].brief()
        };
        let done = run("  sh -c 'exit 0' ");
        assert_eq!((done.state, done.told.as_str()), (State::Done, "Bitti"));
        assert_eq!(
            (done.line.as_str(), done.title.as_str()),
            ("sh -c 'exit 0'", "sh -c 'exit 0'")
        );
        let wrong = run("sh -c 'exit 3'");
        assert_eq!(
            (wrong.state, wrong.told.as_str()),
            (State::Failed, "Hata 3")
        );
    }
}
