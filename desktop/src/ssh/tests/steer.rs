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
