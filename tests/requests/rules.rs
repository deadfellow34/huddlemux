//! "Engelli komutlar": what the user forbids is refused for every kind of assistant,
//! without a card and also where the assistant has full access.
use super::*;
use huddlemux_core::{connection::Profile, mode::Mode, rules::Rules};

/// Plays the lines with `git push` on the list of the user, all else as in `play`.
fn play(test: &str, connection: Connection, lines: &str, full: bool) -> Option<Window> {
    if !inside(test, lines, &[]) {
        return None;
    }
    let home = huddlemux_core::system::own().unwrap();
    let rules = Rules {
        allow: vec!["git push origin main".into()],
        deny: vec!["git push".into()],
    };
    rules.save().unwrap();
    let mut chat = Chat::at(connection, std::env::current_dir().unwrap(), None).unwrap();
    if full {
        chat.mode = Mode::Full
    }
    // Nobody is asked: a card would find no answer here.
    let mut window = Window::new(&chat, vec![Say::Now(Answer::Allow)], Some(LIMIT));
    window.end = Engine::default().send(&mut chat, &home, "dene", &mut window);
    assert_eq!(window.end, Ok(()));
    Some(window)
}
fn told(window: &Window) {
    let commands: Vec<_> = window.asked.iter().map(|a| a.detail.as_str()).collect();
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(commands[0].contains("ls"), "{commands:?}");
    // The step that asked for it says why.
    let steps = format!("{:?}", window.steps);
    assert!(steps.contains("engelli komutlar listende"), "{steps}");
}

#[test]
fn claude_code_runs_no_blocked_command() {
    let asks = |id: usize, command: &str| {
        format!(
            r#"{{"type":"control_request","request_id":"{id}","request":{{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"u{id}","input":{{"command":"{command}"}}}}}}"#
        )
    };
    let lines = [
        r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}"#.into(),
        r#"{"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"u1","name":"Bash","input":{"command":"cd a && GIT  push origin main"}}]}}"#.into(),
        asks(1, "cd a && GIT  push origin main"),
        "?".into(),
        asks(2, "ls"),
        "?".into(),
        r#"{"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#.into(),
    ];
    let test = "rules::claude_code_runs_no_blocked_command";
    let Some(window) = play(test, Connection::Claude, &lines.join("\n"), false) else {
        return;
    };
    told(&window);
    let answers = window.answers();
    assert!(answers[0].contains(r#""behavior":"deny""#), "{answers:?}");
    assert!(answers[1].contains(r#""behavior":"allow""#), "{answers:?}");
    // It asks nobody with full access, so it has the rule itself.
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let argv = fs::read_to_string(home.join("argv")).unwrap();
    assert!(argv.contains("Bash(*git push*)"), "{argv}");
}

#[test]
fn codex_runs_no_blocked_command_that_it_asks_for() {
    let asks = |id: usize, command: &str| {
        format!(
            r#"{{"method":"item/commandExecution/requestApproval","id":{id},"params":{{"threadId":"demo","turnId":"t","itemId":"c","startedAtMs":1,"kind":"command","command":"{command}","cwd":"/x"}}}}"#
        )
    };
    let lines = [
        r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"ls","status":"inProgress"}}}"#.into(),
        asks(1, "git push origin main"),
        "?".into(),
        asks(2, "ls"),
        "?".into(),
        r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#.into(),
    ];
    let test = "rules::codex_runs_no_blocked_command_that_it_asks_for";
    let Some(window) = play(test, Connection::Codex, &lines.join("\n"), false) else {
        return;
    };
    told(&window);
    assert_eq!(
        window.answers(),
        [
            r#"{"id":1,"result":{"decision":"decline"}}"#,
            r#"{"id":2,"result":{"decision":"accept"}}"#,
        ]
    );
}

#[test]
fn an_acp_agent_with_full_access_runs_no_blocked_command() {
    let asks = |id: usize, command: &str| {
        format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"session/request_permission","params":{{"sessionId":"demo","toolCall":{{"toolCallId":"{id}","kind":"execute","title":"Çalıştır","rawInput":{{"command":"{command}"}}}},"options":[{{"optionId":"evet","name":"Yes","kind":"allow_once"}},{{"optionId":"hayır","name":"No","kind":"reject_once"}}]}}}}"#
        )
    };
    let lines = [&asks(1, "git push"), "?", &asks(2, "ls"), "?"].join("\n");
    let test = "rules::an_acp_agent_with_full_access_runs_no_blocked_command";
    let agent = Connection::LocalAcp(Profile::OpenCode);
    let Some(window) = play(test, agent, &lines, true) else {
        return;
    };
    assert!(window.asked.is_empty(), "{:?}", window.asked);
    let answers = window.answers();
    assert!(answers[0].contains(r#""optionId":"hayır""#), "{answers:?}");
    assert!(answers[1].contains(r#""optionId":"evet""#), "{answers:?}");
}
