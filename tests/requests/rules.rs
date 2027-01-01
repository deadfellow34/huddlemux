//! "Engelli komutlar": what the user forbids is refused for every kind of assistant,
//! without a card and also where the assistant has full access.
use super::*;
use huddlemux_core::{connection::Profile, rules::Rules};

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
    Rules::change(&Rules::default(), &rules).unwrap();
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
    let lines = [&acp_asks(1, "git push"), "?", &acp_asks(2, "ls"), "?"].join("\n");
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
/// Its agent goes on by itself after the answer and asks, and nobody listens there. A line that
/// is too tangled to compare is turned down too, because nobody can be asked.
#[test]
fn an_acp_agent_that_works_alone_runs_no_blocked_command() {
    let lines = [
        "=",
        &acp_asks(1, "cd a && git push"),
        "?",
        &acp_asks(2, "ls"),
        "?",
        &acp_asks(3, &format!("echo {TANGLED}")),
        "?",
    ]
    .join("\n");
    let test = "rules::an_acp_agent_that_works_alone_runs_no_blocked_command";
    if !inside(test, &lines, &[]) {
        return;
    }
    let home = huddlemux_core::system::own().unwrap();
    let rules = Rules {
        deny: vec!["git push".into()],
        ..Rules::default()
    };
    Rules::change(&Rules::default(), &rules).unwrap();
    let agent = Connection::LocalAcp(Profile::OpenCode);
    let mut chat = Chat::at(agent, std::env::current_dir().unwrap(), None).unwrap();
    chat.mode = Mode::Full;
    let mut window = Window::new(&chat, vec![], Some(LIMIT));
    let mut engine = Engine::default();
    engine.heeds = true;
    engine.send(&mut chat, &home, "dene", &mut window).unwrap();
    let start = Instant::now();
    while window.answers().len() < 3 {
        assert!(start.elapsed() < LIMIT, "{:?}", window.answers());
        engine.idle(&mut window.hud);
        if engine.speaks() {
            engine.unheard()
        }
        thread::sleep(Duration::from_millis(5))
    }
    let answers = window.answers();
    assert!(
        answers[0].contains(r#""outcome":"cancelled""#),
        "{answers:?}"
    );
    assert!(answers[1].contains(r#""optionId":"evet""#), "{answers:?}");
    assert!(
        answers[2].contains(r#""outcome":"cancelled""#),
        "{answers:?}"
    );
    // The next answer says why, each time in its own words.
    engine.send(&mut chat, &home, "devam", &mut window).unwrap();
    let why: Vec<_> = window.steps.iter().map(|s| &*s.reason).collect();
    let why: Vec<_> = why.into_iter().filter(|why| !why.is_empty()).collect();
    assert_eq!(why.len(), 2, "{why:?}");
    assert!(why[0].contains("engelli komutlar listende"), "{why:?}");
    assert!(
        why[1].contains("karşılaştırılamayacak kadar karışık"),
        "{why:?}"
    );
}
/// Its request waits when the next message is sent. The mode of that message counts.
#[test]
fn full_access_that_the_next_message_takes_back_allows_nothing() {
    let asks = r#"{"jsonrpc":"2.0","id":1,"method":"session/request_permission","params":{"sessionId":"demo","toolCall":{"toolCallId":"1","kind":"execute","title":"ls","rawInput":{"command":"ls"}},"options":[{"optionId":"evet","name":"Yes","kind":"allow_once"},{"optionId":"hayır","name":"No","kind":"reject_once"}]}}"#;
    let lines = ["=", asks, "?"].join("\n");
    let test = "rules::full_access_that_the_next_message_takes_back_allows_nothing";
    if !inside(test, &lines, &[]) {
        return;
    }
    let home = huddlemux_core::system::own().unwrap();
    for (next, wanted) in [
        (Mode::Full, r#""optionId":"evet""#),
        (Mode::Ask, r#""outcome":"cancelled""#),
    ] {
        let agent = Connection::LocalAcp(Profile::OpenCode);
        let mut chat = Chat::at(agent, std::env::current_dir().unwrap(), None).unwrap();
        chat.mode = Mode::Full;
        let mut window = Window::new(&chat, vec![], Some(LIMIT));
        let mut engine = Engine::default();
        engine.heeds = true;
        engine.send(&mut chat, &home, "dene", &mut window).unwrap();
        let start = Instant::now();
        while !engine.speaks() {
            assert!(start.elapsed() < LIMIT, "it does not ask");
            engine.idle(&mut window.hud);
            thread::sleep(Duration::from_millis(5))
        }
        chat.mode = next;
        engine.send(&mut chat, &home, "devam", &mut window).unwrap();
        let answers = window.answers();
        let answer = answers.last().unwrap();
        assert!(answer.contains(wanted), "{next:?}: {answers:?}");
    }
}
/// Nobody can say what stands in such a line, so the user is asked, also where the assistant
/// has full access or the line is on the list of allowed commands.
fn too_tangled(test: &str, connection: Connection, lines: &[&str], yes: &str) {
    let lines = lines.join("\n").replace("LINE", TANGLED);
    let test = format!("rules::{test}");
    let Some(window) = play(&test, connection, &lines, true) else {
        return;
    };
    let cards: Vec<_> = window.asked.iter().map(|a| a.detail.as_str()).collect();
    assert!(
        cards.len() == 1 && cards[0].contains("echo {a,b}"),
        "{cards:?}"
    );
    let answers = window.answers();
    assert!(answers[0].contains(yes), "{answers:?}");
    let why: Vec<_> = window.steps.iter().map(|s| &*s.reason).collect();
    assert!(why.iter().all(|why| why.is_empty()), "{why:?}");
}
/// It stands for more words than anybody looks at.
const TANGLED: &str = concat!(
    "{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}",
    "{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}{a,b}"
);
#[test]
fn claude_code_asks_about_a_line_that_is_too_tangled_to_compare() {
    let lines = [
        r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}"#,
        r#"{"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"u1","name":"Bash","input":{"command":"echo LINE"}}]}}"#,
        r#"{"type":"control_request","request_id":"1","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"u1","input":{"command":"echo LINE"}}}"#,
        "?",
        r#"{"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#,
    ];
    let test = "claude_code_asks_about_a_line_that_is_too_tangled_to_compare";
    too_tangled(test, Connection::Claude, &lines, r#""behavior":"allow""#);
}
#[test]
fn codex_asks_about_a_line_that_is_too_tangled_to_compare() {
    let lines = [
        r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"echo LINE","status":"inProgress"}}}"#,
        r#"{"method":"item/commandExecution/requestApproval","id":1,"params":{"threadId":"demo","turnId":"t","itemId":"c","startedAtMs":1,"kind":"command","command":"echo LINE","cwd":"/x"}}"#,
        "?",
        r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#,
    ];
    let test = "codex_asks_about_a_line_that_is_too_tangled_to_compare";
    let yes = r#""decision":"accept""#;
    too_tangled(test, Connection::Codex, &lines, yes);
}
#[test]
fn an_acp_agent_with_full_access_asks_about_a_line_that_is_too_tangled_to_compare() {
    let asks = acp_asks(1, "echo LINE");
    let test = "an_acp_agent_with_full_access_asks_about_a_line_that_is_too_tangled_to_compare";
    let agent = Connection::LocalAcp(Profile::OpenCode);
    too_tangled(test, agent, &[&asks, "?"], r#""optionId":"evet""#);
}
/// The user gives full access while two cards are open. It answers the plain one.
#[test]
fn full_access_does_not_answer_the_card_of_a_tangled_line() {
    let lines = [
        &acp_asks(1, &format!("echo {TANGLED}")),
        &acp_asks(2, "ls"),
        "?",
        "?",
    ];
    let test = "rules::full_access_does_not_answer_the_card_of_a_tangled_line";
    if !inside(test, &lines.join("\n"), &[]) {
        return;
    }
    let home = huddlemux_core::system::own().unwrap();
    let rules = Rules {
        deny: vec!["git push".into()],
        ..Rules::default()
    };
    Rules::change(&Rules::default(), &rules).unwrap();
    let agent = Connection::LocalAcp(Profile::OpenCode);
    let mut chat = Chat::at(agent, std::env::current_dir().unwrap(), None).unwrap();
    let no = Say::After(Duration::from_secs(1), Answer::Deny);
    let mut window = Window::new(&chat, vec![no, Say::Late(Answer::Deny)], Some(LIMIT));
    window.pick = Some(Mode::Full);
    let end = Engine::default().send(&mut chat, &home, "dene", &mut window);
    assert_eq!(end, Ok(()));
    let answers = window.answers();
    let of = |id: usize| {
        let id = format!(r#""id":{id},"#);
        answers.iter().find(|a| a.contains(&id)).unwrap()
    };
    assert!(of(2).contains(r#""optionId":"evet""#), "{answers:?}");
    assert!(of(1).contains(r#""optionId":"hayır""#), "{answers:?}");
}
/// Another window blocks one of the two while their cards are open here.
fn blocks_meanwhile(test: &str, says: fn() -> Say, pick: Mode) {
    let lines = [&acp_asks(1, "git push"), &acp_asks(2, "ls"), "?", "?"];
    if !inside(test, &lines.join("\n"), &[]) {
        return;
    }
    let home = huddlemux_core::system::own().unwrap();
    let agent = Connection::LocalAcp(Profile::OpenCode);
    let mut chat = Chat::at(agent, std::env::current_dir().unwrap(), None).unwrap();
    let mut window = Window::new(&chat, vec![says(), says()], Some(LIMIT));
    window.pick = Some(pick);
    window.meanwhile = || {
        let rules = Rules {
            deny: vec!["git push".into()],
            ..Rules::default()
        };
        Rules::change(&Rules::default(), &rules).unwrap();
    };
    let end = Engine::default().send(&mut chat, &home, "dene", &mut window);
    assert_eq!(end, Ok(()));
    let answers = window.answers();
    let of = |id: usize| {
        let id = format!(r#""id":{id},"#);
        answers.iter().find(|a| a.contains(&id)).unwrap()
    };
    assert!(of(1).contains(r#""optionId":"hayır""#), "{answers:?}");
    assert!(of(2).contains(r#""optionId":"evet""#), "{answers:?}");
    let steps = format!("{:?}", window.steps);
    assert!(steps.contains("engelli komutlar listende"), "{steps}");
}
#[test]
fn full_access_does_not_answer_the_card_of_a_command_that_is_blocked_by_now() {
    let test = "rules::full_access_does_not_answer_the_card_of_a_command_that_is_blocked_by_now";
    blocks_meanwhile(test, || Say::Late(Answer::Deny), Mode::Full);
}
#[test]
fn a_yes_of_the_user_does_not_run_a_command_that_is_blocked_by_now() {
    let test = "rules::a_yes_of_the_user_does_not_run_a_command_that_is_blocked_by_now";
    let yes = || Say::After(Duration::from_secs(1), Answer::Allow);
    blocks_meanwhile(test, yes, Mode::Provider);
}

/// Plays one request while the file of the rules is damaged.
fn unread(test: &str, connection: Connection, lines: &str) -> Option<Window> {
    if !inside(test, lines, &[]) {
        return None;
    }
    let home = huddlemux_core::system::own().unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("command-rules.json"), r#"{"deny":["git pu"#).unwrap();
    let mut chat = Chat::at(connection, std::env::current_dir().unwrap(), None).unwrap();
    chat.mode = Mode::Full;
    let mut window = Window::new(&chat, vec![Say::Now(Answer::Deny)], Some(LIMIT));
    window.end = Engine::default().send(&mut chat, &home, "dene", &mut window);
    Some(window)
}
#[test]
fn full_access_asks_the_user_while_the_rules_cannot_be_read() {
    let test = "rules::full_access_asks_the_user_while_the_rules_cannot_be_read";
    let agent = Connection::LocalAcp(Profile::OpenCode);
    let lines = [&acp_asks(1, "git push"), "?"].join("\n");
    let Some(window) = unread(test, agent, &lines) else {
        return;
    };
    assert_eq!(window.end, Ok(()));
    assert_eq!(window.asked.len(), 1, "{:?}", window.asked);
    let answers = window.answers();
    assert!(answers[0].contains(r#""optionId":"hayır""#), "{answers:?}");
}
/// With full access it asks nobody, so nobody could hold a command back.
#[test]
fn claude_code_does_not_start_without_rules_that_cannot_be_read() {
    let test = "rules::claude_code_does_not_start_without_rules_that_cannot_be_read";
    let line = r#"{"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#;
    let Some(window) = unread(test, Connection::Claude, line) else {
        return;
    };
    let end = format!("{:?}", window.end);
    assert!(end.contains("Komut kuralların okunamadı"), "{end}");
}
fn acp_asks(id: usize, command: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"session/request_permission","params":{{"sessionId":"demo","toolCall":{{"toolCallId":"{id}","kind":"execute","title":"Çalıştır","rawInput":{{"command":"{command}"}}}},"options":[{{"optionId":"evet","name":"Yes","kind":"allow_once"}},{{"optionId":"hayır","name":"No","kind":"reject_once"}}]}}}}"#
    )
}
