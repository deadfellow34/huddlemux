//! Tells the other windows how the chat of a worker stands, and keeps this computer awake
//! meanwhile. A thread of its own looks at the shared state: the worker itself waits for the
//! assistant most of the time.
use super::*;
use crate::{
    awake::Awake,
    stands::{BEAT, Board, Mood, Stand},
    time,
};
use std::sync::atomic::{AtomicBool, Ordering};

const PACE: Duration = Duration::from_millis(500);

struct Look {
    state: Shared,
    bin: &'static str,
    /// How the chat is called as long as the assistant has not said it.
    id: Option<String>,
    awake: bool,
}
pub(super) struct Watch {
    now: Arc<Mutex<Look>>,
    over: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Watch {
    pub fn start(job: &Job) -> Self {
        Self::on(job, Board::open())
    }
    fn on(job: &Job, board: Option<Board>) -> Self {
        let now = Arc::new(Mutex::new(Look::of(job)));
        let over = Arc::new(AtomicBool::new(false));
        let (seen, ends) = (now.clone(), over.clone());
        let look = move || watch(&seen, &ends, board.as_ref());
        let name = thread::Builder::new().name("huddlemux-stand".into());
        Self {
            now,
            over,
            // Without it the answer goes on, only the other windows know less.
            thread: name.spawn(look).ok(),
        }
    }
    /// The next message for the same assistant.
    pub fn turn(&self, job: &Job) {
        if let Ok(mut now) = self.now.lock() {
            *now = Look::of(job)
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}
impl Look {
    fn of(job: &Job) -> Self {
        Self {
            state: job.state.clone(),
            bin: job.chat.connection.provider().bin(),
            id: job.chat.id.clone(),
            awake: job.way.able.awake,
        }
    }
    /// How it stands, and whether the computer has to stay awake for it.
    fn stand(&self) -> (Stand, bool) {
        let Ok(s) = self.state.lock() else {
            return Default::default();
        };
        let now = time::now();
        let named = Stand {
            bin: self.bin.into(),
            session: s.session.clone().or(self.id.clone()).unwrap_or_default(),
            since: now,
            ..Stand::default()
        };
        if s.gone {
            return (named, false);
        }
        let live = s.agents.iter().filter(|a| a.bound());
        let longest = live.clone().map(|a| a.millis()).max();
        let agents = live.count();
        let mood = mood(&s, agents);
        let since = match mood == Mood::Runs && !s.active {
            true => now - longest.unwrap_or(0) as i64 / 1000,
            false => now,
        };
        let tasks = s.left.iter().filter(|c| !c.workflow);
        // What is only planned for later does not run yet.
        let runs = |c: &&crate::chores::Chore| !c.planned && s.pages.of(&c.id).is_none();
        let jobs = tasks.clone().filter(runs);
        // What a command has started goes on like a command, and holds no answer back.
        let apart = s.agents.iter().filter(|a| a.outside && a.status.live());
        let apart = apart.count();
        let (tasks, jobs) = (tasks.count() + apart, jobs.count() + apart);
        // A plan that only waits for the user is still there after a sleep.
        let busy = s.active || agents > 0 || s.unfinished || tasks > 0;
        let stand = Stand {
            mood,
            agents,
            tasks,
            jobs,
            since,
            ..named
        };
        (stand, busy && self.awake)
    }
}
/// What is left of it when its assistant has ended: a failure, and what the user was asked.
fn left(stand: Stand) -> Stand {
    let asks = stand.mood.waits();
    let mood = match stand.mood {
        mood if asks || mood == Mood::Failed => mood,
        _ => Mood::Idle,
    };
    Stand {
        since: if mood == stand.mood {
            stand.since
        } else {
            time::now()
        },
        mood,
        agents: 0,
        tasks: 0,
        jobs: 0,
        rests: asks,
        ..stand
    }
}
fn mood(s: &State, agents: usize) -> Mood {
    if let Some(p) = s.permits.iter().find(|p| p.open()) {
        return match &p.ask {
            ask if ask.permission() => Mood::Permission,
            ask if ask.plan => Mood::Plan,
            _ => Mood::Question,
        };
    }
    let failed = |f: &Failure| f.kind != Kind::Cancelled;
    if s.active || agents > 0 || s.unfinished {
        Mood::Runs
    } else if s.failure.as_ref().is_some_and(failed) && !s.cancelled {
        Mood::Failed
    } else if !s.proposal.is_empty() {
        Mood::Plan
    } else if !s.standing.is_empty() {
        Mood::Question
    } else {
        Mood::Idle
    }
}
fn watch(look: &Mutex<Look>, over: &AtomicBool, board: Option<&Board>) {
    let mut awake = Awake::default();
    let mut told = Stand::default();
    let mut said = Instant::now();
    loop {
        let ends = over.load(Ordering::Acquire);
        let Ok((mut stand, busy)) = look.lock().map(|look| look.stand()) else {
            return;
        };
        if ends {
            stand = left(stand)
        }
        awake.hold(busy && !ends);
        if stand.mood == told.mood && stand.session == told.session {
            stand.since = told.since
        }
        if let Some(board) = board {
            // A file that cannot be written now is tried again at the next look.
            if stand != told {
                // Another program that has the chat by now knows better that it goes on.
                let late = stand.over() && stand.mood != Mood::Failed && !board.last(&told);
                if late || board.tell(&stand).is_ok() {
                    (told, said) = (stand, Instant::now())
                }
            } else if said.elapsed().as_secs() >= BEAT as u64 {
                let _ = board.beat(&told);
                said = Instant::now()
            }
        }
        if ends {
            return;
        }
        thread::park_timeout(PACE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agents::Agent, stream::Question};

    fn job(state: &Shared) -> Job {
        let mut chat = Chat::new(Provider::Claude, None).unwrap();
        chat.id = Some("oturum".into());
        Job {
            way: Way::default(),
            action: Action::Listen,
            dir: chat.cwd.clone(),
            chat,
            state: state.clone(),
            project: String::new(),
        }
    }
    fn agent(number: u64, status: &str) -> Agent {
        let text = format!(
            r#"{{"number":{number},"role":"","title":"a","model":"","status":"{status}","tokens":1,"tools":1,"ms":60000,"history":[]}}"#
        );
        Agent::decode(&crate::json::parse(text.as_bytes()).unwrap()).unwrap()
    }
    fn permit(ask: Ask) -> Permit {
        Permit {
            key: 1,
            token: "t".into(),
            ask,
            until: Instant::now() + PATIENCE,
            answer: None,
        }
    }

    #[test]
    fn a_chat_runs_until_its_last_sub_agent_has_ended() {
        let state = Shared::default();
        let job = job(&state);
        let look = || {
            let (stand, _) = Look::of(&job).stand();
            (stand.mood, stand.agents)
        };
        assert_eq!(look(), (Mood::Idle, 0));
        state.lock().unwrap().active = true;
        assert_eq!(look(), (Mood::Runs, 0));
        {
            let mut s = state.lock().unwrap();
            s.active = false;
            s.agents = vec![agent(1, "Çalışıyor"), agent(2, "Tamamlandı")]
        }
        assert_eq!(look(), (Mood::Runs, 1));
        let since = Look::of(&job).stand().0.since;
        assert!((time::now() - since - 60).abs() <= 1, "since it began");
        // What a command has started is no reason to keep the answer back.
        state.lock().unwrap().agents[0].outside = true;
        assert_eq!(look(), (Mood::Idle, 0));
        assert_eq!(Look::of(&job).stand().0.jobs, 1);
        state.lock().unwrap().agents.clear();
        assert_eq!(look(), (Mood::Idle, 0));
    }
    #[test]
    fn what_it_waits_for_comes_first_and_a_stop_is_no_failure() {
        let state = Shared::default();
        let job = job(&state);
        let mood = |change: &dyn Fn(&mut State)| {
            change(&mut state.lock().unwrap());
            Look::of(&job).stand().0.mood
        };
        let ask = Ask::new("Komut", r#"{"command":"ls"}"#);
        assert_eq!(
            mood(&|s| {
                s.active = true;
                s.permits = vec![permit(ask.clone())]
            }),
            Mood::Permission
        );
        let question = Ask::with_questions("Soru", vec![Question::new("a", "", "Hangisi?")]);
        assert_eq!(
            mood(&|s| s.permits = vec![permit(question.clone())]),
            Mood::Question
        );
        let fails = |kind| {
            move |s: &mut State| {
                s.active = false;
                s.permits.clear();
                s.failure = Some(Failure::of(kind))
            }
        };
        assert_eq!(mood(&fails(Kind::Quota)), Mood::Failed);
        assert_eq!(mood(&fails(Kind::Cancelled)), Mood::Idle);
    }
    #[test]
    fn who_lets_go_of_a_chat_says_so_and_a_failure_stays() {
        let dir = std::env::temp_dir().join(format!("ortak-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let board = Board::at(&dir).unwrap();
        let state = Shared::default();
        state.lock().unwrap().active = true;
        let until = |mood: Option<Mood>| {
            let start = Instant::now();
            while board.all().first().map(|s| s.mood) != mood {
                assert!(start.elapsed() < Duration::from_secs(20), "{mood:?}");
                thread::sleep(Duration::from_millis(10))
            }
        };
        let watch = Watch::on(&job(&state), Some(board.clone()));
        until(Some(Mood::Runs));
        drop(watch);
        assert_eq!(board.all()[0].mood, Mood::Idle);
        let watch = Watch::on(&job(&state), Some(board.clone()));
        {
            let mut s = state.lock().unwrap();
            s.active = false;
            s.failure = Some(Failure::of(Kind::Quota))
        }
        until(Some(Mood::Failed));
        drop(watch);
        assert_eq!(board.all()[0].mood, Mood::Failed);
        // A plan waits longer than its assistant, until somebody goes on with the chat.
        let watch = Watch::on(&job(&state), Some(board.clone()));
        {
            let mut s = state.lock().unwrap();
            s.failure = None;
            s.proposal = "Plan".into()
        }
        until(Some(Mood::Plan));
        drop(watch);
        assert!(board.all()[0].mood == Mood::Plan && board.all()[0].rests);
        let watch = Watch::on(&job(&state), Some(board.clone()));
        while board.all()[0].rests {
            thread::sleep(Duration::from_millis(10))
        }
        let other = Stand {
            mood: Mood::Runs,
            rests: false,
            ..board.all()[0].clone()
        };
        board.tell(&other).unwrap();
        state.lock().unwrap().gone = true;
        drop(watch);
        assert_eq!(board.all(), [other]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
