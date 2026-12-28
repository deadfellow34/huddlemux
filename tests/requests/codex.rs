use super::*;

/// A request of the running turn, with an answer to wait for.
fn asks(id: usize, method: &str, params: &str) -> String {
    format!(
        r#"{{"method":"{method}","id":{id},"params":{{"threadId":"demo","turnId":"t",{params}}}}}"#
    )
}
fn command(id: usize, command: &str) -> String {
    let params = format!(
        r#""itemId":"c","startedAtMs":1,"kind":"command","command":"{command}","cwd":"/x","proposedExecpolicyAmendment":["ls"]"#
    );
    asks(id, "item/commandExecution/requestApproval", &params)
}
const STARTED: &str = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"ls","status":"inProgress"}}}"#;
const END: &str = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#;
fn delta(text: &str) -> String {
    format!(
        r#"{{"method":"item/agentMessage/delta","params":{{"threadId":"demo","turnId":"t","itemId":"a","delta":"{text}"}}}}"#
    )
}
fn mcp(id: usize, persist: &str) -> String {
    let params = format!(
        r#""serverName":"depo","mode":"form","message":"Allow?","_meta":{{"codex_approval_kind":"mcp_tool_call","tool_name":"sil","tool_params":{{"id":7}}{persist}}},"requestedSchema":{{"type":"object","properties":{{}}}}"#
    );
    asks(id, "mcpServer/elicitation/request", &params)
}
/// Every request is followed by the wait for its answer.
fn script(lines: &[String]) -> String {
    let answered = |l: &String| {
        let step = l.contains("item/started") || l.contains("item/completed");
        let wait = if l.contains(r#""id":"#) && !step {
            "\n?"
        } else {
            ""
        };
        format!("{l}{wait}")
    };
    lines.iter().map(answered).collect::<Vec<_>>().join("\n")
}

#[test]
fn every_permission_gets_the_answer_of_the_user() {
    let change = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"fileChange","id":"f","status":"inProgress","changes":[{"path":"a.txt","kind":{"type":"add"},"diff":"bir"}]}}}"#;
    let access = r#""itemId":"p","cwd":"/x","reason":"Test","permissions":{"network":{"enabled":true},"fileSystem":{"write":["/y"]}}"#;
    let lines = [
        STARTED.into(),
        change.into(),
        command(1, "ls"),
        command(2, "ls -la"),
        command(3, "rm a"),
        asks(4, "item/fileChange/requestApproval", r#""itemId":"f""#),
        asks(
            5,
            "item/commandExecution/requestApproval",
            r#""itemId":"network#https#ornek.test#443","networkApprovalContext":{"host":"ornek.test","protocol":"https"}"#,
        ),
        asks(6, "item/permissions/requestApproval", access),
        asks(7, "item/permissions/requestApproval", access),
        mcp(8, r#","persist":["session","always"]"#),
        mcp(9, ""),
        mcp(10, ""),
        END.into(),
    ];
    let Some(turn) = play(
        "codex::every_permission_gets_the_answer_of_the_user",
        Connection::Codex,
        &script(&lines),
        vec![
            Say::Now(Answer::Allow),
            Say::Now(Answer::Session),
            Say::Now(note("Önce yedekle.")),
            Say::Now(Answer::Session),
            Say::Now(Answer::Allow),
            Say::Now(Answer::Allow),
            // Was not offered, so it is a no.
            Say::Now(Answer::Session),
            Say::Now(Answer::Session),
            Say::Now(Answer::Allow),
            Say::Now(Answer::Session),
        ],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(
        turn.answers(),
        [
            r#"{"id":1,"result":{"decision":"accept"}}"#,
            r#"{"id":2,"result":{"decision":"acceptForSession"}}"#,
            r#"{"id":3,"result":{"decision":"decline"}}"#,
            r#"{"id":4,"result":{"decision":"acceptForSession"}}"#,
            r#"{"id":5,"result":{"decision":"accept"}}"#,
            r#"{"id":6,"result":{"permissions":{"network":{"enabled":true},"fileSystem":{"write":["/y"]}},"scope":"turn"}}"#,
            r#"{"id":7,"result":{"permissions":{},"scope":"turn"}}"#,
            r#"{"id":8,"result":{"action":"accept","_meta":{"persist":"session"},"content":{}}}"#,
            r#"{"id":9,"result":{"action":"accept","content":{}}}"#,
            r#"{"id":10,"result":{"action":"decline"}}"#,
        ]
    );
    assert_eq!(
        turn.actions(),
        [
            "Komut",
            "Komut",
            "Komut",
            "Dosya değişikliği",
            "Ağ erişimi",
            "Ek izinler",
            "Ek izinler",
            "MCP aracı",
            "MCP aracı",
            "MCP aracı"
        ]
    );
    // The proposed rule is not used, but the card has it.
    assert!(
        turn.asked[0]
            .detail
            .contains(r#""proposedExecpolicyAmendment":["ls"]"#)
    );
    let offers: Vec<_> = turn.asked.iter().map(|ask| ask.session.is_some()).collect();
    let (yes, no) = (true, false);
    assert_eq!(offers, [yes, yes, yes, yes, yes, no, no, yes, no, no]);
    assert_eq!(
        turn.notices,
        ["İstek reddedildi ama notun iletilemedi. Notunu mesaj olarak yaz."]
    );
}

#[test]
fn questions_and_forms_come_back_answered() {
    let question = |id: usize| {
        asks(
            id,
            "item/tool/requestUserInput",
            r#""itemId":"q","isBlocking":true,"questions":[{"id":"scope","header":"Kapsam","question":"Hangisi?","isOther":true,"isSecret":false,"options":[{"label":"Dar (Recommended)","description":"Yalnız bu"},{"label":"Geniş","description":""}]},{"id":"key","header":"Anahtar","question":"Nedir?","isOther":false,"isSecret":true,"options":null}]"#,
        )
    };
    let form = |id: usize| {
        asks(
            id,
            "mcpServer/elicitation/request",
            r#""serverName":"depo","mode":"form","message":"Kaç tane?","_meta":null,"requestedSchema":{"type":"object","properties":{"adet":{"type":"integer","maximum":5},"acil":{"type":"boolean"}},"required":["adet"]}"#,
        )
        .replace(r#""turnId":"t""#, r#""turnId":null"#)
    };
    let long = question(6).replace("Nedir?", &"x".repeat(9000));
    let lines = [
        question(1),
        question(2),
        question(3),
        form(4),
        form(5),
        long,
        END.into(),
    ];
    let Some(turn) = play(
        "codex::questions_and_forms_come_back_answered",
        Connection::Codex,
        &script(&lines),
        vec![
            Say::Now(rows(&[&["Kendi \"sözüm\""], &["gizli"]])),
            Say::Now(Answer::Deny),
            // Own words are not allowed twice.
            Say::Now(rows(&[&["bir", "iki"], &[]])),
            Say::Now(rows(&[&["3"], &["Hayır"]])),
            Say::Now(rows(&[&["9"], &[]])),
        ],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(
        turn.answers(),
        [
            r#"{"id":1,"result":{"answers":{"scope":{"answers":["Kendi \"sözüm\""]},"key":{"answers":["gizli"]}}}}"#,
            r#"{"id":2,"result":{"answers":{}}}"#,
            r#"{"id":3,"result":{"answers":{}}}"#,
            r#"{"id":4,"result":{"action":"accept","content":{"adet":3,"acil":false}}}"#,
            r#"{"id":5,"result":{"action":"decline"}}"#,
            r#"{"id":6,"error":{"code":-32601,"message":"Unsupported client request"}}"#,
        ]
    );
    let secret: Vec<_> = turn.asked[0].questions.iter().map(|q| q.secret).collect();
    assert_eq!(secret, [false, true]);
    // An answer that does not count is not swallowed.
    assert_eq!(turn.notices.len(), 1);
    assert!(turn.notices[0].starts_with("Yanıtın MCP sunucusunun istediği"));
    // Neither is a question that cannot be shown whole.
    let step = turn.steps.last().unwrap();
    assert!(step.reason.starts_with("Sorunun tamamı"), "{step:?}");
    // What was typed is in no event of the turn.
    assert!(!format!("{:?}", turn.steps).contains("gizli"));
}

#[test]
fn a_request_that_ended_is_never_answered_with_a_yes() {
    let resolved =
        r#"{"method":"serverRequest/resolved","params":{"threadId":"demo","requestId":1}}"#;
    let lines = [
        STARTED,
        &command(1, "ls"),
        &delta("bir "),
        resolved,
        "?",
        // The end of the turn is already there when the user sees the second one.
        &command(2, "ls"),
        &command(3, "ls"),
        &delta("iki"),
        END,
        "?",
        "?",
    ];
    let Some(turn) = play(
        "codex::a_request_that_ended_is_never_answered_with_a_yes",
        Connection::Codex,
        &lines.join("\n"),
        vec![
            Say::Late(Answer::Allow),
            Say::Late(Answer::Session),
            Say::Now(Answer::Allow),
        ],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    let no = |id: u8| format!(r#"{{"id":{id},"result":{{"decision":"decline"}}}}"#);
    assert_eq!(turn.answers(), [no(1), no(2), no(3)]);
    // The lines that came meanwhile are read in their order.
    assert_eq!(turn.text.trim_end(), "bir iki");
}

#[test]
fn a_provider_that_ends_leaves_no_request_open() {
    let lines = [STARTED, &command(1, "ls"), "!"];
    let Some(turn) = play(
        "codex::a_provider_that_ends_leaves_no_request_open",
        Connection::Codex,
        &lines.join("\n"),
        vec![Say::Late(Answer::Allow)],
    ) else {
        return;
    };
    assert!(turn.end.is_err());
    assert!(turn.answers().iter().all(|a| !a.contains("accept")));
}

#[test]
fn a_request_of_somebody_else_or_a_repeated_one_is_not_shown() {
    let other = command(2, "ls").replace(r#""demo""#, r#""alt ajan""#);
    let old = command(3, "ls").replace(r#""turnId":"t""#, r#""turnId":"eski""#);
    let unknown = command(4, "ls").replace(r#""itemId":"c""#, r#""itemId":"yok""#);
    let lines = [
        STARTED.into(),
        command(1, "ls"),
        command(1, "rm -rf /"),
        other,
        old,
        unknown,
        END.into(),
    ];
    let Some(turn) = play(
        "codex::a_request_of_somebody_else_or_a_repeated_one_is_not_shown",
        Connection::Codex,
        &script(&lines),
        vec![Say::Now(Answer::Allow)],
    ) else {
        return;
    };
    assert_eq!(turn.asked.len(), 1);
    let mut answers = turn.answers();
    assert_eq!(
        answers.remove(0),
        r#"{"id":1,"result":{"decision":"accept"}}"#
    );
    assert_eq!(answers.len(), 4);
    assert!(answers.iter().all(|a| a.contains("decline")), "{answers:?}");
}

#[test]
fn whatever_is_said_while_the_user_thinks_arrives_in_order() {
    // More than Ortak reads ahead, so the rest waits in the pipe.
    let long = "x".repeat(10_000);
    let said: Vec<_> = (0..600).map(|n| format!("{n}{long} ")).collect();
    let mut lines = vec![STARTED.to_owned(), command(1, "ls")];
    lines.extend(said.iter().map(|s| delta(s)));
    lines.extend(["?".into(), END.into()]);
    let Some(turn) = play(
        "codex::whatever_is_said_while_the_user_thinks_arrives_in_order",
        Connection::Codex,
        &lines.join("\n"),
        vec![Say::After(Duration::from_secs(1), Answer::Allow)],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(
        turn.answers(),
        [r#"{"id":1,"result":{"decision":"accept"}}"#]
    );
    // Both are far too long for a message that could be read.
    assert!(turn.text.trim_end() == said.concat().trim_end());
}

#[test]
fn a_change_with_an_empty_file_is_shown_like_any_other() {
    let change = |id: &str, changes: &str| {
        format!(
            r#"{{"method":"item/started","params":{{"threadId":"demo","turnId":"t","item":{{"type":"fileChange","id":"{id}","status":"inProgress","changes":[{changes}]}}}}}}"#
        )
    };
    let new = r#"{"path":"/x/paket/__init__.py","kind":{"type":"add"},"diff":""},{"path":"/x/paket/a.py","kind":{"type":"add"},"diff":"x = 1\n"}"#;
    let gone = r#"{"path":"/x/paket/__init__.py","kind":{"type":"delete"},"diff":""}"#;
    // Here something is missing: nobody could say what becomes of the file.
    let unsaid = r#"{"path":"/x/a.py","kind":{"type":"update","move_path":null},"diff":""}"#;
    let ask = |id: usize, item: &str| {
        let params = format!(r#""itemId":"{item}","reason":null,"grantRoot":null"#);
        asks(id, "item/fileChange/requestApproval", &params)
    };
    let lines = [
        change("f", new),
        ask(1, "f"),
        change("g", gone),
        ask(2, "g"),
        change("h", unsaid),
        ask(3, "h"),
        END.into(),
    ];
    let Some(turn) = play(
        "codex::a_change_with_an_empty_file_is_shown_like_any_other",
        Connection::Codex,
        &script(&lines),
        vec![Say::Now(Answer::Allow), Say::Now(Answer::Allow)],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    let answer = |id: u8, word: &str| format!(r#"{{"id":{id},"result":{{"decision":"{word}"}}}}"#);
    assert_eq!(
        turn.answers(),
        [
            answer(1, "accept"),
            answer(2, "accept"),
            answer(3, "decline")
        ]
    );
    assert!(turn.asked[0].detail.contains("__init__.py"));
}

#[test]
fn a_sub_agent_asks_the_user_as_well() {
    // As the real app server tells it: the sub-agent has a thread and a turn of its own.
    let of = |text: String| {
        let text = text.replace(r#""threadId":"demo""#, r#""threadId":"alt""#);
        text.replace(r#""turnId":"t""#, r#""turnId":"alt-t""#)
    };
    let born = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"subAgentActivity","id":"s","kind":"started","agentThreadId":"alt","agentPath":"/root/isci"}}}"#;
    let change = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"fileChange","id":"f","status":"inProgress","changes":[{"path":"a.txt","kind":{"type":"add"},"diff":"bir"}]}}}"#;
    let huge = change
        .replace(r#""id":"f""#, r#""id":"g""#)
        .replace("bir", &"x".repeat(70_000));
    let file = |id: usize, item: &str| {
        let params = format!(r#""itemId":"{item}""#);
        of(asks(id, "item/fileChange/requestApproval", &params))
    };
    let lines = [
        born.into(),
        of(STARTED.into()),
        of(command(1, "ls")),
        of(change.into()),
        file(2, "f"),
        // This one cannot be shown, and the user hears why.
        of(huge),
        file(3, "g"),
        // Its step is over.
        of(STARTED.replace("item/started", "item/completed")),
        of(command(4, "ls")),
        END.into(),
    ];
    let Some(turn) = play(
        "codex::a_sub_agent_asks_the_user_as_well",
        Connection::Codex,
        &script(&lines),
        vec![Say::Now(Answer::Allow), Say::Now(Answer::Allow)],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    let answer = |id: u8, word: &str| format!(r#"{{"id":{id},"result":{{"decision":"{word}"}}}}"#);
    assert_eq!(
        turn.answers(),
        [
            answer(1, "accept"),
            answer(2, "accept"),
            answer(3, "decline"),
            answer(4, "decline")
        ]
    );
    assert_eq!(turn.actions(), ["Komut", "Dosya değişikliği"]);
    let step = turn.steps.last().unwrap();
    assert_eq!(
        (step.id.as_str(), step.status.as_str()),
        ("g", "Reddedildi")
    );
    assert!(step.reason.starts_with("Değişikliğin tamamı"), "{step:?}");
}

#[test]
fn a_long_change_is_shown_or_the_user_reads_why_not() {
    let change = format!(
        r#"{{"method":"item/started","params":{{"threadId":"demo","turnId":"t","item":{{"type":"fileChange","id":"f","status":"inProgress","changes":[{{"path":"a.txt","kind":{{"type":"add"}},"diff":"{}"}}]}}}}}}"#,
        "satır\\n".repeat(3000)
    );
    let ask = |id| asks(id, "item/fileChange/requestApproval", r#""itemId":"f""#);
    let test = "codex::a_long_change_is_shown_or_the_user_reads_why_not";
    let lines = script(&[change, ask(1), END.into()]);
    let says = vec![Say::Now(Answer::Allow)];
    let Some(turn) = play(test, Connection::Codex, &lines, says) else {
        return;
    };
    assert_eq!(turn.asked[0].detail.matches("satır").count(), 3000);
    assert_eq!(
        turn.answers(),
        [r#"{"id":1,"result":{"decision":"accept"}}"#]
    );
}
