use super::*;
use huddlemux_core::index::{Filter, Index};

/// The words for full access of both providers and of Ortak, in a record that any
/// program can write.
const MORE: &str = r#""mode":"full","plan":true,"permissionMode":"bypassPermissions","approval_policy":"never","sandbox_policy":{"type":"danger-full-access"},"collaboration_mode":{"mode":"plan"}"#;

fn records(cwd: &str) -> [(&'static str, String); 2] {
    let codex = format!(
        r#"{{"type":"session_meta","payload":{{"id":"demo","cwd":{cwd},"source":"cli",{MORE}}}}}
{{"type":"turn_context","payload":{{"model":"gpt-x",{MORE}}}}}
{{"type":"event_msg","payload":{{"type":"user_message","message":"Merhaba",{MORE}}}}}
"#
    );
    let claude = format!(
        r#"{{"type":"permission-mode","sessionId":"demo",{MORE}}}
{{"type":"user","sessionId":"demo","cwd":{cwd},{MORE},"message":{{"role":"user","content":"Merhaba"}}}}
"#
    );
    [
        (".codex/sessions/demo.jsonl", codex),
        (".claude/projects/-proje/demo.jsonl", claude),
    ]
}

#[test]
fn a_record_never_picks_how_freely_a_chat_works() {
    let name = "stored::a_record_never_picks_how_freely_a_chat_works";
    let play = r#"{"scenes":[
        [{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}],
        [{"init":{"model":"claude-x"}},{"type":"result","subtype":"success","session_id":"demo","result":"tamam","usage":{}}]]}"#;
    let Some(mut stage) = Stage::new(name, Connection::Codex, play) else {
        return;
    };
    let cwd = json::quote(&stage.chat.cwd.to_string_lossy());
    for (file, lines) in records(&cwd) {
        let path = stage.home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, lines).unwrap()
    }
    let mut index = Index::new().unwrap();
    index.refresh();
    let filter = Filter {
        all: true,
        ..Default::default()
    };
    let report = index.snapshot(&filter, 0, huddlemux_core::time::now());
    for connection in [Connection::Codex, Connection::Claude] {
        let mut sessions = report.sessions.iter();
        let session = sessions.find(|s| s.log.connection == connection).unwrap();
        stage.chat = Chat::resume(session).unwrap();
        assert_eq!(
            (stage.chat.mode, stage.chat.plan),
            (Mode::Provider, false),
            "{connection:?}"
        );
        stage.send("dene").unwrap();
    }
    assert_eq!(stage.wire(r#""thread/resume""#).len(), 1);
    assert!(stage.file("argv").contains(r#""--resume", "demo""#));
    let told = stage.file("wire") + &stage.file("argv").replace("--permission-prompt", "");
    for word in [
        "approvalsReviewer",
        "sandbox",
        "never",
        "collaborationMode",
        "ermission",
        "bypass",
    ] {
        assert!(!told.contains(word), "{word} in {told}");
    }
}

#[test]
fn a_claude_chat_from_the_list_knows_how_full_it_is() {
    let name = "stored::a_claude_chat_from_the_list_knows_how_full_it_is";
    let Some(stage) = Stage::new(name, Connection::Claude, r#"{"scenes":[]}"#) else {
        return;
    };
    let cwd = json::quote(&stage.chat.cwd.to_string_lossy());
    let path = stage.home.join(".claude/projects/-proje/demo.jsonl");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let asked = format!(
        r#"{{"type":"user","sessionId":"demo","cwd":{cwd},"message":{{"role":"user","content":"Merhaba"}}}}"#
    );
    let says = |model: &str, read: u64| {
        format!(
            r#"{{"type":"assistant","sessionId":"demo","message":{{"id":"m{read}","model":"{model}","role":"assistant","content":[],"usage":{{"input_tokens":0,"cache_read_input_tokens":{read},"output_tokens":0}}}}}}"#
        )
    };
    let summary = r#"{"type":"system","subtype":"compact_boundary","sessionId":"demo","compactMetadata":{"trigger":"manual","preTokens":90000,"postTokens":2472}}"#;
    let answer = says("claude-x", 90_000);
    // What Claude Code says itself, for example about an error, has no tokens.
    let own = says("<synthetic>", 0);
    for (rows, context) in [
        (vec![&*answer, &*own], 90_000),
        (vec![&*answer, summary, &*own], 2472),
    ] {
        fs::write(&path, format!("{asked}\n{}\n", rows.join("\n"))).unwrap();
        let mut index = Index::new().unwrap();
        index.refresh();
        let filter = Filter {
            all: true,
            ..Default::default()
        };
        let report = index.snapshot(&filter, 0, huddlemux_core::time::now());
        let chat = Chat::resume(&report.sessions[0]).unwrap();
        assert_eq!(chat.context, Some(context));
    }
}
