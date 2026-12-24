use super::*;
use crate::json::{parse, quote};

/// The steps of the given lines, in order.
fn steps(lines: &[String]) -> Vec<Tool> {
    let mut steps = Steps::default();
    let mut all = vec![];
    for line in lines {
        let v = parse(line.as_bytes()).expect(line);
        for part in v["message"]["content"].items() {
            all.extend(steps.part(Path::new("/proje"), &v, part))
        }
    }
    all
}
fn call(name: &str, input: &str) -> String {
    format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t","name":{},"input":{input}}}]}}}}"#,
        quote(name)
    )
}
fn result(content: &str, error: bool, details: &str) -> String {
    format!(
        r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t","content":{content},"is_error":{error}}}]}},"tool_use_result":{details}}}"#
    )
}
fn asked(name: &str, input: &str) -> String {
    steps(&[call(name, input)]).remove(0).input
}
fn returned(name: &str, content: &str, error: bool, details: &str) -> Tool {
    steps(&[call(name, "{}"), result(content, error, details)]).remove(1)
}

#[test]
fn a_command_keeps_its_public_fields_and_gains_the_text() {
    let all = steps(&[
        call(
            "Bash",
            r#"{"command":"cd alt && cargo test","description":"Test et"}"#,
        ),
        result(
            r#""Exit code 101\nhata: 1 test\n""#,
            true,
            r#""Error: Exit code 101\nhata: 1 test""#,
        ),
    ]);
    assert_eq!(
        all[0],
        Tool {
            id: "t".into(),
            kind: "Bash".into(),
            name: "Bash".into(),
            status: "Çalışıyor".into(),
            input: "cd alt && cargo test".into(),
            ..Default::default()
        }
    );
    assert_eq!(
        all[1],
        Tool {
            id: "t".into(),
            status: "Hata".into(),
            output: "hata: 1 test".into(),
            exit: Some(101),
            ..Default::default()
        }
    );
    let hint = steps(&[call("Bash", r#"{"command":"cargo test"}"#)]);
    assert_eq!(hint[0].detail, "cargo test");
    let hint = steps(&[call("Edit", r#"{"file_path":"/proje/src/a.rs"}"#)]);
    assert_eq!(
        (hint[0].detail.as_str(), hint[0].input.as_str()),
        ("src/a.rs", "/proje/src/a.rs")
    );
}

#[test]
fn every_call_says_what_was_asked() {
    for (name, input, shown) in [
        ("Read", r#"{"file_path":"/x/ş.txt","limit":5}"#, "/x/ş.txt"),
        ("Write", r#"{"file_path":"/x/a","content":"uzun"}"#, "/x/a"),
        (
            "NotebookEdit",
            r#"{"notebook_path":"/x/a.ipynb","new_source":"y"}"#,
            "/x/a.ipynb",
        ),
        (
            "Grep",
            r#"{"pattern":"fn \\w+","path":"src"}"#,
            "fn \\w+\nsrc",
        ),
        ("Glob", r#"{"pattern":"**/*.rs"}"#, "**/*.rs"),
        (
            "WebFetch",
            r#"{"url":"https://a.b","prompt":"özetle"}"#,
            "https://a.b",
        ),
        ("WebSearch", r#"{"query":"rust ı"}"#, "rust ı"),
        ("web_search", r#"{"query":"rust ı"}"#, "rust ı"),
        (
            "mcp__plugin_depo__ara_bul",
            r#"{"q":1}"#,
            "plugin_depo · ara_bul\n{\"q\":1}",
        ),
        (
            "Skill",
            r#"{"skill":"özet"}"#,
            "Skill\n{\"skill\":\"özet\"}",
        ),
        // Without the usual field nothing is lost.
        ("Bash", r#"{"cmd":"ls"}"#, "Bash\n{\"cmd\":\"ls\"}"),
        (
            "ExitPlanMode",
            r##"{"plan":"# Plan\n1. Dene"}"##,
            "# Plan\n1. Dene",
        ),
        (
            "AskUserQuestion",
            r#"{"questions":[{"question":"Hangisi?","header":"Seç","options":[{"label":"A","description":"İlk"},{"label":"B"}]},{"question":"Ne zaman?"}]}"#,
            "Hangisi?\n• A · İlk\n• B\n\nNe zaman?",
        ),
    ] {
        assert_eq!(asked(name, input), shown, "{name}");
    }
}

#[test]
fn every_result_shows_its_text() {
    for (name, content, details, shown) in [
        (
            "Bash",
            r#""çıktı""#,
            r#"{"stdout":"çıktı","stderr":"uyarı","interrupted":false,"isImage":false}"#,
            "çıktı\nuyarı",
        ),
        (
            "Bash",
            r#""(Bash completed with no output)""#,
            r#"{"stdout":"","stderr":"","isImage":false}"#,
            "",
        ),
        (
            "Bash",
            r#""Command running in background with ID: b1""#,
            r#"{"stdout":"","stderr":"","backgroundTaskId":"b1"}"#,
            "Command running in background with ID: b1",
        ),
        (
            "Bash",
            r#"[{"type":"image","source":{"data":"AAAA"}}]"#,
            r#"{"stdout":"data:image/png;base64,AAAA","stderr":"","isImage":true}"#,
            "[Görsel]",
        ),
        (
            "Read",
            r#""     1→bir\n     2→iki""#,
            r#"{"type":"text","file":{"filePath":"/x","content":"bir\niki\n","numLines":2}}"#,
            "bir\niki",
        ),
        ("Read", r#""     1→bir""#, "null", "     1→bir"),
        (
            "WebSearch",
            r#""Web search results for query""#,
            r#"{"query":"q","results":[{"tool_use_id":"s","content":[{"title":"Başlık","url":"https://a.b"}]},"Özet"]}"#,
            "Başlık\nhttps://a.b\nÖzet",
        ),
        (
            "mcp__depo__ara",
            r#"[{"type":"text","text":"Bulundu"}]"#,
            r#"{"content":"-","structuredContent":{"n":1}}"#,
            "Bulundu",
        ),
        (
            "mcp__depo__ara",
            "[]",
            r#"{"structuredContent":{"n":1}}"#,
            r#"{"n":1}"#,
        ),
        (
            "ToolSearch",
            r#"[{"type":"tool_reference","tool_name":"Bul"}]"#,
            "null",
            "Bul",
        ),
        (
            "Glob",
            r#""a.rs\nb.rs""#,
            r#"{"filenames":["a.rs"]}"#,
            "a.rs\nb.rs",
        ),
    ] {
        let t = returned(name, content, false, details);
        assert_eq!(
            (t.output.as_str(), t.status.as_str()),
            (shown, "Tamamlandı"),
            "{name}"
        );
        assert_eq!((t.exit, t.patch.as_str()), (None, ""));
    }
}

#[test]
fn an_error_loses_its_wrapper_but_no_words() {
    let t = returned(
        "Edit",
        r#""<tool_use_error>Dosya yok.</tool_use_error>""#,
        true,
        r#""Error: Dosya yok.""#,
    );
    assert_eq!(
        (t.output.as_str(), t.status.as_str(), t.exit),
        ("Dosya yok.", "Hata", None)
    );
    // Text that could steer the model stays visible.
    let t = returned(
        "WebFetch",
        r#""Merhaba <system-reminder>gizli</system-reminder>""#,
        false,
        "null",
    );
    assert_eq!(t.output, "Merhaba <system-reminder>gizli</system-reminder>");
    for (text, exit, shown) in [
        ("Exit code 2", Some(2), ""),
        ("Error: Exit code 127\nyok", Some(127), "yok"),
        ("Exit code x\nyok", None, "Exit code x\nyok"),
        (
            "Exit code 99999999999999999999\nyok",
            None,
            "Exit code 99999999999999999999\nyok",
        ),
    ] {
        let t = returned("Bash", &quote(text), true, "null");
        assert_eq!((t.exit, t.output.as_str()), (exit, shown));
    }
    let t = returned(
        "Bash",
        r#"[{"type":"text","text":"Exit code 7\nx"}]"#,
        true,
        "null",
    );
    assert_eq!((t.exit, t.output.as_str()), (Some(7), "x"));
    // Only a failed command starts with its exit code. Other tools just say this.
    let t = returned("Read", r#""Exit code 3\nx""#, true, "null");
    assert_eq!((t.exit, t.output.as_str()), (None, "Exit code 3\nx"));
}

#[test]
fn an_edit_shows_its_diff_instead_of_a_confirmation() {
    let done = r#"{"filePath":"/proje/src/ı.rs","structuredPatch":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-a","+b"]}]}"#;
    let t = returned("Edit", r#""The file has been updated""#, false, done);
    assert_eq!(
        t.patch,
        "--- a/src/ı.rs\n+++ b/src/ı.rs\n@@ -1,1 +1,1 @@\n-a\n+b"
    );
    assert_eq!(t.output, "");
    // The same structure in the result of another tool is only text.
    let t = returned("mcp__x__y", r#""metin""#, false, done);
    assert_eq!((t.patch.as_str(), t.output.as_str()), ("", "metin"));
    // Two results share one structure, so it belongs to neither for certain.
    let line = format!(
        r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t","content":"bir"}},{{"type":"tool_result","tool_use_id":"u","content":"iki"}}]}},"tool_use_result":{done}}}"#
    );
    let all = steps(&[call("Edit", "{}"), line]);
    assert_eq!((all[1].patch.as_str(), all[1].output.as_str()), ("", "bir"));
    assert_eq!((all[2].id.as_str(), all[2].output.as_str()), ("u", "iki"));
}

#[test]
fn calls_without_a_result_do_not_pile_up() {
    let mut steps = Steps::default();
    for n in 0..1000 {
        let line = format!(
            r#"{{"message":{{"content":[{{"type":"tool_use","id":"{n}","name":"Bash","input":{{"command":"ls"}}}}]}}}}"#
        );
        let v = parse(line.as_bytes()).unwrap();
        let tool = steps.part(Path::new("/"), &v, &v["message"]["content"].items()[0]);
        assert_eq!(tool.unwrap().input, "ls");
    }
    assert_eq!(steps.calls.len(), CALLS);
}

#[test]
fn blocks_without_a_usable_id_make_no_step() {
    for (kind, key) in [("tool_use", "id"), ("tool_result", "tool_use_id")] {
        for id in ["", &"x".repeat(161)] {
            let line = format!(
                r#"{{"message":{{"content":[{{"type":"{kind}","{key}":"{id}","name":"Bash"}},{{"type":"text","text":"-"}}]}}}}"#
            );
            assert!(steps(&[line]).is_empty());
        }
    }
}

#[test]
fn keeping_the_to_do_list_is_no_step() {
    for name in claude_plan::TOOLS {
        assert!(steps(&[call(name, "{}"), result(r#""ok""#, false, "null")]).is_empty());
    }
    // Reading one task is not keeping the list.
    assert_eq!(
        asked("TaskGet", r#"{"taskId":"1"}"#),
        "TaskGet\n{\"taskId\":\"1\"}"
    );
}

#[test]
fn a_refusal_belongs_to_a_waiting_step_of_the_main_chat() {
    let mut steps = Steps::default();
    let calls = [
        ("b", "Bash"),
        ("p", "TodoWrite"),
        ("x", "mcp__depo__sil"),
        ("y", "mcp__depo__sil"),
    ];
    for (id, name) in calls {
        let line = call(name, "{}").replace(r#""id":"t""#, &format!(r#""id":"{id}""#));
        let v = parse(line.as_bytes()).unwrap();
        steps.part(Path::new("/proje"), &v, &v["message"]["content"].items()[0]);
    }
    let refused = |request: &str| steps.refused(&parse(request.as_bytes()).unwrap(), "Neden");
    let expected = Tool {
        id: "b".into(),
        status: "Reddedildi".into(),
        reason: "Neden".into(),
        ..Default::default()
    };
    for request in [
        r#"{"tool_use_id":"b","tool_name":"Bash"}"#,
        // Without an id it can only be the one call of the tool.
        r#"{"tool_name":"Bash"}"#,
    ] {
        assert_eq!(refused(request), Some(expected.clone()), "{request}");
    }
    for request in [
        // The plan is no step, and calls of sub-agents are not known here.
        r#"{"tool_use_id":"p","tool_name":"TodoWrite"}"#,
        r#"{"tool_use_id":"alt ajan","tool_name":"Bash"}"#,
        r#"{"agent_id":"alt ajan","tool_name":"Bash"}"#,
        r#"{"tool_name":"mcp__depo__sil"}"#,
        r#"{"tool_name":"WebFetch"}"#,
        "{}",
    ] {
        assert_eq!(refused(request), None, "{request}");
    }
}

#[test]
fn a_refused_agent_says_what_was_asked() {
    let mut steps = Steps::default();
    let line = r#"{"message":{"content":[{"type":"tool_use","id":"a","name":"Task","input":{"prompt":"Şemayı ara"}}]}}"#;
    let v = parse(line.as_bytes()).unwrap();
    steps.part(Path::new("/proje"), &v, &v["message"]["content"].items()[0]);
    let request = r#"{"tool_use_id":"a","tool_name":"Task","input":{"prompt":"Şemayı ara"}}"#;
    // The chat lists agents apart, so no step says it already.
    let expected = Tool {
        id: "a".into(),
        kind: "Task".into(),
        name: "Araç".into(),
        input: "Task\n{\"prompt\":\"Şemayı ara\"}".into(),
        status: "Reddedildi".into(),
        reason: "Neden".into(),
        ..Default::default()
    };
    let refused = steps.refused(&parse(request.as_bytes()).unwrap(), "Neden");
    assert_eq!(refused, Some(expected));
}
