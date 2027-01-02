//! Commands that an assistant leaves running, and what it says by itself when one ends.
use super::*;
use huddlemux_core::agents::Status;

const INIT: &str = r#"{"init":{"model":"claude-x"}}"#;
const TASK: &str = r#"{"task_id":"b1","task_type":"local_bash","description":"npm test"}"#;

fn text(text: &str) -> String {
    format!(
        r#"{{"type":"stream_event","session_id":"$session","event":{{"delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
    )
}
fn lives(tasks: &str) -> String {
    format!(
        r#"{{"type":"system","subtype":"background_tasks_changed","session_id":"$session","tasks":[{tasks}]}}"#
    )
}
fn result(more: &str) -> String {
    format!(
        r#"{{"type":"result","subtype":"success","session_id":"$session","result":"tamam","usage":{{"input_tokens":10,"output_tokens":5}},{more}}}"#
    )
}
fn asked() -> String {
    result(r#""user_message_uuids":["$message"]"#)
}
fn begun() -> String {
    let state = r#"{"type":"command_lifecycle","command_uuid":"$message","state":"started","session_id":"$session"}"#;
    format!("{state},{INIT}")
}
fn scenes(scenes: &[&[&str]]) -> String {
    let scenes = scenes.iter().map(|rows| rows.join(","));
    let scenes: Vec<_> = scenes.collect();
    format!(r#"{{"scenes":[[{}]]}}"#, scenes.join("],["))
}
impl Stage {
    /// Nothing is sent, and the window looks from time to time, until `done`.
    fn waits(&mut self, done: impl Fn(&Engine) -> bool) {
        let start = Instant::now();
        while !done(&self.engine) {
            assert!(start.elapsed() < LIMIT, "too long");
            self.engine.idle(self.window.hud.as_mut().unwrap());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// How the sub-agents stand, by name.
    fn crew(&self) -> Vec<(&str, Status)> {
        let rows = &self.window.hud.as_ref().unwrap().progress.agents.rows;
        rows.iter().map(|a| (a.id(), a.status)).collect()
    }
    fn titles(&self) -> Vec<&str> {
        let chores = self.engine.chores().iter();
        chores.map(|c| c.title.as_str()).collect()
    }
}

#[test]
fn what_claude_says_by_itself_is_a_turn_of_its_own() {
    let name = "chores::what_claude_says_by_itself_is_a_turn_of_its_own";
    let quota = r#"{"type":"rate_limit_event","session_id":"$session","rate_limit_info":{}}"#;
    let ends = r#"{"until":"go"}"#;
    let own = result(r#""origin":{"kind":"task-notification"},"user_message_uuids":[]"#);
    let first = [
        &begun(),
        &lives(TASK),
        &text("Testler sürüyor."),
        &asked(),
        ends,
        quota,
        &lives(""),
        INIT,
        &text("Testler geçti."),
        &own,
    ];
    let next = [&*begun(), &text("Yeni"), &asked()];
    let first = first.map(|row| row as &str);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    stage.engine.heeds = true;
    stage.send("dene").unwrap();
    assert_eq!(stage.window.text, "Testler sürüyor.");
    assert_eq!(
        (stage.titles(), &*stage.window.chores),
        (vec!["npm test"], &["npm test".into()][..])
    );
    assert!(stage.engine.attends() && !stage.engine.speaks());
    fs::write(stage.home.join("go"), "").unwrap();
    stage.waits(Engine::speaks);
    assert!(stage.titles().is_empty());
    stage.window.text.clear();
    let hud = &mut stage.window;
    stage.engine.listen(&mut stage.chat, hud).unwrap();
    assert_eq!(stage.window.text, "Testler geçti.");
    assert!(!stage.engine.speaks());
    // There is nothing more to hear, and the same process goes on.
    stage
        .engine
        .listen(&mut stage.chat, &mut stage.window)
        .unwrap();
    stage.send("devam").unwrap();
    assert_eq!((&*stage.window.text, stage.starts()), ("Yeni", 1));
}

/// The modes that Claude Code was told of while it ran.
fn ruled(stage: &Stage) -> Vec<String> {
    let lines = stage.wire("set_permission_mode");
    let modes = lines.iter().map(|line| part(line, &["request", "mode"]));
    modes
        .map(|mode| mode.trim_matches('"').to_owned())
        .collect()
}
/// An answer that leaves something running, what happens until its end, and what Claude says
/// of it then.
fn goes_on(name: &str, answers: &str, between: &[&str], during: &[&str]) -> Option<Stage> {
    let own = result(r#""origin":{"kind":"task-notification"},"user_message_uuids":[]"#);
    let (begun, text, asked, lives) = (begun(), text("Bitti."), asked(), lives(TASK));
    let mut first = vec![&*begun, &lives, &asked];
    first.extend(between);
    first.extend([r#"{"until":"go"}"#, INIT, &text]);
    first.extend(during);
    first.push(&own);
    let next = [&*begun, &*asked];
    let play = scenes(&[&first, &next]).replacen('{', &format!(r#"{{"answers":{answers},"#), 1);
    let mut stage = Stage::new(name, Connection::Claude, &play)?;
    stage.engine.heeds = true;
    Some(stage)
}

#[test]
fn full_access_that_was_taken_back_does_not_go_on_after_the_answer() {
    let name = "chores::full_access_that_was_taken_back_does_not_go_on_after_the_answer";
    let told = r#"{"wait":"set_permission_mode"}"#;
    let Some(mut stage) = goes_on(name, "{}", &[told, told], &[]) else {
        return;
    };
    stage.run(Mode::Full, false);
    // Nobody has asked yet what the settings of the user allow, so the narrowest counts.
    for mode in [Mode::Provider, Mode::Edits] {
        stage.engine.rule(mode);
        stage.chat.mode = mode
    }
    stage.waits(|_| {
        fs::read_to_string(home().join("wire"))
            .unwrap()
            .contains("acceptEdits")
    });
    assert_eq!(ruled(&stage), ["acceptEdits"], "only the last pick counts");
    stage.engine.rule(Mode::Provider);
    stage.waits(|_| {
        fs::read_to_string(home().join("wire"))
            .unwrap()
            .contains(r#""default""#)
    });
    assert_eq!(ruled(&stage), ["acceptEdits", "default"]);
    stage.chat.mode = Mode::Provider;
    fs::write(stage.home.join("go"), "").unwrap();
    stage.waits(Engine::speaks);
    stage.window.told.clear();
    stage
        .engine
        .listen(&mut stage.chat, &mut stage.window)
        .unwrap();
    // The window shows what counts, so there is nothing to tell.
    assert!(stage.window.told.is_empty() && stage.engine.news().is_empty());
    assert_eq!((stage.chat.mode, stage.starts()), (Mode::Provider, 1));
    // The next message asks for the settings of the user. The process is the same.
    stage.run(Mode::Provider, false);
    assert_eq!((ruled(&stage).len(), stage.starts()), (2, 1));
}

#[test]
fn a_mode_that_was_picked_unheard_counts_when_claude_begins_by_itself() {
    let name = "chores::a_mode_that_was_picked_unheard_counts_when_claude_begins_by_itself";
    let told = r#"{"wait":"set_permission_mode"}"#;
    let Some(mut stage) = goes_on(name, "{}", &[], &[told]) else {
        return;
    };
    stage.run(Mode::Full, false);
    fs::write(stage.home.join("go"), "").unwrap();
    stage.waits(Engine::speaks);
    stage.chat.mode = Mode::Ask;
    stage
        .engine
        .listen(&mut stage.chat, &mut stage.window)
        .unwrap();
    stage.run(Mode::Ask, false);
    assert_eq!(ruled(&stage), ["default"]);
    assert_eq!(stage.starts(), 1);
}

#[test]
fn a_mode_that_claude_refuses_between_two_turns_is_told_and_never_freer() {
    let name = "chores::a_mode_that_claude_refuses_between_two_turns_is_told_and_never_freer";
    let answers = r#"{"set_permission_mode":[{"error":"auto mode is off"},{}]}"#;
    let told = r#"{"wait":"set_permission_mode"}"#;
    let Some(mut stage) = goes_on(name, answers, &[told, told], &[]) else {
        return;
    };
    stage.run(Mode::Full, false);
    stage.engine.rule(Mode::Auto);
    let mut news = Vec::new();
    let start = Instant::now();
    while news.is_empty() {
        assert!(start.elapsed() < LIMIT, "too long");
        stage.waits(|_| true);
        stage.engine.idle(stage.window.hud.as_mut().unwrap());
        news = stage.engine.news()
    }
    assert!(matches!(news[0], Event::Mode(Some(Mode::Ask))), "{news:?}");
    assert_eq!(ruled(&stage), ["auto", "default"]);
}

#[test]
fn nobody_who_does_not_listen_is_kept_waiting() {
    let name = "chores::nobody_who_does_not_listen_is_kept_waiting";
    let first = [
        &*begun(),
        &lives(TASK),
        &asked(),
        &text("Kendi kendine."),
        &asked(),
    ];
    let next = [&*begun(), &text("Yeni"), &asked()];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    stage.send("dene").unwrap();
    assert!(!stage.engine.attends());
    assert!(!stage.engine.idle(stage.window.hud.as_mut().unwrap()));
    assert!(!stage.engine.speaks());
}

#[test]
fn a_setting_that_ends_what_runs_in_the_background_says_so() {
    let name = "chores::a_setting_that_ends_what_runs_in_the_background_says_so";
    let first = [&*begun(), &lives(TASK), &asked()];
    let next = [&*begun(), &text("Yeni"), &asked()];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    let says = |stage: &Stage| {
        let words = |told: &&String| told.contains("işleri de durdu");
        stage.window.told.iter().filter(words).count()
    };
    stage.engine.heeds = true;
    stage.send("dene").unwrap();
    assert_eq!((stage.titles(), says(&stage)), (vec!["npm test"], 0));
    stage.chat.subagent_limit = std::num::NonZeroU8::new(5);
    stage.send("devam").unwrap();
    assert!(stage.titles().is_empty());
    assert_eq!(stage.window.chores, [""]);
    assert_eq!((stage.starts(), says(&stage)), (2, 1));
}

#[test]
fn a_command_of_claude_is_ended_between_two_turns_and_during_one() {
    let name = "chores::a_command_of_claude_is_ended_between_two_turns_and_during_one";
    let stops = r#"{"wait":"stop_task"}"#;
    let first = [&*begun(), &lives(TASK), &asked(), stops, &lives("")];
    let next = [
        &*begun(),
        &lives(TASK),
        &text("Bir"),
        stops,
        &lives(""),
        &asked(),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    stage.engine.heeds = true;
    stage.send("dene").unwrap();
    let crew = Roster::default();
    stage.engine.end("yok", &crew).unwrap();
    stage.engine.end("b1", &crew).unwrap();
    stage.waits(|engine| engine.chores().is_empty());
    stage.window.ends = vec![("Bir", "b1")];
    stage.send("devam").unwrap();
    assert_eq!(stage.window.chores, ["npm test", ""]);
    let stops = stage.wire("stop_task");
    let task = |line: &String| part(line, &["request", "task_id"]);
    assert_eq!(stops.iter().map(task).collect::<Vec<_>>(), [r#""b1""#; 2]);
}

#[test]
fn a_command_ends_with_the_program_that_the_next_message_replaces() {
    let name = "chores::a_command_ends_with_the_program_that_the_next_message_replaces";
    let first = [&*begun(), &lives(TASK), &asked()];
    let next = [&*begun(), &text("Yeni"), &asked()];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.window.chores, ["npm test"]);
    // Somebody has gone on with the chat in a terminal.
    stage.engine.outgrow();
    stage.send("devam").unwrap();
    assert_eq!(
        (stage.window.chores.last(), stage.starts()),
        (Some(&String::new()), 2)
    );
}

#[test]
fn a_sub_agent_of_claude_is_ended_while_the_turn_goes_on() {
    let name = "chores::a_sub_agent_of_claude_is_ended_while_the_turn_goes_on";
    let started = r#"{"type":"system","subtype":"task_started","session_id":"$session","task_id":"a1","task_type":"local_agent","description":"incele"}"#;
    let stopped = r#"{"type":"system","subtype":"task_notification","session_id":"$session","task_id":"a1","status":"stopped"}"#;
    let turn = [
        &*begun(),
        started,
        &text("Bir"),
        r#"{"wait":"stop_task"}"#,
        stopped,
        &text("İki"),
        &asked(),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&turn])) else {
        return;
    };
    stage.window.ends = vec![("Bir", "yok"), ("Bir", "a1")];
    stage.send("dene").unwrap();
    assert_eq!(stage.window.text, "Birİki");
    let stops = stage.wire("stop_task");
    let task = |line: &String| part(line, &["request", "task_id"]);
    assert_eq!(stops.iter().map(task).collect::<Vec<_>>(), [r#""a1""#]);
}

#[test]
fn a_new_chat_has_its_name_while_the_first_turn_runs() {
    let name = "chores::a_new_chat_has_its_name_while_the_first_turn_runs";
    let turn = [&*begun(), &text("Bir"), &asked()];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&turn, &turn])) else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.window.named, ["demo"]);
    assert_eq!(stage.chat.id.as_deref(), Some("demo"));
    stage.send("devam").unwrap();
    assert!(stage.window.named.is_empty(), "nothing new");
}

#[test]
fn a_sub_agent_goes_on_with_the_next_message_as_long_as_its_program_runs() {
    let name = "chores::a_sub_agent_goes_on_with_the_next_message_as_long_as_its_program_runs";
    let task = |id: &str, kind: &str| {
        format!(
            r#"{{"type":"system","subtype":"{kind}","session_id":"$session","task_id":"{id}","task_type":"local_agent"}}"#
        )
    };
    let started = |id| task(id, "task_started");
    let over = |id| {
        let line = task(id, "task_notification");
        line.replace("$session\"", "$session\",\"status\":\"completed\"")
    };
    let first = [
        &*begun(),
        &started("a1"),
        &started("a2"),
        &started("a3"),
        &over("a3"),
        &asked(),
    ];
    let stops = r#"{"wait":"stop_task"}"#;
    let next = [&*begun(), &text("Bir"), stops, &over("a1"), &asked()];
    let last = [&*begun(), &asked()];
    let play = scenes(&[&first, &next, &last]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    let goes_on = |stage: &mut Stage| {
        stage.crew = stage.window.hud.take().unwrap().progress.agents;
        stage.crew.move_on()
    };
    stage.send("dene").unwrap();
    goes_on(&mut stage);
    // It is heard and can be ended while the next message is answered.
    stage.window.ends = vec![("Bir", "a1")];
    stage.send("devam").unwrap();
    use Status::*;
    assert_eq!(stage.crew(), [("a1", Complete), ("a2", Running)]);
    assert_eq!((stage.wire("stop_task").len(), stage.starts()), (1, 1));
    // Another program is needed: with the old one its sub-agents are gone.
    goes_on(&mut stage);
    stage.engine.outgrow();
    stage.send("son").unwrap();
    assert_eq!((stage.crew(), stage.starts()), (vec![("a2", Lost)], 2));
}

#[test]
fn a_sub_agent_of_codex_can_end_in_a_later_turn() {
    let name = "chores::a_sub_agent_of_codex_can_end_in_a_later_turn";
    let begun = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}}"#;
    let over = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let does = |kind: &str| {
        format!(
            r#"{{"method":"item/completed","params":{{"threadId":"demo","turnId":"t1","item":{{"type":"subAgentActivity","agentThreadId":"c1","agentPath":"/root/ara","kind":"{kind}"}}}}}}"#
        )
    };
    let used = r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"c1","turnId":"c1-turn","tokenUsage":{"total":{"totalTokens":321}}}}"#;
    let final_usage = r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"c1","turnId":"c1-turn","tokenUsage":{"total":{"totalTokens":456}}}}"#;
    let first = [begun, &does("started"), used, over];
    let next = [begun, &does("completed"), final_usage, over];
    let Some(mut stage) = Stage::new(name, Connection::Codex, &scenes(&[&first, &next])) else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.crew(), [("c1", Status::Running)]);
    stage.crew = stage.window.hud.take().unwrap().progress.agents;
    assert_eq!(stage.crew.rows[0].tokens, Some(321));
    stage.send("devam").unwrap();
    assert_eq!(stage.crew(), [("c1", Status::Complete)]);
    let roster = &stage.window.hud.as_ref().unwrap().progress.agents;
    assert_eq!(roster.rows[0].tokens, Some(456));
}

#[test]
fn a_command_of_codex_goes_on_after_its_turn_and_can_be_ended() {
    let name = "chores::a_command_of_codex_goes_on_after_its_turn_and_can_be_ended";
    let begun = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}}"#;
    let command = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"$turn","item":{"type":"commandExecution","id":"c","command":"npm start","processId":"7","status":"inProgress"}}}"#;
    let over = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let ends = r#"{"wait":"thread/backgroundTerminals/terminate"}"#;
    let gone = r#"{"method":"item/completed","params":{"threadId":"demo","turnId":"$turn","item":{"type":"commandExecution","id":"c","command":"npm start","status":"failed"}}}"#;
    let first = [begun, command, over, ends, gone];
    let next = [begun, over];
    let play = scenes(&[&first, &next]);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.engine.heeds = true;
    stage.send("dene").unwrap();
    assert_eq!(stage.titles(), ["npm start"]);
    stage.engine.end("c", &Roster::default()).unwrap();
    stage.waits(|engine| engine.chores().is_empty());
    let end = &stage.wire("backgroundTerminals")[0];
    assert_eq!(part(end, &["params", "processId"]), r#""7""#);
    stage.send("devam").unwrap();
    assert_eq!(stage.starts(), 1);
}

#[test]
fn a_claude_total_can_arrive_after_both_the_child_and_the_turn_ended() {
    let name = "chores::a_claude_total_can_arrive_after_both_the_child_and_the_turn_ended";
    let first = [
        &*begun(),
        r#"{"type":"system","subtype":"task_started","task_type":"local_agent","task_id":"a1","session_id":"$session"}"#,
        r#"{"type":"system","subtype":"task_updated","patch":{"status":"completed"},"task_id":"a1","session_id":"$session"}"#,
        &asked(),
        r#"{"until":"go"}"#,
        r#"{"type":"system","subtype":"task_notification","status":"completed","task_id":"a1","session_id":"$session","usage":{"total_tokens":981}}"#,
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first])) else {
        return;
    };
    stage.engine.heeds = true;
    stage.send("dene").unwrap();
    assert_eq!(stage.crew(), [("a1", Status::Complete)]);
    let hud = stage.window.hud.as_mut().unwrap();
    assert_eq!(hud.progress.agents.rows[0].tokens, None);
    fs::write(stage.home.join("go"), "").unwrap();
    let start = Instant::now();
    while !stage.engine.idle(hud) {
        assert!(start.elapsed() < LIMIT, "missing final usage");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(hud.progress.agents.rows[0].tokens, Some(981));
}

#[test]
fn the_parts_of_a_sub_agent_of_claude_are_counted_from_its_log() {
    let name = "chores::the_parts_of_a_sub_agent_of_claude_are_counted_from_its_log";
    let first = [&*begun(), &text("Selam"), &asked()];
    let next = [
        &*begun(),
        &told("a1", "task_started", ""),
        &told("a1", "task_progress", r#","usage":{"total_tokens":124}"#),
        r#"{"until":"seen"}"#,
        &asked(),
        r#"{"until":"go"}"#,
        &told(
            "a1",
            "task_notification",
            r#","status":"completed","usage":{"total_tokens":158}"#,
        ),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    stage.engine.heeds = true;
    stage.send("dene").unwrap();
    let id = stage.chat.id.clone().unwrap();
    let cwd = json::quote(stage.chat.cwd.to_str().unwrap());
    let logs = stage.home.join(".claude/projects/p");
    let log = logs.join(&id).join("subagents/agent-a1.jsonl");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    let head = format!(
        r#"{{"type":"user","sessionId":"{id}","cwd":{cwd},"message":{{"role":"user","content":"dene"}}}}"#
    );
    fs::write(logs.join(format!("{id}.jsonl")), head + "\n").unwrap();
    let call = |id: &str, input: u64, read: u64, output: u64| {
        format!(
            r#"{{"type":"assistant","message":{{"id":"{id}","usage":{{"input_tokens":{input},"cache_read_input_tokens":{read},"output_tokens":{output}}}}}}}"#
        ) + "\n"
    };
    let before = call("m1", 100, 0, 9) + &call("m2", 10, 100, 5);
    fs::write(&log, &before).unwrap();
    let seen = stage.home.join("seen");
    let turn = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        fs::write(seen, "").unwrap()
    });
    stage.send("devam").unwrap();
    turn.join().unwrap();
    let row = |stage: &Stage| {
        let a = &stage.window.hud.as_ref().unwrap().progress.agents.rows[0];
        let parts = a.steps.map(|t| (t.input, t.read, t.output));
        (a.status, a.tokens, parts)
    };
    let during = (Status::Running, Some(124), Some((210, 100, 14)));
    assert_eq!(row(&stage), during);
    // It goes on without the turn.
    fs::write(&log, before + &call("m3", 20, 110, 14)).unwrap();
    fs::write(stage.home.join("go"), "").unwrap();
    let after = (Status::Complete, Some(158), Some((340, 210, 28)));
    let start = Instant::now();
    while row(&stage) != after {
        assert!(start.elapsed() < LIMIT, "{:?}", row(&stage));
        stage.engine.idle(stage.window.hud.as_mut().unwrap());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What Claude Code says of a sub-agent.
fn told(id: &str, kind: &str, more: &str) -> String {
    format!(
        r#"{{"type":"system","subtype":"{kind}","session_id":"$session","task_id":"{id}","task_type":"local_agent"{more}}}"#
    )
}
fn calls(call: &str) -> String {
    format!(
        r#"{{"type":"assistant","session_id":"$session","message":{{"content":[{{"type":"tool_use","id":"{call}","name":"Agent","input":{{"description":"incele"}}}}]}}}}"#
    )
}
fn returns(call: &str, error: bool, details: &str) -> String {
    format!(
        r#"{{"type":"user","session_id":"$session","message":{{"content":[{{"type":"tool_result","tool_use_id":"{call}","content":"-","is_error":{error}}}]}},"tool_use_result":{details}}}"#
    )
}

#[test]
fn a_setting_that_needs_another_process_waits_for_the_sub_agents() {
    let name = "chores::a_setting_that_needs_another_process_waits_for_the_sub_agents";
    let first = [
        &*begun(),
        &told("a1", "task_started", ""),
        &asked(),
        r#"{"until":"go"}"#,
        &told("a1", "task_notification", r#","status":"completed""#),
    ];
    let next = [&*begun(), &text("Yeni"), &asked()];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    stage.send("dene").unwrap();
    let crew = |stage: &mut Stage| {
        stage.crew = stage.window.hud.take().unwrap().progress.agents;
        stage.crew.move_on()
    };
    stage.chat.subagent_limit = std::num::NonZeroU8::new(5);
    crew(&mut stage);
    let why = stage.send("devam").unwrap_err();
    assert!(
        why.contains("alt ajan") && why.contains("gönderilmedi"),
        "{why}"
    );
    assert_eq!(stage.window.told, [why]);
    assert_eq!(
        (stage.crew(), stage.starts()),
        (vec![("a1", Status::Running)], 1)
    );
    // It goes on, and once it is done the setting counts.
    fs::write(stage.home.join("go"), "").unwrap();
    let start = Instant::now();
    while stage.crew() != [("a1", Status::Complete)] {
        assert!(start.elapsed() < LIMIT, "too long");
        stage.engine.idle(stage.window.hud.as_mut().unwrap());
    }
    crew(&mut stage);
    stage.send("devam").unwrap();
    assert_eq!((&*stage.window.text, stage.starts()), ("Yeni", 2));
}

#[test]
fn another_context_size_waits_for_the_sub_agents_and_holds_no_message_back() {
    let name = "chores::another_context_size_waits_for_the_sub_agents_and_holds_no_message_back";
    let first = [&*begun(), &told("a1", "task_started", ""), &asked()];
    let second = [
        &*text("Aynı süreç"),
        &asked(),
        r#"{"until":"go"}"#,
        &told("a1", "task_notification", r#","status":"completed""#),
    ];
    let next = [&*begun(), &text("Yeni"), &asked()];
    let scenes = scenes(&[&first, &second, &next]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes) else {
        return;
    };
    stage.send("dene").unwrap();
    let crew = |stage: &mut Stage| {
        stage.crew = stage.window.hud.take().unwrap().progress.agents;
        stage.crew.move_on()
    };
    stage.chat.requested_window = Some(600_000);
    crew(&mut stage);
    stage.send("devam").unwrap();
    assert_eq!((&*stage.window.text, stage.starts()), ("Aynı süreç", 1));
    fs::write(stage.home.join("go"), "").unwrap();
    let start = Instant::now();
    while stage.crew() != [("a1", Status::Complete)] {
        assert!(start.elapsed() < LIMIT, "too long");
        stage.engine.idle(stage.window.hud.as_mut().unwrap());
    }
    crew(&mut stage);
    stage.send("devam").unwrap();
    assert_eq!((&*stage.window.text, stage.starts()), ("Yeni", 2));
}

#[test]
fn an_agent_that_never_began_does_not_work_for_ever() {
    let name = "chores::an_agent_that_never_began_does_not_work_for_ever";
    let launched = r#"{"isAsync":true,"status":"async_launched"}"#;
    let turn = [
        &*begun(),
        &calls("refused"),
        &calls("whole"),
        &calls("aside"),
        &returns("refused", true, r#""Error: no""#),
        &returns("whole", false, r#"{"status":"completed"}"#),
        &returns("aside", false, launched),
        &asked(),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&turn])) else {
        return;
    };
    stage.send("dene").unwrap();
    let rows = &stage.window.hud.as_ref().unwrap().progress.agents.rows;
    let states: Vec<_> = rows.iter().map(|a| a.status).collect();
    use Status::*;
    assert_eq!(states, [Failed, Complete, Waiting]);
}

#[test]
fn what_nobody_hears_is_read_and_its_sub_agents_count() {
    let name = "chores::what_nobody_hears_is_read_and_its_sub_agents_count";
    let first = [
        &*begun(),
        &asked(),
        INIT,
        &text("Kendi kendine."),
        &calls("c1"),
        &told("a1", "task_started", r#","tool_use_id":"c1""#),
        &returns("c1", false, r#"{"status":"async_launched"}"#),
        &result(r#""user_message_uuids":[]"#),
        r#"{"until":"go"}"#,
        &told("a1", "task_notification", r#","status":"completed""#),
        &text("Bir daha."),
        &result(r#""origin":{"kind":"task-notification"}"#),
    ];
    let next = [&*begun(), &text("Yeni"), &asked()];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    stage.engine.heeds = true;
    stage.send("dene").unwrap();
    stage.waits(Engine::speaks);
    assert!(stage.engine.works(&Roster::default()));
    stage.engine.unheard();
    let start = Instant::now();
    while stage.crew() != [("a1", Status::Running)] {
        assert!(start.elapsed() < LIMIT, "too long");
        stage.engine.idle(stage.window.hud.as_mut().unwrap());
    }
    // What it says next is heard again.
    fs::write(stage.home.join("go"), "").unwrap();
    stage.waits(Engine::speaks);
    assert_eq!(stage.crew(), [("a1", Status::Complete)]);
    // Nobody has listened to it, so its words stand before the answer instead of being lost.
    stage.send("devam").unwrap();
    let said = (&*stage.window.text, stage.starts());
    assert_eq!(said, ("Bir daha.\n\nYeni", 1));
}
