//! A chat that begins with a part of another one: what the programs are told, and what
//! happens when they cannot do it.
use super::*;
use huddlemux_core::fork::Fork;

const CAN: &str = r#""initialize":[{"capabilities":{"methods":["thread/fork"]}}]"#;
const DONE: &str = r#"{"method":"turn/started","params":{"threadId":"copy","turn":{"id":"$turn"}}},{"method":"turn/completed","params":{"threadId":"copy","turn":{"id":"$turn","status":"completed"}}}"#;
const LOST: &str = "Asistan eski sohbeti bu noktadan açamadı.";
const OLD: &str = "Bu asistan sürümü bir sohbeti ortasından ayıramıyor.";

fn stage(test: &str, connection: Connection, play: &str) -> Option<Stage> {
    let test = format!("branch::{test}");
    let mut stage = Stage::new(&test, connection, play)?;
    stage.chat.fork = Fork::new("old", Some("point"));
    Some(stage)
}
/// Nothing went out, and the next try begins at the same place.
fn unsent(stage: &mut Stage, words: &str) {
    let why = stage.send("dene").unwrap_err();
    assert_eq!(why, words);
    assert!(huddlemux_core::fork::stuck(&why));
    assert_eq!(stage.window.told.last(), Some(&why));
    assert_eq!(stage.chat.id, None);
    assert_eq!(stage.chat.fork, Fork::new("old", Some("point")));
}

#[test]
fn codex_copies_a_thread_up_to_a_turn() {
    let test = "codex_copies_a_thread_up_to_a_turn";
    // The other chat had full access. The copy must not begin with it.
    let config = r#"{"config":{"sandbox_mode":"workspace-write"}}"#;
    let play =
        format!(r#"{{"answers":{{{CAN},"config/read":[{config}]}},"scenes":[[{DONE}],[{DONE}]]}}"#);
    let Some(mut stage) = stage(test, Connection::Codex, &play) else {
        return;
    };
    stage.send("dene").unwrap();
    let asked = stage.wire("thread/");
    assert_eq!(asked.len(), 1, "{asked:?}");
    let told = |key: &str| part(&asked[0], &["params", key]);
    assert_eq!(part(&asked[0], &["method"]), r#""thread/fork""#);
    assert_eq!(
        (told("threadId"), told("lastTurnId")),
        (r#""old""#.into(), r#""point""#.into())
    );
    // The copy works in the folder of the new chat, wherever the old one was.
    let dir = huddlemux_core::json::quote(&stage.chat.cwd.to_string_lossy());
    assert_eq!(told("cwd"), dir);
    assert_eq!(
        (told("sandbox"), told("ephemeral")),
        (r#""workspace-write""#.into(), "null".into())
    );
    assert_eq!(
        (stage.chat.id.as_deref(), &stage.chat.fork),
        (Some("copy"), &None)
    );
    assert_eq!(stage.window.marks, ["copy t1"]);
    // Only the copy is locked, and it goes on like any other chat.
    stage.trace();
    stage.send("dene").unwrap();
    assert_eq!(
        (stage.window.marks.clone(), stage.starts()),
        (vec!["copy t2".into()], 1)
    );
}

#[test]
fn an_older_codex_copies_nothing_by_mistake() {
    let test = "an_older_codex_copies_nothing_by_mistake";
    let play =
        r#"{"answers":{"initialize":[{"capabilities":{"methods":["turn/steer"]}}]},"scenes":[]}"#;
    let Some(mut stage) = stage(test, Connection::Codex, play) else {
        return;
    };
    unsent(&mut stage, OLD);
    assert!(stage.wire("thread/").is_empty());
}

#[test]
fn a_turn_that_codex_does_not_find_is_told() {
    let test = "a_turn_that_codex_does_not_find_is_told";
    let error = r#"{"error":{"code":-32600,"message":"lastTurnId was not found"}}"#;
    let same = r#"{"thread":{"id":"old"}}"#;
    let play = format!(r#"{{"answers":{{{CAN},"thread/fork":[{error},{same}]}},"scenes":[]}}"#);
    let Some(mut stage) = stage(test, Connection::Codex, &play) else {
        return;
    };
    unsent(&mut stage, LOST);
    // An answer that names the old thread is no copy.
    unsent(&mut stage, LOST);
    assert!(stage.wire("turn/start").is_empty());
}

#[test]
fn claude_copies_a_session_up_to_a_message() {
    let test = "claude_copies_a_session_up_to_a_message";
    let said = |id: &str, more: &str| {
        format!(
            r#"{{"type":"assistant","session_id":"copy","uuid":"{id}","message":{{"content":[{more}]}}}}"#
        )
    };
    let scene = [
        r#"{"init":{}}"#.into(),
        said("u-1", r#"{"type":"text","text":"Bakıyorum"}"#),
        said(
            "u-2",
            r#"{"type":"tool_use","id":"x","name":"Read","input":{}}"#,
        ),
        r#"{"type":"system","subtype":"compact_boundary","session_id":"copy"}"#.into(),
        said("u-3", r#"{"type":"text","text":"Bitti"}"#),
        r#"{"type":"result","subtype":"success","session_id":"copy","result":"Bitti"}"#.into(),
    ];
    let play = format!(r#"{{"scenes":[[{}]]}}"#, scene.join(","));
    let Some(mut stage) = stage(test, Connection::Claude, &play) else {
        return;
    };
    stage.send("dene").unwrap();
    let argv = stage.file("argv");
    let flags = r#""--resume", "old", "--fork-session", "--resume-session-at", "point""#;
    assert!(argv.contains(flags), "{argv}");
    assert!(argv.contains(r#""--permission-mode", "default""#), "{argv}");
    assert!(!argv.contains("--no-session-persistence"), "{argv}");
    assert_eq!(
        (stage.chat.id.as_deref(), &stage.chat.fork),
        (Some("copy"), &None)
    );
    assert_eq!(stage.window.marks, ["copy u-1", "none", "copy u-3"]);
    stage.trace();
}

#[test]
fn an_older_claude_is_not_started() {
    let test = "an_older_claude_is_not_started";
    let play = r#"{"version":"2.1.300 (Claude Code)","scenes":[]}"#;
    let Some(mut stage) = stage(test, Connection::Claude, play) else {
        return;
    };
    unsent(&mut stage, OLD);
    assert_eq!(stage.starts(), 0);
}

#[test]
fn a_session_that_claude_does_not_find_is_told() {
    let test = "a_session_that_claude_does_not_find_is_told";
    let gone = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"session_id":"new","errors":["No message found"]}"#;
    let quota = gone.replace("error_during_execution", "error_max_budget_usd");
    let play =
        format!(r#"{{"scenes":[[{{"exit":1}}],[{gone},{{"exit":1}}],[{quota},{{"exit":1}}]]}}"#);
    let Some(mut stage) = stage(test, Connection::Claude, &play) else {
        return;
    };
    unsent(&mut stage, LOST);
    unsent(&mut stage, LOST);
    // The copy is not what was wrong here.
    assert!(!huddlemux_core::fork::stuck(
        &stage.send("dene").unwrap_err()
    ));
    assert_eq!(stage.window.told, ["failure quota"]);
    assert_eq!((&stage.chat.id, stage.chat.fork.is_some()), (&None, true));
}

/// Runs a question beside the chat "old" as a worker does. What it says at the end.
fn aside(stage: &Stage) -> (Result<u8, String>, String) {
    let who = stage.chat.connection.provider().bin();
    let args = [who, "sub", "", "", "old"].map(str::to_owned);
    let mut said = Vec::new();
    let done = huddlemux_core::jobs::worker(&args, "Neden?".as_bytes(), &mut said, None);
    (done, String::from_utf8(said).unwrap())
}

#[test]
fn a_question_beside_a_codex_chat_only_reads_and_leaves_nothing() {
    let test = "branch::a_question_beside_a_codex_chat_only_reads_and_leaves_nothing";
    let reply = |sandbox: &str, ephemeral: bool| {
        format!(
            r#"{{"thread":{{"id":"copy","ephemeral":{ephemeral}}},"sandbox":{{"type":"{sandbox}"}}}}"#
        )
    };
    // An older Codex may overlook what it is told, and its chat had full access.
    let answers = [
        reply("dangerFullAccess", true),
        reply("readOnly", false),
        r#"{"error":{"code":-32600,"message":"no rollout found"}}"#.into(),
        reply("readOnly", true),
    ];
    let play = format!(
        r#"{{"answers":{{"thread/fork":[{}]}},"scenes":[[{DONE}]]}}"#,
        answers.join(",")
    );
    let Some(stage) = Stage::new(test, Connection::Codex, &play) else {
        return;
    };
    for why in [
        "Bu asistan sürümü",
        "Bu asistan sürümü",
        "Asistan bu sohbeti",
    ] {
        let (done, _) = aside(&stage);
        assert!(done.unwrap_err().starts_with(why));
    }
    assert!(stage.wire("turn/start").is_empty());
    assert_eq!(aside(&stage).0, Ok(0));
    assert_eq!(stage.wire("turn/start").len(), 1);
    let asked = stage.wire("thread/");
    assert_eq!(asked.len(), 4, "{asked:?}");
    let told = |key: &str| part(&asked[3], &["params", key]);
    let told = ["threadId", "sandbox", "approvalPolicy", "ephemeral"].map(told);
    assert_eq!(told, [r#""old""#, r#""read-only""#, r#""never""#, "true"]);
    assert!(!asked[3].contains("lastTurnId"));
}

#[test]
fn a_question_beside_a_claude_chat_only_reads_and_leaves_nothing() {
    let test = "branch::a_question_beside_a_claude_chat_only_reads_and_leaves_nothing";
    let done = r#"{"type":"result","subtype":"success","session_id":"copy","result":"Bitti"}"#;
    // Any version can copy a whole chat.
    let play =
        format!(r#"{{"version":"2.1.300 (Claude Code)","scenes":[[{{"init":{{}}}},{done}]]}}"#);
    let Some(stage) = Stage::new(test, Connection::Claude, &play) else {
        return;
    };
    assert_eq!(aside(&stage).0, Ok(0));
    let argv = stage.file("argv");
    for flags in [
        r#""--resume", "old", "--fork-session", "--no-session-persistence""#,
        r#""--permission-mode", "dontAsk""#,
        r#""--tools", "Read,Glob,Grep""#,
    ] {
        assert!(argv.contains(flags), "{flags}: {argv}");
    }
    assert!(!argv.contains("--resume-session-at"), "{argv}");
}
