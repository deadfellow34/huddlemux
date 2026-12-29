//! What the user could write next. Only Claude Code offers that, and only a window asks for it.
use super::*;
use huddlemux_core::stream::Event;

const PLAY: &str = r#"{"scenes":[[
{"init":{"model":"claude-x"}},
{"type":"result","subtype":"success","session_id":"$session","result":"tamam","usage":{},"user_message_uuids":["$message"]},
{"type":"prompt_suggestion","suggestion":"Testleri\nde çalıştır","uuid":"u","session_id":"$session"}]]}"#;

#[test]
fn a_window_is_told_what_could_come_next_after_the_answer() {
    let name = "next::a_window_is_told_what_could_come_next_after_the_answer";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &PLAY.replace('\n', "")) else {
        return;
    };
    stage.engine.heeds = true;
    stage.chat.suggests = true;
    stage.send("dene").unwrap();
    assert!(stage.wire(r#""initialize""#)[0].contains(r#""promptSuggestions":true"#));
    let start = Instant::now();
    let next = loop {
        assert!(start.elapsed() < LIMIT, "too long");
        stage.engine.idle(stage.window.hud.as_mut().unwrap());
        let news = stage.engine.news().into_iter();
        let mut next = news.filter_map(|e| match e {
            Event::Next(text) => Some(text),
            _ => None,
        });
        if let Some(text) = next.next() {
            break text;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(next, "Testleri de çalıştır");
}
#[test]
fn nobody_else_asks_for_it() {
    let name = "next::nobody_else_asks_for_it";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &PLAY.replace('\n', "")) else {
        return;
    };
    stage.send("dene").unwrap();
    assert!(!stage.wire(r#""initialize""#)[0].contains("promptSuggestions"));
}
