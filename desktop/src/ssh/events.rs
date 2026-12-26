use super::{steps::Said, *};
use crate::{
    app::{Doc, bottom},
    turn::Phase,
    worker::{Message, Output, PATIENCE, Request as Permit, Wire},
};
use huddlemux_core::{
    failure::{Failure, Kind},
    model::safe,
    remote::Reply,
    stream::{Event, OptionList, Settings, Tool},
};
use iced::widget::text_editor::{Action, Content, Motion};
use std::time::Duration;

// A terminal watch can advance the tab's turn while a project grant is in flight.
// Compare only acknowledgements on this connection, never unrelated poll sequences.
fn apply_grant(last: &mut u64, write: &mut bool, seq: u64, reply: &Value) {
    if seq > *last {
        *last = seq;
        *write = reply["write"] == true;
    }
}

const OPEN: &str = "Bu sohbet orada Huddlemux’un terminal uygulamasında açık. Mesaj kutusunun üstündeki “Burada devam et” ile buraya alabilirsin. Taslağın duruyor.";
const UNSHOWN: &str = "Uzak bilgisayardan gelen bir istek burada gösterilemedi ve reddedilecek. İki bilgisayarda da Huddlemux’u güncelleyip yeniden dene.";
const QUEUE_CHANGED: &str =
    "Uzak sıra değişti. Eşleşmeyen mesaj ve ekleri taslağa döndü. Göndermeden önce kontrol et.";

fn wire(req: Request) -> Value {
    serde_json::from_str(&req.encode()).expect("core request")
}
/// Asks what became of the tasks on the computer of a chat.
pub(super) fn refresh(t: &Tab) -> Value {
    let bin = t.chat.connection.provider().bin();
    json!({"op":"work","action":"refresh","provider":bin,"tab":t.id,"turn":t.turn})
}
pub(super) fn option(v: &Value) -> OptionList {
    OptionList {
        id: get(v, "id"),
        label: get(v, "label"),
        current: get(v, "current"),
        method: get(v, "method"),
        items: items(&v["items"])
            .iter()
            .filter_map(|x| Some((clean(x[0].as_str()?), clean(x[1].as_str()?))))
            .collect(),
    }
}
pub(super) fn settings_from_value(v: &Value) -> Option<Settings> {
    if !v.is_object() {
        return None;
    }
    let s = Settings {
        model: option(&v["model"]),
        mode: option(&v["mode"]),
        effort: option(&v["effort"]),
    };
    let any = !s.model.items.is_empty() || !s.mode.items.is_empty() || !s.effort.items.is_empty();
    any.then_some(s)
}
pub(super) fn reply(v: &Value) -> Result<Reply, String> {
    Reply::decode(v.to_string().as_bytes())
}
/// The SSH extensions are decoded directly from the original Value. Avoid
/// serializing and parsing the full tool log and queued attachments a second time.
fn history_reply(v: &Value) -> Result<Reply, String> {
    let Some(fields) = v.as_object() else {
        return reply(v);
    };
    let core: std::collections::BTreeMap<_, _> = fields
        .iter()
        .filter(|(key, _)| !matches!(key.as_str(), "entries" | "queue"))
        .collect();
    Reply::decode(&serde_json::to_vec(&core).map_err(|e| e.to_string())?)
}
fn notice(t: &mut Tab, value: Output) {
    t.receive(Wire {
        id: t.id,
        turn: t.turn,
        #[cfg(feature = "visual-test")]
        arrived: Instant::now(),
        value,
    })
}
/// What an agents frame reports, without the local receive times, so a
/// frame re-sent by every poll is not mistaken for progress.
type AgentState = (
    u64,
    huddlemux_core::agents::Status,
    Option<u64>,
    Option<u64>,
);
fn agent_state(rows: &[huddlemux_core::agents::Agent]) -> Vec<(AgentState, Option<&String>)> {
    rows.iter()
        .map(|r| ((r.number, r.status, r.tokens, r.tools), r.history.back()))
        .collect()
}
fn agents(t: &mut Tab, v: &Value) {
    if let Some(d) = t.docs.last_mut()
        && let Some(a) = d.attempt.as_mut()
        && a.id == t.turn
        && let Some(rows) = follow::crew(v)
    {
        if a.end.is_none() && agent_state(&a.agents) != agent_state(&rows) {
            a.heard();
        }
        d.agents(rows)
    }
}
fn lost(t: &mut Tab) {
    t.leave_terminal();
    if let Some(s) = &mut t.ssh {
        s.accepted_entry = None;
        s.follow.unsure()
    }
    t.limits_known = true;
    t.limits.clear();
    t.state.context = None;
    t.state.capacity = None;
    t.state.measured = None;
    t.state.phase.clear();
    t.state.note.clear();
    t.state.summary.clear();
    t.state.thinking = false;
    t.followups.halt();
    t.followups.pending = None;
    t.followups.submitted.clear();
    t.followups.restored.clear();
    t.followups.typing.clear();
    t.followups.pending_pictures.clear();
    t.followups.ready = false;
    t.followups.later = None;
    if !t.busy
        && t.ssh.as_ref().is_some_and(|s| s.live_turn != 0)
        && let Some(a) = t.attempt()
    {
        a.end = Some(Instant::now());
        a.status = Phase::Interrupted;
    }
    if let Some(a) = t.docs.last_mut().and_then(|d| d.attempt.as_mut()) {
        for agent in &mut a.agents {
            agent.lost()
        }
    }
}
fn fail(t: &mut Tab, reason: &str, uncertain: bool) {
    lost(t);
    t.loading = false;
    if let Some(s) = &mut t.ssh {
        s.polling = false;
        s.cache_pending = false;
        s.tokens.clear();
        s.uncertain |= uncertain && t.busy;
    }
    if t.busy {
        let response = t.response;
        notice(
            t,
            Output::Notice(Event::Failure(Failure::of(if uncertain {
                Kind::Interrupted
            } else {
                Kind::Unknown
            }))),
        );
        notice(
            t,
            Output::Done(Box::new(t.chat.clone()), Err(String::new())),
        );
        // The host may still be running the turn: the dropped link is not
        // its end, so the turn gets no end clock.
        if uncertain
            && let Some(a) = response
                .and_then(|i| t.docs.get_mut(i))
                .and_then(|d| d.attempt.as_mut())
        {
            a.ended = None
        }
    }
    t.error = reason.into()
}
fn history(t: &mut Tab, r: Reply, older: bool) {
    let ssh = t.ssh.as_mut().unwrap();
    t.loading = false;
    ssh.before = r.older;
    t.end = (!ssh.before.is_empty()).then_some(0);
    if !r.notice.is_empty() && t.notice != QUEUE_CHANGED {
        t.notice = r.notice
    }
    let page = t.turns_there();
    let page = page.unwrap_or_else(|| r.messages.into_iter().map(Doc::from_message).collect());
    if page.is_empty() && !t.docs.is_empty() {
        return;
    }
    let previous = std::mem::take(&mut t.docs);
    t.heights.clear();
    for d in page {
        t.add_doc(d)
    }
    if older {
        t.markdown_window.start += t.docs.len();
        t.markdown_window.end += t.docs.len();
        t.response = t.response.map(|i| i + t.docs.len());
        for d in previous {
            t.add_doc(d)
        }
    }
}
fn unconfirmed_direction(t: &mut Tab) {
    let f = &mut t.followups;
    f.finish_steering();
    // A pending AddLive is not in the local queue yet. Keep the pause even
    // if that queue is empty and a later poll already reports "ready".
    if matches!(f.pending, Some(crate::follow::Action::AddLive)) {
        f.queue.paused = true;
    }
    if let Some(why) = t.unsure() {
        t.error = why.into();
    }
}
fn update(t: &mut Tab, v: &Value) -> Result<(), String> {
    let r = reply(&v["reply"])?;
    let s = t.ssh.as_mut().unwrap();
    if s.revision != r.revision {
        return Ok(());
    }
    if !t.busy {
        agents(t, v);
        return Ok(());
    }
    if s.offset + r.delta.len() != r.offset {
        return Err("SSH yanıt sırası değişti. Geçmişi kontrol et.".into());
    }
    s.offset = r.offset;
    s.changed = number(v, "changed") as usize;
    let id = get(v, "session");
    if safe_id(&id) {
        if t.chat.id.as_ref().is_some_and(|old| *old != id) {
            return Err("Uzak oturum kimliği değişti.".into());
        }
        (t.chat.id, t.chat.fork) = (Some(id), None);
    }
    let mut receipt = None;
    let serial = number(v, "steer_serial");
    // Stop may cross an earlier receipt. Honor that exact receipt, but never
    // start a new direction while stopping.
    let received =
        serial == s.steer_serial && t.followups.direction.is_some() && v["steering"] == "accepted";
    if serial >= s.steer_serial && (!t.cancelled || received) {
        let skipped = serial > s.steer_serial && t.followups.direction.is_some();
        s.steer_serial = serial;
        let f = &mut t.followups;
        // The bridge leaves the status empty until the provider acknowledges it.
        // The next direction may be staged in the meantime.
        if skipped || v["steering"] == "unknown" {
            unconfirmed_direction(t);
        } else {
            if f.direction.is_none() {
                f.can_steer = matches!(v["steering"].as_str(), Some("ready" | "accepted"));
            }
            if v["steering"] == "accepted"
                && let Some(text) = f.direction.take()
            {
                s.delivery.accepted();
                s.accepted_entry = f.steered_id();
                // Older hosts do not supply positions and keep the original order.
                let at = number(v, "steer_at") as usize;
                receipt = Some((at, number(v, "steer_row"), text));
            }
        }
    }
    if let Some(name) = v["mode"].as_str() {
        t.mode_told(huddlemux_core::mode::Mode::picked(name))
    }
    let s = t.ssh.as_mut().unwrap();
    let active = items(&v["permits"]);
    let mut requests = vec![];
    s.tokens
        .retain(|_, tok| active.iter().any(|p| p["token"] == *tok));
    t.pending.retain(|p| s.tokens.contains_key(&p.key));
    if !t.cancelled {
        for p in active {
            let token = get(p, "token");
            if token.len() != 24 || s.tokens.values().any(|x| x == &token) {
                continue;
            }
            s.serial += 1;
            s.tokens.insert(s.serial, token);
            // The host turns it down when its time is over.
            match ask::read(p) {
                Some(ask) => requests.push(Permit::of(t.id, t.turn, s.serial, ask, Some(PATIENCE))),
                None => t.error = UNSHOWN.into(),
            }
        }
    }
    if s.told != r.notice {
        s.told.clone_from(&r.notice);
        if !r.notice.is_empty() {
            t.notice.clone_from(&r.notice)
        }
    }
    let o = &v["options"];
    t.options_ready = o.is_object() && !r.active;
    t.options = Settings {
        model: option(&o["model"]),
        mode: option(&o["mode"]),
        effort: option(&o["effort"]),
    };
    if !t.options.model.current.is_empty() {
        t.chat.model = Some(t.options.model.current.clone())
    }
    let mut said = Said {
        text: &r.delta,
        at: r.offset - r.delta.len(),
        receipt,
    };
    metrics(t, v, &mut said);
    said.show_receipt(t);
    t.marked_there(v);
    if !said.text.is_empty() {
        notice(t, Output::Delta(said.text.into()))
    }
    for request in requests {
        notice(t, Output::Ask(request))
    }
    let waiting = !t.pending.is_empty();
    if let Some(a) = t.attempt() {
        if waiting {
            a.status = Phase::Approval
        } else if a.status == Phase::Approval {
            // The permit was answered here or on the host; SSH sends no Withdraw.
            a.status = Phase::Running;
            a.heard();
        }
    }
    t.steps_told(v, !r.active);
    if r.active {
        return Ok(());
    }
    let why = match v["refused"] == true {
        true => r.notice.clone(),
        false => String::new(),
    };
    if v["commands"].is_array() {
        let list = v["commands"].to_string();
        t.commands = huddlemux_core::remote::bridge::commands::read(&list)
    }
    // The bridge can replay a short history with a load request. An options
    // refresh must not replace older pages already open in this window.
    if !r.messages.is_empty()
        && t.response.is_none()
        && !matches!(t.order, Some(Command::Open(false)))
    {
        history(t, r, false)
    }
    let code = get(v, "failure");
    if !code.is_empty() {
        let mut f = Failure::from_code(&code);
        // An older host does not send it.
        f.number = v["failure_number"].as_i64().filter(|&n| n != 0);
        f.retry_after = v["retry"].as_u64();
        notice(t, Output::Notice(Event::Failure(f)))
    }
    notice(
        t,
        Output::Done(
            Box::new(t.chat.clone()),
            if code.is_empty() { Ok(()) } else { Err(why) },
        ),
    );
    if let Some(s) = &mut t.ssh {
        s.delivery.finished();
    }
    if t.followups.pending.is_some() {
        t.followups.ready = false;
    }
    if v["locked"] == true {
        t.error = "Öbür pencere bu sohbeti bırakmadı. Orada yanıt sürüyorsa bitince yeniden gönder, sürmüyorsa oradaki Huddlemux’u güncelle.".into()
    }
    Ok(())
}
fn metrics(t: &mut Tab, v: &Value, said: &mut Said<'_>) {
    let mut hud = t.state.clone();
    let model = get(v, "model");
    if !model.is_empty() && hud.model != model {
        hud.model = model;
        hud.context = None;
        hud.capacity = None;
        hud.measured = None;
    }
    if let Some(x) = v.get("context") {
        hud.context = x["used"].as_u64();
        hud.capacity = x["size"].as_u64().filter(|&n| n > 0);
        hud.measured = x["at"].as_i64().filter(|&n| n > 0);
        hud.estimated = x["estimated"] == true;
    }
    if let Some(st) = v.get("stats").filter(|s| s.is_object()) {
        let total = st["total"].as_u64().unwrap_or(0);
        if total > 0 {
            hud.stats = huddlemux_core::index::Stats {
                tokens: huddlemux_core::model::Tokens {
                    input: st["in"].as_u64().unwrap_or(0),
                    output: st["out"].as_u64().unwrap_or(0),
                    read: st["read"].as_u64().unwrap_or(0),
                    write: st["write"].as_u64().unwrap_or(0),
                    total,
                },
                usd: st["usd"].as_f64().unwrap_or(0.),
                unpriced: st["unpriced"] == true,
                ..Default::default()
            };
        }
    }
    let cards = items(&v["limits"])
        .iter()
        .take(32)
        .filter_map(|x| {
            huddlemux_core::allowance::Card::decode(&huddlemux_core::json::parse(
                x.to_string().as_bytes(),
            )?)
        })
        .filter(|c| c.provider == t.chat.connection.provider())
        .collect::<Vec<_>>();
    if v["limits"].is_array() || v.get("limits").is_some_and(Value::is_null) {
        t.limits_known = true;
        t.limits = cards;
    }
    let now = huddlemux_core::time::now();
    for c in &mut t.limits {
        c.windows.retain(|w| !w.stale(c.at, now))
    }
    t.limits.retain(|c| !c.windows.is_empty());
    if v.get("summary").is_some() {
        hud.summary = safe(v["summary"].as_str().unwrap_or(""));
    }
    if v.get("phase").is_some() {
        hud.phase = get(v, "phase");
    }
    if v.get("note").is_some() {
        hud.note = get(v, "note");
    }
    if v.get("thinking").is_some() {
        hud.thinking = v["thinking"] == true;
    }
    (hud.apart, hud.cut) = (t.tells_apart(v), None);
    // A moved counter is a provider event (command output, reasoning), so
    // Snapshot::progressed counts it; an older host does not send one.
    let counter = v["events"].as_u64();
    if let Some(n) = counter {
        hud.events = n;
    }
    if let Some(s) = t.ssh.as_mut() {
        s.event_counter = counter.is_some();
    }
    agents(t, v);
    // The plan comes first: the note can be one of its steps.
    let plan = items(&v["plan"])
        .iter()
        .filter_map(Value::as_str)
        .map(clean)
        .collect();
    // Among the steps it comes as it is, and here without the rows that may hold a secret.
    if v.get("plan").is_some() && !v["entries"].is_array() {
        t.apply_output(Output::Notice(Event::Plan(plan)));
    }
    t.apply_output(Output::Hud(Box::new(hud)));
    if t.steps_run(v, said) {
        return;
    }
    for x in items(&v["tools"]) {
        let tool = Tool {
            id: get(x, "id"),
            kind: get(x, "kind"),
            status: get(x, "status"),
            patch: safe(x["patch"].as_str().unwrap_or("")),
            exit: x["exit"].as_i64(),
            duration: x["duration"].as_u64(),
            detail: huddlemux_core::agents::public(&get(x, "detail")),
            ..Default::default()
        };
        if !t.tools.contains(&tool) {
            t.apply_output(Output::Notice(Event::Tool(tool)))
        }
    }
}
fn watch(t: &mut Tab, v: &Value) {
    let s = t.ssh.as_mut().unwrap();
    if v["closed"] == true {
        s.released = true;
        lost(t);
        return;
    }
    let prompt = safe(v["prompt"].as_str().unwrap_or(""));
    let delta = safe(v["delta"].as_str().unwrap_or(""));
    let first = s.live_turn != number(v, "turn");
    s.live_turn = number(v, "turn");
    let end = number(v, "offset") as usize;
    s.offset = end;
    // What is left of the steps comes with the next answers, and belongs to this turn.
    let done = v["done"] == true && v["left"] != true;
    if first {
        t.steps_begin();
        if v["done"] == true
            && t.docs
                .iter()
                .rev()
                .find(|d| d.user)
                .is_some_and(|d| d.raw == prompt)
            && t.docs.last().is_some_and(|d| !d.user)
        {
            metrics(t, v, &mut Said::none());
            t.steps_told(v, false);
            return;
        }
        t.told_anew(&prompt, v);
        let draft = std::mem::take(&mut t.draft);
        t.turn += 1;
        let input = t
            .docs
            .last()
            .filter(|d| d.user && d.raw == prompt)
            .map(|_| t.turn);
        // The watch may attach in the middle of the turn: no send time.
        t.begin_turn(prompt.into(), input, None);
        t.draft = draft;
    }
    let mut said = Said {
        text: &delta,
        at: end.saturating_sub(delta.len()),
        receipt: None,
    };
    metrics(t, v, &mut said);
    t.steps_told(v, false);
    let away = !t.follow;
    if done && let Some(a) = t.attempt() {
        a.end = Some(Instant::now());
        a.held = away;
        // The host keeps sending a finished turn's frame: only a turn seen
        // running has an observed end, the first frame says nothing of when.
        if !first {
            a.ended = Some(huddlemux_core::time::now());
        }
        a.status = if v["ok"] == true {
            Phase::Complete
        } else {
            Phase::Interrupted
        };
    }
    if !said.text.is_empty()
        && let Some(d) = t.docs.last_mut().filter(|d| !d.user)
    {
        d.append(said.text)
    }
}
impl App {
    pub fn ssh_unsupported(&mut self) -> Task<Msg> {
        self.menu = None;
        self.tab().error =
            "Bu komut uzak sohbette çalışmaz. Uzak bilgisayarın terminalinde kullan.".into();
        Task::none()
    }
    pub fn ssh_route(&mut self, msg: &Msg) -> Option<Task<Msg>> {
        let t = self.current();
        let s = t.ssh.as_ref()?;
        let id = t.id;
        Some(match msg {
            Msg::New(c) => self.ssh_new(*c),
            Msg::Switch(c) if c.api() => self.ssh_unsupported(),
            Msg::ActionText(value) => {
                let space = s.space.clone();
                if let Some(l) = self.ssh.links.get_mut(&space) {
                    l.input.clone_from(value)
                }
                Task::none()
            }
            Msg::RunAction(cmd) => self.ssh_command(format!("{} {}", cmd, self.ssh_link()?.input)),
            Msg::Decide(id, k, yes) => self.ssh_resolve(*id, *k, *yes),
            Msg::Jump(scope, file, line, hunk) => self.ssh_work(
                json!({"action":"jump","scope":scope,"file":file,"line":line,"hunk":hunk}),
                true,
            ),
            Msg::Tasks if !self.tasks => {
                self.tasks = true;
                if self.ssh_writable() {
                    self.ssh_command("/agents".into())
                } else {
                    Task::none()
                }
            }
            Msg::Choose
            | Msg::Project(_)
            | Msg::Open(_)
            | Msg::Probe(..)
            | Msg::PickPath(_)
            | Msg::ShowPath(_)
            | Msg::CheckAll
            | Msg::Repair => self.ssh_unsupported(),
            Msg::Rescan(_) => Task::none(),
            Msg::Refresh => self.ssh_event(Ui::Refresh),
            Msg::Cancel if t.brings() => {
                let t = self.tab();
                if let Some((entry, pictures)) = t.ssh.as_mut()?.cancel_bringing() {
                    t.followups.put_back(entry, pictures);
                }
                focus()
            }
            Msg::Cancel if self.page == Page::Chat && t.busy => {
                let (key, rev, starting) = (s.key, s.revision, s.starting);
                let t = self.tab();
                t.cancelled = true;
                t.pending.clear();
                t.notice = crate::app::STOPPING.into();
                if starting {
                    Task::none()
                } else {
                    self.ssh_request(id, Op::Cancel, wire(Request::Cancel(key, rev)))
                }
            }
            Msg::Close(x) if *x == 0 || *x == id => {
                if t.busy {
                    self.tab().notice = "Önce uzak bilgisayarda süren görevi durdur.".into();
                    return Some(Task::none());
                }
                let release = if s.key != 0 {
                    self.ssh_request(id, Op::Release, json!({"op":"release"}))
                } else {
                    Task::none()
                };
                let space = s.space.clone();
                let conn = t.chat.connection;
                let next = self
                    .tabs
                    .iter()
                    .rev()
                    .find(|v| v.id != id && v.ssh.as_ref().is_some_and(|v| v.space == space))
                    .map(|t| t.id)
                    .unwrap_or_else(|| self.ssh_tab(&space, conn, None));
                self.tabs.retain(|v| v.id != id);
                self.active = self.tabs.iter().position(|v| v.id == next).unwrap();
                Task::batch([release, self.activate()])
            }
            _ => return None,
        })
    }
    pub fn ssh_pick(&mut self, k: String, v: String) -> Task<Msg> {
        let t = self.tab();
        let mut next = t.chat.clone();
        let result = if k == "model" {
            next.effort = None;
            next.select(Some(v), None)
        } else {
            next.select(None, Some(v))
        };
        if let Err(e) = result {
            t.error = e
        } else {
            if next.model != t.chat.model {
                t.state.model.clear();
                t.state.capacity = None;
                t.state.context = None;
                t.state.measured = None;
                t.state.estimated = false;
            }
            t.chat = next;
            t.state.effort.clear()
        }
        focus()
    }
    pub fn ssh_subscription(&self) -> Option<iced::Subscription<Msg>> {
        let mut interval = 1000;
        let mut need = false;
        for t in &self.tabs {
            if let Some(s) = &t.ssh {
                if !s.lost {
                    need = true;
                    if t.busy || (!s.terminal.is_empty() && !s.released) {
                        interval = 120;
                        break;
                    }
                } else if !self.ssh.testing
                    && self.ssh.error.is_empty()
                    && let Some(link) = self.ssh.links.get(&s.space)
                    && !self.ssh.disconnected.contains(&link.profile.id())
                    && self
                        .ssh
                        .auto_retries
                        .get(&link.profile.id())
                        .is_none_or(|(tries, _)| *tries < 3)
                {
                    need = true;
                }
            }
        }
        need.then(|| iced::time::every(Duration::from_millis(interval)).map(|_| message(Ui::Pulse)))
    }
    pub(crate) fn cached_acp_options(
        &self,
        conn: Connection,
        space: Option<&str>,
        current_model: Option<&str>,
    ) -> Option<Settings> {
        let profile = conn.profile()?;
        let mut s = match space {
            Some(space) => {
                let link = self.ssh.links.get(space)?;
                let p = items(&link.providers)
                    .iter()
                    .find(|p| p["bin"] == conn.provider().bin())?;
                settings_from_value(&p["options"])?
            }
            None => {
                if cfg!(test) {
                    return None;
                }
                let own = huddlemux_core::system::own().ok()?;
                huddlemux_core::registry::load_options(&own, profile)?
            }
        };
        if let Some(m) = current_model.filter(|m| !m.is_empty()) {
            if m != s.model.current {
                s.effort = OptionList::default();
            }
            s.model.current = m.to_owned();
        }
        Some(s)
    }
    pub fn ssh_read(&mut self, id: u64, older: bool) -> Task<Msg> {
        let look = steps::Look::of(&self.prefs);
        let steps_word = look.word().to_owned();
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(s) = &t.ssh else { return Task::none() };
        if t.busy || t.loading || s.key == 0 || s.lost || (older && s.before.is_empty()) {
            return Task::none();
        }
        if !older && s.cache_pending {
            return Task::none();
        }
        let mut had_cache = false;
        if !older
            && t.docs.is_empty()
            && let Some(session) = t.chat.id.as_deref()
            && let Some((stamp, cached_v)) = crate::fast_cache::load_story(
                &s.space,
                t.chat.connection.provider().bin(),
                session,
                &steps_word,
            )
            && let Ok(r) = history_reply(&cached_v)
        {
            t.reads_steps(false);
            if let Ok(first) = t.takes_page(cached_v, &r.older) {
                t.begin_far(&first);
                history(t, r, false);
                if let Some(s) = &mut t.ssh {
                    s.cached_stamp.clone_from(&stamp);
                }
                had_cache = true;
            }
        }
        if !older && let Some(s) = &mut t.ssh {
            if !had_cache && s.cache_look != Some(look) {
                s.cached_stamp.clear();
            }
            s.cache_look = Some(look);
            s.cache_pending = had_cache;
        }
        // The cached transcript remains visible, but a new turn must not
        // supersede the read and strand the cache in a pending state.
        t.loading = true;
        t.reads_steps(older);
        let Some(s) = &t.ssh else { return Task::none() };
        let req = Request::Read(
            s.key,
            if older {
                s.before.clone()
            } else {
                String::new()
            },
        );
        let mut req = wire(req);
        req["follow"] = json!(!older);
        if !older && !s.cached_stamp.is_empty() {
            req["stamp"] = json!(s.cached_stamp);
        }
        self.ssh_request(id, Op::Read(older), req)
    }
    pub fn ssh_dispatch(&mut self, cmd: Command, retry: Option<u64>) -> Task<Msg> {
        let t = self.current();
        let Some(s) = &t.ssh else { return Task::none() };
        if t.occupied() || t.brings() && matches!(cmd, Command::Send(_)) {
            return Task::none();
        }
        if let Some(why) = self.no_copy_there() {
            self.tab().error = why.into();
            return Task::none();
        }
        if !self.ssh_writable() {
            let open = !s.terminal.is_empty() && !s.released;
            self.tab().error = match self.only_read() {
                true => format!("{READS}. Taslağın duruyor."),
                // Two programs of Ortak never write in one chat.
                false if open => OPEN.into(),
                false => {
                    "Bağlantıyı, proje iznini ve sohbetin durumunu kontrol et. Taslağın duruyor."
                        .into()
                }
            };
            return Task::none();
        }
        if s.asks() {
            self.wait_for_git(&cmd, retry);
            return Task::none();
        }
        let mut req = match &cmd {
            Command::Open(_) => wire(Request::Load(s.key, s.revision)),
            Command::Configure(k, v) => json!({"op":"configure","kind":k,"value":v}),
            Command::Send(Message { text, .. }) => {
                let body = t
                    .carry
                    .as_ref()
                    .map_or_else(|| text.clone(), |c| format!("{}{text}", c.prefix));
                if body.trim().is_empty()
                    || body.len() > t.carry.as_ref().map_or(96 * 1024, |c| c.limit)
                {
                    self.tab().error = "Mesaj ve geçmiş aktarım sınırını aştı.".into();
                    return Task::none();
                }
                wire(Request::Send(s.key, s.revision, body))
            }
            // Only the worker of this computer tells that an assistant speaks.
            Command::Listen => return Task::none(),
        };
        if matches!(cmd, Command::Send(_))
            && let Some(limit) = self.prefs.agent_limits.get(t.chat.connection, true)
        {
            let key = huddlemux_core::remote::bridge::SUBAGENT_LIMIT;
            if !self.ssh_link().is_some_and(|l| l.knows(key)) {
                self.tab().error = "Alt ajan sınırı için uzak bilgisayarda Huddlemux’u güncelle veya Ayarlar → Sohbet’te SSH sınırını temizle. Mesaj gönderilmedi.".into();
                return Task::none();
            }
            req[key] = json!(limit);
        }
        if self.files_first(&cmd) {
            return self.bring_files(cmd, retry);
        }
        if !s.files.is_empty() {
            req["files"] = json!(s.files)
        }
        req["model"] = json!(t.chat.model.as_deref().unwrap_or("auto"));
        if !s.taken.is_empty() {
            req["take"] = json!(true)
        }
        if let Some(entry) = s.claim {
            req["entry"] = json!(entry);
            req["version"] = json!(s.queue_version);
            req["session"] = json!(t.chat.id);
        }
        req["effort"] = json!(t.chat.effort.as_deref().unwrap_or("auto"));
        if t.governed() && matches!(cmd, Command::Send(_)) {
            req["mode"] = json!(t.rights.mode.name());
            req["plan"] = json!(t.rights.plan)
        }
        let track = matches!(cmd, Command::Send(_))
            && self.ssh_link().is_some_and(|l| l.knows("delivery-v1"));
        let persistent = self.ssh_link().is_some_and(|l| l.knows("persistent-v1"));
        let t = self.tab();
        if track && let Err(e) = t.ssh.as_mut().unwrap().delivery.issue(&mut req, persistent) {
            t.error = e;
            return Task::none();
        }
        t.order = match &cmd {
            Command::Open(history) => Some(Command::Open(*history)),
            _ => None,
        };
        if matches!(cmd, Command::Send(_)) {
            t.arm()
        }
        t.leave_terminal();
        t.steps_begin();
        let s = t.ssh.as_mut().unwrap();
        // Keep attachments and the original text before a reconnect can replace
        // the visible history. Claimed messages already belong to the host queue.
        if track
            && s.claim.is_none()
            && let Command::Send(message) = &cmd
        {
            s.delivery.recover = Some(message.clone());
        }
        s.follow.step_back();
        s.offset = 0;
        s.starting = true;
        s.unsure = false;
        s.steer_serial = 0;
        s.accepted_entry = None;
        s.changed = 0;
        s.polling = true;
        s.uncertain = false;
        s.tokens.clear();
        t.turn += 1;
        t.busy = true;
        t.cancelled = false;
        t.start = Some(Instant::now());
        t.error.clear();
        t.notice.clear();
        t.state.summary.clear();
        t.state.note.clear();
        t.state.phase.clear();
        t.state.thinking = false;
        if let Command::Send(message) = cmd {
            if t.docs.is_empty() {
                t.title = huddlemux_core::model::title(&message.text)
            }
            (t.spent, t.laid_aside) = (t.carry.take(), None);
            t.follow = true;
            t.begin_attempt(message, retry);
        }
        let id = t.id;
        let shown = self.follow_turn();
        Task::batch([self.ssh_request(id, Op::Run, req), shown])
    }
    /// The permission was given in this window, and only the connection is new.
    pub(super) fn ssh_grant_again(&self, space: &str) -> Task<Msg> {
        let there = |t: &&Tab| t.ssh.as_ref().is_some_and(|s| s.space == space);
        let tab = self.tabs.iter().find(there);
        let tab = tab.filter(|_| self.ssh.granted.contains(space));
        tab.map_or_else(Task::none, |t| {
            self.ssh_request(t.id, Op::Grant, json!({"op":"grant","write":true}))
        })
    }
    /// The chat is open in a terminal over there that rests, and would let go of it.
    pub(super) fn takes_over(&self) -> bool {
        let t = self.current();
        let there = |s: &Target| !s.terminal.is_empty() && !s.released && !s.lost;
        let knows = |l: &Link| l.write && l.knows(huddlemux_core::takeover::FEATURE);
        !t.busy && t.ssh.as_ref().is_some_and(there) && self.ssh_link().is_some_and(knows)
    }
    pub fn ssh_writable(&self) -> bool {
        self.ssh_link().is_some_and(|l| writable(self.current(), l))
    }
    pub(super) fn ssh_pulse(&mut self) -> Task<Msg> {
        // A chat that is followed is asked for with each pulse. It waits for the next one.
        let look = self.ssh_look_again();
        let mut queue = Vec::new();
        let mut reconnect_profile: Option<Profile> = None;
        for t in &mut self.tabs {
            let watched = t.shows_crew(t.turn);
            // The end of the turn is known, so the next one can be told.
            let over = t.open_attempt().is_none();
            let Some(s) = t.ssh.as_mut() else { continue };
            let closed = self.ssh.links.get(&s.space).is_none_or(|l| l.pipe.closed());
            if closed {
                let space = s.space.clone();
                if !s.lost {
                    s.lost = true;
                    t.approval = None;
                    fail(t, "", true);
                }
                if !cfg!(test)
                    && !self.ssh.testing
                    && self.ssh.error.is_empty()
                    && reconnect_profile.is_none()
                    && let Some(profile) = self.ssh.links.get(&space).map(|l| l.profile.clone())
                    && !self.ssh.disconnected.contains(&profile.id())
                {
                    let key = profile.id();
                    let entry = self
                        .ssh
                        .auto_retries
                        .entry(key)
                        .or_insert((0, Instant::now() - Duration::from_secs(60)));
                    let backoff = Duration::from_secs(match entry.0 {
                        0 => 2,
                        1 => 6,
                        _ => 15,
                    });
                    if entry.0 < 3 && entry.1.elapsed() >= backoff {
                        entry.0 += 1;
                        entry.1 = Instant::now();
                        reconnect_profile = Some(profile);
                    }
                }
                continue;
            }
            if s.lost {
                continue;
            }
            if self
                .ssh
                .links
                .get(&s.space)
                .is_some_and(|l| l.knows("delivery-v1"))
                && let Some(req) = s.delivery.due()
            {
                queue.push((t.id, Op::Receipt, req))
            }
            if s.polling || s.key == 0 || t.loading {
                continue;
            }
            if !s.terminal.is_empty() && !s.released {
                s.polling = true;
                let ask = json!({
                    "op":"watch","turn":s.live_turn,"terminal":s.terminal,"offset":s.offset,"over":over
                });
                queue.push((t.id, Op::Watch, ask))
            } else if t.busy
                || !watched
                    && t.docs
                        .last()
                        .and_then(|d| d.attempt.as_ref())
                        .is_some_and(|a| a.id == t.turn && a.agents.iter().any(|r| r.status.live()))
            {
                s.polling = true;
                queue.push((
                    t.id,
                    Op::Poll,
                    wire(Request::Poll(s.key, s.revision, s.offset)),
                ))
            }
        }
        let recovery = if let Some(profile) = reconnect_profile {
            let reconnect = self.ssh_test(Some(profile), true);
            let note = self.toast(Toast::new(
                "SSH bağlantısı koptu, otomatik yeniden bağlanılıyor…",
            ));
            Task::batch([reconnect, note])
        } else {
            Task::none()
        };
        if self.tasks
            && let Some(s) = &self.current().ssh
            && let Some(l) = self.ssh.links.get_mut(&s.space.clone())
            && l.write
            && !l.pipe.closed()
            && l.list.active > 0
            && l.last_check.elapsed() >= Duration::from_millis(450)
        {
            l.last_check = Instant::now();
            let t = self.current();
            queue.push((t.id, Op::RefreshJobs, refresh(t)))
        }
        let shown = Task::batch([self.ssh_late(), self.ssh_again()]);
        queue.extend(self.ssh_due());
        queue.extend(self.aide_due());
        let asked = queue
            .into_iter()
            .map(|(id, op, req)| self.ssh_request(id, op, req));
        Task::batch(asked.chain([shown, look, recovery]))
    }
    /// Asks the computers that had tasks which of them still run. Without the
    /// panel in view nobody has asked since.
    pub(crate) fn ssh_recount(&self) -> Task<Msg> {
        let busy = |l: &&Link| l.write && !l.pipe.closed() && l.list.active > 0;
        let spaces = self.ssh.links.iter().filter(|(_, l)| busy(l));
        let tabs = spaces.filter_map(|(space, _)| {
            let there = |t: &&Tab| t.ssh.as_ref().is_some_and(|s| s.space == *space);
            self.tabs.iter().find(there)
        });
        Task::batch(tabs.map(|t| self.ssh_request(t.id, Op::RefreshJobs, refresh(t))))
    }
    pub(crate) fn ssh_request(&self, id: u64, op: Op, mut req: Value) -> Task<Msg> {
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(s) = &t.ssh else { return Task::none() };
        let Some(link) = self.ssh.links.get(&s.space) else {
            return Task::none();
        };
        let (g, root, space, turn, pipe) = (
            link.generation,
            link.root.clone(),
            s.space.clone(),
            t.turn,
            link.pipe.clone(),
        );
        let fresh = op == Op::Run && s.key == 0 && t.chat.id.is_none();
        let bin = t.chat.connection.provider().bin();
        let mut new = json!({"op":"new","provider":bin,"project":root});
        t.names_origin(&mut new);
        req["project"] = json!(root);
        req["key"] = json!(s.key);
        req["revision"] = json!(s.revision);
        self.asks_steps(op, link, s, &mut req);
        if op == Op::Run
            && link.knows(huddlemux_core::persona::FEATURE)
            && let Some(own) = self.extra.persona.sent()
        {
            req[huddlemux_core::persona::FEATURE] = own
        }
        blocking(
            move || {
                if fresh {
                    let (_, new) = pipe.exchange(new)?;
                    req["key"] = new["key"].clone();
                }
                let (seq, mut v) = pipe.exchange(req.clone())?;
                if op == Op::Run {
                    v["_key"] = req["key"].clone()
                }
                Ok((seq, v))
            },
            move |r| message(Ui::Result(g, space.clone(), id, turn, op, r)),
        )
    }
    pub(super) fn ssh_reply(
        &mut self,
        g: u64,
        space: &str,
        id: u64,
        turn: u64,
        op: Op,
        result: Result<(u64, Value), String>,
    ) -> Task<Msg> {
        let on_git = self.git_seen();
        let Some(link) = self
            .ssh
            .links
            .get_mut(space)
            .filter(|l| l.generation == g && !l.pipe.closed())
        else {
            return self.ssh_pulse();
        };
        if op == Op::Grant
            && let Ok((seq, reply)) = &result
        {
            apply_grant(&mut link.grant_seq, &mut link.write, *seq, reply);
        }
        let front = self.tabs[self.active].id == id;
        let active = front && self.page == Page::Chat;
        let differs = front && on_git;
        let Some(t) = self.tabs.iter_mut().find(|t| {
            // A terminal there may have begun a turn since Git was asked about.
            t.id == id
                && (t.turn == turn || matches!(op, Op::Work(_) | Op::Ledger))
                && t.ssh.as_ref().is_some_and(|s| s.space == space && !s.lost)
        }) else {
            return Task::none();
        };
        let worked = t.busy;
        if op == Op::Receipt {
            let s = t.ssh.as_mut().unwrap();
            let mut restore = None;
            if let Ok((_, v)) = result {
                s.delivery.received(&v, t.busy);
                if s.delivery.for_run(&v) && !t.busy {
                    if matches!(v["delivery"].as_str(), Some("unknown" | "failed")) {
                        restore = s.delivery.recover.take();
                    } else if v["delivery"] != "accepted" {
                        restore = s.delivery.receipt_error(false);
                    }
                    if v["delivery"] == "accepted"
                        && v["provider"] == t.chat.connection.provider().bin()
                        && s.uncertain
                    {
                        let session = get(&v, "session");
                        if safe_id(&session)
                            && t.chat.id.as_ref().is_none_or(|prior| prior == &session)
                            && let Some(row) = link
                                .rows
                                .iter()
                                .find(|r| r["session"] == session && r["provider"] == v["provider"])
                        {
                            s.uncertain = false;
                            if s.key == 0 && number(row, "key") != 0 {
                                s.key = number(row, "key");
                                s.terminal = get(row, "terminal");
                                t.chat.id = Some(session);
                                return self.ssh_read(id, false);
                            }
                        }
                    }
                }
            } else {
                restore = s.delivery.receipt_error(t.busy);
            }
            if let Some(draft) = restore {
                t.comes_back(draft);
                t.notice = UNCONFIRMED.into();
            }
            return Task::none();
        }
        if op == Op::Follow {
            return self.ssh_seen(id, result.map(|(_, v)| v));
        }
        if op == Op::Ledger {
            self.ledger_told(id, result.map(|(_, v)| v));
            return Task::none();
        }
        if let Op::Aide(sheet) = op {
            self.aide_told(id, sheet, result.map(|(_, v)| v));
            return Task::none();
        }
        if op == Op::Queue {
            queue_reply(t, result.map(|(_, v)| v));
            if let Some((op, req)) = pump(t, link) {
                return self.ssh_request(id, op, req);
            }
            return Task::none();
        }
        // The answer was over already. The next message goes with the new mode.
        if op == Op::Mode {
            return Task::none();
        }
        if let Op::Steer(expected) = op {
            let s = t.ssh.as_mut().unwrap();
            if s.steer_serial != expected || t.followups.direction.is_none() {
                return Task::none();
            }
            s.delivery
                .acknowledged(result.as_ref().is_ok_and(|(_, v)| s.delivery.matches(v)));
            if let Err(e) = result {
                // A refused command has not advanced the host's serial.
                s.steer_serial = expected.saturating_sub(1);
                unconfirmed_direction(t);
                t.error = e;
            } else if !s.polling && s.key != 0 && t.busy && !t.cancelled && !t.loading {
                s.polling = true;
                let req = wire(Request::Poll(s.key, s.revision, s.offset));
                return self.ssh_request(id, Op::Poll, req);
            }
            return Task::none();
        }
        if op == Op::RefreshJobs {
            if let Ok((_, v)) = result
                && v["type"] == "tasks"
                && number(&v, "revision") > link.list.revision
            {
                link.list = work::tasks(&v)
            }
            return Task::none();
        }
        if let Op::Work(git) = op {
            let requested = std::mem::take(&mut t.ssh.as_mut().unwrap().working);
            if let Ok((_, v)) = &result
                && v["type"] == "tasks"
            {
                if number(v, "revision") >= link.list.revision {
                    let new = work::tasks(v);
                    let started =
                        new.briefs.first().map(|b| b.id) > link.list.briefs.first().map(|b| b.id);
                    link.list = new;
                    if started {
                        self.task_started()
                    }
                    if requested && active {
                        self.tasks = true;
                    }
                }
                return self.ssh_next(id);
            }
            if let Ok((_, v)) = &result
                && v["type"] == huddlemux_core::remote::bridge::work::NESTED
            {
                let told = self.far_nested(id, v);
                return Task::batch([told, self.ssh_next(id)]);
            }
            let result = result.and_then(|(_, v)| work::view(&v));
            let of = match git {
                true => crate::git::Of::Far,
                false => crate::git::Of::Chat,
            };
            let told = self.update(Msg::Worked(id, of, result));
            return Task::batch([told, self.ssh_next(id)]);
        }
        let (seq, v) = match result {
            Ok(res) => res,
            Err(e) => {
                if op == Op::Run && t.ssh.as_ref().unwrap().delivery.pending_send() {
                    let s = t.ssh.as_mut().unwrap();
                    s.starting = false;
                    s.delivery.acknowledged(false);
                }
                if matches!(op, Op::Run | Op::Read(false) | Op::Poll | Op::Watch) {
                    fail(t, &e, op == Op::Poll)
                } else {
                    t.loading &= op != Op::Read(true);
                    t.error = e
                }
                return Task::none();
            }
        };
        if op == Op::Read(false)
            && let Some(s) = t.ssh.as_mut()
        {
            s.cache_pending = false;
        }
        if matches!(op, Op::Run | Op::Read(_) | Op::Poll | Op::Watch)
            && t.ssh.as_ref().is_some_and(|s| seq <= s.seq)
        {
            return Task::none();
        }
        if matches!(op, Op::Read(false) | Op::Run) && link.queue && v.get("queue").is_some() {
            match restore_queue(t, &v["queue"], op == Op::Read(false)) {
                Ok(deferred) if op == Op::Read(false) => {
                    self.keep.defer_queue_edits(t, deferred);
                    self.keep.queue_read(t.id);
                }
                Ok(_) => {}
                Err(e) => {
                    t.followups.halt();
                    t.error = e;
                }
            }
        }
        let s = t.ssh.as_mut().unwrap();
        if matches!(op, Op::Run | Op::Read(_) | Op::Poll | Op::Watch) {
            s.seq = seq;
            s.polling = false;
        }
        if op == Op::Watch && s.terminal.is_empty() {
            // Asked before the chat was taken from there.
            return Task::none();
        }
        match op {
            Op::List => {
                link.rows = items(&v["sessions"]).to_vec();
                if t.busy {
                    return Task::none();
                }
                if let Some(r) = link.rows.iter().find(|r| number(r, "key") == s.key) {
                    let tag = get(r, "terminal");
                    if tag != s.taken {
                        s.taken.clear()
                    }
                    if !tag.is_empty() && tag != s.terminal && tag != s.taken {
                        s.live_turn = 0;
                        s.offset = 0;
                        s.terminal = tag;
                        s.released = false
                    }
                    if s.previous {
                        s.previous = false;
                        return self.ssh_read(id, false);
                    }
                }
            }
            Op::Grant => {
                t.error.clear();
                // An older host could not read the changes until now.
                let look = match differs {
                    true => self.far_again(),
                    false => Task::none(),
                };
                return Task::batch([look, self.let_go()]);
            }
            Op::Run => {
                s.key = number(&v, "_key");
                s.starting = false;
                if s.delivery.pending_send() {
                    s.delivery
                        .acknowledged(s.delivery.for_run(&v) && v["delivery"] == "received");
                }
                if s.key == 0 || number(&v, "revision") != s.revision + 1 {
                    fail(t, "Uzak sürüm değişti.", true);
                    return Task::none();
                }
                s.revision += 1;
                if t.cancelled {
                    let req = wire(Request::Cancel(s.key, s.revision));
                    return self.ssh_request(id, Op::Cancel, req);
                }
                return self.ssh_pulse();
            }
            Op::Read(older) => {
                if !older && v["unchanged"] == true {
                    t.loading = false;
                    t.follow_far(&v, &mut link.follow);
                    return Task::none();
                }
                match history_reply(&v) {
                    Ok(r) => {
                        let v = match t.takes_page(v, &r.older) {
                            Ok(first) => first,
                            Err(before) => return self.ssh_request(id, op, before),
                        };
                        let waited = t.waits_with();
                        let unsure = t.unconfirmed().filter(|_| !older);
                        t.begin_far(&v);
                        history(t, r, older);
                        t.wait_ends(waited);
                        t.sure_of(unsure);
                        if !older {
                            t.follow_far(&v, &mut link.follow);
                            // takes_page returns the first (newest) page. Only
                            // that page has the revalidation stamp, even when
                            // the start of a turn took several requests.
                            if let Some(s) = t.ssh.as_mut() {
                                let stamp = v["stamp"].as_str().unwrap_or_default();
                                s.cached_stamp.clear();
                                if !stamp.is_empty()
                                    && let Some(session) = &t.chat.id
                                {
                                    s.cached_stamp.push_str(stamp);
                                    let look = s.cache_look.unwrap_or(steps::Look::Names);
                                    crate::fast_cache::save_story(
                                        s.space.clone(),
                                        t.chat.connection.provider().bin().to_owned(),
                                        session.clone(),
                                        look.word().to_owned(),
                                        s.cached_stamp.clone(),
                                        v,
                                    );
                                }
                            }
                        }
                        let shown = t.stays_there();
                        if active && !t.follow {
                            return shown;
                        }
                    }
                    Err(e) => fail(t, &e, false),
                }
            }
            Op::Poll => {
                if let Err(e) = update(t, &v) {
                    fail(t, &e, true)
                } else if !t.pending.is_empty()
                    && writable(t, link)
                    && let keys = t.granted_tools()
                    && !keys.is_empty()
                {
                    let turn = t.turn;
                    return self.allow_tools(id, turn, keys);
                } else if let Some((op, req)) = pump(t, link) {
                    let scroll = if active && t.follow {
                        bottom()
                    } else {
                        Task::none()
                    };
                    let task = self.ssh_request(id, op, req);
                    if differs && worked && !self.current().busy {
                        return Task::batch([task, self.far_again()]);
                    }
                    return Task::batch([task, scroll]);
                }
            }
            Op::Watch => watch(t, &v),
            Op::Receipt
            | Op::RefreshJobs
            | Op::Steer(_)
            | Op::Queue
            | Op::Work(_)
            | Op::Release
            | Op::Follow
            | Op::Aide(_)
            | Op::Ledger
            | Op::Cancel
            | Op::Mode
            | Op::Decision => {
                return Task::none();
            }
        }
        if differs && worked && !t.busy {
            // What was done there has changed the files that are on the page.
            return self.far_again();
        }
        if active && t.follow {
            bottom()
        } else {
            Task::none()
        }
    }
}

fn restore_queue(
    t: &mut Tab,
    v: &Value,
    reconnect: bool,
) -> Result<Vec<(huddlemux_core::queue::Entry, Message)>, String> {
    let mut deferred = Vec::new();
    let state = v.to_string();
    let data = huddlemux_core::json::parse(state.as_bytes()).ok_or("Uzak sıra okunamadı.")?;
    let mut q = huddlemux_core::queue::Queue::decode(&data)?;
    let s = t.ssh.as_mut().unwrap();
    s.queue_version = get(v, "version");
    if reconnect {
        q.pause();
        t.followups.ready = false;
        // Another client may have sent or changed the row while we were offline.
        let recovered = t.followups.reconcile(&q);
        if !recovered.is_empty() {
            t.followups.halt();
            for (original, message) in recovered.into_iter().rev() {
                // Keep a full draft intact. The same recovery path as a restart
                // will offer these files again when the draft has room.
                if !t.fits_recovered_draft(&message.text, message.pictures.len())
                    && t.chat.id.is_some()
                    && let Some(row) = original
                {
                    deferred.push((row, message));
                } else {
                    t.comes_back(message);
                }
            }
            if deferred.is_empty() {
                t.notice = QUEUE_CHANGED.into();
            } else {
                deferred.reverse();
            }
        }
    }
    t.followups.queue = q;
    t.followups.retain_pictures();
    Ok(deferred)
}
const UNCONFIRMED: &str = "Bağlantı koptuğu için son mesajının ulaştığı doğrulanamadı, kutuda duruyor. Birazdan sohbette görünürse yeniden gönderme.";
impl Tab {
    /// The last message, when the connection was lost before the host said that it has it,
    /// and how often it stands at the end of the chat once it is there.
    fn unconfirmed(&self) -> Option<(Message, usize)> {
        self.ssh.as_ref().filter(|s| s.unsure)?;
        let last = self.docs.last()?.attempt.as_deref()?;
        let mut asked = self.docs.iter().filter(|d| d.input == Some(last.input));
        let message = asked.next()?.message();
        // One that is sent again stands there twice, but only once here.
        let again = usize::from(last.id != last.input);
        let times = self.repeats(&message.text) + again;
        Some((message, times))
    }
    /// So many of the last messages of the user are this one. The host writes the names of
    /// files behind it.
    fn repeats(&self, text: &str) -> usize {
        // Lines end in two signs on Windows, and in one in a history.
        let text = safe(text);
        let own = self.docs.iter().rev().filter(|d| d.user);
        own.take_while(|d| safe(&d.raw).trim().starts_with(text.trim()))
            .count()
    }
    /// The chat was read there. A message that did not arrive comes back to the box.
    fn sure_of(&mut self, unsure: Option<(Message, usize)>) {
        let Some((message, times)) = unsure else {
            return;
        };
        if let Some(s) = &mut self.ssh {
            s.unsure = false
        }
        // The host takes it out of the queue only when it sends it.
        let text = safe(&message.text);
        let mut rows = self.followups.queue.rows().iter();
        let waits = rows.any(|e| safe(&e.text).trim() == text.trim());
        if !waits && self.repeats(&message.text) < times {
            self.comes_back(message);
            self.notice = UNCONFIRMED.into()
        }
    }
    /// The message waits on the other computer. What was added in the box meanwhile stays
    /// there for the next one.
    pub(super) fn queued_there(&mut self, message: &str) {
        let typed = std::mem::take(&mut self.followups.typing);
        self.followups.show = true;
        self.went(message);
        let draft = self.draft.text();
        let restored = std::mem::take(&mut self.followups.restored);
        let prefix = if restored.is_empty() {
            typed.trim_end().to_owned()
        } else {
            crate::follow::before(&restored, &typed)
        };
        if let Some(rest) = draft.strip_prefix(&prefix) {
            let rest = rest.trim_start();
            let left = if restored.is_empty() {
                rest.to_owned()
            } else {
                crate::follow::before(&restored, rest)
            };
            self.draft = Content::with_text(&left);
            self.draft.perform(Action::Move(Motion::DocumentEnd))
        }
    }
}
fn writable(t: &Tab, link: &Link) -> bool {
    t.ssh.as_ref().is_some_and(|s| {
        s.terminal.is_empty() && !s.lost && (s.key != 0 || t.chat.id.is_none() && !s.uncertain)
    }) && link.write
        && !link.pipe.closed()
        && items(&link.providers)
            .iter()
            .any(|p| p["installed"] == true && p["bin"] == t.chat.connection.provider().bin())
}

fn steer(t: &mut Tab, text: String, from: Option<u64>, track: bool) -> Option<(Op, Value)> {
    if let Err(e) = huddlemux_core::queue::validate(&text) {
        t.error = e;
        return None;
    }
    let s = t.ssh.as_mut()?;
    let serial = s.steer_serial;
    let mut req = json!({"op":"steer","serial":serial,"text":text});
    if track && let Err(e) = s.delivery.issue(&mut req, false) {
        t.error = e;
        return None;
    }
    s.steer_serial = serial.checked_add(1)?;
    let op = Op::Steer(s.steer_serial);
    t.on_way(text, from);
    Some((op, req))
}

/// Only the owner of this reply can advance its queue. A pending queue change
/// must yield the new version before an acknowledged entry can be removed.
fn pump(t: &mut Tab, link: &Link) -> Option<(Op, Value)> {
    let s = t.ssh.as_ref()?;
    if t.followups.pending.is_some() || !writable(t, link) || s.starting || t.loading {
        return None;
    }
    if let Some(id) = s.accepted_entry {
        let session = t.chat.id.as_ref()?;
        if !link.queue {
            return None;
        }
        let req = json!({"op":"queue","change":"remove","entry":id,"version":s.queue_version,
                          "turn":t.turn,"session":session,"text":""});
        t.ssh.as_mut()?.accepted_entry = None;
        let f = &mut t.followups;
        // An Add reply may have just restored the host's copy.
        f.queue.remove(id);
        f.halted_pending = false;
        f.pending = Some(crate::follow::Action::Remove(id));
        f.ready = false;
        return Some((Op::Queue, req));
    }
    if !link.steer || !t.steers() {
        return None;
    }
    let f = &t.followups;
    let id = f.next_steer()?;
    let row = f.queue.rows().iter().find(|e| e.id == id)?;
    let text = row.text.clone();
    steer(t, text, Some(id), link.knows("delivery-v1"))
}

fn queue_reply(t: &mut Tab, result: Result<Value, String>) {
    use crate::follow::Action;
    let Some(action) = t.followups.pending.take() else {
        return;
    };
    let submitted = std::mem::take(&mut t.followups.submitted);
    let pending_pictures = std::mem::take(&mut t.followups.pending_pictures);
    let paused = t.followups.queue.paused;
    let adding = matches!(action, Action::Add | Action::AddLive);
    let saved = matches!(action, Action::Save);
    let halted = std::mem::take(&mut t.followups.halted_pending);
    let resume = matches!(action, Action::Toggle) && paused && !halted;
    // Only the edit held the queue; what else may hold it is looked at below.
    let paused = paused && !(saved && t.followups.held);
    // Local files belong only to this exact edit, after the host confirms it.
    let result = result.and_then(|v| {
        let f = &t.followups;
        let rows = v["rows"].as_array().ok_or("Uzak sıra okunamadı.")?;
        if saved {
            let entry = f
                .edit_text()
                .filter(|(_, text)| *text == submitted)
                .and_then(|(id, _)| f.queue.rows().iter().find(|e| e.id == id));
            if !entry.is_some_and(|e| {
                rows.iter().any(|row| {
                    row["id"] == e.id && row["turn"] == e.turn && row["text"] == submitted
                })
            }) {
                return Err("Uzak sıra okunamadı.".into());
            }
        }
        if adding
            && !pending_pictures.is_empty()
            && !rows.last().is_some_and(|row| {
                row["text"] == submitted && f.queue.rows().iter().all(|old| row["id"] != old.id)
            })
        {
            return Err("Uzak sıra okunamadı.".into());
        }
        restore_queue(t, &v, false)
    });
    if let Err(e) = result {
        t.error = e;
        t.followups.restored.clear();
        t.followups.typing.clear();
        t.followups.halt();
        t.followups.ready = false;
        // It was written beside the chat, so its box does not have it.
        let draft = t.draft.text();
        if adding && !draft.contains(submitted.trim()) {
            let words = format!("{submitted}\n{}", draft.trim_end());
            t.draft = Content::with_text(words.trim_end())
        }
        return;
    }
    if adding {
        if !pending_pictures.is_empty()
            && let Some(row_id) = t.followups.queue.rows().last().map(|e| e.id)
        {
            t.followups
                .insert_pictures(row_id, pending_pictures.clone());
            t.pictures.retain(|shot| !pending_pictures.contains(shot));
        }
        t.queued_there(&submitted)
    }
    let f = &mut t.followups;
    if let Action::Remove(id) = action {
        f.removing = None;
        f.unmark(id)
    }
    if saved && let Some((id, _)) = f.editing.take() {
        f.commit_pictures(id);
        f.held = false
    }
    if !resume
        && (paused
            || halted
            || t.cancelled
            || f.editing.is_some()
            || !t.busy
                && t.docs
                    .last()
                    .and_then(|d| d.attempt.as_ref())
                    .is_none_or(|a| a.status != Phase::Complete))
    {
        f.queue.pause()
    }
    if matches!(action, Action::AddLive) {
        if t.busy
            && !t.cancelled
            && f.can_steer
            && !halted
            && let Some(row) = f.queue.rows().last()
            && row.turn == t.turn
            && row.text == submitted
            && f.goes_in(row)
        {
            f.request_steer(row.id)
        } else {
            // A successful Done can arrive before the host confirms the add.
            // A direction for that turn must never start a new one on its own.
            f.halt()
        }
    }
    f.ready = !t.busy && !f.queue.paused;
    if f.queue.rows().is_empty() {
        f.show = false
    }
}

impl App {
    pub fn ssh_follow(&mut self, action: crate::follow::Action) -> Task<Msg> {
        use crate::follow::Action;
        let t = self.current();
        let Some(s) = &t.ssh else { return Task::none() };
        let Some(link) = self.ssh_link() else {
            return self.ssh_unsupported();
        };
        let adding = matches!(action, Action::Add | Action::AddLive);
        let independent = adding
            || matches!(action, Action::Toggle)
            || matches!(action, Action::Remove(id) if !t.followups.goes(id));
        if !self.ssh_writable()
            || s.starting
            || t.loading
            || t.followups.pending.is_some()
            || t.followups.direction.is_some() && !independent
        {
            self.tab().error =
                "Önce bağlantıyı, yazma iznini ve bekleyen işlemleri kontrol et.".into();
            return Task::none();
        }
        if (adding && !t.pictures.is_empty()
            || matches!(action, Action::Save) && !t.followups.edit_pictures.is_empty())
            && let Some(why) = link.lacks.clone()
        {
            self.tab().error = why;
            return Task::none();
        }
        let id = t.id;
        if matches!(action, Action::Into(_) | Action::Steer) {
            if !link.steer || !t.steers() {
                return self.ssh_unsupported();
            }
            let (text, from) = if let Action::Into(entry_id) = action {
                let Some(entry) = t
                    .followups
                    .queue
                    .rows()
                    .iter()
                    .find(|e| e.id == entry_id && t.followups.goes_in(e))
                else {
                    return Task::none();
                };
                (entry.text.clone(), Some(entry_id))
            } else {
                (t.written().text, None)
            };
            let track = link.knows("delivery-v1");
            return match steer(self.tab(), text, from, track) {
                Some((op, req)) => self.ssh_request(id, op, req),
                None => Task::none(),
            };
        }
        if !link.queue {
            self.tab().error = "Uzak sıra için Huddlemux CLI’ı güncelle.".into();
            return Task::none();
        }
        let Some(session) = t.chat.id.as_ref() else {
            self.tab().error = "Uzak oturum kimliği henüz bildirilmedi. Taslak korundu.".into();
            return Task::none();
        };
        let f = &t.followups;
        let (change, entry, text) = match &action {
            Action::Add | Action::AddLive if t.busy && !t.cancelled && t.response.is_some() => {
                ("add", 0, t.written().text)
            }
            Action::Toggle => (
                if f.queue.paused { "resume" } else { "pause" },
                0,
                String::new(),
            ),
            Action::Remove(n) => ("remove", *n, String::new()),
            Action::Earlier(n) => ("up", *n, String::new()),
            Action::Later(n) => ("down", *n, String::new()),
            Action::Save if f.reading.is_empty() => {
                let Some((n, text)) = f.edit_text() else {
                    return Task::none();
                };
                ("edit", n, text)
            }
            _ => return Task::none(),
        };
        if matches!(change, "edit" | "add")
            && let Err(e) = huddlemux_core::queue::validate(&text)
        {
            self.tab().error = e;
            return Task::none();
        }
        let typing = t.draft.text();
        let pending_pictures = if adding {
            t.pictures.clone()
        } else {
            Vec::new()
        };
        let req = json!({"op":"queue","change":change,"entry":entry,"version":s.queue_version,"turn":t.turn,"session":session,"text":text});
        let f = &mut self.tab().followups;
        f.halted_pending = false;
        if matches!(action, Action::Save) {
            f.submitting_edit(entry, &text);
        }
        if let Action::Remove(id) = action {
            f.removing = Some(id);
        }
        f.pending = Some(action);
        f.submitted = text;
        f.restored.clear();
        f.typing = typing;
        f.pending_pictures = pending_pictures;
        f.ready = false;
        self.ssh_request(id, Op::Queue, req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watched_metrics_distinguish_missing_and_clear() {
        let mut t = Tab::new(
            1,
            Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap(),
            String::new(),
        );
        t.ssh = Some(Target::default());
        let mut frame = json!({"turn":1,"context":{"used":23,"size":100},"summary":"İşlem","limits":[{"provider":"codex","source":"test","at":huddlemux_core::time::now(),"windows":[{"minutes":300,"remaining":75}]}]});
        watch(&mut t, &frame);
        assert_eq!(t.state.context, Some(23));
        assert_eq!(t.state.summary, "İşlem");
        assert_eq!(t.limits.len(), 1);
        watch(&mut t, &json!({"turn":1}));
        assert_eq!(t.limits.len(), 1);
        frame["limits"] = json!([]);
        frame["context"] = Value::Null;
        watch(&mut t, &frame);
        assert!(t.limits_known && t.limits.is_empty() && t.state.context.is_none());
        let now = huddlemux_core::time::now();
        watch(
            &mut t,
            &json!({"turn":1,"limits":[{"provider":"codex","at":now,"windows":[{"reset":now,"remaining":99}]}]}),
        );
        assert!(t.limits.is_empty());
        watch(
            &mut t,
            &json!({"turn":1,"context":{"used":10},"limits":[{"provider":"codex","at":now,"windows":[{"remaining":80}]}]}),
        );
        assert_eq!(t.limits.len(), 1);
        lost(&mut t);
        assert!(t.limits.is_empty() && t.state.context.is_none());
    }
    #[test]
    fn a_host_tells_with_the_answer_what_its_assistant_offers() {
        let mut t = busy_tab();
        let frame = |active: bool, list: Value| {
            let mut v = json!({"reply":{"v":1,"revision":0,"active":active,"offset":0}});
            v["commands"] = list;
            v
        };
        let list = json!([{"name":"compact","description":"Özetler","argumentHint":""},{"name":7}]);
        update(&mut t, &frame(false, list)).unwrap();
        assert!(!t.busy && t.commands.len() == 1 && t.commands[0].name == "compact");
        // An answer that says nothing about it leaves the list alone.
        t.busy = true;
        update(&mut t, &frame(false, Value::Null)).unwrap();
        assert_eq!(t.commands.len(), 1);
    }
    #[test]
    fn loading_options_keeps_existing_pages_while_explicit_load_replaces_them() {
        let frame = json!({"reply":{"v":1,"revision":0,"active":false,"offset":0,
            "messages":[{"user":true,"text":"Son sayfa"}]}});
        for history in [false, true] {
            let mut t = Tab::new(
                1,
                Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap(),
                String::new(),
            );
            t.ssh = Some(Target::default());
            t.add_doc(Doc::new(true, "Önceki sayfa".into()));
            t.busy = true;
            t.order = Some(Command::Open(history));
            update(&mut t, &frame).unwrap();
            assert_eq!(t.docs.len(), 1);
            assert_eq!(
                t.docs[0].raw,
                if history {
                    "Son sayfa"
                } else {
                    "Önceki sayfa"
                }
            );
        }
    }
    #[test]
    fn late_or_duplicate_grant_cannot_restore_revoked_access() {
        let (mut last, mut write) = (0, false);
        let permit = json!({"write":true});
        apply_grant(&mut last, &mut write, 3, &permit);
        assert!(write);
        apply_grant(&mut last, &mut write, 5, &json!({"write":false}));
        apply_grant(&mut last, &mut write, 4, &permit);
        apply_grant(&mut last, &mut write, 5, &permit);
        assert!(!write);
        assert_eq!(last, 5);
    }
    fn busy_tab() -> Tab {
        let mut t = Tab::new(
            1,
            Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap(),
            String::new(),
        );
        t.ssh = Some(Target::default());
        t.turn = 1;
        t.busy = true;
        t.begin_attempt("Uzak testleri çalıştır".into(), None);
        t
    }
    #[test]
    fn a_saved_edit_gives_the_remote_queue_back_as_it_was() {
        use crate::follow::Action;
        let state = |paused: bool, text: &str| json!({"version":"2","serial":1,"paused":paused,"rows":[{"id":1,"turn":1,"text":text}]});
        for (held, busy) in [(true, true), (true, false), (false, true)] {
            let mut t = busy_tab();
            restore_queue(&mut t, &state(!held, "Eski"), false).unwrap();
            // What opening the editor does, and then sending the new text.
            t.followups.held = held;
            t.followups.queue.pause();
            t.followups.editing = Some((1, iced::widget::text_editor::Content::with_text("Yeni")));
            t.followups.submitted = "Yeni".into();
            t.followups.pending = Some(Action::Save);
            // Without an answer the turn counts as gone wrong.
            t.busy = busy;
            queue_reply(&mut t, Ok(state(!held, "Yeni")));
            let f = &t.followups;
            assert!(f.editing.is_none() && !f.held);
            assert_eq!(f.queue.rows()[0].text, "Yeni");
            assert_eq!(f.queue.paused, !(held && busy), "held {held}, busy {busy}");
        }
        // A save that does not arrive keeps the editor and stops the queue.
        let mut t = busy_tab();
        restore_queue(&mut t, &state(false, "Eski"), false).unwrap();
        t.followups.editing = Some((1, iced::widget::text_editor::Content::with_text("Yeni")));
        t.followups.held = true;
        t.followups.pending = Some(Action::Save);
        queue_reply(&mut t, Err("Bağlantı koptu.".into()));
        assert!(t.followups.editing.is_some() && t.followups.queue.paused);
        assert!(!t.followups.held && !t.error.is_empty());
    }
    #[test]
    fn a_remote_queue_edit_changes_files_only_when_the_right_row_is_confirmed() {
        use crate::follow::Action;
        let state = |text: &str| json!({"version":"2","serial":1,"paused":false,"rows":[{"id":1,"turn":1,"text":text}]});
        let original = crate::pictures::kept(vec!["before.png".into()]);
        let staged = crate::pictures::kept(vec!["after.png".into()]);
        let mut t = busy_tab();
        restore_queue(&mut t, &state("Eski"), false).unwrap();
        t.followups.insert_pictures(1, original.clone());
        t.followups.editing = Some((1, Content::with_text("Yeni")));
        t.followups.edit_pictures = staged.clone();
        let mut different_turn = state("Yeni");
        different_turn["rows"][0]["turn"] = json!(2);
        for reply in [
            Err("Koptu".to_owned()),
            Ok(state("Başka")),
            Ok(different_turn),
        ] {
            t.followups.submitted = "Yeni".into();
            t.followups.pending = Some(Action::Save);
            queue_reply(&mut t, reply);
            assert_eq!(t.followups.pictures(1), original);
            assert_eq!(t.followups.pictures_during_edit(1), staged);
            assert!(t.followups.queue.paused && t.followups.editing.is_some());
        }
        t.followups.submitted = "Yeni".into();
        t.followups.pending = Some(Action::Save);
        queue_reply(&mut t, Ok(state("Yeni")));
        assert_eq!(t.followups.pictures(1), staged);
        assert!(t.followups.editing.is_none());
    }
    #[test]
    fn a_live_remote_change_keeps_excess_files_separate_from_a_full_draft() {
        let mut t = busy_tab();
        t.chat.id = Some("s1".into());
        t.pictures = crate::pictures::kept(vec!["main.png".into(); huddlemux_core::picture::MOST]);
        let state = |text: &str| json!({"version":"2","serial":1,"paused":true,"rows":[{"id":1,"turn":2,"text":text}]});
        restore_queue(&mut t, &state("old"), false).unwrap();
        t.followups
            .insert_pictures(1, crate::pictures::kept(vec!["edit.png".into()]));
        let deferred = restore_queue(&mut t, &state("new"), true).unwrap();
        assert_eq!(t.pictures.len(), huddlemux_core::picture::MOST);
        assert!(t.pictures.iter().all(|p| p.file.name() == "main.png"));
        assert_eq!(deferred.len(), 1);
        assert_eq!(deferred[0].0.turn, 2);
        assert_eq!(deferred[0].1.text, "old");
        assert_eq!(deferred[0].1.pictures[0].file.name(), "edit.png");
        assert!(t.followups.queue.paused);
        // The byte limit also applies when all the pictures would fit.
        t.pictures.clear();
        let text = "ş".repeat(crate::composer::MOST / 2 - 1);
        t.draft = Content::with_text(&text);
        t.followups
            .insert_pictures(1, crate::pictures::kept(vec!["second.png".into()]));
        let extra = restore_queue(&mut t, &state("elsewhere"), true).unwrap();
        assert_eq!(extra.len(), 1);
        assert_eq!(t.draft.text(), text);
        assert!(t.pictures.is_empty());
    }
    #[test]
    fn reconnect_recovers_changed_and_missing_queue_files_once_in_queue_order() {
        let mut t = busy_tab();
        t.chat.id = Some("s1".into());
        t.chat.connection = Connection::Codex;
        t.ssh.as_mut().unwrap().space = "ofis#proje".to_owned();
        t.draft = Content::with_text("Taslak");
        let state = |rows: Value| json!({"version":"2","serial":4,"paused":false,"rows":rows});
        let before = state(json!([
            {"id":1,"turn":1,"text":"Bir"},
            {"id":2,"turn":1,"text":"İki"},
            {"id":3,"turn":1,"text":"Üç"},
            {"id":4,"turn":1,"text":"Dört"}
        ]));
        let after = state(json!([
            {"id":1,"turn":1,"text":"Değişti"},
            {"id":3,"turn":1,"text":"Üç"}
        ]));
        restore_queue(&mut t, &before, false).unwrap();
        for id in 1..=4 {
            t.followups
                .insert_pictures(id, crate::pictures::kept(vec![format!("{id}.png").into()]));
        }
        t.followups.removing = Some(4);
        t.followups.pending = Some(crate::follow::Action::Remove(4));
        lost(&mut t);
        let rows = [json!({"key":7,"session":"s1","provider":"codex"})];
        assert!(moved::rejoin(&mut t, "ofis#proje", &rows));
        restore_queue(&mut t, &after, true).unwrap();
        assert_eq!(t.notice, QUEUE_CHANGED);
        assert!(t.followups.queue.paused && !t.followups.ready);
        assert!(t.followups.pictures(1).is_empty());
        assert_eq!(t.followups.pictures(3)[0].file.name(), "3.png");
        restore_queue(&mut t, &after, true).unwrap();
        assert_eq!(t.draft.text(), "Bir\n\nİki\n\nTaslak");
        let names: Vec<_> = t.pictures.iter().map(|p| p.file.name()).collect();
        assert_eq!(names, ["1.png", "2.png"]);
    }
    #[test]
    fn a_lost_save_receipt_keeps_photos_with_the_confirmed_edit_or_returns_them_to_the_draft() {
        let state = |turn: u64, text: &str| {
            json!({"version":"2","serial":1,"paused":false,
            "rows":[{"id":1,"turn":turn,"text":text}]})
        };
        let rows = [json!({"key":7,"session":"s1","provider":"codex","title":"a"})];
        for (turn, text, confirmed) in [(1, "B", true), (1, "C", false), (2, "B", false)] {
            let mut t = busy_tab();
            t.chat.id = Some("s1".into());
            t.chat.connection = Connection::Codex;
            t.ssh.as_mut().unwrap().space = "ofis#proje".to_owned();
            restore_queue(&mut t, &state(1, "A"), false).unwrap();
            t.followups
                .insert_pictures(1, crate::pictures::kept(vec!["before.png".into()]));
            let staged = crate::pictures::kept(vec!["added.png".into()]);
            t.followups.editing = Some((1, Content::with_text("B")));
            t.followups.edit_pictures = staged.clone();
            t.followups.submitting_edit(1, "B");
            t.followups.submitted = "B".into();
            t.followups.pending = Some(crate::follow::Action::Save);
            lost(&mut t);
            assert!(moved::rejoin(&mut t, "ofis#proje", &rows));
            restore_queue(&mut t, &state(turn, text), true).unwrap();
            assert!(t.followups.queue.paused && t.followups.editing.is_none());
            if confirmed {
                assert_eq!(t.followups.pictures(1), staged);
                assert!(t.pictures.is_empty() && t.draft.text().is_empty());
                assert_ne!(t.notice, QUEUE_CHANGED);
            } else {
                assert!(t.followups.pictures(1).is_empty());
                assert_eq!(t.draft.text(), "B");
                assert_eq!(t.pictures, staged);
                assert_eq!(t.notice, QUEUE_CHANGED);
            }
        }
    }
    #[test]
    fn an_edit_that_is_open_outlives_a_new_connection() {
        let state = |rows: Value| json!({"version":"2","serial":1,"paused":false,"rows":rows});
        let there = state(json!([{"id":1,"turn":1,"text":"Eski"}]));
        let rows = |id: &str| vec![json!({"key":7,"session":id,"provider":"codex","title":"a"})];
        for (id, left, stays) in [
            ("s1", there.clone(), true),
            ("s1", state(json!([])), false),
            (
                "s1",
                state(json!([{"id":1,"turn":1,"text":"Başka"}])),
                false,
            ),
            ("s1", state(json!([{"id":1,"turn":2,"text":"Eski"}])), false),
            ("s2", there.clone(), false),
        ] {
            let mut t = busy_tab();
            (t.chat.id, t.busy) = (Some("s1".into()), false);
            t.chat.connection = Connection::Codex;
            t.ssh.as_mut().unwrap().space = "ofis#proje".to_owned();
            restore_queue(&mut t, &there, false).unwrap();
            let original = crate::pictures::kept(vec!["before.png".into()]);
            let staged = crate::pictures::kept(vec!["after.png".into()]);
            t.followups.insert_pictures(1, original.clone());
            t.followups.edit_pictures = staged.clone();
            t.followups.editing = Some((1, Content::with_text("Yeni")));
            if moved::rejoin(&mut t, "ofis#proje", &rows(id)) {
                restore_queue(&mut t, &left, true).unwrap();
            }
            let editing = t.followups.editing.as_ref();
            assert_eq!(
                editing.map(|(id, c)| (*id, c.text())),
                stays.then(|| (1, "Yeni".into()))
            );
            assert_eq!(t.draft.text() == "Yeni", !stays);
            if stays {
                assert_eq!(t.followups.pictures(1), original);
                assert_eq!(t.followups.pictures_during_edit(1), staged);
            } else {
                assert!(t.followups.shots().next().is_none());
                assert_eq!(t.pictures, staged);
            }
        }
    }
    /// One SSH poll as the host sends it: plan, tools and agents every time.
    fn frame(offset: usize, delta: &str, permits: Value) -> Value {
        json!({
            "reply": {"v": 1, "revision": 0, "offset": offset, "active": true, "delta": delta},
            "phase": "Komut çalışıyor",
            "plan": ["Testleri çalıştır"],
            "tools": [{"id": "x", "kind": "commandExecution", "status": "in_progress",
                       "detail": "cargo test --locked"}],
            "agents": [{"number": 1, "status": "Çalışıyor", "ms": 1200, "title": "Arşiv",
                        "history": ["Dosyalar okundu."]}],
            "permits": permits,
        })
    }
    fn heard(t: &Tab) -> Option<Instant> {
        t.open_attempt().unwrap().last_event
    }
    /// A poll from a host that sends its provider event counter.
    fn counted(events: u64) -> Value {
        let mut v = frame(0, "", json!([]));
        v["events"] = json!(events);
        v
    }
    fn silence(t: &Tab) -> Option<u64> {
        crate::busy_line::silence(t, t.open_attempt().unwrap())
    }
    #[test]
    fn host_event_counter_tells_a_streaming_command_from_silence() {
        let mut t = busy_tab();
        update(&mut t, &counted(5)).unwrap();
        let ago = Instant::now().checked_sub(Duration::from_secs(90)).unwrap();
        t.attempt().unwrap().last_event = Some(ago);
        // The same counter again: the running command really is silent.
        update(&mut t, &counted(5)).unwrap();
        assert_eq!(heard(&t), Some(ago));
        assert!(silence(&t).is_some_and(|s| s >= 90));
        // Command output moves only the counter, and that is an event.
        update(&mut t, &counted(9)).unwrap();
        assert!(heard(&t).is_some_and(|at| at > ago));
        assert!(silence(&t).is_some_and(|s| s < 90));
    }
    #[test]
    fn older_host_cannot_tell_a_running_command_from_silence() {
        let mut t = busy_tab();
        update(&mut t, &frame(0, "", json!([]))).unwrap();
        let ago = Instant::now().checked_sub(Duration::from_secs(90)).unwrap();
        let a = t.attempt().unwrap();
        (a.start, a.last_event) = (ago, Some(ago));
        assert!(t.open_attempt().unwrap().running().is_some());
        assert_eq!(silence(&t), None);
        // Between steps a changed frame is the only event there is.
        let mut done = frame(0, "", json!([]));
        done["tools"][0]["status"] = json!("completed");
        update(&mut t, &done).unwrap();
        t.attempt().unwrap().last_event = Some(ago);
        assert!(t.open_attempt().unwrap().running().is_none());
        assert!(silence(&t).is_some_and(|s| s >= 90));
    }
    #[test]
    fn repeated_ssh_frames_do_not_count_as_turn_progress() {
        let mut t = busy_tab();
        update(&mut t, &frame(0, "", json!([]))).unwrap();
        assert!(heard(&t).is_some());
        assert_eq!(
            t.open_attempt().unwrap().running().unwrap().detail,
            "cargo test --locked"
        );
        t.attempt().unwrap().last_event = None;
        let mut again = frame(0, "", json!([]));
        again["agents"][0]["ms"] = json!(1800);
        for _ in 0..3 {
            update(&mut t, &again).unwrap();
        }
        assert_eq!(heard(&t), None);
        let delta = "Yanıt sürüyor";
        update(&mut t, &frame(delta.len(), delta, json!([]))).unwrap();
        assert!(heard(&t).is_some());
        t.attempt().unwrap().last_event = None;
        let mut note = frame(delta.len(), "", json!([]));
        note["agents"][0]["history"] = json!(["Dosyalar okundu.", "Testler başladı."]);
        update(&mut t, &note).unwrap();
        assert!(heard(&t).is_some());
    }
    #[test]
    fn answered_ssh_permit_clears_the_approval_state() {
        let mut t = busy_tab();
        let permit = json!([{"token": "a".repeat(24), "action": "Komut", "detail": "cargo test"}]);
        update(&mut t, &frame(0, "", permit)).unwrap();
        assert_eq!(t.pending.len(), 1);
        assert_eq!(t.open_attempt().unwrap().status, Phase::Approval);
        // The host drops the permit once it is answered and sends no Withdraw.
        t.attempt().unwrap().last_event = None;
        update(&mut t, &frame(0, "", json!([]))).unwrap();
        assert!(t.pending.is_empty());
        let a = t.open_attempt().unwrap();
        assert_eq!(a.status, Phase::Running);
        assert!(a.last_event.is_some());
        assert_eq!(a.stage(), "Testler çalışıyor");
    }
    #[test]
    fn a_remote_request_brings_all_of_it_and_the_time_of_the_host() {
        let mut t = busy_tab();
        let permit = json!([{"token": "a".repeat(24), "action": "Soru", "detail": "",
            "questions": [{"id": "s", "title": "Şema", "text": "Hangisi?", "many": false,
                "free": true, "secret": false, "options": [{"label": "Dar", "detail": ""}]}]},
            {"token": "b".repeat(24), "action": "Bash", "detail": "{\"command\":\"ls\"}",
                "session": "Aynı komut için izin istenmez."}]);
        for _ in 0..2 {
            update(&mut t, &frame(0, "", permit.clone())).unwrap();
        }
        let [question, command] = &t.pending[..] else {
            panic!("{:?}", t.pending)
        };
        assert_eq!(question.ask.questions[0].options[0].label, "Dar");
        assert!(command.ask.session.is_some() && t.error.is_empty());
        assert!((60..=120).contains(&command.left()));
        // Not even a part of one that is not whole is shown.
        let mut broken = permit.clone();
        broken[0]["questions"] = json!("x");
        broken[0]["token"] = json!("c".repeat(24));
        let mut t = busy_tab();
        update(&mut t, &frame(0, "", broken)).unwrap();
        assert_eq!(t.pending.len(), 1);
        assert!(t.error.contains("güncelleyip"));
    }
    #[test]
    fn a_notice_of_the_host_is_shown_once() {
        let mut t = busy_tab();
        let mut told = frame(0, "", json!([]));
        told["reply"]["notice"] = json!("Notun iletilemedi.");
        update(&mut t, &told).unwrap();
        assert_eq!(std::mem::take(&mut t.notice), "Notun iletilemedi.");
        update(&mut t, &told).unwrap();
        assert!(t.notice.is_empty(), "every poll brings the same notice");
        t.notice = "Başka".into();
        update(&mut t, &frame(0, "", json!([]))).unwrap();
        assert_eq!(t.notice, "Başka");
    }
    #[test]
    fn why_the_host_sent_nothing_stands_on_the_card() {
        let why = huddlemux_core::fork::LOST;
        for refused in [true, false] {
            let mut t = busy_tab();
            let mut told = frame(0, "", json!([]));
            told["reply"]["notice"] = json!(why);
            // The words can come before the end.
            update(&mut t, &told).unwrap();
            told["reply"]["active"] = json!(false);
            told["failure"] = json!("request_failed");
            if refused {
                told["refused"] = json!(true)
            }
            update(&mut t, &told).unwrap();
            let last = t.docs.last().unwrap().attempt.as_ref().unwrap();
            assert_eq!(last.refusal.as_deref(), refused.then_some(why));
            assert_eq!(t.notice, if refused { "" } else { why });
        }
        // Most failures have no words of the host.
        let mut t = busy_tab();
        let mut told = frame(0, "", json!([]));
        told["reply"]["active"] = json!(false);
        told["failure"] = json!("quota");
        update(&mut t, &told).unwrap();
        let last = t.docs.last().unwrap().attempt.as_ref().unwrap();
        assert!(last.refusal.is_none() && last.failure.is_some());
    }
    #[test]
    fn the_reason_of_a_failure_comes_over_ssh() {
        let ends = |code: &str, number: Value| {
            let mut t = busy_tab();
            let mut told = frame(0, "", json!([]));
            told["reply"]["active"] = json!(false);
            told["failure"] = json!(code);
            told["failure_number"] = number;
            update(&mut t, &told).unwrap();
            let last = t.docs.last().unwrap().attempt.as_ref().unwrap();
            let f = last.failure.clone().unwrap();
            (f.kind, f.number)
        };
        assert_eq!(ends("no_sign", json!(0)), (Kind::Silent, None));
        let old = ends("request_failed", Value::Null);
        assert_eq!(old, (Kind::Unknown, None));
        let new = ends("request_failed", json!(-32603));
        assert_eq!(new, (Kind::Unknown, Some(-32603)));
    }
    #[test]
    fn a_direction_leaves_the_box_and_comes_back_when_nobody_can_say_more() {
        let answer = |steering: &str| {
            let mut t = busy_tab();
            t.on_way("Kısa tut".into(), None);
            assert!(t.draft.is_empty());
            t.draft = iced::widget::text_editor::Content::with_text("Test ekle");
            let mut told = frame(0, "", json!([]));
            told["steering"] = json!(steering);
            update(&mut t, &told).unwrap();
            assert!(t.followups.direction.is_none());
            (t.draft.text().trim_end().to_owned(), t.error)
        };
        assert_eq!(answer("accepted"), ("Test ekle".into(), String::new()));
        let (text, error) = answer("unknown");
        assert_eq!(text, "Kısa tut\n\nTest ekle");
        assert!(error.contains("doğrulanamadı"));
    }
    #[test]
    fn ssh_history_keeps_message_times() {
        let mut t = Tab::new(
            1,
            Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap(),
            String::new(),
        );
        t.ssh = Some(Target::default());
        // A new host sends "at"; an older one does not.
        let r = reply(&json!({"v": 1, "revision": 0, "offset": 0, "messages": [
            {"user": true, "text": "Soru", "at": 1_798_000_000},
            {"user": false, "text": "Yanıt"},
        ]}))
        .unwrap();
        history(&mut t, r, false);
        let at: Vec<_> = t.docs.iter().map(|d| (d.user, d.at)).collect();
        assert_eq!(at, [(true, Some(1_798_000_000)), (false, None)]);
        t.keep_markdown(0, 2);
        let older = reply(&json!({"v": 1, "revision": 0, "offset": 0, "messages": [
            {"user": true, "text": "Önceki soru"},
        ]}))
        .unwrap();
        history(&mut t, older, true);
        assert_eq!(t.markdown_window, 1..3);
        assert_eq!(t.docs[2].raw, "Yanıt");
    }
    #[test]
    fn watched_turns_do_not_invent_times() {
        let mut t = Tab::new(
            1,
            Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap(),
            String::new(),
        );
        t.ssh = Some(Target::default());
        // Attached in the middle of a terminal turn: no send or start time.
        watch(
            &mut t,
            &json!({"turn": 4, "prompt": "Uzak soru", "delta": "Yarım"}),
        );
        assert_eq!(t.docs[0].at, None);
        let a = t.open_attempt().unwrap();
        assert_eq!((a.started, a.ended), (None, None));
        // A dropped connection is not the end of the turn.
        t.busy = false;
        lost(&mut t);
        assert_eq!(t.docs[1].attempt.as_ref().unwrap().ended, None);
        // The host's done frame is: it gets the end clock only.
        let mut t2 = Tab::new(
            1,
            Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap(),
            String::new(),
        );
        t2.ssh = Some(Target::default());
        watch(
            &mut t2,
            &json!({"turn": 5, "prompt": "Uzak soru", "delta": "Yanıt"}),
        );
        watch(&mut t2, &json!({"turn": 5, "done": true, "ok": true}));
        let a = t2.docs[1].attempt.as_ref().unwrap();
        assert!(a.started.is_none() && a.ended.is_some());
        let footer = crate::clock::footer(&t2.docs[1]).unwrap();
        assert_eq!(footer.len(), 5, "{footer}");
        // First seen already done: the turn closes without an end clock.
        let mut t3 = Tab::new(
            1,
            Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap(),
            String::new(),
        );
        t3.ssh = Some(Target::default());
        watch(
            &mut t3,
            &json!({"turn": 5, "prompt": "P", "delta": "Yanıt", "done": true, "ok": true}),
        );
        let a = t3.docs[1].attempt.as_ref().unwrap();
        assert!(a.end.is_some());
        assert_eq!((a.started, a.ended), (None, None));
        assert_eq!(crate::clock::footer(&t3.docs[1]), None);
    }
    #[test]
    fn dropped_link_gives_no_end_clock() {
        // The link drops while a turn sent from here runs: the host may
        // still be running it.
        let mut t = busy_tab();
        fail(&mut t, "Bağlantı kesildi.", true);
        let a = t.docs[1].attempt.as_ref().unwrap();
        assert!(a.end.is_some() && a.started.is_some());
        assert_eq!(a.failure.as_ref().map(|f| f.kind), Some(Kind::Interrupted));
        assert_eq!(a.ended, None);
        assert_eq!(crate::clock::turn_footer(a), None);
        // A failure the host reported for certain keeps its end clock.
        let mut t = busy_tab();
        fail(&mut t, "Okunamadı.", false);
        let a = t.docs[1].attempt.as_ref().unwrap();
        assert_eq!(a.failure.as_ref().map(|f| f.kind), Some(Kind::Unknown));
        assert!(a.ended.is_some());
    }
}
