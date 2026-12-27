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
        start: Instant::now(),
        asks,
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
fn a_late_answer_or_one_after_the_end_is_no_yes() {
    let old = || Instant::now().checked_sub(PATIENCE).unwrap();
    let (mut slot, mut out) = turn(Provider::Codex, true);
    out.request(1, &command());
    let token = permits(&mut slot)[0].0.clone();
    slot.progress.lock().unwrap().permits[0].at = old();
    assert!(permits(&mut slot).is_empty());
    assert!(slot.answer(&token, Answer::Allow).is_err());
    assert_eq!(out.decision(), Some((1, Answer::Deny)));
    // Given in time, but nobody looked before the time was over.
    out.request(2, &command());
    let token = permits(&mut slot)[0].0.clone();
    slot.answer(&token, Answer::Allow).unwrap();
    slot.progress.lock().unwrap().permits[0].at = old();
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
