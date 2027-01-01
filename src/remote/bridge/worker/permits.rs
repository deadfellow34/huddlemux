//! Requests that wait for a client on the other end of an SSH connection.
use super::*;
use crate::{
    json::{Value, parse},
    refusal,
    stream::{Choice, Question},
};

/// The two sides of a running turn: what the client asks and what the agent sees.
pub(super) fn turn(provider: Provider, asks: bool) -> (Slot, Output) {
    let mut slot = Slot::new(Chat::new(provider, None).unwrap());
    slot.progress = Arc::new(Mutex::new(State {
        active: true,
        ..State::default()
    }));
    let out = Output {
        dir: slot.chat.cwd.clone(),
        hud: Hud::new(&slot.chat, &Default::default()),
        progress: slot.progress.clone(),
        asks,
        room: ROOM,
    };
    (slot, out)
}
/// The requests as the client reads them.
fn permits(slot: &mut Slot) -> Vec<(String, Option<Ask>)> {
    let text = slot.poll(0, None).unwrap();
    let v = parse(text.as_bytes()).unwrap();
    let read = |p: &Value<'_>| (p["token"].text().to_owned(), ask::read(p));
    v["permits"].items().iter().map(read).collect()
}
fn command() -> Ask {
    Ask {
        session: Some("Aynı komut için izin istenmez.".into()),
        ..Ask::new("Komut", r#"{"command":"ls"}"#)
    }
}
fn question() -> Ask {
    let q = Question {
        options: vec![Choice::new("Evet", "")],
        ..Question::new("a", "", "Hangisi?")
    };
    Ask::with_questions("Soru", vec![q])
}

#[test]
fn a_named_codex_turn_keeps_its_receipt_when_cancelled_before_the_first_word() {
    for named in [false, true] {
        let (mut slot, mut out) = turn(Provider::Codex, true);
        let path = std::env::temp_dir().join(random_code().unwrap());
        std::fs::create_dir(&path).unwrap();
        let ticket = Ticket {
            id: "a".repeat(32),
            path: path.clone(),
            persistent: false,
            provider: "codex".into(),
            revision: 1,
            session: "session".into(),
            account: Default::default(),
            own: false,
        };
        slot.progress.lock().unwrap().delivery = Some(Tracker::begin(ticket).unwrap());
        out.event(Event::Session("session".into()));
        if named {
            out.event(Event::Mark(fork::Fork::new("session", Some("turn"))));
        }
        out.event(Event::Mark(None));
        slot.stop();
        settle(
            slot.chat.clone(),
            Err("stop".into()),
            &assistant(),
            &mut out,
            &mut None,
        );
        let status = std::fs::read(path.join("status")).unwrap();
        std::fs::remove_dir_all(path).unwrap();
        let state = parse(&status).unwrap();
        assert_eq!(state["state"].text(), "cancelled");
        assert_eq!(
            state["delivery"].text(),
            if named { "accepted" } else { "unknown" }
        );
    }
}

#[test]
fn an_answer_counts_once_and_only_for_its_own_request() {
    let (mut slot, mut out) = turn(Provider::Codex, true);
    assert!(out.questions());
    assert_eq!(out.request(1, &command()), None);
    assert_eq!(out.request(2, &question()), None);
    // The same key again would leave open which of the two is meant.
    assert_eq!(out.request(1, &command()), Some(Answer::Deny));
    let shown = permits(&mut slot);
    let [(first, one), (second, two)] = &shown[..] else {
        panic!("{shown:?}")
    };
    assert_eq!(one.as_ref(), Some(&command()));
    assert_eq!(two.as_ref(), Some(&question()));
    assert_ne!(first, second);
    assert_eq!(out.decision(), None);

    assert!(slot.answer("yok", Answer::Allow).is_err());
    assert!(slot.answer("", Answer::Allow).is_err());
    slot.answer(first, Answer::Session).unwrap();
    for late in [Answer::Allow, Answer::Deny] {
        assert!(slot.answer(first, late).is_err());
    }
    assert_eq!(permits(&mut slot).len(), 1);
    assert_eq!(out.decision(), Some((1, Answer::Session)));
    // The host decides what an answer is worth, not the client.
    slot.answer(second, Answer::Allow).unwrap();
    assert_eq!(out.decision(), Some((2, Answer::Deny)));
    assert_eq!(out.decision(), None);
    assert!(slot.answer(second, Answer::Allow).is_err());
}

#[test]
fn polling_never_postpones_a_remote_command_deadline() {
    let (mut slot, mut out) = turn(Provider::Codex, true);
    assert!(out.request(1, &command()).is_none());
    let deadline = slot.progress.lock().unwrap().permits[0].until;
    assert!(deadline <= Instant::now() + Duration::from_secs(30 * 60));
    let soon = Instant::now() + Duration::from_secs(15);
    slot.progress.lock().unwrap().permits[0].until = soon;
    for _ in 0..3 {
        let result = slot.poll(0, None).unwrap();
        let v = parse(result.as_bytes()).unwrap();
        let token = v["permits"].items()[0]["token"].text();
        let left = v["permit_seconds"][token].number::<u64>().unwrap();
        assert!((1..=15).contains(&left));
        assert_eq!(slot.progress.lock().unwrap().permits[0].until, soon);
    }
    slot.progress.lock().unwrap().permits[0].until = Instant::now();
    assert_eq!(out.decision(), Some((1, Answer::Deny)));
    assert!(out.decision().is_none());
}

#[test]
fn a_late_answer_or_one_after_the_end_is_no_yes() {
    let (mut slot, mut out) = turn(Provider::Codex, true);
    out.request(1, &command());
    let token = permits(&mut slot)[0].0.clone();
    slot.progress.lock().unwrap().permits[0].until = Instant::now();
    assert!(permits(&mut slot).is_empty());
    assert!(slot.answer(&token, Answer::Allow).is_err());
    assert_eq!(out.decision(), Some((1, Answer::Deny)));
    // Given in time, but nobody looked before the time was over.
    out.request(2, &command());
    let token = permits(&mut slot)[0].0.clone();
    slot.answer(&token, Answer::Allow).unwrap();
    slot.progress.lock().unwrap().permits[0].until = Instant::now();
    assert_eq!(out.decision(), Some((2, Answer::Deny)));
    // The turn is stopped between the answer and the look at it.
    out.request(3, &command());
    let token = permits(&mut slot)[0].0.clone();
    slot.answer(&token, Answer::Allow).unwrap();
    slot.progress.lock().unwrap().cancelled = true;
    assert_eq!(out.decision(), Some((3, Answer::Deny)));
    assert_eq!(out.request(4, &command()), Some(Answer::Deny));
    assert_eq!(out.ask(&command(), &mut || true), Answer::Deny);
    assert!(slot.answer(&token, Answer::Allow).is_err());
}

#[test]
fn an_older_client_gets_what_it_always_got() {
    let (mut slot, mut out) = turn(Provider::Claude, false);
    assert!(!out.questions());
    for new in [
        question(),
        Ask::with_plan("Plan", "# Plan"),
        Ask::new("Ağ erişimi", "{}"),
        Ask::new("Ek izinler", "{}"),
        Ask::new("MCP aracı", "{}"),
        Ask::new("mcp__depo__sil", "{}"),
    ] {
        assert_eq!(out.request(1, &new), Some(Answer::Deny), "{new:?}");
    }
    assert_eq!(out.request(1, &command()), None);
    let text = slot.poll(0, None).unwrap();
    let v = parse(text.as_bytes()).unwrap();
    let permit = &v["permits"].items()[0];
    let token = permit["token"].text();
    assert_eq!(
        permit.encode(),
        format!(r#"{{"token":"{token}","action":"Komut","detail":"{{\"command\":\"ls\"}}"}}"#)
    );
    // What it was not offered it cannot choose either.
    slot.answer(token, Answer::Session).unwrap();
    assert_eq!(out.decision(), Some((1, Answer::Deny)));
    out.request(2, &command());
    let token = permits(&mut slot)[0].0.clone();
    slot.answer(&token, Answer::Allow).unwrap();
    assert_eq!(out.decision(), Some((2, Answer::Allow)));
}

#[test]
fn a_waiting_request_ends_with_its_answer_or_its_provider() {
    let (mut slot, mut out) = turn(Provider::Codex, true);
    let mut looks = 0;
    let answer = out.ask(&command(), &mut || {
        looks += 1;
        if looks == 2 {
            let token = permits(&mut slot)[0].0.clone();
            slot.answer(&token, Answer::Session).unwrap();
        }
        true
    });
    assert_eq!(answer, Answer::Session);
    // The provider is gone before the answer comes, or right after it.
    for last in [3, 4] {
        let mut looks = 0;
        let answer = out.ask(&command(), &mut || {
            looks += 1;
            if looks == 3 && last == 4 {
                let token = permits(&mut slot)[0].0.clone();
                slot.answer(&token, Answer::Allow).unwrap();
            }
            looks < last
        });
        assert_eq!(answer, Answer::Deny);
        assert!(permits(&mut slot).is_empty());
    }
}

#[test]
fn a_broken_lock_is_never_a_yes() {
    let (mut slot, mut out) = turn(Provider::Codex, true);
    out.request(1, &command());
    let token = permits(&mut slot)[0].0.clone();
    slot.answer(&token, Answer::Allow).unwrap();
    let shared = slot.progress.clone();
    let broken = thread::spawn(move || {
        let _guard = shared.lock().unwrap();
        panic!("the lock breaks on purpose")
    });
    assert!(broken.join().is_err());
    assert_eq!(out.decision(), None);
    assert_eq!(out.request(2, &command()), Some(Answer::Deny));
    assert_eq!(out.ask(&command(), &mut || true), Answer::Deny);
    out.withdraw(1);
    assert!(slot.answer(&token, Answer::Allow).is_err());
}

#[test]
fn a_client_that_can_send_a_note_hears_that_it_got_lost() {
    for asks in [true, false] {
        for lost in [refusal::UNSENT, refusal::FORM_RULE] {
            let (mut slot, mut out) = turn(Provider::Codex, asks);
            out.event(Event::Notice(lost.into()));
            // What else the core has to say is not about an answer.
            out.event(Event::Notice("Başka bir haber".into()));
            let told = slot.poll(0, None).unwrap();
            assert_eq!(told.contains(lost), asks);
            assert!(!told.contains("Başka"));
        }
    }
}

#[test]
fn a_tool_server_that_does_not_start_is_told_over_ssh_too() {
    let (mut slot, mut out) = turn(Provider::Codex, true);
    let told = "“depo” adlı MCP sunucusu açılamadı, araçları bu sohbette yok: No such file";
    out.event(Event::Notice(told.into()));
    let reply = slot.poll(0, None).unwrap();
    let reply = parse(reply.as_bytes()).unwrap();
    assert_eq!(reply["reply"]["notice"].text(), told);
}

#[test]
fn what_keeps_an_answer_from_coming_is_told_over_ssh_too() {
    for told in [
        "Codex’in otomatik denetimi uyardı: too many requests",
        "Claude konuşmayı özetleyemedi, sohbet olduğu gibi duruyor: too short",
        "Bir hook mesajını durdurdu, asistan onu okumadı: a secret",
        "Bu yanıt başka bir modelden geliyor: claude-b",
        "Codex hedefte durdu, hedefin token bütçesi bitti.",
    ] {
        let (mut slot, mut out) = turn(Provider::Claude, true);
        out.event(Event::Notice(told.into()));
        let reply = slot.poll(0, None).unwrap();
        let reply = parse(reply.as_bytes()).unwrap();
        assert_eq!(reply["reply"]["notice"].text(), told);
    }
}

#[test]
fn what_the_assistant_said_about_a_failure_comes_with_its_end() {
    for asks in [true, false] {
        let (mut slot, mut out) = turn(Provider::Codex, asks);
        crate::failure::tell(
            crate::failure::Failure::of(crate::failure::Kind::Unknown),
            "needs a newer version",
            &mut out,
        );
        slot.progress.lock().unwrap().active = false;
        let told = slot.poll(0, None).unwrap();
        let told = parse(told.as_bytes()).unwrap();
        let reason = if asks { "needs a newer version" } else { "" };
        assert_eq!(told["failure_reason"].text(), reason);
    }
}

#[test]
fn the_plan_of_a_turn_reaches_the_window_when_the_turn_ends() {
    let plan = "# Plan\n\n1. \"Şema\"yı yaz.";
    let (mut slot, mut out) = turn(Provider::Codex, true);
    out.event(Event::Proposal("# Eski".into()));
    out.event(Event::Proposal(plan.into()));
    assert!(!slot.poll(0, None).unwrap().contains("Şema"), "it runs on");
    slot.progress.lock().unwrap().active = false;
    let told = slot.poll(0, None).unwrap();
    let told = parse(told.as_bytes()).unwrap();
    assert_eq!(told["proposal"].text(), plan);
    // A turn without a plan says nothing about one.
    let (mut slot, _out) = turn(Provider::Codex, true);
    slot.progress.lock().unwrap().active = false;
    assert!(!slot.poll(0, None).unwrap().contains("proposal"));
}

#[test]
fn an_open_question_outlives_the_permission_deadline() {
    let (mut slot, mut out) = turn(Provider::Claude, true);
    assert_eq!(out.patience(), None);
    out.request(1, &question());
    // The permission deadline is irrelevant to a question.
    let soon = Instant::now() + Duration::from_secs(60);
    slot.progress.lock().unwrap().permits[0].until = soon;
    let told = slot.poll(0, None).unwrap();
    let told = parse(told.as_bytes()).unwrap();
    assert!(told["patient"].yes(), "the window counts nothing down");
    assert!(!told["permit_seconds"][told["permits"].items()[0]["token"].text()].exists());
    let token = told["permits"].items()[0]["token"].text();
    // Nobody but the user can answer a question, however long no window was there.
    slot.progress.lock().unwrap().permits[0].until = Instant::now();
    assert_eq!(out.decision(), None);
    let given = Answer::Choices(vec![vec!["Evet".into()]]);
    slot.answer(token, given.clone()).unwrap();
    assert_eq!(out.decision(), Some((1, given)));
    assert!(!slot.poll(0, None).unwrap().contains("patient"));
}
