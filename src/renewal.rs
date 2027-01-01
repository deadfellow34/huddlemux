//! The assistants on this computer renew themselves with a command of their own. Which program
//! that may be, and its words, is fixed here: a window only names one of three, also the one
//! that comes over SSH. No text of a request ever gets into a command.
use crate::{
    connection::{Connection, Profile},
    discovery::{self, Entry, LaunchSpec},
    json::{self, Value, quote},
    model::clean,
    quiet, secrets, system,
};
use std::{
    collections::VecDeque,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// In the hello of a host that knows the request of the same name.
pub const FEATURE: &str = "assistant-renewal-v1";
/// A slow line and a big program. Nobody waits longer.
const LIMIT: Duration = Duration::from_secs(20 * 60);
/// The end of what the program says is enough to see why it failed.
const LINES: usize = 24;
const LINE: usize = 400;
const HEARD: u64 = 1024 * 1024;

pub const USED: &str = "Bu asistan şu anda bir sohbette çalışıyor. Yanıtı bitince güncelle.";
const HELD: &str = "Bu asistanın güncellemesi zaten sürüyor.";
const UNKNOWN: &str = "Bu asistan buradan güncellenemez.";

/// Who has such a command, and its words. They were read in `--help` of each program: Claude
/// Code 2.1, Codex 0.180 and Antigravity 1.6. It also knows how the program was installed.
const WAYS: [(Connection, &[&str]); 3] = [
    (Connection::Claude, &["update"]),
    (Connection::Codex, &["update"]),
    (Connection::LocalAcp(Profile::Antigravity), &["update"]),
];
pub fn known() -> impl Iterator<Item = Connection> {
    WAYS.iter().map(|(c, _)| *c)
}
fn way(bin: &str) -> Option<(Connection, &'static [&'static str])> {
    WAYS.into_iter().find(|(c, _)| c.provider().bin() == bin)
}

/// How a program stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub bin: String,
    pub installed: bool,
    /// The number of the version, or "" when it does not tell one.
    pub version: String,
    /// A newer one that the program itself has already heard of. Only Codex writes that down.
    pub newer: String,
}
/// What became of a try.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// The program itself says that it went well.
    pub well: bool,
    pub before: String,
    pub after: String,
    /// The last lines of what the program said.
    pub said: String,
}

/// So many updates run in this process.
static RUNS: AtomicUsize = AtomicUsize::new(0);
struct Run;
impl Run {
    fn begins() -> Self {
        RUNS.fetch_add(1, Ordering::AcqRel);
        Self
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        RUNS.fetch_sub(1, Ordering::AcqRel);
    }
}
pub(crate) fn runs() -> bool {
    RUNS.load(Ordering::Acquire) > 0
}
/// Waits until no update runs any more. One that is cut off could leave half a program, and
/// `LIMIT` ends each of them.
pub(crate) fn finish() {
    while runs() {
        thread::sleep(Duration::from_millis(100))
    }
}

/// Looks at the three programs. Nothing is installed or changed by this. `project` is the
/// folder in view: as for a chat, no program inside of it is ever started.
pub fn stand(project: &Path) -> Result<Vec<Standing>, String> {
    let place = place()?;
    let look = |c: Connection| {
        let bin = c.provider().bin();
        let spec = found(c, project, &place);
        let installed = spec.is_ok();
        let version = spec
            .and_then(|spec| version(&spec, &place))
            .unwrap_or_default();
        let newer = if c == Connection::Codex {
            heard()
        } else {
            None
        };
        Standing {
            newer: newer.filter(|n| later(n, &version)).unwrap_or_default(),
            bin: bin.into(),
            installed,
            version,
        }
    };
    Ok(known().map(look).collect())
}
/// Runs the program's own command. `used`: whether one of its chats is at work, as far as the
/// caller knows. Terminals of this computer are looked at here.
pub fn renew(bin: &str, project: &Path, used: bool) -> Result<Done, String> {
    let (connection, words) = way(bin).ok_or(UNKNOWN)?;
    if used || crate::remote::live::uses(bin) {
        return Err(USED.into());
    }
    let place = place()?;
    let spec = found(connection, project, &place)?;
    let _one = system::lock(&place.join(format!("renewal-{bin}.lock")), false)
        .map_err(|_| HELD.to_owned())?;
    let _run = Run::begins();
    let before = version(&spec, &place).unwrap_or_default();
    let (well, said) = run(&spec, words, &place, LIMIT)?;
    // Its place can have changed with it.
    let after = found(connection, project, &place)
        .and_then(|spec| version(&spec, &place))
        .unwrap_or_default();
    Ok(Done {
        well,
        before,
        after,
        said,
    })
}
/// The program that a chat of this project would use.
fn found(c: Connection, project: &Path, place: &Path) -> Result<LaunchSpec, String> {
    let project = if project.is_dir() { project } else { place };
    discovery::resolve(c.provider(), project)
}
/// A folder without a project in it: its settings and hooks have no part in this.
fn place() -> Result<PathBuf, String> {
    let own = system::own()?;
    system::private(&own).map_err(|e| e.to_string())?;
    own.canonicalize().map_err(|e| e.to_string())
}
fn version(spec: &LaunchSpec, place: &Path) -> Result<String, String> {
    let told = match spec.entry {
        // The file of a program that renews itself changes with it.
        Entry::Native => crate::acp::remembered(spec, place, &["--version"]),
        Entry::Node(_) => crate::acp::probe(spec, place, &["--version"]),
    }?;
    number(&told).ok_or_else(|| "Sürüm okunamadı.".into())
}
/// The first word that is a version: "codex-cli 0.180.0", "2.1.358 (Claude Code)", "1.6.5".
fn number(told: &str) -> Option<String> {
    let mut words = told.split_whitespace();
    let word = words.find(|word| parts(word).is_some())?;
    Some(word.strip_prefix('v').unwrap_or(word).to_owned())
}
fn parts(version: &str) -> Option<([u64; 3], bool)> {
    let version = version.strip_prefix('v').unwrap_or(version);
    if version.len() > 40 || !version.is_ascii() {
        return None;
    }
    let (base, preview) = match version.split_once('-') {
        Some((base, rest)) => (base, !rest.is_empty()),
        None => (version, false),
    };
    let mut all = base.split('.').map(|n| n.parse::<u64>().ok());
    let three = [all.next()??, all.next()??, all.next()??];
    // A finished version comes after its previews.
    all.next().is_none().then_some((three, !preview))
}
fn later(one: &str, other: &str) -> bool {
    matches!((parts(one), parts(other)), (Some(a), Some(b)) if a > b)
}
/// What Codex has found out by itself about its newest version.
fn heard() -> Option<String> {
    let home = env::var_os("CODEX_HOME").filter(|dir| !dir.is_empty());
    let home = home.map(PathBuf::from);
    let home = home.or_else(|| Some(PathBuf::from(crate::model::home()?).join(".codex")))?;
    heard_in(&home.join("version.json"))
}
fn heard_in(file: &Path) -> Option<String> {
    let few = fs::metadata(file)
        .ok()
        .is_some_and(|m| m.is_file() && m.len() < 4096);
    let data = few.then(|| fs::read(file).ok())??;
    let told = json::parse(&data)?;
    number(told["latest_version"].text())
}

/// Runs it without a terminal and without input. Whether it ended well, and its last lines.
fn run(
    spec: &LaunchSpec,
    words: &[&str],
    place: &Path,
    limit: Duration,
) -> Result<(bool, String), String> {
    let mut cmd = spec.command(place)?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.env("NO_COLOR", "1").env("TERM", "dumb");
    let mut child = quiet::spawn(cmd.args(words), false, true).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let tree = crate::process_tree::Tree::attach_lasting(&child);
    let (tell, told) = mpsc::channel();
    for pipe in [child.output(), child.errors()].into_iter().flatten() {
        let tell = tell.clone();
        thread::spawn(move || listen(pipe, &tell));
    }
    drop(tell);
    let mut said = Said::default();
    let start = Instant::now();
    let ended = loop {
        while let Ok(part) = told.try_recv() {
            said.hear(&part)
        }
        if let Ok(Some(status)) = child.try_wait() {
            break Some(status.success());
        }
        if start.elapsed() > limit {
            break None;
        }
        thread::sleep(Duration::from_millis(40));
    };
    if ended.is_none() {
        // SAFETY: the program was not waited for, so the number of its group is still its own.
        #[cfg(unix)]
        unsafe {
            unsafe extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            kill(-(child.id() as i32), 9);
        }
        let _ = child.kill();
        let _ = child.wait();
        return Err("Güncelleme çok uzun sürdü ve durduruldu.".into());
    }
    // A helper that it leaves behind on purpose goes on.
    #[cfg(windows)]
    if let Some(tree) = tree {
        tree.release()
    }
    // Such a helper can hold the ends open and go on writing. Nobody waits for that.
    let end = Instant::now();
    while end.elapsed() < Duration::from_secs(1)
        && let Ok(part) = told.recv_timeout(Duration::from_millis(200))
    {
        said.hear(&part)
    }
    Ok((ended == Some(true), said.words()))
}
fn listen(pipe: Box<dyn Read + Send>, tell: &mpsc::Sender<Vec<u8>>) {
    let mut pipe = pipe.take(HEARD);
    let mut part = [0; 8192];
    while let Ok(n @ 1..) = pipe.read(&mut part) {
        if tell.send(part[..n].to_vec()).is_err() {
            return;
        }
    }
    // What comes after that is read and forgotten, or the program would stand still.
    let _ = std::io::copy(&mut pipe.into_inner(), &mut std::io::sink());
}
/// The last lines of a program. A line that is written over again, as a bar is, counts once.
#[derive(Default)]
struct Said {
    lines: VecDeque<String>,
    open: Vec<u8>,
    /// It went back to the start of the line. Windows does that at the end of each one.
    back: bool,
}
impl Said {
    fn hear(&mut self, part: &[u8]) {
        for &b in part {
            if std::mem::replace(&mut self.back, b == b'\r') && !matches!(b, b'\r' | b'\n') {
                self.open.clear()
            }
            match b {
                b'\n' => self.close(),
                b'\r' => {}
                _ if self.open.len() < 4 * LINE => self.open.push(b),
                _ => {}
            }
        }
    }
    fn close(&mut self) {
        let line = std::mem::take(&mut self.open);
        // Hidden before it is cut: half a key would not be known as one.
        let line = plain(&String::from_utf8_lossy(&line));
        let line = secrets::mask(&line);
        if line.is_empty() {
            return;
        }
        if self.lines.len() == LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line.chars().take(LINE).collect())
    }
    fn words(mut self) -> String {
        self.close();
        let lines: Vec<_> = self.lines.into();
        secrets::mask(&lines.join("\n")).into_owned()
    }
}
/// Without the signs that move a cursor or paint.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut signs = line.chars();
    while let Some(c) = signs.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        if signs.next() == Some('[') {
            let _ = signs.find(|c| ('@'..='~').contains(c));
        }
    }
    clean(&out)
}

/// The answer to a request of a window: `look`, or `renew` with one of the three names.
pub(crate) fn answer(
    v: &Value<'_>,
    project: &Path,
    write: bool,
    used: bool,
) -> Result<String, String> {
    match v["action"].text() {
        "look" => Ok(encode(&stand(project)?)),
        "renew" if !write => Err("Salt okunur. Önce yazmayı aç.".into()),
        "renew" => {
            let done = renew(v["bin"].text(), project, used)?;
            Ok(format!(
                r#"{{"well":{},"before":{},"after":{},"said":{}}}"#,
                done.well,
                quote(&done.before),
                quote(&done.after),
                quote(&done.said)
            ))
        }
        _ => Err(UNKNOWN.into()),
    }
}
fn encode(all: &[Standing]) -> String {
    let row = |s: &Standing| {
        format!(
            r#"{{"bin":{},"installed":{},"version":{},"newer":{}}}"#,
            quote(&s.bin),
            s.installed,
            quote(&s.version),
            quote(&s.newer)
        )
    };
    let rows: Vec<_> = all.iter().map(row).collect();
    format!(r#"{{"assistants":[{}]}}"#, rows.join(","))
}
/// A version that another computer tells, for the window: a number or nothing.
pub fn told_version(told: &str) -> String {
    number(told).unwrap_or_default()
}

#[cfg(test)]
mod tests;
