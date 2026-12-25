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
    if !r.notice.is_empty() {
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
        t.response = t.response.map(|i| i + t.docs.len());
        for d in previous {
            t.add_doc(d)
        }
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
    let serial = number(v, "steer_serial");
    if serial >= s.steer_serial && !t.cancelled {
        s.steer_serial = serial;
        let f = &mut t.followups;
        f.can_steer = matches!(v["steering"].as_str(), Some("ready" | "accepted"));
        if v["steering"] == "unknown" {
            if let Some(why) = t.unsure() {
                t.followups.halt();
                t.error = why.into()
            }
        } else if v["steering"] == "accepted"
            && let Some(text) = f.direction.take()
        {
            t.steered(text)
        }
    }
    let id = get(v, "session");
    if safe_id(&id) {
        if t.chat.id.as_ref().is_some_and(|old| *old != id) {
            return Err("Uzak oturum kimliği değişti.".into());
        }
        (t.chat.id, t.chat.fork) = (Some(id), None);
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
    };
    metrics(t, v, &mut said);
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
    if !r.messages.is_empty() && t.response.is_none() {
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
        if let Some(m) = current_model.filter(|m| !m.is_empty())
            && s.model.items.iter().any(|(id, _)| id == m)
        {
            s.model.current = m.to_owned();
        }
        Some(s)
    }
    pub fn ssh_read(&mut self, id: u64, older: bool) -> Task<Msg> {
        let steps_word = steps::Look::of(&self.prefs).word().to_owned();
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(s) = &t.ssh else { return Task::none() };
        if t.busy || t.loading || s.key == 0 || s.lost || (older && s.before.is_empty()) {
            return Task::none();
        }
        let mut cached_stamp = String::new();
        if !older
            && t.docs.is_empty()
            && let Some(session) = t.chat.id.as_deref()
            && let Some((stamp, cached_v)) = crate::fast_cache::load_story(
                &s.space,
                t.chat.connection.provider().bin(),
                session,
                &steps_word,
            )
            && let Ok(r) = reply(&cached_v)
        {
            t.reads_steps(false);
            if let Ok(first) = t.takes_page(cached_v, &r.older) {
                t.begin_far(&first);
                history(t, r, false);
                if let Some(s) = &mut t.ssh {
                    s.cached_stamp.clone_from(&stamp);
                }
                cached_stamp = stamp;
            }
        }
        let had_cache = !cached_stamp.is_empty();
        if !had_cache {
            t.loading = true;
            t.reads_steps(older);
        } else if !older {
            t.reads_steps(false);
        }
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
        if !older {
            let stamp = if !cached_stamp.is_empty() {
                cached_stamp
            } else {
                s.cached_stamp.clone()
            };
            if !stamp.is_empty() {
                req["stamp"] = json!(stamp);
            }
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
        let t = self.tab();
        if matches!(cmd, Command::Send(_)) {
            t.arm()
        }
        t.leave_terminal();
        t.steps_begin();
        let s = t.ssh.as_mut().unwrap();
        s.follow.step_back();
        s.offset = 0;
        s.starting = true;
        s.unsure = false;
        s.steer_serial = 0;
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
        let t = self.current();
        t.ssh.as_ref().is_some_and(|s| {
            s.terminal.is_empty() && !s.lost && (s.key != 0 || t.chat.id.is_none() && !s.uncertain)
        }) && self.ssh_link().is_some_and(|l| {
            l.write
                && !l.pipe.closed()
                && items(&l.providers).iter().any(|p| {
                    p["installed"] == true && p["bin"] == t.chat.connection.provider().bin()
                })
        })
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
        if let Some(profile) = reconnect_profile {
            let reconnect = self.ssh_test(Some(profile), true);
            let note = self.toast(Toast::new(
                "SSH bağlantısı koptu, otomatik yeniden bağlanılıyor…",
            ));
            return Task::batch([look, reconnect, note]);
        }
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
        Task::batch(asked.chain([shown, look]))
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
            return Task::none();
        }
        // The answer was over already. The next message goes with the new mode.
        if op == Op::Mode {
            return Task::none();
        }
        if op == Op::Steer {
            if let Err(e) = result {
                t.unsure();
                t.followups.halt();
                t.error = e;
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
                if matches!(op, Op::Run | Op::Read(false) | Op::Poll | Op::Watch) {
                    fail(t, &e, op == Op::Poll)
                } else {
                    t.loading &= op != Op::Read(true);
                    t.error = e
                }
                return Task::none();
            }
        };
        if matches!(op, Op::Run | Op::Read(_) | Op::Poll | Op::Watch)
            && t.ssh.as_ref().is_some_and(|s| seq <= s.seq)
        {
            return Task::none();
        }
        if matches!(op, Op::Read(false) | Op::Run)
            && link.queue
            && v.get("queue").is_some()
            && let Err(e) = restore_queue(t, &v["queue"], matches!(op, Op::Read(false)))
        {
            t.followups.halt();
            t.error = e;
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
                match reply(&v) {
                    Ok(r) => {
                        let stamp = v["stamp"].as_str().unwrap_or_default().to_owned();
                        let raw_for_cache = (!older && !stamp.is_empty()).then(|| v.clone());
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
                            if let (Some(raw), Some(session), Some(s)) =
                                (raw_for_cache, t.chat.id.clone(), t.ssh.as_mut())
                            {
                                s.cached_stamp.clone_from(&stamp);
                                let steps_word = steps::Look::of(&self.prefs).word().to_owned();
                                crate::fast_cache::save_story(
                                    s.space.clone(),
                                    t.chat.connection.provider().bin().to_owned(),
                                    session,
                                    steps_word,
                                    stamp,
                                    raw,
                                );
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
                let steered_entry = t.followups.steered_id();
                if let Err(e) = update(t, &v) {
                    fail(t, &e, true)
                } else {
                    let accepted_entry = steered_entry.filter(|_| {
                        t.followups.direction.is_none() && t.followups.steered_id().is_none()
                    });
                    if let Some(eid) = accepted_entry {
                        let session = t.chat.id.clone();
                        let turn = t.turn;
                        let version = t
                            .ssh
                            .as_ref()
                            .map(|s| s.queue_version.clone())
                            .unwrap_or_default();
                        let drop_far = match session {
                            Some(session)
                                if link.queue && link.write && t.followups.pending.is_none() =>
                            {
                                t.followups.pending = Some(crate::follow::Action::Remove(eid));
                                self.ssh_request(
                                    id,
                                    Op::Queue,
                                    json!({
                                        "op": "queue",
                                        "change": "remove",
                                        "entry": eid,
                                        "version": version,
                                        "turn": turn,
                                        "session": session,
                                        "text": ""
                                    }),
                                )
                            }
                            _ => Task::none(),
                        };
                        let scroll = if active && self.current().follow {
                            bottom()
                        } else {
                            Task::none()
                        };
                        return Task::batch([drop_far, scroll]);
                    }
                    if active {
                        let auto_entry = (self.prefs.direct
                            && t.steers()
                            && !t.followups.queue.paused
                            && t.followups.pending.is_none())
                        .then(|| {
                            t.followups
                                .queue
                                .rows()
                                .first()
                                .filter(|e| t.followups.goes_in(e))
                                .map(|e| e.id)
                        })
                        .flatten();
                        if let Some(eid) = auto_entry {
                            let steer_far = self.ssh_follow(crate::follow::Action::Into(eid));
                            let scroll = if self.current().follow {
                                bottom()
                            } else {
                                Task::none()
                            };
                            return Task::batch([steer_far, scroll]);
                        }
                    }
                }
            }
            Op::Watch => watch(t, &v),
            Op::RefreshJobs
            | Op::Steer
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

fn restore_queue(t: &mut Tab, v: &Value, reconnect: bool) -> Result<(), String> {
    let state = v.to_string();
    let data = huddlemux_core::json::parse(state.as_bytes()).ok_or("Uzak sıra okunamadı.")?;
    let mut q = huddlemux_core::queue::Queue::decode(&data)?;
    let s = t.ssh.as_mut().unwrap();
    s.queue_version = get(v, "version");
    if reconnect {
        q.pause();
        t.followups.ready = false;
    }
    t.followups.queue = q;
    t.followups.retain_pictures();
    if reconnect {
        // The message that was being written anew may have gone out meanwhile.
        let f = &mut t.followups;
        let there = |id: u64| f.queue.rows().iter().any(|e| e.id == id);
        if f.editing.as_ref().is_some_and(|(id, _)| !there(*id)) {
            let editing = f.editing.take();
            t.edit_ends(editing)
        }
    }
    Ok(())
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
    /// What was being written into a message that does not wait any more goes to the box.
    pub(super) fn edit_ends(&mut self, editing: Option<(u64, Content)>) {
        let Some((_, text)) = editing.filter(|(_, text)| !text.text().trim().is_empty()) else {
            return;
        };
        let text = crate::follow::before(&text.text(), &self.draft.text());
        self.draft = Content::with_text(&text);
        self.draft.perform(Action::Move(Motion::DocumentEnd))
    }
    /// The message waits on the other computer. What was added in the box meanwhile stays
    /// there for the next one.
    pub(super) fn queued_there(&mut self, message: &str) {
        let typed = std::mem::take(&mut self.followups.typing);
        self.followups.show = true;
        self.went(message);
        let draft = self.draft.text();
        if let Some(rest) = draft.strip_prefix(typed.trim_end()) {
            self.draft = Content::with_text(rest.trim_start());
            self.draft.perform(Action::Move(Motion::DocumentEnd))
        }
    }
}
fn queue_reply(t: &mut Tab, result: Result<Value, String>) {
    use crate::follow::Action;
    let Some(action) = t.followups.pending.take() else {
        return;
    };
    let submitted = std::mem::take(&mut t.followups.submitted);
    let pending_pictures = std::mem::take(&mut t.followups.pending_pictures);
    let paused = t.followups.queue.paused;
    let saved = matches!(action, Action::Save);
    let resume = matches!(action, Action::Toggle) && paused;
    // Only the edit held the queue; what else may hold it is looked at below.
    let paused = paused && !(saved && t.followups.held);
    if let Err(e) = result.and_then(|v| restore_queue(t, &v, false)) {
        t.error = e;
        t.followups.halt();
        t.followups.ready = false;
        // It was written beside the chat, so its box does not have it.
        let draft = t.draft.text();
        if matches!(action, Action::Add) && !draft.contains(submitted.trim()) {
            let words = format!("{submitted}\n{}", draft.trim_end());
            t.draft = Content::with_text(words.trim_end())
        }
        return;
    }
    if matches!(action, Action::Add) {
        if !pending_pictures.is_empty()
            && let Some(row_id) = t
                .followups
                .queue
                .rows()
                .iter()
                .rev()
                .find(|e| e.text == submitted)
                .or_else(|| t.followups.queue.rows().last())
                .map(|e| e.id)
        {
            t.followups
                .insert_pictures(row_id, pending_pictures.clone());
            t.pictures.retain(|shot| !pending_pictures.contains(shot));
        }
        t.queued_there(&submitted)
    }
    let f = &mut t.followups;
    if saved
        && f.editing
            .as_ref()
            .is_some_and(|(_, buf)| buf.text() == submitted)
    {
        f.editing = None;
        f.held = false
    }
    if !resume
        && (paused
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
        if !self.ssh_writable()
            || s.starting
            || t.loading
            || t.followups.pending.is_some()
            || t.followups.direction.is_some() && !matches!(action, Action::Add)
        {
            self.tab().error =
                "Önce bağlantıyı, yazma iznini ve bekleyen işlemleri kontrol et.".into();
            return Task::none();
        }
        if matches!(action, Action::Add)
            && !t.pictures.is_empty()
            && let Some(why) = link.lacks.clone()
        {
            self.tab().error = why;
            return Task::none();
        }
        let id = t.id;
        if let Action::Into(entry_id) = action {
            if !link.steer
                || !t.busy
                || t.cancelled
                || !t.followups.can_steer
                || t.response.is_none()
            {
                return self.ssh_unsupported();
            }
            let Some(text) = t
                .followups
                .queue
                .rows()
                .iter()
                .find(|e| e.id == entry_id && t.followups.goes_in(e))
                .map(|e| e.text.clone())
            else {
                return Task::none();
            };
            if let Err(e) = huddlemux_core::queue::validate(&text) {
                self.tab().error = e;
                return Task::none();
            }
            let serial = s.steer_serial;
            let t = self.tab();
            t.on_way(text.clone(), Some(entry_id));
            t.ssh.as_mut().unwrap().steer_serial += 1;
            return self.ssh_request(
                id,
                Op::Steer,
                json!({"op":"steer","serial":serial,"text":text}),
            );
        }
        if matches!(action, Action::Steer) {
            if !link.steer
                || !t.busy
                || t.cancelled
                || !t.followups.can_steer
                || t.response.is_none()
            {
                return self.ssh_unsupported();
            }
            let text = t.written().text;
            if let Err(e) = huddlemux_core::queue::validate(&text) {
                self.tab().error = e;
                return Task::none();
            }
            let serial = s.steer_serial;
            let t = self.tab();
            t.on_way(text.clone(), None);
            t.ssh.as_mut().unwrap().steer_serial += 1;
            return self.ssh_request(
                id,
                Op::Steer,
                json!({"op":"steer","serial":serial,"text":text}),
            );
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
            Action::Add if t.busy && !t.cancelled && t.response.is_some() => {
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
            Action::Save if f.editing.is_some() => {
                let (n, c) = f.editing.as_ref().unwrap();
                ("edit", *n, c.text())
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
        let pending_pictures = if matches!(action, Action::Add) {
            t.pictures.clone()
        } else {
            Vec::new()
        };
        let req = json!({"op":"queue","change":change,"entry":entry,"version":s.queue_version,"turn":t.turn,"session":session,"text":text});
        let f = &mut self.tab().followups;
        f.pending = Some(action);
        f.submitted = text;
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
    fn an_edit_that_is_open_outlives_a_new_connection() {
        let state = |rows: Value| json!({"version":"2","serial":1,"paused":false,"rows":rows});
        let there = state(json!([{"id":1,"turn":1,"text":"Eski"}]));
        let rows = |id: &str| vec![json!({"key":7,"session":id,"provider":"codex","title":"a"})];
        for (id, left, stays) in [
            ("s1", there.clone(), true),
            ("s1", state(json!([])), false),
            ("s2", there.clone(), false),
        ] {
            let mut t = busy_tab();
            (t.chat.id, t.busy) = (Some("s1".into()), false);
            t.chat.connection = Connection::Codex;
            restore_queue(&mut t, &there, false).unwrap();
            t.followups.editing = Some((1, Content::with_text("Yeni")));
            if moved::rejoin(&mut t, "ofis#proje", &rows(id)) {
                restore_queue(&mut t, &left, true).unwrap()
            }
            let editing = t.followups.editing.as_ref();
            assert_eq!(
                editing.map(|(id, c)| (*id, c.text())),
                stays.then(|| (1, "Yeni".into()))
            );
            assert_eq!(t.draft.text() == "Yeni", !stays);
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
