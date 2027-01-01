//! The work for old chats beside everything else: the folder is looked through and cleared
//! up in threads of their own, so that neither a window nor a connection waits for them.
use super::{
    Places, Policy, State,
    place::{self, Look},
    state::Busy,
    sweep::sweep,
};
use crate::time;
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// It is cleared up once a day, and a window that opens an hour earlier does it as well.
const DAILY: i64 = 20 * 3600;
/// Claude Code keeps chats only for so few days that a day is too long to wait.
const SHORT: u32 = 2;
const OFTEN: i64 = 3600;
/// So long a look at the folder is good.
const GOOD: Duration = Duration::from_secs(30);

/// What a look at the folder has found.
pub type Seen = Arc<Look>;
#[derive(Default)]
struct Work {
    /// When it was looked at.
    look: Option<(Instant, Seen)>,
    looking: bool,
    /// A look that began before something was changed is not kept.
    age: u64,
    busy: Option<Busy>,
    again: Option<HashSet<String>>,
    failure: String,
}
/// By folder, for each account of Claude Code has one of its own.
type All = BTreeMap<PathBuf, Work>;
static WORK: Mutex<All> = Mutex::new(All::new());
static CHANGED: Condvar = Condvar::new();
fn work() -> MutexGuard<'static, All> {
    WORK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is in the folder. None if counting takes longer than this. It goes on, and a later
/// question gets the answer.
pub fn look(places: &Places, wait: Duration) -> Option<Seen> {
    let (until, projects) = (Instant::now() + wait, places.projects());
    let mut all = work();
    loop {
        let now = all.entry(projects.clone()).or_default();
        let known = now.look.as_ref().filter(|(at, _)| at.elapsed() < GOOD);
        if let Some((_, look)) = known {
            return Some(look.clone());
        }
        if !now.looking {
            now.looking = true;
            let (projects, age) = (projects.clone(), now.age);
            thread::spawn(move || {
                let look = place::look(&projects);
                let mut all = work();
                let now = all.entry(projects).or_default();
                now.looking = false;
                if now.age == age {
                    now.look = Some((Instant::now(), Arc::new(look)))
                }
                CHANGED.notify_all()
            });
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let woken = CHANGED.wait_timeout(all, left);
        all = woken.unwrap_or_else(PoisonError::into_inner).0
    }
}
/// The next question looks into the folder again.
pub(super) fn forget(places: &Places) {
    let mut all = work();
    let now = all.entry(places.projects()).or_default();
    now.look = None;
    now.age += 1
}
/// How things stand here.
pub fn state(places: &Places, wait: Duration) -> State {
    let look = look(places, wait);
    let error = look.as_ref().and_then(|l| l.complete().err());
    let state = State::new(places, look.as_deref().filter(|_| error.is_none()));
    let mut all = work();
    let now = all.entry(places.projects()).or_default();
    State {
        busy: now.busy,
        failure: error.unwrap_or(&now.failure).to_owned(),
        ..state
    }
}
/// How far it is, while it is being cleared up.
pub fn step(places: &Places) -> Option<Busy> {
    work().get(&places.projects())?.busy
}
/// Whether there is something to do that was not done today.
pub fn due(places: &Places) -> bool {
    let policy = Policy::read(places);
    let wanted = policy.limit > 0 || policy.archive || policy.wish.is_some();
    let past = time::now() - policy.swept;
    let ends = places.period().ends();
    let pause = match policy.archive && ends.is_some_and(|days| days <= SHORT) {
        true => OFTEN,
        false => DAILY,
    };
    // A clock that was wrong does not put it off for years.
    wanted && (policy.wish.is_some() || !(0..pause).contains(&past))
}
/// Clears up in the background, if there is reason to. `keep` are the chats that are open
/// or pinned in the window that asks.
pub fn begin(places: &Places, keep: HashSet<String>) {
    let policy = Policy::read(places);
    if policy.limit == 0 && !policy.archive && policy.wish.is_none() {
        return;
    }
    let mut all = work();
    let now = all.entry(places.projects()).or_default();
    if now.busy.is_some() {
        // Something was changed while it runs. Then it goes through once more.
        now.again = Some(keep);
        return;
    }
    now.busy = Some(Busy::default());
    drop(all);
    let places = places.clone();
    thread::spawn(move || {
        let mut keep = keep;
        loop {
            let mut told = |done, all| {
                let busy = Some(Busy { done, all });
                work().entry(places.projects()).or_default().busy = busy
            };
            let done = sweep(&places, &keep, &mut told);
            forget(&places);
            let mut all = work();
            let now = all.entry(places.projects()).or_default();
            now.failure = done.err().unwrap_or_default();
            match now.again.take() {
                Some(new) => keep = new,
                None => return now.busy = None,
            }
        }
    });
}
