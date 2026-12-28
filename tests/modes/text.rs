//! The text of an answer of Claude Code: in pieces, as a whole, broken off and begun again.
//! The lines are shortened ones of Claude Code 2.1.358.
use super::*;

const INIT: &str = r#"{"init":{"model":"claude-haiku-5-5"}}"#;

fn event(event: &str) -> String {
    format!(
        r#"{{"type":"stream_event","session_id":"$session","parent_tool_use_id":null,"event":{event}}}"#
    )
}
fn start(id: &str) -> String {
    event(&format!(
        r#"{{"type":"message_start","message":{{"id":"{id}","model":"claude-haiku-5-5","content":[]}}}}"#
    ))
}
/// The pieces of a block of text.
fn says(pieces: &[&str]) -> String {
    let begin =
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#;
    let piece = |text: &&str| {
        event(&format!(
            r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"{text}"}}}}"#
        ))
    };
    let pieces = pieces.iter().map(piece);
    let all: Vec<_> = [event(begin)].into_iter().chain(pieces).collect();
    all.join(",")
}
/// Claude Code closes what the server left open.
fn ends() -> String {
    let ends = [
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"message_stop"}"#,
    ];
    ends.map(event).join(",")
}
fn whole(id: &str, content: &str) -> String {
    format!(
        r#"{{"type":"assistant","session_id":"$session","parent_tool_use_id":null,"message":{{"id":"{id}","model":"claude-haiku-5-5","content":[{content}],"usage":{{"input_tokens":10,"output_tokens":1}}}}}}"#
    )
}
fn block(text: &str) -> String {
    format!(r#"{{"type":"text","text":"{text}"}}"#)
}
fn result(text: &str) -> String {
    format!(
        r#"{{"type":"result","subtype":"success","is_error":false,"session_id":"$session","result":"{text}","usage":{{"input_tokens":10,"output_tokens":7}},"user_message_uuids":["$message"]}}"#
    )
}
/// A block of text that arrives as it should, and its message is over.
fn block_of(id: &str, pieces: &[&str]) -> String {
    let all = pieces.concat();
    [says(pieces), whole(id, &block(&all)), ends()].join(",")
}
fn scenes(scenes: &[&[&str]]) -> String {
    let scenes = scenes
        .iter()
        .map(|rows| format!("[{INIT},{}]", rows.join(",")));
    let scenes: Vec<_> = scenes.collect();
    format!(r#"{{"scenes":[{}]}}"#, scenes.join(","))
}

#[test]
fn an_answer_that_only_comes_as_a_whole_after_a_break_is_not_lost() {
    let name = "text::an_answer_that_only_comes_as_a_whole_after_a_break_is_not_lost";
    // The server was overloaded in the middle of its answer.
    let answer = "Sonuç: her şey yolunda, üç dosya değişti.";
    let same = [
        &*start("msg_1"),
        &says(&["Sonuç: ", "her şey"]),
        &ends(),
        &whole("msg_n", &block(answer)),
        &result(answer),
    ];
    let other = [
        &*start("msg_1"),
        &says(&["Yarım kalan"]),
        &ends(),
        &whole("msg_n", &block(answer)),
        &result(answer),
    ];
    // The text before a step has arrived, and nothing at all of the answer behind it.
    let step = r#"{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"echo bir"}}"#;
    let back = r#"{"type":"user","session_id":"$session","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"bir"}]}}"#;
    let behind = [
        &*start("msg_1"),
        &block_of("msg_1", &["Önce bakıyorum."]),
        // Claude Code leaves out a block without words.
        &start("msg_2"),
        &says(&["\\n\\n"]),
        &ends(),
        &start("msg_1"),
        &whole("msg_1", step),
        back,
        &whole("msg_n", &block(answer)),
        &result(answer),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&same, &other, &behind]))
    else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.window.text, answer);
    stage.send("dene").unwrap();
    assert_eq!(stage.window.text, format!("Yarım kalan…\n\n{answer}"));
    stage.send("dene").unwrap();
    assert_eq!(stage.window.text, format!("Önce bakıyorum.\n\n{answer}"));
}

#[test]
fn an_answer_that_begins_again_does_not_stand_there_twice() {
    let name = "text::an_answer_that_begins_again_does_not_stand_there_twice";
    let retry = r#"{"type":"system","subtype":"api_retry","session_id":"$session","attempt":1,"max_retries":10,"retry_delay_ms":580,"error_status":null,"error":"unknown"}"#;
    let same = [
        &*start("msg_1"),
        &says(&["Üç dosya ", "değişti: a, "]),
        &ends(),
        retry,
        &start("msg_2"),
        &block_of("msg_2", &["Üç ", "dosya değişti:", " a, b", " ve c."]),
        &result("Üç dosya değişti: a, b ve c."),
    ];
    // Whatever was begun in the half answer must not take in the whole one.
    let other = [
        &*start("msg_1"),
        &says(&["Şöyle:\\n```rust\\nfn ana() {"]),
        &ends(),
        retry,
        &start("msg_2"),
        &block_of("msg_2", &["Şöyle", " yazılır."]),
        &result("Şöyle yazılır."),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&same, &other])) else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.window.text, "Üç dosya değişti: a, b ve c.");
    stage.send("dene").unwrap();
    assert_eq!(
        stage.window.text,
        "Şöyle:\n```rust\nfn ana() {\n```\n…\n\nŞöyle yazılır."
    );
}

#[test]
fn a_chat_is_not_left_for_an_empty_session() {
    let name = "text::a_chat_is_not_left_for_an_empty_session";
    let list = r#"{"type":"system","subtype":"commands_changed","session_id":"$session","commands":[{"name":"clear"},{"name":"compact"}]}"#;
    let first = [
        list,
        &start("msg_1"),
        &block_of("msg_1", &["İlk."]),
        &result("İlk."),
    ];
    let next = [
        &*start("msg_2"),
        &block_of("msg_2", &["Yeni."]),
        &result("Yeni."),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&first, &next])) else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.window.commands.last().unwrap(), "compact");
    for text in ["/clear", "/new"] {
        let why = stage.send(text).unwrap_err();
        assert!(why.contains("yeni sohbet aç"), "{why}");
        assert_eq!(stage.window.told, [why]);
    }
    // Nothing has reached Claude Code, and the chat goes on where it was.
    stage.send("devam").unwrap();
    assert_eq!((&*stage.window.text, stage.starts()), ("Yeni.", 1));
    assert_eq!(stage.wire(r#""type":"user""#).len(), 2);
    assert_eq!(stage.chat.id.as_deref(), Some("demo"));
}

#[test]
fn what_claude_code_says_itself_is_no_other_model() {
    let name = "text::what_claude_code_says_itself_is_no_other_model";
    let own = r#"{"type":"assistant","session_id":"$session","parent_tool_use_id":null,"message":{"id":"a","model":"<synthetic>","content":[{"type":"text","text":"Bağlam: %1"}],"usage":{"input_tokens":0,"output_tokens":0}}}"#;
    let said = [
        &*start("msg_1"),
        &block_of("msg_1", &["Selam"]),
        own,
        &result("Bağlam: %1"),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &scenes(&[&said])) else {
        return;
    };
    stage.send("/context").unwrap();
    let hud = stage.window.hud.as_ref().unwrap();
    assert_eq!((&*hud.model, hud.context), ("claude-haiku-5-5", Some(10)));
}
