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
