//! A page can end between any two records of one step. The step still stands on
//! one page, and on no other.
use super::super::super::tests::{Log, chat};
use super::*;

const WINDOW: usize = crate::archive::WINDOW as usize;
const ENDED: &str = r#""Process exited with code 0\nOutput:\na.rs""#;
const GOES: &str = r#""Process running with session ID 7\nOutput:\n""#;

/// A log whose pages are these, each with a message of its own. What fills them
/// is no JSON, so it says nothing.
fn log(pages: &[&[String]]) -> Log {
    let mut text = String::new();
    for (n, page) in pages.iter().enumerate() {
        let rows = [page, &[says(&format!("Yanıt {n}"))][..]]
            .concat()
            .join("\n")
            + "\n";
        text += &rows;
        if n > 0 {
            text += &("x".repeat(WINDOW - rows.len() - 2) + "\n")
        }
    }
    Log::new(&text)
}
/// The steps, thoughts and remarks of every page.
fn told_by(log: &Log) -> Vec<Vec<String>> {
    let spoken = |line: &String| line.starts_with("yanıt ") || line.starts_with("soru ");
    let lines = |page: Vec<Entry>| told(&page).into_iter().filter(|l| !spoken(l)).collect();
    let pages = log.pages(&chat(Connection::Codex));
    pages.into_iter().map(lines).collect()
}
fn head(mode: &str) -> String {
    row(
        "session_meta",
        &format!(r#"{{"id":"a","history_mode":"{mode}"}}"#),
    )
}
fn run(id: &str) -> String {
    call(id, "exec_command", r#"{"cmd":"ls"}"#)
}
fn poll(id: &str) -> String {
    call(id, "write_stdin", r#"{"session_id":7}"#)
}
const RAN: &str = r#""command":["bash","-lc","ls"],"aggregated_output":"a.rs","exit_code":0,"status":"completed"}"#;
const SEARCH: &str = r#""action":{"type":"search","query":"rust"}}"#;

/// Every border in the records of one step, near the start of the log and far
/// from it.
fn check(mode: &str, cases: &[(Vec<String>, &[&str])]) {
    for (records, expected) in cases {
        for border in 0..=records.len() {
            let (first, second) = records.split_at(border);
            let begun = [&[head(mode)][..], first].concat();
            for pages in [&[&begun, second][..], &[&[head(mode)], first, second]] {
                let told = told_by(&log(pages));
                assert_eq!(told.len(), pages.len());
                assert_eq!(&told.concat(), expected, "{border} in {records:#?}");
            }
        }
    }
}

#[test]
fn a_border_takes_nothing_from_a_log_of_calls_and_events() {
    let end = |id: &str| {
        event(&format!(
            r#"{{"type":"exec_command_end","call_id":"{id}",{RAN}"#
        ))
    };
    let found = event(&format!(
        r#"{{"type":"web_search_end","call_id":"w","query":"rust",{SEARCH}"#
    ));
    let search = record(&format!(r#"{{"type":"web_search_call",{SEARCH}"#));
    let ran: &[&str] = &["Komut Tamamlandı 0: ls → a.rs"];
    let searched: &[&str] = &["Arama Tamamlandı: rust → "];
    check(
        "legacy",
        &[
            (vec![run("call_1"), output("call_1", ENDED)], ran),
            (
                vec![run("call_1"), end("call_1"), output("call_1", ENDED)],
                ran,
            ),
            (
                vec![run("call_1"), output("call_1", ENDED), end("call_1")],
                ran,
            ),
            (
                vec![
                    run("call_1"),
                    output("call_1", GOES),
                    poll("call_2"),
                    output("call_2", ENDED),
                ],
                ran,
            ),
            (
                vec![
                    run("call_1"),
                    output("call_1", GOES),
                    poll("call_2"),
                    end("call_1"),
                    output("call_2", ENDED),
                ],
                ran,
            ),
            (vec![search.clone(), found.clone()], searched),
            (vec![found, search], searched),
            (
                vec![
                    event(r#"{"type":"agent_reasoning","text":"Bir"}"#),
                    event(r#"{"type":"agent_reasoning","text":"İki"}"#),
                    record(r#"{"type":"reasoning","summary":[{"text":"Bir"},{"text":"İki"}]}"#),
                ],
                &["düşünce Bir", "düşünce İki"],
            ),
        ],
    )
}

#[test]
fn a_border_takes_nothing_from_a_log_of_items() {
    let ran = |id: &str| item(&format!(r#"{{"type":"CommandExecution","id":"{id}",{RAN}"#));
    let found = item(&format!(
        r#"{{"type":"WebSearch","id":"w","query":"rust",{SEARCH}"#
    ));
    let named = record(&format!(r#"{{"type":"web_search_call","id":"w",{SEARCH}"#));
    let search = record(&format!(r#"{{"type":"web_search_call",{SEARCH}"#));
    let open = call("call_1", "aç", "{}");
    let opened = item(
        r#"{"type":"DynamicToolCall","id":"call_1","tool":"aç","content_items":[{"type":"inputText","text":"tamam"}],"status":"completed"}"#,
    );
    let command: &[&str] = &["Komut Tamamlandı 0: ls → a.rs"];
    let searched: &[&str] = &["Arama Tamamlandı: rust → "];
    let tool: &[&str] = &["Araç Tamamlandı: aç → tamam"];
    check(
        "paginated",
        &[
            (
                vec![run("call_1"), ran("call_1"), output("call_1", ENDED)],
                command,
            ),
            (
                vec![run("call_1"), output("call_1", ENDED), ran("call_1")],
                command,
            ),
            (
                vec![
                    run("call_1"),
                    output("call_1", GOES),
                    poll("call_2"),
                    ran("call_1"),
                    output("call_2", ENDED),
                ],
                command,
            ),
            (
                vec![
                    custom("s", "exec", "betik"),
                    ran("exec-1"),
                    output("s", r#""-""#),
                ],
                command,
            ),
            (
                vec![open.clone(), opened.clone(), output("call_1", r#""tamam""#)],
                tool,
            ),
            (vec![open, output("call_1", r#""tamam""#), opened], tool),
            (vec![search.clone(), found.clone()], searched),
            (vec![found.clone(), search], searched),
            (vec![named.clone(), found.clone()], searched),
            (vec![found, named], searched),
            (
                vec![
                    record(r#"{"type":"image_generation_call","id":"g","revised_prompt":"Kedi"}"#),
                    item(r#"{"type":"ImageGeneration","id":"g","revised_prompt":"Kedi"}"#),
                ],
                &["Görsel oluşturma Tamamlandı: Kedi → "],
            ),
            (
                vec![
                    item(r#"{"type":"Reasoning","id":"r","summary_text":["Bir"]}"#),
                    record(r#"{"type":"reasoning","id":"r","summary":[{"text":"Bir"}]}"#),
                    event(r#"{"type":"agent_message","phase":"commentary","message":"İki"}"#),
                    item(
                        r#"{"type":"AgentMessage","id":"m","phase":"commentary","content":[{"text":"İki"}]}"#,
                    ),
                ],
                &["düşünce Bir", "not İki"],
            ),
        ],
    )
}

#[test]
fn a_step_that_ends_pages_later_is_told_once() {
    let step = |calls: String, end: String| {
        let asked = [head("paginated"), calls];
        told_by(&log(&[&asked, &[], &[end]]))
    };
    let far = |id: &str, calls: String, done: &str| step(calls, item(&done.replace("ID", id)));
    let ls = format!(r#"{{"type":"CommandExecution","id":"ID",{RAN}"#);
    let patch = "*** Begin Patch\n*** Add File: a.rs\n+a\n*** End Patch";
    let added = r#"{"type":"FileChange","id":"ID","changes":{"/proje/a.rs":{"type":"add","content":"a\n"}},"status":"completed"}"#;
    let asked = r#"{"type":"McpToolCall","id":"ID","server":"s","tool":"t","arguments":{},"status":"completed"}"#;
    let mcp = |id: &str| call(id, "mcp__s__t", "{}");
    for (calls, done, line) in [
        (run("call_1"), ls.as_str(), "Komut Tamamlandı 0: ls → a.rs"),
        (
            custom("call_1", "apply_patch", patch),
            added,
            "Dosya değişikliği Tamamlandı: /proje/a.rs → ",
        ),
        (mcp("call_1"), asked, "MCP Tamamlandı: s · t → "),
        (
            call("call_1", "view_image", r#"{"path":"a.png"}"#),
            r#"{"type":"ImageView","id":"ID","path":"a.png"}"#,
            "Görsel inceleme Tamamlandı: a.png → ",
        ),
    ] {
        assert_eq!(far("call_1", calls, done), [vec![line], vec![], vec![]]);
    }
    // Where all of the log before it was read, there is no older page to stand on.
    let first = told_by(&log(&[
        &[head("paginated")],
        &[item(&ls.replace("ID", "call_1"))],
    ]));
    assert_eq!(first, [vec![], vec!["Komut Tamamlandı 0: ls → a.rs"]]);
    // A log with items does not show the raw call of a client's tool.
    let open = r#"{"type":"DynamicToolCall","id":"ID","tool":"aç","status":"completed"}"#;
    let line = "Araç Tamamlandı: aç → ";
    let opened = far("call_1", call("call_1", "aç", "{}"), open);
    assert_eq!(opened, [vec![], vec![], vec![line]]);
    // What a script ran has no call of its own.
    let script = far("exec-1", custom("call_1", "exec", "betik"), &ls);
    let line = "Komut Tamamlandı 0: ls → a.rs";
    assert_eq!(script, [vec![], vec![], vec![line]]);
    // Events of an older log can end any call.
    let by_event = |call: String, end: &str| {
        let asked = [head("legacy"), call];
        told_by(&log(&[&asked, &[], &[event(end)]]))
    };
    let end = r#"{"type":"mcp_tool_call_end","call_id":"call_1","invocation":{"server":"s","tool":"t"},"result":{"Ok":{"content":[]}}}"#;
    let line = "MCP Tamamlandı: s · t → ";
    assert_eq!(by_event(mcp("call_1"), end), [vec![line], vec![], vec![]]);
    let end =
        r#"{"type":"dynamic_tool_call_response","call_id":"call_1","tool":"aç","success":true}"#;
    let line = "Araç Tamamlandı: aç → ";
    let opened = by_event(call("call_1", "aç", "{}"), end);
    assert_eq!(opened, [vec![line], vec![], vec![]]);
}
