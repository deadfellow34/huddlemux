use super::{steps::Said, *};
use crate::{
    app::{Popup, bottom},
    follow::Displaced,
    story::past,
    turn::Phase,
    worker::{Message, Output, PATIENCE, Request as Permit, Wire},
};
use huddlemux_core::{
    failure::{Failure, Kind},
    mode::OWN,
    model::safe,
    remote::{
        Reply,
        bridge::{NEXT, QUEUE_FILES, QUEUE_STEER, RESTS},
    },
    servers,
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
const QUEUE_UNCERTAIN: &str = "Sıradaki mesajın teslimi doğrulanamadı. Yeniden göndermeden önce sohbeti kontrol et. Sıra duraklatıldı.";
const QUEUE_UNREAD: &str = "Uzak sıra okunamadı.";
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
pub(super) fn history_reply(v: &Value) -> Result<Reply, String> {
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
/// The plan of a turn, once. The host can tell it with its request and at the end.
fn proposed(t: &mut Tab, plan: &str) {
    let old = t.reply().and_then(|d| d.proposal());
    if !plan.trim().is_empty() && old.is_none_or(|old| old.text != plan) {
        notice(t, Output::Notice(Event::Proposal(plan.into())))
    }
}
fn agent_state(rows: &[huddlemux_core::agents::Agent]) -> Vec<(AgentState, Option<&String>)> {
    rows.iter()
        .map(|r| ((r.number, r.status, r.tokens, r.tools), r.history.back()))
        .collect()
}
fn agents(t: &mut Tab, v: &Value) {
    let last = t.docs.last().and_then(|d| d.attempt.as_deref());
    let (true, Some(rows)) = (last.is_some_and(|a| a.id == t.turn), follow::crew(v)) else {
        return;
    };
    // Those of an answer that the assistant went on from stand in that one.
    let mut known: Vec<_> = t.own_chain().flat_map(|a| a.agents.clone()).collect();
    known.sort_by_key(|row| row.number);
    let news = agent_state(&known) != agent_state(&rows);
    if let Some(s) = t.ssh.as_mut() {
        s.sync.agents = Some(Instant::now());
        if !rows.is_empty() {
            s.previous_agents.clear();
        }
    }
    match news {
        true => t.crewed(t.turn, rows),
        false => t.share_crew(t.turn, rows),
    }
}
/// So often a session of its own may leave a question open before it counts as gone.
const MISSES: u8 = 4;
/// So many letters of what an assistant said about a failure are shown.
const REASON: usize = 241;
/// The link broke before the host could say that it has the message for the queue. It does have
/// it, so it does not stay in the box a second time.
fn added_after_all(t: &mut Tab) {
    let text = std::mem::take(&mut t.followups.unsure);
    let text = text.trim();
    let row = t.followups.queue.rows().last();
    let there = !text.is_empty() && row.is_some_and(|row| row.text.trim() == text);
    if there && t.pictures.is_empty() && t.draft.text().trim() == text {
        t.draft = Content::new();
        t.notice = "Mesajın uzaktaki sırada duruyor.".into()
    }
}
fn lost(t: &mut Tab) {
    use crate::follow::Action;
    if matches!(t.followups.pending, Some(crate::follow::Action::Handoff)) {
        t.transfer = None;
        if let Some(s) = &mut t.ssh {
            s.queue_version.clear();
        }
    }
    t.leave_terminal();
    if let Some(s) = &mut t.ssh {
        s.accepted_entry = None;
        s.beside = Default::default();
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
    if matches!(t.followups.pending, Some(Action::Add | Action::AddLive)) {
        t.followups.unsure = std::mem::take(&mut t.followups.submitted)
    }
    t.followups.pending = None;
    t.followups.submitted.clear();
    t.followups.restored.clear();
    t.followups.typing.clear();
    t.followups.pending_pictures.clear();
    t.followups.ready = false;
    t.drop_later();
    if !t.busy
        && t.ssh.as_ref().is_some_and(|s| s.live_turn != 0)
        && let Some(a) = t.attempt()
    {
        a.end = Some(Instant::now());
        a.status = Phase::Interrupted;
    }
    for a in t.crews() {
        a.agents.iter_mut().for_each(|agent| agent.lost())
    }
}
fn fail(t: &mut Tab, reason: &str, uncertain: bool) {
    let following = t.crew_goes_on();
    // What the assistant said by itself stands in the log, and no message is in doubt.
    let sent = t.busy && !t.open_attempt().is_some_and(|a| a.own);
    let queue_goes = uncertain && t.queue_goes();
    let left = t.left_alone().filter(|_| uncertain);
    lost(t);
    t.loading = false;
    if let Some(s) = &mut t.ssh {
        s.polling = false;
        s.cache_pending = false;
        s.tokens.clear();
        s.deciding.clear();
        s.sync.requested = false;
        s.uncertain |= uncertain && (sent || following && s.delivery.live_ticket().is_some());
        s.delivery.queue_went |= queue_goes;
        s.left = left.or(s.left.take());
        if std::mem::take(&mut s.replay_pending) {
            t.pending.clear();
            s.replay_pages.clear();
            t.busy = false;
        }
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
// An attach reply names a new host slot. Its first poll replays this turn
// from offset zero, including the roster, live tools, questions and metrics.
fn resume_worker(t: &mut Tab, v: &Value) -> bool {
    let (key, revision) = (number(v, "key"), number(v, "revision"));
    let session = get(v, "session");
    let Some(s) = t.ssh.as_mut() else {
        return false;
    };
    if t.busy
        || !s.uncertain
        || s.delivery.live_ticket().is_none()
        || key == 0
        || revision == 0
        || v["active"] != true
        || v["provider"] != t.chat.connection.provider().bin()
        || !session.is_empty()
            && (!safe_id(&session) || t.chat.id.as_ref().is_some_and(|id| id != &session))
    {
        return false;
    }
    if !t
        .docs
        .last()
        .and_then(|d| d.attempt.as_ref())
        .is_some_and(|a| a.id == t.turn)
    {
        return false;
    };
    s.key = key;
    s.revision = revision;
    s.offset = 0;
    s.tokens.clear();
    s.deciding.clear();
    s.quiet_polls = 0;
    s.last_poll = None;
    s.uncertain = false;
    s.asked = None;
    s.terminal.clear();
    if !session.is_empty() {
        t.chat.id = Some(session);
    }
    s.replay_pending = true;
    t.busy = true;
    // The host has the message, and with it the quotes that came back with the drop.
    if !t.ahead
        && let Some(sent) = t.carry.take()
    {
        t.quotes_told(sent)
    }
    // Clear the disconnect here. The attach snapshot can report a queue
    // failure before the first replay page arrives.
    t.error.clear();
    true
}

fn begin_replay(t: &mut Tab) -> Result<(), String> {
    let last = t
        .docs
        .last()
        .and_then(|d| d.attempt.as_ref())
        .filter(|a| a.id == t.turn)
        .ok_or("SSH yanıt sırası değişti. Geçmişi kontrol et.")?;
    let (input, start, started, roster_open, selected, own) = (
        last.input,
        last.start,
        last.started,
        last.roster_open,
        last.selected,
        last.own,
    );
    t.docs.pop();
    t.reflow();
    t.steps_begin();
    t.busy = true;
    // The live card and any typed answer still belong to this same turn.
    // A stop issued while the replay was in flight still applies to this turn.
    let cancelled = t.cancelled;
    t.begin_turn(String::new().into(), Some(input), started);
    t.cancelled = cancelled;
    if let Some(turn) = t.attempt() {
        turn.start = start;
        turn.roster_open = roster_open;
        turn.selected = selected;
        turn.own = own;
    }
    if let Some(sheet) = t.aides.open.as_mut().filter(|a| a.turn == t.turn) {
        sheet.far = Default::default();
        sheet.source = crate::aide::Source::Waits;
        sheet.anew();
    }
    Ok(())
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
    let page = page.unwrap_or_else(|| past::messages(r.messages));
    if page.is_empty() && !t.docs.is_empty() {
        return;
    }
    if older {
        t.put_before(page);
    } else {
        t.continuation = None;
        t.earlier = Default::default();
        t.quoted.clear();
        t.docs.clear();
        t.heights.clear();
        for d in page {
            t.add_doc(d)
        }
    }
}
/// The bridge sends each ACP chunk as a separate row. Join the opening
/// chunks only for a complete handoff, never ordinary messages or attachments.
pub(super) fn join_handoff(rows: &mut Vec<huddlemux_core::chat::Message>) {
    let chunks = rows
        .iter()
        .take_while(|m| m.user && m.mark.is_none() && m.at.is_none() && m.pictures == 0)
        .count();
    if chunks < 2 {
        return;
    }
    let text: String = rows[..chunks].iter().map(|m| m.text.as_str()).collect();
    if huddlemux_core::handoff::unpack(&text).is_some() {
        rows[0].text = text;
        rows.drain(1..chunks);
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
// A command acknowledgement and its acceptance poll may arrive in either
// order. Neither may roll back a later queue edit.
fn steer_version(s: &mut Target, v: &Value) {
    if v["queue_from"] == s.queue_version
        && let Some(next) = v["queue_version"].as_str().filter(|s| s.len() == 24)
    {
        s.queue_version = next.to_owned();
    }
}
fn sync_permits(t: &mut Tab, v: &Value) {
    const NONE_PENDING: &str = "Uzak bilgisayarda bekleyen izin isteği yok.";
    let s = t.ssh.as_mut().unwrap();
    let active = items(&v["permits"]);
    if v["permits"].is_array() {
        s.sync.permissions = Some(Instant::now());
        if std::mem::take(&mut s.sync.requested) && active.is_empty() && t.notice.is_empty() {
            t.notice = NONE_PENDING.into();
        } else if !active.is_empty() && t.notice == NONE_PENDING {
            t.notice.clear();
        }
    }
    // Only a visible card or an answer on its way can own a token. Cached
    // metadata alone must not suppress a still outstanding request.
    s.tokens.retain(|key, token| {
        (s.deciding.contains(key) || t.pending.iter().any(|p| p.key == *key && p.turn == t.turn))
            && active.iter().any(|p| p["token"] == *token)
    });
    s.deciding.retain(|key| s.tokens.contains_key(key));
    if !t.cancelled
        && t.pending
            .iter()
            .any(|p| p.left() == 0 && !s.tokens.contains_key(&p.key))
    {
        t.error = if v["patient"] == true || v["permit_seconds"].is_object() {
            "Uzak izin isteğinin süresi doldu.".into()
        } else {
            "İzin isteği 2 dakika yanıtsız kaldığı için reddedildi.".into()
        };
    }
    t.pending.retain(|p| s.tokens.contains_key(&p.key));
    if t.cancelled {
        return;
    }
    let mut requests = Vec::new();
    for p in active {
        let token = get(p, "token");
        if token.len() != 24 || s.tokens.values().any(|x| x == &token) {
            continue;
        }
        let Some(ask) = ask::read(p) else {
            t.error = UNSHOWN.into();
            continue;
        };
        let limit = v["permit_seconds"][&token]
            .as_u64()
            .map(Duration::from_secs)
            .or_else(|| (v["patient"] != true).then_some(PATIENCE));
        s.serial += 1;
        s.tokens.insert(s.serial, token);
        requests.push(Permit::of(t.id, t.turn, s.serial, ask, limit));
    }
    for request in requests {
        if request.ask.plan {
            proposed(t, &request.ask.detail)
        }
        notice(t, Output::Ask(request))
    }
}

fn update(t: &mut Tab, v: &Value) -> Result<(), String> {
    apply_frame(t, v, false)
}

fn apply_frame(t: &mut Tab, v: &Value, historical: bool) -> Result<(), String> {
    let r = reply(&v["reply"])?;
    let s = t.ssh.as_mut().unwrap();
    if s.revision != r.revision {
        return Ok(());
    }
    if !r.active {
        s.beside = own::Beside::of(v)
    }
    // Requests on a partial page are live. Never let replayed history
    // replace the host's current rights or the provider's actual mode.
    if !historical {
        t.counts_there(v);
        if t.busy
            && let Some(name) = v["mode"].as_str()
        {
            t.mode_told(huddlemux_core::mode::Mode::picked(name))
        }
    }
    t.left_there(v);
    t.servers_there(v);
    if let Some(words) = v["next"].as_str().filter(|_| !r.active && !t.busy) {
        t.next_told(words)
    }
    if !t.busy {
        agents(t, v);
        return Ok(());
    }
    let s = t.ssh.as_mut().unwrap();
    if s.offset + r.delta.len() != r.offset {
        return Err("SSH yanıt sırası değişti. Geçmişi kontrol et.".into());
    }
    let id = get(v, "session");
    if safe_id(&id) {
        if t.chat.id.as_ref().is_some_and(|old| *old != id) {
            return Err("Uzak oturum kimliği değişti.".into());
        }
        (t.chat.id, t.chat.fork) = (Some(id), None);
    }
    let live = get(v, "live_session");
    if safe_id(&live) {
        s.live_session = Some((t.turn, live));
    }
    if s.replay_pending {
        // Replay can paginate on tool boundaries before reaching the old text.
        // Advance the wire cursors without touching the visible interrupted turn.
        let old_len = t.docs.last().map_or(0, |d| d.raw.len());
        if r.active
            && (r.offset < old_len
                || v["left"] == true
                || r.offset == 0
                    && items(&v["tools"]).is_empty()
                    && items(&v["entries"]).is_empty()
                    && items(&v["permits"]).is_empty()
                    && items(&v["agents"]).is_empty())
        {
            if !r.delta.is_empty() || !items(&v["entries"]).is_empty() {
                if s.replay_pages.len() >= 128 {
                    return Err("SSH yanıt sırası değişti. Geçmişi kontrol et.".into());
                }
                s.replay_pages.push(v.clone());
            }
            s.offset = r.offset;
            t.steps_told(v, false);
            // The host sends the current requests even when its history is behind.
            sync_permits(t, v);
            return Ok(());
        }
        let pages = std::mem::take(&mut s.replay_pages);
        begin_replay(t)?;
        let s = t.ssh.as_mut().unwrap();
        s.replay_pending = false;
        s.offset = 0;
        for page in pages {
            apply_frame(t, &page, true)?;
        }
    }
    let own_send = t.open_attempt().is_some_and(|attempt| !attempt.own);
    let s = t.ssh.as_mut().unwrap();
    s.offset = r.offset;
    s.changed = number(v, "changed") as usize;
    // A streamed answer is independent proof of agent acceptance, even if
    // the receipt request or a later poll fails. So is a step of it.
    // A head observed on attach is still in the visible queue. Only the
    // receipt handler can retire that row and reconcile its local files.
    if !r.delta.is_empty() || delivery::Delivery::shows_steps(v) {
        if own_send {
            s.delivery.recover = None;
        }
        match s.delivery.claimed {
            Some(_) => drop(s.delivery.accepted_claim()),
            None if s.delivery.active_entry.is_some() => s.delivery.sooner(Duration::ZERO),
            None => {}
        }
    }
    if !r.active && t.notice == "Durdurma isteği alındı. Sonuç bekleniyor." {
        t.notice.clear();
    }
    let mut receipt = None;
    let serial = number(v, "steer_serial");
    let mut steering = v["steering"].as_str().unwrap_or_default();
    if s.ahead.joined() && t.followups.direction.is_some() {
        // The host has counted it already. Another one may have been accepted before it.
        s.steer_serial = serial;
        if steering == "accepted" && !s.delivery.matches_steer(v) {
            steering = ""
        }
    }
    // Stop may cross an earlier receipt. Honor that exact receipt, but never
    // start a new direction while stopping.
    let received =
        serial == s.steer_serial && t.followups.direction.is_some() && steering == "accepted";
    if serial >= s.steer_serial && (!t.cancelled || received) {
        let skipped = serial > s.steer_serial && t.followups.direction.is_some();
        // Two windows can race to reserve the same serial on a persistent turn.
        // A poll may see the winner before the losing request returns.
        let other = received
            && (!s.delivery.matches_steer(v)
                || t.followups.steered_id().is_some() && !v["steer_delivery_id"].is_string());
        if other {
            s.delivery.acknowledged(false);
        }
        s.steer_serial = serial;
        let f = &mut t.followups;
        // The bridge leaves the status empty until the provider acknowledges it.
        // The next direction may be staged in the meantime.
        if other || skipped || steering == "unknown" {
            unconfirmed_direction(t);
        } else {
            if f.direction.is_none() {
                f.can_steer = matches!(steering, "ready" | "accepted");
            }
            if steering == "accepted"
                && let Some(text) = f.direction.take()
            {
                s.delivery.accepted();
                if let Some(id) = f.steered_id() {
                    steer_version(s, v);
                    s.delivery.accepted_steer(id);
                    s.accepted_entry = f.pending.is_some().then_some(id);
                }
                // Older hosts do not supply positions and keep the original order.
                let at = number(v, "steer_at") as usize;
                receipt = Some((at, number(v, "steer_row"), text));
            }
        }
    }
    let s = t.ssh.as_mut().unwrap();
    s.sync.chat = Some(Instant::now());
    if s.told != r.notice {
        s.told.clone_from(&r.notice);
        // A host that knows the list of servers sends it as well.
        let listed = v["servers"].is_array() && servers::told(&r.notice);
        if !r.notice.is_empty() && !listed {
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
    if !historical {
        sync_permits(t, v);
    }
    // After the receipt of a message: the host tells what is still open behind it.
    t.questions_stand(ask::standing(v));
    let plan = v["proposal"].as_str().unwrap_or_default();
    proposed(t, &huddlemux_core::model::safe(plan));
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
    t.changed_there(v);
    if t.followups.direction.is_some() {
        // The final poll can overtake an in-flight image upload or receipt.
        // Done will restore the row and ignore any stale transfer result.
        t.ssh.as_mut().unwrap().delivery.acknowledged(false);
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
        let mut r = r;
        if t.chat.connection.profile().is_some() && matches!(t.order, Some(Command::Open(true))) {
            join_handoff(&mut r.messages);
        }
        history(t, r, false)
    }
    let code = get(v, "failure");
    if !code.is_empty() {
        let mut f = Failure::from_code(&code);
        // An older host does not send it.
        f.number = v["failure_number"].as_i64().filter(|&n| n != 0);
        f.retry_after = v["retry"].as_u64();
        notice(t, Output::Notice(Event::Failure(f)));
        let words = get(v, "failure_reason");
        if !words.is_empty() {
            let words: String = words.chars().take(REASON).collect();
            let words = huddlemux_core::model::clean(&words);
            notice(t, Output::Notice(Event::Reason(words)))
        }
    }
    notice(
        t,
        Output::Done(
            Box::new(t.chat.clone()),
            if code.is_empty() { Ok(()) } else { Err(why) },
        ),
    );
    let stands = !code.is_empty() && t.failed_there();
    if let Some(s) = &mut t.ssh {
        if code.is_empty() && s.delivery.claimed.is_some() {
            s.delivery.accepted_claim();
        }
        if stands || own_send && code.is_empty() && !t.cancelled && v["refused"] != true {
            s.delivery.recover = None;
        }
        if stands {
            s.delivery.failed_entry = s.delivery.claimed_row().map(|(row, _)| row.id)
        }
        if let Some(draft) = s.delivery.finished() {
            restore_delivery(t, draft);
        }
    }
    restore_claim(t);
    if t.followups.pending.is_some() || t.followups.queue.paused {
        t.followups.ready = false;
    }
    if t.chat.suggests && code.is_empty() {
        t.next_hoped();
        if let Some(words) = v["next"].as_str() {
            t.next_told(words)
        }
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
        hud.effort.clear();
        hud.context = None;
        hud.capacity = None;
        hud.measured = None;
    }
    if let Some(effort) = v["effort"].as_str() {
        hud.effort = effort.to_owned();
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
                    hour: 0,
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
    let delta = safe(v["delta"].as_str().unwrap_or(""));
    let first = s.live_turn != number(v, "turn");
    s.sync.chat = Some(Instant::now());
    s.live_turn = number(v, "turn");
    let end = number(v, "offset") as usize;
    s.offset = end;
    // What is left of the steps comes with the next answers, and belongs to this turn.
    let done = v["done"] == true && v["left"] != true;
    if first {
        let raw = safe(v["prompt"].as_str().unwrap_or(""));
        let mut prompt = raw.as_str();
        let mut continued = false;
        if let Some((quotes, words)) = huddlemux_core::handoff::unpack(&raw) {
            prompt = words;
            if t.docs.is_empty() {
                for (user, text) in quotes {
                    t.add_doc(crate::app::Doc::quote(user, text));
                }
                continued = true;
            }
        }
        t.steps_begin();
        if !continued
            && v["done"] == true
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
        t.told_anew(prompt, v);
        let draft = std::mem::take(&mut t.draft);
        t.turn += 1;
        let input = t
            .docs
            .last()
            .filter(|d| !continued && d.user && d.raw == prompt)
            .map(|_| t.turn);
        // The watch may attach in the middle of the turn: no send time.
        let index = t.docs.len();
        t.begin_turn(prompt.into(), input, None);
        if continued && input.is_none() {
            t.docs[index].continued = true;
        }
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
            // On the page of the computers it is about the shared chat.
            Msg::Cancel if self.page != Page::Remote && t.busy => {
                let (key, rev, starting) = (s.key, s.revision, s.starting);
                let t = self.tab();
                t.cancelled = true;
                // Stop unsent bytes now. Keep the row until we know whether
                // an instruction that crossed Stop was actually accepted.
                t.followups.live_upload = None;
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
                // A session of its own does not end with its chat, and the user has said yes
                // to the end of what works there.
                let release = match t.works() && s.delivery.live_ticket().is_some() {
                    true => self.ssh_interrupt(id).chain(release),
                    false => release,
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
                self.parts_with(self.active);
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
            t.state.effort.clear();
            if let Some(s) = &mut t.ssh {
                s.effort_known = true
            }
        }
        focus()
    }
    pub fn ssh_subscription(&self) -> Option<iced::Subscription<Msg>> {
        let mut interval = 1000;
        let mut need = self.waits_for_sleeper();
        for t in &self.tabs {
            if let Some(s) = &t.ssh {
                if !s.lost {
                    need = true;
                    if t.busy || (!s.terminal.is_empty() && !s.released) {
                        interval = 120;
                        break;
                    }
                } else if !self.ssh.testing
                    && let Some(link) = self.ssh.links.get(&s.space)
                    && !self.ssh.disconnected.contains(&link.profile.id())
                    && self
                        .ssh
                        .auto_retries
                        .get(&link.profile.id())
                        .is_none_or(|(tries, _)| *tries < self.ssh_most(&s.space))
                {
                    need = true;
                }
            }
        }
        need.then(|| iced::time::every(Duration::from_millis(interval)).map(|_| message(Ui::Pulse)))
    }
    /// The agent of a chat starts anew with a new connection, in its first mode. The one that
    /// the chat had stays where the next message can bring it along, as with the others.
    pub(super) fn offers_again(&mut self, i: usize, space: &str) {
        let t = &self.tabs[i];
        let model = t.chat.model.as_deref();
        let options = self.cached_acp_options(t.chat.connection, Some(space), model);
        let brings = self.ssh.links.get(space).is_some_and(|l| l.knows(OWN));
        let t = &mut self.tabs[i];
        t.options_ready = false;
        if t.chat.connection.profile().is_some() {
            let had = std::mem::take(&mut t.options.mode.current);
            t.options = options.unwrap_or_default();
            if brings {
                t.options.mode.current = had
            }
        }
    }
    /// What the agent offered last, in whatever chat. The mode of that chat says nothing about
    /// another one.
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
        s.mode.current.clear();
        if let Some(m) = current_model.filter(|m| !m.is_empty()) {
            if m != s.model.current {
                s.effort = OptionList::default();
            }
            s.model.current = m.to_owned();
        }
        Some(s)
    }
    pub(super) fn ssh_cached_story(
        &mut self,
        id: u64,
        serial: u64,
        turn: u64,
        session: &str,
        cached: Option<(String, Value)>,
    ) -> Task<Msg> {
        if let Some((stamp, v)) = cached
            && let Some(t) = self.tabs.iter_mut().find(|t| t.id == id && t.turn == turn)
            && t.ssh
                .as_ref()
                .is_some_and(|s| s.cache_pending && !s.lost && s.cache_id == serial)
            && t.loading
            && !t.busy
            && t.docs.is_empty()
            && t.chat.id.as_deref() == Some(session)
            && let Ok(r) = history_reply(&v)
            && let Ok(first) = t.takes_page(v, &r.older)
        {
            t.begin_far(&first);
            history(t, r, false);
            if let Some(s) = &mut t.ssh {
                s.cached_stamp = stamp;
            }
            t.loading = true;
            t.reads_steps(false);
        }
        Task::none()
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
        self.ssh.cache_serial += 1;
        let serial = self.ssh.cache_serial;
        let cache = if !older
            && t.docs.is_empty()
            && let Some(session) = t.chat.id.clone()
        {
            let space = s.space.clone();
            let bin = t.chat.connection.provider().bin().to_owned();
            let turn = t.turn;
            blocking(
                move || {
                    let v = crate::fast_cache::load_story(&space, &bin, &session, &steps_word);
                    (session, v)
                },
                move |(session, v)| message(Ui::CachedStory(id, serial, turn, session, v)),
            )
        } else {
            Task::none()
        };
        if !older && let Some(s) = &mut t.ssh {
            if t.docs.is_empty() || s.cache_look != Some(look) {
                s.cached_stamp.clear();
            }
            s.cache_look = Some(look);
            s.cache_pending = t.docs.is_empty() && t.chat.id.is_some();
            s.cache_id = serial;
            s.delivery.reviewing = None;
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
        Task::batch([self.ssh_request(id, Op::Read(older), req), cache])
    }
    pub fn ssh_dispatch(&mut self, cmd: Command, retry: Option<u64>) -> Task<Msg> {
        let t = self.current();
        let Some(s) = &t.ssh else { return Task::none() };
        if t.occupied() || t.brings() && matches!(cmd, Command::Send(_)) {
            return Task::none();
        }
        if s.delivery.claimed.is_some() || s.delivery.active_entry.is_some() {
            self.tab().error =
                "Önce bağlantıyı, yazma iznini ve bekleyen işlemleri kontrol et.".into();
            return Task::none();
        }
        let alone = self.goes_alone(&cmd);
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
            Command::Send(Message { text, pictures }) => {
                let carry = t.carry.as_ref().filter(|_| !alone);
                let body = carry.map_or_else(|| text.clone(), |c| format!("{}{text}", c.prefix));
                if body.trim().is_empty()
                    || body.len() > carry.map_or(96 * 1024, |c| c.available(pictures.len()))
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
            && let Some(limit) = self.agent_limit()
        {
            let key = huddlemux_core::remote::bridge::SUBAGENT_LIMIT;
            if !self.ssh_link().is_some_and(|l| l.knows(key)) {
                self.tab().error = "Alt ajan sınırı için uzak bilgisayarda Huddlemux’u güncelle veya sohbette Varsayılan’ı seçip genel SSH sınırını temizle. Mesaj gönderilmedi.".into();
                return Task::none();
            }
            req[key] = json!(limit);
        }
        // An older host starts them as before. The page of a new chat says so.
        if matches!(cmd, Command::Send(_)) && self.agents_off() {
            req[huddlemux_core::subagents::FEATURE] = json!(true)
        }
        let hands = self.hands();
        if matches!(cmd, Command::Send(_)) && hands != Default::default() {
            req[huddlemux_core::hands::FEATURE] =
                serde_json::from_str(&hands.encode()).unwrap_or_default()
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
        if let Some(entry) = &s.claim {
            req["entry"] = json!(entry.id);
            req["version"] = json!(s.queue_version);
            req["session"] = json!(t.chat.id);
        }
        req["effort"] = json!(t.chat.effort.as_deref().unwrap_or("auto"));
        // Over there runs the program, so its memory is the one that counts.
        req[RESTS] = json!(crate::suite::resources::rest(self.prefs.idle_minutes));
        if self.wants_next(t) && self.ssh_link().is_some_and(|l| l.knows(NEXT)) {
            req["suggests"] = json!(true)
        }
        // An older host leaves it alone.
        req[huddlemux_core::awake::WISH] = json!(self.prefs.far.awake);
        if t.governed() && matches!(cmd, Command::Send(_)) {
            req["mode"] = json!(t.wanted().name());
            req["plan"] = json!(t.rights.plan)
        }
        let own = &t.options.mode.current;
        if t.chat.connection.profile().is_some()
            && matches!(cmd, Command::Send(_))
            && !own.is_empty()
            && self.ssh_link().is_some_and(|l| l.knows(OWN))
        {
            req[OWN] = json!(own)
        }
        let track = matches!(cmd, Command::Send(_))
            && self.ssh_link().is_some_and(|l| l.knows("delivery-v1"));
        let persistent = self.lasts();
        self.size_goes_far(&mut req, matches!(cmd, Command::Send(_)));
        let t = self.tab();
        if track && let Err(e) = t.ssh.as_mut().unwrap().delivery.issue(&mut req, persistent) {
            t.error = e;
            return Task::none();
        }
        t.order = match &cmd {
            Command::Open(history) => Some(Command::Open(*history)),
            _ => None,
        };
        t.leave_terminal();
        t.chat.suggests = req["suggests"] == true;
        t.rest_begins();
        t.turn += 1;
        if matches!(cmd, Command::Send(_)) {
            t.arm();
            let mode = t.chat.mode;
            t.ssh.as_mut().unwrap().sent_mode = mode
        }
        t.steps_begin();
        let s = t.ssh.as_mut().unwrap();
        // Keep the local files until agent acceptance. A server receipt
        // only confirms reservation, and reconnect may replace all docs.
        if let Command::Send(message) = &cmd {
            if let Some(entry) = &s.claim {
                s.delivery.claimed = Some((entry.clone(), message.pictures.clone()));
                if track {
                    s.delivery.submitted(entry.id);
                } else {
                    s.delivery.forget_upload();
                }
                s.delivery.legacy_claim = false;
            } else if track {
                s.delivery.sent_at = t.turn;
                s.delivery.recover = Some(message.clone());
            }
        }
        s.follow.step_back();
        s.offset = 0;
        s.starting = true;
        s.unsure = false;
        s.steer_serial = 0;
        s.accepted_entry = None;
        s.ahead = Default::default();
        s.changed = 0;
        s.polling = true;
        (s.uncertain, s.left) = (false, None);
        s.tokens.clear();
        s.deciding.clear();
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
            if t.docs.is_empty() && !t.named {
                t.title = huddlemux_core::naming::of(&message.text)
            }
            t.quotes_leave(alone);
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
    pub(crate) fn ssh_interrupt(&self, id: u64) -> Task<Msg> {
        let Some(s) = self
            .tabs
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.ssh.as_ref())
        else {
            return Task::none();
        };
        self.ssh_request(id, Op::Cancel, wire(Request::Cancel(s.key, s.revision)))
    }
    pub(super) fn ssh_pulse(&mut self) -> Task<Msg> {
        // A chat that is followed is asked for with each pulse. It waits for the next one.
        let look = Task::batch([self.ssh_look_again(), self.wake_again()]);
        let mut queue = Vec::new();
        let mut reconnect_profile: Option<Profile> = None;
        let spaces = self.ssh.links.keys();
        let waited = spaces.filter(|space| self.automation_waits_for(space));
        let waited: Vec<String> = waited.cloned().collect();
        let [free, patient] = [false, true].map(|waited| self.ssh_may_return(waited));
        for t in &mut self.tabs {
            let watched = t.shows_crew(t.turn);
            // The end of the turn is known, so the next one can be told.
            let over = t.open_attempt().is_none();
            let crew = !watched && t.crew_goes_on();
            let hopes = t.hopes();
            let link = t.ssh.as_ref().and_then(|s| self.ssh.links.get(&s.space));
            if let Some(ask) = t.left_due(link) {
                queue.push((t.id, Op::Reattach, ask));
                continue;
            }
            let Some(s) = t.ssh.as_mut() else { continue };
            let closed = self.ssh.links.get(&s.space).is_none_or(|l| l.pipe.closed());
            if closed {
                if matches!(self.popup, Some(Popup::SshAccess(id) | Popup::SshRuns(id)) if id == t.id)
                {
                    self.popup = None;
                    self.popup_at = None;
                }
                let space = s.space.clone();
                if !s.lost {
                    s.lost = true;
                    t.approval = None;
                    fail(t, "", true);
                }
                let waited = waited.contains(&space);
                if !cfg!(test)
                    && if waited { patient } else { free }
                    && reconnect_profile.is_none()
                    && let Some(profile) = self.ssh.links.get(&space).map(|l| l.profile.clone())
                    && !self.ssh.disconnected.contains(&profile.id())
                {
                    let key = profile.id();
                    let ends = self.ssh.retry_errors.contains_key(&key);
                    let entry = self
                        .ssh
                        .auto_retries
                        .entry(key)
                        .or_insert((0, Instant::now() - Duration::from_secs(60)));
                    let most = super::returns::most(waited, ends);
                    if entry.0 < most
                        && entry.1.elapsed() >= super::returns::backoff(entry.0, waited)
                    {
                        entry.0 += 1;
                        entry.1 = Instant::now();
                        reconnect_profile = Some(profile);
                    }
                }
                continue;
            }
            if s.lost || s.reattach {
                continue;
            }
            if self
                .ssh
                .links
                .get(&s.space)
                .is_some_and(|l| l.knows("delivery-v1"))
            {
                if let Some(req) = s.delivery.due() {
                    queue.push((t.id, Op::Receipt, req))
                }
                if let Some(req) = s.delivery.prior_due() {
                    queue.push((t.id, Op::PriorReceipt, req))
                }
            }
            if s.polling || s.key == 0 || t.loading {
                continue;
            }
            let interval = if t.busy { 480 } else { 2400 };
            let delay = (120u64 << (s.quiet_polls / 4).min(5)).min(interval);
            if s.quiet_polls >= 4
                && !t.cancelled
                && t.pending.is_empty()
                && t.approval.is_none()
                && t.followups.direction.is_none()
                && s.last_poll
                    .is_some_and(|at| at.elapsed() < Duration::from_millis(delay))
            {
                continue;
            }
            s.last_poll = Some(Instant::now());
            if !s.terminal.is_empty() && !s.released {
                s.polling = true;
                let ask = json!({
                    "op":"watch","turn":s.live_turn,"terminal":s.terminal,"offset":s.offset,"over":over
                });
                queue.push((t.id, Op::Watch, ask))
            } else if t.busy || crew || s.beside != own::Beside::Nothing || hopes {
                s.polling = true;
                queue.push((
                    t.id,
                    Op::Poll,
                    wire(Request::Poll(s.key, s.revision, s.offset)),
                ))
            }
        }
        let recovery = if let Some(profile) = reconnect_profile {
            // Once is enough. The chat says for how long it goes on.
            let tries = self.ssh.auto_retries.get(&profile.id());
            let first = tries.is_none_or(|(n, _)| *n == 1);
            let reconnect = self.ssh_reconnect(profile);
            let words = "SSH bağlantısı koptu, otomatik yeniden bağlanılıyor…";
            let note = first.then(|| self.toast(Toast::new(words)));
            Task::batch([reconnect, note.unwrap_or_else(Task::none)])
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
        queue.extend(self.far_chore_due());
        queue.extend(self.far_servers_due());
        queue.extend(self.runs_due());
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
    pub(crate) fn ssh_request(&self, id: u64, op: Op, req: Value) -> Task<Msg> {
        self.ssh_request_after(id, op, req, || Ok(()))
    }
    pub(crate) fn ssh_request_after(
        &self,
        id: u64,
        op: Op,
        mut req: Value,
        before: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) -> Task<Msg> {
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
        let rows = match op {
            Op::Queue => t.followups.queue.rows().to_vec(),
            _ => Vec::new(),
        };
        let bin = t.chat.connection.provider().bin();
        let mut new = json!({"op":"new","provider":bin,"project":root});
        t.names_origin(&mut new);
        if !t.chat.account.usual() {
            new["account"] = json!(t.chat.account.to_string())
        }
        req["project"] = json!(root);
        req["key"] = json!(s.key);
        req["revision"] = json!(s.revision);
        self.asks_steps(op, link, s, &mut req);
        let upload = if matches!(op, Op::Steer(_)) {
            let f = &t.followups;
            f.live_upload
                .as_ref()
                .zip(f.steered_id())
                .map(|(upload, id)| (upload.way(), f.pictures(id).to_vec()))
        } else {
            None
        };
        if op == Op::Run
            && link.knows(huddlemux_core::persona::FEATURE)
            && let Some(own) = self.extra.persona.sent()
        {
            req[huddlemux_core::persona::FEATURE] = own
        }
        blocking(
            move || {
                before()?;
                if fresh {
                    let (_, new) = pipe.exchange(new)?;
                    req["key"] = new["key"].clone();
                }
                if let Some((way, paths)) = upload {
                    let ids = files::carry(&pipe, &root, &paths, &way, true)?;
                    if way.stop.load(Ordering::Acquire) {
                        for file in ids {
                            let _ = pipe.exchange(
                                json!({"op":"file","project":root,"file":file,"drop":true}),
                            );
                        }
                        return Err(String::new());
                    }
                    req["files"] = json!(ids);
                }
                let key = req["key"].clone();
                let of_queue = op == Op::Queue || req["entry"].is_u64();
                let (seq, mut v) = match of_queue {
                    true => ahead::asks(&pipe, req, &rows)?,
                    false => pipe.exchange(req)?,
                };
                if op == Op::Run {
                    v["_key"] = key
                }
                Ok((seq, v))
            },
            move |r| message(Ui::Result(g, space.clone(), id, turn, op, r)),
        )
    }
    pub(super) fn attached_queue(&mut self, id: u64, reply: &Value) {
        let Some(queue) = reply.get("queue") else {
            return;
        };
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let link = t.ssh.as_ref().and_then(|s| self.ssh.links.get(&s.space));
        let claims = link.is_some_and(|l| l.knows(lasting::CLAIMS));
        let unchanged = ahead::same_waiting(queue, t.followups.saved_rows());
        match restore_queue(t, queue, true) {
            Ok(deferred) => {
                added_after_all(t);
                let safe = claims && deferred.is_empty() && t.notice != QUEUE_CHANGED;
                t.queue_again(queue, safe, unchanged);
                self.keep.defer_queue_edits(t, deferred);
                self.keep.queue_read(id);
            }
            Err(reason) => {
                t.followups.halt();
                // The rows are still waiting for reconciliation. An empty
                // visible queue would otherwise become ready on completion.
                t.followups.queue.paused = true;
                t.followups.ready = false;
                t.error = reason;
            }
        }
    }
    fn after_attach_failed(&mut self, id: u64) -> Task<Msg> {
        let target = self
            .tabs
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.ssh.as_ref());
        if target.is_some_and(|s| s.key == 0) {
            self.ssh_rediscover(id)
        } else {
            self.ssh_read(id, false)
        }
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
        link.write_asked &= op != Op::Grant;
        if op == Op::Grant
            && let Ok((seq, reply)) = &result
        {
            apply_grant(&mut link.grant_seq, &mut link.write, *seq, reply);
        }
        if op == Op::Grant
            && self.tabs.iter().any(|t| {
                t.ssh
                    .as_ref()
                    .is_some_and(|s| s.space == space && s.reattach)
            })
        {
            let writable = link.write;
            let mut actions = Vec::new();
            for tab in &mut self.tabs {
                let Some(s) = tab
                    .ssh
                    .as_mut()
                    .filter(|s| s.space == space && s.reattach && !s.lost)
                else {
                    continue;
                };
                let ticket = s
                    .delivery
                    .live_ticket()
                    .filter(|_| writable)
                    .map(|id| s.delivery.attaches(id));
                if ticket.is_none() {
                    s.reattach = false;
                    tab.loading = false;
                }
                actions.push((tab.id, ticket));
            }
            return Task::batch(actions.into_iter().map(|(tab, ticket)| match ticket {
                Some(ticket) => self.ssh_request(tab, Op::Reattach, ticket),
                None => self.after_attach_failed(tab),
            }));
        }
        let front = self.tabs[self.active].id == id;
        let active = front && self.page == Page::Chat;
        let differs = front && on_git;
        if matches!(op, Op::Read(_))
            && let Some(t) = self.tabs.iter_mut().find(|t| t.id == id && t.turn != turn)
            && t.ssh.as_ref().is_some_and(|s| s.space == space)
        {
            // Another turn has begun meanwhile. This page is dropped, and nobody waits for it.
            t.loading = false
        }
        let Some(t) = self.tabs.iter_mut().find(|t| {
            // A terminal there may have begun a turn since Git was asked about.
            t.id == id
                && (t.turn == turn
                    // The queue belongs to the chat. A turn that the assistant began by itself
                    // can come or go meanwhile, and nothing else would end the wait for it.
                    || op == Op::Queue && t.followups.pending.is_some()
                    || matches!(
                        op,
                        Op::Work(_) | Op::Ledger | Op::Receipt | Op::PriorReceipt
                    ))
                && t.ssh.as_ref().is_some_and(|s| s.space == space && !s.lost)
        }) else {
            return Task::none();
        };
        if op == Op::Run
            && let Ok((_, told)) = &result
            && told.get("conflict").is_some()
        {
            let again = self.begins_again(id, told);
            let changed = Err(ahead::CHANGED.into());
            return again.unwrap_or_else(|| self.ssh_reply(g, space, id, turn, op, changed));
        }
        let worked = t.busy;
        if op == Op::Reattach {
            let s = t.ssh.as_mut().unwrap();
            if !std::mem::take(&mut s.reattach) {
                return Task::none();
            }
            t.loading = false;
            if link.write
                && let Ok((_, v)) = result
                && (t.left_again(&v) || resume_worker(t, &v))
            {
                t.taken_up();
                let stop = t.stop_unheard().then(|| self.ssh_interrupt(id));
                self.attached_queue(id, &v);
                let stop = stop.unwrap_or_else(Task::none);
                return Task::batch([stop, self.ssh_pulse()]);
            }
            t.not_taken_up();
            return self.after_attach_failed(id);
        }
        if op == Op::Runs {
            return match result {
                Ok((_, told)) => self.runs_told(id, &told),
                // Its log is followed all the same. What never went out is asked again.
                Err(why) => {
                    if why == transport::FULL {
                        t.ssh.as_mut().unwrap().sought = 0
                    }
                    Task::none()
                }
            };
        }
        if matches!(op, Op::Receipt | Op::PriorReceipt) {
            let d = &mut t.ssh.as_mut().unwrap().delivery;
            if let Ok((_, v)) = &result
                && !d.matches(v)
            {
                if let Some((sent_at, draft)) = d.prior_reply(v) {
                    return_draft(t, sent_at, draft, UNCONFIRMED);
                }
                return Task::none();
            }
            if op == Op::PriorReceipt || turn != t.turn {
                return Task::none();
            }
            let s = t.ssh.as_mut().unwrap();
            let mut restore = None;
            let mut unsent_files = None;
            let mut read_session = false;
            if let Ok((_, v)) = result {
                s.delivery.received(&v, t.busy);
                if s.delivery.for_run(&v)
                    && v["delivery"] == "accepted"
                    && let Some(entry) = s.delivery.accepted_claim()
                {
                    // An observed worker may have used a different desktop.
                    // Its receipt says nothing about our unsubmitted files.
                    let ours = s.delivery.retire_upload() == Some(entry);
                    if !ours
                        && !t.followups.pictures(entry).is_empty()
                        && let Some(row) = t.followups.queue.rows().iter().find(|r| r.id == entry)
                    {
                        unsent_files = Some((
                            row.clone(),
                            Message {
                                text: row.text.clone(),
                                pictures: t.followups.pictures(entry).to_vec(),
                            },
                        ));
                    }
                    t.followups.queue.remove(entry);
                    // During reconnect the visible queue is empty but other
                    // rows' files are waiting for the first fresh snapshot.
                    if ours || unsent_files.is_some() {
                        t.followups.insert_pictures(entry, Vec::new());
                    }
                }
                if s.delivery.for_run(&v) && !t.busy {
                    use delivery::Outcome;
                    let outcome = s.delivery.outcome();
                    if !s.reattach
                        && t.chat.id.is_none()
                        && (v["delivery"] == "failed"
                            || v["delivery"] != "accepted"
                                && matches!(outcome, Some(Outcome::Failed | Outcome::Cancelled)))
                    {
                        s.uncertain = false;
                    }
                    if s.uncertain
                        && matches!(
                            outcome,
                            Some(Outcome::Failed | Outcome::Interrupted | Outcome::Cancelled)
                        )
                        && t.notice.is_empty()
                    {
                        t.notice = s.delivery.label().into();
                    }
                    if matches!(v["delivery"].as_str(), Some("unknown" | "failed")) {
                        restore = s.delivery.recover.take();
                    } else if v["delivery"] != "accepted" && !s.delivery.awaiting_receipt() {
                        restore = s.delivery.receipt_error(false);
                    }
                    if v["delivery"] == "accepted"
                        && v["provider"] == t.chat.connection.provider().bin()
                        && s.uncertain
                        && !s.reattach
                    {
                        let session = get(&v, "session");
                        if safe_id(&session)
                            && t.chat.id.as_ref().is_none_or(|prior| prior == &session)
                        {
                            if outcome == Some(Outcome::Done) {
                                s.uncertain = false;
                            }
                            if s.key == 0 {
                                // The first turn may have acquired its session ID after the
                                // reconnect list was built. Keep it even if the log is late.
                                if let Some(row) = link.rows.iter().find(|r| {
                                    r["session"] == session && r["provider"] == v["provider"]
                                }) {
                                    s.key = number(row, "key");
                                    s.revision = number(row, "revision");
                                    s.terminal = get(row, "terminal");
                                }
                                t.chat.id = Some(session);
                                read_session = true;
                            }
                        }
                    }
                }
            } else {
                restore = s.delivery.receipt_error(t.busy);
            }
            if let Some(draft) = restore {
                restore_delivery(t, draft);
            }
            if let Some((row, draft)) = unsent_files {
                if t.fits_recovered_draft(&draft.text, draft.pictures.len()) {
                    t.comes_back(draft);
                    t.notice = QUEUE_CHANGED.into();
                } else {
                    self.keep.defer_queue_edits(t, vec![(row, draft)]);
                    self.keep.queue_read(t.id);
                }
            }
            restore_claim(t);
            if read_session && t.ssh.as_ref().is_some_and(|s| s.key == 0) {
                return self.ssh_rediscover(id);
            }
            if read_session {
                return self.ssh_read(id, false);
            }
            if let Some(req) = failed_from_queue(t, link) {
                return self.ssh_request(id, Op::Queue, req);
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
        if let Op::ChoreLog(look) = op {
            self.chore_told(id, look, result.map(|(_, v)| v));
            return Task::none();
        }
        if let Op::Servers(order) = op {
            let told = result.as_ref().map(|(_, v)| v).map_err(String::as_str);
            self.servers_told(id, order, told);
            return Task::none();
        }
        if op == Op::Queue {
            match t.followups.pending {
                Some(crate::follow::Action::Handoff) => {
                    return self.handed_off_queue(id, result.map(|(_, v)| v));
                }
                Some(crate::follow::Action::Import) => {
                    t.imported_queue(result.map(|(_, v)| v));
                    return Task::none();
                }
                _ => {}
            }
            if let Ok((_, told)) = &result
                && told.get("conflict").is_some()
            {
                t.followups.rejected_write();
                queue_reply(t, Err(ahead::CHANGED.into()));
                self.queue_differs(id, told);
                return Task::none();
            }
            if let Err(e) = &result
                && (e.starts_with(ahead::CONFLICT) || e == transport::FULL)
            {
                // The refresh can itself fail after a definitive CAS rejection.
                t.followups.rejected_write();
            }
            let deferred = queue_reply(t, result.map(|(_, v)| v));
            self.keep.defer_queue_edits(t, deferred);
            let interrupt = std::mem::take(&mut t.followups.interrupt_add);
            if interrupt && t.busy {
                if t.can_interrupt()
                    && writable(t, link)
                    && (!t.has_ssh_agent_limit(&self.prefs)
                        || link.knows(huddlemux_core::remote::bridge::SUBAGENT_LIMIT))
                    && t.followups.queue.rows().len() == 1
                    && t.followups.queue.rows()[0].turn == turn
                    // The one that was to be stopped, not one that began after it.
                    && t.turn == turn
                {
                    t.interrupt_head();
                    return self.ssh_interrupt(id);
                }
                t.followups.halt();
            }
            if let Some((op, req)) = pump(t, link) {
                return self.ssh_request(id, op, req);
            }
            return Task::none();
        }
        // After a no the mode of before goes on, and the box says so. Another one can have
        // been picked meanwhile.
        if op == Op::Mode {
            t.mode_heard(result.err());
            return match t.mode_request() {
                Some(req) => self.ssh_request(id, Op::Mode, req),
                None => Task::none(),
            };
        }
        // Whether it has ended is told by the rows of the sub-agents.
        if op == Op::EndAgent {
            return Task::none();
        }
        if op == Op::Listen {
            let begun = t.listens(result.as_ref().map(|(_, v)| v).map_err(String::as_str));
            if !begun {
                return Task::none();
            }
            let s = t.ssh.as_mut().unwrap();
            if let Some(row) = link.rows.iter_mut().find(|r| number(r, "key") == s.key) {
                row["revision"] = json!(s.revision);
            }
            if t.cancelled {
                let req = wire(Request::Cancel(s.key, s.revision));
                return self.ssh_request(id, Op::Cancel, req);
            }
            return self.ssh_pulse();
        }
        if let Op::Steer(expected) = op {
            let s = t.ssh.as_mut().unwrap();
            if s.steer_serial != expected || t.followups.direction.is_none() {
                return Task::none();
            }
            if let Ok((_, told)) = &result
                && told.get("conflict").is_some()
            {
                return self.steer_refused(id, expected, told);
            }
            if let Ok((_, v)) = &result
                && s.delivery.matches(v)
            {
                steer_version(s, v);
                s.ahead.heard();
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
                if e == transport::FULL && matches!(op, Op::Poll | Op::Watch) {
                    t.ssh.as_mut().unwrap().polling = false;
                    return Task::none();
                }
                // Only what could come next was asked for. That is no loss.
                if op == Op::Poll && t.hope_fails() {
                    t.ssh.as_mut().unwrap().polling = false;
                    return Task::none();
                }
                if op == Op::Cancel && t.followups.interrupt.is_some() {
                    t.followups.halt();
                }
                if op == Op::Cancel && t.busy {
                    // It works on. It can be stopped again, and asks again what it waits for.
                    t.cancelled = false;
                    if t.notice == crate::app::STOPPING {
                        t.notice.clear()
                    }
                    if let Some(s) = &mut t.ssh {
                        s.tokens.clear()
                    }
                }
                if op == Op::Run && t.ssh.as_ref().unwrap().delivery.pending_send() {
                    let s = t.ssh.as_mut().unwrap();
                    s.starting = false;
                    s.delivery.acknowledged(false);
                    // The host has said no itself, so nothing is in doubt.
                    s.delivery.refused = !link.pipe.closed();
                }
                // A session of its own can be slow once. It goes on, whether it answers or not.
                let s = t.ssh.as_mut().unwrap();
                if op == Op::Poll
                    && !link.pipe.closed()
                    && s.delivery.live_ticket().is_some()
                    && s.missed < MISSES
                {
                    s.missed += 1;
                    s.polling = false;
                    return Task::none();
                }
                if matches!(op, Op::Run | Op::Read(false) | Op::Poll | Op::Watch) {
                    if op == Op::Read(false) && !link.pipe.closed() {
                        s.left = None
                    }
                    if op == Op::Run && !link.pipe.closed() {
                        t.rest_goes_on(|t| fail(t, &e, false))
                    } else {
                        fail(t, &e, op == Op::Poll)
                    }
                    if op == Op::Run && t.ssh.as_ref().is_some_and(|s| s.delivery.claimed.is_some())
                    {
                        // Launch can fail after the CAS commit. A fresh read
                        // supplies the version needed for a manual resume.
                        return self.ssh_read(id, false);
                    }
                    if op == Op::Poll {
                        restore_claim(t);
                    }
                } else {
                    t.loading &= op != Op::Read(true);
                    t.error = e
                }
                if let Op::Decision(key) = op {
                    let s = t.ssh.as_mut().unwrap();
                    s.deciding.remove(&key);
                    s.tokens.remove(&key);
                    s.last_poll = None;
                }
                return Task::none();
            }
        };
        if op == Op::Read(false)
            && let Some(s) = t.ssh.as_mut()
        {
            s.cache_pending = false;
        }
        if op == Op::Poll
            && let Some(s) = t.ssh.as_mut()
        {
            s.missed = 0
        }
        if matches!(op, Op::Run | Op::Read(_) | Op::Poll | Op::Watch)
            && t.ssh.as_ref().is_some_and(|s| seq <= s.seq)
        {
            return Task::none();
        }
        if matches!(op, Op::Read(false) | Op::Run) && link.queue && v.get("queue").is_some() {
            match restore_queue(t, &v["queue"], op == Op::Read(false)) {
                Ok(deferred) if op == Op::Read(false) => {
                    added_after_all(t);
                    self.keep.defer_queue_edits(t, deferred);
                    self.keep.queue_read(t.id);
                }
                Ok(deferred) => self.keep.defer_queue_edits(t, deferred),
                Err(e) => {
                    t.followups.halt();
                    t.error = e;
                }
            }
        }
        let s = t.ssh.as_mut().unwrap();
        if matches!(op, Op::Run | Op::Read(_) | Op::Poll | Op::Watch) {
            let unchanged = matches!(op, Op::Watch | Op::Poll)
                && items(&v["permits"]).is_empty()
                && v["reply"]["delta"].as_str().unwrap_or_default().is_empty()
                && v["delta"].as_str().unwrap_or_default().is_empty()
                && v["reply"]["offset"]
                    .as_u64()
                    .or(v["offset"].as_u64())
                    .is_none_or(|n| n == s.offset as u64);
            s.quiet_polls = if unchanged {
                s.quiet_polls.saturating_add(1)
            } else {
                0
            };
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
                link.accounts = crate::accounts::Known::told(&v);
                if t.busy {
                    return Task::none();
                }
                if let Some(r) = link.rows.iter().find(|r| number(r, "key") == s.key) {
                    // Another window can have changed the account.
                    let account = crate::accounts::named(r);
                    if t.chat.account != account {
                        (t.chat.account, t.chat.quota) = (account, None);
                        t.limits.clear();
                        t.limits_known = false
                    }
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
                if s.delivery.claimed.is_some() {
                    // Older hosts remove the head on receipt. Recovery there
                    // must use the draft, never a nonexistent remote row.
                    s.delivery.legacy_claim =
                        !link.knows(lasting::CLAIMS) && !v["queue"]["claimed"].is_string();
                }
                s.key = number(&v, "_key");
                s.starting = false;
                t.size.arrived(&s.space, &self.sizes);
                s.delivery.settle_run(&v);
                if s.delivery.pending_send() {
                    s.delivery
                        .acknowledged(s.delivery.for_run(&v) && v["delivery"] == "received");
                }
                if s.key == 0 || number(&v, "revision") != s.revision + 1 {
                    fail(t, "Uzak sürüm değişti.", true);
                    return Task::none();
                }
                s.revision += 1;
                // The tab may be closed or handed off before the next list arrives.
                if let Some(row) = link.rows.iter_mut().find(|r| number(r, "key") == s.key) {
                    row["revision"] = json!(s.revision);
                }
                if t.cancelled {
                    let req = wire(Request::Cancel(s.key, s.revision));
                    return self.ssh_request(id, Op::Cancel, req);
                }
                return self.ssh_pulse();
            }
            Op::Read(older) => {
                if !older {
                    t.goes_on_with(v["effort"].as_str());
                    t.size_told(&v, &self.sizes)
                }
                if !older && v["unchanged"] == true {
                    t.loading = false;
                    t.read_again();
                    t.follow_far(&v, &mut link.follow);
                    return self.delivery_read(id);
                }
                match history_reply(&v) {
                    Ok(r) => {
                        let v = match t.takes_page(v, &r.older) {
                            Ok(first) => first,
                            Err(before) => return self.ssh_request(id, op, before),
                        };
                        let has_history =
                            !r.messages.is_empty() || !items(&v["entries"]).is_empty();
                        let waited = t.waits_with();
                        let unsure = t.unconfirmed().filter(|_| !older);
                        t.begin_far(&v);
                        history(t, r, older);
                        t.wait_ends(waited);
                        t.sure_of(unsure);
                        if !older {
                            t.read_again();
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
                        if !older
                            && has_history
                            && t.ssh
                                .as_ref()
                                .is_some_and(|s| s.delivery.reviewing.is_some())
                        {
                            let scroll = if active && t.follow { bottom() } else { shown };
                            return Task::batch([scroll, self.delivery_read(id)]);
                        }
                        if active && !t.follow {
                            return shown;
                        }
                    }
                    Err(e) => fail(t, &e, false),
                }
            }
            Op::Poll => {
                t.followups.can_steer_images = t.chat.connection == Connection::Codex
                    && link.steer
                    && link.queue
                    && link.lacks.is_none()
                    && link.knows(huddlemux_core::remote::bridge::STEER_IMAGES);
                if let Err(e) = update(t, &v) {
                    fail(t, &e, true)
                } else if writable(t, link)
                    && let Some(req) = t.mode_request()
                {
                    // It could not be told before.
                    return self.ssh_request(id, Op::Mode, req);
                } else if !t.pending.is_empty()
                    && writable(t, link)
                    && let Some(keys) = t.granted_tools()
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
                } else if writable(t, link)
                    && let Some(req) = t.listen_there()
                {
                    let scroll = match active && t.follow {
                        true => bottom(),
                        false => Task::none(),
                    };
                    return Task::batch([self.ssh_request(id, Op::Listen, req), scroll]);
                }
            }
            Op::Cancel if t.busy => {
                t.notice = "Durdurma isteği alındı. Sonuç bekleniyor.".into();
            }
            Op::Watch => watch(t, &v),
            Op::Reattach
            | Op::Runs
            | Op::Receipt
            | Op::PriorReceipt
            | Op::RefreshJobs
            | Op::Steer(_)
            | Op::Queue
            | Op::Work(_)
            | Op::Release
            | Op::Follow
            | Op::Aide(_)
            | Op::ChoreLog(_)
            | Op::Servers(_)
            | Op::Ledger
            | Op::Account(..)
            | Op::Cancel
            | Op::Mode
            | Op::Listen
            | Op::EndAgent
            | Op::Decision(_) => {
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

type Deferred = Vec<(huddlemux_core::queue::Entry, Message)>;

/// An edit that no longer fits in the draft stays in the recovery list.
fn recover_displaced(t: &mut Tab, displaced: Displaced) -> Deferred {
    if displaced.changed {
        t.error = ahead::CHANGED.into();
        t.followups.show = true;
    } else if displaced.files.is_empty() {
        return Vec::new();
    }
    t.followups.halt();
    t.followups.ready = false;
    let mut deferred = Vec::new();
    if displaced.files.is_empty() {
        return deferred;
    }
    for (original, message) in displaced.files.into_iter().rev() {
        if t.chat.id.is_some()
            && !t.fits_recovered_draft(&message.text, message.pictures.len())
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
    deferred
}

pub(super) fn restore_queue(t: &mut Tab, v: &Value, reconnect: bool) -> Result<Deferred, String> {
    let reconnect = reconnect || t.followups.staged;
    let recovered = install_queue(t, v, reconnect, None)?;
    let deferred = recover_displaced(t, recovered);
    if reconnect && !t.followups.staged {
        restore_claim(t);
    }
    Ok(deferred)
}

fn install_queue(
    t: &mut Tab,
    v: &Value,
    reconnect: bool,
    action: Option<&crate::follow::Action>,
) -> Result<Displaced, String> {
    if v.is_null() {
        return Err(QUEUE_UNREAD.into());
    }
    let state = v.to_string();
    let data = huddlemux_core::json::parse(state.as_bytes()).ok_or(QUEUE_UNREAD)?;
    let mut q = huddlemux_core::queue::Queue::decode(&data).map_err(|reason| {
        if reconnect {
            QUEUE_UNREAD.to_owned()
        } else {
            reason
        }
    })?;
    let staged = t.followups.staged;
    let accepted: Vec<_> = items(&v["accepted"])
        .iter()
        .take(16)
        .filter_map(Value::as_u64)
        .collect();
    let reconciled = t.reconcile_staged(&q, v, &accepted)?;
    let reconnect = reconnect || staged;
    if reconnect && t.followups.pending.is_none() && t.error == QUEUE_UNREAD {
        t.error.clear();
    }
    if reconciled {
        return Ok(Displaced::default());
    }
    let s = t.ssh.as_mut().unwrap();
    s.queue_changes.clear();
    s.queue_version = get(v, "version");
    s.sync.queue = Some(Instant::now());
    let d = &mut s.delivery;
    // A queue read started before the receipt may arrive after it. Never
    // resurrect a head the agent has already accepted in this session.
    let active = reconnect
        .then(|| v["claimed"].as_str())
        .flatten()
        .filter(|id| !id.is_empty())
        .zip(q.rows().first().map(|row| row.id));
    d.read_acceptances(v);
    let stale = active.filter(|(ticket, id)| d.accepted_upload(*id, ticket));
    // A mutation can report acceptance before the live receipt. Keep
    // the steering ticket with its pictures until that poll or reconnect.
    let retired_steer = if reconnect { d.retire_steer() } else { None };
    let retired = d.retire_upload();
    if !reconnect {
        // A concurrent Add may have been answered before, or just after,
        // the agent accepted this direction. Keep its pictures through the
        // live receipt and never resurrect a row removed by that receipt.
        if let Some(id) = s.accepted_entry.take() {
            q.remove(id);
        }
        // The answer to a change leaves out the message that began the turn as well. After a
        // break only its row tells which one that is.
        for id in t.followups.steered_id().into_iter().chain(d.active_entry) {
            if !q.rows().iter().any(|r| r.id == id)
                && let Some(row) = t.followups.queue.rows().iter().find(|r| r.id == id)
            {
                let paused = q.paused;
                q.restore(row.clone());
                q.paused = paused;
            }
        }
    }
    d.uncertain_entry = v["uncertain"].as_u64().filter(|&id| id != 0);
    if let Some(id) = d.uncertain_entry {
        if q.rows().first().is_none_or(|row| row.id != id) {
            return Err("Uzak sıra okunamadı.".into());
        }
        q.pause();
        t.followups.show = true;
        t.followups.ready = false;
        t.notice = QUEUE_UNCERTAIN.into();
    } else if t.notice == QUEUE_UNCERTAIN {
        t.notice.clear();
    }
    if let Some((row, pictures)) = d.claimed.take() {
        if q.rows().iter().any(|r| {
            r.id == row.id
                && r.turn == row.turn
                && r.text == row.text
                && r.file_revision == row.file_revision
        }) {
            t.followups.insert_pictures(row.id, pictures);
        } else if retired != Some(row.id) {
            // A row changed or deleted by another window cannot be put
            // back into the live queue. Keep a draft if its receipt fails.
            d.legacy_claim |= reconnect;
            d.claimed = Some((row, pictures));
        }
    }
    let mut on_its_way = None;
    let recovered = if reconnect {
        // After restart a host worker may still be using the paused head.
        // Keep checking its receipt even when the visible chat is idle.
        d.active_entry = None;
        if let Some((_, id)) = stale {
            q.remove(id);
        } else if let Some((ticket, entry)) = active
            && v["steering"] == true
            && t.busy
        {
            on_its_way = Some((entry, ticket.to_owned()));
        } else if let Some((ticket, entry)) = active
            && d.claimed.is_none()
            && d.recover.is_none()
            && (!t.busy || d.live_ticket() == Some(ticket))
        {
            d.observe_claim(ticket, entry);
        }
        for id in retired.into_iter().chain(retired_steer) {
            t.followups.insert_pictures(id, Vec::new());
        }
        if d.active_entry.is_none() && d.claimed.is_none() {
            d.forget_upload();
        }
        q.pause();
        t.followups.ready = false;
        // Another client may have sent or changed the row while we were offline.
        t.followups.reconcile(&q, |id| {
            staged && !accepted.contains(&id) && retired != Some(id) && retired_steer != Some(id)
        })
    } else {
        t.followups.displaced(&q, action)
    };
    t.followups.queue = q;
    t.followups.retain_pictures();
    if let Some((id, ticket)) = on_its_way {
        t.on_its_way(id, &ticket)
    }
    Ok(recovered)
}
const UNCONFIRMED: &str = "Bağlantı koptuğu için son mesajının ulaştığı doğrulanamadı, kutuda duruyor. Birazdan sohbette görünürse yeniden gönderme.";

/// Keep an unconfirmed claim separate from both the composer and later
/// queue entries. Only a retry of this exact row can send it again.
fn restore_claim(t: &mut Tab) {
    let Some(s) = &mut t.ssh else { return };
    let d = &mut s.delivery;
    if t.busy || d.awaiting_receipt() {
        return;
    }
    if let Some((entry, pictures)) = d.claimed.take() {
        d.forget_upload();
        let stands = d.failed_entry == Some(entry.id);
        if d.legacy_claim {
            t.followups.halt();
            // An older host has taken it out of its queue, and the chat shows it.
            if stands {
                return;
            }
            t.comes_back(Message {
                text: entry.text,
                pictures,
            });
            t.notice = UNCONFIRMED.into();
            return;
        }
        d.uncertain_entry = Some(entry.id);
        t.followups.put_back(entry, pictures);
        if stands {
            t.followups.halt();
            t.followups.ready = false;
            t.followups.show = true;
            return;
        }
    } else if let Some(entry) = d.active_entry.take() {
        d.forget_upload();
        d.uncertain_entry = Some(entry);
    } else {
        return;
    }
    t.followups.halt();
    t.followups.ready = false;
    t.followups.show = true;
    t.notice = QUEUE_UNCERTAIN.into();
}

fn returned_group(sent: &[(u64, Message)]) -> Message {
    let mut group = Message::default();
    for (_, message) in sent {
        if !group.text.is_empty() {
            group.text.push_str("\n\n");
        }
        group.text.push_str(message.text.trim_end());
        group.pictures.extend(message.pictures.iter().cloned());
    }
    group
}

fn return_draft(t: &mut Tab, sent_at: u64, draft: Message, notice: &str) {
    if t.can_restore_to_box() && t.fits_recovered_draft(&draft.text, draft.pictures.len()) {
        let delivery = &mut t.ssh.as_mut().unwrap().delivery;
        let pending = delivery.needs_recovery();
        let mut returned = std::mem::take(&mut delivery.returned);
        if returned.is_empty() && !pending {
            t.comes_back(draft);
        } else {
            if !returned.is_empty() && !t.take_recovered_prefix(&returned_group(&returned)) {
                returned.clear();
            }
            let at = returned.partition_point(|&(turn, _)| turn <= sent_at);
            returned.insert(at, (sent_at, draft));
            t.comes_back(returned_group(&returned));
            if pending {
                t.ssh.as_mut().unwrap().delivery.returned = returned;
            }
        }
        t.notice = notice.into();
    } else {
        t.recover_sent(sent_at, draft);
        t.notice = "Teslim doğrulanamadı".into();
    }
}

fn restore_delivery(t: &mut Tab, draft: Message) {
    let stopped =
        t.ssh.as_ref().and_then(|s| s.delivery.outcome()) == Some(delivery::Outcome::Cancelled);
    // A lost connection can cancel the worker before the agent sees the
    // message. Only discard the draft when this window requested the stop.
    if stopped && t.cancelled {
        return;
    }
    let notice = if stopped {
        "Yanıt durduruldu. Teslim doğrulanamadığı için mesaj taslağa geri alındı."
    } else if t.ssh.as_ref().is_some_and(|s| s.delivery.refused) {
        "Mesaj gönderilmedi, kutuda duruyor."
    } else {
        UNCONFIRMED
    };
    let sent_at = t.ssh.as_ref().map_or(0, |s| s.delivery.sent_at);
    return_draft(t, sent_at, draft, notice);
}
impl Tab {
    /// On restart a pending send becomes a card. Only earlier automatic
    /// returns belong in front of it, even when receipts arrived backwards.
    pub(crate) fn returned_before(&self, turn: u64) -> Option<Message> {
        let returned = &self.ssh.as_ref()?.delivery.returned;
        let end = returned.partition_point(|&(sent, _)| sent < turn);
        (end > 0).then(|| returned_group(&returned[..end]))
    }
    /// The host names the effort of the last answer when the chat is opened. What was picked
    /// or sent here since then counts more.
    fn goes_on_with(&mut self, effort: Option<&str>) {
        let Some(s) = &mut self.ssh else { return };
        let known = std::mem::replace(&mut s.effort_known, true) || self.turn > 0;
        let effort = effort.filter(|e| huddlemux_core::chat::validate(e).is_ok());
        if !known && self.chat.effort.is_none() {
            self.chat.effort = effort.map(String::from)
        }
    }
    /// The user stopped the turn that goes on, and the connection may have been lost before
    /// the host heard of it. One that has ended has a time of its end.
    fn stop_unheard(&self) -> bool {
        let last = self.docs.last().and_then(|d| d.attempt.as_deref());
        self.cancelled && last.is_some_and(|a| a.id == self.turn && a.ended.is_none())
    }
    /// This window was told how the turn failed, and its message stands in the chat with what
    /// can be done now. In the box as well it would go out twice.
    fn failed_there(&self) -> bool {
        let last = self.docs.last().and_then(|d| d.attempt.as_deref());
        last.is_some_and(|a| {
            a.id == self.turn && a.failure.is_some() && !a.observed && self.asked_by(a.input)
        })
    }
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
        own.take_while(|d| {
            d.unseen == 0 && d.pictures.is_empty() && safe(&d.raw).trim() == text.trim()
        })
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
        // Legacy logs add “Ekteki dosya(lar)” paths or image counts. Neither
        // identifies the bytes that were uploaded, even for equal file names.
        if !message.pictures.is_empty() || !waits && self.repeats(&message.text) < times.max(1) {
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
        if std::mem::take(&mut self.followups.beside) {
            return;
        }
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

fn steer(
    t: &mut Tab,
    text: String,
    from: Option<u64>,
    track: bool,
    can_claim: bool,
) -> Option<(Op, Value)> {
    if let Err(e) = huddlemux_core::queue::validate(&text) {
        t.error = e;
        return None;
    }
    let s = t.ssh.as_mut()?;
    let serial = s.steer_serial;
    let images = from.is_some_and(|id| !t.followups.pictures(id).is_empty());
    let mut req = json!({"op":"steer","serial":serial,"text":text});
    if let Some(id) = from {
        if !can_claim {
            t.followups.halt();
            t.error = "Sıradan canlı iletmek için uzak bilgisayardaki Huddlemux’u güncelle.".into();
            return None;
        }
        let row = t
            .followups
            .queue
            .rows()
            .iter()
            .find(|r| r.id == id && t.followups.goes_in(r))?;
        req["op"] = json!(QUEUE_STEER);
        req["session"] = json!(t.chat.id.as_ref()?);
        req["entry"] = json!(id);
        req["turn"] = json!(row.turn);
        req["version"] = json!(s.queue_version);
    }
    if (from.is_some() || track)
        && let Err(e) = s.delivery.issue(&mut req, false)
    {
        t.error = e;
        return None;
    }
    if let Some(id) = from {
        s.delivery.steering_row(id);
    }
    s.steer_serial = serial.checked_add(1)?;
    s.ahead.sends();
    let op = Op::Steer(s.steer_serial);
    t.followups.live_upload = images.then(files::LiveUpload::default);
    t.on_way(text, from);
    Some((op, req))
}

/// A pending write must yield the new version before a row is claimed.
fn pump(t: &mut Tab, link: &Link) -> Option<(Op, Value)> {
    let s = t.ssh.as_ref()?;
    if t.followups.pending.is_some() || !writable(t, link) || s.starting || t.loading {
        return None;
    }
    if let Some(req) = failed_from_queue(t, link) {
        return Some((Op::Queue, req));
    }
    if t.followups.staged {
        return (!t.busy
            && t.chat.id.is_some()
            && !t.detached_queue()
            && link.queue
            && link.knows(crate::transfer::QUEUE_HANDOFF)
            && (t.followups.shots().next().is_none() || link.knows(QUEUE_FILES))
            && t.followups.editing.is_none()
            && !t.followups.queue.rows().is_empty())
        .then(|| (Op::Queue, t.import_queue()));
    }
    if !link.steer || !t.steers() {
        return None;
    }
    let f = &t.followups;
    let id = f.next_steer()?;
    let row = f.queue.rows().iter().find(|e| e.id == id)?;
    let text = row.text.clone();
    if t.ssh.as_mut()?.holds_directions() {
        return None;
    }
    steer(
        t,
        text,
        Some(id),
        link.knows("delivery-v1"),
        link.knows(QUEUE_STEER),
    )
}

impl App {
    /// The next message that is to go into the running answer, when it can go in now.
    pub(crate) fn ssh_steers(&mut self, id: u64) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let link = t.ssh.as_ref().and_then(|s| self.ssh.links.get(&s.space));
        match link.and_then(|link| pump(t, link)) {
            Some((op, req)) => self.ssh_request(id, op, req),
            None => Task::none(),
        }
    }
}

/// A message from the queue whose failure was seen here stands in the chat with what can be
/// done now. The host cannot know that and keeps it, so it is told once to take it out. Until
/// it has done so the message stays in the queue as well, and nothing sends it by itself.
fn failed_from_queue(t: &mut Tab, link: &Link) -> Option<Value> {
    if t.busy
        || t.loading
        || t.followups.pending.is_some()
        || t.followups.editing.is_some()
        || !writable(t, link)
        || !link.knows("queue-resolution-v1")
    {
        return None;
    }
    let session = t.chat.id.as_ref()?;
    let s = t.ssh.as_mut()?;
    // Before its receipt has come the row is still claimed.
    let uncertain = s.delivery.uncertain_entry?;
    let row = s.delivery.failed_entry.take().filter(|n| *n == uncertain)?;
    let version = s.queue_version.clone();
    let req = json!({"op":"queue","change":"processed","entry":row,"version":version,
        "turn":t.turn,"session":session,"text":""});
    t.followups.halted_pending = false;
    t.followups.pending = Some(crate::follow::Action::Resolve(t.id, row, version, false));
    Some(req)
}

fn queue_reply(t: &mut Tab, result: Result<Value, String>) -> Deferred {
    use crate::follow::Action;
    let Some(action) = t.followups.pending.take() else {
        return Vec::new();
    };
    let submitted = std::mem::take(&mut t.followups.submitted);
    let pending_pictures = std::mem::take(&mut t.followups.pending_pictures);
    let paused = t.followups.queue.paused;
    let adding = matches!(action, Action::Add | Action::AddLive);
    let saved = matches!(action, Action::Save);
    let halted = std::mem::take(&mut t.followups.halted_pending);
    let resume =
        matches!(action, Action::Toggle | Action::Resolve(_, _, _, true)) && paused && !halted;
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
            && (!pending_pictures.is_empty() || f.interrupt_add)
            && !rows.last().is_some_and(|row| {
                row["text"] == submitted && f.queue.rows().iter().all(|old| row["id"] != old.id)
            })
        {
            return Err("Uzak sıra okunamadı.".into());
        }
        install_queue(t, &v, false, Some(&action))
    });
    let displaced = match result {
        Ok(displaced) => displaced,
        Err(e) => {
            t.error = e;
            t.followups.restored.clear();
            let typed = std::mem::take(&mut t.followups.typing);
            t.followups.halt();
            t.followups.ready = false;
            if adding {
                // The next one was to come after it.
                t.followups.entered = None
            }
            // It was written beside the chat, so its box does not have it. Pasted texts and
            // notes stand beside the box still.
            let beside = std::mem::take(&mut t.followups.beside);
            let draft = t.draft.text();
            if adding && (beside || !draft.contains(typed.trim())) {
                let words = format!("{typed}\n{}", draft.trim_end());
                t.draft = Content::with_text(words.trim_end())
            }
            return Vec::new();
        }
    };
    if matches!(action, Action::Resolve(_, _, _, true)) && resume {
        t.cancelled = false;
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
    // Clear the submitted draft before returning displaced files, even if the text
    // or path of an old attachment is also part of the newly submitted message.
    recover_displaced(t, displaced)
}

impl App {
    pub fn ssh_follow(&mut self, action: crate::follow::Action) -> Task<Msg> {
        use crate::follow::Action;
        if self.ssh_writable() && self.tab().enters_later(&action) {
            return Task::none();
        }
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
            || s.delivery.active_entry.is_some() && !independent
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
        if s.delivery.queue_uncertain() && !matches!(action, Action::Resolve(..)) {
            self.tab().error = QUEUE_UNCERTAIN.into();
            return Task::none();
        }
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
            let can_claim = link.knows(QUEUE_STEER);
            return match steer(self.tab(), text, from, track, can_claim) {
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
        // After a break the answer has no place in the chat before something of it was told.
        let answers = t.busy && !t.cancelled && (t.response.is_some() || s.replay_pending);
        let (change, entry, text) = match &action {
            Action::Add | Action::AddLive if answers => ("add", 0, t.written().text),
            Action::Resolve(tab, row, version, retry)
                if *tab == t.id
                    && *version == s.queue_version
                    && s.delivery.uncertain_entry == Some(*row)
                    && f.queue.rows().first().is_some_and(|r| r.id == *row)
                    && !t.busy
                    && f.editing.is_none() =>
            {
                if !link.knows("queue-resolution-v1") {
                    self.tab().error = "Uzak sıra için Huddlemux CLI’ı güncelle.".into();
                    return Task::none();
                }
                (
                    if *retry { "retry" } else { "processed" },
                    *row,
                    String::new(),
                )
            }
            Action::Toggle => (
                if f.queue.paused { "resume" } else { "pause" },
                0,
                String::new(),
            ),
            Action::Remove(n) => ("remove", *n, String::new()),
            Action::Earlier(n) => ("up", *n, String::new()),
            Action::Later(n) => ("down", *n, String::new()),
            Action::End(n) => ("end", *n, String::new()),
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
        let mut req = json!({"op":"queue","change":change,"entry":entry,"version":s.queue_version,"turn":t.turn,"session":session,"text":text});
        let mut file_revision = 0;
        if matches!(change, "add" | "edit") {
            let files = if adding {
                pending_pictures.len()
            } else {
                f.edit_pictures.len()
            };
            if link.knows(QUEUE_FILES) {
                req["expected_files"] = json!(files);
                if !adding && files != 0 {
                    let code = match huddlemux_core::remote::random_code() {
                        Ok(code) => code,
                        Err(e) => {
                            self.tab().error = e;
                            return Task::none();
                        }
                    };
                    file_revision = huddlemux_core::cache::hash(&code).max(1);
                    req["file_revision"] = json!(file_revision);
                }
            } else if files != 0 {
                self.tab().error =
                    "Ekli mesajı sıraya almak için uzak bilgisayardaki Huddlemux’u güncelle."
                        .into();
                return Task::none();
            }
        }
        // The one that began the turn is on its way already.
        let watched = t.watched_first();
        let next = f.queue.rows().iter().find(|r| Some(r.id) != watched);
        if matches!(change, "resume") && next.is_some_and(|r| f.missing_files(r)) {
            self.tab().error = crate::follow::MISSING_FILES.into();
            return Task::none();
        }
        let f = &mut self.tab().followups;
        f.halted_pending = false;
        if matches!(action, Action::Save) {
            f.submitting_edit(entry, &text, file_revision);
        }
        if let Action::Remove(id) = action {
            f.removing = Some(id);
        }
        f.pending = Some(action);
        f.submitted = text;
        f.restored.clear();
        f.typing = typing;
        f.beside = false;
        f.pending_pictures = pending_pictures;
        f.ready = false;
        self.ssh_request(id, Op::Queue, req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Doc;

    #[test]
    fn legacy_recovery_requires_whole_message_match() {
        let mut t = busy_tab();
        let doc = t.docs.iter_mut().find(|d| d.user).unwrap();
        doc.raw = "Test et".into();
        assert_eq!(t.repeats("Test"), 0);
        assert_eq!(t.repeats("Test et"), 1);
        t.docs.iter_mut().find(|d| d.user).unwrap().raw = "Test\n\nEkteki dosya: @x".into();
        assert_eq!(t.repeats("Test"), 0);
    }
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
    fn replacing_an_attachment_elsewhere_cannot_send_our_file_of_the_same_count() {
        let mut t = busy_tab();
        t.chat.id = Some("s1".into());
        let state = |rev: u64| {
            json!({"serial":1,"version":"v","rows":[
                {"id":1,"turn":1,"text":"same","expected_files":1,"file_revision":rev}
            ]})
        };
        restore_queue(&mut t, &state(41), false).unwrap();
        t.followups
            .insert_pictures(1, crate::pictures::kept(vec!["mine.png".into()]));
        t.followups.rejoin(true);
        restore_queue(&mut t, &state(42), true).unwrap();
        assert!(t.followups.missing_files(&t.followups.queue.rows()[0]));
        assert!(t.followups.queue.paused);
        assert_eq!(t.pictures[0].file.name(), "mine.png");
    }
    #[test]
    fn acceptance_before_live_poll_keeps_the_attachment_ticket_until_reconnect() {
        let mut t = busy_tab();
        t.chat.id = Some("s1".into());
        let queue = json!({"serial":1,"version":"1","rows":[
            {"id":1,"turn":1,"text":"send","expected_files":1}
        ]});
        restore_queue(&mut t, &queue, false).unwrap();
        t.followups
            .insert_pictures(1, crate::pictures::kept(vec!["mine.png".into()]));
        let d = &mut t.ssh.as_mut().unwrap().delivery;
        let mut req = json!({"op":"queue-steer-v1"});
        d.issue(&mut req, false).unwrap();
        d.steering_row(1);
        t.on_way("send".into(), Some(1));
        let accepted = json!({"serial":1,"version":"2","accepted":[1],
            "accepted_deliveries":{"1":req["delivery_id"]},"rows":[]});
        restore_queue(&mut t, &accepted, false).unwrap();
        assert_eq!(
            t.ssh.as_ref().unwrap().delivery.upload_ticket(1),
            req["delivery_id"].as_str().unwrap()
        );
        assert_eq!(t.followups.pictures(1).len(), 1);
        t.followups.rejoin(true);
        restore_queue(&mut t, &accepted, true).unwrap();
        assert!(t.pictures.is_empty() && t.followups.queue.rows().is_empty());
    }
    #[test]
    fn another_windows_accepted_row_keeps_our_files_after_reconnect() {
        let original =
            json!({"serial":1, "version":"1", "rows":[{"id":1,"turn":1,"text":"original"}]});
        let ticket = "a".repeat(32);
        for changed in [false, true] {
            let mut a = App::new().0;
            a.far("Ofis", "/srv/site".into());
            let t = a.tab();
            let (id, turn) = (t.id, t.turn);
            let space = t.ssh.as_ref().unwrap().space.clone();
            t.chat.id = Some("s1".into());
            restore_queue(t, &original, false).unwrap();
            t.followups
                .insert_pictures(1, crate::pictures::kept(vec!["local.png".into()]));
            t.followups.rejoin(true);
            if changed {
                // It was edited and accepted between two reads.
                let gone = json!({"serial":1,"version":"3","accepted":[1],
                    "accepted_deliveries":{"1":ticket},"rows":[]});
                restore_queue(t, &gone, true).unwrap();
                restore_queue(t, &gone, true).unwrap();
            } else {
                // Same text and ID, but it was somebody else's send. Its
                // active receipt may reach us before the next queue read.
                let mut active = original.clone();
                active["claimed"] = json!(ticket);
                restore_queue(t, &active, true).unwrap();
                let receipt = json!({"delivery_id":ticket,"delivery":"accepted","state":"done"});
                for _ in 0..2 {
                    let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, Ok((2, receipt.clone())));
                }
            }
            let t = a.current();
            assert_eq!(t.draft.text(), "original");
            assert_eq!(t.pictures.len(), 1);
            assert_eq!(t.pictures[0].file.name(), "local.png");
            assert!(t.followups.queue.rows().is_empty() && !t.followups.ready);
        }
    }
    #[test]
    fn rejected_attachment_edit_stays_local_after_another_client_reorders() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        let t = a.tab();
        let (id, turn) = (t.id, t.turn);
        let space = t.ssh.as_ref().unwrap().space.clone();
        let one = json!({"id":1,"turn":1,"text":"same"});
        let two = json!({"id":2,"turn":1,"text":"other"});
        let old = json!({"version":"1","serial":2,"rows":[one,two]});
        let new = json!({"version":"2","serial":2,"rows":[two,one]});
        restore_queue(t, &old, false).unwrap();
        let staged = crate::pictures::kept(vec!["local.png".into()]);
        let f = &mut t.followups;
        f.editing = Some((1, Content::with_text("same")));
        f.edit_pictures = staged.clone();
        f.submitting_edit(1, "same", 0);
        f.pending = Some(crate::follow::Action::Save);
        let reply = json!({"conflict":new,"reason":ahead::CONFLICT});
        let _ = a.ssh_reply(0, &space, id, turn, Op::Queue, Ok((1, reply)));
        let f = &a.current().followups;
        assert_eq!(f.queue.rows()[0].id, 2);
        assert!(f.editing.is_some() && f.queue.paused);
        assert_eq!(f.edit_pictures, staged);
        assert!(f.pictures(1).is_empty());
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
            t.followups.submitting_edit(1, "B", 0);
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
                if id == "s2" {
                    assert!(t.followups.queue.rows().is_empty());
                    assert_eq!(t.followups.saved_rows()[0].text, "Eski");
                    assert_eq!(t.followups.pictures(1), original);
                } else {
                    assert!(t.followups.shots().next().is_none());
                }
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
    fn the_host_reports_the_effort_of_an_automatic_turn() {
        let mut t = busy_tab();
        let mut v = frame(0, "", json!([]));
        v["model"] = json!("gpt-6.3-astra");
        v["effort"] = json!("high");
        update(&mut t, &v).unwrap();
        assert_eq!(t.state.effort, "high");
        assert_eq!(t.chat.effort, None);
    }

    #[test]
    fn a_manual_permission_check_never_hides_a_queue_warning_or_a_new_request() {
        let mut t = busy_tab();
        let empty = frame(0, "", json!([]));
        t.ssh.as_mut().unwrap().sync.requested = true;
        t.notice = QUEUE_CHANGED.into();
        update(&mut t, &empty).unwrap();
        assert_eq!(t.notice, QUEUE_CHANGED);
        t.notice.clear();
        t.ssh.as_mut().unwrap().sync.requested = true;
        update(&mut t, &empty).unwrap();
        assert!(!t.notice.is_empty());
        let permit = json!([{"token":"a".repeat(24),"action":"Komut","detail":"ls"}]);
        update(&mut t, &frame(0, "", permit)).unwrap();
        assert!(t.notice.is_empty());
        assert_eq!(t.pending.len(), 1);
    }

    #[test]
    fn a_token_without_a_card_is_repaired_on_the_next_poll() {
        let mut t = busy_tab();
        let permit = json!([{"token":"a".repeat(24),"action":"Komut","detail":"ls"}]);
        let v = frame(0, "", permit);
        update(&mut t, &v).unwrap();
        let key = t.pending[0].key;
        t.pending.clear();
        update(&mut t, &v).unwrap();
        assert_eq!(t.pending.len(), 1);
        assert_ne!(t.pending[0].key, key);
        assert_eq!(t.ssh.as_ref().unwrap().tokens.len(), 1);
    }

    #[test]
    fn replay_uses_current_permissions_even_before_all_pages_arrive() {
        let mut t = busy_tab();
        let s = t.ssh.as_mut().unwrap();
        s.replay_pending = true;
        s.modes = true;
        t.begin_full();
        t.arm();
        let permit = json!([{"token":"b".repeat(24),"action":"Komut","detail":"ls"}]);
        let mut first = frame(1, "a", permit.clone());
        first["left"] = json!(true);
        first["rights"] = json!("full");
        first["mode"] = json!("ask");
        update(&mut t, &first).unwrap();
        assert_eq!(t.pending.len(), 1);
        assert!(t.granted_tools().is_none());
        let mut last = frame(2, "b", permit.clone());
        last["rights"] = json!("ask");
        last["mode"] = json!("full");
        update(&mut t, &last).unwrap();
        assert!(t.granted_tools().is_none());
        let mut live = frame(2, "", permit);
        live["rights"] = json!("full");
        live["mode"] = json!("full");
        update(&mut t, &live).unwrap();
        assert!(t.granted_tools().is_some());
    }

    #[test]
    fn permission_does_not_wait_for_replay_to_catch_up() {
        let mut t = busy_tab();
        t.ssh.as_mut().unwrap().replay_pending = true;
        let p = json!([{"token":"b".repeat(24),"action":"Komut","detail":"ls"}]);
        let mut first = frame(1, "a", p.clone());
        first["left"] = json!(true);
        update(&mut t, &first).unwrap();
        assert!(t.ssh.as_ref().unwrap().replay_pending);
        assert_eq!(t.pending.len(), 1);
        let key = t.pending[0].key;
        update(&mut t, &frame(2, "b", p)).unwrap();
        assert_eq!(t.pending.len(), 1);
        assert_eq!(t.pending[0].key, key);
        assert!(!t.ssh.as_ref().unwrap().replay_pending);
    }

    #[test]
    fn a_host_deadline_is_kept_across_polls() {
        let mut t = busy_tab();
        let mut v = frame(
            0,
            "",
            json!([{"token":"a".repeat(24),"action":"Komut","detail":"ls"}]),
        );
        v["patient"] = json!(true);
        v["permit_seconds"][&"a".repeat(24)] = json!(12);
        update(&mut t, &v).unwrap();
        assert!((1..=12).contains(&t.pending[0].left()));
        v["permit_seconds"][&"a".repeat(24)] = json!(1800);
        update(&mut t, &v).unwrap();
        assert!(t.pending[0].left() <= 12);
    }

    #[test]
    fn a_broken_card_is_retried_and_a_withdrawn_replay_card_stays_gone() {
        let mut t = busy_tab();
        let mut first = frame(
            1,
            "a",
            json!([{"token":"c".repeat(24),"action":"Komut","detail":"ls"}]),
        );
        first["left"] = json!(true);
        let mut broken = frame(0, "", first["permits"].clone());
        broken["permits"][0]["questions"] = json!("broken");
        update(&mut t, &broken).unwrap();
        assert!(t.pending.is_empty() && t.ssh.as_ref().unwrap().tokens.is_empty());
        t.ssh.as_mut().unwrap().replay_pending = true;
        update(&mut t, &first).unwrap();
        assert_eq!(t.pending.len(), 1);
        update(&mut t, &frame(2, "b", json!([]))).unwrap();
        assert!(t.pending.is_empty() && t.ssh.as_ref().unwrap().tokens.is_empty());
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
        let mut t = busy_tab();
        let mut told = frame(0, "", json!([]));
        told["reply"]["active"] = json!(false);
        told["failure"] = json!("request_failed");
        told["failure_reason"] = json!("needs a newer version");
        update(&mut t, &told).unwrap();
        let last = t.docs.last().unwrap().attempt.as_ref().unwrap();
        assert_eq!(last.reason, "needs a newer version");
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
        assert!(error.contains("bilinmiyor"), "{error}");
    }
    #[test]
    fn ssh_acp_handoff_can_span_replay_chunks() {
        let profile = huddlemux_core::connection::Profile::OpenCode;
        let chat = Chat::new(huddlemux_core::model::Provider::Acp(profile), None).unwrap();
        let mut t = Tab::new(1, chat, String::new());
        t.ssh = Some(Target::default());
        t.order = Some(Command::Open(true));
        t.busy = true;
        let plan = huddlemux_core::handoff::Transfer::preview(
            t.chat.connection,
            String::new(),
            None,
            10,
            1,
            |_| (true, "İlk soru"),
        );
        let frame = json!({"reply":{"v":1,"revision":0,"active":false,"offset":0,
            "messages":[{"user":true,"text":plan.prefix},{"user":true,"text":"Devam"},
                        {"user":false,"text":"Tamam"}]}});
        update(&mut t, &frame).unwrap();
        let text = t.docs.iter().map(|d| d.raw.as_str());
        assert_eq!(text.collect::<Vec<_>>(), ["İlk soru", "Devam", "Tamam"]);
        assert!(t.docs[1].continued);
    }
    #[test]
    fn ssh_cached_and_detailed_history_restore_the_same_handoff_once() {
        let mut t = Tab::new(
            1,
            Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap(),
            String::new(),
        );
        t.ssh = Some(Target::default());
        let plan = huddlemux_core::handoff::Transfer::preview(
            t.chat.connection,
            String::new(),
            None,
            10,
            2,
            |i| [(true, "Başla"), (false, "Hazır")][i],
        );
        let mut page = json!({"v": 1, "revision": 0, "offset": 0, "messages": [
            {"user": true, "text": format!("{}Devam", plan.prefix), "at": 1_798_000_000,
             "pictures": 2, "mark": "turn-1"},
            {"user": false, "text": "Bitti"},
        ]});
        // A cached message-only reply can be replaced by a fresh detailed page.
        for detailed in [false, true] {
            if detailed {
                page["entries"] = page["messages"].clone();
            }
            let r = history_reply(&page).unwrap();
            t.takes_page(page.clone(), &r.older).unwrap();
            history(&mut t, r, false);
            let text = t.docs.iter().map(|d| d.raw.as_str());
            assert_eq!(
                text.collect::<Vec<_>>(),
                ["Başla", "Hazır", "Devam", "Bitti"]
            );
            let question = &t.docs[2];
            assert!(question.continued);
            assert_eq!((question.at, question.unseen), (Some(1_798_000_000), 2));
            assert_eq!(
                question.mark.as_ref().unwrap().at.as_deref(),
                Some("turn-1")
            );
        }
        watch(
            &mut t,
            &json!({"turn":1, "done":true, "prompt":page["messages"][0]["text"], "offset":5, "delta":"Bitti"}),
        );
        assert_eq!(t.docs.len(), 4);
        assert_eq!(t.docs[3].raw, "Bitti");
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
    fn grant_then_attach_uses_original_run_and_refreshes_same_tab() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        let t = a.tab();
        t.chat.connection = Connection::Codex;
        t.chat.id = Some("s1".into());
        let id = t.id;
        t.turn += 1;
        let turn = t.turn;
        t.busy = true;
        t.begin_attempt("prompt".into(), None);
        t.followups.queue.add("later".into(), turn).unwrap();
        t.followups
            .insert_pictures(1, crate::pictures::kept(vec!["later.png".into()]));
        let s = t.ssh.as_mut().unwrap();
        let space = s.space.clone();
        let mut send = json!({"op":"send"});
        s.delivery.issue(&mut send, true).unwrap();
        s.delivery.accepted();
        fail(t, "", true);
        moved::rejoin(t, &space, &[]);
        t.ssh.as_mut().unwrap().reattach = true;
        t.loading = true;
        let link = a.ssh.links.get_mut(&space).unwrap();
        let generation = link.generation;
        let (tx, rx) = std::sync::mpsc::channel();
        link.pipe = Pipe::to(move |req| {
            tx.send(req.clone()).unwrap();
            match req["op"].as_str() {
                Some("attach") => Ok(json!({
                    "key":42,"revision":3,"session":"s1","active":true,"provider":"codex",
                    "queue":{"version":"new","serial":2,"paused":false,"rows":[
                        {"id":1,"turn":turn,"text":"later"},
                        {"id":2,"turn":turn,"text":"another window"}
                    ]}
                })),
                Some("poll") => {
                    let mut v = frame(3, "new", json!([]));
                    v["reply"]["revision"] = json!(3);
                    Ok(v)
                }
                _ => Ok(json!({})),
            }
        });
        let action = a.ssh_reply(
            generation,
            &space,
            id,
            turn,
            Op::Grant,
            Ok((1, json!({"write":true}))),
        );
        follow::tests::settle(&mut a, action);
        let requests = rx.try_iter().collect::<Vec<_>>();
        assert_eq!(requests[0]["op"], "attach");
        assert_eq!(requests[0]["delivery_id"], send["delivery_id"]);
        assert!(!requests.iter().any(|r| r["op"] == "send"));
        assert_eq!(a.current().id, id);
        assert_eq!(a.current().docs.last().unwrap().raw, "new");
        assert_eq!(a.current().open_attempt().unwrap().agents.len(), 1);
        let f = &a.current().followups;
        assert!(f.queue.paused && !f.ready);
        assert_eq!(f.queue.rows().len(), 2);
        assert_eq!(f.pictures(1)[0].file.name(), "later.png");
        assert_eq!(a.current().ssh.as_ref().unwrap().queue_version, "new");
    }
    #[test]
    fn unavailable_attach_queue_stays_visible_as_an_error_through_replay() {
        let mut a = App::new().0;
        let t = a.tab();
        *t = busy_tab();
        let id = t.id;
        t.chat.id = Some("s1".into());
        t.followups.queue.add("later".into(), t.turn).unwrap();
        t.followups
            .insert_pictures(1, crate::pictures::kept(vec!["later.png".into()]));
        let d = &mut t.ssh.as_mut().unwrap().delivery;
        d.issue(&mut json!({"op":"send"}), true).unwrap();
        fail(t, "offline", true);
        moved::rejoin(t, "", &[]);
        let attach = json!({
            "active":true,"key":7,"revision":2,"provider":"codex","session":"s1","queue":null
        });
        assert!(resume_worker(t, &attach));
        assert!(t.error.is_empty());
        a.attached_queue(id, &attach);
        let t = a.tab();
        let done = json!({"reply":{"v":1,"revision":2,"active":false,"offset":2,"delta":"ok"}});
        update(t, &done).unwrap();
        assert_eq!(t.docs.last().unwrap().raw, "ok");
        assert_eq!(t.error, QUEUE_UNREAD);
        assert_eq!(
            restore_queue(t, &json!({"rows": false}), true)
                .err()
                .as_deref(),
            Some(QUEUE_UNREAD)
        );
        assert!(!t.busy && t.followups.queue.paused && !t.followups.ready);
        let queue = json!({"version":"new","serial":1,
            "rows":[{"id":1,"turn":t.turn,"text":"later"}]});
        restore_queue(t, &queue, true).unwrap();
        assert!(t.error.is_empty());
        assert_eq!(t.followups.queue.rows()[0].text, "later");
        assert_eq!(t.followups.pictures(1)[0].file.name(), "later.png");
    }
    #[test]
    fn a_message_that_reached_the_queue_does_not_stay_in_the_box() {
        let shown = |row: &str, draft: &str| {
            let mut t = busy_tab();
            t.draft = Content::with_text(draft);
            t.followups.pending = Some(crate::follow::Action::Add);
            t.followups.submitted = "Sonra bunu da yap".into();
            fail(&mut t, "", true);
            let rows = json!([{"id":1,"turn":t.turn,"text":row}]);
            let queue = json!({"version":"new","serial":1,"rows":rows});
            restore_queue(&mut t, &queue, true).unwrap();
            added_after_all(&mut t);
            t.draft.text().trim().to_owned()
        };
        assert_eq!(shown("Sonra bunu da yap", "Sonra bunu da yap"), "");
        assert_eq!(shown("Başka", "Sonra bunu da yap"), "Sonra bunu da yap");
        assert_eq!(shown("Sonra bunu da yap", "Yeni yazı"), "Yeni yazı");
    }
    #[test]
    fn a_message_that_the_queue_did_not_take_stands_in_the_box_once() {
        use crate::follow::Action;
        let refused = |draft: &str, typed: &str| {
            let mut t = busy_tab();
            t.draft = Content::with_text(typed);
            t.along.lay(crate::along::Paste::new("uzun\nbir\ngünlük"));
            t.followups.submitted = t.written().text;
            t.followups.typing = typed.into();
            t.followups.pending = Some(Action::Add);
            t.draft = Content::with_text(draft);
            queue_reply(&mut t, Err("Sıra dolu (16 mesaj).".into()));
            assert_eq!(t.written().text.matches("günlük").count(), 1);
            t.draft.text().trim().to_owned()
        };
        assert_eq!(refused("Buna bak", "Buna bak"), "Buna bak");
        assert_eq!(refused("Buna bak, sonra", "Buna bak"), "Buna bak, sonra");
        assert_eq!(refused("", ""), "");
        // One that was written beside the chat never stood in its box.
        assert_eq!(refused("Taslak", "/compact"), "/compact\nTaslak");
    }
    #[test]
    fn a_request_of_a_patient_host_is_not_counted_down() {
        let permit = json!([{"token":"a".repeat(24),"action":"Komut","detail":"cargo test"}]);
        let mut told = frame(2, "ok", permit);
        for (patient, limit) in [(false, Some(PATIENCE)), (true, None)] {
            let mut t = busy_tab();
            told["patient"] = json!(patient);
            update(&mut t, &told).unwrap();
            assert_eq!(t.pending[0].limit, limit);
        }
    }
    #[test]
    fn a_permission_that_ran_out_says_so() {
        let mut t = busy_tab();
        let permit = json!([{"token":"a".repeat(24),"action":"Komut","detail":"cargo test"}]);
        update(&mut t, &frame(2, "ok", permit.clone())).unwrap();
        assert_eq!(t.pending.len(), 1);
        t.pending[0].limit = Some(Duration::ZERO);
        update(&mut t, &frame(4, "ok", json!([]))).unwrap();
        assert!(t.pending.is_empty() && t.error.contains("2 dakika"));
        // An answer from another window needs no words.
        let mut t = busy_tab();
        update(&mut t, &frame(2, "ok", permit)).unwrap();
        update(&mut t, &frame(4, "ok", json!([]))).unwrap();
        assert!(t.pending.is_empty() && t.error.is_empty());
    }
    #[test]
    fn a_session_of_its_own_may_be_slow_once_and_a_refusal_is_no_lost_link() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        let g = a.ssh_link().unwrap().generation;
        let space = a.current().ssh.as_ref().unwrap().space.clone();
        let id = a.current().id;
        let begin = |a: &mut App, persistent| {
            let t = a.tab();
            t.turn += 1;
            t.busy = true;
            t.begin_attempt("prompt".into(), None);
            let s = t.ssh.as_mut().unwrap();
            s.delivery
                .issue(&mut json!({"op":"send"}), persistent)
                .unwrap();
            t.turn
        };
        let turn = begin(&mut a, true);
        let slow = |a: &mut App, turn| {
            let late = Err("Kalıcı göreve erişilemiyor.".to_owned());
            let _ = a.ssh_reply(g, &space, id, turn, Op::Poll, late);
            a.current().busy
        };
        for _ in 0..MISSES {
            assert!(slow(&mut a, turn));
        }
        assert!(!slow(&mut a, turn), "it is not there any more");
        let turn = begin(&mut a, false);
        assert!(!slow(&mut a, turn));
        let turn = begin(&mut a, false);
        let no = Err("Bu oturum kullanılıyor.".to_owned());
        let _ = a.ssh_reply(g, &space, id, turn, Op::Run, no);
        let t = a.tab();
        assert_eq!(t.error, "Bu oturum kullanılıyor.");
        restore_delivery(t, "prompt".into());
        assert!(t.notice.starts_with("Mesaj gönderilmedi"), "{}", t.notice);
    }
    #[test]
    fn staged_queue_warning_clears_only_after_a_fresh_read() {
        let mut t = busy_tab();
        t.followups.queue.add("later".into(), t.turn).unwrap();
        t.followups.staged = true;
        t.followups.pending = Some(crate::follow::Action::Import);
        t.error = QUEUE_UNREAD.into();
        let empty = json!({"version":"new","serial":1,"rows":[]});
        restore_queue(&mut t, &empty, true).unwrap();
        assert_eq!(t.error, QUEUE_UNREAD);
        t.followups.pending = None;
        restore_queue(&mut t, &empty, true).unwrap();
        assert!(t.error.is_empty());
        assert_eq!(t.followups.queue.rows()[0].text, "later");
    }
    #[test]
    fn replay_after_stop_does_not_reopen_an_in_flight_permit() {
        let mut t = busy_tab();
        t.ssh.as_mut().unwrap().replay_pending = true;
        t.cancelled = true;
        let permit = json!([{"token":"a".repeat(24),"action":"Komut","detail":"cargo test"}]);
        update(&mut t, &frame(2, "ok", permit)).unwrap();
        assert_eq!(t.docs.last().unwrap().raw, "ok");
        assert!(t.cancelled && t.pending.is_empty());
        assert!(t.ssh.as_ref().unwrap().tokens.is_empty());
    }
    #[test]
    fn persistent_rejoin_replays_live_agents_and_tools_without_repeating_input() {
        let mut t = busy_tab();
        let mut send = json!({"op":"send"});
        let d = &mut t.ssh.as_mut().unwrap().delivery;
        d.issue(&mut send, true).unwrap();
        let run = d.live_ticket().unwrap().to_owned();
        d.issue(&mut json!({"op":"steer"}), false).unwrap();
        update(&mut t, &frame(3, "old", json!([]))).unwrap();
        fail(&mut t, "", true);
        t.draft = Content::with_text("draft");
        moved::rejoin(&mut t, "", &[]);
        assert_eq!(t.ssh.as_ref().unwrap().previous_agents.len(), 1);
        assert_eq!(
            t.ssh.as_ref().unwrap().delivery.live_ticket(),
            Some(run.as_str())
        );
        let mut attach = json!({"active":true,"revision":2,"key":7,"provider":"bad"});
        assert!(!resume_worker(&mut t, &attach));
        attach["provider"] = json!(t.chat.connection.provider().bin());
        assert!(resume_worker(&mut t, &attach));
        for (n, text) in [(0, ""), (1, "o")] {
            let mut short = frame(n, text, json!([]));
            short["reply"]["revision"] = json!(2);
            update(&mut t, &short).unwrap();
            assert_eq!(t.docs[1].raw, "old");
        }
        assert_eq!(t.docs[1].raw, "old");
        fail(&mut t, "", true);
        assert_eq!(t.docs[1].raw, "old");
        moved::rejoin(&mut t, "", &[]);
        assert!(resume_worker(&mut t, &attach));
        let mut short = frame(2, "li", json!([]));
        short["reply"]["revision"] = json!(2);
        update(&mut t, &short).unwrap();
        assert_eq!(t.docs[1].raw, "old");
        let mut poll = frame(4, "ve", json!([]));
        poll["reply"]["revision"] = json!(2);
        update(&mut t, &poll).unwrap();
        assert_eq!(t.docs.len(), 2);
        assert_eq!(t.docs[1].raw, "live");
        assert!(t.ssh.as_ref().unwrap().previous_agents.is_empty());
        assert_eq!(t.draft.text(), "draft");
        let a = t.open_attempt().unwrap();
        assert_eq!(a.agents.len(), 1);
        assert!(!a.steps.is_empty());
        assert!(!resume_worker(&mut t, &attach));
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
