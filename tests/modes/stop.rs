//! A stopped turn: the user is free at once, and nothing of it is left later.
use super::*;

const BEGUN: &str =
    r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}}"#;
const HALF: &str = r#"{"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"$turn","itemId":"a","delta":"Yarım"}}"#;
const ENDED: &str = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"interrupted"}}}"#;
const INTERRUPT: &str = r#"{"wait":"turn/interrupt"}"#;
/// The message after the stopped one.
const NEXT: &str = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},{"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"$turn","itemId":"b","delta":"Yeni"}},{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;

fn play(answers: &str, stopped: &[&str]) -> String {
    let stopped = stopped.join(",");
    format!(r#"{{"answers":{answers},"scenes":[[{stopped}],[{NEXT}],[{NEXT}]]}}"#)
}
impl Stage {
    fn stopped(&mut self) {
        self.window.stop_at = Some("Yarım");
        let why = self.send("dene").unwrap_err();
        assert_eq!(why, "İstek durduruldu.");
    }
    fn next(&mut self) {
        self.send("devam").unwrap();
        assert_eq!(self.window.text, "Yeni\n".trim_end());
        assert!(self.window.told.is_empty(), "{:?}", self.window.told);
    }
}

#[test]
fn a_stopped_turn_ends_behind_the_users_back_and_is_never_heard_again() {
    let name = "stop::a_stopped_turn_ends_behind_the_users_back_and_is_never_heard_again";
    let late = |text: &str, turn: &str| HALF.replace("Yarım", text).replace("$turn", turn);
    // Also before Codex has said which turn the next message began.
    let step = r#"{"method":"item/completed","params":{"threadId":"demo","turnId":"t1","item":{"type":"plan","id":"p","text":"Geç kalan"}}}"#;
    let answers = format!(
        r#"{{"turn/start":[{{}},{{"before":[{},{step}]}},{{}}]}}"#,
        late("Geç", "t1")
    );
    let slow = r#"{"until":"go"}"#;
    let (soon, later) = (late("Sonra", "$turn"), late("Daha sonra", "$turn"));
    let play = play(
        &answers,
        &[BEGUN, HALF, INTERRUPT, &soon, slow, &later, ENDED],
    );
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.stopped();
    assert_eq!(stage.window.text, "Yarım");
    // Codex has not ended the turn yet.
    assert!(!stage.home.join("played").exists());
    fs::write(stage.home.join("go"), "").unwrap();
    stage.next();
    stage.next();
    assert_eq!(stage.starts(), 1);
    assert_eq!(stage.wire("turn/interrupt").len(), 1);
}

#[test]
fn a_message_waits_for_the_stopped_turn_and_can_be_stopped_as_well() {
    let name = "stop::a_message_waits_for_the_stopped_turn_and_can_be_stopped_as_well";
    let play = play("{}", &[BEGUN, HALF, INTERRUPT, r#"{"until":"go"}"#, ENDED]);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.stopped();
    // This file is there already.
    stage.window.stop_with = Some(stage.home.join("asked"));
    assert_eq!(stage.send("bekle").unwrap_err(), "İstek durduruldu.");
    assert_eq!(stage.wire("turn/start").len(), 1);
    fs::write(stage.home.join("go"), "").unwrap();
    stage.next();
    assert_eq!((stage.starts(), stage.wire("turn/start").len()), (1, 2));
}

#[test]
fn a_turn_can_be_stopped_before_codex_has_named_it() {
    let name = "stop::a_turn_can_be_stopped_before_codex_has_named_it";
    let answers = r#"{"turn/start":["late",{}]}"#;
    let play = play(answers, &[BEGUN, INTERRUPT, ENDED]);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.window.stop_with = Some(stage.home.join("asked"));
    assert_eq!(stage.send("dene").unwrap_err(), "İstek durduruldu.");
    stage.next();
    let stops = stage.wire("turn/interrupt");
    assert_eq!(stops.len(), 1);
    assert_eq!(part(&stops[0], &["params", "turnId"]), r#""t1""#);
    assert_eq!(stage.starts(), 1);
}

#[test]
fn a_plan_that_was_stopped_early_does_not_make_a_plan_of_the_next_message() {
    let name = "stop::a_plan_that_was_stopped_early_does_not_make_a_plan_of_the_next_message";
    let modes = r#""collaborationMode/list":[{"data":[{"mode":"plan"},{"mode":"default"}]}]"#;
    let answers = format!(r#"{{"turn/start":["late",{{}}],{modes}}}"#);
    let play = play(&answers, &[BEGUN, INTERRUPT, ENDED]);
    let play = play.replacen('{', &format!(r#"{{"thread":{},"#, codex::THREAD), 1);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    // Codex plans already and has not said so yet.
    stage.window.stop_with = Some(stage.home.join("asked"));
    stage.chat.plan = true;
    assert_eq!(stage.send("dene").unwrap_err(), "İstek durduruldu.");
    stage.chat.plan = false;
    stage.next();
    stage.next();
    let turns = stage.wire(r#""turn/start""#);
    let mode = |line: &String| part(line, &["params", "collaborationMode", "mode"]);
    let modes: Vec<_> = turns.iter().map(mode).collect();
    assert_eq!(modes, [r#""plan""#, r#""default""#, "null"]);
    assert_eq!(stage.starts(), 1);
}

const COMMAND: &str = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"$turn","item":{"type":"commandExecution","id":"c","command":"npm start","processId":"7","status":"inProgress"}}}"#;
const AGENT: &str = r#"{"method":"item/completed","params":{"threadId":"demo","turnId":"$turn","item":{"type":"collabAgentToolCall","id":"k","tool":"spawnAgent","senderThreadId":"demo","receiverThreadIds":["alt"],"agentsStates":{"alt":{"status":"running"}}}}}"#;

/// The scene needs the turn's name before the agent is known.
fn busy() -> [&'static str; 3] {
    [
        BEGUN,
        r#"{"method":"turn/started","params":{"threadId":"alt","turn":{"id":"a1"}}}"#,
        AGENT,
    ]
}

#[test]
fn agents_and_commands_of_the_turn_are_stopped_with_it() {
    let name = "stop::agents_and_commands_of_the_turn_are_stopped_with_it";
    let [begun, turn, agent] = busy();
    let over = r#"{"method":"turn/completed","params":{"threadId":"alt","turn":{"id":"a1","status":"interrupted"}}}"#;
    let ends = r#"{"wait":"thread/backgroundTerminals/terminate"}"#;
    let scene = [
        begun, turn, agent, COMMAND, HALF, INTERRUPT, INTERRUPT, ENDED, over, ends,
    ];
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play("{}", &scene)) else {
        return;
    };
    stage.stopped();
    // The user has ended it, so that is certain at once.
    let hud = stage.window.state();
    assert_eq!(hud.progress.agents.rows[0].status.label(), "Durduruldu");
    assert!(!stage.engine.idle(hud));
    stage.next();
    let mut stops: Vec<_> = stage.wire("turn/interrupt");
    stops.sort();
    let turns = stops.iter().map(|line| part(line, &["params", "turnId"]));
    let mut turns: Vec<_> = turns.collect();
    turns.sort();
    assert_eq!(turns, [r#""a1""#, r#""t1""#]);
    let command = &stage.wire("backgroundTerminals")[0];
    assert_eq!(part(command, &["params", "processId"]), r#""7""#);
    assert_eq!(stage.starts(), 1);
}

#[test]
fn a_command_that_goes_on_ends_with_the_process() {
    let name = "stop::a_command_that_goes_on_ends_with_the_process";
    let answers = r#"{"thread/backgroundTerminals/terminate":[{"error":{"code":-32601,"message":"unknown"}}]}"#;
    let play = play(answers, &[BEGUN, COMMAND, HALF, INTERRUPT, ENDED]);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.stopped();
    stage.next();
    assert_eq!((stage.starts(), stage.wire("thread/resume").len()), (2, 1));
}

#[test]
fn an_agent_nobody_can_reach_ends_with_the_process() {
    let name = "stop::an_agent_nobody_can_reach_ends_with_the_process";
    let play = play("{}", &[BEGUN, AGENT, HALF, INTERRUPT]);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.stopped();
    // As it was before: nothing is left to wait for.
    assert_eq!(stage.file("ended"), "codex\n");
    stage.next();
    assert_eq!(stage.starts(), 2);
}

#[test]
fn whoever_gives_the_chat_up_ends_the_process_before_the_lock() {
    let name = "stop::whoever_gives_the_chat_up_ends_the_process_before_the_lock";
    let play = play("{}", &[BEGUN, HALF, INTERRUPT]);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.stopped();
    assert_eq!(stage.file("ended"), "");
    stage.engine = Engine::default();
    assert_eq!(stage.file("ended"), "codex\n");
    // Another window can have it now.
    stage.next();
    assert_eq!(stage.starts(), 2);
}
