use super::super::{
    Entry,
    tests::{steps, told, whole},
};
use super::*;
use crate::{
    connection::Connection,
    json::{parse, quote},
    subscription::codex_steps,
};

mod borders;
mod older;

fn read(lines: &[String]) -> Vec<Entry> {
    whole(Connection::Codex, &lines.join("\n"))
}
fn row(kind: &str, payload: &str) -> String {
    format!(r#"{{"timestamp":"2026-12-20T07:40:00.000Z","type":"{kind}","payload":{payload}}}"#)
}
fn event(payload: &str) -> String {
    row("event_msg", payload)
}
fn record(payload: &str) -> String {
    row("response_item", payload)
}
fn item(item: &str) -> String {
    event(&format!(
        r#"{{"type":"item_completed","thread_id":"t","turn_id":"u","item":{item}}}"#
    ))
}
fn asks(text: &str) -> String {
    event(&format!(
        r#"{{"type":"user_message","message":{}}}"#,
        quote(text)
    ))
}
fn says(text: &str) -> String {
    event(&format!(
        r#"{{"type":"agent_message","message":{}}}"#,
        quote(text)
    ))
}
fn call(id: &str, name: &str, args: &str) -> String {
    record(&format!(
        r#"{{"type":"function_call","name":"{name}","call_id":"{id}","arguments":{}}}"#,
        quote(args)
    ))
}
fn custom(id: &str, name: &str, input: &str) -> String {
    record(&format!(
        r#"{{"type":"custom_tool_call","status":"completed","name":"{name}","call_id":"{id}","input":{}}}"#,
        quote(input)
    ))
}
fn output(id: &str, output: &str) -> String {
    record(&format!(
        r#"{{"type":"function_call_output","call_id":"{id}","output":{output}}}"#
    ))
}
fn one(lines: &[String]) -> Tool {
    let mut steps = steps(read(lines));
    assert_eq!(steps.len(), 1, "{steps:#?}");
    steps.remove(0)
}

#[test]
fn interrupted_turns_are_preserved_even_without_output_or_steps() {
    let start = || event(r#"{"type":"task_started","turn_id":"a"}"#);
    let stop = || event(r#"{"type":"turn_aborted","turn_id":"a","reason":"interrupted"}"#);
    let log = read(&[
        start(),
        item(r#"{"type":"UserMessage","content":[{"text":"devam"}]}"#),
        stop(),
        stop(),
        event(r#"{"type":"task_started","turn_id":"b"}"#),
        asks("devam"),
        stop(),
        says("bitti"),
        event(r#"{"type":"task_complete","turn_id":"b"}"#),
        event(r#"{"type":"turn_aborted","turn_id":"b"}"#),
        start(),
        stop(),
    ]);
    assert_eq!(
        told(&log),
        ["soru devam", "durduruldu", "soru devam", "yanıt bitti"]
    );
    assert_eq!(log[1].at, log[0].at);
    assert!(!log[1].user);
    let partial = read(&[
        asks("bir"),
        says("iki"),
        event(r#"{"type":"turn_aborted"}"#),
    ]);
    assert_eq!(told(&partial), ["soru bir", "yanıt iki", "durduruldu"]);
}

#[test]
fn a_turn_of_finished_items_comes_back_in_order() {
    let log = read(&[
        item(
            r#"{"type":"UserMessage","id":"1","content":[{"type":"text","text":"Testleri çalıştır"}]}"#,
        ),
        item(
            r#"{"type":"Reasoning","id":"2","summary_text":["**Plan**\n\nÖnce testler."],"raw_content":["Gizli"]}"#,
        ),
        record(
            r#"{"type":"reasoning","id":"2","summary":[{"type":"summary_text","text":"**Plan**\n\nÖnce testler."}],"content":[{"type":"reasoning_text","text":"Gizli"}],"encrypted_content":"Z2l6bGk="}"#,
        ),
        item(
            r#"{"type":"AgentMessage","id":"3","phase":"commentary","content":[{"type":"Text","text":"Testlere "},{"type":"Text","text":"bakıyorum."}]}"#,
        ),
        record(
            r#"{"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Testlere bakıyorum."}]}"#,
        ),
        // The model writes a script. Only what the script runs was shown.
        custom("s", "exec", "await tools.exec_command({cmd: 'cargo test'})"),
        item(
            r#"{"type":"CommandExecution","id":"exec-1","command":["/bin/zsh","-lc","cargo test"],"cwd":"/proje","aggregated_output":"hata\n","exit_code":101,"duration":{"secs":1,"nanos":250000000},"status":"failed","source":"unified_exec_startup"}"#,
        ),
        item(
            r#"{"type":"FileChange","id":"exec-2","status":"completed","stdout":"-","changes":{"/proje/src/a.rs":{"type":"update","unified_diff":"@@ -3 +3 @@\n-a\n+b\n","move_path":null}}}"#,
        ),
        record(
            r#"{"type":"custom_tool_call_output","call_id":"s","output":[{"type":"input_text","text":"Script completed"}]}"#,
        ),
        item(
            r#"{"type":"Extension","kind":"web.search","id":"exec-3","query":"rust","action":{"type":"search","query":"rust ı"},"results":[{"type":"text_result","title":"Başlık","url":"https://a.b"}]}"#,
        ),
        item(r#"{"type":"Extension","kind":"clock.sleep","id":"exec-4","durationMs":5}"#),
        item(r#"{"type":"SubAgentActivity","id":"exec-5"}"#),
        item(
            r#"{"type":"AgentMessage","id":"6","phase":"final_answer","content":[{"type":"Text","text":"Bir test kırık."}]}"#,
        ),
        record(
            r#"{"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":"Bir test kırık."}]}"#,
        ),
    ]);
    assert_eq!(
        told(&log),
        [
            "soru Testleri çalıştır",
            "düşünce **Plan**\n\nÖnce testler.",
            "not Testlere bakıyorum.",
            "Komut Hata 101: cargo test → hata",
            "Dosya değişikliği Tamamlandı: /proje/src/a.rs → ",
            "Arama Tamamlandı: rust ı → Başlık / https://a.b",
            "yanıt Bir test kırık.",
        ]
    );
    assert!(
        log.iter()
            .all(|e| e.at == crate::time::parse("2026-12-20T07:40:00Z"))
    );
    let steps = steps(log);
    assert_eq!(steps[0].duration, Some(1250));
    assert_eq!(steps[1].detail, "src/a.rs");
    assert_eq!(
        steps[1].patch,
        "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -3,1 +3,1 @@\n-a\n+b"
    );
}

#[test]
fn a_step_is_the_one_the_running_turn_showed() {
    // The same item as the log keeps it, and as the app server sends it.
    for (logged, live) in [
        (
            r#"{"type":"CommandExecution","id":"x","command":["/bin/zsh","-lc","echo 'a  b' | wc"],"aggregated_output":"1\n","exit_code":0,"duration":{"secs":0,"nanos":7000000},"status":"completed"}"#,
            r#"{"type":"commandExecution","id":"x","command":"/bin/zsh -lc \"echo 'a  b' | wc\"","aggregatedOutput":"1\n","exitCode":0,"durationMs":7,"status":"completed"}"#,
        ),
        (
            r#"{"type":"CommandExecution","id":"x","command":["git","status"],"aggregated_output":"","exit_code":-1,"status":"declined"}"#,
            r#"{"type":"commandExecution","id":"x","command":"git status","aggregatedOutput":"","exitCode":-1,"status":"declined"}"#,
        ),
        (
            r#"{"type":"CommandExecution","id":"x","command":["C:\\Windows\\System32\\cmd.exe","/c","dir \"a b\""],"aggregated_output":"x\r\n","exit_code":0,"status":"completed"}"#,
            r#"{"type":"commandExecution","id":"x","command":"'C:\\Windows\\System32\\cmd.exe' /c 'dir \"a b\"'","aggregatedOutput":"x\r\n","exitCode":0,"status":"completed"}"#,
        ),
        (
            r#"{"type":"CommandExecution","id":"x","command":["echo","it's",""],"aggregated_output":"","exit_code":0,"status":"completed"}"#,
            r#"{"type":"commandExecution","id":"x","command":"echo 'it'\\''s' ''","aggregatedOutput":"","exitCode":0,"status":"completed"}"#,
        ),
        (
            r#"{"type":"McpToolCall","id":"x","server":"depo","tool":"ara","arguments":{"no":1},"status":"completed","duration":{"secs":2,"nanos":0},"result":{"content":[{"type":"text","text":"Bulundu"},{"type":"image","data":"-"}],"structuredContent":{"n":1}}}"#,
            r#"{"type":"mcpToolCall","id":"x","server":"depo","tool":"ara","arguments":{"no":1},"status":"completed","durationMs":2000,"result":{"content":[{"type":"text","text":"Bulundu"},{"type":"image","data":"-"}],"structuredContent":{"n":1}}}"#,
        ),
        (
            r#"{"type":"McpToolCall","id":"x","server":"depo","tool":"ara","arguments":null,"status":"failed","error":{"message":"Sunucu yok"},"result":null}"#,
            r#"{"type":"mcpToolCall","id":"x","server":"depo","tool":"ara","arguments":null,"status":"failed","error":{"message":"Sunucu yok"}}"#,
        ),
        (
            r#"{"type":"DynamicToolCall","id":"x","namespace":"ide","tool":"aç","arguments":{"x":1},"status":"failed","success":false,"content_items":[{"type":"inputText","text":"Olmadı"}],"duration":{"secs":0,"nanos":0}}"#,
            r#"{"type":"dynamicToolCall","id":"x","namespace":"ide","tool":"aç","arguments":{"x":1},"status":"failed","contentItems":[{"type":"inputText","text":"Olmadı"}],"durationMs":0}"#,
        ),
        (
            r#"{"type":"WebSearch","id":"x","query":"yedek","action":{"type":"find_in_page","url":"https://a.b","pattern":"rust"}}"#,
            r#"{"type":"webSearch","id":"x","query":"yedek","action":{"type":"findInPage","url":"https://a.b","pattern":"rust"}}"#,
        ),
        (
            r#"{"type":"Extension","kind":"web.search","id":"x","query":"yedek","action":{"type":"openPage","url":"https://a.b"},"results":[]}"#,
            r#"{"type":"webSearch","id":"x","query":"yedek","action":{"type":"openPage","url":"https://a.b"},"results":[]}"#,
        ),
        (
            r#"{"type":"ImageView","id":"x","path":"/proje/şekil.png"}"#,
            r#"{"type":"imageView","id":"x","path":"/proje/şekil.png"}"#,
        ),
        (
            r#"{"type":"Extension","kind":"image_gen.generation","id":"x","status":"completed","revisedPrompt":"Bir kedi","savedPath":"/proje/kedi.png"}"#,
            r#"{"type":"imageGeneration","id":"x","status":"completed","revisedPrompt":"Bir kedi","savedPath":"/proje/kedi.png"}"#,
        ),
        (
            r#"{"type":"ImageGeneration","id":"x","status":"completed","revised_prompt":"Bir kedi","result":"AAAA","saved_path":"/proje/kedi.png"}"#,
            r#"{"type":"imageGeneration","id":"x","status":"completed","revisedPrompt":"Bir kedi","savedPath":"/proje/kedi.png"}"#,
        ),
    ] {
        let live = parse(live.as_bytes()).unwrap();
        let live = codex_steps::step(Path::new("/proje"), true, &live).unwrap();
        assert_eq!(one(&[item(logged)]), live);
    }
}

#[test]
fn a_log_with_items_shows_only_them_and_what_was_cut_off() {
    let ready = item(r#"{"type":"Reasoning","id":"r","summary_text":[]}"#);
    let failed = output("a", r#""failed to parse function arguments""#);
    let (command, script) = (
        call("a", "exec_command", r#"{"cmd":"ls"}"#),
        custom("s", "exec", "-"),
    );
    let shown = |lines: &[&String]| {
        told(&read(
            &lines.iter().map(|l| l.to_string()).collect::<Vec<_>>(),
        ))
    };
    // Neither a script nor a call that never ran had a step in the window.
    assert_eq!(
        shown(&[&script, &command, &failed, &ready]),
        Vec::<String>::new()
    );
    let search = record(
        r#"{"type":"web_search_call","status":"completed","action":{"type":"search","query":"x"}}"#,
    );
    assert_eq!(shown(&[&ready, &search]), Vec::<String>::new());
    assert_eq!(
        shown(&[&ready, &script, &command]),
        ["Komut Durduruldu: ls → "]
    );
    let done = item(
        r#"{"type":"CommandExecution","id":"a","command":["/bin/sh","-lc","ls"],"aggregated_output":"a.rs","exit_code":0,"status":"completed"}"#,
    );
    let goes_on = output("a", r#""Process running with session ID 1\nOutput:\n""#);
    let ended = output("a", r#""Process exited with code 0\nOutput:\n-""#);
    // The item counts, wherever it stands and whatever the model was told.
    for lines in [
        [&ready, &command, &done, &goes_on],
        [&ready, &command, &goes_on, &done],
        [&ready, &command, &done, &ended],
        [&ready, &command, &ended, &done],
    ] {
        assert_eq!(shown(&lines), ["Komut Tamamlandı 0: ls → a.rs"]);
    }
    // A look at a command is no step of its own in this form either.
    let look = item(
        r#"{"type":"CommandExecution","id":"b","command":["/bin/sh","-lc","ls"],"source":"unified_exec_interaction","exit_code":0,"status":"completed"}"#,
    );
    assert_eq!(
        shown(&[&command, &done, &look]),
        ["Komut Tamamlandı 0: ls → a.rs"]
    );
    let (poll, last) = (
        call("b", "write_stdin", r#"{"session_id":1}"#),
        output("b", r#""Process exited with code 0\nOutput:\n-""#),
    );
    assert_eq!(
        shown(&[&ready, &command, &goes_on, &poll, &last]),
        Vec::<String>::new()
    );
    // A tool of the client is known by name only to the item.
    let own = call("c", "aç", r#"{"x":1}"#);
    let run = item(
        r#"{"type":"DynamicToolCall","id":"c","tool":"aç","arguments":{"x":1},"status":"completed","success":true,"content_items":[{"type":"inputText","text":"Açıldı"}]}"#,
    );
    assert_eq!(shown(&[&ready, &own]), Vec::<String>::new());
    assert_eq!(
        shown(&[&ready, &own, &run]),
        ["Araç Tamamlandı: aç / {\"x\":1} → Açıldı"]
    );
}

#[test]
fn calls_that_were_no_steps_leave_no_trace() {
    let mut lines = vec![];
    for (i, name) in [
        "spawn_agent",
        "wait_agent",
        "send_message",
        "request_user_input",
        "sleep",
    ]
    .iter()
    .enumerate()
    {
        lines.push(call(&i.to_string(), name, r#"{"message":"x"}"#));
        lines.push(output(&i.to_string(), r#""x""#));
    }
    for kind in [
        "collab_agent_spawn_end",
        "token_count",
        "turn_diff",
        "context_compacted",
        "turn_aborted",
        "task_complete",
    ] {
        lines.push(event(&format!(
            r#"{{"type":"{kind}","call_id":"k","message":"x"}}"#
        )));
    }
    // Old messages, instructions and the context of a turn stand here.
    lines.push(row(
        "compacted",
        &format!(
            r#"{{"message":"Özet","replacement_history":[{}]}}"#,
            call("x", "shell", r#"{"command":["ls"]}"#)
        ),
    ));
    lines.push(row("turn_context", r#"{"cwd":"/proje"}"#));
    lines.push(record(r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>"}]}"#));
    assert_eq!(read(&lines), []);
}

#[test]
fn a_plan_and_its_changes_are_shown_once() {
    let plan = |a: &str, b: &str| {
        format!(r#"{{"plan":[{{"step":"Şema","status":"{a}"}},{{"step":"Test","status":"{b}"}}]}}"#)
    };
    let sent = |id: &str, plan: &str| {
        [
            call(id, "update_plan", plan),
            event(&plan.replacen('{', r#"{"type":"plan_update","#, 1)),
            output(id, r#""Plan updated""#),
        ]
    };
    // Some logs have the call, some the event, and some have both.
    let mut lines = vec![asks("Başla")];
    lines.extend(sent("a", &plan("in_progress", "pending"))[..1].to_vec());
    lines.extend(sent("b", &plan("completed", "in_progress"))[1..].to_vec());
    lines.extend(sent("c", &plan("completed", "completed")));
    lines.push(item(
        r#"{"type":"Plan","id":"p","text":"1. Şema\n2. Test"}"#,
    ));
    // Nothing in it is new, but every turn shows its own list.
    lines.push(asks("Sürdür"));
    lines.extend(sent("d", &plan("completed", "completed")));
    assert_eq!(
        told(&read(&lines)),
        [
            "soru Başla",
            "plan Sürüyor · Şema, Bekliyor · Test",
            "plan Tamamlandı · Şema, Sürüyor · Test",
            "plan Tamamlandı · Şema, Tamamlandı · Test",
            "not 1. Şema\n2. Test",
            "soru Sürdür",
            "plan Tamamlandı · Şema, Tamamlandı · Test",
        ]
    );
}

#[test]
fn only_the_summary_of_the_reasoning_is_shown() {
    let part = |text: &str| event(&format!(r#"{{"type":"agent_reasoning","text":"{text}"}}"#));
    let both = r#"{"type":"reasoning","summary":[{"type":"summary_text","text":"Bir"},{"type":"summary_text","text":"İki"}],"content":[{"type":"reasoning_text","text":"Gizli"}],"encrypted_content":"Gizli"}"#;
    let raw = event(r#"{"type":"agent_reasoning_raw_content","text":"Gizli"}"#);
    let empty = record(r#"{"type":"reasoning","summary":[],"encrypted_content":"Gizli"}"#);
    let log = read(&[
        part("Bir"),
        part("İki"),
        record(both),
        raw,
        empty,
        record(both),
    ]);
    // The last record is a second thought, not another form of the first.
    assert_eq!(
        told(&log),
        ["düşünce Bir", "düşünce İki", "düşünce Bir\n\nİki"]
    );
}

#[test]
fn a_message_that_is_no_answer_becomes_a_remark() {
    let told_by_event = |phase: &str, text: &str| {
        event(&format!(
            r#"{{"type":"agent_message",{phase}"message":"{text}"}}"#
        ))
    };
    let told_by_item = |phase: &str, text: &str| {
        item(&format!(
            r#"{{"type":"AgentMessage","id":"1",{phase}"content":[{{"type":"Text","text":"{text}"}}]}}"#
        ))
    };
    let commentary = r#""phase":"commentary","#;
    let log = read(&[
        told_by_event(commentary, "Bakıyorum"),
        told_by_item(commentary, "Bakıyorum"),
        told_by_item("", "Evresiz"),
        // Said a second time, so it is shown a second time.
        told_by_item(commentary, "Bakıyorum"),
        // The page shows this event. The item says the same.
        told_by_event("", "Buldum"),
        told_by_item(commentary, "Buldum"),
    ]);
    assert_eq!(
        told(&log),
        [
            "not Bakıyorum",
            "not Evresiz",
            "not Bakıyorum",
            "yanıt Buldum"
        ]
    );
}

#[test]
fn records_of_an_unknown_shape_do_no_harm() {
    let mut lines = [
        "null",
        "7",
        "{}",
        "{",
        r#"{"type":"event_msg"}"#,
        r#"{"type":"response_item","payload":[1]}"#,
    ]
    .map(String::from)
    .to_vec();
    for payload in ["null", "[]", r#""x""#, "{}", r#"{"type":7}"#] {
        lines.extend([event(payload), record(payload), item(payload)]);
    }
    for kind in [
        "exec_command_end",
        "patch_apply_end",
        "mcp_tool_call_end",
        "web_search_end",
        "item_completed",
        "plan_update",
        "agent_reasoning",
    ] {
        lines.push(event(&format!(r#"{{"type":"{kind}","call_id":{{}},"changes":[1],"invocation":3,"result":"x","action":[],"item":[],"plan":{{}},"text":[]}}"#)));
    }
    for kind in [
        "function_call",
        "custom_tool_call",
        "local_shell_call",
        "function_call_output",
        "reasoning",
    ] {
        lines.push(record(&format!(r#"{{"type":"{kind}","name":["x"],"call_id":7,"arguments":[],"input":{{}},"action":"x","output":{{}},"summary":[[],1]}}"#)));
    }
    assert_eq!(read(&lines), []);
    let long = "x".repeat(600);
    assert_eq!(read(&[call(&long, "shell", r#"{"command":"ls"}"#)]), []);
    // Known names with useless values are steps that say little.
    let odd = [
        call("a", "shell", "kırık"),
        call("b", "apply_patch", r#"{"input":7}"#),
        call("c", "view_image", "[]"),
        output("a", r#"[null,{"type":"input_text"},7]"#),
        output("b", "7"),
        output("c", r#"{"x":1}"#),
        event(
            r#"{"type":"exec_command_end","call_id":"d","command":[7,null],"exit_code":"x","duration":{"secs":-1}}"#,
        ),
        event(
            r#"{"type":"patch_apply_end","call_id":"e","changes":{"x":7,"y":{},"z":{"type":"update","unified_diff":"@@ -x +y @@\n+a\n@@"}}}"#,
        ),
        event(r#"{"type":"mcp_tool_call_end","call_id":"f","result":{"Ok":7}}"#),
    ];
    let steps = steps(read(&odd));
    assert_eq!(steps.len(), 6);
    assert!(steps.iter().all(|t| t.status != RUNNING));
    // What the model wrote is shown as it is when it cannot be read.
    let asked = steps.iter().map(|t| t.input.as_str()).collect::<Vec<_>>();
    assert_eq!(asked[..3], ["kırık", r#"{"input":7}"#, "[]"]);
}
