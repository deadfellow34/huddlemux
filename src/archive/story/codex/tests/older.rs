//! Older logs: raw calls with the answers the model got, and events about them.
use super::*;

const PATCH: &str = "*** Begin Patch\n*** Update File: src/a.rs\n@@ fn ana() {\n a\n-b\n+\tc\n@@\n-d\n*** Add File: yeni.md\n+bir\n+\n*** Delete File: eski.md\n*** Update File: x.rs\n*** Move to: y.rs\n@@\n-1\n+2\n*** End of File\n*** End Patch";

#[test]
fn a_command_logged_in_three_forms_is_one_step() {
    let begin = event(
        r#"{"type":"exec_command_begin","call_id":"c","command":["bash","-lc","cargo test"],"cwd":"/proje"}"#,
    );
    let end = event(
        r#"{"type":"exec_command_end","call_id":"c","command":["bash","-lc","cargo test"],"cwd":"/proje","stdout":"tamam\n","stderr":"uyarı","exit_code":0,"duration":{"secs":0,"nanos":500000},"status":"completed"}"#,
    );
    let raw = call(
        "c",
        "shell",
        r#"{"command":["bash","-lc","cargo test"],"workdir":"/proje"}"#,
    );
    let told_model = output(
        "c",
        r#""{\"output\":\"kısaltıldı\",\"metadata\":{\"exit_code\":0,\"duration_seconds\":9.9}}""#,
    );
    let log = |lines: &[&String]| {
        let mut all = vec![asks("Dene")];
        all.extend(lines.iter().map(|l| l.to_string()));
        all.push(says("Bitti"));
        told(&read(&all))
    };
    let whole = [
        "soru Dene",
        "Komut Tamamlandı 0: cargo test → tamam / uyarı",
        "yanıt Bitti",
    ];
    assert_eq!(log(&[&raw, &begin, &end, &told_model]), whole);
    assert_eq!(log(&[&raw, &told_model, &end]), whole);
    assert_eq!(log(&[&end, &raw, &told_model]), whole);
    assert_eq!(log(&[&begin, &end]), whole);
    assert_eq!(log(&[&end, &end]), whole);
    // A start that comes late or twice does not open it again.
    assert_eq!(log(&[&raw, &end, &begin]), whole);
    assert_eq!(log(&[&begin, &end, &begin]), whole);
    // Without the event the answer to the model is all there is.
    let short = [
        "soru Dene",
        "Komut Tamamlandı 0: cargo test → kısaltıldı",
        "yanıt Bitti",
    ];
    assert_eq!(log(&[&raw, &told_model]), short);
    assert_eq!(log(&[&raw, &begin, &told_model]), short);
    let open = [
        "soru Dene",
        "Komut Durduruldu: cargo test → ",
        "yanıt Bitti",
    ];
    assert_eq!(log(&[&raw, &begin]), open);
    assert_eq!(log(&[&begin]), open);
    assert_eq!(log(&[&raw]), open);
    // An answer to nothing is no step.
    assert_eq!(log(&[&told_model]), ["soru Dene", "yanıt Bitti"]);
    let mut lines = [raw, told_model, end];
    assert_eq!(one(&lines[..2]).duration, Some(9900));
    assert_eq!(one(&lines).duration, Some(1));
    // An event that says less takes nothing away.
    lines[2] = event(r#"{"type":"exec_command_end","call_id":"c","command":["ls"]}"#);
    let step = one(&lines);
    assert_eq!((step.exit, step.duration), (Some(0), Some(9900)));
}

#[test]
fn every_tool_that_ran_a_command_is_known() {
    let list = r#"["bash","-lc","ls -la"]"#;
    for (name, args) in [
        ("shell", format!(r#"{{"command":{list}}}"#)),
        ("container.exec", format!(r#"{{"command":{list}}}"#)),
        ("unified_exec", format!(r#"{{"input":{list}}}"#)),
        ("shell_command", r#"{"command":"ls -la"}"#.into()),
        ("exec_command", r#"{"cmd":"ls -la"}"#.into()),
    ] {
        let step = one(&[call("a", name, &args)]);
        let shown = (step.kind.as_str(), step.input.as_str());
        assert_eq!(shown, ("commandExecution", "ls -la"), "{name}");
    }
}

#[test]
fn a_step_can_be_known_by_its_first_event_alone() {
    let log = read(&[
        event(
            r#"{"type":"patch_apply_begin","call_id":"a","changes":{"/proje/a.rs":{"type":"add","content":"a"}}}"#,
        ),
        event(
            r#"{"type":"mcp_tool_call_begin","call_id":"b","invocation":{"server":"depo","tool":"ara","arguments":{}}}"#,
        ),
        event(
            r#"{"type":"dynamic_tool_call_request","callId":"c","turnId":"u","namespace":"ide","tool":"aç","arguments":{"x":1}}"#,
        ),
        event(
            r#"{"type":"dynamic_tool_call_request","callId":"d","turnId":"u","tool":"aç","arguments":{}}"#,
        ),
        event(
            r#"{"type":"dynamic_tool_call_response","call_id":"d","turn_id":"u","tool":"aç","arguments":{},"content_items":[{"type":"inputText","text":"Olmadı"}],"success":false,"error":null,"duration":{"secs":1,"nanos":0}}"#,
        ),
    ]);
    assert_eq!(
        told(&log),
        [
            "Dosya değişikliği Durduruldu: /proje/a.rs → ",
            "MCP Durduruldu: depo · ara → ",
            "Araç Durduruldu: ide · aç / {\"x\":1} → ",
            "Araç Hata: aç → Olmadı",
        ]
    );
    assert!(steps(log)[0].patch.ends_with("\n+a"));
}

#[test]
fn a_plan_in_items_says_nothing_about_the_steps() {
    let log = read(&[
        custom("e", "exec", "betik"),
        output("e", r#""ı""#),
        item(r#"{"type":"Plan","id":"p","text":"1. Şema"}"#),
    ]);
    let shown = ["Araç Tamamlandı: exec / betik → ı", "not 1. Şema"];
    assert_eq!(told(&log), shown);
}

#[test]
fn results_find_their_calls_across_other_records() {
    let log = read(&[
        asks("Dene"),
        call("a", "shell_command", r#"{"command":"ls | wc -l"}"#),
        call(
            "b",
            "exec_command",
            r#"{"cmd":"cargo test","yield_time_ms":1000}"#,
        ),
        says("Çalışıyor."),
        output(
            "b",
            r#""Chunk ID: 1f\nWall time: 0.2500 seconds\nProcess exited with code 3\nOriginal token count: 9\nOutput:\nhata\n""#,
        ),
        output(
            "a",
            r#""Exit code: 0\nWall time: 1.2 seconds\nTotal output lines: 900\nOutput:\n12\n""#,
        ),
    ]);
    assert_eq!(
        told(&log),
        [
            "soru Dene",
            "Komut Tamamlandı 0: ls | wc -l → 12",
            "Komut Hata 3: cargo test → hata",
            "yanıt Çalışıyor.",
        ]
    );
    let steps = steps(log);
    assert_eq!(
        (steps[0].duration, steps[1].duration),
        (Some(1200), Some(250))
    );
    // The public hint keeps its own rules.
    assert_eq!(
        (steps[0].detail.as_str(), steps[1].detail.as_str()),
        ("", "cargo test")
    );
}

#[test]
fn a_command_that_went_on_ends_with_its_last_answer() {
    let start = call("a", "exec_command", r#"{"cmd":"cargo build"}"#);
    let goes_on = output(
        "a",
        r#""Wall time: 1.0 seconds\nProcess running with session ID 41\nOutput:\nbir""#,
    );
    let poll = |id: &str| call(id, "write_stdin", r#"{"session_id":41,"chars":""}"#);
    let more = |id: &str| {
        output(
            id,
            r#""Wall time: 5.0 seconds\nProcess running with session ID 41\nOutput:\niki""#,
        )
    };
    let last = |id: &str| {
        output(
            id,
            r#""Wall time: 5.0 seconds\nProcess exited with code 101\nOutput:\nüç""#,
        )
    };
    let lines = [
        start.clone(),
        goes_on.clone(),
        poll("b"),
        more("b"),
        // Older calls write the number of the terminal as text.
        call("c", "write_stdin", r#"{"session_id":"41"}"#),
        last("c"),
    ];
    let step = one(&lines);
    assert_eq!((step.status.as_str(), step.exit), ("Hata", Some(101)));
    // How long it took is in none of the answers.
    assert_eq!(
        (step.output.as_str(), step.duration),
        ("bir\niki\nüç", None)
    );
    // Nobody waited for the end of this one.
    let step = one(&lines[..3]);
    assert_eq!(
        (step.status.as_str(), step.output.as_str()),
        ("Durduruldu", "bir")
    );
    let lost = output("b", r#""write_stdin failed: Unknown process id 41""#);
    assert_eq!(
        one(&[start.clone(), goes_on.clone(), poll("b"), lost]).output,
        "bir"
    );
    // The event at its end knows all of it.
    let end = event(
        r#"{"type":"exec_command_end","call_id":"a","command":["bash","-lc","cargo build"],"aggregated_output":"bir\niki","exit_code":0,"duration":{"secs":60,"nanos":0},"status":"completed","source":"unified_exec_startup"}"#,
    );
    let look = event(
        r#"{"type":"exec_command_end","call_id":"b","command":["bash","-lc","cargo build"],"exit_code":0,"source":"unified_exec_interaction"}"#,
    );
    let step = one(&[start, goes_on, poll("b"), more("b"), look, end]);
    assert_eq!(
        (step.output.as_str(), step.duration),
        ("bir\niki", Some(60_000))
    );
}

#[test]
fn a_server_cannot_take_the_terminal_of_a_command() {
    let goes_on = r#""Process running with session ID 41\nOutput:\nbir""#;
    let ended = r#""Process exited with code 0\nOutput:\niki""#;
    let log = read(&[
        call("a", "exec_command", r#"{"cmd":"ls"}"#),
        output("a", goes_on),
        call("m", "mcp__depo__ara", "{}"),
        output("m", goes_on),
        call("b", "write_stdin", r#"{"session_id":41}"#),
        output("b", ended),
    ]);
    assert_eq!(
        told(&log),
        [
            "Komut Tamamlandı 0: ls → bir / iki",
            "MCP Tamamlandı: depo · ara → bir",
        ]
    );
}

#[test]
fn a_patch_is_one_step_in_every_form() {
    let shown = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@ fn ana() {\n a\n-b\n+\tc\n@@ -1,1 +1,0 @@\n-d\ndiff --git a/yeni.md b/yeni.md\nnew file mode 100644\n--- /dev/null\n+++ b/yeni.md\n@@ -0,0 +1,2 @@\n+bir\n+\ndiff --git a/eski.md b/eski.md\ndeleted file mode 100644\ndiff --git a/x.rs b/y.rs\nrename from x.rs\nrename to y.rs\n--- a/x.rs\n+++ b/y.rs\n@@ -1,1 +1,1 @@\n-1\n+2";
    let done = output(
        "p",
        r#""Exit code: 0\nWall time: 0.1 seconds\nOutput:\nSuccess. Updated the following files:\nM src/a.rs\n""#,
    );
    let args = |key: &str, text: &str| format!(r#"{{"{key}":{text}}}"#);
    let heredoc = format!("apply_patch <<'EOF'\n{PATCH}\nEOF\n");
    for asked in [
        custom("p", "apply_patch", PATCH),
        call("p", "apply_patch", &args("input", &quote(PATCH))),
        call(
            "p",
            "shell",
            &args("command", &format!(r#"["apply_patch",{}]"#, quote(PATCH))),
        ),
        call(
            "p",
            "shell",
            &args("command", &format!(r#"["bash","-lc",{}]"#, quote(&heredoc))),
        ),
        call("p", "exec_command", &args("cmd", &quote(&heredoc))),
    ] {
        let step = one(&[asked, done.clone()]);
        assert_eq!(step.patch, shown);
        assert_eq!(step.input, "src/a.rs\nyeni.md\neski.md\nx.rs → y.rs");
        assert_eq!(
            (step.label(), step.status.as_str()),
            ("Dosya değişikliği", "Tamamlandı")
        );
        // As in a running turn: the diff says it all.
        assert_eq!(
            (step.output.as_str(), step.exit, step.duration),
            ("", None, None)
        );
    }
    // The event has the line numbers. Older ones put the kind around the change.
    for change in [
        r#"{"update":{"unified_diff":"@@ -9,2 +9,2 @@\n a\n-b\n+c\n","move_path":null}}"#,
        r#"{"type":"update","unified_diff":"@@ -9,2 +9,2 @@\n a\n-b\n+c\n"}"#,
    ] {
        let end = event(&format!(
            r#"{{"type":"patch_apply_end","call_id":"p","stdout":"-","success":true,"changes":{{"/proje/src/a.rs":{change}}}}}"#
        ));
        let step = one(&[custom("p", "apply_patch", PATCH), end, done.clone()]);
        assert_eq!(
            step.patch,
            "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -9,2 +9,2 @@\n a\n-b\n+c"
        );
        assert_eq!(
            (step.input.as_str(), step.detail.as_str()),
            ("/proje/src/a.rs", "src/a.rs")
        );
    }
    let ends =
        |text: &str| one(&[custom("p", "apply_patch", PATCH), output("p", &quote(text))]).status;
    assert_eq!(ends("Success. Updated the following files:"), "Tamamlandı");
    assert_eq!(ends("apply_patch verification failed: yok"), "Hata");
    assert_eq!(ends("patch rejected by user"), "Reddedildi");
    // What was asked stays when the event does not repeat it.
    let failed = event(r#"{"type":"patch_apply_end","call_id":"p","success":false,"changes":{}}"#);
    let step = one(&[custom("p", "apply_patch", PATCH), failed]);
    assert_eq!((step.status.as_str(), step.patch.as_str()), ("Hata", shown));
    assert!(step.input.starts_with("src/a.rs\n"));
    // Its own word for the end counts more than "success".
    let refused = event(
        r#"{"type":"patch_apply_end","call_id":"p","success":false,"status":"declined","changes":{}}"#,
    );
    let step = one(&[custom("p", "apply_patch", PATCH), refused]);
    assert_eq!(step.status, "Reddedildi");
}

#[test]
fn an_answer_to_the_model_tells_how_a_call_ended() {
    let command = call("a", "shell", r#"{"command":["ls"]}"#);
    let ends = |text: &str| {
        let step = one(&[command.clone(), output("a", &quote(text))]);
        (step.status, step.output, step.exit)
    };
    for (text, status, shown, exit) in [
        ("aborted", "Durduruldu", "", None),
        ("aborted by user after 3.2s", "Durduruldu", "", None),
        (
            "Wall time: 3.2 seconds\naborted by user",
            "Durduruldu",
            "",
            None,
        ),
        (
            "exec command rejected by user",
            "Reddedildi",
            "exec command rejected by user",
            None,
        ),
        (
            "failed to parse function arguments: x",
            "Hata",
            "failed to parse function arguments: x",
            None,
        ),
        (
            "Exit code: 124\nWall time: 1 seconds\nOutput:\ncommand timed out",
            "Hata",
            "command timed out",
            Some(124),
        ),
        (
            "Exit code: 0\nOutput:\n[{\"text\":\"bir\"}]",
            "Tamamlandı",
            "[{\"text\":\"bir\"}]",
            Some(0),
        ),
        (
            "bir\nrejected by user",
            "Hata",
            "bir\nrejected by user",
            None,
        ),
        // A head without its last line is output like any other.
        ("Exit code: 0", "Hata", "Exit code: 0", None),
        ("", "Tamamlandı", "", None),
    ] {
        assert_eq!(ends(text), (status.into(), shown.into(), exit), "{text}");
    }
}

#[test]
fn tools_of_a_server_show_their_call_and_result() {
    let (args, asked) = (r#"{"no":1}"#, "depo · ara\n{\"no\":1}");
    let raw = call("m", "mcp__depo__ara", args);
    let spaced = record(
        r#"{"type":"function_call","name":"ara","namespace":"mcp__depo__","call_id":"m","arguments":"{\"no\":1}"}"#,
    );
    let text = r#"[{"type":"text","text":"Bulundu"}]"#;
    let mut took = vec![];
    for lines in [
        [raw.clone(), output("m", &quote(text))],
        [
            spaced,
            output(
                "m",
                r#"[{"type":"input_text","text":"Wall time: 0.5 seconds\nOutput:"},{"type":"input_text","text":"Bulundu"}]"#,
            ),
        ],
        [
            raw.clone(),
            event(&format!(
                r#"{{"type":"mcp_tool_call_end","call_id":"m","invocation":{{"server":"depo","tool":"ara","arguments":{args}}},"duration":{{"secs":0,"nanos":1}},"result":{{"Ok":{{"content":{text}}}}}}}"#
            )),
        ],
    ] {
        let step = one(&lines);
        assert_eq!((step.label(), step.status.as_str()), ("MCP", "Tamamlandı"));
        assert_eq!(
            (step.input.as_str(), step.output.as_str()),
            (asked, "Bulundu")
        );
        took.push(step.duration)
    }
    assert_eq!(took, [None, Some(500), Some(0)]);
    for text in [
        "tool call error: süre doldu",
        "unsupported call: mcp__depo__ara",
        "failed to parse function arguments: x",
    ] {
        let step = one(&[raw.clone(), output("m", &quote(text))]);
        assert_eq!((step.status.as_str(), step.output.as_str()), ("Hata", text));
    }
    // An answer can be any object, also one with the words of a command's.
    let text = r#"{"metadata":{"name":"web"},"output":"x"}"#;
    let step = one(&[raw.clone(), output("m", &quote(text))]);
    assert_eq!(step.output, text);
    for (result, shown) in [
        (r#"{"Err":"Sunucu yok"}"#, "Sunucu yok"),
        (
            r#"{"Ok":{"content":[{"type":"text","text":"Olmadı"}],"isError":true}}"#,
            "Olmadı",
        ),
    ] {
        let end = event(&format!(
            r#"{{"type":"mcp_tool_call_end","call_id":"m","invocation":{{"server":"depo","tool":"ara"}},"result":{result}}}"#
        ));
        let step = one(&[raw.clone(), end]);
        assert_eq!(
            (step.status.as_str(), step.output.as_str()),
            ("Hata", shown)
        );
    }
}

#[test]
fn a_search_without_an_id_is_not_shown_twice() {
    let action = r#"{"type":"search","query":"rust ı"}"#;
    let told_by_event = event(&format!(
        r#"{{"type":"web_search_end","call_id":"ws","query":"rust ı","action":{action}}}"#
    ));
    let raw = |extra: &str| {
        record(&format!(
            r#"{{"type":"web_search_call",{extra}"status":"completed","action":{action}}}"#
        ))
    };
    let page = record(
        r#"{"type":"web_search_call","status":"completed","action":{"type":"open_page","url":"https://a.b"}}"#,
    );
    let one = ["Arama Tamamlandı: rust ı → "];
    assert_eq!(told(&read(&[told_by_event.clone(), raw("")])), one);
    assert_eq!(told(&read(&[raw(""), told_by_event.clone()])), one);
    assert_eq!(
        told(&read(&[told_by_event.clone(), raw(r#""id":"ws","#)])),
        one
    );
    // The same words twice are two searches.
    let log = read(&[
        told_by_event.clone(),
        raw(""),
        told_by_event.replace("\"ws\"", "\"wt\""),
        raw(""),
        page.clone(),
    ]);
    assert_eq!(
        told(&log),
        [one[0], one[0], "Arama Tamamlandı: https://a.b → "]
    );
    let raws = steps(read(&[raw(""), raw(""), page]));
    assert_eq!(raws.len(), 3);
    assert!(raws[0].id != raws[1].id && raws[1].id != raws[2].id);
}

#[test]
fn other_calls_of_older_logs() {
    let log = read(&[
        record(
            r#"{"type":"local_shell_call","call_id":"l","status":"completed","action":{"type":"exec","command":["bash","-lc","ls"],"timeout_ms":null}}"#,
        ),
        output(
            "l",
            r#""Exit code: 0\nWall time: 0 seconds\nOutput:\na.rs""#,
        ),
        // The first ones had their id in another field.
        record(
            r#"{"type":"local_shell_call","id":"m","call_id":null,"status":"completed","action":{"type":"exec","command":["pwd"]}}"#,
        ),
        output("m", r#""Exit code: 0\nOutput:\n/proje""#),
        call("v", "view_image", r#"{"path":"/proje/şekil.png"}"#),
        output(
            "v",
            r#"[{"type":"input_image","image_url":"data:image/png;base64,AAAA"}]"#,
        ),
        event(r#"{"type":"view_image_tool_call","call_id":"v","path":"/proje/şekil.png"}"#),
        record(
            r#"{"type":"image_generation_call","id":"g","status":"completed","revised_prompt":"Kedi","result":"AAAA"}"#,
        ),
        event(
            r#"{"type":"image_generation_end","call_id":"g","status":"completed","revised_prompt":"Kedi","result":"AAAA","saved_path":"/proje/kedi.png"}"#,
        ),
        // The event can come first.
        event(
            r#"{"type":"image_generation_end","call_id":"h","status":"completed","revised_prompt":"Köpek","result":"AAAA","saved_path":"/proje/köpek.png"}"#,
        ),
        record(
            r#"{"type":"image_generation_call","id":"h","status":"completed","revised_prompt":"Köpek","result":"AAAA"}"#,
        ),
        call("d", "list_dir", r#"{"dir":"src"}"#),
        output("d", r#""a.rs""#),
        custom("e", "exec", "text(\"ı\")"),
        output("e", r#"[{"type":"input_text","text":"ı"}]"#),
    ]);
    assert_eq!(
        told(&log),
        [
            "Komut Tamamlandı 0: ls → a.rs",
            "Komut Tamamlandı 0: pwd → /proje",
            "Görsel inceleme Tamamlandı: /proje/şekil.png → ",
            "Görsel oluşturma Tamamlandı: Kedi → /proje/kedi.png",
            "Görsel oluşturma Tamamlandı: Köpek → /proje/köpek.png",
            "Araç Tamamlandı: list_dir / {\"dir\":\"src\"} → a.rs",
            "Araç Tamamlandı: exec / text(\"ı\") → ı",
        ]
    );
}
