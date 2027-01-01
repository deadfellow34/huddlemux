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
        ("429", "Claude istek sınırına takıldı, yeniden deneniyor"),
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

/// Such a wait takes hours. Nobody should take it for a chat that hangs.
#[test]
fn claude_says_until_when_it_waits_for_the_usage_limit() {
    let now = crate::time::now();
    let soon = now + 3 * 86_400;
    let (_, month, day) = crate::time::civil(crate::time::day(soon));
    let waits = format!(
        "Claude kullanım sınırının yenilenmesini bekliyor: {day:02}.{month:02} {}",
        crate::time::clock(soon)
    );
    for (at, says) in [
        (soon, waits.as_str()),
        (now - 60, "Claude istek sınırına takıldı, yeniden deneniyor"),
    ] {
        for limit in [
            format!(r#""resets_at":{at}"#),
            format!(r#""wait":{{"rate_limit_type":"five_hour","resets_at":{at}}}"#),
        ] {
            let mut p = Progress::new(Detail::Medium);
            let line = format!(
                r#"{{"type":"system","subtype":"api_retry","attempt":1,"error_status":429,{limit}}}"#
            );
            assert!(claude(&mut p, &line));
            assert_eq!(p.phase, says, "{line}");
        }
    }
    let noon = crate::time::parse("2026-12-24T12:00:00Z").unwrap();
    assert_eq!(until(noon + 60, noon), crate::time::clock(noon + 60));
}

/// The lines of a block of thought, with what Claude Code says about it.
fn thought(p: &mut Progress, message: &str, i: u8, text: &str, more: &str) -> Vec<String> {
    let event = |event: &str| format!(r#"{{"type":"stream_event","event":{event}}}"#);
    let start = event(&format!(
        r#"{{"type":"message_start","message":{{"id":"{message}","model":"claude-opus-5-6"}}}}"#
    ));
    let lines = [
        event(&format!(
            r#"{{"type":"content_block_start","index":{i},"content_block":{{"type":"thinking","thinking":""}}}}"#
        )),
        event(&format!(
            r#"{{"type":"content_block_delta","index":{i},"delta":{{"type":"thinking_delta","thinking":"{text}\n\n"}}}}"#
        )),
        format!(
            r#"{{"type":"assistant"{more},"message":{{"id":"{message}","model":"claude-opus-5-6","content":[{{"type":"thinking","thinking":"{text}\n\n"}}]}}}}"#
        ),
        event(&format!(r#"{{"type":"content_block_stop","index":{i}}}"#)),
    ];
    let start = (i == 0).then_some(start);
    let shown = |line: String| {
        claude(p, &line);
        p.summary.clone()
    };
    start.into_iter().chain(lines).map(shown).collect()
}
const TOLD: &str = r#","narration_block_indexes":[0]"#;

#[test]
fn full_thoughts_never_become_summaries() {
    let mut p = Progress::new(Detail::Medium);
    for line in [
        r#"{"type":"stream_event","thinking_display":"full","event":{"type":"message_start","message":{"id":"x","model":"claude-opus-5-6"}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"hidden"}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hidden"}}}"#,
        r#"{"type":"assistant","message":{"id":"x","model":"claude-opus-5-6","content":[{"type":"thinking","thinking":"hidden"}]}}"#,
    ] {
        claude(&mut p, line);
        assert!(p.summary.is_empty());
    }
    thought(&mut p, "b", 0, "Plan", "");
    assert_eq!(p.summary.trim(), "Plan");
    claude(
        &mut p,
        r#"{"type":"assistant","thinking_display":"full","message":{"id":"b","content":[]}}"#,
    );
    assert!(p.summary.trim().is_empty());
}

/// What Claude tells the user in front of a call comes in the block of a thought.
#[test]
fn words_for_the_user_never_stand_among_the_thoughts() {
    // An older Claude Code does not say so.
    for more in [TOLD, ""] {
        let mut p = Progress::new(Detail::Medium);
        thought(&mut p, "a", 0, "Plan", "");
        assert_eq!(p.phase, "Düşünüyor");
        let shown = thought(&mut p, "a", 1, "Üç uç daha var.", more);
        assert!(shown.iter().all(|s| s == "Plan\n\n"), "{shown:?}");
        assert_eq!(p.phase, "Yanıt yazılıyor");
        thought(&mut p, "b", 0, "Sonra", "");
        assert_eq!(p.summary, "Plan\n\nSonra\n\n");
    }
}
/// The first block of a message looks like a thought until it is whole.
#[test]
fn words_that_were_shown_as_a_thought_are_taken_back() {
    let end = |p: &Progress| p.summary_cut + p.summary.len();
    for before in ["", "Önce", &"uzun bir düşünce ".repeat(400)] {
        let mut p = Progress::new(Detail::Medium);
        if !before.is_empty() {
            thought(&mut p, "a", 0, before, "");
        }
        let (kept, at) = (p.summary.clone(), end(&p));
        let shown = thought(&mut p, "b", 0, "Üç uç daha var.", TOLD);
        assert!(shown[2].ends_with("Üç uç daha var.\n\n"));
        assert_eq!((&p.summary, end(&p)), (&kept, at));
        assert_eq!(p.phase, "Yanıt yazılıyor");
        // The same message can think right behind it, and so can the next one.
        thought(&mut p, "b", 1, "Sonra", "");
        thought(&mut p, "c", 0, "Son", "");
        let gap = if before.is_empty() { "" } else { "\n\n" };
        assert!(p.summary.ends_with(&format!("{gap}Sonra\n\nSon\n\n")));
        assert!(!p.summary.contains("\n\n\n"));
    }
}
/// Nothing of it was shown, so there is nothing to take back.
#[test]
fn words_that_come_only_as_a_whole_leave_the_thoughts_alone() {
    let mut p = Progress::new(Detail::Medium);
    thought(&mut p, "a", 0, "Plan", "");
    let line = format!(
        r#"{{"type":"assistant"{TOLD},"message":{{"id":"a","model":"claude-opus-5-6","content":[{{"type":"thinking","thinking":"Üç uç daha var."}}]}}}}"#
    );
    claude(&mut p, &line);
    assert_eq!(p.summary, "Plan\n\n");
    // A block without a letter before it is whole.
    for line in [
        r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"b","model":"claude-opus-5-6"}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}}"#,
        &line.replace(r#""id":"a""#, r#""id":"b""#),
    ] {
        claude(&mut p, line);
        assert_eq!(p.summary, "Plan\n\n");
    }
    let mut p = Progress::new(Detail::Low);
    thought(&mut p, "a", 0, "Üç uç daha var.", TOLD);
    assert_eq!(p.summary, "");
    // Nobody can tell two messages without a name apart.
    let mut p = Progress::new(Detail::Medium);
    thought(&mut p, "", 0, "Plan", "");
    thought(&mut p, "", 0, "Üç uç daha var.", TOLD);
    assert!(p.summary.starts_with("Plan"));
}
