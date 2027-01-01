use super::super::{
    Entry,
    tests::{steps, told, whole},
};
use super::*;
use crate::{
    connection::Connection,
    json::{parse, quote},
};

fn read(lines: &[String]) -> Vec<Entry> {
    whole(Connection::Claude, &lines.join("\n"))
}
fn user(text: &str) -> String {
    format!(
        r#"{{"type":"user","message":{{"role":"user","content":{}}},"timestamp":"2026-12-20T07:40:00.000Z"}}"#,
        quote(text)
    )
}
/// A record of the answer. Claude Code writes one for each block.
fn block(block: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-12-20T07:41:00.000Z","message":{{"id":"msg","model":"claude-opus-4-6","role":"assistant","content":[{block}]}}}}"#
    )
}
fn says(text: &str) -> String {
    block(&format!(r#"{{"type":"text","text":{}}}"#, quote(text)))
}
fn thinks(text: &str) -> String {
    block(&format!(
        r#"{{"type":"thinking","thinking":{},"signature":"imza"}}"#,
        quote(text)
    ))
}
fn call(id: &str, name: &str, input: &str) -> String {
    block(&format!(
        r#"{{"type":"tool_use","id":"{id}","name":"{name}","input":{input}}}"#
    ))
}
fn result(id: &str, content: &str, error: bool, details: &str) -> String {
    format!(
        r#"{{"type":"user","timestamp":"2026-12-20T07:42:00.000Z","toolUseResult":{details},"message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","is_error":{error},"content":{content}}}]}}}}"#
    )
}
/// The row with one more field at its top level.
fn with(row: String, field: &str) -> String {
    row.replacen('{', &format!("{{{field},"), 1)
}

#[test]
fn a_turn_comes_back_in_the_order_of_the_log() {
    let log = read(&[
        user("Testleri çalıştır"),
        thinks("**Plan**\n\nÖnce testlere bakıyorum."),
        says("Testleri çalıştırıyorum."),
        call("a", "Bash", r#"{"command":"cargo test"}"#),
        call("b", "Read", r#"{"file_path":"/proje/src/a.rs"}"#),
        result("b", r#""1→x""#, false, r#"{"file":{"content":"x"}}"#),
        says("Okudum."),
        result(
            "a",
            r#""Exit code 101\nhata""#,
            true,
            r#""Error: Exit code 101""#,
        ),
        call("c", "mcp__depo__ara", r#"{"soru":"ı"}"#),
        result("c", r#"[{"type":"text","text":"Bulundu"}]"#, false, "null"),
        says("Bir test kırık."),
    ]);
    assert_eq!(
        told(&log),
        [
            "soru Testleri çalıştır",
            "düşünce **Plan**\n\nÖnce testlere bakıyorum.",
            "yanıt Testleri çalıştırıyorum.",
            // Both results stand at the place of their calls.
            "Bash Hata 101: cargo test → hata",
            "Read Tamamlandı: /proje/src/a.rs → x",
            "yanıt Okudum.",
            "MCP Tamamlandı: depo · ara / {\"soru\":\"ı\"} → Bulundu",
            "yanıt Bir test kırık.",
        ]
    );
    let at = |s: &str| crate::time::parse(s);
    assert_eq!(log[0].at, at("2026-12-20T07:40:00Z"));
    assert_eq!(log[3].at, at("2026-12-20T07:41:00Z"));
    assert!(log[0].user && log[1..].iter().all(|e| !e.user));
}

/// Most of what Claude says while it works stands in the block of a thought.
#[test]
fn what_was_told_in_the_block_of_a_thought_is_an_answer() {
    let log = read(&[
        user("Diğerlerini de bul"),
        with(
            thinks("Plan"),
            r#""apiBlockIndex":0,"thinkingDurationMs":1933"#,
        ),
        with(
            thinks("Üç uç daha var.\n\n"),
            r#""staysIfReplyIsCut":true,"apiBlockIndex":1,"thinkingDurationMs":1"#,
        ),
        call("a", "Bash", r#"{"command":"ls"}"#),
        result("a", r#""x""#, false, "null"),
        // An older Claude Code does not mark it.
        with(
            thinks("Ekledim, deniyorum."),
            r#""apiBlockIndex":1,"thinkingDurationMs":2"#,
        ),
        says("Bitti."),
    ]);
    assert_eq!(
        told(&log),
        [
            "soru Diğerlerini de bul",
            "düşünce Plan",
            "yanıt Üç uç daha var.",
            "Bash Tamamlandı: ls → x",
            "yanıt Ekledim, deniyorum.",
            "yanıt Bitti.",
        ]
    );
}

#[test]
fn a_step_is_the_one_the_running_turn_showed() {
    let edit = r#"{"filePath":"/proje/src/a.rs","oldString":"a","newString":"b","structuredPatch":[{"oldStart":3,"oldLines":2,"newStart":3,"newLines":2,"lines":[" x","-a","+\tb"]}]}"#;
    let new = r#"{"type":"create","filePath":"/proje/yeni.md","content":"bir\niki\n","structuredPatch":[]}"#;
    let shell = r#"{"stdout":"çıktı","stderr":"uyarı","interrupted":false,"isImage":false}"#;
    for (name, input, content, error, details) in [
        (
            "Edit",
            r#"{"file_path":"/proje/src/a.rs"}"#,
            r#""Oldu""#,
            false,
            edit,
        ),
        (
            "Write",
            r#"{"file_path":"/proje/yeni.md"}"#,
            r#""Oldu""#,
            false,
            new,
        ),
        (
            "Bash",
            r#"{"command":"ls"}"#,
            r#""çıktı\nuyarı""#,
            false,
            shell,
        ),
        (
            "Bash",
            r#"{"command":"cargo test"}"#,
            r#""Exit code 2\nhata""#,
            true,
            r#""Error: Exit code 2""#,
        ),
        ("Glob", r#"{"pattern":"*.rs"}"#, r#""a.rs""#, false, "{}"),
        (
            "Skill",
            r#"{"skill":"özet"}"#,
            r#""Yüklendi""#,
            false,
            "null",
        ),
        (
            "AskUserQuestion",
            r#"{"questions":[{"question":"Hangisi?"}]}"#,
            r#""İlki""#,
            false,
            "{}",
        ),
    ] {
        let lines = [call("t", name, input), result("t", content, error, details)];
        // The window joins the two events of a running turn the same way.
        let mut live = Steps::default();
        let mut shown = Tool::default();
        for line in &lines {
            let line = line.replace("toolUseResult", "tool_use_result");
            let v = parse(line.as_bytes()).unwrap();
            let part = &v["message"]["content"].items()[0];
            let tool = live.part(Path::new("/proje"), &v, part).unwrap();
            for (old, new) in [
                (&mut shown.id, tool.id),
                (&mut shown.kind, tool.kind),
                (&mut shown.name, tool.name),
                (&mut shown.detail, tool.detail),
                (&mut shown.input, tool.input),
                (&mut shown.output, tool.output),
                (&mut shown.patch, tool.patch),
                (&mut shown.status, tool.status),
            ] {
                if !new.is_empty() {
                    *old = new
                }
            }
            shown.exit = tool.exit.or(shown.exit);
        }
        assert_eq!(steps(read(&lines)), [shown], "{name}");
    }
    let patch = |name, details| {
        let lines = [call("t", name, "{}"), result("t", "[]", false, details)];
        steps(read(&lines)).remove(0).patch
    };
    assert_eq!(
        patch("Edit", edit),
        "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -3,2 +3,2 @@\n x\n-a\n+\tb"
    );
    assert_eq!(
        patch("Write", new),
        "--- /dev/null\n+++ b/yeni.md\n@@ -0,0 +1,2 @@\n+bir\n+iki"
    );
}

#[test]
fn a_call_that_was_cut_off_is_stopped() {
    let log = read(&[
        user("Dene"),
        call("a", "Bash", r#"{"command":"sleep 100"}"#),
        user("[Request interrupted by user for tool use]"),
        user("Vazgeçtim"),
        // An answer without its call belongs to no step.
        result("yok", r#""x""#, false, "null"),
        // And a second one changes nothing.
        call("b", "Bash", r#"{"command":"ls"}"#),
        result("b", r#""ilk""#, false, "null"),
        result("b", r#""ikinci""#, true, "null"),
        call("b", "Bash", r#"{"command":"rm"}"#),
    ]);
    assert_eq!(
        told(&log),
        [
            "soru Dene",
            "Bash Durduruldu: sleep 100 → ",
            "durduruldu",
            "soru Vazgeçtim",
            "Bash Tamamlandı: ls → ilk",
        ]
    );
}

#[test]
fn what_the_user_did_not_write_is_no_question() {
    let summary = user("This session is being continued.\n\nÖzet");
    let news = user("<task-notification>bitti</task-notification>");
    let log = read(&[
        user("Soru"),
        with(
            user("<system-reminder>Gizli</system-reminder>"),
            r#""isMeta":true"#,
        ),
        with(summary, r#""isCompactSummary":true"#),
        with(news, r#""origin":{"kind":"task-notification"}"#),
        with(user("Alt görev"), r#""isSidechain":true"#),
        with(says("Alt yanıt"), r#""isSidechain":true"#),
        with(call("a", "Bash", "{}"), r#""isSidechain":true"#),
        with(user("Elle yazdım"), r#""origin":{"kind":"human"}"#),
        r#"{"type":"attachment","message":{"content":"Ek"}}"#.into(),
        r#"{"type":"system","subtype":"compact_boundary","content":"Sıkıştırıldı"}"#.into(),
        // Agents have their own list in the window.
        call("b", "Task", r#"{"prompt":"Araştır"}"#),
        result("b", r#""Bitti""#, false, "null"),
        says("Yanıt"),
    ]);
    assert_eq!(told(&log), ["soru Soru", "soru Elle yazdım", "yanıt Yanıt"]);
}

/// What Claude Code logs of a message that came while it worked.
fn along(prompt: &str, more: &str) -> String {
    format!(
        r#"{{"type":"attachment","timestamp":"2026-12-20T07:41:30.000Z","uuid":"u-7","attachment":{{"type":"queued_command","prompt":{prompt}{more}}}}}"#
    )
}

#[test]
fn a_message_that_came_while_it_worked_is_shown() {
    let human = r#","commandMode":"prompt","origin":{"kind":"human"},"humanTurn":true"#;
    let picture = r#"[{"type":"text","text":"Şuna bak"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}}]"#;
    let log = read(&[
        user("Soru"),
        call("a", "Bash", r#"{"command":"ls"}"#),
        along(r#""Bir de bunu yap""#, human),
        result("a", r#""ilk""#, false, "null"),
        along(picture, human),
        // An older version does not say who wrote it.
        along(r#""Eskiden de vardı""#, r#","commandMode":"prompt""#),
        says("Yanıt"),
    ]);
    assert_eq!(
        told(&log),
        [
            "soru Soru",
            "Bash Tamamlandı: ls → ilk",
            "soru Bir de bunu yap",
            "soru Şuna bak",
            "soru Eskiden de vardı",
            "yanıt Yanıt"
        ]
    );
    // No copy of the chat can end there.
    assert_eq!((log[2].user, &log[2].mark), (true, &None));
    assert_eq!(log[3].pictures, 1);
    // Nobody typed these.
    for (prompt, more) in [
        (
            "\"<task-notification>bitti</task-notification>\"",
            r#","commandMode":"task-notification","origin":{"kind":"task-notification"}"#,
        ),
        (
            "\"<agent-message>merhaba</agent-message>\"",
            r#","commandMode":"prompt","origin":{"kind":"peer"},"isMeta":true"#,
        ),
        (
            "\"Bir ajandan\"",
            r#","commandMode":"prompt","origin":{"kind":"peer"}"#,
        ),
        ("\"<task-notification>eski</task-notification>\"", ""),
    ] {
        assert_eq!(read(&[along(prompt, more)]), [], "{prompt}");
    }
    let other = r#"{"type":"attachment","attachment":{"type":"environment","prompt":"Ek"}}"#;
    assert_eq!(read(&[other.into()]), []);
}

#[test]
fn a_command_shows_the_files_that_it_changed() {
    let details = r#"{"stdout":"tamam","bashEditDiff":{"files":[
        {"filePath":"/proje/a.rs","hunks":[{"oldStart":3,"newStart":3,"lines":[" x","-eski","+yeni"]}]},
        {"filePath":"/proje/b.rs","created":true,"hunks":[{"oldStart":1,"newStart":1,"lines":["+bir"]}]}
    ],"changedFiles":["/proje/a.rs","/proje/b.rs"]}}"#
        .replace('\n', "");
    let log = read(&[
        call("a", "Bash", r#"{"command":"python3 duzelt.py"}"#),
        result("a", r#""tamam""#, false, &details),
    ]);
    let step = steps(log).remove(0);
    assert_eq!(step.output, "tamam");
    assert!(
        step.patch
            .contains("a.rs\n@@ -3,2 +3,2 @@\n x\n-eski\n+yeni\n")
    );
    assert!(step.patch.contains("--- /dev/null\n"));
    assert!(
        step.patch.ends_with("b.rs\n@@ -1,0 +1,1 @@\n+bir"),
        "{}",
        step.patch
    );
}

#[test]
fn only_records_of_the_conversation_have_steps() {
    // Other records can repeat what a sub-agent or a hook did.
    let row = call("a", "Bash", r#"{"command":"ls"}"#);
    let row = row.replace(r#""type":"assistant""#, r#""type":"progress""#);
    assert_eq!(read(&[row]), []);
}

#[test]
fn a_hidden_message_still_separates_two_equal_ones() {
    let summary = with(user("Özet"), r#""isCompactSummary":true"#);
    let twice = [
        user("Devam et"),
        user("Devam et"),
        summary,
        user("Devam et"),
    ];
    assert_eq!(told(&read(&twice)), ["soru Devam et", "soru Devam et"]);
}

#[test]
fn the_summary_after_a_full_context_is_shown_once() {
    let words = "This session is being continued from a previous conversation that ran out.";
    let summary = || with(user(words), r#""isCompactSummary":true"#);
    let log = read(&[user("Soru"), summary(), summary(), says("Yanıt")]);
    let line = format!("soru {words}");
    assert_eq!(told(&log), ["soru Soru", &line, "yanıt Yanıt"]);
}

#[test]
fn thinking_is_shown_only_when_it_is_a_summary() {
    let row = thinks("Gizli");
    for row in [
        row.replace("claude-opus-4-6", "claude-3-7-sonnet-20250219"),
        row.replace("claude-opus-4-6", "başka-model"),
        row.replace(r#""model":"claude-opus-4-6","#, ""),
        with(row.clone(), r#""thinkingDisplay":"full""#),
        with(row, r#""thinkingDisplay":"full","thinkingDurationMs":100"#),
        thinks(" \n"),
        block(r#"{"type":"redacted_thinking","data":"Gizli"}"#),
    ] {
        assert_eq!(read(std::slice::from_ref(&row)), [], "{row}");
    }
    let row = with(thinks("Özet"), r#""thinkingDisplay":"summarized""#);
    assert_eq!(told(&read(&[row])), ["düşünce Özet"]);
    // Nothing in it can control or reorder the display, as in a message.
    let row = thinks("\nBir\u{1b}\u{202e}\tiki\n");
    assert_eq!(told(&read(&[row])), ["düşünce Bir\tiki"]);
}

#[test]
fn the_to_do_list_is_a_plan_and_no_step() {
    let todo = |a: &str, b: &str| {
        format!(
            r#"{{"todos":[{{"content":"Şema","status":"{a}"}},{{"content":"Test","status":"{b}"}}]}}"#
        )
    };
    let log = read(&[
        user("Başla"),
        call("a", "TodoWrite", &todo("in_progress", "pending")),
        result("a", r#""Oldu""#, false, "{}"),
        call("b", "TodoWrite", &todo("in_progress", "pending")),
        result("b", r#""Oldu""#, false, "{}"),
        call("c", "TodoWrite", &todo("completed", "completed")),
        result("c", r#""Oldu""#, false, "{}"),
        user("Bir iş daha"),
        call("d", "TaskCreate", r#"{"subject":"Yayınla"}"#),
        result(
            "d",
            r#""-""#,
            false,
            r#"{"task":{"id":"1","subject":"Yayınla"}}"#,
        ),
        call(
            "e",
            "TaskUpdate",
            r#"{"taskId":"1","status":"in_progress"}"#,
        ),
        result("e", r#""-""#, false, r#"{"success":true}"#),
        user("Sonra?"),
        call(
            "f",
            "TaskUpdate",
            r#"{"taskId":"1","status":"in_progress"}"#,
        ),
        result("f", r#""-""#, false, r#"{"success":true}"#),
    ]);
    assert_eq!(
        told(&log),
        [
            "soru Başla",
            "plan Sürüyor · Şema, Bekliyor · Test",
            "plan Tamamlandı · Şema, Tamamlandı · Test",
            "soru Bir iş daha",
            // The finished list stays with the turn that finished it.
            "plan Bekliyor · Yayınla",
            "plan Sürüyor · Yayınla",
            "soru Sonra?",
            // Nothing in it is new, but every turn shows its own list.
            "plan Sürüyor · Yayınla",
        ]
    );
}

#[test]
fn a_length_is_shown_when_the_log_has_one() {
    let took = |details: &str| {
        let lines = [
            call("t", "WebSearch", "{}"),
            result("t", "[]", false, details),
        ];
        steps(read(&lines)).remove(0).duration
    };
    assert_eq!(took(r#"{"durationSeconds":2.5}"#), Some(2500));
    assert_eq!(took(r#"{"durationMs":7}"#), Some(7));
    for none in [
        "null",
        "[]",
        r#"{"durationMs":-1}"#,
        r#"{"durationMs":1e999}"#,
        r#"{"durationSeconds":"2"}"#,
    ] {
        assert_eq!(took(none), None, "{none}");
    }
}

#[test]
fn several_blocks_of_one_record_keep_their_order() {
    let row = block(
        r#"{"type":"text","text":"Bir"},{"type":"tool_use","id":"a","name":"Bash","input":{"command":"ls"}},{"type":"text","text":"İki"},{"type":"tool_use","id":"b","name":"Bash","input":{"command":"pwd"}}"#,
    );
    let results = r#"{"type":"user","toolUseResult":{"stdout":"kimin?"},"message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"/proje"},{"type":"tool_result","tool_use_id":"a","content":"a.rs"},{"type":"text","text":"Bir de not"}]}}"#;
    assert_eq!(
        told(&read(&[row, results.into()])),
        [
            "yanıt Bir",
            "Bash Tamamlandı: ls → a.rs",
            "yanıt İki",
            "Bash Tamamlandı: pwd → /proje",
            "soru Bir de not",
        ]
    );
}

#[test]
fn records_of_an_unknown_shape_do_no_harm() {
    let odd = [
        "null",
        "[]",
        "7",
        "\"\"",
        "{}",
        "{",
        "\u{fffd}",
        r#"{"type":"user"}"#,
        r#"{"type":"assistant","message":[]}"#,
        r#"{"type":"assistant","message":{"content":[null,7,"x",[],{"type":"tool_use"},{"type":"tool_use","id":7,"name":[],"input":"x"},{"type":"thinking","thinking":{}}]}}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result"},{"type":"tool_result","tool_use_id":{}}]},"toolUseResult":[[]]}"#,
        r#"{"type":["user"],"isSidechain":"x","origin":7,"message":{"content":{"text":"x"}}}"#,
    ];
    assert_eq!(read(&odd.map(String::from)), []);
}
