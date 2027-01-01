//! The list of the sub-agents, and the answers to the calls of the assistant. One thread
//! answers, one more runs each sub-agent, and the thread of the chat only looks in.
use super::{By, Choice, NEWS, Wish, at_first, place, tools};
use crate::{
    agents::{self, Hired, Roster, Status},
    chat::{self, Chat},
    json::{self, Value},
    mode::Mode,
    model::{Provider, Tokens},
    stream::{Answer, Ask},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// So many work at once when the user has set no limit. The others wait for a place.
const AT_ONCE: usize = 6;
/// Sub-agents of one connection.
const MOST: usize = 64;
/// Bytes of a task, and of what one of them reports.
const TASK: usize = 64 * 1024;
const REPORT: usize = 32 * 1024;
/// All reports of one answer. Claude Code cuts longer ones off.
const REPORTS: usize = 80 * 1024;
/// Messages that wait for one sub-agent.
const INBOX: usize = 16;
/// The assistant hears after this at the latest that they still work.
const PATIENCE: Duration = Duration::from_secs(10 * 60);
const LOOK: Duration = Duration::from_millis(200);
/// So long the end of the chat waits for their programs to go.
const LEAVE: Duration = Duration::from_millis(1500);
/// What earlier turns said and the assistant has not read. The rest of that is left out.
const EARLIER: usize = 64 * 1024;

pub(crate) enum Word {
    Line(Vec<u8>),
    Native(super::native::Event),
    /// Something about a sub-agent has changed.
    Moved,
}
/// Runs a sub-agent until it is done. Another one in the tests.
pub(super) type Run = fn(Arc<Desk>, u32);

pub(super) struct Member {
    number: u32,
    title: String,
    task: String,
    /// Its thread has the id of this chat once it has begun.
    pub(super) chat: Chat,
    pub(super) status: Status,
    /// It is asked for a permission right now.
    asks: bool,
    pub(super) said: String,
    /// The reports of earlier turns that the assistant has not read yet.
    earlier: String,
    pub(super) seen: Seen,
    inbox: VecDeque<String>,
    stop: bool,
    /// The assistant knows how it ended.
    heard: bool,
    since: Instant,
    /// Moves with every change, and how much of that the list of the chat has.
    version: u64,
    told: u64,
}
/// What the list shows of its work.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Seen {
    pub model: String,
    pub effort: String,
    pub phase: String,
    pub tools: u64,
    pub tokens: Tokens,
}
/// A call that waits for sub-agents.
struct Call {
    request: String,
    id: String,
    agents: Vec<u32>,
    any: bool,
    until: Instant,
}
struct Asked {
    key: u64,
    number: u32,
    ask: Ask,
    answer: Option<Answer>,
}
pub(super) struct State {
    lead: Chat,
    /// Native tasks, kept in order with the requests that launch Codex.
    native: super::native::Seats,
    /// How freely they may work now.
    mode: Mode,
    members: Vec<Member>,
    calls: Vec<Call>,
    asked: Vec<Asked>,
    serial: u64,
    over: bool,
}
pub(crate) struct Desk {
    /// Tells its sub-agents from those of an earlier connection of the chat.
    serial: u64,
    state: Mutex<State>,
    moved: Condvar,
    tx: mpsc::Sender<Word>,
    run: Run,
}

pub(super) fn attend(
    desk: Arc<Desk>,
    lines: mpsc::Receiver<Word>,
    say: impl Fn(&str) + Send + 'static,
) -> std::io::Result<()> {
    let run = move || {
        loop {
            match lines.recv_timeout(LOOK) {
                Ok(Word::Line(line)) => {
                    if let Some(answer) = json::parse(&line).and_then(|v| desk.hear(&v)) {
                        say(&answer)
                    }
                }
                Ok(Word::Native(event)) => desk.lock().native.observe(event),
                Ok(Word::Moved) | Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            desk.settle().iter().for_each(|answer| say(answer));
            desk.launch();
            if desk.lock().over {
                return;
            }
        }
    };
    thread::Builder::new().spawn(run).map(drop)
}
/// The line that answers a request of Claude Code for a tool server.
fn envelope(request: &str, message: &str) -> String {
    format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":{request},"response":{{"mcp_response":{message}}}}}}}"#
    )
}
fn reply(request: &str, id: &str, result: &str) -> String {
    envelope(
        request,
        &format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#),
    )
}

impl Desk {
    pub(super) fn new(lead: &Chat, tx: mpsc::Sender<Word>, run: Run) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(1);
        Self {
            serial: SERIAL.fetch_add(1, Ordering::Relaxed),
            state: Mutex::new(State {
                lead: lead.clone(),
                native: Default::default(),
                mode: at_first(lead),
                members: Vec::new(),
                calls: Vec::new(),
                asked: Vec::new(),
                serial: 0,
                over: false,
            }),
            moved: Condvar::new(),
            tx,
            run,
        }
    }
    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn moved(&self) {
        self.moved.notify_all();
        // Without the thread that answers nobody has to know.
        let _ = self.tx.send(Word::Moved);
    }
    /// Changes one of them. None when there is no such.
    pub(super) fn with<T>(&self, number: u32, does: impl FnOnce(&mut Member) -> T) -> Option<T> {
        let mut state = self.lock();
        let member = state.members.iter_mut().find(|m| m.number == number)?;
        member.version += 1;
        let done = does(member);
        drop(state);
        self.moved();
        Some(done)
    }
    /// Looks without a change.
    pub(super) fn is_stopped(&self, number: u32) -> bool {
        let state = self.lock();
        state.over || state.members.iter().any(|m| m.number == number && m.stop)
    }
    /// The next message for it, while it works.
    pub(super) fn next(&self, number: u32) -> Option<String> {
        let mut state = self.lock();
        let member = state.members.iter_mut().find(|m| m.number == number)?;
        member.next()
    }
    pub(super) fn lead(&self, chat: &Chat) {
        self.lock().lead = chat.clone()
    }
    pub(super) fn mixed(&self) -> bool {
        super::mixed(&self.lock().lead)
    }
    pub(super) fn rule(&self, mode: Mode) {
        self.lock().mode = mode
    }
    pub(super) fn narrow(&self, mode: Mode) {
        let mut state = self.lock();
        state.mode = match mode {
            // Nobody knows yet what that allows.
            Mode::Provider => Mode::Ask,
            mode => state.mode.within(mode),
        }
    }
    /// How freely a sub-agent may work from now on.
    pub(super) fn mode(&self) -> Mode {
        self.lock().mode
    }
    /// Its folder can have become a link to another one since it was looked at.
    pub(super) fn stands(&self, chat: &Chat) -> Result<(), String> {
        let project = self.lock().lead.cwd.clone();
        let there = chat.cwd == project
            || place::folder(&project, &chat.cwd.to_string_lossy()).is_ok_and(|d| d == chat.cwd);
        there
            .then_some(())
            .ok_or("Its folder does not belong to the project any more.".into())
    }

    fn hear(&self, v: &Value<'_>) -> Option<String> {
        let message = &v["request"]["message"];
        let request = v["request_id"].encode();
        if v["request"]["subtype"].text() == "hook_callback" {
            return Some(self.before_agent(&request, &v["request"]));
        }
        let choice = self.lock().lead.hands.clone();
        let id = message["id"].encode();
        let result = match message["method"].text() {
            "initialize" => tools::hello(message, &choice),
            "tools/list" => tools::list(&choice),
            "ping" => "{}".into(),
            "tools/call" => return self.call(request, id, &message["params"]),
            "notifications/cancelled" => {
                let gone = message["params"]["requestId"].encode();
                self.lock().calls.retain(|call| call.id != gone);
                return Some(reply(&request, "0", "{}"));
            }
            _ if !message["id"].exists() => return Some(reply(&request, "0", "{}")),
            _ => {
                let error = r#"{"code":-32601,"message":"Method not found"}"#;
                let message = format!(r#"{{"jsonrpc":"2.0","id":{id},"error":{error}}}"#);
                return Some(envelope(&request, &message));
            }
        };
        Some(reply(&request, &id, &result))
    }
    /// Empty means that Claude Code still makes every normal permission check.
    /// Refuse a full queue instead of blocking the pipe that delivers completions.
    fn before_agent(&self, request: &str, hook: &Value<'_>) -> String {
        let input = &hook["input"];
        let mut id = hook["tool_use_id"].text();
        if id.is_empty() {
            id = input["tool_use_id"].text();
        }
        let mut state = self.lock();
        let room = state.room_for_native();
        let own = input["hook_event_name"].text() == "PreToolUse"
            && matches!(input["tool_name"].text(), "Agent" | "Task");
        let response = if !own || state.native.reserve(id, request, room) {
            "{}"
        } else {
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"The shared sub-agent limit is full. Wait for a sub-agent to finish, then try again."}}"#
        };
        format!(
            r#"{{"type":"control_response","response":{{"subtype":"success","request_id":{request},"response":{response}}}}}"#
        )
    }
    /// None: the answer comes when its sub-agents are done.
    fn call(&self, request: String, id: String, params: &Value<'_>) -> Option<String> {
        let input = &params["arguments"];
        let said = match params["name"].text() {
            tools::START => self.start(input),
            tools::TELL => self.tell(input),
            tools::STOP => self.halt(input),
            tools::WAIT => match self.awaited(input) {
                Ok(agents) => {
                    self.lock().calls.push(Call {
                        any: input["any"].yes(),
                        until: Instant::now() + PATIENCE,
                        request,
                        id,
                        agents,
                    });
                    return None;
                }
                Err(why) => Err(why),
            },
            _ => Err("Unknown tool.".into()),
        };
        Some(reply(&request, &id, &tools::result(&said)))
    }
    fn start(&self, input: &Value<'_>) -> Result<String, String> {
        let task = input["task"].text().trim();
        if task.is_empty() || task.len() > TASK {
            return Err(format!("`task` needs 1 to {TASK} bytes."));
        }
        let (lead, mode) = {
            let state = self.lock();
            (state.lead.clone(), state.mode)
        };
        let chat = hire(&lead, mode, input)?;
        let mut state = self.lock();
        if state.members.len() >= MOST {
            return Err(format!(
                "There are {MOST} sub-agents already. Go on with one of them."
            ));
        }
        let number = state.members.len() as u32 + 1;
        let title = title(input["title"].text(), task, number);
        let seen = Seen {
            model: chat.model.clone().unwrap_or_default(),
            effort: chat.effort.clone().unwrap_or_default(),
            ..Seen::default()
        };
        let said = format!(
            "Started sub-agent {number} (Codex) in {}. Call {} to get its report.",
            chat.cwd.display(),
            tools::WAIT
        );
        state.members.push(Member {
            number,
            title,
            task: task.into(),
            chat,
            status: Status::Waiting,
            asks: false,
            said: String::new(),
            earlier: String::new(),
            seen,
            inbox: VecDeque::from([task.to_owned()]),
            stop: false,
            heard: false,
            since: Instant::now(),
            version: 1,
            told: 0,
        });
        Ok(said)
    }
    fn tell(&self, input: &Value<'_>) -> Result<String, String> {
        let text = input["text"].text().trim();
        if text.is_empty() || text.len() > TASK {
            return Err(format!("`text` needs 1 to {TASK} bytes."));
        }
        let number = input["agent"].number().unwrap_or(0);
        self.with(number, |m| {
            if m.stop && m.status.live() {
                return Err("It is being stopped. Write to it when it has ended.".into());
            }
            if m.inbox.len() >= INBOX {
                return Err("It has not read the earlier messages yet.".into());
            }
            m.inbox.push_back(text.to_owned());
            if m.status.live() {
                return Ok(format!("Sub-agent {number} gets it while it works."));
            }
            m.goes_on();
            (m.status, m.heard, m.stop) = (Status::Waiting, false, false);
            m.since = Instant::now();
            Ok(format!(
                "Sub-agent {number} goes on. Call {} to get its report.",
                tools::WAIT
            ))
        })
        .ok_or("There is no such sub-agent.")?
    }
    fn halt(&self, input: &Value<'_>) -> Result<String, String> {
        let number = input["agent"].number().unwrap_or(0);
        // The assistant knows that, so nobody has to tell it later.
        let halt = |m: &mut Member| {
            let live = m.halt();
            m.heard |= live;
            live
        };
        self.with(number, halt)
            .map(|live| match live {
                true => format!("Sub-agent {number} stops."),
                false => format!("Sub-agent {number} had ended already."),
            })
            .ok_or("There is no such sub-agent.".into())
    }
    /// Those that a call waits for.
    fn awaited(&self, input: &Value<'_>) -> Result<Vec<u32>, String> {
        let state = self.lock();
        let asked = input["agents"].items();
        let known = |n: u32| state.members.iter().any(|m| m.number == n);
        if asked.is_empty() {
            let open = state.members.iter().filter(|m| m.status.live() || !m.heard);
            let open: Vec<_> = open.map(|m| m.number).collect();
            return match open.is_empty() {
                true => Err("No sub-agent works, and all have reported.".into()),
                false => Ok(open),
            };
        }
        let asked = asked.iter().map(|n| n.number().filter(|n| known(*n)));
        let asked: Option<Vec<u32>> = asked.collect();
        asked.ok_or("There is no such sub-agent.".into())
    }
    /// The answers to the calls that have waited long enough.
    fn settle(&self) -> Vec<String> {
        let mut state = self.lock();
        let calls = std::mem::take(&mut state.calls);
        let (mut said, now) = (Vec::new(), Instant::now());
        for call in calls {
            let ours = |m: &&Member| call.agents.contains(&m.number);
            let mut open = state.members.iter().filter(ours);
            let done = match call.any {
                true => open.any(|m| !m.status.live()),
                false => open.all(|m| !m.status.live()),
            };
            if !done && now < call.until {
                state.calls.push(call);
                continue;
            }
            let text = state.reports(&call.agents);
            said.push(reply(&call.request, &call.id, &tools::result(&Ok(text))))
        }
        said
    }
    /// Begins those for which there is a place.
    fn launch(self: &Arc<Self>) {
        let mut state = self.lock();
        let room = state.room_for_native().saturating_sub(state.native.count());
        let next = state.members.iter_mut();
        let next = next.filter(|m| m.status == Status::Waiting).take(room);
        let mut begun = Vec::new();
        for m in next {
            (m.status, m.since) = (Status::Running, Instant::now());
            m.version += 1;
            begun.push(m.number)
        }
        drop(state);
        for number in begun {
            let (desk, run) = (self.clone(), self.run);
            if thread::Builder::new()
                .spawn(move || run(desk, number))
                .is_err()
            {
                self.with(number, |m| m.ends(Err("No thread for it.".into())));
            }
        }
    }

    /// Its name in the list, also before it has a thread.
    fn key(&self, number: u32) -> String {
        format!("{}{}-{number}", agents::HIRED, self.serial)
    }
    pub(super) fn report(&self, crew: &mut Roster) -> bool {
        let mut state = self.lock();
        let State { lead, members, .. } = &mut *state;
        let mut changed = false;
        for m in members.iter_mut().filter(|m| m.told != m.version) {
            m.told = m.version;
            crew.hired(&Hired {
                key: self.key(m.number),
                id: m.chat.id.as_deref().unwrap_or_default(),
                by: Provider::Codex,
                place: Some(m.chat.cwd.as_path()).filter(|dir| *dir != lead.cwd),
                title: &m.title,
                task: &m.task,
                model: &m.seen.model,
                effort: &m.seen.effort,
                status: if m.asks { Status::Waiting } else { m.status },
                asks: m.asks,
                phase: &m.seen.phase,
                tokens: m.seen.tokens,
                tools: m.seen.tools,
            });
            changed = true
        }
        changed
    }
    pub(super) fn wish(&self) -> Option<Wish> {
        let state = self.lock();
        let next = state.asked.iter().find(|a| a.answer.is_none())?;
        let member = state.members.iter().find(|m| m.number == next.number);
        let mut ask = next.ask.clone();
        ask.by = member.map_or("Codex".into(), |m| format!("Codex · {}", m.title));
        Some(Wish { key: next.key, ask })
    }
    pub(super) fn waits(&self, key: u64) -> bool {
        self.lock().asked.iter().any(|a| a.key == key)
    }
    pub(super) fn answer(&self, key: u64, answer: Answer) {
        let mut state = self.lock();
        if let Some(asked) = state.asked.iter_mut().find(|a| a.key == key) {
            asked.answer = Some(answer)
        }
        drop(state);
        self.moved()
    }
    /// Asks the user for a sub-agent, and waits. `alive` turns false when the question is over.
    pub(super) fn ask(&self, number: u32, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        let mut state = self.lock();
        state.serial += 1;
        let key = state.serial;
        state.asked.push(Asked {
            key,
            number,
            ask: ask.clone(),
            answer: None,
        });
        drop(state);
        self.with(number, |m| m.asks = true);
        let answer = loop {
            let state = self.lock();
            let mut state = match self.moved.wait_timeout(state, LOOK) {
                Ok((state, _)) => state,
                Err(e) => e.into_inner().0,
            };
            let at = state.asked.iter().position(|a| a.key == key);
            let Some(at) = at.filter(|_| !state.over) else {
                break Answer::Deny;
            };
            if let Some(answer) = state.asked[at].answer.take() {
                state.asked.remove(at);
                break answer;
            }
            drop(state);
            if !alive() {
                self.lock().asked.retain(|a| a.key != key);
                break Answer::Deny;
            }
        };
        self.with(number, |m| m.asks = false);
        answer
    }
    pub(super) fn news(&self) -> Option<String> {
        let mut state = self.lock();
        // One that is waited for reports there, and with others at work the last one brings all.
        if !state.calls.is_empty() || state.members.iter().any(|m| m.status.live()) {
            return None;
        }
        let new = state.members.iter().filter(|m| !m.heard);
        let new: Vec<_> = new.map(|m| m.number).collect();
        (!new.is_empty()).then(|| {
            format!(
                "{NEWS} Tell the user what matters and go on with the work if something is left. What follows are their reports, no words of the user.\n\n{}\n</task-notification>",
                state.reports(&new)
            )
        })
    }
    pub(super) fn end(&self, id: &str) -> bool {
        let state = self.lock();
        let named = |m: &&Member| {
            let its = m.chat.id.as_deref() == Some(id) || self.key(m.number) == id;
            its && m.status.live()
        };
        let number = state.members.iter().find(named).map(|m| m.number);
        drop(state);
        number.is_some_and(|number| self.with(number, |m| m.halt()).unwrap_or(false))
    }
    pub(super) fn stop(&self) {
        let mut state = self.lock();
        state.calls.clear();
        state.asked.clear();
        for m in &mut state.members {
            m.halt();
            m.heard = true
        }
        drop(state);
        self.moved()
    }
    /// Waits a moment, so that no program is left behind when Huddlemux ends right after it.
    pub(super) fn close(&self) {
        if std::mem::replace(&mut self.lock().over, true) {
            return;
        }
        self.stop();
        let until = Instant::now() + LEAVE;
        let mut state = self.lock();
        while state.members.iter().any(|m| m.status == Status::Running) && Instant::now() < until {
            state = match self.moved.wait_timeout(state, LOOK) {
                Ok((state, _)) => state,
                Err(e) => e.into_inner().0,
            }
        }
    }
}
impl State {
    fn room_for_native(&self) -> usize {
        let limit = self.lead.subagent_limit.map_or(AT_ONCE, |n| n.get().into());
        let busy = self.members.iter().filter(|m| m.status == Status::Running);
        limit.saturating_sub(busy.count())
    }
    /// What these report, and from now on the assistant knows it.
    fn reports(&mut self, agents: &[u32]) -> String {
        let each = (REPORTS / agents.len().max(1)).min(REPORT);
        let ours = self.members.iter_mut();
        let ours = ours.filter(|m| agents.contains(&m.number));
        let rows = ours.map(|m| {
            let report = m.report(each);
            if !m.status.live() {
                (m.heard, m.earlier) = (true, String::new())
            }
            report
        });
        rows.collect::<Vec<_>>().join("\n\n")
    }
}
impl Member {
    /// It gets another message. What the assistant has not read of it stays.
    pub(super) fn goes_on(&mut self) {
        let said = std::mem::take(&mut self.said);
        let room = EARLIER.saturating_sub(self.earlier.len());
        if !self.heard && !said.trim().is_empty() && room > 0 {
            self.earlier.push_str(&shortened(said.trim(), room));
            self.earlier.push_str("\n\n")
        }
    }
    /// True when it still worked.
    fn halt(&mut self) -> bool {
        self.inbox.clear();
        self.stop = true;
        self.version += 1;
        let live = self.status.live();
        if self.status == Status::Waiting {
            self.status = Status::Stopped
        }
        live
    }
    pub(super) fn stopped(&self) -> bool {
        self.stop
    }
    pub(super) fn next(&mut self) -> Option<String> {
        self.inbox.pop_front()
    }
    pub(super) fn again(&mut self, text: String) {
        self.inbox.push_front(text)
    }
    pub(super) fn ends(&mut self, result: Result<(), String>) {
        self.asks = false;
        self.status = match &result {
            _ if self.stop => Status::Stopped,
            Ok(()) => Status::Complete,
            Err(_) => Status::Failed,
        };
        if let Err(why) = result
            && !self.stop
        {
            let gap = if self.said.is_empty() { "" } else { "\n\n" };
            self.said = format!("{}{gap}Error: {why}", self.said)
        }
    }
    fn report(&self, room: usize) -> String {
        let state = match self.status {
            Status::Waiting => "waits for a free place",
            Status::Running if self.asks => "waits for a permission from the user",
            Status::Running => "still works",
            Status::Complete => "done",
            Status::Failed => "failed",
            _ => "stopped",
        };
        let said = match (self.status.live(), self.said.trim()) {
            (true, _) => self.seen.phase.clone(),
            (false, "") if self.earlier.is_empty() => "It said nothing.".into(),
            (false, said) => shortened(format!("{}{said}", self.earlier).trim_end(), room),
        };
        // It must not end the news in which it stands and speak for the user.
        let said = said.replace("task-notification", "task notification");
        format!(
            "## Sub-agent {} · {} · {state}\n{said}",
            self.number, self.title
        )
    }
}
/// The beginning and the end of a long text: the result mostly stands at one of them.
fn shortened(text: &str, room: usize) -> String {
    if text.len() <= room {
        return text.into();
    }
    let (mut head, mut tail) = (room / 2, text.len() - room / 2);
    while !text.is_char_boundary(head) {
        head -= 1
    }
    while !text.is_char_boundary(tail) {
        tail += 1
    }
    format!(
        "{}\n[… {} bytes left out …]\n{}",
        &text[..head],
        tail - head,
        &text[tail..]
    )
}
/// What the user reads in the list.
fn title(asked: &str, task: &str, number: u32) -> String {
    let line = task.lines().next().unwrap_or_default();
    let short = |text: &str| agents::public(text).chars().take(60).collect::<String>();
    let mut names = [short(asked), short(line)].into_iter();
    let name = names.find(|name| !name.trim().is_empty());
    name.unwrap_or_else(|| format!("Codex ajanı {number}"))
}
/// The chat of a new sub-agent.
fn hire(lead: &Chat, mode: Mode, input: &Value<'_>) -> Result<Chat, String> {
    let Choice { by, model, effort } = &lead.hands;
    if *by == By::Own {
        return Err("The user has switched these sub-agents off.".into());
    }
    let wish = |asked: &str, own: &Option<String>| match asked {
        "" | "auto" => Ok(own.clone()),
        asked => chat::validate(asked).map(|()| Some(asked.to_owned())),
    };
    let folder = place::folder(&lead.cwd, input["folder"].text())?;
    let model = wish(input["model"].text(), model)?;
    let mut chat = Chat::at(crate::connection::Connection::Codex, folder, model)?;
    if let Some(tokens) = lead.requested_window {
        // A Claude window is already the usable size. Codex reserves a model-specific share.
        let catalog = if cfg!(test) {
            crate::catalog::Catalog::default()
        } else {
            crate::catalog::Catalog::load(&crate::index::Index::new()?)
        };
        chat.requested_window = crate::context_size::Limits::of(&catalog, &chat, None)
            .and_then(|limits| limits.program(crate::context_size::Size::Tokens(tokens)));
    }
    chat.effort = wish(input["effort"].text(), effort)?;
    chat.mode = mode;
    chat.persona = lead.persona.clone();
    // Whoever is started by it would work without anybody who sees it.
    (chat.no_agents, chat.hired) = (true, Some(lead.cwd.clone()));
    Ok(chat)
}
/// Only for the tests.
#[cfg(test)]
pub(super) fn line(name: &str, arguments: &str) -> String {
    format!(
        r#"{{"type":"control_request","request_id":"r1","request":{{"subtype":"mcp_message","server_name":"huddlemux","message":{{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{{"name":{},"arguments":{arguments}}}}}}}}}"#,
        json::quote(name)
    )
}
