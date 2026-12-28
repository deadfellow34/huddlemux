use super::*;
use crate::json::parse;

fn codex(p: &mut Progress, method: &str, json: &str) -> bool {
    let before = p.events;
    p.codex(method, &parse(json.as_bytes()).unwrap());
    p.events != before
}
fn claude(p: &mut Progress, json: &str) -> bool {
    let before = p.events;
    p.claude(&parse(json.as_bytes()).unwrap());
    p.events != before
}

/// Command output and reasoning at Detail::Low change nothing shown, but
/// they are provider events; rate limit lines are not.
#[test]
fn quiet_turn_lines_still_count_as_events() {
    let mut p = Progress::new(Detail::Low);
    assert!(codex(
        &mut p,
        "item/started",
        r#"{"item":{"id":"x","type":"commandExecution","command":"cargo test"}}"#
    ));
    let active = p.active.len();
    assert!(codex(
        &mut p,
        "item/commandExecution/outputDelta",
        r#"{"itemId":"x","delta":"running 12 tests"}"#
    ));
    assert!(codex(
        &mut p,
        "item/reasoning/summaryTextDelta",
        r#"{"itemId":"r","summaryIndex":0,"delta":"Gizli kalır"}"#
    ));
    assert!(codex(&mut p, "item/plan/delta", r#"{"delta":"Plan"}"#));
    // Nothing a snapshot carries changed beyond the first reasoning line.
    assert!(p.summary.is_empty() && p.note.is_empty());
    assert_eq!((p.phase.as_str(), p.active.len()), ("Düşünüyor", active));
    assert!(claude(
        &mut p,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"x"}}}"#
    ));
    assert!(claude(
        &mut p,
        r#"{"type":"tool_progress","tool_use_id":"x","tool_name":"Bash","elapsed_time_seconds":31}"#
    ));
    assert!(!claude(
        &mut p,
        r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#
    ));
    let before = p.events;
    p.thinking();
    assert_ne!(p.events, before, "ACP thought chunks");
}

/// The lines of a recorded turn whose connection broke while a call was being written.
#[test]
fn a_call_of_claude_that_broke_off_no_longer_counts_as_running() {
    let mut p = Progress::new(Detail::Medium);
    let event = |p: &mut Progress, event: &str| {
        claude(p, &format!(r#"{{"type":"stream_event","event":{event}}}"#));
    };
    let call = |id: &str| {
        format!(
            r#"{{"type":"content_block_start","index":1,"content_block":{{"type":"tool_use","id":"{id}","name":"Bash","input":{{}}}}}}"#
        )
    };
    let start = |id: &str| {
        format!(
            r#"{{"type":"message_start","message":{{"id":"{id}","model":"claude-haiku-5-5"}}}}"#
        )
    };
    let stop = r#"{"type":"message_stop"}"#;
    event(&mut p, &start("m1"));
    event(&mut p, &call("yarim"));
    assert_eq!((p.active.len(), p.tools), (1, 1));
    event(&mut p, stop);
    assert_eq!((p.active.len(), p.tools), (0, 0));
    assert_eq!(p.phase, "Yanıt bekleniyor");
    // The next try begins without an end of the one before.
    event(&mut p, &call("yine"));
    event(&mut p, &start("m2"));
    assert!(p.active.is_empty());
    // A whole call runs on after its message, until its result is there.
    event(&mut p, &call("tam"));
    event(&mut p, r#"{"type":"content_block_stop","index":1}"#);
    event(&mut p, stop);
    event(&mut p, &start("m3"));
    assert_eq!((p.active.len(), p.tools), (1, 1));
    claude(
        &mut p,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tam","content":"bir"}]}}"#,
    );
    assert!(p.active.is_empty() && p.finished.len() == 1);
}

/// Codex tries again for as long as there is no network, which can take hours.
#[test]
fn a_lost_connection_of_codex_is_named_until_it_goes_on() {
    let mut p = Progress::new(Detail::Medium);
    let writes = r#"{"item":{"type":"agentMessage","id":"m"}}"#;
    let lost = |again: bool| {
        format!(
            r#"{{"error":{{"message":"Reconnecting... waiting for network"}},"willRetry":{again}}}"#
        )
    };
    codex(&mut p, "item/started", writes);
    assert!(codex(&mut p, "error", &lost(true)));
    assert_eq!(p.phase, RECONNECTS);
    codex(&mut p, "item/started", writes);
    assert_eq!(p.phase, "Yanıt yazılıyor");
    // The end of the turn says why it failed for good.
    codex(&mut p, "error", &lost(false));
    assert_eq!(p.phase, "Yanıt yazılıyor");
}

/// Its tool `sleep` may take hours without a line, which is no silence to give up on.
#[test]
fn codex_that_sleeps_on_purpose_waits_and_is_not_given_up() {
    let mut p = Progress::new(Detail::Medium);
    let sleep = r#"{"item":{"type":"sleep","id":"s","durationMs":7200000}}"#;
    codex(&mut p, "item/started", sleep);
    assert_eq!((p.phase.as_str(), p.active.len()), ("Bekliyor", 1));
    codex(&mut p, "item/completed", sleep);
    assert_eq!((p.phase.as_str(), p.active.len()), ("Yanıt bekleniyor", 0));
}

/// Claude Code tries again up to ten times, which takes minutes. Nothing else comes meanwhile.
#[test]
fn claude_says_why_it_waits_until_the_answer_begins() {
    let mut p = Progress::new(Detail::Medium);
    for (status, says) in [
        ("529", "Claude sunucusu yanıt veremiyor, yeniden deneniyor"),
        ("null", "Claude bağlantısı koptu, yeniden deneniyor"),
        ("401", "Claude oturumu doğrulanamadı, yeniden deneniyor"),
    ] {
        let line = format!(
            r#"{{"type":"system","subtype":"api_retry","attempt":1,"max_retries":10,"retry_delay_ms":563,"error_status":{status}}}"#
        );
        assert!(claude(&mut p, &line));
        assert_eq!(p.phase, says);
        let begins = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#;
        claude(&mut p, begins);
        assert_eq!(p.phase, "Yanıt yazılıyor");
    }
}
