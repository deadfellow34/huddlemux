use super::*;

/// How a thread begins for a user who has configured Codex.
pub(super) const THREAD: &str = r#"{"model":"gpt-x","reasoningEffort":"high","approvalPolicy":"on-request","approvalsReviewer":"auto_review","sandbox":{"type":"workspaceWrite","writableRoots":["/data"],"networkAccess":true}}"#;
const DONE: &str = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;

/// The same scene for each message.
fn play(thread: &str, answers: &str, scene: &str) -> String {
    let scenes = [format!("[{scene}]"), format!("[{scene}]")].join(",");
    let scenes = [scenes.clone(), scenes].join(",");
    format!(r#"{{"thread":{thread},"answers":{answers},"scenes":[{scenes}]}}"#)
}
/// What every message said about how far the turn may reach.
fn settings(stage: &Stage) -> Vec<[String; 3]> {
    let turns = stage.wire(r#""turn/start""#);
    let keys = ["approvalPolicy", "approvalsReviewer", "sandboxPolicy"];
    let read = |line: &String| keys.map(|key| part(line, &["params", key]));
    turns.iter().map(read).collect()
}

const STEER: &str = r#"{"initialize":[{"capabilities":{"methods":["turn/steer"]}}],"turn/steer":[{"turnId":"t1"}]}"#;

#[test]
fn codex_accepts_two_directions_while_one_command_runs() {
    let name = "codex::codex_accepts_two_directions_while_one_command_runs";
    // The command stays silent until both requests reach the same turn.
    let scene = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},
        {"method":"item/started","params":{"threadId":"demo","turnId":"$turn","item":{"type":"commandExecution","id":"build","command":"make","status":"inProgress"}}},
        {"wait":"turn/steer"},{"wait":"turn/steer"},
        {"method":"item/completed","params":{"threadId":"demo","turnId":"$turn","item":{"type":"commandExecution","id":"build","command":"make","status":"completed","exitCode":0}}},
        {"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"$turn","itemId":"a","delta":"Bitti"}},
        {"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, STEER, scene)) else {
        return;
    };
    stage.window.directions = vec![("build", "Önce test et"), ("|", "Sonra özetle")];
    stage.send("dene").unwrap();
    assert_eq!(stage.window.told, ["Ready", "Accepted", "Accepted"]);
    assert_eq!(stage.window.accepted_during, ["build", "build"]);
    assert_eq!(stage.window.text, "||Bitti");
    assert_eq!(stage.wire(r#""turn/start""#).len(), 1);
    assert!(stage.wire("turn/interrupt").is_empty());
    let requests = stage.wire(r#""turn/steer""#);
    assert_eq!(requests.len(), 2);
    assert_ne!(part(&requests[0], &["id"]), part(&requests[1], &["id"]));
    for (line, text) in requests.iter().zip(["Önce test et", "Sonra özetle"]) {
        let request = json::parse(line.as_bytes()).unwrap();
        let params = &request["params"];
        assert_eq!(params["threadId"].text(), "demo");
        assert_eq!(params["expectedTurnId"].text(), "t1");
        let input = params["input"].items();
        assert_eq!(input.len(), 1);
        assert_eq!(input[0]["text"].text(), text);
    }
}

#[test]
fn codex_gets_the_pictures_and_words_in_one_direction() {
    let name = "codex::codex_gets_the_pictures_and_words_in_one_direction";
    let scene = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},
        {"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"$turn","itemId":"a","delta":"Önce"}},
        {"wait":"turn/steer"},
        {"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"$turn","itemId":"a","delta":"Sonra"}},
        {"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, STEER, scene)) else {
        return;
    };
    let paths = ["ilk resim.png", "öbür.png"].map(|name| stage.home.join(name));
    for path in &paths {
        fs::write(path, b"\x89PNG\r\n\x1a\n-").unwrap();
        stage.window.pictures.push(Picture::open(path).unwrap());
    }
    stage.window.directions = vec![("Önce", "Karşılaştır")];
    stage.send("dene").unwrap();
    assert_eq!(stage.window.told, ["Ready", "Accepted"]);
    assert_eq!(stage.window.text, "Önce|Sonra");
    assert_eq!(stage.wire(r#""turn/start""#).len(), 1);
    assert!(stage.wire("turn/interrupt").is_empty());
    let requests = stage.wire(r#""turn/steer""#);
    assert_eq!(requests.len(), 1);
    let request = json::parse(requests[0].as_bytes()).unwrap();
    let params = &request["params"];
    assert_eq!(params["expectedTurnId"].text(), "t1");
    let input = params["input"].items();
    assert_eq!(input.len(), 3);
    for (block, path) in input.iter().zip(&paths) {
        assert_eq!(block["type"].text(), "localImage");
        assert_eq!(block["path"].text(), path.to_str().unwrap());
    }
    assert_eq!(input[2]["type"].text(), "text");
    assert_eq!(input[2]["text"].text(), "Karşılaştır");
}

#[test]
fn a_changed_picture_withholds_the_whole_direction_and_the_turn_goes_on() {
    let name = "codex::a_changed_picture_withholds_the_whole_direction_and_the_turn_goes_on";
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, STEER, DONE)) else {
        return;
    };
    let path = stage.home.join("ekran.png");
    fs::write(&path, b"\x89PNG\r\n\x1a\n-").unwrap();
    stage.window.pictures.push(Picture::open(&path).unwrap());
    fs::write(&path, b"not a picture").unwrap();
    stage.window.directions = vec![("", "Ekrana bak")];
    stage.send("dene").unwrap();
    assert_eq!(stage.window.told, ["Ready", "Unconfirmed"]);
    assert!(stage.wire("turn/steer").is_empty());
    assert!(stage.wire("turn/interrupt").is_empty());
}

#[test]
fn a_refused_picture_is_never_retried_as_text() {
    let name = "codex::a_refused_picture_is_never_retried_as_text";
    let answers = r#"{"initialize":[{"capabilities":{"methods":["turn/steer"]}}],"turn/steer":[{"error":{"code":-32602,"message":"unsupported image"}}]}"#;
    let scene = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},
        {"wait":"turn/steer refused"},
        {"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"$turn","itemId":"a","delta":"Bitti"}},
        {"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, answers, scene)) else {
        return;
    };
    let path = stage.home.join("ekran.png");
    fs::write(&path, b"\x89PNG\r\n\x1a\n-").unwrap();
    stage.window.pictures.push(Picture::open(&path).unwrap());
    stage.window.directions = vec![("", "Ekrana bak")];
    stage.send("dene").unwrap();
    assert_eq!(stage.window.told, ["Ready", "Unconfirmed"]);
    assert_eq!(stage.window.text, "Bitti");
    assert_eq!(stage.wire("turn/steer").len(), 1);
    assert_eq!(stage.wire("localImage").len(), 1);
    assert_eq!(stage.wire("turn/start").len(), 1);
}

#[test]
fn a_new_chat_has_its_name_while_the_first_turn_runs() {
    let name = "codex::a_new_chat_has_its_name_while_the_first_turn_runs";
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, "{}", DONE)) else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.window.named, ["demo"]);
    assert_eq!(stage.chat.id.as_deref(), Some("demo"));
    stage.send("devam").unwrap();
    assert!(stage.window.named.is_empty(), "nothing new");
}

#[test]
fn a_mode_is_said_with_every_message_and_taken_back() {
    let name = "codex::a_mode_is_said_with_every_message_and_taken_back";
    let play = play(THREAD, "{}", DONE);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    let none = ["null"; 3].map(str::to_owned);
    let ask = [r#""untrusted""#, r#""user""#, r#"{"type":"readOnly"}"#];
    let own = [
        r#""on-request""#,
        r#""auto_review""#,
        r#"{"type":"workspaceWrite","writableRoots":["/data"],"networkAccess":true}"#,
    ];
    stage.run(Mode::Provider, false);
    assert_eq!(
        (settings(&stage), stage.trace()),
        (vec![none.clone()], "".into())
    );
    stage.run(Mode::Ask, false);
    // Whoever opens the session after a crash finds this.
    assert_eq!(stage.trace(), "workspace-write");
    stage.run(Mode::Ask, false);
    stage.run(Mode::Provider, false);
    assert_eq!(
        settings(&stage),
        [
            none,
            ask.map(str::to_owned),
            ask.map(str::to_owned),
            own.map(str::to_owned)
        ]
    );
    assert_eq!((stage.starts(), stage.trace()), (1, "".into()));
}

#[test]
fn a_thread_that_only_reads_gets_the_folders_of_the_configuration() {
    let name = "codex::a_thread_that_only_reads_gets_the_folders_of_the_configuration";
    let reads = THREAD.replace("workspaceWrite", "readOnly");
    let config = r#"{"config/read":[{"config":{"sandbox_workspace_write":{"writable_roots":["/srv/veri"],"network_access":true}}}]}"#;
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(&reads, config, DONE)) else {
        return;
    };
    stage.run(Mode::Edits, false);
    stage.run(Mode::Auto, false);
    let write = r#"{"type":"workspaceWrite","writableRoots":["/srv/veri"],"networkAccess":true,"excludeSlashTmp":false,"excludeTmpdirEnvVar":false}"#;
    let ask = r#""on-request""#;
    assert_eq!(
        settings(&stage),
        [[ask, r#""user""#, write], [ask, r#""auto_review""#, write]]
    );
    assert_eq!(stage.wire("config/read").len(), 1);
}

#[test]
fn a_plan_reaches_the_window_and_the_next_message_leaves_plan_mode() {
    let name = "codex::a_plan_reaches_the_window_and_the_next_message_leaves_plan_mode";
    let plan = r##"{"method":"item/plan/delta","params":{"threadId":"demo","turnId":"$turn","itemId":"p","delta":"# Tas"}},
        {"method":"item/completed","params":{"threadId":"demo","turnId":"$turn","item":{"type":"plan","id":"p","text":"# Plan\n\n1. Oku"}}},"##;
    let modes = r#"{"collaborationMode/list":[{"data":[{"name":"Plan","mode":"plan"},{"name":"Default","mode":"default"}]}]}"#;
    let play = play(THREAD, modes, &(plan.to_owned() + DONE));
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    let window = stage.run(Mode::Full, true);
    assert_eq!(window.told, ["plan # Plan\n\n1. Oku"]);
    assert_eq!(window.text, "");
    stage.run(Mode::Full, true);
    stage.run(Mode::Full, false);
    stage.run(Mode::Full, false);
    let turns = stage.wire(r#""turn/start""#);
    let mode = |line: &String| part(line, &["params", "collaborationMode"]);
    let together = |mode: &str| {
        format!(
            r#"{{"mode":"{mode}","settings":{{"model":"gpt-x","reasoning_effort":"high","developer_instructions":null}}}}"#
        )
    };
    let modes: Vec<_> = turns.iter().map(mode).collect();
    let plan = together("plan");
    assert_eq!(
        modes,
        [plan.clone(), plan, together("default"), "null".into()]
    );
    // A plan only reads, also in a chat that may do everything.
    let sandboxes: Vec<_> = settings(&stage)
        .into_iter()
        .map(|[.., sandbox]| sandbox)
        .collect();
    let (reads, all) = (r#"{"type":"readOnly"}"#, r#"{"type":"dangerFullAccess"}"#);
    assert_eq!(sandboxes, [reads, reads, all, all]);
    assert_eq!(stage.wire("collaborationMode/list").len(), 1);
    let hello = &stage.wire(r#""initialize""#)[0];
    assert_eq!(
        part(hello, &["params", "capabilities"]),
        r#"{"experimentalApi":true}"#
    );
}

#[test]
fn only_a_question_that_codex_marks_as_one_is_told_as_one() {
    let name = "codex::only_a_question_that_codex_marks_as_one_is_told_as_one";
    let scene = r##"{"method":"item/completed","params":{"threadId":"demo","turnId":"$turn","item":{"type":"agentMessage","id":"a","phase":"commentary","text":"**Ne değişti?**\n- Adlar\n- Bellek"}}},
        {"method":"item/completed","params":{"threadId":"demo","turnId":"$turn","item":{"type":"agentMessage","id":"b","phase":"final_answer","delivery":"async","text":"Hangisi?\n- A\n- B","questions":[{"title":"Hangisi?","options":["A","B"]}]}}},
        {"method":"item/completed","params":{"threadId":"yardımcı","turnId":"t9","item":{"type":"agentMessage","id":"c","text":"Bu?","questions":[{"title":"Bu?","options":[]}]}}},"##;
    let play = play(THREAD, "{}", &(scene.to_owned() + DONE));
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    let window = stage.run(Mode::Provider, false);
    assert_eq!(window.told, ["asks Hangisi? A B"]);
    assert_eq!(window.text, "Hangisi?\n- A\n- B\n");
}

#[test]
fn a_codex_without_plan_mode_starts_no_turn() {
    let name = "codex::a_codex_without_plan_mode_starts_no_turn";
    let old =
        r#"{"collaborationMode/list":[{"error":{"code":-32601,"message":"unknown method"}}]}"#;
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, old, DONE)) else {
        return;
    };
    stage.chat.plan = true;
    for _ in 0..2 {
        let why = stage.send("planla").unwrap_err();
        assert!(why.contains("plan modunu desteklemiyor"), "{why}");
        assert_eq!(stage.window.told, [why]);
    }
    assert!(stage.wire("turn/start").is_empty());
    // Nothing is wrong with the connection.
    stage.run(Mode::Provider, false);
    assert_eq!((stage.starts(), stage.trace()), (1, "".into()));
    assert_eq!(settings(&stage)[0], ["null"; 3]);
}

#[test]
fn nothing_of_a_mode_is_left_for_whoever_opens_the_chat_next() {
    let name = "codex::nothing_of_a_mode_is_left_for_whoever_opens_the_chat_next";
    // The user has given Codex full access, but this thread began with less.
    let config = r#"{"config/read":[{"config":{"sandbox_mode":"danger-full-access"}}]}"#;
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, config, DONE)) else {
        return;
    };
    stage.run(Mode::Full, false);
    // The window is closed, or crashes: the file says the same then.
    stage.engine = Engine::default();
    assert_eq!(stage.trace(), "workspace-write");
    stage.run(Mode::Provider, false);
    let resumed = &stage.wire(r#""thread/resume""#)[0];
    let back =
        ["approvalPolicy", "approvalsReviewer", "sandbox"].map(|k| part(resumed, &["params", k]));
    assert_eq!(
        back,
        [r#""on-request""#, r#""user""#, r#""workspace-write""#]
    );
    assert_eq!(settings(&stage)[1], ["null"; 3]);
    assert_eq!(stage.trace(), "");
    // Nothing is left now, so the next one asks for nothing.
    stage.engine = Engine::default();
    stage.run(Mode::Provider, false);
    let resumed = &stage.wire(r#""thread/resume""#)[1];
    assert_eq!(part(resumed, &["params", "sandbox"]), "null");
    assert_eq!((stage.starts(), stage.wire("config/read").len()), (3, 1));
}

#[test]
fn a_window_remembers_a_mode_that_its_file_has_lost() {
    let name = "codex::a_window_remembers_a_mode_that_its_file_has_lost";
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, "{}", DONE)) else {
        return;
    };
    stage.chat.model = Some("gpt-x".into());
    stage.run(Mode::Full, false);
    for file in fs::read_dir(stage.home.join(".huddlemux/locks")).unwrap() {
        fs::write(file.unwrap().path(), "").unwrap()
    }
    // Only a new connection forgets a model.
    stage.chat.model = None;
    stage.run(Mode::Provider, false);
    assert_eq!(stage.starts(), 2);
    let resumed = &stage.wire(r#""thread/resume""#)[0];
    let back = ["approvalsReviewer", "sandbox"].map(|k| part(resumed, &["params", k]));
    assert_eq!(back, [r#""user""#, r#""read-only""#]);
    let own = r#"{"type":"workspaceWrite","writableRoots":["/data"],"networkAccess":true}"#;
    assert_eq!(settings(&stage)[1][2], own);
    assert_eq!(stage.trace(), "");
}

#[test]
fn a_background_chat_only_reads() {
    let name = "codex::a_background_chat_only_reads";
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, "{}", DONE)) else {
        return;
    };
    stage.chat.background = true;
    stage.run(Mode::Full, true);
    let start = &stage.wire(r#""thread/start""#)[0];
    let kept = ["approvalPolicy", "sandbox"].map(|k| part(start, &["params", k]));
    assert_eq!(kept, [r#""never""#, r#""read-only""#]);
    assert_eq!(settings(&stage), [["null"; 3]]);
    assert!(stage.wire("collaborationMode").is_empty() && stage.wire("experimental").is_empty());
}

#[test]
fn a_mode_that_codex_turns_down_is_told_and_never_a_freer_one() {
    let name = "codex::a_mode_that_codex_turns_down_is_told_and_never_a_freer_one";
    let refuses = r#"{"turn/start":[{"error":{"code":-32600,"message":"approvals_reviewer is not allowed"}},{}]}"#;
    let report = r#"{"method":"thread/settings/updated","params":{"threadId":"demo","threadSettings":{"approvalPolicy":"on-request","approvalsReviewer":"user","sandboxPolicy":{"type":"workspaceWrite","writableRoots":["/data"],"networkAccess":true}}}},"#;
    let play = play(THREAD, refuses, &(report.to_owned() + DONE));
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.chat.mode = Mode::Auto;
    stage.send("dene").unwrap_err();
    let told = &stage.window.told;
    assert!(
        told[0].starts_with("failure") && told[1].contains("“Otomatik” modunu"),
        "{told:?}"
    );
    // The second time it is taken, but the user is asked all the same.
    let told = &stage.run(Mode::Auto, false).told;
    assert_eq!(told[0], "mode edits");
    assert!(
        told[1].contains("“Düzenlemeler serbest” modunda"),
        "{told:?}"
    );
    assert!(stage.run(Mode::Auto, false).told.is_empty());
    assert_eq!(stage.run(Mode::Edits, false).told, ["mode edits"]);
}

/// The program that this process has started runs. One that has ended stays in the list as
/// a zombie until somebody asks for it.
fn runs() -> bool {
    let list = Command::new("ps")
        .args(["-axo", "ppid=,stat=,command="])
        .output()
        .unwrap();
    let me = std::process::id().to_string();
    let list = String::from_utf8_lossy(&list.stdout).into_owned();
    list.lines().any(|line| {
        let mut parts = line.split_whitespace();
        parts.next() == Some(&me)
            && parts.next().is_some_and(|state| !state.starts_with('Z'))
            && line.contains("app-server")
    })
}

#[test]
fn a_message_after_codex_has_ended_by_itself_opens_the_chat_again() {
    let name = "codex::a_message_after_codex_has_ended_by_itself_opens_the_chat_again";
    let play = format!(r#"{{"answers":{{}},"scenes":[[{DONE},{{"exit":1}}],[{DONE}]]}}"#);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.send("dene").unwrap();
    let start = Instant::now();
    while runs() {
        assert!(start.elapsed() < LIMIT);
        std::thread::sleep(Duration::from_millis(20));
    }
    stage.send("devam").unwrap();
    assert_eq!((stage.starts(), stage.wire("turn/start").len()), (2, 2));
    assert_eq!(stage.wire("thread/resume").len(), 1);
}

#[test]
fn the_window_names_the_model_that_openai_has_put_in_the_place_of_the_chosen_one() {
    let name =
        "codex::the_window_names_the_model_that_openai_has_put_in_the_place_of_the_chosen_one";
    let scene = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},
        {"method":"model/rerouted","params":{"threadId":"demo","turnId":"$turn","fromModel":"gpt-x","toModel":"gpt-y","reason":"highRiskCyberActivity"}},
        {"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(THREAD, "{}", scene)) else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.window.hud.as_ref().unwrap().model, "gpt-y");
    assert_eq!(
        stage.window.told,
        ["OpenAI bu yanıtı başka bir modelle yazıyor: gpt-y"]
    );
}
