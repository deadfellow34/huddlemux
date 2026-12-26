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
    let v = json!({"reply":{"v":1,"revision":0,"active":active,"offset":0},
                   "steering":status,"steer_serial":serial});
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
    {
        let requests = heard.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1]["change"], "remove");
        assert_eq!(requests[1]["entry"], 2);
        assert_eq!(requests[1]["version"], "updated");
    }
    queue(&mut a, &[(1, "En son"), (3, "Sonraki")]);
    assert_eq!(a.tabs[original].followups.steered_id(), Some(3));
    assert!(a.current().followups.direction.is_none());
    let requests = heard.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[2]["op"], "steer");
    assert_eq!(requests[2]["serial"], 1);
    assert_eq!(requests[2]["key"], 7);
    assert_eq!(requests[2]["text"], "Sonraki");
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
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["change"], "remove");
    assert_eq!(requests[0]["entry"], 2);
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
