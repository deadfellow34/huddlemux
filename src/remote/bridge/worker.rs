//! One engine and one revision at a time per SSH conversation. The ordinary
//! HTTPS sink remains deny-only. This sink is reachable only over stdio.
use super::{
    BAD, QUEUE_STEER, Reply, Root, STALE, STEER_IMAGES, ask, branch, commands,
    delivery::{Ticket, Tracker},
    files,
    follow::Watched,
    line::{self, Receiver, Refused},
    random_code, roots,
    story::{Kept, Steps},
};
use crate::{
    agents::Roster,
    between::{Beside, Between, LOOK, Limits},
    chat::{Chat, Message},
    connection::Connection,
    engine::{Engine, crew_kept},
    failure::{Failure, Kind},
    fork,
    hud::Hud,
    json::{Value, quote},
    mode::Mode,
    model::{Provider, safe},
    picture::{self, Picture},
    refusal,
    stream::{Answer, Ask, CommandInfo, Event, OptionList, Settings, Sink, Steering},
    subscription::summary_told,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
pub(super) enum Action {
    /// A message and the files that came for it.
    Send(String, Vec<PathBuf>),
    Load,
    Configure(String, String),
    /// Reads what the assistant has begun to say by itself.
    Listen,
}
/// What the window at the other end can do.
#[derive(Clone, Copy, Default)]
pub(super) struct Able {
    /// It shows questions and plans, and sends more than yes or no.
    pub asks: bool,
    /// It listens to what an assistant says by itself.
    pub hears: bool,
}
/// How the last message went out. What the assistant adds by itself goes the same way.
#[derive(Clone, Copy, Default)]
struct Way {
    capacity: Option<u64>,
    able: Able,
    rights: Rights,
}
pub(super) struct Slot {
    pub chat: Chat,
    pub record: Option<u64>,
    pub revision: u64,
    /// Its log, while a window looks at what a terminal does.
    pub follow: Option<Watched>,
    /// The log of a sub-agent, while a window shows what that one does.
    pub aide: Option<super::aide::Opened>,
    pub progress: Shared,
    pub detached: Option<Ticket>,
    way: Way,
    worker: Option<(line::Sender<Job>, thread::JoinHandle<()>)>,
}
pub(super) type Shared = Arc<Mutex<State>>;
struct Job {
    way: Way,
    action: Action,
    chat: Chat,
    state: Shared,
    dir: PathBuf,
    project: String,
}
/// The mode and the plan that go with one message.
pub(super) type Rights = (Mode, bool);
/// The word in the answer to hello, and that of a mode for the running answer.
pub const MODES: &str = "modes";
/// How long the user has. The client shows the same time.
const PATIENCE: Duration = Duration::from_secs(120);
struct Permit {
    key: u64,
    token: String,
    ask: Ask,
    at: Instant,
    answer: Option<Answer>,
}
impl Permit {
    fn open(&self) -> bool {
        self.answer.is_none() && self.at.elapsed() < PATIENCE
    }
}
#[derive(Default)]
pub(super) struct State {
    delivery: Option<Tracker>,
    direction_delivery: Option<Tracker>,
    // The tracker is consumed on acceptance. Retain the ID for every poll of this serial.
    steer_delivery_id: Option<String>,
    /// Echo the compare-and-swap pair when a poll crosses the command reply.
    steer_versions: String,
    steering: Option<Steering>,
    /// Byte and step boundaries when the assistant accepted the latest instruction.
    steer_position: (usize, usize),
    /// Report an uncertain delivery before offering a retry, even if the
    /// provider starts taking directions again before the next poll.
    report_unknown: bool,
    serial: u64,
    direction: Option<(String, Vec<Picture>)>,
    /// Another mode that the user picked while the answer runs.
    picked: Option<Mode>,
    /// Sub-agents that the user ends, by the names that only this computer knows.
    ends: VecDeque<String>,
    /// The mode in force, as the assistant has told it. None inside: one without a name here.
    in_force: Option<Option<Mode>>,
    pub agents: Vec<crate::agents::Agent>,
    metrics: crate::remote::metrics::Metrics,
    /// For a window that wants to see what is in a step.
    steps: Kept,
    idle_recoverable: bool,
    /// What goes on beside the chat since the answer is there.
    beside: Beside,
    active: bool,
    cancelled: bool,
    pub chat: Option<Chat>,
    /// How the assistant has named the chat in this turn. The client is told at the end.
    pub session: Option<String>,
    text: String,
    bytes: usize,
    replay: VecDeque<Message>,
    failure: Option<Failure>,
    locked: bool,
    permits: Vec<Permit>,
    /// What the user has to know about an answer that did not arrive whole, or about a message
    /// that did not go out.
    notice: String,
    /// The notice says why the turn failed.
    refused: bool,
    settings: Settings,
    /// What the assistant offers, if it said so during this message.
    commands: Vec<CommandInfo>,
    /// Where the turn ends in the session.
    mark: branch::Told,
}
fn options(o: &OptionList) -> String {
    let items = o
        .items
        .iter()
        .take(128)
        .map(|(id, s)| format!("[{},{}]", quote(id), quote(s)))
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"current":{},"items":[{}]}}"#, quote(&o.current), items)
}
impl Slot {
    pub fn new(chat: Chat) -> Self {
        Self {
            chat,
            record: None,
            revision: 0,
            follow: None,
            aide: None,
            progress: Default::default(),
            worker: None,
            detached: None,
            way: Way::default(),
        }
    }
    pub fn matches(&self, c: &Chat) -> bool {
        self.chat.id == c.id && self.chat.connection == c.connection && self.chat.cwd == c.cwd
    }
    pub fn active(&self) -> bool {
        self.detached.as_ref().is_some_and(|t| t.lock().is_err())
            || self.progress.lock().is_ok_and(|s| s.active)
    }
    /// What still works after the last answer. Nothing while another one is written.
    pub(super) fn beside(&self) -> Beside {
        self.progress.lock().map_or(Beside::Nothing, |s| s.beside)
    }
    /// The assistant is here, and a new one would end what still works for the chat.
    pub(super) fn works(&self) -> bool {
        self.worker.is_some() && self.beside() != Beside::Nothing
    }
    /// The window that sent the last message listens to what an assistant says by itself.
    pub(super) fn hears(&self) -> bool {
        self.way.able.hears
    }
    pub fn merge_limits(&self, report: &mut crate::allowance::Dashboard) {
        if let Ok(state) = self.progress.lock()
            && let Some(cards) = &state.metrics.limits
        {
            report.merge(cards)
        }
    }
    pub(super) fn release_idle(&mut self) -> bool {
        if self.detached.is_some() || self.worker.as_ref().is_none_or(|(_, t)| t.is_finished()) {
            return false;
        }
        let Ok(mut state) = self.progress.lock() else {
            return false;
        };
        if !state.idle_recoverable
            || state.active
            || !state.permits.is_empty()
            || state.direction.is_some()
        {
            return false;
        }
        state.idle_recoverable = false;
        self.worker.take().is_some()
    }
    pub fn release(&mut self) {
        self.worker = None;
    }
    pub fn stop(&mut self) {
        if let Ok(mut s) = self.progress.lock() {
            s.cancelled = true;
            s.permits.clear()
        }
    }
    pub(super) fn launch(
        &mut self,
        action: Action,
        root: &Root,
        capacity: Option<u64>,
        able: Able,
        rights: Rights,
        ticket: Option<Ticket>,
    ) -> Result<String, String> {
        self.way = Way {
            capacity,
            able,
            rights,
        };
        self.start(action, root, ticket)
    }
    /// The window has heard that the assistant says something by itself and wants to read it.
    pub(super) fn listen(&mut self, root: &Root) -> Result<String, String> {
        if self.beside() != Beside::Speaks {
            return Err(STALE.into());
        }
        self.start(Action::Listen, root, None)
    }
    /// Ends one sub-agent, during an answer or after it. The rest goes on.
    pub(super) fn end(&mut self, number: u64) -> Result<String, String> {
        let mut s = self.progress.lock().map_err(|_| STALE)?;
        let row = s.agents.iter().find(|a| a.number == number);
        let row = row.filter(|a| a.status.live() && !a.id().is_empty());
        let id = row.ok_or(STALE)?.id().to_owned();
        if !(s.active || s.beside != Beside::Nothing) || s.ends.len() >= crate::agents::MAX {
            return Err(STALE.into());
        }
        if !s.ends.contains(&id) {
            s.ends.push_back(id)
        }
        Ok("{}".into())
    }
    fn start(
        &mut self,
        action: Action,
        root: &Root,
        ticket: Option<Ticket>,
    ) -> Result<String, String> {
        self.detached = None;
        let state = Arc::new(Mutex::new(State {
            active: true,
            delivery: ticket.map(Tracker::begin).transpose()?,
            ..State::default()
        }));
        let job = Job {
            way: self.way,
            action,
            chat: self.chat.clone(),
            state: state.clone(),
            dir: root.dir.clone(),
            project: root.id.clone(),
        };
        let launch = if let Some((tx, _)) = &self.worker {
            match tx.hand(job) {
                Ok(()) => None,
                Err(Refused::Shut(job)) => Some(job),
                Err(Refused::Full) => return Err(STALE.into()),
            }
        } else {
            Some(job)
        };
        if let Some(job) = launch {
            let (tx, rx) = line::line();
            tx.hand(job).map_err(|_| BAD)?;
            let handle = thread::Builder::new()
                .name("huddlemux-ssh".into())
                .spawn(move || run(rx))
                .map_err(|_| BAD)?;
            self.worker = Some((tx, handle));
        }
        self.progress = state;
        self.revision += 1;
        Ok(format!(r#"{{"revision":{},"active":true}}"#, self.revision))
    }
    /// Claude Code changes its mode in the middle of an answer. For an agent it is Ortak
    /// that says yes to its steps.
    pub fn pick(&mut self, mode: &str) -> Result<String, String> {
        let offered = crate::mode::offered(self.chat.connection);
        let mode = Mode::picked(mode)
            .filter(|m| offered.contains(m))
            .ok_or(BAD)?;
        let mut s = self.progress.lock().map_err(|_| STALE)?;
        let agent = self.chat.connection.profile().is_some();
        let able = agent || self.chat.connection.provider() == Provider::Claude;
        if !s.active || s.cancelled || !able {
            return Err(STALE.into());
        }
        s.picked = Some(mode);
        Ok("{}".into())
    }
    #[cfg(test)]
    pub fn steer(&mut self, text: &str, serial: u64) -> Result<String, String> {
        self.steer_tracked(text, Vec::new(), serial, None, None)
    }
    /// SSH resolves connection-local upload IDs. Only the private owner socket
    /// receives resolved paths, which the owner checks again before delivery.
    pub(super) fn steer_request(
        &mut self,
        root: &Root,
        v: &Value<'_>,
        forwarded: &mut bool,
        resolve: impl FnOnce(&Value<'_>, &str) -> Result<Vec<PathBuf>, String>,
    ) -> Result<String, String> {
        *forwarded = false;
        let text = v["text"].text();
        crate::queue::validate(text)?;
        let serial = v["serial"].number().ok_or(BAD)?;
        let queued = v["op"].text() == QUEUE_STEER;
        if queued
            && (v["revision"].number() != Some(self.revision)
                || v["project"].text() != root.id
                || !v["delivery_id"].exists())
            || !queued && v["entry"].exists()
        {
            return Err(STALE.into());
        }
        if v["delivery_id"].exists() && !super::delivery::valid(v["delivery_id"].text()) {
            return Err(BAD.into());
        }
        let ids = &v["files"];
        let pictures = match v["op"].text() {
            "steer" | QUEUE_STEER
                if !ids.exists() || matches!(ids, Value::Array(a) if a.is_empty()) =>
            {
                Vec::new()
            }
            STEER_IMAGES | QUEUE_STEER
                if self.chat.connection == Connection::Codex
                    && (1..=files::MOST).contains(&ids.items().len()) =>
            {
                let paths = resolve(ids, text)?;
                if paths.len() != ids.items().len() {
                    return Err(BAD.into());
                }
                let pictures = paths
                    .iter()
                    .map(|p| Picture::open(p))
                    .collect::<Result<Vec<_>, _>>()?;
                picture::fit(&pictures)?;
                pictures
            }
            _ => return Err(BAD.into()),
        };
        #[cfg(unix)]
        if self.detached.is_some() {
            return super::persistent::steer(self, v, &pictures, forwarded);
        }
        let persistent = v["persistent"].yes();
        let ticket = Ticket::reserve(root, &self.chat, self.revision, v, persistent)?;
        self.steer_tracked(text, pictures, serial, ticket, queued.then_some((root, v)))
    }
    fn steer_tracked(
        &mut self,
        text: &str,
        pictures: Vec<Picture>,
        serial: u64,
        ticket: Option<Ticket>,
        claim: Option<(&Root, &Value<'_>)>,
    ) -> Result<String, String> {
        let mut s = self.progress.lock().map_err(|_| STALE)?;
        if !s.active
            || s.cancelled
            || !s.permits.is_empty()
            || s.direction.is_some()
            || s.serial != serial
            || s.report_unknown
            || !matches!(s.steering, Some(Steering::Ready | Steering::Accepted))
        {
            return Err("Etkin tur yönlendirmeye açık değil.".into());
        }
        let info = ticket.as_ref().map(Ticket::fields);
        let delivery_id = ticket.as_ref().map(|t| t.id.clone());
        // Reserve under the active turn's mutex. Nothing reaches the provider
        // before the exact version, session, row and receipt are durable.
        let versions = if let Some((root, v)) = claim {
            let snapshot = super::queue::transact(
                root,
                &self.chat,
                Some(v),
                Some((text, ticket.as_ref().ok_or(BAD)?)),
            )?;
            let state = crate::json::parse(snapshot.as_bytes()).ok_or(BAD)?;
            format!(
                r#","queue_from":{},"queue_version":{}"#,
                v["version"].encode(),
                state["version"].encode()
            )
        } else {
            String::new()
        };
        s.direction_delivery = ticket.map(Tracker::begin).transpose()?;
        s.steer_versions = versions;
        s.steer_delivery_id = delivery_id;
        s.serial += 1;
        s.steering = None;
        s.direction = Some((text.to_string(), pictures));
        Ok(format!(
            "{{{}{}}}",
            info.unwrap_or_default(),
            s.steer_versions
        ))
    }
    /// What the client says does not count before it fits what it was asked.
    pub fn answer(&mut self, token: &str, answer: Answer) -> Result<String, String> {
        let mut s = self.progress.lock().map_err(|_| STALE)?;
        if !s.active || s.cancelled {
            return Err(STALE.into());
        }
        let mut permits = s.permits.iter_mut();
        let permit = permits.find(|p| p.token == token && p.open());
        let permit = permit.ok_or(STALE)?;
        permit.answer = Some(permit.ask.settle(answer));
        Ok("{}".into())
    }
    /// With `seen` also the steps that have changed since then, with all they hold.
    pub fn poll(&mut self, offset: usize, seen: Option<(u64, Steps)>) -> Result<String, String> {
        let mut s = self.progress.lock().map_err(|_| STALE)?;
        if let Some(chat) = &s.chat {
            self.chat = chat.clone()
        }
        // Claude can announce the session while the first turn is still
        // waiting on a tool. The queue and the persistent worker's receipt
        // must already agree on that identity before the full chat arrives.
        // Ordinary clients keep their existing end-of-turn handoff.
        if s.active
            && self.chat.id.is_none()
            && s.delivery.as_ref().is_some_and(Tracker::persistent)
            && let Some(id) = s.session.as_deref().filter(|id| crate::model::safe_id(id))
        {
            self.chat.id = Some(id.to_owned());
        }
        // The chat lists read the log and show this session at once. A window has
        // to know that it is its own chat. It takes the identity at the end.
        let live_session = s
            .session
            .as_deref()
            .filter(|id| s.active && self.chat.id.is_none() && crate::model::safe_id(id))
            .map_or(String::new(), |id| {
                format!(r#""live_session":{},"#, quote(id))
            });
        let (steps, (until, next_row)) = seen.map_or(
            (String::new(), (usize::MAX, usize::MAX)),
            |(seen, steps)| s.steps.since(seen, steps),
        );
        // At the end all of the text goes: nobody asks for the rest.
        let end = match s.active {
            true => until.max(offset).min(s.text.len()),
            false => s.text.len(),
        };
        let reply = Reply {
            revision: self.revision,
            active: s.active,
            delta: s.text.get(offset..end).ok_or(STALE)?.into(),
            offset: end,
            messages: if s.active {
                vec![]
            } else {
                s.replay.iter().cloned().collect()
            },
            notice: s.notice.clone(),
            ..Default::default()
        };
        let permits = s
            .permits
            .iter()
            .filter(|p| p.open())
            .map(|p| format!(r#"{{"token":{},{}}}"#, quote(&p.token), ask::write(&p.ask)))
            .collect::<Vec<_>>()
            .join(",");
        let steering = match (std::mem::take(&mut s.report_unknown), s.steering) {
            (true, _) | (_, Some(Steering::Unconfirmed)) => "unknown",
            (_, Some(Steering::Ready)) => "ready",
            // A page may end before the text or the rows that precede the receipt.
            (_, Some(Steering::Accepted))
                if s.active && (end < s.steer_position.0 || next_row < s.steer_position.1) =>
            {
                ""
            }
            (_, Some(Steering::Accepted)) => "accepted",
            (_, None) => "",
        };
        let serial = s.serial;
        let position = if steering == "accepted" {
            let (at, row) = s.steer_position;
            let delivery = s
                .steer_delivery_id
                .as_deref()
                .map_or_else(|| "null".to_owned(), quote);
            format!(
                r#""steer_at":{at},"steer_row":{row},"steer_delivery_id":{delivery}{},"#,
                s.steer_versions
            )
        } else {
            String::new()
        };
        let changed = if s.active {
            0
        } else {
            self.chat.last_diff.as_ref().map_or(0, |p| p.count())
        };
        let agents = crate::agents::encode(&s.agents);
        let mode = s.in_force.map_or(String::new(), |real| {
            format!(r#""mode":"{}","#, real.map_or("?", Mode::name))
        });
        let metrics = s.metrics.fields() + &steps + &mode;
        // Once is enough, and nobody can use it before.
        let commands = if s.active {
            String::new()
        } else {
            let refused = if s.refused { r#""refused":true,"# } else { "" };
            let beside = s.beside.word();
            let beside = beside.map(|word| format!(r#""beside":"{word}","#));
            s.mark.fields() + refused + &beside.unwrap_or_default() + &commands::field(&s.commands)
        };
        Ok(format!(
            r#"{{"changed":{changed},"steering":"{steering}","steer_serial":{serial},{position}{metrics}{commands}{live_session}"reply":{},"session":{},"failure":{},"retry":{},"failure_number":{},"locked":{},"agents":[{agents}],"permits":[{permits}],"options":{{"model":{},"effort":{},"mode":{}}}}}"#,
            reply.encode(),
            quote(self.chat.id.as_deref().unwrap_or("")),
            quote(s.failure.as_ref().map_or("", |f| f.code)),
            s.failure.as_ref().and_then(|f| f.retry_after).unwrap_or(0),
            s.failure.as_ref().and_then(|f| f.number).unwrap_or(0),
            s.locked,
            options(&s.settings.model),
            options(&s.settings.effort),
            options(&s.settings.mode)
        ))
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.stop();
        if let Some((tx, h)) = self.worker.take() {
            drop(tx);
            let start = Instant::now();
            while !h.is_finished() && start.elapsed() < Duration::from_secs(2) {
                thread::sleep(Duration::from_millis(10))
            }
        }
    }
}
struct Output {
    dir: PathBuf,
    hud: Hud,
    progress: Shared,
    /// The client can show questions and plans, and send more than yes or no.
    asks: bool,
}
impl Output {
    fn direction(&self, with_pictures: bool) -> Option<(String, Vec<Picture>)> {
        let mut s = self.progress.lock().ok()?;
        if s.cancelled || !s.permits.is_empty() {
            return None;
        }
        s.direction
            .take_if(|(_, pictures)| with_pictures || pictures.is_empty())
    }
}
impl Sink for Output {
    fn steering(&mut self, status: Steering) {
        if let Ok(mut s) = self.progress.lock() {
            // ACP immediately opens another prompt after accepting a direction.
            // Ready cannot replace the receipt or acknowledge a newer serial.
            if status == Steering::Ready
                && s.serial != 0
                && matches!(s.steering, Some(Steering::Accepted) | None)
            {
                return;
            }
            if status == Steering::Accepted {
                s.steps.refresh(&self.hud.progress);
                s.steer_position = (s.text.len(), s.steps.live_message());
            }
            if let Some(receipt) = s.direction_delivery.take() {
                let session = s.session.as_deref();
                if status == Steering::Accepted {
                    receipt.finish("done", "accepted", session);
                } else {
                    receipt.finish("interrupted", "unknown", session);
                }
            }
            s.report_unknown |= status == Steering::Unconfirmed;
            s.steering = Some(status)
        }
    }
    fn take_mode(&mut self) -> Option<Mode> {
        self.progress.lock().ok()?.picked.take()
    }
    fn take_end(&mut self) -> Option<String> {
        self.progress.lock().ok()?.ends.pop_front()
    }
    fn take_direction(&mut self) -> Option<String> {
        self.direction(false).map(|(text, _)| text)
    }
    fn take_direction_with_pictures(&mut self) -> Option<(String, Vec<Picture>)> {
        self.direction(true)
    }
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn cancelled(&self) -> bool {
        !self.progress.lock().is_ok_and(|p| !p.cancelled)
    }
    fn session(&mut self, chat: &Chat) {
        let mut chat = chat.clone();
        chat.restrain();
        let mut p = self.progress.lock().expect("SSH session");
        if let Some(id) = &chat.id
            && p.session.as_ref() != Some(id)
        {
            if let Some(receipt) = &mut p.delivery {
                receipt.session(id);
            }
            p.session = Some(id.clone());
        }
        p.chat = Some(chat)
    }
    fn push(&mut self, text: &str) {
        let mut p = self.progress.lock().expect("SSH turn");
        let text = safe(text);
        if !text.is_empty()
            && let Some(receipt) = &mut p.delivery
        {
            receipt.accepted();
        }
        if p.text.len() + text.len() > 1024 * 1024 {
            p.cancelled = true;
            p.failure = Some(Failure::of(Kind::Length))
        } else {
            p.text.push_str(&text);
            let length = p.text.len();
            p.steps.said(length)
        }
    }
    fn refresh(&mut self) {
        let mut p = self.progress.lock().expect("SSH turn");
        p.metrics.refresh(&self.hud);
        p.steps.refresh(&self.hud.progress);
    }
    fn event(&mut self, e: Event) {
        let mut p = self.progress.lock().expect("SSH turn");
        match e {
            Event::Agents(rows) => p.agents = rows,
            Event::Limits(cards) => p.metrics.limits = Some(cards),
            Event::Failure(f) => p.failure = Some(f),
            Event::Options(opts, _) => p.settings = *opts,
            Event::Commands(list) => p.commands = list,
            Event::Mark(mark) => p.mark.hear(mark),
            Event::Mode(real) => p.in_force = Some(real),
            Event::Session(id) => {
                if p.session.as_deref() != Some(id.as_str())
                    && let Some(receipt) = &mut p.delivery
                {
                    receipt.session(&id);
                }
                p.session = Some(id)
            }
            Event::Plan(items) => {
                p.steps.plan(&items);
                p.metrics.plan(&items)
            }
            // Other windows are told the latest one in the numbers.
            Event::Remark(text) => p.steps.remark(&text),
            // Only such a client gives answers that can fail to arrive.
            Event::Notice(text) if self.asks && known(&text) => p.notice = text,
            // The diffs of Claude Code go only to a window that asks for them.
            Event::Tool(t) => {
                if let Some(receipt) = &mut p.delivery {
                    receipt.accepted();
                }
                let patch = self.hud.connection.provider() != Provider::Claude;
                p.steps.step(&t);
                p.metrics.tool(&t, patch)
            }
            Event::History(user, text) => {
                p.bytes += text.len();
                // ACP replays carry no message time.
                p.replay.push_back(Message {
                    user,
                    text,
                    ..Default::default()
                });
                while (p.bytes > 256 * 1024 || p.replay.len() > 100)
                    && let Some(old) = p.replay.pop_front()
                {
                    p.bytes -= old.text.len()
                }
            }
            _ => (),
        }
    }
    fn questions(&self) -> bool {
        self.asks
    }
    fn patience(&self) -> Option<Duration> {
        Some(PATIENCE)
    }
    fn request(&mut self, key: u64, ask: &Ask) -> Option<Answer> {
        if ask.permission() && !ask.detail.is_empty() {
            match crate::rules::Rules::for_project(&self.dir).check_ask(self.hud.connection, ask) {
                crate::rules::Verdict::Deny => return Some(Answer::Deny),
                crate::rules::Verdict::Allow => return Some(Answer::Allow),
                crate::rules::Verdict::Ask => {}
            }
        }
        let shown = if self.asks {
            Some(ask.clone())
        } else {
            ask::before(ask)
        };
        let (Some(ask), Ok(token)) = (shown.filter(Ask::fits), random_code()) else {
            return Some(Answer::Deny);
        };
        if self.cancelled() {
            return Some(Answer::Deny);
        }
        let Ok(mut s) = self.progress.lock() else {
            return Some(Answer::Deny);
        };
        if s.permits.len() >= 8 || s.permits.iter().any(|p| p.key == key) {
            return Some(Answer::Deny);
        }
        s.permits.push(Permit {
            key,
            token,
            ask,
            at: Instant::now(),
            answer: None,
        });
        None
    }
    fn withdraw(&mut self, key: u64) {
        if let Ok(mut s) = self.progress.lock() {
            s.permits.retain(|p| p.key != key)
        }
    }
    fn decision(&mut self) -> Option<(u64, Answer)> {
        let mut s = self.progress.lock().ok()?;
        let i = s.permits.iter().position(|p| !p.open())?;
        let p = s.permits.remove(i);
        let late = s.cancelled || p.at.elapsed() >= PATIENCE;
        let answer = p.answer.filter(|_| !late).unwrap_or_default();
        Some((p.key, answer))
    }
    fn ask(&mut self, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        if let Some(answer) = self.request(0, ask) {
            return answer;
        }
        while !self.cancelled() && alive() {
            if let Some((0, answer)) = self.decision() {
                return if alive() && !self.cancelled() {
                    answer
                } else {
                    Answer::Deny
                };
            }
            thread::sleep(Duration::from_millis(25))
        }
        self.withdraw(0);
        Answer::Deny
    }
}
/// What a client is told in words. Anything else is only for whoever sits here.
fn known(notice: &str) -> bool {
    refusal::lost(notice) || fork::told(notice) || summary_told(notice) || crew_kept(notice)
}
/// What the chat keeps from one message to the next while its assistant stays.
#[derive(Default)]
struct Last {
    model: String,
    context: crate::indicators::Context,
    limits: Vec<crate::allowance::Card>,
    crew: Roster,
}
impl Last {
    /// The sub-agents of the last answer that still work go on beside the next one. What the
    /// assistant says by itself belongs to them, so there all of them stay.
    fn give(self, sink: &mut Output, all: bool) {
        sink.hud.limits = self.limits;
        if sink.hud.model == self.model {
            sink.hud.context = self.context.used;
            sink.hud.capacity = self.context.capacity;
            sink.hud.estimated = self.context.estimated;
            sink.hud.measured = self.context.at;
        }
        let mut crew = self.crew;
        if !all {
            crew.move_on()
        }
        sink.hud.progress.agents = crew;
        sink.agents()
    }
    fn of(hud: &Hud) -> Self {
        Self {
            model: hud.model.clone(),
            context: hud.snapshot(),
            limits: hud.limits.clone(),
            crew: hud.progress.agents.clone(),
        }
    }
}
fn assistant() -> Engine {
    let mut engine = Engine::default();
    engine.heeds = true;
    engine
}
fn run(rx: Receiver<Job>) {
    let mut next = rx.next();
    while let Some(job) = next {
        serve(job, &rx);
        // Its assistant has ended by now, which takes a while.
        next = rx.last()
    }
}
/// The messages for one assistant, from the first one until it has rested for a while.
fn serve(job: Job, rx: &Receiver<Job>) {
    let mut engine = assistant();
    let mut last: Option<Last> = None;
    // Whoever holds the receipt of the last message says that something still works for it.
    let mut receipt: Option<Tracker> = None;
    let mut next = Some(job);
    while let Some(job) = next.take() {
        let mut chat = job.chat;
        (chat.mode, chat.plan) = job.way.rights;
        let mut sink = Output {
            dir: chat.cwd.clone(),
            hud: Hud::new(&chat, &Default::default()),
            progress: job.state.clone(),
            asks: job.way.able.asks,
        };
        let own = matches!(job.action, Action::Listen);
        if let Some(last) = last.take() {
            last.give(&mut sink, own)
        }
        match &mut receipt {
            Some(receipt) if own => receipt.goes_on(),
            _ => receipt = None,
        }
        sink.hud.capacity = sink.hud.capacity.or(job.way.capacity);
        let result = if sink.cancelled() || !allowed(&job.project, &job.dir, &chat) {
            Err(STALE.to_owned())
        } else {
            perform(&mut engine, &mut chat, job.action, &mut sink)
        };
        sink.refresh();
        let recoverable = settle(chat, result, &engine, &mut sink, &mut receipt);
        let rest = job.way.able.hears.then_some(REST);
        let rest = Between::new(rest.unwrap_or(REST.deaf()));
        next = between(rx, &mut engine, rest, &mut sink, &mut receipt, recoverable);
        last = Some(Last::of(&sink.hud));
    }
}
/// The project is still one that the user has opened to other computers.
fn allowed(project: &str, dir: &Path, chat: &Chat) -> bool {
    let known = |r: &Root| r.id == project && r.dir == dir && r.valid();
    roots().is_ok_and(|all| all.iter().any(known))
        && chat.cwd.canonicalize().is_ok_and(|cwd| cwd == dir)
}
fn perform(
    engine: &mut Engine,
    chat: &mut Chat,
    action: Action,
    sink: &mut Output,
) -> Result<(), String> {
    // The files as they were, to go back to.
    let point = matches!(action, Action::Send(..) | Action::Listen)
        .then(|| super::history::before(&chat.cwd))
        .flatten();
    let result = match action {
        Action::Send(text, paths) => files::send(engine, chat, (&text, &paths), sink),
        Action::Listen => engine.listen(chat, sink),
        Action::Load => {
            *engine = assistant();
            engine.open(chat, true, sink)
        }
        Action::Configure(k, v) => engine.configure(chat, &k, &v, sink),
    };
    if let Some(point) = point
        && let Err(why) = super::history::finish(&chat.cwd, point)
    {
        sink.progress.lock().expect("SSH result").notice = why
    }
    result
}
/// Publishes the answer at once, whatever still works for the chat. Gives whether another
/// process could go on with the chat.
fn settle(
    mut chat: Chat,
    result: Result<(), String>,
    engine: &Engine,
    sink: &mut Output,
    held: &mut Option<Tracker>,
) -> bool {
    let mut s = sink.progress.lock().expect("SSH result");
    s.refused = result.as_ref().is_err_and(|why| *why == s.notice);
    if s.failure.is_none() {
        if s.cancelled {
            s.failure = Some(Failure::of(Kind::Cancelled))
        } else if let Err(e) = result {
            s.locked = e.starts_with("Oturum kilitli");
            let kind = if s.text.is_empty() {
                Kind::Unknown
            } else {
                Kind::Interrupted
            };
            s.failure = Failure::told(&e).or(Some(Failure::of(kind)))
        }
    }
    if let Some(acp) = &engine.local {
        s.settings = acp.settings.clone()
    }
    chat.restrain();
    if let Some(receipt) = s.direction_delivery.take() {
        receipt.finish("interrupted", "unknown", chat.id.as_deref());
    }
    let own = s.delivery.is_none();
    if let Some(receipt) = s.delivery.take() {
        *held = Some(receipt)
    }
    if let Some(receipt) = held {
        let (outcome, delivery) = if own {
            // The message itself was answered before.
            ("done", "accepted")
        } else if s.cancelled {
            ("cancelled", "unknown")
        } else if s.failure.is_some() {
            ("failed", "unknown")
        } else {
            ("done", "accepted")
        };
        receipt.finish(
            outcome,
            delivery,
            chat.id.as_deref().or(s.session.as_deref()),
        );
    }
    let acp = |c: &crate::acp::Client| c.can_resume_after_idle();
    let recoverable = chat.id.is_some()
        && (chat.connection.subscription()
            || chat.remote.is_some() && engine.local.as_ref().is_some_and(acp));
    let works = engine.works(&sink.hud.progress.agents);
    s.idle_recoverable = recoverable && !works && engine.can_release();
    s.beside = if works {
        Beside::Works
    } else {
        Beside::Nothing
    };
    s.chat = Some(chat);
    s.active = false;
    s.permits.clear();
    recoverable
}
/// Waits for the next message. None when nobody will send one any more, or when the chat has
/// rested for a while. What the last answer left running goes on meanwhile, for as long as it
/// takes: it would end with the assistant.
fn between(
    rx: &Receiver<Job>,
    engine: &mut Engine,
    mut rest: Between,
    sink: &mut Output,
    held: &mut Option<Tracker>,
    recoverable: bool,
) -> Option<Job> {
    loop {
        if let Some(next) = rx.within(LOOK) {
            return next;
        }
        let crew = &mut sink.hud.progress.agents;
        if engine.works(crew) && sink.progress.lock().is_ok_and(|s| s.cancelled) {
            // Stopped just when the answer was there.
            engine.stop(crew);
            sink.agents()
        }
        while let Some(id) = sink.take_end() {
            // An assistant that is gone is noticed by the look.
            let _ = engine.end(&id, &sink.hud.progress.agents);
        }
        engine.hand_over(sink.hud.progress.agents.running());
        if rest.look(engine, &mut sink.hud) {
            sink.agents()
        }
        if let Ok(mut s) = sink.progress.lock() {
            s.beside = rest.beside;
            s.idle_recoverable =
                recoverable && rest.beside == Beside::Nothing && engine.can_release();
        }
        if rest.beside == Beside::Nothing {
            *held = None
        }
        if rest.over() {
            // One that came in this moment was taken for good by whoever sent it.
            return rx.within(Duration::ZERO).flatten();
        }
    }
}
/// How long the assistant of a chat stays when nothing works for it any more.
const REST: Limits = Limits::resting(300);

#[cfg(test)]
mod permits;
#[cfg(test)]
pub(super) fn ready(provider: Provider) -> (Slot, impl Sink) {
    let (slot, mut out) = permits::turn(provider, true);
    out.steering(Steering::Ready);
    (slot, out)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{connection::Profile, stream::Tool};

    fn output(provider: Provider) -> Output {
        let chat = Chat::new(provider, None).unwrap();
        Output {
            dir: chat.cwd.clone(),
            hud: Hud::new(&chat, &Default::default()),
            progress: Shared::default(),
            asks: true,
        }
    }
    fn wire(provider: Provider, kind: &str) -> String {
        let mut out = output(provider);
        out.refresh();
        out.event(Event::Tool(Tool {
            id: "a".into(),
            kind: kind.into(),
            status: "Tamamlandı".into(),
            patch: "YAMA".into(),
            input: "GİRDİ".into(),
            output: "ÇIKTI".into(),
            reason: "NEDEN".into(),
            ..Default::default()
        }));
        out.progress.lock().unwrap().metrics.fields()
    }

    #[test]
    fn an_ordinary_turn_keeps_the_session_private_until_the_full_snapshot() {
        let (mut slot, mut out) = ready(Provider::Claude);
        out.event(Event::Session("first-session".into()));
        let text = slot.poll(0, None).unwrap();
        let data = crate::json::parse(text.as_bytes()).unwrap();
        assert_eq!(data["session"].text(), "");
        assert_eq!(data["live_session"].text(), "first-session");
        assert!(slot.chat.id.is_none());
        out.event(Event::Session("--help".into()));
        let text = slot.poll(0, None).unwrap();
        let data = crate::json::parse(text.as_bytes()).unwrap();
        assert!(!data["live_session"].exists());
    }

    #[test]
    fn an_ssh_host_sends_the_diffs_it_always_sent_and_no_local_text() {
        for (provider, kind, patch) in [
            (Provider::Codex, "fileChange", true),
            (Provider::Acp(Profile::Antigravity), "edit", true),
            (Provider::Claude, "Edit", false),
            (Provider::Claude, "Araç", false),
        ] {
            let wire = wire(provider, kind);
            assert!(wire.contains(&format!(r#""kind":"{kind}""#)), "{wire}");
            assert_eq!(wire.contains("YAMA"), patch, "{wire}");
            for local in ["GİRDİ", "ÇIKTI", "NEDEN"] {
                assert!(!wire.contains(local), "{local}: {wire}");
            }
        }
    }

    #[test]
    fn a_window_that_asks_gets_the_whole_step_once() {
        let mut out = output(Provider::Claude);
        out.hud.progress.summary = "Neden = bu".into();
        out.refresh();
        out.event(Event::Tool(Tool {
            id: "a".into(),
            kind: "Edit".into(),
            status: "Tamamlandı".into(),
            patch: "YAMA".into(),
            input: "GİRDİ".into(),
            output: "ÇIKTI".into(),
            ..Default::default()
        }));
        out.event(Event::Remark("Şimdi derliyorum.".into()));
        out.event(Event::Plan(vec!["Bekliyor · TOKEN=abc ile dene".into()]));
        let mut slot = Slot::new(Chat::new(Provider::Claude, None).unwrap());
        slot.progress = out.progress.clone();
        let plain = slot.poll(0, None).unwrap();
        let held = [
            "Neden = bu",
            "YAMA",
            "GİRDİ",
            "ÇIKTI",
            "Şimdi derliyorum.",
            "TOKEN=abc",
            "\"told\"",
        ];
        assert!(held.iter().all(|w| !plain.contains(w)), "{plain}");
        let whole = slot.poll(0, Some((0, Steps::Full))).unwrap();
        assert!(held.iter().all(|w| whole.contains(w)), "{whole}");
        let v = crate::json::parse(whole.as_bytes()).unwrap();
        assert!(v["entries"].items()[0]["thought"].exists());
        let told = v["told"].number().unwrap();
        let next = slot.poll(0, Some((told, Steps::Short))).unwrap();
        assert!(next.contains(r#""entries":[],"told":4,"left":false,"#));
        assert!(held[..6].iter().all(|w| !next.contains(w)), "{next}");
    }

    fn steering_slot() -> (Slot, impl Sink) {
        let (mut slot, mut out) = ready(Provider::Acp(Profile::Antigravity));
        slot.steer("İlk", 0).unwrap();
        assert_eq!(out.take_direction().as_deref(), Some("İlk"));
        (slot, out)
    }
    fn check_steering(slot: &mut Slot, serial: u64, status: &str) {
        let wire = slot.poll(0, None).unwrap();
        let v = crate::json::parse(wire.as_bytes()).unwrap();
        assert_eq!(v["steer_serial"].number::<u64>(), Some(serial));
        assert_eq!(v["steering"].text(), status);
    }
    #[test]
    fn a_steering_receipt_identifies_its_delivery_until_the_next_instruction() {
        let (mut slot, mut out) = ready(Provider::Codex);
        let path = std::env::temp_dir().join(random_code().unwrap());
        std::fs::create_dir(&path).unwrap();
        let ticket = Ticket {
            id: "a".repeat(32),
            path: path.clone(),
            persistent: false,
            provider: "codex".into(),
            revision: 1,
            session: "s1".into(),
            own: false,
        };
        let shot = path.join("shot");
        std::fs::write(&shot, b"GIF89a").unwrap();
        let pictures = vec![Picture::open(&shot).unwrap()];
        let reply = slot
            .steer_tracked("First", pictures.clone(), 0, Some(ticket), None)
            .unwrap();
        assert_eq!(
            crate::json::parse(reply.as_bytes()).unwrap()["delivery"].text(),
            "received"
        );
        assert_eq!(
            out.take_direction_with_pictures(),
            Some(("First".into(), pictures))
        );
        out.steering(Steering::Accepted);
        let status = std::fs::read(path.join("status")).unwrap();
        assert_eq!(
            crate::json::parse(&status).unwrap()["delivery"].text(),
            "accepted"
        );
        for _ in 0..2 {
            let wire = slot.poll(0, None).unwrap();
            let v = crate::json::parse(wire.as_bytes()).unwrap();
            assert_eq!(v["steer_delivery_id"].text(), "a".repeat(32));
        }
        slot.steer("Second", 1).unwrap();
        assert_eq!(out.take_direction().as_deref(), Some("Second"));
        out.steering(Steering::Accepted);
        assert!(
            slot.poll(0, None)
                .unwrap()
                .contains(r#""steer_delivery_id":null"#)
        );
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn a_receipt_waits_for_the_page_that_contains_its_position() {
        for text in ["", "Önce"] {
            let (mut slot, mut out) = steering_slot();
            for i in 0..401 {
                out.event(Event::Tool(Tool {
                    id: format!("cmd{i}"),
                    kind: "Bash".into(),
                    ..Default::default()
                }));
            }
            out.push(text);
            out.steering(Steering::Accepted);
            let first = slot.poll(0, Some((0, Steps::Names))).unwrap();
            let frame = crate::json::parse(first.as_bytes()).unwrap();
            assert!(frame["left"].yes());
            assert_eq!(frame["steering"].text(), "");
            let seen = frame["told"].number::<u64>().unwrap();
            let next = slot.poll(0, Some((seen, Steps::Names))).unwrap();
            let frame = crate::json::parse(next.as_bytes()).unwrap();
            assert_eq!(frame["steering"].text(), "accepted");
            assert_eq!(frame["steer_at"].number::<usize>(), Some(text.len()));
            assert_eq!(frame["steer_row"].number::<usize>(), Some(401));
        }
    }
    #[test]
    fn summaries_and_remarks_cannot_grow_across_a_live_message() {
        let (mut slot, mut out) = steering_slot();
        out.event(Event::Remark("İlk".into()));
        out.state().progress.summary_delta("a", "Önce");
        out.steering(Steering::Accepted);
        out.state().progress.summary_delta("b", "Sonra");
        out.refresh();
        out.event(Event::Remark("İkinci".into()));
        let data = slot.poll(0, Some((0, Steps::Full))).unwrap();
        let frame = crate::json::parse(data.as_bytes()).unwrap();
        assert_eq!(frame["steer_row"].number::<usize>(), Some(2));
        let pieces = frame["entries"].items();
        assert_eq!(pieces.len(), 4);
        assert_eq!(pieces[0]["remark"].text(), "İlk");
        assert_eq!(pieces[1]["thought"].text(), "Önce");
        assert_eq!(pieces[2]["thought"].text(), "Sonra");
        assert_eq!(pieces[3]["remark"].text(), "İkinci");
    }
    #[test]
    fn a_receipt_includes_the_byte_and_row_boundaries_of_its_message() {
        let (mut slot, mut out) = steering_slot();
        out.push("İlk");
        out.event(Event::Plan(vec!["Başla".into()]));
        out.steering(Steering::Accepted);
        out.push("Son");
        let data = slot.poll(0, None).unwrap();
        let frame = crate::json::parse(data.as_bytes()).unwrap();
        assert_eq!(frame["steer_at"].number::<usize>(), Some("İlk".len()));
        assert_eq!(frame["steer_row"].number::<usize>(), Some(1));
    }
    #[test]
    fn acp_ready_preserves_the_receipt_and_never_confirms_the_next_direction() {
        let (mut slot, mut out) = steering_slot();
        out.steering(Steering::Accepted);
        out.steering(Steering::Ready);
        check_steering(&mut slot, 1, "accepted");
        check_steering(&mut slot, 1, "accepted");
        assert!(slot.steer("Yinelenen", 0).is_err());
        slot.steer("İkinci", 1).unwrap();
        assert_eq!(out.take_direction().as_deref(), Some("İkinci"));
        out.steering(Steering::Ready);
        check_steering(&mut slot, 2, "");
        assert!(slot.steer("Erken", 2).is_err());
        out.steering(Steering::Accepted);
        check_steering(&mut slot, 2, "accepted");
    }
    #[test]
    fn unconfirmed_is_reported_before_a_retry_is_offered() {
        let (mut slot, mut out) = steering_slot();
        out.steering(Steering::Unconfirmed);
        out.steering(Steering::Ready);
        assert!(slot.steer("Erken", 1).is_err());
        check_steering(&mut slot, 1, "unknown");
        check_steering(&mut slot, 1, "ready");
        slot.steer("İkinci", 1).unwrap();
        assert_eq!(out.take_direction().as_deref(), Some("İkinci"));
        out.steering(Steering::Unconfirmed);
        check_steering(&mut slot, 2, "unknown");
        check_steering(&mut slot, 2, "unknown");
        assert!(slot.steer("Erken", 2).is_err());
        out.steering(Steering::Ready);
        check_steering(&mut slot, 2, "ready");
    }

    #[test]
    fn a_client_steers_both_and_picks_a_mode_for_claude_only() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut out = output(provider);
            out.steering(crate::stream::Steering::Ready);
            let told = out.progress.lock().unwrap().steering.is_some();
            assert!(told);
            assert_eq!(out.take_mode(), None);
            let mut slot = Slot::new(Chat::new(provider, None).unwrap());
            slot.progress = out.progress.clone();
            assert!(slot.pick("ask").is_err(), "nothing runs");
            out.progress.lock().unwrap().active = true;
            assert!(slot.pick("bypassPermissions").is_err());
            let picks = slot.pick("ask").is_ok();
            assert_eq!(picks, provider == Provider::Claude);
            assert_eq!(out.take_mode(), picks.then_some(Mode::Ask));
            assert_eq!(out.take_mode(), None);
            assert!(!slot.poll(0, None).unwrap().contains(r#""mode":""#));
            out.event(Event::Mode(None));
            assert!(slot.poll(0, None).unwrap().contains(r#""mode":"?""#));
        }
    }
}
