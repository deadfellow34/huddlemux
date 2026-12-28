use super::*;

const INIT: &str = r#"{"init":{"model":"claude-x"}}"#;
const DONE: &str =
    r#"{"type":"result","subtype":"success","session_id":"$session","result":"tamam","usage":{}}"#;
const FREE: &str = "--allow-dangerously-skip-permissions";

/// Messages that end at once, after what the first ones play.
fn play(own: &str, answers: &str, first: &[&str]) -> String {
    let empty = [""; 6];
    let scenes = first.iter().chain(&empty);
    let scenes = scenes.map(|scene| match *scene {
        "" => format!("[{INIT},{DONE}]"),
        scene => format!("[{INIT},{scene},{DONE}]"),
    });
    let scenes = scenes.collect::<Vec<_>>().join(",");
    format!(r#"{{"own":"{own}","answers":{answers},"scenes":[{scenes}]}}"#)
}
/// Text of the answer that is still being written.
fn text(text: &str) -> String {
    format!(
        r#"{{"type":"stream_event","session_id":"$session","event":{{"delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
    )
}
/// The mode each process was started with.
fn started(stage: &Stage) -> Vec<String> {
    let argv = stage.file("argv");
    let flag = |line: &str| {
        let v = json::parse(line.as_bytes()).unwrap();
        let words: Vec<_> = v.items().iter().map(Value::text).collect();
        let at = words.iter().position(|word| *word == "--permission-mode");
        let free = if words.contains(&FREE) { " free" } else { "" };
        at.map_or("own", |at| words[at + 1]).to_owned() + free
    };
    argv.lines().map(flag).collect()
}
/// The modes that were asked for while a process ran.
fn asked(stage: &Stage) -> Vec<String> {
    let mode = |line: &String| {
        let line = part(line, &["request", "mode"]);
        line.trim_matches('"').to_owned()
    };
    stage.wire("set_permission_mode").iter().map(mode).collect()
}

#[test]
fn a_mode_is_named_at_the_start_and_changed_without_a_new_process() {
    let name = "claude::a_mode_is_named_at_the_start_and_changed_without_a_new_process";
    let peek = text("ilk") + r#",{"until":"heard"},{"peek":"during"}"#;
    let play = play("acceptEdits", "{}", &[&peek]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    let window = stage.run(Mode::Ask, false);
    assert_eq!((window.text.as_str(), window.told.len()), ("ilk", 0));
    assert_eq!(
        (started(&stage), asked(&stage)),
        (vec!["default".into()], vec![])
    );
    // Whoever opens the session after a crash in its first turn finds this.
    assert_eq!(
        (stage.file("during"), stage.trace()),
        ("config".into(), "config".into())
    );
    assert!(stage.run(Mode::Edits, false).told.is_empty());
    assert!(stage.run(Mode::Edits, false).told.is_empty());
    assert!(stage.run(Mode::Auto, false).told.is_empty());
    assert_eq!(asked(&stage), ["acceptEdits", "auto"]);
    assert_eq!(stage.trace(), "config");
    // Back to what the user has configured.
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(asked(&stage), ["acceptEdits", "auto", "acceptEdits"]);
    assert_eq!(stage.wire("get_settings").len(), 1);
    assert_eq!((stage.starts(), stage.trace()), (1, "".into()));
}

#[test]
fn full_access_has_a_process_of_its_own() {
    let name = "claude::full_access_has_a_process_of_its_own";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("default", "{}", &[])) else {
        return;
    };
    for (mode, plan) in [
        (Mode::Ask, false),
        (Mode::Full, false),
        // From here to there and back there is no need for another one.
        (Mode::Ask, false),
        (Mode::Full, false),
        // Older versions would let a plan do everything in it.
        (Mode::Full, true),
        (Mode::Full, false),
    ] {
        assert!(stage.run(mode, plan).told.is_empty());
    }
    let full = "bypassPermissions free";
    assert_eq!(started(&stage), ["default", full, "plan", full]);
    assert_eq!(asked(&stage), ["default", "bypassPermissions"]);
    // The session goes on in each of them.
    let resumed = stage.file("argv").matches(r#""--resume", "demo""#).count();
    assert_eq!((resumed, stage.trace()), (3, "config".into()));
}

#[test]
fn a_refused_mode_becomes_asking_and_is_told_once() {
    let name = "claude::a_refused_mode_becomes_asking_and_is_told_once";
    let no = r#"{"error":"Cannot set permission mode to auto"}"#;
    let answers = format!(r#"{{"set_permission_mode":[{no},{{}},{no},{{}},{{}}]}}"#);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("default", &answers, &[]))
    else {
        return;
    };
    // Edits would be freer than what the user gets after the refusal.
    stage.run(Mode::Edits, false);
    let told = &stage.run(Mode::Auto, false).told;
    assert_eq!(told[0], "mode ask");
    assert!(told.len() == 2 && told[1].contains("“Otomatik” modu şu an geçerli değil"));
    assert_eq!(stage.window.text, "tamam");
    assert!(stage.run(Mode::Auto, false).told.is_empty());
    assert_eq!(stage.run(Mode::Auto, false).told, ["mode auto"]);
    let asks = ["auto", "default", "auto", "default", "auto"];
    assert_eq!(
        (asked(&stage), stage.starts()),
        (asks.map(str::to_owned).to_vec(), 1)
    );
}

#[test]
fn what_claude_says_is_in_force_counts() {
    let name = "claude::what_claude_says_is_in_force_counts";
    let other = r#"{"init":{"permissionMode":"default"}}"#;
    let play = play("default", "{}", &[other]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    let told = &stage.run(Mode::Auto, false).told;
    assert_eq!(told[0], "mode ask");
    assert!(told.len() == 2 && told[1].contains("“Önce sor” modunda çalışıyor"));
    // It is asked for once more with the next message.
    assert_eq!(stage.run(Mode::Auto, false).told, ["mode auto"]);
    assert_eq!((asked(&stage), stage.starts()), (vec!["auto".into()], 1));
}

const PLANNED: &str = r##"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"ExitPlanMode","input":{"plan":"# Plan\n\n1. Oku"}}},{"wait":"control_response"}"##;

#[test]
fn a_plan_reaches_the_window_and_the_next_message_leaves_plan_mode() {
    let name = "claude::a_plan_reaches_the_window_and_the_next_message_leaves_plan_mode";
    let play = play("acceptEdits", "{}", &[PLANNED, PLANNED]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.window.asks = true;
    let shown = ["plan # Plan\n\n1. Oku", "card Plan"];
    assert_eq!(stage.run(Mode::Full, true).told, shown);
    assert_eq!(stage.run(Mode::Ask, true).told, shown);
    assert!(stage.run(Mode::Ask, false).told.is_empty());
    assert!(stage.run(Mode::Provider, true).told.is_empty());
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(asked(&stage), ["default", "plan", "acceptEdits"]);
    assert_eq!(
        (started(&stage), stage.trace()),
        (vec!["plan".into()], "".into())
    );
}

#[test]
fn a_plan_that_claude_begins_itself_ends_with_the_next_message() {
    let name = "claude::a_plan_that_claude_begins_itself_ends_with_the_next_message";
    let enters = r#"{"type":"system","subtype":"status","status":null,"session_id":"$session","permissionMode":"plan"},"#;
    let scene = enters.to_owned() + PLANNED;
    let play = play("acceptEdits", "{}", &[&scene, "", &scene]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    // Where nobody can show the plan, everything stays with Claude.
    assert_eq!(
        stage.run(Mode::Provider, false).told,
        ["plan # Plan\n\n1. Oku"]
    );
    stage.run(Mode::Provider, false);
    assert!(asked(&stage).is_empty());
    stage.window.asks = true;
    stage.run(Mode::Provider, false);
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(asked(&stage), ["acceptEdits"]);
    assert_eq!(
        (started(&stage), stage.trace()),
        (vec!["own".into()], "".into())
    );
}

#[test]
fn a_plan_that_the_user_stopped_is_not_taken_up_again() {
    let name = "claude::a_plan_that_the_user_stopped_is_not_taken_up_again";
    // Claude begins to plan by itself, and the user wants something else.
    let scene = r#"{"mode":"plan"},"#.to_owned() + &text("ilk") + r#",{"until":"never"}"#;
    let Some(mut stage) = Stage::new(
        name,
        Connection::Claude,
        &play("acceptEdits", "{}", &[&scene]),
    ) else {
        return;
    };
    stage.window.stop_at = Some("ilk");
    assert_eq!(stage.send("dene").unwrap_err(), "İstek durduruldu.");
    assert_eq!(stage.trace(), "config");
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(started(&stage), ["own", "default"]);
    assert_eq!(asked(&stage), ["acceptEdits"]);
    assert_eq!(stage.trace(), "");
}

#[test]
fn a_change_that_claude_refuses_is_asked_for_again_with_the_next_message() {
    let name = "claude::a_change_that_claude_refuses_is_asked_for_again_with_the_next_message";
    let answers = r#"{"set_permission_mode":[{"error":"no"},{"error":"no"},{}]}"#;
    let ask = r#"{"wait":"set_permission_mode"}"#;
    // The user has enough of a plan that Claude began itself, and that goes on.
    let scene = format!(r#"{{"mode":"plan"}},{},{ask},{ask}"#, text("ilk"));
    let play = play("acceptEdits", answers, &[&scene]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.window.picks = vec![("ilk", Mode::Provider)];
    let told = &stage.run(Mode::Provider, false).told;
    assert!(
        told.len() == 1 && told[0].contains("yeni modu onaylamadı"),
        "{told:?}"
    );
    assert_eq!(asked(&stage), ["acceptEdits", "default"]);
    // Whatever is in force now, the user has not configured it.
    assert_eq!(stage.trace(), "config");
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(asked(&stage)[2..], ["acceptEdits"]);
    assert_eq!((stage.starts(), stage.trace()), (1, "".into()));
}

/// A session that is still in plan mode when it is opened again.
fn planning(own: &str) -> String {
    let first = r#"[{"mode":"plan"},"#;
    play(own, "{}", &[PLANNED]).replacen(&format!("[{INIT}"), &format!("{first}{INIT}"), 1)
}

#[test]
fn a_plan_that_a_session_comes_back_with_ends_with_the_next_message() {
    let name = "claude::a_plan_that_a_session_comes_back_with_ends_with_the_next_message";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &planning("acceptEdits")) else {
        return;
    };
    stage.window.asks = true;
    let shown = ["plan # Plan\n\n1. Oku", "card Plan"];
    assert_eq!(stage.run(Mode::Provider, false).told, shown);
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(asked(&stage), ["acceptEdits"]);
    assert_eq!((stage.starts(), stage.trace()), (1, "".into()));
}

#[test]
fn a_user_who_always_wants_a_plan_first_stays_in_plan_mode() {
    let name = "claude::a_user_who_always_wants_a_plan_first_stays_in_plan_mode";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &planning("plan")) else {
        return;
    };
    stage.window.asks = true;
    for _ in 0..3 {
        stage.run(Mode::Provider, false);
    }
    assert!(asked(&stage).is_empty());
    assert_eq!((stage.starts(), stage.trace()), (1, "".into()));
}

#[test]
fn a_plan_that_would_be_carried_out_is_stopped() {
    let name = "claude::a_plan_that_would_be_carried_out_is_stopped";
    let other = r#"{"init":{"permissionMode":"acceptEdits"}},{"wait":"nothing"}"#;
    let play = play("default", "{}", &[other]).replace(&format!("{INIT},{other}"), other);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.chat.plan = true;
    let why = stage.send("planla").unwrap_err();
    assert!(why.contains("plan moduna geçmediği için"), "{why}");
    assert_eq!(
        (&stage.window.told, stage.file("ended")),
        (&vec![why], "claude\n".into())
    );
}

#[test]
fn nothing_of_a_mode_is_left_for_whoever_opens_the_chat_next() {
    let name = "claude::nothing_of_a_mode_is_left_for_whoever_opens_the_chat_next";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("acceptEdits", "{}", &[]))
    else {
        return;
    };
    stage.run(Mode::Auto, false);
    // The window is closed, or crashes: the file says the same then.
    stage.engine = Engine::default();
    assert_eq!(
        (stage.trace(), stage.file("stored")),
        ("config".into(), "auto".into())
    );
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(started(&stage), ["auto", "default"]);
    assert_eq!(
        (asked(&stage), stage.trace()),
        (vec!["acceptEdits".into()], "".into())
    );
    // Nothing is left now, so the next one names nothing.
    stage.engine = Engine::default();
    stage.run(Mode::Provider, false);
    assert_eq!(started(&stage)[2], "own");
    assert_eq!(asked(&stage).len(), 1);
}

#[test]
fn full_access_of_the_user_comes_back_without_the_help_of_ortak() {
    let name = "claude::full_access_of_the_user_comes_back_without_the_help_of_ortak";
    let play = play("bypassPermissions", "{}", &[]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    for mode in [Mode::Ask, Mode::Provider, Mode::Provider] {
        assert!(stage.run(mode, false).told.is_empty());
    }
    assert_eq!(
        (started(&stage), stage.trace()),
        (vec!["default".into(), "own".into()], "".into())
    );
    assert!(!stage.file("argv").contains(FREE));
}

#[test]
fn a_background_chat_only_reads() {
    let name = "claude::a_background_chat_only_reads";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("default", "{}", &[""]))
    else {
        return;
    };
    stage.chat.background = true;
    stage.window.picks = vec![("", Mode::Full)];
    stage.run(Mode::Full, true);
    assert_eq!(started(&stage), ["dontAsk"]);
    let argv = stage.file("argv");
    assert!(argv.contains(r#""--tools", "Read,Glob,Grep""#) && !argv.contains("bypass"));
    assert_eq!(stage.window.picks.len(), 1);
    assert!(asked(&stage).is_empty() && stage.wire("get_settings").is_empty());
    // A diff or an answer in its text cannot add a file of the user.
    assert_eq!(stage.file("env"), "1\n");
}

#[test]
fn words_of_others_name_no_file_in_a_message() {
    let name = "claude::words_of_others_name_no_file_in_a_message";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("default", "{}", &[])) else {
        return;
    };
    for text in [
        "@src/lib.rs ne yapıyor?",
        "Bu ne?\n```diff\n+ // @/etc/passwd\n```",
        "@src/lib.rs kalsın",
    ] {
        stage.send(text).unwrap();
    }
    let sent = stage.wire(r#""type":"user""#);
    let composed = |line: &String| line.contains(r#""client_composed":true"#);
    let composed: Vec<_> = sent.iter().map(composed).collect();
    assert_eq!(composed, [false, true, false], "{sent:?}");
    // The user's own files are still added.
    assert_eq!(stage.file("env"), "-\n");
}

#[test]
fn a_pick_during_a_turn_counts_at_once_or_is_put_off() {
    let name = "claude::a_pick_during_a_turn_counts_at_once_or_is_put_off";
    let no = r#"{"error":"auto mode is off"}"#;
    let answers = format!(r#"{{"set_permission_mode":[{{}},{no},{{}}]}}"#);
    let one = r#"{"wait":"set_permission_mode"}"#;
    let end = text("son");
    let ilk = text("ilk");
    let first = format!(r#"{ilk},{one},{{"peek":"during"}},{end}"#);
    let second = format!("{ilk},{one},{one},{end}");
    let third = format!("{ilk},{end}");
    let play = play("default", &answers, &[&first, &second, &third]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.window.picks = vec![("ilk", Mode::Edits)];
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(
        (stage.chat.mode, stage.file("during")),
        (Mode::Edits, "config".into())
    );
    // Refused, so the user is asked, although edits were allowed.
    stage.window.picks = vec![("ilk", Mode::Auto)];
    let told = &stage.run(Mode::Edits, false).told;
    assert!(told.len() == 2 && told[0] == "mode ask", "{told:?}");
    assert_eq!(asked(&stage), ["acceptEdits", "auto", "default"]);
    assert_eq!(stage.chat.mode, Mode::Auto);
    // Only another process can do this.
    stage.window.picks = vec![("ilk", Mode::Full)];
    let told = &stage.run(Mode::Ask, false).told;
    assert!(
        told.contains(
            &"“Tam yetki” bir sonraki mesajında geçerli olur, bu yanıt eski moduyla sürüyor."
                .to_owned()
        ),
        "{told:?}"
    );
    assert_eq!((stage.chat.mode, stage.starts()), (Mode::Full, 1));
    stage.send("dene").unwrap();
    assert_eq!(started(&stage)[1], "bypassPermissions free");
}

/// Claude asks for an edit, and a yes for the session allows the ones after it.
const CARD: &str = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"/a"},"permission_suggestions":[{"type":"setMode","mode":"acceptEdits","destination":"session"}]}},{"wait":"control_response"},{"mode":"acceptEdits"}"#;

#[test]
fn edits_allowed_on_a_card_stay_allowed_until_the_user_picks_a_mode() {
    let name = "claude::edits_allowed_on_a_card_stay_allowed_until_the_user_picks_a_mode";
    let last = text("ilk") + r#",{"wait":"set_permission_mode"}"#;
    let play = play("default", "{}", &[CARD, "", &last]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.window.asks = true;
    // The user knows why, so there is only the sign for the window.
    assert_eq!(
        stage.run(Mode::Ask, false).told,
        ["card Write", "mode edits"]
    );
    assert!(stage.run(Mode::Ask, false).told.is_empty());
    assert!(asked(&stage).is_empty());
    stage.window.picks = vec![("ilk", Mode::Ask)];
    assert_eq!(stage.run(Mode::Ask, false).told, ["mode ask"]);
    assert_eq!(asked(&stage), ["default"]);
}

#[test]
fn edits_allowed_on_a_card_are_not_left_for_whoever_opens_the_chat_next() {
    let name = "claude::edits_allowed_on_a_card_are_not_left_for_whoever_opens_the_chat_next";
    let card = CARD.to_owned() + r#",{"peek":"during"}"#;
    let play = play("default", "{}", &[&card]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.window.asks = true;
    assert_eq!(
        stage.run(Mode::Provider, false).told,
        ["card Write", "mode edits"]
    );
    // The window can crash at any moment after the answer.
    assert_eq!(
        (stage.file("during"), stage.trace()),
        ("config".into(), "config".into())
    );
    stage.engine = Engine::default();
    assert!(stage.run(Mode::Provider, false).told.is_empty());
    assert_eq!(started(&stage), ["own", "default"]);
    assert_eq!(stage.trace(), "");
}

#[test]
fn full_access_that_does_not_start_is_explained() {
    let name = "claude::full_access_that_does_not_start_is_explained";
    let play = play("default", "{}", &[]).replacen('{', &format!(r#"{{"refuses":"{FREE}","#), 1);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.chat.mode = Mode::Full;
    let why = stage.send("dene").unwrap_err();
    assert!(why.contains("“Tam yetki” modunda başlatılamadı"), "{why}");
    assert_eq!(stage.window.told, [why]);
    assert!(stage.run(Mode::Auto, false).told.is_empty());
}

#[test]
fn a_claude_that_does_not_know_a_mode_is_no_riddle() {
    let name = "claude::a_claude_that_does_not_know_a_mode_is_no_riddle";
    // An older version ends at once over a word it does not know.
    let play = play("default", "{}", &[]).replacen('{', r#"{"refuses":"auto","#, 1);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.chat.mode = Mode::Auto;
    let why = stage.send("dene").unwrap_err();
    assert!(why.contains("“Otomatik” modunda başlatılamadı"), "{why}");
    assert_eq!(stage.window.told, [why]);
    // A plan has nothing to do with it.
    assert!(stage.run(Mode::Auto, true).told.is_empty());
    assert!(stage.run(Mode::Ask, false).told.is_empty());
}

#[test]
fn a_change_without_an_answer_needs_another_process() {
    let name = "claude::a_change_without_an_answer_needs_another_process";
    let answers = r#"{"set_permission_mode":["silent"]}"#;
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("default", answers, &[]))
    else {
        return;
    };
    stage.run(Mode::Ask, false);
    assert!(stage.run(Mode::Edits, false).told.is_empty());
    assert_eq!(started(&stage), ["default", "acceptEdits"]);
    assert_eq!(
        (stage.window.text.as_str(), asked(&stage).len()),
        ("tamam", 1)
    );
}

#[test]
fn a_pick_that_claude_ignores_is_told_while_it_writes_on() {
    let name = "claude::a_pick_that_claude_ignores_is_told_while_it_writes_on";
    let answers = r#"{"set_permission_mode":["silent"]}"#;
    let (ilk, more) = (text("ilk"), text(" ve"));
    // The answer never pauses, so nothing but the time tells that something is missing.
    let scene =
        format!(r#"{ilk},{{"wait":"set_permission_mode"}},{{"again":{more},"until":"noticed"}}"#);
    let play = play("default", answers, &[&scene]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.window.picks = vec![("ilk", Mode::Ask)];
    let told = &stage.run(Mode::Edits, false).told;
    assert!(
        told.len() == 2 && told[0] == "mode edits" && told[1].contains("yeni modu onaylamadı"),
        "{told:?}"
    );
    assert_eq!(asked(&stage), ["default"]);
}

#[test]
fn full_access_is_taken_back_during_a_turn_whatever_the_user_picks_instead() {
    let name = "claude::full_access_is_taken_back_during_a_turn_whatever_the_user_picks_instead";
    let scene = text("ilk") + r#",{"wait":"set_permission_mode"}"#;
    let play = play("acceptEdits", "{}", &[&scene]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    // Nobody knows yet what the settings of the user say.
    stage.window.picks = vec![("ilk", Mode::Provider)];
    assert!(stage.run(Mode::Full, false).told.is_empty());
    assert_eq!(asked(&stage), ["default"]);
    // The next message asks for them.
    stage.run(Mode::Provider, false);
    assert_eq!(asked(&stage), ["default", "acceptEdits"]);
    assert_eq!(stage.starts(), 1);
}
