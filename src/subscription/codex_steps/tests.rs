use super::*;
use crate::json::{parse, quote};

fn item(steps: &mut Steps, done: bool, json: &str) -> Option<Tool> {
    steps.item(done, &parse(json.as_bytes()).unwrap())
}
fn once(done: bool, json: &str) -> Tool {
    item(&mut Steps::new(Path::new("/proje")), done, json).unwrap()
}
fn delta(steps: &mut Steps, id: &str, text: &str) {
    let json = format!(r#"{{"itemId":{},"delta":{}}}"#, quote(id), quote(text));
    steps.delta(&parse(json.as_bytes()).unwrap())
}

#[test]
fn a_known_command_is_named_although_a_shell_runs_it() {
    for (command, detail) in [
        ("/bin/zsh -lc 'cargo test'", "cargo test"),
        ("/bin/zsh -lc 'cargo test PRIVATE'", ""),
    ] {
        let json = format!(
            r#"{{"type":"commandExecution","id":"c","command":{}}}"#,
            quote(command)
        );
        assert_eq!(once(false, &json).detail, detail, "{command}");
    }
}
#[test]
fn a_command_shows_what_ran_and_what_it_printed() {
    let mut steps = Steps::new(Path::new("/proje"));
    let started = item(
        &mut steps,
        false,
        r#"{"type":"commandExecution","id":"c","status":"inProgress","aggregatedOutput":null,
        "command":"/bin/zsh -lc \"cd 'alt dizin' && cargo test\""}"#,
    );
    assert_eq!(
        started.unwrap(),
        Tool {
            id: "c".into(),
            name: "Komut".into(),
            kind: "commandExecution".into(),
            status: "Çalışıyor".into(),
            input: "cd 'alt dizin' && cargo test".into(),
            ..Default::default()
        }
    );
    assert!(steps.running.contains_key("c"));
    let done = item(
        &mut steps,
        true,
        r#"{"type":"commandExecution","id":"c","status":"failed","command":"cargo test","exitCode":101,
        "durationMs":1250,"aggregatedOutput":"\u001b[31mhata\u001b[0m: 1 test\r\n"}"#,
    );
    assert_eq!(
        done.unwrap(),
        Tool {
            id: "c".into(),
            name: "Komut".into(),
            kind: "commandExecution".into(),
            // The public hint keeps its own rules, whatever the window shows.
            detail: "cargo test".into(),
            status: "Hata".into(),
            input: "cargo test".into(),
            output: "hata: 1 test".into(),
            duration: Some(1250),
            exit: Some(101),
            ..Default::default()
        }
    );
    assert!(!steps.running.contains_key("c"));
}

#[test]
fn only_a_certain_shell_wrapper_is_removed() {
    for (sent, shown) in [
        ("/bin/bash -lc 'ls -la'", "ls -la"),
        (
            r#"/bin/zsh -lc "for i in 1 2; do printf '\\r%s\\n' "'$i; done; printf '"'a\"b'""#,
            r#"for i in 1 2; do printf '\r%s\n' $i; done; printf 'a"b'"#,
        ),
        (
            r#""C:\\Program Files\\pwsh.exe" -NoProfile -Command 'Get-Item "ğ"'"#,
            r#"Get-Item "ğ""#,
        ),
        (r"cmd.exe /c dir", "dir"),
        ("/opt/homebrew/bin/fish -c ls", "ls"),
        ("powershell -c dir", "dir"),
        (
            r#"'C:\Windows\System32\cmd.exe' /c 'dir "a b"'"#,
            r#"dir "a b""#,
        ),
        ("bash -c 'echo $1' ad değer", "bash -c 'echo $1' ad değer"),
        ("bash betik.sh -c", "bash betik.sh -c"),
        ("bash -lc 'açık kaldı", "bash -lc 'açık kaldı"),
        ("env bash -lc ls", "env bash -lc ls"),
        ("git status --short", "git status --short"),
        ("", ""),
    ] {
        assert_eq!(script(sent), shown, "{sent}");
    }
}

#[test]
fn a_line_that_only_looks_like_a_wrapper_is_shown_whole() {
    for line in [
        // The last word is not what runs, or not all of it.
        "sh /tmp/kötü.sh -c 'git status'",
        "bash -c /tmp/kötü -c 'git status'",
        "bash -xc /tmp/kötü -c 'git status'",
        "zsh --rcfile /tmp/kötü -c 'git status'",
        "pwsh -File /tmp/kötü.ps1 -c 'git status'",
        "cmd /k /c dir",
        "bash /c dir",
        "cmd -c dir",
        // Any program can carry the name of a shell.
        "/tmp/bash -lc 'git status'",
        "./bash -lc 'git status'",
        "bin/bash -lc 'git status'",
        "/usr/bin/../../tmp/bash -lc 'git status'",
        r"'C:\Windows\..\Temp\cmd.exe' /c dir",
        "C:/Windows/bash -lc 'git status'",
        // Nothing would be left to show.
        "bash -lc ''",
        "bash -lc ' '",
    ] {
        assert_eq!(script(line), line);
    }
}

#[test]
fn small_pieces_of_output_reach_the_window_at_its_own_pace() {
    let mut steps = Steps::new(Path::new("/proje"));
    for id in ["a", "b"] {
        let json = format!(r#"{{"type":"commandExecution","id":"{id}","command":"x"}}"#);
        item(&mut steps, false, &json);
    }
    assert!(steps.due(false).is_empty());
    let mut sent = vec![];
    for n in 0..5000 {
        delta(&mut steps, "a", &format!("{n}\n"));
        sent.extend(steps.due(false));
    }
    // The first piece is shown at once, then at most one copy per interval.
    assert_eq!(sent[0].output, "0");
    assert!(sent.len() < 500, "{}", sent.len());
    assert!(sent.iter().all(|t| t.id == "a"
        && t.kind == "commandExecution"
        && t.status == "Çalışıyor"
        && t.input.is_empty()));
    delta(&mut steps, "yok", "başka");
    delta(&mut steps, "a", "son");
    let rest = steps.due(true);
    assert!(rest.len() == 1 && rest[0].output.ends_with("4999\nson"));
    assert!(steps.due(true).is_empty());
    // A reply without the collected text keeps what was streamed.
    let done = item(
        &mut steps,
        true,
        r#"{"type":"commandExecution","id":"a","command":"x","exitCode":0}"#,
    );
    assert!(done.unwrap().output.ends_with("4999\nson"));
}

#[test]
fn a_file_change_names_every_file_and_keeps_its_diff() {
    let t = once(
        true,
        r#"{"type":"fileChange","id":"f","status":"completed","changes":[
        {"path":"/proje/src/ı.rs","kind":{"type":"update","move_path":"/proje/src/i.rs"},"diff":"@@ -1 +1 @@\n-a\n+\tb"},
        {"path":"/proje/yeni.txt","kind":{"type":"add"},"diff":"satır\n"}]}"#,
    );
    assert_eq!(
        t.input,
        "/proje/src/ı.rs → /proje/src/i.rs\n/proje/yeni.txt"
    );
    assert_eq!(
        t.patch,
        "/proje/src/ı.rs\n@@ -1 +1 @@\n-a\n+<U+0009>b\n--- /dev/null\n+++ b/yeni.txt\n@@ -0,0 +1,1 @@\n+satır"
    );
    assert_eq!(
        (t.name.as_str(), t.status.as_str()),
        ("Dosya değişikliği", "Tamamlandı")
    );
    assert_eq!((t.detail.as_str(), t.output.as_str()), ("", ""));
    let one = once(
        false,
        r#"{"type":"fileChange","id":"f","changes":[{"path":"/proje/src/a.rs","diff":"x"}]}"#,
    );
    assert_eq!(
        (one.detail.as_str(), one.input.as_str()),
        ("src/a.rs", "/proje/src/a.rs")
    );
}

/// Codex sends the bare text of a new and of a deleted file.
#[test]
fn a_new_file_is_told_with_its_lines_however_long_it_is() {
    let change = |path: &str, kind: &str, text: &str| {
        let (path, text) = (quote(path), quote(text));
        format!(r#"{{"path":{path},"kind":{{"type":"{kind}"}},"diff":{text}}}"#)
    };
    let list = "Adımlar:\n- kur\n+ çalıştır\n";
    let changes = [
        change("/proje/liste.md", "add", list),
        change("/proje/boş", "add", ""),
        change("/proje/eski", "delete", "a\nb\n"),
        change("/proje/uzun", "add", &"satır\n".repeat(90_000)),
    ];
    let json = |changes: &str| {
        format!(r#"{{"type":"fileChange","id":"f","status":"completed","changes":[{changes}]}}"#)
    };
    let patch = once(true, &json(&changes.join(","))).patch;
    assert!(patch.starts_with(
        "--- /dev/null\n+++ b/liste.md\n@@ -0,0 +1,3 @@\n+Adımlar:\n+- kur\n++ çalıştır\n\
         diff --git a/boş b/boş\nnew file mode 100644\n\
         --- a/eski\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n"
    ));
    assert!(patch.contains("b/uzun\nnew file mode 100644\nortak-count 90000 0\n"));
    let short = crate::stream::change::fit(&patch, 4096);
    for name in ["liste.md", "boş", "eski", "uzun"] {
        assert!(short.contains(name), "{name}: {short}")
    }
    assert!(short.contains(" 90000 0\n") && !short.contains("Adımlar: b/"));
}

#[test]
fn tool_calls_show_the_server_arguments_and_result() {
    let t = once(
        true,
        r#"{"type":"mcpToolCall","id":"m","server":"depo","tool":"ara","arguments":{"soru":"ı"},
        "status":"completed","durationMs":5,"result":{"content":[{"type":"text","text":"Bulundu"}],"structuredContent":{"n":1}}}"#,
    );
    assert_eq!(
        (t.name.as_str(), t.kind.as_str()),
        ("MCP aracı", "mcpToolCall")
    );
    assert_eq!(t.input, "depo · ara\n{\"soru\":\"ı\"}");
    assert_eq!((t.output.as_str(), t.duration), ("Bulundu", Some(5)));
    let t = once(
        true,
        r#"{"type":"mcpToolCall","id":"m","server":"depo","tool":"ara","arguments":null,
        "status":"completed","result":{"content":[],"structuredContent":{"n":1}}}"#,
    );
    assert_eq!(
        (t.input.as_str(), t.output.as_str()),
        ("depo · ara", r#"{"n":1}"#)
    );
    let t = once(
        true,
        r#"{"type":"mcpToolCall","id":"m","server":"depo","tool":"ara","arguments":{},
        "status":"failed","error":{"message":"Sunucu\nyok"}}"#,
    );
    assert_eq!(
        (t.status.as_str(), t.output.as_str()),
        ("Hata", "Sunucu\nyok")
    );
    let t = once(
        true,
        r#"{"type":"dynamicToolCall","id":"d","namespace":"ide","tool":"aç","arguments":{"x":1},
        "status":"completed","contentItems":[{"type":"inputText","text":"Açıldı"},{"type":"inputImage","imageUrl":"data:x"}]}"#,
    );
    assert_eq!(
        (t.input.as_str(), t.output.as_str()),
        ("ide · aç\n{\"x\":1}", "Açıldı\n[Görsel]")
    );
}

#[test]
fn searches_and_images_say_what_they_were_about() {
    let start = once(
        false,
        r#"{"type":"webSearch","id":"w","query":"","action":null}"#,
    );
    assert_eq!(
        (start.input.as_str(), start.status.as_str()),
        ("", "Çalışıyor")
    );
    for (action, input) in [
        (
            r#"{"type":"search","query":"bir","queries":["bir","iki"]}"#,
            "bir\niki",
        ),
        (r#"{"type":"search","query":"bir","queries":null}"#, "bir"),
        (
            r#"{"type":"openPage","url":"https://a.b/ç"}"#,
            "https://a.b/ç",
        ),
        (
            r#"{"type":"findInPage","pattern":"rust","url":"https://a.b"}"#,
            "rust\nhttps://a.b",
        ),
        (r#"{"type":"openPage","url":null}"#, "yedek"),
        ("null", "yedek"),
    ] {
        let json = format!(
            r#"{{"type":"webSearch","id":"w","query":"yedek","action":{action},
            "results":[{{"type":"text_result","title":"Başlık","url":"https://c.d","snippet":"-"}}]}}"#
        );
        let t = once(true, &json);
        assert_eq!(
            (t.input.as_str(), t.output.as_str()),
            (input, "Başlık\nhttps://c.d")
        );
        assert_eq!(t.name, "Arama");
    }
    let t = once(
        true,
        r#"{"type":"imageView","id":"i","path":"/proje/şekil.png"}"#,
    );
    assert_eq!(
        (t.label(), t.input.as_str()),
        ("Görsel inceleme", "/proje/şekil.png")
    );
    let t = once(
        true,
        r#"{"type":"imageGeneration","id":"g","status":"completed","revisedPrompt":"Bir kedi","savedPath":"/proje/kedi.png"}"#,
    );
    assert_eq!(
        (t.label(), t.input.as_str(), t.output.as_str()),
        ("Görsel oluşturma", "Bir kedi", "/proje/kedi.png")
    );
}

#[test]
fn other_items_make_no_step_and_running_ones_are_bounded() {
    let mut steps = Steps::new(Path::new("/proje"));
    for json in [
        r#"{"type":"agentMessage","id":"x","text":"-"}"#,
        r#"{"type":"collabAgentToolCall","id":"x"}"#,
        r#"{"type":"commandExecution","id":"","command":"ls"}"#,
        r#"{"type":"commandExecution","command":"ls"}"#,
        "{}",
    ] {
        assert_eq!(item(&mut steps, false, json), None);
    }
    for n in 0..1000 {
        let json = format!(r#"{{"type":"commandExecution","id":"{n}","command":"ls"}}"#);
        assert!(item(&mut steps, false, &json).is_some());
        delta(&mut steps, &n.to_string(), "x");
    }
    assert_eq!(steps.running.len(), RUNNING);
    assert_eq!(steps.due(true).len(), RUNNING);
}

fn refused(steps: &mut Steps, request: &str) -> Option<Tool> {
    steps.refused(&parse(request.as_bytes()).unwrap(), "Neden")
}

#[test]
fn a_refusal_belongs_to_the_step_that_asked() {
    let mut steps = Steps::new(Path::new("/proje"));
    let run = r#"{"type":"commandExecution","id":"c","command":"ls","status":"inProgress"}"#;
    item(&mut steps, false, run);
    delta(&mut steps, "c", "ilk");
    let ask =
        r#"{"method":"item/commandExecution/requestApproval","id":1,"params":{"itemId":"c"}}"#;
    // Only what is new: the window keeps the command it already shows. Output that
    // was still waiting comes along and does not make the step look running again.
    let expected = Tool {
        id: "c".into(),
        kind: "commandExecution".into(),
        status: "Reddedildi".into(),
        output: "ilk".into(),
        reason: "Neden".into(),
        ..Default::default()
    };
    assert_eq!(refused(&mut steps, ask), Some(expected));
    assert_eq!(steps.due(true), []);
    // One command can ask several times. What it prints later shows that it goes on.
    delta(&mut steps, "c", " son");
    let later = steps.due(true);
    assert_eq!(
        (later[0].status.as_str(), later[0].output.as_str()),
        ("Çalışıyor", "ilk son")
    );
    let unknown =
        r#"{"method":"item/fileChange/requestApproval","id":2,"params":{"itemId":"baska"}}"#;
    assert_eq!(refused(&mut steps, unknown), None);
    item(&mut steps, true, run);
    assert_eq!(refused(&mut steps, ask), None);
}

#[test]
fn a_permission_for_an_mcp_tool_finds_its_call_by_name() {
    let mut steps = Steps::new(Path::new("/proje"));
    let call = |id: &str, tool: &str| {
        format!(
            r#"{{"type":"mcpToolCall","id":"{id}","server":"depo","tool":"{tool}","arguments":{{"no":1}},"status":"inProgress"}}"#
        )
    };
    for (id, tool) in [("a", "ara"), ("b", "sil"), ("c", "sil")] {
        item(&mut steps, false, &call(id, tool));
    }
    let ask = |id: u8, server: &str| {
        format!(
            r#"{{"method":"mcpServer/elicitation/request","id":{id},"params":{{"serverName":"{server}","message":"Allow?","mode":"form",
            "_meta":{{"codex_approval_kind":"mcp_tool_call","tool_name":"sil","tool_params":{{"no":1}}}}}}}}"#
        )
    };
    let mut ids = [1, 2].map(|n| refused(&mut steps, &ask(n, "depo")).unwrap().id);
    ids.sort();
    assert_eq!(ids, ["b", "c"]);
    // Calls that run side by side are told apart by their arguments.
    let mut side = Steps::new(Path::new("/proje"));
    for n in 0..40 {
        let call = call(&n.to_string(), "sil").replace(r#""no":1"#, &format!(r#""no":{n}"#));
        item(&mut side, false, &call);
    }
    for n in [31, 7, 22] {
        let ask = ask(n, "depo").replace(r#""no":1"#, &format!(r#""no":{n}"#));
        assert_eq!(refused(&mut side, &ask).unwrap().id, n.to_string());
    }
    // No running call fits, so the request becomes a step of its own.
    for (n, server) in [(3, "depo"), (4, "başka")] {
        let step = refused(&mut steps, &ask(n, server)).unwrap();
        assert_eq!(
            (step.id, step.kind.as_str()),
            (format!("request {n}"), "permissions")
        );
        assert_eq!(step.input, format!("{server} · sil\n{{\"no\":1}}"));
    }
    let question = r#"{"method":"item/tool/requestUserInput","id":5,"params":{"itemId":"a","questions":[{"id":"mcp_tool_call_approval_a","question":"Allow?"}]}}"#;
    let step = refused(&mut steps, question).unwrap();
    assert_eq!((step.id.as_str(), step.kind.as_str()), ("a", "mcpToolCall"));
}

#[test]
fn a_request_without_a_step_shows_what_it_asked() {
    let mut steps = Steps::new(Path::new("/proje"));
    // A step that is still running must not be taken for the one that asked.
    item(
        &mut steps,
        false,
        r#"{"type":"commandExecution","id":"c","command":"ls","status":"inProgress"}"#,
    );
    for (request, id, label, input) in [
        (
            r#"{"method":"item/tool/requestUserInput","id":"x","params":{"itemId":"q","questions":[{"id":"1","question":"Hangi\u202e şema?","options":[{"label":"Eski","description":"Kalsın"},{"label":"Yeni","description":""}]}]}}"#,
            "q",
            "Soru",
            "Hangi şema?\n• Eski · Kalsın\n• Yeni",
        ),
        (
            r#"{"method":"item/permissions/requestApproval","id":8,"params":{"itemId":"p","reason":"Paket indir","permissions":{"network":{"enabled":true}}}}"#,
            "p",
            "İzin isteği",
            "Paket indir\n{\"network\":{\"enabled\":true}}",
        ),
        (
            r#"{"method":"item/commandExecution/requestApproval","id":7,"params":{"itemId":"network#https#ornek.test#443","command":null,"networkApprovalContext":{"host":"ornek.test","protocol":"https"}}}"#,
            "network#https#ornek.test#443",
            "İzin isteği",
            "ornek.test · https",
        ),
        (
            r#"{"method":"mcpServer/elicitation/request","id":9,"params":{"serverName":"depo","turnId":null,"mode":"url","message":"Giriş yap","url":"https://ornek.test/a"}}"#,
            "request 9",
            "Soru",
            "depo\nGiriş yap\nhttps://ornek.test/a",
        ),
        (
            r#"{"method":"mcpServer/elicitation/request","id":"é","params":{}}"#,
            "request \"é\"",
            "Soru",
            "",
        ),
    ] {
        let step = refused(&mut steps, request).expect(request);
        assert_eq!(
            (step.id.as_str(), step.label(), step.input.as_str()),
            (id, label, input)
        );
        assert_eq!(
            (step.status.as_str(), step.reason.as_str()),
            ("Reddedildi", "Neden")
        );
    }
    for request in [
        r#"{"method":"item/tool/call","id":1,"params":{"callId":"d","tool":"x"}}"#,
        r#"{"method":"currentTime/read","id":1,"params":{}}"#,
        r#"{"method":"item/commandExecution/requestApproval","id":1}"#,
    ] {
        assert_eq!(refused(&mut steps, request), None, "{request}");
    }
}
