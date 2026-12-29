//! What the Git page of a window does in a repository of this computer: commit, send, take,
//! put aside, throw away, and ask GitHub. Each of them runs on a thread of its own beside the
//! other requests, tells how far it has come and can be stopped. None can ask for a password:
//! where a login is missing it fails with a sentence that says so.
//!
//! What sends commits or changes files is told first (`Face`) and gets a code. It happens
//! only when the window sends that code back, and only if everything is still as it was told.
use super::{BAD, READ_ONLY, STALE, random_code, roads::AT_WORK};
use crate::{
    git::{
        message::{self, Suggestion},
        request::{self, Gh},
        snapshot::Store,
        wire::errand,
        write::{Discard, Failure, GiveUp, Land, Merge, Push, PutAside, Step, Thrown},
    },
    json::{Value, quote},
    system,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

mod work;

/// The word in the answer to hello, and that of the request.
pub const FEATURE: &str = "git-errands-v1";
/// So many run at once, or wait for the window to fetch their end.
const MOST: usize = 12;
/// Nobody asks for the end any more after this time.
const KEPT: Duration = Duration::from_secs(3600);
/// Questions that wait for a yes, and things that can be brought back in one folder.
const PLANS: usize = 8;
const HOMES: usize = 32;
const THROWN: usize = 10;
const LOST: &str = "Git işlemi beklenmedik şekilde kesildi. Listeye bakıp tekrar dene.";

type Outcome = Result<String, Failure>;
type Work = Box<dyn FnOnce(&mut dyn FnMut(Step), &Arc<AtomicBool>) -> Outcome + Send>;

/// A look needs no permission to write.
pub fn looks(v: &Value) -> bool {
    let look = |what: &str| matches!(what, "state" | "past" | "page" | "request" | "watch");
    match v["action"].text() {
        "begin" => look(v["what"].text()),
        "follow" | "stop" => true,
        _ => false,
    }
}

/// Something that waits for a yes.
enum Plan {
    Push(Push),
    Take(Merge),
    Land(Land),
    Throw(Discard),
    Aside(PutAside),
    Quit(GiveUp),
}

type Writer = dyn Fn(&message::Request, Option<&str>, &Arc<AtomicBool>) -> Result<Suggestion, message::Failure>
    + Send
    + Sync;
/// The programs of others that this starts.
#[derive(Clone)]
pub struct Tools {
    pub gh: fn(&Path) -> Option<Gh>,
    /// Writes about files, or about everything since a commit.
    pub writer: Arc<Writer>,
    /// Where copies of what is thrown away lie. None: with those of the turns.
    pub store: Option<PathBuf>,
}
impl Default for Tools {
    fn default() -> Self {
        // No test may reach a real program.
        #[cfg(test)]
        return Self {
            gh: |_| None,
            writer: Arc::new(|_, _, _| Err(String::new().into())),
            store: None,
        };
        #[cfg(not(test))]
        Self {
            gh: Gh::find,
            writer: Arc::new(|wish, since, cancel| match since {
                Some(since) => message::introduce(wish, since, cancel),
                None => message::suggest(wish, cancel),
            }),
            store: None,
        }
    }
}

/// What was thrown away through this connection. The copies go with it.
#[derive(Default)]
struct Bin {
    place: Option<PathBuf>,
    store: Option<Store>,
    thrown: HashMap<PathBuf, Vec<Thrown>>,
}
impl Bin {
    fn store(&mut self) -> Result<&Store, String> {
        if self.store.is_none() {
            let place = match &self.place {
                Some(place) => place.clone(),
                None => system::own()?.join("turns"),
            };
            self.store = Some(Store::open(&place)?)
        }
        self.store.as_ref().ok_or_else(|| LOST.into())
    }
    fn put(&mut self, dir: &Path, thrown: Thrown) {
        let all = self.thrown.entry(dir.to_owned()).or_default();
        all.push(thrown);
        let over = all.len().saturating_sub(THROWN);
        all.drain(..over);
    }
}
#[derive(Clone, Default)]
struct Shared {
    plans: Arc<Mutex<Vec<(String, Plan)>>>,
    bin: Arc<Mutex<Bin>>,
    /// Where the pull requests of a folder are. GitHub was asked for these.
    homes: Arc<Mutex<Vec<(PathBuf, request::Home)>>>,
    tools: Tools,
}
fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Shared {
    fn at_home(&self, dir: &Path, home: request::Home) {
        let mut all = open(&self.homes);
        all.retain(|(place, known)| (&**place, known) != (dir, &home));
        all.push((dir.to_owned(), home));
        let over = all.len().saturating_sub(HOMES);
        all.drain(..over);
    }
    fn is_home(&self, dir: &Path, home: &request::Home) -> bool {
        let all = open(&self.homes);
        all.iter()
            .any(|(place, known)| (&**place, known) == (dir, home))
    }
    /// Keeps a plan and gives its code.
    fn keep(&self, plan: Plan) -> Result<String, String> {
        let code = random_code()?;
        let mut all = open(&self.plans);
        all.push((code.clone(), plan));
        let over = all.len().saturating_sub(PLANS);
        all.drain(..over);
        Ok(code)
    }
    fn take(&self, code: &str) -> Result<Plan, String> {
        let mut all = open(&self.plans);
        let at = all.iter().position(|(own, _)| own == code);
        Ok(all.remove(at.ok_or(STALE)?).1)
    }
}

struct Run {
    stop: Arc<AtomicBool>,
    step: Arc<Mutex<Option<Step>>>,
    end: mpsc::Receiver<Outcome>,
    thread: Option<thread::JoinHandle<()>>,
    asked: Instant,
}
impl Run {
    fn start(work: Work) -> Result<Self, String> {
        let (tell, end) = mpsc::channel();
        let (stop, step) = (Arc::<AtomicBool>::default(), Arc::<Mutex<_>>::default());
        let (heed, told) = (stop.clone(), step.clone());
        let run = move || {
            let mut report = |step| *open(&told) = Some(step);
            let _ = tell.send(work(&mut report, &heed));
        };
        let thread = thread::Builder::new().name("errand".into());
        Ok(Self {
            thread: Some(thread.spawn(run).map_err(|e| e.to_string())?),
            stop,
            step,
            end,
            asked: Instant::now(),
        })
    }
    fn over(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }
}
/// Without the window nobody can answer a hook or see a conflict. What was begun is stopped,
/// and files that are being written are finished first.
impl Drop for Run {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
pub struct Errands {
    runs: HashMap<String, Run>,
    shared: Shared,
}
impl Errands {
    pub fn with(tools: Tools) -> Self {
        let bin = Bin {
            place: tools.store.clone(),
            ..Bin::default()
        };
        Self {
            shared: Shared {
                tools,
                bin: Arc::new(Mutex::new(bin)),
                ..Shared::default()
            },
            ..Self::default()
        }
    }
    /// One of them is not over.
    pub fn running(&self) -> bool {
        self.runs.values().any(|run| !run.over())
    }
    /// The window may not write any more.
    pub fn revoke(&mut self) {
        self.runs.clear();
        open(&self.shared.plans).clear()
    }
    /// It puts other files in the place of those that somebody may be working on.
    pub fn moves(&self, v: &Value) -> bool {
        if v["action"].text() != "begin" {
            return false;
        }
        match v["what"].text() {
            "pull" | "take" | "land" | "throw" | "restore" | "aside" | "return" | "finish"
            | "quit" => true,
            "go" => {
                let all = open(&self.shared.plans);
                let plan = all.iter().find(|(code, _)| code == v["code"].text());
                plan.is_some_and(|(_, plan)| !matches!(plan, Plan::Push(_)))
            }
            _ => false,
        }
    }
    /// `busy`: an assistant works in the folder.
    pub fn answer(
        &mut self,
        v: &Value,
        dir: &Path,
        write: bool,
        busy: bool,
    ) -> Result<String, String> {
        if !write && !looks(v) {
            return Err(READ_ONLY.into());
        }
        let key = v["run"].text();
        match v["action"].text() {
            "begin" if busy => Err(AT_WORK.into()),
            "begin" => self.begin(work::work(v, dir, &self.shared)?),
            "follow" => self.follow(key),
            "stop" => {
                let run = self.runs.get(key).ok_or(BAD)?;
                run.stop.store(true, Ordering::Relaxed);
                Ok("{}".into())
            }
            _ => Err(BAD.into()),
        }
    }
    fn begin(&mut self, work: Work) -> Result<String, String> {
        self.runs
            .retain(|_, run| !run.over() || run.asked.elapsed() < KEPT);
        if self.runs.len() >= MOST {
            return Err(
                "Bu bağlantıda çok fazla Git işlemi sürüyor. Biri bitince tekrar dene.".into(),
            );
        }
        let key = random_code()?;
        self.runs.insert(key.clone(), Run::start(work)?);
        Ok(format!(r#"{{"run":{}}}"#, quote(&key)))
    }
    /// How far it has come, or its end. The end is told once.
    fn follow(&mut self, key: &str) -> Result<String, String> {
        let run = self.runs.get_mut(key).ok_or(BAD)?;
        run.asked = Instant::now();
        let outcome = match run.end.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                let step = open(&run.step).as_ref().map(errand::step);
                return Ok(match step {
                    Some(step) => format!(r#"{{"pending":true,"step":{step}}}"#),
                    None => r#"{"pending":true}"#.into(),
                });
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(LOST.into()),
            Ok(outcome) => outcome,
        };
        self.runs.remove(key);
        Ok(match outcome {
            Ok(done) => format!(r#"{{"done":{done}}}"#),
            Err(why) => format!(r#"{{"failed":{}}}"#, errand::failure(&why)),
        })
    }
}

#[cfg(test)]
mod tests;
