//! What the user has told all assistants reaches each of them in its own way.
use super::*;
use codex::THREAD;

fn keep(stage: &Stage, text: &str) {
    let dir = stage.home.join(".huddlemux");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("persona.json"), text).unwrap()
}
const CHOSEN: &str =
    r#"{"tone":"candid","rules":"Tek \"satır\".","memory":{"claude":"off","codex":"on"}}"#;

#[test]
fn claude_code_hears_it_behind_its_own_instructions() {
    let name = "persona::claude_code_hears_it_behind_its_own_instructions";
    let done = r#"{"type":"result","subtype":"success","session_id":"$session","result":"tamam","usage":{}}"#;
    let init = r#"{"init":{"model":"claude-x"}}"#;
    let play =
        format!(r#"{{"own":"default","answers":{{}},"scenes":[[{init},{done}],[{init},{done}]]}}"#);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    keep(&stage, CHOSEN);
    stage.run(Mode::Provider, false);
    let hello = &stage.wire(r#""initialize""#)[0];
    let words = part(hello, &["request", "appendSystemPrompt"]);
    assert!(words.contains("Be direct."), "{words}");
    assert!(words.contains(r#"Tek \"satır\"."#), "{words}");
    // The list of processes shows nothing of it.
    let argv = stage.file("argv");
    assert!(!argv.contains("Be direct"), "{argv}");
    assert!(argv.contains(r#"\"autoMemoryEnabled\":false"#), "{argv}");
    // The message itself is what the user wrote.
    let said = stage.wire(r#""type":"user""#);
    assert!(said.iter().all(|line| !line.contains("Be direct")));
}
#[test]
fn codex_hears_it_together_with_the_users_own_settings() {
    let name = "persona::codex_hears_it_together_with_the_users_own_settings";
    let done = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let answers = r#"{"config/read":[{"config":{"developer_instructions":"Kendi ayarım."}}]}"#;
    let play = format!(r#"{{"thread":{THREAD},"answers":{answers},"scenes":[[{done}]]}}"#);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    keep(&stage, CHOSEN);
    stage.run(Mode::Provider, false);
    let start = &stage.wire(r#""thread/start""#)[0];
    let words = part(start, &["params", "developerInstructions"]);
    assert!(words.starts_with(r#""Kendi ayarım.\n\n"#), "{words}");
    assert!(words.contains("Be direct."), "{words}");
    let argv = stage.file("argv");
    assert!(argv.contains(r#""-c", "features.memories=true""#), "{argv}")
}
#[test]
fn without_a_choice_nobody_hears_anything_new() {
    let name = "persona::without_a_choice_nobody_hears_anything_new";
    let done = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let play = format!(r#"{{"thread":{THREAD},"answers":{{}},"scenes":[[{done}]]}}"#);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.run(Mode::Provider, false);
    assert!(stage.wire("developerInstructions").is_empty());
    assert!(stage.wire("config/read").is_empty());
    assert!(!stage.file("argv").contains("memories"))
}
#[test]
fn claude_code_gets_the_browser_only_when_the_user_says_so() {
    let name = "persona::claude_code_gets_the_browser_only_when_the_user_says_so";
    let scene = r#"[{"init":{"model":"claude-x"}},{"type":"result","subtype":"success","session_id":"$session","result":"tamam","usage":{}}]"#;
    let play = format!(r#"{{"scenes":[{}]}}"#, [scene; 5].join(","));
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    let on = r#"{"chrome":"on"}"#;
    let mut id = None;
    // The same choice goes on in the same process. Another one takes the chat along.
    for (kept, starts) in [("{}", 1), (on, 2), (on, 2), (r#"{"chrome":"off"}"#, 3)] {
        keep(&stage, kept);
        stage.send("dene").unwrap();
        assert_eq!(stage.starts(), starts, "{kept}");
        assert_eq!(*id.get_or_insert(stage.chat.id.clone()), stage.chat.id);
    }
    let argv = stage.file("argv");
    let flags = argv.lines().map(|line| {
        let has = |flag: &str| line.contains(&format!("\"{flag}\""));
        (has("--chrome"), has("--no-chrome"))
    });
    let flags: Vec<_> = flags.collect();
    assert_eq!(flags, [(false, false), (true, false), (false, true)]);
}
/// Outside of the plan mode Codex has the tool that waits for an answer only with a switch.
#[test]
fn codex_is_asked_to_wait_for_an_answer_where_the_window_shows_questions() {
    let name = "persona::codex_is_asked_to_wait_for_an_answer_where_the_window_shows_questions";
    let done = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let answers = r#"{"initialize":[{"userAgent":"huddlemux/0.180.0 (Linux)"}],"config/read":[{"config":{"developer_instructions":"Kendi ayarım."}},{"config":{}}]}"#;
    let play = format!(r#"{{"thread":{THREAD},"answers":{answers},"scenes":[[{done}]]}}"#);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.window.asks = true;
    stage.run(Mode::Provider, false);
    let start = &stage.wire(r#""thread/start""#)[0];
    let words = part(start, &["params", "developerInstructions"]);
    assert!(words.starts_with(r#""Kendi ayarım.\n\n"#), "{words}");
    assert!(words.contains("wait for the answer"), "{words}");
    let settings = part(start, &["params", "config"]);
    let switch = r#""features.default_mode_request_user_input":true"#;
    assert!(settings.contains(switch), "{settings}");
    // What the sub-agents are asked goes along in the same field.
    assert!(settings.contains("subagent_developer_instructions"));
    assert_eq!(start.matches(r#""config":"#).count(), 1)
}
