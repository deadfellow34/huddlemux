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
