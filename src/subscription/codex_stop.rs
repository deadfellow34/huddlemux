//! A Codex turn that the user stopped. Codex needs a moment to end it, and the user
//! does not wait: a thread of its own reads on until the turn is over. Then the
//! connection is as good as before. If that fails, the process ends instead.
use super::{Backend, codex_ask};
use crate::{
    agents::Roster,
    chores::End,
    json::{self, Value, quote},
    model::Provider,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// How long Codex may take to end its turns, and after that their commands.
const TURNS: Duration = Duration::from_secs(10);
const COMMANDS: Duration = Duration::from_secs(5);
/// Codex can begin a turn by itself right after another one, when it works on a goal.
const CALM: Duration = Duration::from_millis(250);
/// Threads and commands that are followed. Beyond this nobody knows what still runs.
const MAX: usize = 256;
/// Stopped turns that are remembered, because they can still say something.
const LATE: usize = 32;

struct Command {
    thread: String,
    turn: String,
    process: String,
}
/// What runs on a connection: the turn of the user, and those of its sub-agents.
#[derive(Default)]
pub(super) struct Turns {
    /// The turn of the user, empty until Codex has named it. None between two turns.
    own: Option<String>,
    /// The running turn of each thread, empty when there is none.
    threads: HashMap<String, String>,
    commands: HashMap<String, Command>,
    stopped: VecDeque<String>,
    /// Turns that were told to stop while they ran.
    told: HashSet<String>,
    /// When a turn last began or ended.
    changed: Option<Instant>,
    lost: bool,
}
impl Turns {
    pub(super) fn sent(&mut self) {
        self.own = Some(String::new())
    }
    pub(super) fn named(&mut self, turn: &str) {
        self.own = Some(turn.into())
    }
    /// It was stopped before Codex said which one it is. Nobody can end it then.
    pub(super) fn unnamed(&mut self) {
        self.lost = true
    }
    /// A turn that the user stopped has nothing more to say.
    pub(super) fn late(&self, turn: &str) -> bool {
        self.stopped.iter().any(|t| t == turn)
    }
    /// The turn that runs in this thread and was not stopped. Empty when there is none.
    pub(super) fn runs_in(&self, thread: &str) -> &str {
        let turn = self.threads.get(thread).filter(|turn| !self.late(turn));
        turn.map_or("", String::as_str)
    }
    fn runs(&mut self, thread: &str, turn: &str) {
        self.changed = Some(Instant::now());
        if self.threads.len() < MAX || self.threads.contains_key(thread) {
            self.threads.insert(thread.into(), turn.into());
        } else {
            self.lost = true
        }
    }
    pub(super) fn see(&mut self, v: &Value<'_>) {
        let p = &v["params"];
        let (thread, turn) = (p["threadId"].text(), p["turn"]["id"].text());
        match v["method"].text() {
            "turn/started" => self.runs(thread, turn),
            "turn/completed" => {
                if self.own.as_deref() == Some(turn) {
                    self.own = None
                }
                if self.threads.get(thread).is_none_or(|now| now == turn) {
                    self.runs(thread, "")
                }
                // What goes on after a turn has ended by itself is meant to.
                if !self.late(turn) {
                    self.commands.retain(|_, c| c.turn != turn)
                }
            }
            "item/started" if p["item"]["type"].text() == "commandExecution" => {
                let (id, process) = (p["item"]["id"].text(), p["item"]["processId"].text());
                if self.commands.len() >= MAX {
                    self.lost = true;
                    return;
                }
                let command = Command {
                    thread: thread.into(),
                    turn: p["turnId"].text().into(),
                    process: process.into(),
                };
                self.commands.insert(id.into(), command);
            }
            "item/completed" => {
                self.commands.remove(p["item"]["id"].text());
            }
            _ => (),
        }
    }
    /// How the running turn of a sub-agent is ended.
    pub(super) fn end(&self, thread: &str) -> Option<End> {
        let turn = self.threads.get(thread).filter(|turn| !turn.is_empty())?;
        Some(End::Line(format!(
            r#"{{"method":"turn/interrupt","id":"huddlemux-end","params":{{"threadId":{},"turnId":{}}}}}"#,
            quote(thread),
            quote(turn)
        )))
    }
    fn quiet(&self) -> bool {
        self.own.is_none() && self.threads.values().all(String::is_empty)
    }
    fn calm(&self) -> bool {
        self.quiet() && self.changed.is_none_or(|at| at.elapsed() >= CALM)
    }
    fn stop(&mut self, turn: &str) {
        if !self.late(turn) {
            if self.stopped.len() == LATE {
                self.stopped.pop_front();
            }
            self.stopped.push_back(turn.into())
        }
    }
    /// The turns that run and were not told to stop yet, by thread.
    fn untold(&mut self) -> Vec<(String, String)> {
        let running = self.threads.iter().filter(|(_, turn)| !turn.is_empty());
        let new = running.filter(|(_, turn)| !self.told.contains(*turn));
        let new: Vec<_> = new.map(|(a, b)| (a.clone(), b.clone())).collect();
        for (_, turn) in &new {
            self.stop(turn);
            self.told.insert(turn.clone());
        }
        new
    }
    /// The requests that end what the stopped turns left running.
    fn sweep(&self) -> Vec<String> {
        let left = self.commands.values().filter(|c| self.late(&c.turn));
        let end = |c: &Command| {
            let thread = quote(&c.thread);
            if c.process.is_empty() {
                // It cannot be told apart from the others.
                return format!(
                    r#""method":"thread/backgroundTerminals/clean","params":{{"threadId":{thread}}}"#
                );
            }
            format!(
                r#""method":"thread/backgroundTerminals/terminate","params":{{"threadId":{thread},"processId":{}}}"#,
                quote(&c.process)
            )
        };
        left.map(end).collect()
    }
}

/// Requests whose reply is not awaited yet, and whether one was refused.
#[derive(Default)]
struct Replies {
    open: HashSet<String>,
    refused: bool,
}
impl Backend {
    fn interrupt(&mut self) -> Result<(), String> {
        for (thread, turn) in self.turns.untold() {
            self.pipe.send(&format!(
                r#"{{"method":"turn/interrupt","id":"huddlemux-stop","params":{{"threadId":{},"turnId":{}}}}}"#,
                quote(&thread),
                quote(&turn)
            ))?
        }
        Ok(())
    }
    /// Asks Codex to end the turn. One that is named but has not begun is asked
    /// again when it does.
    pub(super) fn codex_stop(&mut self) {
        let named = self.turns.own.clone().filter(|turn| !turn.is_empty());
        if let (Some(turn), Some(thread)) = (named, self.id.clone()) {
            self.turns.stop(&turn);
            if self.turns.threads.get(&thread) != Some(&turn) {
                let _ = self.pipe.send(&format!(
                    r#"{{"method":"turn/interrupt","id":"huddlemux-stop","params":{{"threadId":{},"turnId":{}}}}}"#,
                    quote(&thread),
                    quote(&turn)
                ));
            }
        }
        let _ = self.interrupt();
    }
    /// Reads on until `done`. False when the time is up or the process has ended.
    fn until(
        &mut self,
        leave: &AtomicBool,
        limit: Duration,
        replies: &mut Replies,
        done: impl Fn(&Turns, &Replies) -> bool,
    ) -> bool {
        let start = Instant::now();
        while !done(&self.turns, replies) {
            if leave.load(Ordering::Acquire) || start.elapsed() >= limit {
                return false;
            }
            let line = match self.pipe.tick() {
                Ok(Some(line)) => line,
                Ok(None) => continue,
                Err(_) => return false,
            };
            let Some(v) = json::parse(&line) else {
                continue;
            };
            let fine = if v["method"].exists() && v["id"].exists() {
                codex_ask::control(&mut self.pipe, &v, None, None).is_ok()
            } else {
                self.heard(&v, replies);
                self.interrupt().is_ok()
            };
            if !fine {
                return false;
            }
        }
        true
    }
    fn heard(&mut self, v: &Value<'_>, replies: &mut Replies) {
        self.turns.see(v);
        let refused = v["error"].exists();
        if v["id"].number::<u32>() == Some(self.turn) {
            // Only now is it known which turn the user stopped, if it began at all.
            let turn = v["result"]["turn"]["id"].text();
            let ended = self.turns.late(turn) && !self.turns.threads.values().any(|t| t == turn);
            if refused || turn.is_empty() || ended {
                self.turns.own = None
            } else if self.turns.own.is_some() {
                self.turns.named(turn);
                self.turns.stop(turn)
            }
        } else if replies.open.remove(v["id"].text()) {
            replies.refused |= refused
        }
    }
    fn wind(&mut self, leave: &AtomicBool, turns: Duration, commands: Duration) -> bool {
        let mut replies = Replies::default();
        if !self.until(leave, turns, &mut replies, |turns, _| turns.quiet()) {
            return false;
        }
        for (n, request) in self.turns.sweep().into_iter().enumerate() {
            let id = format!("huddlemux-end-{n}");
            if self
                .pipe
                .send(&format!(r#"{{"id":"{id}",{request}}}"#))
                .is_err()
            {
                return false;
            }
            replies.open.insert(id);
        }
        let over = |turns: &Turns, replies: &Replies| turns.calm() && replies.open.is_empty();
        let over = self.until(leave, commands, &mut replies, over);
        self.turns.commands.clear();
        self.turns.told.clear();
        over && !replies.refused
    }
}

/// The end of a stopped turn, on its way.
pub(crate) struct Winding {
    leave: Arc<AtomicBool>,
    thread: Option<JoinHandle<Option<Backend>>>,
}
impl Winding {
    /// None when it could not be told what still runs. Then the process has ended.
    pub(crate) fn start(mut conn: Backend, agents: &Roster) -> Option<Self> {
        let known = |id: &str| conn.turns.threads.contains_key(id);
        if conn.provider != Provider::Codex || conn.turns.lost || agents.stray(known) {
            return None;
        }
        let leave = Arc::new(AtomicBool::new(false));
        let left = leave.clone();
        let run = move || conn.wind(&left, TURNS, COMMANDS).then_some(conn);
        let thread = thread::Builder::new().spawn(run).ok()?;
        Some(Self {
            leave,
            thread: Some(thread),
        })
    }
    pub(crate) fn over(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
    /// The connection, if it is as good as before.
    pub(crate) fn finish(mut self) -> Option<Backend> {
        self.thread.take()?.join().ok().flatten()
    }
}
impl Drop for Winding {
    /// Whoever drops this also gives the session away, so the process ends first.
    fn drop(&mut self) {
        self.leave.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            drop(thread.join())
        }
    }
}

#[cfg(all(test, unix))]
pub(super) mod tests {
    use super::*;
    use crate::subscription::Pipe;
    use std::process::{Command, Stdio};

    const AGES: Duration = Duration::from_secs(60);

    /// The same for an engine whose owner looks at it between two messages.
    pub(crate) fn scripted(provider: Provider, script: &str) -> Backend {
        let mut conn = conn(script);
        (conn.provider, conn.heeded) = (provider, true);
        conn
    }
    /// A turn "t1" on the thread "d", and a program that says what the script says.
    pub(in crate::subscription) fn conn(script: &str) -> Backend {
        let mut sh = Command::new("sh");
        sh.args(["-c", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut turns = Turns::default();
        turns.sent();
        turns.named("t1");
        Backend {
            account: Default::default(),
            reported_diff: String::new(),
            pipe: Pipe::from_child(sh.spawn().unwrap()).unwrap(),
            id: Some("d".into()),
            provider: Provider::Codex,
            cwd: "/".into(),
            turn: 4,
            unnamed: false,
            requested_window: None,
            subagent_limit: None,
            no_agents: false,
            effort: None,
            model: None,
            plan: Default::default(),
            modes: Default::default(),
            rights: Default::default(),
            mail: Default::default(),
            crew: Default::default(),
            outside: Default::default(),
            background: false,
            chores: Default::default(),
            heeded: false,
            own: Default::default(),
            helpers: Default::default(),
            ruled: Vec::new(),
            next: None,
            goal: Default::default(),
            stead: Default::default(),
            quiet: Instant::now(),
            gone: false,
            lock: None,
            deny: Vec::new(),
            commands: Default::default(),
            turns,
        }
    }
    fn line(method: &str, turn: &str) -> String {
        format!(
            r#"echo '{{"method":"turn/{method}","params":{{"threadId":"d","turn":{{"id":"{turn}"}}}}}}'"#
        )
    }
    fn wind(conn: &mut Backend, limit: Duration) -> bool {
        conn.wind(&AtomicBool::new(false), limit, limit)
    }

    #[test]
    fn nobody_waits_longer_than_the_limit_or_after_the_window_is_closed() {
        let mut quiet = conn("exec sleep 100");
        let start = Instant::now();
        assert!(!wind(&mut quiet, Duration::from_millis(60)));
        assert!(!quiet.wind(&AtomicBool::new(true), AGES, AGES));
        // A program that ends by itself is not waited for either.
        assert!(!wind(&mut conn("exit"), AGES));
        assert!(start.elapsed() < AGES);
    }

    #[test]
    fn a_turn_that_codex_begins_by_itself_is_stopped_as_well() {
        let more = [
            line("completed", "t1"),
            "sleep 0.05".into(),
            line("started", "t2"),
            // Nothing goes on before the second turn is told to stop.
            "read a".into(),
            line("completed", "t2"),
            "read a".into(),
        ];
        let mut conn = conn(&more.join("; "));
        assert!(wind(&mut conn, AGES));
        assert!(conn.turns.late("t2") && conn.turns.quiet());
    }

    #[test]
    fn a_turn_that_codex_never_began_is_over() {
        let refused = r#"echo '{"id":4,"error":{"code":-32600,"message":"no"}}'; read a"#;
        let mut conn = conn(refused);
        conn.turns.sent();
        assert!(wind(&mut conn, AGES));
    }

    #[test]
    fn what_a_turn_leaves_running_by_itself_is_not_part_of_the_next_stop() {
        let mut turns = Turns::default();
        let mut see = |line: &str| turns.see(&json::parse(line.as_bytes()).unwrap());
        for turn in ["t1", "t2"] {
            see(&format!(
                r#"{{"method":"item/started","params":{{"threadId":"d","turnId":"{turn}","item":{{"type":"commandExecution","id":"{turn}c","processId":"{turn}p"}}}}}}"#
            ));
            if turn == "t1" {
                see(r#"{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"t1"}}}"#)
            }
        }
        turns.stop("t1");
        turns.stop("t2");
        let sweep = turns.sweep();
        assert!(sweep.len() == 1 && sweep[0].contains(r#""processId":"t2p""#));
    }

    #[test]
    fn more_than_can_be_followed_is_not_waited_for() {
        let mut turns = Turns::default();
        for n in 0..=MAX {
            turns.runs(&n.to_string(), "t");
            assert_eq!(turns.lost, n == MAX);
        }
        for n in 0..LATE * 2 {
            turns.stop(&n.to_string())
        }
        assert_eq!(turns.stopped.len(), LATE);
        assert!(!turns.late("0") && turns.late(&(LATE * 2 - 1).to_string()));
    }
    #[test]
    fn only_the_sub_agent_that_was_chosen_is_ended() {
        let mut conn = conn(
            "read a; case $a in *'\"c1\"'*'\"u1\"'*) echo '{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"c1\",\"turn\":{\"id\":\"u1\",\"status\":\"interrupted\"}}}';; esac; read b",
        );
        let mut crew = Roster::default();
        for id in ["c1", "c2"] {
            let item = format!(
                r#"{{"threadId":"d","item":{{"type":"subAgentActivity","agentThreadId":"{id}","kind":"started"}}}}"#
            );
            crew.codex("d", &json::parse(item.as_bytes()).unwrap());
        }
        // Without a turn there is nothing to interrupt.
        conn.end("c2", &crew).unwrap();
        conn.turns.runs("c1", "u1");
        conn.end("c1", &crew).unwrap();
        let start = Instant::now();
        while crew.works("c1") && start.elapsed() < AGES {
            conn.idle(&mut crew);
            thread::sleep(Duration::from_millis(5))
        }
        assert!(!crew.works("c1") && crew.works("c2"));
    }
}
