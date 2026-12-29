//! Commit, push, pull and fetch.
//!
//! All of them work in the same way. `prepare` only looks, refuses what cannot work and keeps
//! what it saw. `title` and `detail` describe it for a confirmation. `run` looks again, refuses
//! when something changed in between and blocks until Git is done. Hooks can take minutes, so
//! call it on a thread of its own and hold no lock meanwhile.
use super::run::{self, Chunk, End, Limit, Tail};
use super::{Path, PathBuf, Result};
use crate::{json, model::clean};
use std::{
    env, fs,
    io::{Read, Seek},
    process::{self, Command},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime},
};

mod commit;
mod connect;
mod discard;
mod halt;
mod index;
mod join;
mod stash;
mod sync;
pub use commit::{Commit, Part, stamp};
pub use connect::{Connect, address};
pub use discard::{Discard, Fate, Thrown};
pub use halt::{Finish, GiveUp};
pub use join::{Land, Merge, Source};
pub use stash::{Aside, PutAside};
pub use sync::{BEHIND, Fetch, Pull, Push, pull_request_page, tags, told_away};
pub(super) use sync::{count, subjects};

/// Commit and push run the hooks of the project, and those run tests.
const WRITING: Duration = Duration::from_secs(600);
const READING: Duration = Duration::from_secs(300);
/// Faster than this nobody can read the lines.
const REPORT: Duration = Duration::from_millis(80);
const LOG: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Prepare,
    /// A hook of the project is running. Holds its name, such as `pre-commit`.
    Hook(String),
    Sign,
    Commit,
    Push,
    Fetch,
    /// The files take on what was fetched. A request to stop has to wait for that.
    Update,
}
impl Phase {
    pub fn label(&self) -> String {
        match self {
            Self::Prepare => "Dosyalar hazırlanıyor",
            Self::Hook(name) => return format!("{name} hook’u çalışıyor"),
            Self::Sign => "Commit imzalanıyor",
            Self::Commit => "Commit oluşturuluyor",
            Self::Push => "Commit’ler gönderiliyor",
            Self::Fetch => "Uzaktaki değişiklikler alınıyor",
            Self::Update => "Dosyalar güncelleniyor",
        }
        .into()
    }
}

/// What is going on right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub phase: Phase,
    /// The last line that was printed in this phase, cleaned. Often empty.
    pub line: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// A sentence or two for the user, sometimes on several lines.
    pub message: String,
    /// The end of what Git and the hooks printed. Cleaned but untrusted.
    pub output: String,
    /// It is not over: there are conflicts to solve, or something to look at before it goes on.
    pub halted: bool,
}
impl Done {
    pub fn new(message: impl Into<String>, output: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            output: output.into(),
            halted: false,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What happened and what to do next.
    pub message: String,
    pub output: String,
}
impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            message,
            output: String::new(),
        }
    }
}
impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

/// A folder that only this user can read. It goes away with everything in it.
pub(super) struct Temp(PathBuf);
impl Temp {
    pub fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = (
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            SystemTime::now(),
        );
        let name = format!("huddlemux-git-{:016x}", crate::cache::hash(id));
        let error = |e| format!("Geçici klasör açılamadı. Diskte yer olduğunu kontrol et. {e}");
        let path = std::path::absolute(env::temp_dir().join(name)).map_err(error)?;
        let mut folder = fs::DirBuilder::new();
        // Fails when the name exists, so nobody else can have prepared the folder.
        folder.recursive(false);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(&path).map_err(error)?;
        Ok(Self(path))
    }
    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// How one command ended.
struct Ended {
    end: End,
    /// What was going on when it ended.
    last: Phase,
    /// The hook or signing program that failed last.
    failed: Option<Phase>,
    output: String,
}
impl Ended {
    /// An app that was not started from a terminal often gets a shorter PATH.
    fn lacks_program(&self) -> bool {
        let starts = [
            "env: ",
            "error: cannot run ",
            "error: cannot spawn ",
            "fatal: cannot exec ",
        ];
        let missing = |line: &str| {
            line.contains("command not found")
                || line.ends_with(": not found")
                || line.ends_with(": No such file or directory")
                    && starts.iter().any(|start| line.starts_with(start))
        };
        self.output.lines().any(missing)
    }
    /// What to say when a hook of the project stopped everything.
    fn refused(&self) -> Option<String> {
        let Some(Phase::Hook(name)) = &self.failed else {
            return None;
        };
        Some(if self.lacks_program() {
            format!(
                "{name} hook’u gereken bir programı bulamadı. Program kuruluysa Huddlemux’u terminalden aç, sonra tekrar dene."
            )
        } else {
            format!(
                "{name} hook’u işlemi durdurdu. Çıktısına bakıp sorunu düzelt, sonra tekrar dene."
            )
        })
    }
}

/// The connection to the caller and the time that is left.
struct Job<'a> {
    report: &'a mut dyn FnMut(Step),
    cancel: &'a AtomicBool,
    until: Instant,
}
impl<'a> Job<'a> {
    fn new(report: &'a mut dyn FnMut(Step), cancel: &'a AtomicBool, time: Duration) -> Self {
        Self {
            report,
            cancel,
            until: Instant::now() + time,
        }
    }
    fn limit(&self) -> Limit<'a> {
        Limit {
            time: self.until.saturating_duration_since(Instant::now()),
            cancel: self.cancel,
            hooks: true,
        }
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    fn say(&mut self, phase: Phase) {
        (self.report)(Step {
            phase,
            line: String::new(),
        });
    }
    /// Runs a command that may start hooks, and reports what it is doing. `during` hears the
    /// phase again and again, also while the hook is silent.
    fn watch(
        &mut self,
        git: &mut Command,
        phase: Phase,
        temp: &Temp,
        during: &mut dyn FnMut(&Phase),
    ) -> Result<Ended> {
        let mut trace = Trace::attach(git, temp);
        let (mut all, mut recent) = (Tail::default(), Tail::default());
        let mut said = Step {
            phase: phase.clone(),
            line: String::new(),
        };
        (self.report)(said.clone());
        let mut at = Instant::now();
        let mut now = phase.clone();
        let limit = self.limit();
        let end = run::run(git, vec![], limit, &mut |chunk| {
            // Looked at first, so that a line counts for the hook that printed it.
            trace.read();
            let running = trace.running().unwrap_or(&phase);
            if now != *running {
                now = running.clone();
                recent = Tail::default();
            }
            if let Chunk::Out(bytes) | Chunk::Err(bytes) = chunk {
                all.push(bytes);
                recent.push(bytes);
            }
            if at.elapsed() >= REPORT {
                let step = Step {
                    phase: now.clone(),
                    line: recent.line(),
                };
                if step != said {
                    (self.report)(step.clone());
                    said = step;
                    at = Instant::now();
                }
            }
            during(&now);
            true
        })?;
        trace.read();
        Ok(Ended {
            end,
            last: now,
            failed: trace.failed,
            output: all.text(),
        })
    }
}

/// Git's own event log. It is the only reliable source for which hook is running or failed.
struct Trace {
    path: PathBuf,
    file: Option<fs::File>,
    rest: Vec<u8>,
    children: Vec<(u64, Phase)>,
    failed: Option<Phase>,
}
impl Trace {
    fn attach(git: &mut Command, temp: &Temp) -> Self {
        const NAME: &str = "GIT_TRACE2_EVENT";
        let path = temp.file("events");
        // Somebody who collects these events already keeps them, and gets fewer details here.
        if env::var_os(NAME).is_none_or(|v| v.is_empty()) {
            git.env(NAME, &path);
        }
        Self {
            path,
            file: None,
            rest: Vec::new(),
            children: Vec::new(),
            failed: None,
        }
    }
    fn running(&self) -> Option<&Phase> {
        self.children.last().map(|(_, phase)| phase)
    }
    fn read(&mut self) {
        let Some(mut file) = self.file.take().or_else(|| fs::File::open(&self.path).ok()) else {
            return;
        };
        let mut buf = [0; 8192];
        while let Ok(n @ 1..) = file.read(&mut buf) {
            for part in buf[..n].split_inclusive(|b| *b == b'\n') {
                self.rest.extend_from_slice(part);
                if part.ends_with(b"\n") {
                    let line = std::mem::take(&mut self.rest);
                    self.event(&line);
                } else if self.rest.len() > 1024 * 1024 {
                    self.rest.clear();
                }
            }
        }
        // A hook that starts Git thousands of times must not fill the disk. Every writer
        // appends, so the file can be emptied at any time.
        if file.stream_position().is_ok_and(|at| at > LOG)
            && fs::File::options()
                .write(true)
                .truncate(true)
                .open(&self.path)
                .is_ok()
        {
            let _ = file.rewind();
        }
        self.file = Some(file);
    }
    fn event(&mut self, line: &[u8]) {
        let Some(event) = json::parse(line) else {
            return;
        };
        // A nested id belongs to a Git that was started by a hook.
        if event["sid"].text().contains('/') {
            return;
        }
        let id = event["child_id"].number().unwrap_or(u64::MAX);
        match event["event"].text() {
            "child_start" => {
                let signs = |a: &json::Value<'_>| matches!(a.text(), "-bsau" | "sign");
                if event["child_class"].text() == "hook" {
                    let name = clean(event["hook_name"].text());
                    self.children.push((id, Phase::Hook(name)));
                } else if event["argv"].items().iter().any(signs) {
                    self.children.push((id, Phase::Sign));
                }
            }
            "child_exit" => {
                if let Some(at) = self.children.iter().position(|(child, _)| *child == id) {
                    let (_, phase) = self.children.remove(at);
                    if event["code"].number::<i64>() != Some(0) {
                        self.failed = Some(phase);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `n` lines of a list and how many there are besides.
fn listed(out: &mut String, label: &str, rows: &[String], total: usize, n: usize) {
    for row in rows.iter().take(n) {
        out.push_str(&format!("\n{label} · {row}"));
    }
    let more = total.saturating_sub(rows.len().min(n));
    if more > 0 {
        out.push_str(&format!("\nve {more} tane daha"));
    }
}
