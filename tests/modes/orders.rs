//! What stands behind "/" in a Codex chat: its summary and its skills.
use super::*;

const CAN: &str =
    r#""initialize":[{"capabilities":{"methods":["thread/compact/start","skills/list"]}}]"#;
const DONE: &str = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;

fn used(last: u64, total: u64) -> String {
    format!(
        r#"{{"method":"thread/tokenUsage/updated","params":{{"threadId":"demo","turnId":"$turn","tokenUsage":{{"modelContextWindow":100000,"last":{{"totalTokens":{last},"inputTokens":{last},"cachedInputTokens":0,"outputTokens":0,"reasoningOutputTokens":0}},"total":{{"totalTokens":{total},"inputTokens":{total},"cachedInputTokens":0,"outputTokens":0,"reasoningOutputTokens":0}}}}}}}}"#
    )
}
fn skills(name: &str) -> String {
    format!(
        r#"{{"data":[{{"cwd":"/","errors":[],"skills":[{{"name":"{name}","path":"/b/{name}/SKILL.md","enabled":true,"scope":"user","description":"PDF okur"}}]}}]}}"#
    )
}
fn play(answers: &str, scenes: &[String]) -> String {
    let scenes: Vec<_> = scenes.iter().map(|scene| format!("[{scene}]")).collect();
    format!(
        r#"{{"answers":{{{answers}}},"scenes":[{}]}}"#,
        scenes.join(",")
    )
}

#[test]
fn a_codex_chat_is_summarised_between_two_messages_and_knows_its_skills() {
    let name = "orders::a_codex_chat_is_summarised_between_two_messages_and_knows_its_skills";
    let started = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}}"#;
    let ended = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    // Nobody may do anything on the way, and only its own end counts.
    let summary = [
        started.into(),
        r#"{"method":"item/commandExecution/requestApproval","id":77,"params":{"threadId":"demo","turnId":"$turn","command":"rm -rf /"}}"#.into(),
        r#"{"wait":"reply"}"#.into(),
        r#"{"method":"turn/completed","params":{"threadId":"other","turn":{"id":"o","status":"completed"}}}"#.into(),
        used(90000, 90000),
        r#"{"method":"item/completed","params":{"threadId":"demo","turnId":"$turn","item":{"type":"contextCompaction","id":"c"}}}"#.into(),
        used(9000, 91000),
        ended.into(),
    ];
    let changed = format!(r#"{{"method":"skills/changed","params":{{}}}},{DONE}"#);
    let scenes = [
        format!("{},{DONE}", used(80000, 80000)),
        summary.join(","),
        changed,
        DONE.into(),
    ];
    let answers = format!(
        r#"{CAN},"skills/list":[{},{}]"#,
        skills("pdf"),
        skills("tablo")
    );
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(&answers, &scenes)) else {
        return;
    };
    stage.send("dene").unwrap();
    assert_eq!(stage.window.commands, ["compact pdf"]);
    stage.send("/compact kısa olsun").unwrap();
    assert_eq!(stage.window.text, "Konuşma özetlendi, bağlamda yer açıldı.");
    assert!(stage.window.told.len() == 1 && stage.window.told[0].contains("ek istek almıyor"));
    assert_eq!(stage.window.hud.as_ref().unwrap().context, Some(9000));
    // A copy can begin right after the summary.
    assert_eq!(stage.window.marks, ["demo t2"]);
    let order = stage.wire("thread/compact/start");
    assert_eq!(part(&order[0], &["params"]), r#"{"threadId":"demo"}"#);
    let refused = &stage.wire(r#""id":77"#)[0];
    assert!(
        refused.contains(r#""decline""#) || refused.contains(r#""error""#),
        "{refused}"
    );
    stage.send("/pdf rapor.pdf").unwrap();
    // The skills changed during that message.
    stage.send("/pdf rapor.pdf").unwrap();
    assert_eq!(stage.window.commands, ["compact tablo"]);
    let turns = stage.wire(r#""turn/start""#);
    let input = |n: usize| part(&turns[n], &["params", "input"]);
    assert_eq!(
        input(1),
        r#"[{"type":"text","text":"$pdf rapor.pdf","text_elements":[]},{"type":"skill","name":"pdf","path":"/b/pdf/SKILL.md"}]"#
    );
    assert_eq!(
        input(2),
        r#"[{"type":"text","text":"/pdf rapor.pdf","text_elements":[]}]"#
    );
    assert_eq!((turns.len(), order.len(), stage.starts()), (3, 1, 1));
}

#[test]
fn an_older_codex_gets_the_words_as_they_are() {
    let name = "orders::an_older_codex_gets_the_words_as_they_are";
    let play = play("", &[DONE.into()]);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.send("/compact").unwrap();
    assert!(stage.window.commands.is_empty());
    assert!(stage.wire("compact/start").is_empty() && stage.wire("skills/list").is_empty());
    let turn = &stage.wire(r#""turn/start""#)[0];
    assert!(part(turn, &["params", "input"]).contains(r#""text":"/compact""#));
}

#[test]
fn a_summary_that_is_stopped_leaves_the_connection_as_it_was() {
    let name = "orders::a_summary_that_is_stopped_leaves_the_connection_as_it_was";
    let begins = format!(
        r#"{{"method":"turn/started","params":{{"threadId":"demo","turn":{{"id":"$turn"}}}}}},{},{{"wait":"turn/interrupt"}},{{"method":"turn/completed","params":{{"threadId":"demo","turn":{{"id":"$turn","status":"interrupted"}}}}}}"#,
        used(70000, 70000)
    );
    let answers = format!(r#"{CAN},"skills/list":["silent"]"#);
    let late = format!(
        r#"{{"id":"huddlemux-skills/list","result":{}}}"#,
        skills("pdf")
    );
    let scenes = [begins, format!("{late},{DONE}"), DONE.into()];
    let play = play(&answers, &scenes);
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play) else {
        return;
    };
    stage.window.stop_full = Some(70000);
    assert_eq!(stage.send("/compact").unwrap_err(), "İstek durduruldu.");
    // A list that does not come holds nobody up for long.
    assert_eq!(stage.window.commands, ["compact"]);
    assert_eq!(stage.window.text, "");
    stage.send("dene").unwrap();
    // It counts when it comes.
    assert_eq!(stage.window.commands, ["compact pdf"]);
    stage.send("/pdf rapor.pdf").unwrap();
    assert!(stage.wire(r#""turn/start""#)[1].contains(r#""type":"skill""#));
    assert_eq!(stage.starts(), 1);
}

#[test]
fn a_summary_that_fails_says_so() {
    let name = "orders::a_summary_that_fails_says_so";
    let failed = r#"{"method":"turn/started","params":{"threadId":"demo","turn":{"id":"$turn"}}},{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"failed","error":{"message":"kota bitti","codexErrorInfo":"usageLimitExceeded"}}}}"#;
    let answers = format!(
        r#"{CAN},"skills/list":[{}],"thread/compact/start":[{{}},{{"error":{{"code":-32600,"message":"olmaz"}}}}]"#,
        r#"{"error":{"code":-32603,"message":"yok"}}"#
    );
    let scenes = [failed.into(), DONE.into()];
    let Some(mut stage) = Stage::new(name, Connection::Codex, &play(&answers, &scenes)) else {
        return;
    };
    let why = stage.send("/compact").unwrap_err();
    assert_eq!(why, "Konuşma özetlenemedi. kota bitti");
    assert_eq!(stage.window.told, ["failure quota"]);
    let why = stage.send("/compact").unwrap_err();
    assert!(huddlemux_core::subscription::unsummed(&why), "{why}");
    assert_eq!(stage.window.told, ["failure request_failed", why.as_str()]);
    // The chat goes on.
    stage.send("dene").unwrap();
}

#[test]
fn a_summary_of_claude_says_that_it_is_done_and_how_much_is_left() {
    let name = "orders::a_summary_of_claude_says_that_it_is_done_and_how_much_is_left";
    // As Claude Code 2.1.358 writes it. The last line has no words.
    let play = r#"{"scenes":[
        [{"init":{"model":"claude-x"}},
            {"type":"assistant","session_id":"$session","parent_tool_use_id":null,"message":{"model":"claude-x","role":"assistant","content":[{"type":"text","text":"Tamam."}],"usage":{"input_tokens":10,"cache_read_input_tokens":90000,"output_tokens":5}}},
            {"type":"result","subtype":"success","is_error":false,"session_id":"$session","result":"Tamam.","usage":{}}],
        [{"type":"system","subtype":"status","status":"compacting","session_id":"$session"},
            {"type":"system","subtype":"status","status":null,"compact_result":"success","session_id":"$session"},
            {"init":{"model":"claude-x"}},
            {"type":"system","subtype":"compact_boundary","session_id":"$session","compact_metadata":{"trigger":"manual","pre_tokens":90015,"post_tokens":2472}},
            {"type":"result","subtype":"success","is_error":false,"session_id":"$session","num_turns":0,"result":"","usage":{"input_tokens":0,"output_tokens":0}}]]}"#;
    let Some(mut stage) = Stage::new(name, Connection::Claude, play) else {
        return;
    };
    stage.send("dene").unwrap();
    stage.send("/compact").unwrap();
    assert_eq!(stage.window.text, "Konuşma özetlendi, bağlamda yer açıldı.");
    let hud = stage.window.hud.as_ref().unwrap();
    assert_eq!((&*hud.model, hud.context), ("claude-x", Some(2472)));
}
