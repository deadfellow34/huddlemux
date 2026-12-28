use super::*;
use crate::{follow::Action, testing::answers};
use iced::widget::text_editor::Content;

fn running() -> App {
    let mut a = app();
    a.far("Ofis", "/srv/proje".into());
    a.page = Page::Chat;
    a.prefs.direct = true;
    let t = a.tab();
    t.chat.id = Some("uzak".into());
    t.ssh.as_mut().unwrap().key = 7;
    (t.turn, t.busy) = (1, true);
    t.begin_attempt("Testleri çalıştır".into(), None);
    t.followups.can_steer = true;
    t.followups.queue.add("En son".into(), 1).unwrap();
    t.followups.queue.add("İlk".into(), 1).unwrap();
    a
}

fn reply(a: &mut App, op: Op, result: Result<Value, String>) {
    let t = a
        .tabs
        .iter()
        .find(|t| t.chat.id.as_deref() == Some("uzak"))
        .unwrap();
    let s = t.ssh.as_ref().unwrap();
    let (space, id, turn, seq) = (s.space.clone(), t.id, t.turn, s.seq + 1);
    let _ = answers(a.ssh_reply(0, &space, id, turn, op, result.map(|v| (seq, v))));
}

fn poll(a: &mut App, serial: u64, status: &str, active: bool) {
    let mut v = json!({"reply":{"v":1,"revision":0,"active":active,"offset":0},
                   "steering":status,"steer_serial":serial});
    let t = a
        .tabs
        .iter()
        .find(|t| t.chat.id.as_deref() == Some("uzak"))
        .unwrap();
    if let Some(id) = t.followups.steered_id() {
        let s = t.ssh.as_ref().unwrap();
        v["steer_delivery_id"] = json!(s.delivery.upload_ticket(id));
        v["queue_from"] = json!(s.queue_version);
        v["queue_version"] = json!("a".repeat(24));
    }
    reply(a, Op::Poll, Ok(v));
}

fn queue(a: &mut App, rows: &[(u64, &str)]) {
    let rows: Vec<_> = rows
        .iter()
        .map(|(id, text)| json!({"id":id,"turn":1,"text":text}))
        .collect();
    reply(
        a,
        Op::Queue,
        Ok(json!({"serial":3,"paused":false,"version":"updated","rows":rows})),
    );
}

#[test]
fn interrupt_keeps_running_if_a_host_cannot_accept_the_next_limit() {
    let mut a = running();
    let conn = a.current().chat.connection;
    assert!(a.offers_interrupt());
    a.prefs
        .agent_limits
        .set(conn, true, std::num::NonZeroU8::new(4));
    let feature = huddlemux_core::remote::bridge::SUBAGENT_LIMIT;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh
        .links
        .get_mut(&space)
        .unwrap()
        .features
        .retain(|s| s != feature);
    let id = a.current().id;
    let _ = a.queue_action(Action::Interrupt(id, 1, Some(1)));
    assert!(!a.current().cancelled && !a.offers_interrupt());
    a.ssh
        .links
        .get_mut(&space)
        .unwrap()
        .features
        .push(feature.into());
    assert!(a.offers_interrupt());
}

#[test]
fn interrupt_needs_a_saved_head_and_the_final_poll_before_it_claims_the_message() {
    let mut a = running();
    let heard = a.far_hears();
    let id = a.current().id;
    a.tab().followups.queue = Default::default();
    a.tab().draft = Content::with_text("next");
    let _ = answers(a.queue_action(Action::Interrupt(id, 1, None)));
    assert!(!a.current().cancelled);
    assert_eq!(heard.lock().unwrap()[0]["change"], "add");
    queue(&mut a, &[(3, "next")]);
    assert!(a.current().cancelled);
    assert_eq!(heard.lock().unwrap()[1]["op"], "cancel");
    reply(&mut a, Op::Cancel, Ok(json!({})));
    poll(&mut a, 0, "", true);
    assert!(!a.current().followups.ready);
    assert_eq!(a.current().turn, 1);
    poll(&mut a, 0, "", false);
    assert!(a.current().followups.ready);
    let _ = answers(a.go_on());
    let messages = heard.lock().unwrap();
    let sent = messages.last().unwrap();
    assert_eq!(sent["op"], "send");
    assert_eq!(sent["entry"], 3);
    assert_eq!(sent["version"], "updated");
}

#[test]
fn a_stop_that_does_not_arrive_can_be_pressed_again() {
    let mut a = running();
    let heard = a.far_hears();
    let ask = |a: &mut App| {
        let page = json!({"reply":{"v":1,"revision":0,"active":true,"offset":0},
            "permits":[{"token":"a".repeat(24),"action":"Komut","detail":"cargo test"}]});
        reply(a, Op::Poll, Ok(page));
        a.current().pending.len()
    };
    assert_eq!(ask(&mut a), 1);
    let _ = answers(a.update(Msg::Cancel));
    assert!(a.current().cancelled && a.current().pending.is_empty());
    reply(
        &mut a,
        Op::Cancel,
        Err("Kalıcı göreve erişilemiyor.".into()),
    );
    let t = a.current();
    assert!(t.busy && !t.cancelled && t.notice.is_empty());
    assert_eq!(t.error, "Kalıcı göreve erişilemiyor.");
    // The assistant still waits for the answer.
    assert_eq!(ask(&mut a), 1);
    let _ = answers(a.update(Msg::Cancel));
    assert!(a.current().cancelled);
    let messages = heard.lock().unwrap();
    let stops = messages.iter().filter(|m| m["op"] == "cancel").count();
    assert_eq!(stops, 2);
}

#[test]
fn a_stop_that_was_lost_with_the_connection_is_sent_again() {
    for stopped in [true, false] {
        let mut a = running();
        let bin = a.current().chat.connection.provider().bin();
        let s = a.tab().ssh.as_mut().unwrap();
        s.delivery.enabled = true;
        s.delivery.issue(&mut json!({"op":"send"}), true).unwrap();
        let space = s.space.clone();
        if stopped {
            // The connection is gone before anybody has read it.
            let _ = a.update(Msg::Cancel);
        }
        while a.current().busy {
            reply(&mut a, Op::Poll, Err("lost".into()));
        }
        let row = json!({"key":8,"session":"uzak","provider":bin});
        assert!(moved::rejoin(a.tab(), &space, &[row]));
        a.tab().ssh.as_mut().unwrap().reattach = true;
        let heard = a.far_hears();
        let attached = json!({"key":8,"revision":1,"session":"uzak","provider":bin,"active":true});
        reply(&mut a, Op::Reattach, Ok(attached));
        assert!(a.current().busy && a.current().cancelled == stopped);
        let messages = heard.lock().unwrap();
        let mut stops = messages.iter().filter(|m| m["op"] == "cancel");
        assert_eq!(
            stops.next().map(|m| m["key"].clone()),
            stopped.then(|| json!(8))
        );
        assert!(stops.next().is_none());
    }
}

#[test]
fn interrupt_does_not_cancel_before_the_exact_draft_is_saved() {
    let mut a = running();
    let id = a.current().id;
    a.tab().followups.queue = Default::default();
    a.tab().draft = Content::with_text("my message");
    let _ = a.queue_action(Action::Interrupt(id, 1, None));
    queue(&mut a, &[(1, "unrelated")]);
    assert!(!a.current().cancelled);
    assert_eq!(a.current().draft.text(), "my message");
    assert!(a.current().followups.queue.rows().is_empty());
}

#[test]
fn interrupt_refuses_read_only_and_cannot_replay_on_a_lost_poll() {
    let mut a = running();
    let id = a.current().id;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().write = false;
    let _ = a.queue_action(Action::Interrupt(id, 1, Some(1)));
    assert!(!a.current().cancelled);
    a.ssh.links.get_mut(&space).unwrap().write = true;
    let _ = a.queue_action(Action::Interrupt(id, 1, Some(1)));
    assert!(a.current().cancelled);
    reply(&mut a, Op::Poll, Err("lost".into()));
    assert!(a.current().followups.queue.paused);
    assert!(!a.current().followups.ready);
    assert_eq!(a.current().followups.queue.rows().len(), 2);
}

#[test]
fn acknowledgement_during_add_removes_once_then_steers_in_the_original_tab() {
    let mut a = running();
    let heard = a.far_hears();
    let _ = a.ssh_follow(Action::Into(2));
    reply(&mut a, Op::Steer(1), Ok(json!({})));
    assert_eq!(heard.lock().unwrap()[0]["op"], "poll");
    poll(&mut a, 1, "", true);
    assert!(a.current().followups.can_steer);
    a.tab().draft = Content::with_text("Sonraki");
    let _ = a.ssh_follow(Action::AddLive);
    assert!(matches!(
        a.current().followups.pending,
        Some(Action::AddLive)
    ));
    let original = a.active;
    a.far("Ev", "/srv/ev".into());
    poll(&mut a, 1, "accepted", true);
    assert_eq!(heard.lock().unwrap().len(), 1);
    queue(&mut a, &[(1, "En son"), (2, "İlk"), (3, "Sonraki")]);
    assert_eq!(
        a.tabs[original]
            .followups
            .queue
            .rows()
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>(),
        [1, 3]
    );
    assert_eq!(a.tabs[original].followups.steered_id(), Some(3));
    assert!(a.current().followups.direction.is_none());
    let requests = heard.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let req = &requests[1];
    assert_eq!(req["op"], "queue-steer-v1");
    assert_eq!(req["entry"], 3);
    assert_eq!(req["version"], "updated");
    assert_eq!(req["session"], "uzak");
    assert_eq!(req["turn"], 1);
    assert_eq!(req["serial"], 1);
    assert_eq!(req["key"], 7);
    assert_eq!(req["text"], "Sonraki");
}

#[test]
fn explicit_queue_entries_wait_even_with_direct_send_enabled() {
    let mut a = running();
    let heard = a.far_hears();
    a.tab().draft = Content::with_text("Sonraki");
    let _ = a.ssh_follow(Action::Add);
    queue(&mut a, &[(1, "En son"), (2, "İlk"), (3, "Sonraki")]);
    poll(&mut a, 0, "ready", true);
    assert!(heard.lock().unwrap().is_empty());
    assert!(a.current().followups.direction.is_none());
}

#[test]
fn live_add_after_end_or_lost_confirmation_waits_for_the_user() {
    for ended in [false, true] {
        let mut a = running();
        let heard = a.far_hears();
        a.tab().followups.queue = Default::default();
        a.tab().draft = Content::with_text("İlk");
        let _ = a.ssh_follow(Action::Steer);
        a.tab().draft = Content::with_text("Sonraki");
        let _ = a.ssh_follow(Action::AddLive);
        if ended {
            poll(&mut a, 1, "accepted", false);
        } else {
            poll(&mut a, 1, "unknown", true);
            poll(&mut a, 1, "ready", true);
        }
        queue(&mut a, &[(3, "Sonraki")]);
        let f = &a.current().followups;
        assert!(f.queue.paused && !f.ready);
        assert_eq!(f.queue.rows()[0].text, "Sonraki");
        assert_eq!(
            a.current().draft.text().trim_end(),
            if ended { "" } else { "İlk" }
        );
        assert!(f.next_steer().is_none() && f.direction.is_none());
        assert!(heard.lock().unwrap().is_empty());
    }
}

#[test]
fn a_marked_row_can_be_removed_while_another_is_in_flight() {
    let mut a = running();
    let heard = a.far_hears();
    let _ = a.ssh_follow(Action::Into(2));
    a.tab().followups.request_steer(1);
    let _ = a.ssh_follow(Action::Remove(1));
    assert!(matches!(
        a.current().followups.pending,
        Some(Action::Remove(1))
    ));
    queue(&mut a, &[(2, "İlk")]);
    let f = &a.current().followups;
    assert!(!f.wants_steer(1));
    assert_eq!(f.steered_id(), Some(2));
    assert!(heard.lock().unwrap().is_empty());
}

#[test]
fn stale_acceptance_unknown_or_end_never_removes_a_waiting_message() {
    for (serial, status, active) in [(1, "unknown", true), (1, "", false), (2, "accepted", true)] {
        let mut a = running();
        let heard = a.far_hears();
        let _ = a.ssh_follow(Action::Into(2));
        poll(&mut a, 0, "accepted", true);
        assert_eq!(a.current().followups.steered_id(), Some(2));
        poll(&mut a, serial, status, active);
        assert!(heard.lock().unwrap().is_empty());
        assert!(a.current().followups.direction.is_none());
        assert!(a.current().followups.queue.paused);
        assert_eq!(a.current().followups.queue.rows().len(), 2);
    }
}

#[test]
fn only_a_matching_rejection_rolls_back_the_serial() {
    let mut a = running();
    let _ = a.ssh_follow(Action::Into(2));
    reply(&mut a, Op::Steer(0), Err("geç".into()));
    assert_eq!(a.current().followups.steered_id(), Some(2));
    reply(&mut a, Op::Steer(1), Err("ret".into()));
    assert_eq!(a.current().ssh.as_ref().unwrap().steer_serial, 0);
    assert!(a.current().followups.direction.is_none());
    assert_eq!(a.current().followups.queue.rows().len(), 2);
    assert!(a.current().followups.queue.paused);
    assert_eq!(a.current().error, "ret");
}

#[test]
fn lost_receipt_preserves_same_prefix_and_new_words_while_a_queue_add_is_pending() {
    let mut a = running();
    a.tab().draft = Content::with_text("İlk cümle");
    let _ = a.queue_action(Action::Steer);
    a.tab().draft = Content::with_text("İlk");
    let _ = a.queue_action(Action::Steer);
    a.tab().draft = Content::with_text("İlk\nYeni yazı");
    reply(&mut a, Op::Steer(1), Err("ret".into()));
    queue(&mut a, &[(1, "En son"), (2, "İlk"), (3, "İlk")]);
    assert_eq!(
        a.current().draft.text().trim_end(),
        "İlk cümle\n\nYeni yazı"
    );
    assert!(a.current().followups.queue.paused);
}

#[test]
fn a_matching_receipt_crossing_stop_is_honored_without_steering_again() {
    let mut a = running();
    let heard = a.far_hears();
    let _ = a.queue_action(Action::Into(2));
    let _ = a.queue_action(Action::Into(1));
    a.tab().cancelled = true;
    poll(&mut a, 1, "accepted", false);
    assert!(a.current().followups.direction.is_none());
    assert_eq!(a.current().followups.queue.rows().len(), 1);
    assert!(a.current().followups.queue.paused);
    let requests = heard.lock().unwrap();
    assert!(
        requests.is_empty(),
        "The host owns removal even if the window closes now"
    );
    assert_eq!(
        a.current().ssh.as_ref().unwrap().queue_version,
        "a".repeat(24)
    );
}

#[test]
fn a_late_resume_does_not_replay_an_unconfirmed_direction() {
    let mut a = running();
    a.tab().followups.queue.pause();
    let _ = a.queue_action(Action::Into(2));
    let _ = a.queue_action(Action::Toggle);
    poll(&mut a, 1, "unknown", true);
    queue(&mut a, &[(1, "En son"), (2, "İlk")]);
    assert!(a.current().followups.queue.paused);
    poll(&mut a, 1, "ready", false);
    assert!(a.current().followups.queue.paused);
}

#[test]
fn a_poll_places_the_instruction_between_the_two_parts_of_the_answer() {
    use crate::story::Kind;
    let mut a = running();
    a.tab().draft = Content::with_text("Araya");
    let _ = a.queue_action(Action::Steer);
    let text = "ÖnceSonra";
    let v = json!({"reply":{"v":1,"revision":0,"active":true,"offset":text.len(),"delta":text},
                   "steering":"accepted","steer_serial":1,"steer_at":"Önce".len(),"steer_row":0});
    reply(&mut a, Op::Poll, Ok(v));
    let d = a.current().docs.last().unwrap();
    let kinds: Vec<_> = d.pieces.iter().map(|piece| piece.kind).collect();
    assert_eq!(kinds, [Kind::Answer, Kind::Word, Kind::Answer]);
    assert_eq!(d.raw, text);
}

#[test]
fn a_missing_remote_file_blocks_automatic_and_live_delivery_until_explicitly_resolved() {
    let mut a = running();
    let heard = a.far_hears();
    let row = json!({"serial":1,"rows":[{"id":1,"text":"look","expected_files":2,"turn":1}]});
    let encoded = row.to_string();
    let raw = huddlemux_core::json::parse(encoded.as_bytes()).unwrap();
    let t = a.tab();
    t.ssh.as_mut().unwrap().queue_version = "v1".into();
    t.followups.queue = huddlemux_core::queue::Queue::decode(&raw).unwrap();
    t.followups.show = true;
    assert!(!t.followups.goes_in(&t.followups.queue.rows()[0]));
    let id = t.id;
    let _ = answers(a.queue_action(Action::Into(1)));
    let _ = answers(a.queue_action(Action::Interrupt(id, 1, Some(1))));
    assert!(!a.current().cancelled);
    a.tab().busy = false;
    let _ = answers(a.dequeue());
    assert!(a.current().followups.queue.paused);
    assert_eq!(a.current().followups.queue.rows().len(), 1);
    let _ = a.queue_action(Action::Edit(1));
    assert_eq!(a.current().followups.edit_missing(), Some(1));
    let _ = answers(a.queue_action(Action::Save));
    let _ = answers(a.queue_action(Action::SaveText(id, 1, "stale".into())));
    assert!(heard.lock().unwrap().is_empty());
    let _ = answers(a.queue_action(Action::SaveText(id, 1, "v1".into())));
    let requests = heard.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["change"], "edit");
    assert_eq!(requests[0]["expected_files"], 0);
}

#[test]
fn an_old_host_cannot_turn_a_queued_delivery_into_an_untracked_instruction() {
    let mut a = running();
    let heard = a.far_hears();
    a.ssh
        .links
        .values_mut()
        .next()
        .unwrap()
        .features
        .retain(|name| name != "queue-steer-v1");
    let _ = answers(a.queue_action(Action::Into(2)));
    assert!(heard.lock().unwrap().is_empty());
    assert!(a.current().followups.queue.paused);
    assert_eq!(a.current().followups.queue.rows().len(), 2);
    assert!(a.current().error.contains("güncelle"));
}

/// An answer of the host as it comes in the window, with all that follows it.
fn arrives(a: &mut App, op: Op, result: Result<Value, String>) {
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    let (space, id, turn, seq) = (s.space.clone(), t.id, t.turn, s.seq + 1);
    let result = result.map(|v| (seq, v));
    let _ = answers(a.update(message(Ui::Result(0, space, id, turn, op, result))));
}
fn added(heard: &std::sync::Mutex<Vec<Value>>) -> Vec<String> {
    let heard = heard.lock().unwrap();
    let adds = heard.iter().filter(|v| v["change"] == "add");
    adds.map(|v| v["text"].as_str().unwrap().to_owned())
        .collect()
}
fn holds(rows: &[(u64, &str)]) -> Result<Value, String> {
    let rows = rows
        .iter()
        .map(|(id, text)| json!({"id":id,"turn":1,"text":text}));
    let rows: Vec<_> = rows.collect();
    Ok(json!({"serial":3,"paused":false,"version":"updated","rows":rows}))
}
fn starting() -> App {
    let mut a = running();
    a.prefs.direct = false;
    a.tab().followups.queue = Default::default();
    a.tab().followups.can_steer = false;
    a.tab().ssh.as_mut().unwrap().starting = true;
    a
}

#[test]
fn enter_in_the_moment_a_turn_starts_puts_the_message_into_the_queue() {
    let mut a = starting();
    let heard = a.far_hears();
    a.tab().draft = Content::with_text("Sonra özetle");
    let _ = answers(a.update(Msg::Send));
    assert_eq!(a.current().error, "");
    assert!(added(&heard).is_empty());
    // The user writes on before the host has the turn.
    a.tab().draft = Content::with_text("Sonra özetle\nve yenisi");
    arrives(&mut a, Op::Run, Ok(json!({"_key":7,"revision":1})));
    assert_eq!(added(&heard), ["Sonra özetle"]);
    arrives(&mut a, Op::Queue, holds(&[(1, "Sonra özetle")]));
    let t = a.current();
    assert_eq!(t.followups.queue.rows()[0].text, "Sonra özetle");
    assert_eq!(t.draft.text().trim_end(), "ve yenisi");
    assert_eq!((t.error.as_str(), t.notice.as_str()), ("", ""));
    assert_eq!(added(&heard).len(), 1);
}

#[test]
fn enter_while_the_last_addition_is_on_its_way_adds_the_next_message_after_it() {
    let mut a = starting();
    a.tab().ssh.as_mut().unwrap().starting = false;
    let heard = a.far_hears();
    a.tab().draft = Content::with_text("Bir");
    // The key is pressed twice, and the next message is written before the box is empty.
    let _ = answers(a.update(Msg::Send));
    let _ = answers(a.update(Msg::Send));
    assert_eq!(a.current().error, "");
    a.tab().draft = Content::with_text("Bir\nİki");
    let _ = answers(a.update(Msg::Send));
    assert_eq!(a.current().error, "");
    assert_eq!(added(&heard), ["Bir"]);
    arrives(&mut a, Op::Queue, holds(&[(1, "Bir")]));
    assert_eq!(added(&heard), ["Bir", "İki"]);
    arrives(&mut a, Op::Queue, holds(&[(1, "Bir"), (2, "İki")]));
    let t = a.current();
    assert_eq!(t.draft.text().trim(), "");
    assert_eq!((t.followups.queue.rows().len(), t.error.as_str()), (2, ""));
    assert_eq!(added(&heard).len(), 2);
}

#[test]
fn a_message_that_waited_for_a_turn_that_never_began_stays_in_the_box() {
    let mut a = starting();
    let heard = a.far_hears();
    a.tab().draft = Content::with_text("Sonra özetle");
    let _ = answers(a.update(Msg::Send));
    arrives(
        &mut a,
        Op::Run,
        Err("Uzak bilgisayarda asistan bulunamadı.".into()),
    );
    let t = a.tab();
    assert!(!t.busy && added(&heard).is_empty());
    assert_eq!(t.draft.text().trim_end(), "Sonra özetle");
    assert!(!t.error.is_empty());
    // The next turn does not send it by itself.
    let t = a.tab();
    t.draft = Content::with_text("Sonra özetle, ama kısa");
    (t.turn, t.busy) = (2, true);
    t.begin_attempt("Başka".into(), None);
    let _ = answers(a.update(Msg::Tick));
    assert!(added(&heard).is_empty());
}

/// The answer runs, and a change of the queue has not come back yet.
fn changing() -> (App, Arc<std::sync::Mutex<Vec<Value>>>) {
    let mut a = running();
    let heard = a.far_hears();
    let _ = answers(a.update(Msg::Queue(Action::Remove(1))));
    assert!(a.current().followups.pending.is_some());
    (a, heard)
}
fn enters(a: &mut App, words: &str) {
    a.tab().draft = Content::with_text(words);
    let _ = answers(a.update(Msg::Send));
}
fn directed(heard: &std::sync::Mutex<Vec<Value>>) -> Vec<String> {
    let heard = heard.lock().unwrap();
    let steers = heard.iter().filter(|v| v["op"] == "steer");
    steers.map(|v| get(v, "text")).collect()
}
fn stands(a: &App) -> String {
    a.current().draft.text().trim_end().to_owned()
}

#[test]
fn a_message_for_the_running_answer_that_waited_goes_once_and_leaves_the_box() {
    let (mut a, heard) = changing();
    enters(&mut a, "Dur, önce bunu yap");
    assert!(directed(&heard).is_empty());
    arrives(&mut a, Op::Queue, holds(&[(2, "İlk")]));
    assert_eq!(directed(&heard), ["Dur, önce bunu yap"]);
    assert_eq!(stands(&a), "");
    let _ = answers(a.update(Msg::Send));
    assert_eq!(directed(&heard).len(), 1);
    assert!(added(&heard).is_empty());
}

#[test]
fn what_is_written_after_such_a_message_stays_and_a_refusal_brings_it_back_once() {
    let (mut a, heard) = changing();
    enters(&mut a, "Dur");
    a.tab().draft = Content::with_text("Dur\nve sonra");
    arrives(&mut a, Op::Queue, holds(&[(2, "İlk")]));
    assert_eq!(directed(&heard), ["Dur"]);
    assert_eq!(stands(&a), "ve sonra");
    arrives(&mut a, Op::Steer(1), Err("Olmadı.".into()));
    assert_eq!(stands(&a), "Dur\n\nve sonra");
    // One that does not even leave this window stays where it is.
    let (mut a, heard) = changing();
    enters(&mut a, "Dur");
    a.ssh.links.values_mut().for_each(|link| link.steer = false);
    arrives(&mut a, Op::Queue, holds(&[(2, "İlk")]));
    assert!(directed(&heard).is_empty() && !a.current().error.is_empty());
    assert_eq!(stands(&a), "Dur");
}

#[test]
fn an_addition_and_then_a_message_for_the_running_answer_go_out_once_each() {
    let mut a = running();
    a.prefs.direct = false;
    a.tab().followups.queue = Default::default();
    let heard = a.far_hears();
    enters(&mut a, "Bir");
    a.tab().draft = Content::with_text("Bir\nİki");
    let _ = answers(a.update(Msg::Queue(Action::Now)));
    arrives(&mut a, Op::Queue, holds(&[(1, "Bir")]));
    assert_eq!(
        (added(&heard), directed(&heard)),
        (vec!["Bir".into()], vec!["İki".into()])
    );
    assert_eq!(stands(&a), "");
}

#[test]
fn a_command_behind_a_message_on_its_way_does_not_become_a_message() {
    let mut a = starting();
    a.tab().ssh.as_mut().unwrap().starting = false;
    let heard = a.far_hears();
    enters(&mut a, "Bir");
    // It would run here, in a shell.
    enters(&mut a, "Bir\n!ls");
    arrives(&mut a, Op::Queue, holds(&[(1, "Bir")]));
    assert_eq!(added(&heard), ["Bir"]);
    assert_eq!(stands(&a), "!ls");
    assert!(!a.current().error.is_empty());
}

#[test]
fn only_what_stood_beside_the_box_at_enter_goes_with_the_message_that_waited() {
    let note = |words: &str| crate::along::sample(words);
    let left = |a: &App| -> Vec<String> {
        let notes = a.current().along.written();
        notes.map(|n| n.text.clone()).collect()
    };
    let mut a = starting();
    a.tab().ssh.as_mut().unwrap().starting = false;
    let heard = a.far_hears();
    enters(&mut a, "Bir");
    // Nothing but a note is added to it.
    a.tab().along = note("Neden iki?");
    let _ = answers(a.update(Msg::Send));
    a.tab().along = note("Neden iki?").join(note("Sonradan"));
    arrives(&mut a, Op::Queue, holds(&[(1, "Bir")]));
    let sent = added(&heard);
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains("Neden iki?") && !sent[1].contains("Sonradan"));
    arrives(&mut a, Op::Queue, holds(&[(1, "Bir"), (2, &sent[1])]));
    assert_eq!(
        (stands(&a).as_str(), left(&a)),
        ("", vec!["Sonradan".to_owned()])
    );
    // The same with a message that goes into the running answer.
    let (mut a, heard) = changing();
    a.tab().along = note("Neden iki?");
    enters(&mut a, "Dur");
    a.tab().along = note("Neden iki?").join(note("Sonradan"));
    arrives(&mut a, Op::Queue, holds(&[(2, "İlk")]));
    let sent = directed(&heard);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("Neden iki?") && !sent[0].contains("Sonradan"));
    assert_eq!(
        (stands(&a).as_str(), left(&a)),
        ("", vec!["Sonradan".to_owned()])
    );
}

#[test]
fn a_picture_alone_goes_with_the_enter_that_waited_and_a_later_one_does_not() {
    let dir = std::env::temp_dir().join(format!("hx-entered-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let adds = |a: &mut App, name: &str| {
        let path = dir.join(name);
        image::RgbImage::new(6, 4).save(&path).unwrap();
        let task = a.update(Msg::Dropped(vec![path]));
        crate::testing::run(a, task, |m| matches!(m, Msg::Picture(_)))
    };
    let mut a = starting();
    a.tab().ssh.as_mut().unwrap().starting = false;
    let links = a.ssh.links.values_mut();
    links.for_each(|link| {
        link.features
            .push(huddlemux_core::remote::bridge::QUEUE_FILES.into())
    });
    let heard = a.far_hears();
    enters(&mut a, "Bir");
    adds(&mut a, "bir.png");
    let _ = answers(a.update(Msg::Send));
    adds(&mut a, "iki.png");
    arrives(&mut a, Op::Queue, holds(&[(1, "Bir")]));
    let sent = added(&heard);
    assert_eq!(sent.len(), 2, "{}", a.current().error);
    assert_eq!(heard.lock().unwrap().last().unwrap()["expected_files"], 1);
    arrives(&mut a, Op::Queue, holds(&[(1, "Bir"), (2, &sent[1])]));
    let names = |shots: &[crate::pictures::Shot]| -> Vec<_> {
        shots.iter().map(|shot| shot.file.name()).collect()
    };
    let t = a.current();
    assert_eq!(names(t.followups.pictures(2)), ["bir.png"]);
    assert_eq!(names(&t.pictures), ["iki.png"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_note_does_not_overtake_the_message_before_it_that_was_refused() {
    let mut a = starting();
    a.tab().ssh.as_mut().unwrap().starting = false;
    let heard = a.far_hears();
    enters(&mut a, "Bir");
    a.tab().along = crate::along::sample("Neden iki?");
    let _ = answers(a.update(Msg::Send));
    arrives(&mut a, Op::Queue, Err("Sıra dolu (16 mesaj).".into()));
    assert_eq!(added(&heard), ["Bir"]);
    assert_eq!(
        (stands(&a).as_str(), a.current().along.is_empty()),
        ("Bir", false)
    );
}
