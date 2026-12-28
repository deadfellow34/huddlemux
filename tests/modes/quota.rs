//! A message that meets a used-up quota of Claude: the window hears why it failed and
//! when the quota is there again, which is what "Yenilenince gönder" needs.
use super::*;

const RENEWED: i64 = 4_102_444_800;

fn event(status: &str) -> String {
    format!(
        r#"{{"type":"rate_limit_event","session_id":"$session","rate_limit_info":{{"status":"{status}","rateLimitType":"five_hour","resetsAt":{RENEWED}}}}}"#
    )
}
fn failed(words: &str) -> String {
    format!(
        r#"{{"type":"result","subtype":"success","is_error":true,"session_id":"$session","result":"{words}"}}"#
    )
}

/// What Claude Code 2.1.358 writes when a request fails: a message of its own, then the end.
fn refused(status: u16, class: &str, named: &str, words: &str) -> String {
    format!(
        r#"{{"type":"assistant","session_id":"$session","parent_tool_use_id":null,"error":"{named}","message":{{"model":"<synthetic>","role":"assistant","content":[{{"type":"text","text":"{words}"}}],"usage":{{"input_tokens":0,"output_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}}}},{{"type":"result","subtype":"success","is_error":true,"session_id":"$session","terminal_reason":"api_error","stop_reason":"stop_sequence","api_error_status":{status},"api_error_type":"{class}","result":"{words}","usage":{{"input_tokens":0,"output_tokens":0}},"modelUsage":{{}}}}"#
    )
}

#[test]
fn a_turn_that_fails_in_the_middle_says_why_and_keeps_model_and_context() {
    let name = "quota::a_turn_that_fails_in_the_middle_says_why_and_keeps_model_and_context";
    let answer = r#"{"type":"assistant","session_id":"$session","parent_tool_use_id":null,"message":{"model":"claude-x","role":"assistant","content":[{"type":"text","text":"Bakıyorum."}],"usage":{"input_tokens":10,"cache_read_input_tokens":90000,"output_tokens":5}}}"#;
    let init = r#"{"init":{"model":"claude-x"}}"#;
    let scene = |end: String| format!("[{init},{answer},{end}]");
    let scenes = [
        scene(refused(
            429,
            "rate_limit_error",
            "rate_limit",
            "You've hit your limit · resets 3pm",
        )),
        scene(refused(
            401,
            "authentication_error",
            "authentication_failed",
            "Failed to authenticate. API Error: 401",
        )),
        scene(refused(
            529,
            "overloaded_error",
            "server_error",
            "API Error: 529 Overloaded",
        )),
    ];
    let play = format!(r#"{{"scenes":[{}]}}"#, scenes.join(","));
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    for code in ["quota", "login_required", "server_busy"] {
        assert!(stage.send("dene").is_err());
        assert_eq!(stage.window.told, [format!("failure {code}")]);
        let hud = stage.window.hud.as_ref().unwrap();
        assert_eq!((&*hud.model, hud.context), ("claude-x", Some(90_010)));
    }
}

#[test]
fn a_used_up_quota_is_told_with_its_renewal() {
    let name = "quota::a_used_up_quota_is_told_with_its_renewal";
    let scene = |lines: &[String]| {
        let init = r#"{"init":{"model":"claude-x"}}"#;
        format!("[{init},{}]", lines.join(","))
    };
    let scenes = [
        scene(&[event("rejected"), failed("Bilinmeyen sözler")]),
        // Nothing has changed since then, so only the words say it.
        scene(&[failed("You've hit your limit · resets 3pm")]),
        scene(&[event("allowed"), failed("API Error: 500")]),
    ];
    let play = format!(r#"{{"scenes":[{}]}}"#, scenes.join(","));
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    assert!(stage.send("dene").is_err());
    assert_eq!(stage.window.told, ["failure quota"]);
    let limits = &stage.window.hud.as_ref().unwrap().limits;
    let window = &limits[0].windows[0];
    assert_eq!((window.remaining, window.reset), (Some(0.), Some(RENEWED)));
    assert!(stage.send("yeniden").is_err());
    assert_eq!(stage.window.told, ["failure quota"]);
    assert!(stage.send("yeniden").is_err());
    assert_eq!(stage.window.told, ["failure request_failed"]);
}
