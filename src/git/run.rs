//! Runs one Git process with bounded output, a deadline and a clean end for everything it started.
use super::{LIMIT, Path, PathBuf, Result, bare, command};
use crate::model::{clean, safe};
use std::{
    collections::VecDeque,
    env,
    io::{ErrorKind, Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod bound;
mod pieces;
use bound::allowed;
pub(super) use bound::bound;
pub(super) use pieces::pieces;

/// For commands that only look or only touch an index. Content filters may be slow.
pub(super) const LOCAL: Duration = Duration::from_secs(60);
const TAIL: usize = 32 * 1024;
/// No path, setting or subject is this long. A longer record is not collected.
const RECORD: usize = 1024 * 1024;
const TICK: Duration = Duration::from_millis(40);

pub(super) enum Chunk<'a> {
    Out(&'a [u8]),
    Err(&'a [u8]),
    /// Sent now and then, also while the program is silent.
    Tick,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// The exit code, or None after a signal.
    Done(Option<i32>),
    /// The listener wanted no more.
    Enough,
    Cancelled,
    Late,
}

/// What may end a command before it ends by itself.
#[derive(Clone, Copy)]
pub(super) struct Limit<'a> {
    pub time: Duration,
    pub cancel: &'a AtomicBool,
    /// A process that a hook left behind can keep the output open, so its end is not awaited.
    /// Without hooks the end is certain to come, and a missing part would go unnoticed.
    pub hooks: bool,
}
impl Limit<'_> {
    /// `at` is when Git ended and `last` when the latest output was dealt with. `waited` is the
    /// time without any output since the end, all pauses together.
    fn heard_enough(&self, at: Instant, last: Instant, waited: Duration) -> bool {
        if self.hooks {
            let silence = at.max(last).elapsed();
            silence >= Duration::from_millis(150) || at.elapsed() >= Duration::from_secs(2)
        } else {
            // The sum counts: something that was left behind after all can say a word now and
            // then for ever.
            waited >= Duration::from_secs(5)
        }
    }
}

type Output = (bool, Vec<u8>);
fn pump(
    mut pipe: impl Read + Send + 'static,
    error: bool,
    to: SyncSender<Output>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = vec![0; 16 * 1024];
        let mut heard = true;
        loop {
            match pipe.read(&mut buf) {
                Ok(0) => break,
                // Keep emptying the pipe when nobody listens any more. A process that a hook
                // left running must not die from a closed pipe.
                Ok(n) => heard = heard && to.send((error, buf[..n].to_vec())).is_ok(),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    })
}

pub(super) fn unstarted(e: std::io::Error) -> String {
    match e.kind() {
        ErrorKind::NotFound => "Git bulunamadı. Git’i kur, sonra tekrar dene.".into(),
        _ => format!("Git başlatılamadı. Tekrar dene. {e}"),
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

struct Running {
    child: Child,
    readers: [JoinHandle<()>; 2],
    from: Option<Receiver<Output>>,
    exit: Option<(Option<i32>, Instant)>,
    #[cfg(windows)]
    tree: Option<crate::process_tree::Tree>,
}
impl Running {
    fn start(cmd: &mut Command, input: Vec<u8>) -> Result<Self> {
        let mut child = cmd
            .stdin(if input.is_empty() {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .spawn()
            .map_err(unstarted)?;
        #[cfg(windows)]
        let tree = crate::process_tree::Tree::attach_lasting(&child);
        let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Git çıktı akışı açılamadı. Tekrar dene.".into());
        };
        // A full pipe on one side must not block the other, so writing has its own thread too.
        if let Some(mut pipe) = child.stdin.take() {
            thread::spawn(move || {
                let _ = pipe.write_all(&input);
            });
        }
        let (to, from) = mpsc::sync_channel(32);
        Ok(Self {
            child,
            readers: [pump(out, false, to.clone()), pump(err, true, to)],
            from: Some(from),
            exit: None,
            #[cfg(windows)]
            tree,
        })
    }
    fn exit(&mut self) -> Result<Option<(Option<i32>, Instant)>> {
        if self.exit.is_none() {
            let status = self
                .child
                .try_wait()
                .map_err(|e| format!("Git’in durumu okunamadı. Tekrar dene. {e}"))?;
            self.exit = status.map(|s| (s.code(), Instant::now()));
        }
        Ok(self.exit)
    }
    /// Closed pipes mean that every process which could still print has ended.
    fn quiet(&self, patience: Duration) -> bool {
        let start = Instant::now();
        while !self.readers.iter().all(JoinHandle::is_finished) {
            if start.elapsed() >= patience {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        true
    }
    #[cfg(unix)]
    fn stop_tree(&mut self) {
        let Ok(group) = i32::try_from(self.child.id()) else {
            return;
        };
        if group <= 1 {
            return;
        }
        // Ctrl+C first, as in a terminal. A hook that put other changes of the user aside
        // gets the time to bring them back.
        for (signal, patience) in [(2, 5000), (15, 2000)] {
            // SAFETY: this unreaped child was started as the leader of its own group.
            unsafe {
                kill(-group, signal);
            }
            if self.quiet(Duration::from_millis(patience)) {
                break;
            }
        }
        // SAFETY: the leader is not reaped yet, so the group number is still ours.
        unsafe {
            kill(-group, 9);
        }
    }
    #[cfg(windows)]
    fn stop_tree(&mut self) {
        if self.tree.take().is_none() {
            let _ = crate::system::background(&mut Command::new(
                PathBuf::from(env::var_os("SystemRoot").unwrap_or_default())
                    .join("System32/taskkill.exe"),
            ))
            .args(["/F", "/T", "/PID", &self.child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        // A reader waiting for room has to notice that nobody listens any more.
        self.from = None;
        if self.exit.is_none() {
            self.stop_tree();
            // Being killed takes a moment. Whoever looks at the repository next should not
            // meet a process that is still writing.
            self.quiet(Duration::from_secs(1));
            let _ = self.child.kill();
            // Bounded: a process stuck in the kernel cannot be reaped at all.
            for _ in 0..200 {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        #[cfg(windows)]
        if let Some(tree) = self.tree.take() {
            tree.release();
        }
    }
}

/// Runs a command to its end and passes on everything it prints. Whenever this returns
/// something other than `Done`, the whole process tree has been stopped.
pub(super) fn run(
    cmd: &mut Command,
    input: Vec<u8>,
    limit: Limit<'_>,
    hear: &mut dyn FnMut(Chunk<'_>) -> bool,
) -> Result<End> {
    if limit.cancel.load(Ordering::Relaxed) {
        return Ok(End::Cancelled);
    }
    let mut running = Running::start(cmd, input)?;
    let started = Instant::now();
    let (mut told, mut last, mut pause) = (started, started, Duration::from_millis(1));
    let mut waited = Duration::ZERO;
    loop {
        let mut closed = false;
        let asked = Instant::now();
        let heard = running.from.as_ref().map(|from| from.recv_timeout(pause));
        if running.exit.is_some() {
            waited += asked.elapsed()
        }
        match heard {
            Some(Ok((error, bytes))) => {
                let chunk = if error {
                    Chunk::Err(&bytes)
                } else {
                    Chunk::Out(&bytes)
                };
                if !hear(chunk) {
                    return Ok(End::Enough);
                }
                last = Instant::now();
            }
            Some(Err(RecvTimeoutError::Timeout)) => {}
            Some(Err(RecvTimeoutError::Disconnected)) | None => closed = true,
        }
        if told.elapsed() >= TICK {
            told = Instant::now();
            hear(Chunk::Tick);
        }
        if let Some((code, at)) = running.exit()? {
            if closed || limit.heard_enough(at, last, waited) {
                return Ok(End::Done(code));
            }
        } else if limit.cancel.load(Ordering::Relaxed) {
            return Ok(End::Cancelled);
        } else if started.elapsed() >= limit.time {
            return Ok(End::Late);
        } else if closed {
            thread::sleep(pause);
        }
        pause = (pause * 2).min(TICK);
    }
}

/// Git's own messages in English, so that a cause can be recognised. The character set stays,
/// because hooks written in Python or Ruby read their files with it.
pub(super) fn english(cmd: &mut Command) -> &mut Command {
    if let Some(all) = env::var_os("LC_ALL").filter(|v| !v.is_empty()) {
        cmd.env("LANG", all);
        for name in [
            "LC_CTYPE",
            "LC_COLLATE",
            "LC_MONETARY",
            "LC_NUMERIC",
            "LC_TIME",
        ] {
            cmd.env_remove(name);
        }
    }
    cmd.env_remove("LC_ALL")
        .env_remove("LANGUAGE")
        .env("LC_MESSAGES", "C")
}

/// For reading, and for the small steps around a commit.
pub(super) fn local(dir: &Path) -> Command {
    let mut git = command(dir);
    english(&mut git);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut git, 0);
    git
}

/// For commands that run hooks, a signing program or ssh, exactly as the user set them up.
/// They get no terminal: a question asked there would wait for an answer nobody can give.
pub(super) fn user(dir: &Path) -> Command {
    let mut git = bare(dir);
    git.env_remove("GPG_TTY").env("GIT_EDITOR", ":");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe extern "C" {
            fn setsid() -> i32;
        }
        // SAFETY: setsid is async-signal-safe and allocates nothing. The new session also
        // makes the child the leader of its own process group.
        unsafe {
            git.pre_exec(|| {
                if setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    git
}

pub(super) struct Answer {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: String,
    /// The output was longer than the limit and is incomplete.
    pub cut: bool,
}
pub(super) fn gather(cmd: &mut Command, input: Vec<u8>) -> Result<Answer> {
    let (time, cancel) = allowed(LOCAL);
    let limit = Limit {
        time,
        cancel: &cancel,
        hooks: false,
    };
    gather_within(cmd, input, limit)
}
pub(super) fn gather_within(cmd: &mut Command, input: Vec<u8>, limit: Limit<'_>) -> Result<Answer> {
    let (mut out, mut err) = (Vec::new(), Tail::default());
    let mut cut = false;
    let end = run(cmd, input, limit, &mut |chunk| {
        match chunk {
            Chunk::Out(bytes) => {
                let room = (LIMIT as usize).saturating_sub(out.len());
                cut |= bytes.len() > room;
                out.extend_from_slice(&bytes[..bytes.len().min(room)]);
            }
            Chunk::Err(bytes) => err.push(bytes),
            Chunk::Tick => {}
        }
        // A question can be cut short. A command that changes files has to reach its own end:
        // `git switch` lists every changed file before it moves HEAD.
        !cut || limit.hooks
    })?;
    let code = match end {
        End::Done(code) => code,
        End::Enough => Some(0),
        End::Late => return Err(LATE.into()),
        End::Cancelled => return Err("İptal edildi.".into()),
    };
    Ok(Answer {
        code,
        out,
        err: err.text(),
        cut,
    })
}
pub(super) const LATE: &str = "Git zamanında yanıt vermedi. Biraz sonra tekrar dene.";

/// The answer to a question that Git may answer with silence and exit code 1.
pub(super) fn maybe(dir: &Path, args: &[&str]) -> Result<Option<String>> {
    let answer = gather(local(dir).args(args), vec![])?;
    match answer.code {
        _ if answer.cut => {
            Err("Git çıktısı 2 MiB sınırını geçti. Bu işlemi terminalde yap.".into())
        }
        Some(0) => String::from_utf8(answer.out)
            .map(|s| Some(s.trim_end_matches(['\r', '\n']).to_owned()))
            .map_err(|_| "Git çıktısı UTF-8 değil. Bu işlemi terminalde yap.".into()),
        code if declined(code, &answer.err) => Ok(None),
        _ => Err(explain(&answer.err)),
    }
}
/// Exit code 1 alone is an answer, also next to a warning that has nothing to do with it.
fn declined(code: Option<i32>, err: &str) -> bool {
    code == Some(1) && !complains(err)
}
pub(super) fn complains(err: &str) -> bool {
    err.lines().any(complaint)
}
/// On macOS `git` can be a stand-in that only looks for the developer tools and then complains
/// under its own name.
fn complaint(line: &str) -> bool {
    let starts = ["fatal:", "error:", "xcrun:", "xcode-select:"];
    starts.iter().any(|start| line.starts_with(start))
}
pub(super) fn text(dir: &Path, args: &[&str]) -> Result<String> {
    Ok(maybe(dir, args)?.unwrap_or_default())
}
/// Hands a list to a command that changes something.
pub(super) fn feed(cmd: &mut Command, input: Vec<u8>) -> Result<()> {
    let answer = gather(cmd, input)?;
    if answer.code == Some(0) {
        return Ok(());
    }
    Err(explain(&answer.err))
}

/// Passes on NUL-terminated records as they arrive, so that a long list is never held as one
/// text. Returning false ends the listing. True when Git was fast enough.
pub(super) fn records_within(
    cmd: &mut Command,
    time: Duration,
    each: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<bool> {
    let (mut rest, mut err) = (Vec::new(), Tail::default());
    let mut long = false;
    let (time, cancel) = allowed(time);
    let limit = Limit {
        time,
        cancel: &cancel,
        hooks: false,
    };
    let end = run(cmd, vec![], limit, &mut |chunk| {
        let mut bytes = match chunk {
            Chunk::Out(bytes) => bytes,
            Chunk::Err(bytes) => {
                err.push(bytes);
                return true;
            }
            Chunk::Tick => return true,
        };
        while let Some(n) = bytes.iter().position(|b| *b == 0) {
            rest.extend_from_slice(&bytes[..n]);
            let more = each(&rest);
            rest.clear();
            if !more {
                return false;
            }
            bytes = &bytes[n + 1..];
        }
        rest.extend_from_slice(bytes);
        long = rest.len() > RECORD;
        !long
    })?;
    match end {
        _ if long => Err("Git çıktısı okunamadı, çünkü bir satırı 1 MiB sınırını geçiyor. Bu işlemi terminalde yap.".into()),
        End::Done(Some(0)) | End::Enough => Ok(true),
        End::Done(code) if declined(code, &err.text()) => Ok(true),
        End::Done(_) => Err(explain(&err.text())),
        End::Late | End::Cancelled => Ok(false),
    }
}
/// The same for lists that are useless when a part is missing.
pub(super) fn records(cmd: &mut Command, each: &mut dyn FnMut(&[u8]) -> bool) -> Result<()> {
    if records_within(cmd, LOCAL, each)? {
        return Ok(());
    }
    Err(LATE.into())
}

/// The work tree a folder belongs to. Every path in this API is relative to `root`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub root: PathBuf,
    /// Belongs to this work tree alone when the repository has several.
    pub git: PathBuf,
}
impl Place {
    pub fn find(dir: &Path) -> Result<Self> {
        if !dir.is_dir() {
            return Err("Proje klasörü bulunamadı. Klasörü yeniden seç.".into());
        }
        let both = text(dir, &["rev-parse", "--show-toplevel", "--absolute-git-dir"])?;
        // With a line break in a folder name the two cannot be told apart. Guessing could end
        // in another repository.
        let (root, git) = both
            .split_once('\n')
            .filter(|(root, git)| !root.is_empty() && !git.is_empty() && !git.contains('\n'))
            .ok_or("Git deposunun yeri okunamadı. Başka bir klasör seç.")?;
        #[cfg(windows)]
        let root = root.strip_suffix('\r').unwrap_or(root);
        Ok(Self {
            root: root.into(),
            git: git.into(),
        })
    }
    /// Branches are kept in tables instead of files. Then only Git itself can look them up.
    pub fn refs_in_tables(&self) -> bool {
        self.git.join("reftable").is_dir()
    }
}

pub(super) const SEALED: &str = "Git deposuna yazılamıyor. .git klasörünün izinlerini kontrol et.";
/// Git's complaint in English, turned into something the user can act on.
pub(super) fn explain(err: &str) -> String {
    let other = || format!("Git işlemi başarısız. {}", gist(err));
    let has = |s: &str| err.contains(s);
    let reason = known(err).or_else(|| {
        // The name of the file is part of the output.
        if has(".lock': File exists") {
            return Some("Git deposunu şu an başka bir işlem kullanıyor. Biraz sonra tekrar dene. Çalışan bir Git yoksa ve hata sürüyorsa .git klasöründe kalan .lock dosyasını sil.");
        }
        let sealed = has(".lock': Permission denied")
            || has("insufficient permission for adding an object")
            || has("Read-only file system");
        sealed.then_some(SEALED)
    });
    reason.map_or_else(|| other().trim_end().into(), Into::into)
}
/// Complaints that come before Git touches anything.
pub(super) fn known(err: &str) -> Option<&'static str> {
    let has = |s: &str| err.contains(s);
    Some(if has("not a git repository") {
        super::status::NONE
    } else if has("detected dubious ownership") || has("unsafe repository") {
        "Klasörün sahibi başka bir kullanıcı, bu yüzden Git burada çalışmıyor. Klasöre güveniyorsan terminalde git config --global --add safe.directory KLASÖR çalıştır."
    } else if has("xcrun: error") || has("xcode-select: ") {
        "Git için Apple’ın geliştirici araçları gerekli. Terminalde xcode-select --install çalıştır, sonra tekrar dene."
    } else if has("must be run in a work tree") {
        "Bu Git deposunda çalışma klasörü yok. Dosyaların bulunduğu klasörü seç."
    } else if has("index.lock': Permission denied") || has("index.lock': Read-only") {
        SEALED
    } else if has("index.lock") {
        "Git deposunu şu an başka bir işlem kullanıyor. Biraz sonra tekrar dene. Çalışan bir Git yoksa ve hata sürüyorsa .git/index.lock dosyasını sil."
    } else {
        return None;
    })
}
/// The line that matters in a longer output, short enough for a message.
pub(super) fn gist(text: &str) -> String {
    let lines = || text.lines().map(clean).filter(|l| !l.is_empty());
    let main = lines().find(|l| complaint(l));
    let line = main.or_else(|| lines().next_back()).unwrap_or_default();
    line.chars().take(300).collect()
}

/// The last part of what a program printed.
#[derive(Default)]
pub(super) struct Tail {
    bytes: VecDeque<u8>,
    cut: bool,
}
impl Tail {
    pub fn push(&mut self, new: &[u8]) {
        let extra = (self.bytes.len() + new.len()).saturating_sub(TAIL);
        self.cut |= extra > 0;
        self.bytes.drain(..extra.min(self.bytes.len()));
        self.bytes.extend(&new[new.len().saturating_sub(TAIL)..]);
    }
    fn last(&self, n: usize) -> String {
        let skip = self.bytes.len().saturating_sub(n);
        let bytes = self.bytes.iter().skip(skip).copied().collect::<Vec<_>>();
        String::from_utf8_lossy(&bytes).into_owned()
    }
    pub fn text(&self) -> String {
        let text = self.last(TAIL);
        // The first line is probably incomplete, possibly in the middle of a colour code.
        let text = match text.split_once('\n') {
            Some((_, rest)) if self.cut => rest,
            _ => &text,
        };
        plain(text).trim().into()
    }
    /// The last line with something on it, short enough for one row.
    pub fn line(&self) -> String {
        let text = plain(&self.last(4096));
        let line = text.lines().rev().map(clean).find(|l| !l.is_empty());
        line.unwrap_or_default().chars().take(200).collect()
    }
}

/// Program output is untrusted. Drops colours, cursor movement, progress that was drawn over,
/// control characters and any login inside an address.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => skip_escape(&mut chars),
            '\u{9b}' => skip_until(&mut chars, |c| ('@'..='~').contains(&c)),
            '\r' if matches!(chars.peek(), None | Some('\r' | '\n')) => {}
            // The same row is drawn again, as progress does.
            '\r' => out.truncate(out.rfind('\n').map_or(0, |i| i + 1)),
            c => out.push(c),
        }
    }
    without_login(&safe(&out))
}
type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;
fn skip_until(chars: &mut Chars<'_>, end: impl Fn(char) -> bool) {
    for c in chars.by_ref() {
        if end(c) {
            break;
        }
    }
}
fn skip_escape(chars: &mut Chars<'_>) {
    match chars.next() {
        Some('[') => skip_until(chars, |c| ('@'..='~').contains(&c)),
        // Titles and links end with a bell or with ESC \.
        Some(']' | 'P' | 'X' | '^' | '_') => {
            skip_until(chars, |c| matches!(c, '\u{7}' | '\u{1b}'));
            if chars.peek() == Some(&'\\') {
                chars.next();
            }
        }
        // `ESC ( B` chooses a character set. Its last character is not text either.
        Some(' '..='/') => skip_until(chars, |c| ('0'..='~').contains(&c)),
        _ => {}
    }
}
/// `https://name:token@host/x` becomes `https://host/x`.
pub(super) fn without_login(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '\'' | '"' | '<' | '>'))
            .unwrap_or(tail.len());
        rest = match tail[..end].rfind('@') {
            Some(at) => &tail[at + 1..],
            None => tail,
        };
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_bounded_and_cannot_control_the_window() {
        let mut tail = Tail::default();
        // The second one is what `tput sgr0` prints.
        tail.push(b"\x1b[31mhata\x1b(B\x1b[m\x1b]0;ba\xc5\x9fl\xc4\xb1k\x07 var\r\n");
        tail.push("Yazılıyor:  10%\rYazılıyor: 100%, bitti\n\u{202e}ters\x07\n\n".as_bytes());
        assert_eq!(tail.text(), "hata var\nYazılıyor: 100%, bitti\nters");
        assert_eq!(tail.line(), "ters");
        tail.push(&vec![b'x'; TAIL * 2]);
        tail.push(b"\nson\n");
        assert!(tail.bytes.len() <= TAIL);
        assert_eq!(tail.text(), "son");
    }

    #[cfg(unix)]
    pub(super) fn shell(script: &str) -> Command {
        let mut sh = Command::new("sh");
        std::os::unix::process::CommandExt::process_group(&mut sh, 0);
        sh.args(["-c", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        sh
    }

    #[cfg(unix)]
    #[test]
    fn a_slow_listener_misses_nothing() {
        // Everything is in the pipe long before it was dealt with, and `sh` is gone by then.
        let script = "i=0; while [ $i -lt 4000 ]; do printf '%0100d\\0' $i; i=$((i+1)); done";
        let mut count = 0;
        records(&mut shell(script), &mut |_| {
            if count % 1000 == 0 {
                thread::sleep(Duration::from_millis(250));
            }
            count += 1;
            true
        })
        .unwrap();
        assert_eq!(count, 4000);
        // More input than fits into a pipe, while the answer is not read yet.
        let input = vec![b'x'; 1024 * 1024];
        let answer = gather(&mut shell("cat"), input.clone()).unwrap();
        assert_eq!((answer.code, answer.out), (Some(0), input));
        let answer = gather(&mut shell("yes"), vec![]).unwrap();
        assert!(answer.cut && answer.out.len() == LIMIT as usize);
    }

    #[test]
    fn a_warning_does_not_turn_a_no_into_an_error() {
        let warning = "warning: unable to access '/x/git/attributes': Permission denied";
        assert!(declined(Some(1), "") && declined(Some(1), warning));
        assert!(!declined(Some(1), &format!("{warning}\nerror: bozuk")));
        assert!(!declined(Some(0), "") && !declined(Some(128), "") && !declined(None, ""));
        // What macOS says after many an update, also with exit code 1.
        let tools = "xcrun: error: invalid active developer path (/Library/x), missing xcrun";
        assert!(!declined(Some(1), tools));
        assert!(explain(tools).contains("xcode-select --install"));
    }

    #[cfg(unix)]
    #[test]
    fn a_process_left_behind_is_not_awaited_and_not_harmed() {
        let mark = env::temp_dir().join(format!("ortak-git-iz-{}", std::process::id()));
        let script = format!(
            "(sleep 4; echo geç; echo yaşıyor > '{}') & echo bitti",
            mark.display()
        );
        let limit = Limit {
            time: LOCAL,
            cancel: &AtomicBool::new(false),
            hooks: true,
        };
        let started = Instant::now();
        let answer = gather_within(&mut shell(&script), vec![], limit).unwrap();
        assert_eq!((answer.code, &*answer.out), (Some(0), &b"bitti\n"[..]));
        assert!(started.elapsed() < Duration::from_millis(3500));
        while !mark.exists() && started.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(mark.exists());
        std::fs::remove_file(mark).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn talking_too_much_stops_only_a_question() {
        let end = |hooks| {
            let limit = Limit {
                time: LOCAL,
                cancel: &AtomicBool::new(false),
                hooks,
            };
            let script = "head -c 3000000 /dev/zero; exit 7";
            gather_within(&mut shell(script), vec![], limit).unwrap()
        };
        assert!(end(false).cut);
        let answer = end(true);
        assert!(answer.cut && answer.out.len() == LIMIT as usize);
        assert_eq!(answer.code, Some(7));
    }

    #[cfg(unix)]
    #[test]
    fn time_and_cancel_stop_a_command() {
        let end = |time, cancel| {
            let limit = Limit {
                time: Duration::from_millis(time),
                cancel: &AtomicBool::new(cancel),
                hooks: true,
            };
            run(&mut shell("sleep 1000"), vec![], limit, &mut |_| true).unwrap()
        };
        let started = Instant::now();
        assert_eq!(end(100, false), End::Late);
        assert_eq!(end(60_000, true), End::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(20));
        let missing = &mut Command::new("ortak-boyle-bir-program-yok");
        assert!(gather(missing, vec![]).is_err_and(|e| e.contains("Git’i kur")));
    }

    #[test]
    fn complaints_are_short() {
        let long = format!("hint: x\nfatal: {}\n", "ş".repeat(5000));
        assert_eq!(explain(&long).chars().count(), 322);
        assert_eq!(explain("bir\n\n iki \n"), "Git işlemi başarısız. iki");
        assert_eq!(explain(""), "Git işlemi başarısız.");
    }

    #[test]
    fn logins_never_reach_the_user() {
        assert_eq!(
            without_login("x 'https://ali:gizli@ornek.test/a@b' ve ssh://git@h/x, a@b.c"),
            "x 'https://ornek.test/a@b' ve ssh://h/x, a@b.c"
        );
        assert_eq!(without_login("https://token@h"), "https://h");
        assert_eq!(without_login("://"), "://");
    }
}
