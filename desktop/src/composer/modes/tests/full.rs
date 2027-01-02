use super::*;

fn confirm(a: &mut App) {
    let _ = a.update(Act::Pick(Mode::Full).into());
    let _ = a.update(Act::Full(true).into());
}

#[test]
fn reselecting_full_keeps_a_remembered_choice_but_does_not_arm_unrelated_turns() {
    let (mut a, asked) = app(Connection::Codex);
    a.prefs.bypass_policy = 1;
    confirm(&mut a);
    let _ = a.update(Act::Pick(Mode::Full).into());
    assert!(a.extra.bypass_session.contains(&computer_of(a.current())));
    send(&mut a, &asked, "test");
    a.tab().turn += 1;
    let t = a.current();
    let request = Request::new(t.id, t.turn, 3, "Komut".into(), "ls".into());
    assert!(!t.grants_tool(&request));
    assert!(a.mode_refused().unwrap().contains("yeniden onayla"));
    let _ = a.update(Act::Pick(Mode::Full).into());
    assert!(a.asks_full());
    assert!(!a.current().grants_tool(&request));
    let _ = a.update(Act::Full(true).into());
    assert!(a.current().grants_tool(&request));
}

#[test]
fn starting_full_covers_the_same_command_as_switching_mid_turn() {
    for (conn, action) in [
        (Connection::Codex, "Komut"),
        (Connection::Claude, "Bash"),
        (Connection::Claude, "PowerShell"),
    ] {
        let (mut a, asked) = app(conn);
        confirm(&mut a);
        assert_eq!(send(&mut a, &asked, "test").mode, Mode::Full);
        let (worker, given) = Handle::asking(5);
        a.tab().worker = Some(worker);
        let (id, turn) = (a.current().id, a.current().turn);
        let request = |key| {
            Output::Ask(Request::new(
                id,
                turn,
                key,
                action.into(),
                r#"{"command":"rm ./test-output.tmp"}"#.into(),
            ))
        };
        emit(&mut a, request(1));
        assert_eq!(given.try_recv(), Ok((turn, 1, Answer::Allow)), "{conn:?}");
        assert!(a.current().pending.is_empty());
        let _ = a.update(Act::Pick(Mode::Ask).into());
        emit(&mut a, request(2));
        assert!(given.try_recv().is_err());
        assert_eq!(a.current().pending.len(), 1);
        confirm(&mut a);
        assert_eq!(given.try_recv(), Ok((turn, 2, Answer::Allow)));
        assert!(a.current().pending.is_empty());
    }
}

#[test]
fn an_uncertain_command_explains_why_full_access_still_asks() {
    let (mut a, asked) = app(Connection::Claude);
    confirm(&mut a);
    send(&mut a, &asked, "test");
    let t = a.current();
    let mut r = Request::new(
        t.id,
        t.turn,
        4,
        "PowerShell".into(),
        r#"{"command":"ls"}"#.into(),
    );
    r.ask.unsure = true;
    emit(&mut a, Output::Ask(r));
    assert_eq!(a.current().pending.len(), 1);
    assert!(
        Window::new()
            .texts(&a)
            .iter()
            .any(|s| s.contains("Komut kuralları doğrulanamadı"))
    );
}

#[test]
fn powershell_requires_a_standard_command_and_only_grants_once() {
    let (mut a, asked) = app(Connection::Claude);
    confirm(&mut a);
    send(&mut a, &asked, "test");
    let (worker, given) = Handle::asking(2);
    a.tab().worker = Some(worker);
    let t = a.current();
    let make = |detail: &str| Request::new(t.id, t.turn, 4, "PowerShell".into(), detail.into());
    for bad in [
        "{}",
        r#"{"command":" "}"#,
        r#"{"command":123}"#,
        r#"{"command":"ls","command":"pwd"}"#,
        r#"{"command":"ls","other":"extra"}"#,
    ] {
        assert!(!t.grants_tool(&make(bad)), "{bad}");
    }
    let mut r = make(
        r#"{"command":"foreach ($i in 1,2) { Write-Output $i }","timeout":40000,"description":"Test"}"#,
    );
    r.ask.unsure = true;
    assert!(!t.grants_tool(&r));
    r.ask.unsure = false;
    r.ask.lasting = true;
    assert!(!t.grants_tool(&r));
    r.ask.lasting = false;
    r.ask.session = Some("This chat".into());
    let turn = t.turn;
    emit(&mut a, Output::Ask(r));
    assert_eq!(given.try_recv(), Ok((turn, 4, Answer::Allow)));
    assert!(a.current().pending.is_empty());
}

#[test]
fn ssh_full_from_the_first_message_answers_a_token_once() {
    let (mut a, _) = App::new();
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    a.ssh_offers(&["codex"]);
    a.tab().chat.connection = Connection::Codex;
    let asked = a.far_hears();
    confirm(&mut a);
    a.tab().draft = text_editor::Content::with_text("test");
    let _ = crate::testing::answers(a.update(Msg::Send));
    a.tab().ssh.as_mut().unwrap().key = 7;
    for _ in 0..2 {
        let _ = crate::testing::answers(a.far_asks());
    }
    let calls = asked.lock().unwrap();
    assert!(
        calls
            .iter()
            .any(|v| v["op"] == "send" && v["mode"] == "full")
    );
    let answers: Vec<_> = calls.iter().filter(|v| v["op"] == "answer").collect();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["allow"], true);
    assert_ne!(answers[0]["session"], true);
    assert!(a.current().pending.is_empty());
}

#[test]
fn full_is_scoped_to_the_authorized_turn_and_respects_exceptions() {
    let (mut a, asked) = app(Connection::Codex);
    confirm(&mut a);
    send(&mut a, &asked, "test");
    let t = a.tab();
    let mut r = Request::new(t.id, t.turn, 1, "Komut".into(), "ls".into());
    assert!(t.grants_tool(&r));
    r.ask.unsure = true;
    assert!(!t.grants_tool(&r));
    r.ask.unsure = false;
    r.ask.lasting = true;
    assert!(!t.grants_tool(&r));
    r.ask.lasting = false;
    t.chat.plan = true;
    assert!(!t.grants_tool(&r));
    t.chat.plan = false;
    t.mode_told(Some(Mode::Ask));
    assert!(!t.grants_tool(&r));
    t.mode_told(Some(Mode::Full));
    t.turn += 1;
    r.turn += 1;
    assert!(!t.grants_tool(&r));
}
