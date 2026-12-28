use super::*;

const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}"#;
const END: &str = r#"{"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#;
fn asks(id: usize, tool: &str, input: &str, rest: &str) -> String {
    format!(
        r#"{{"type":"control_request","request_id":"{id}","request":{{"subtype":"can_use_tool","tool_name":"{tool}","tool_use_id":"u{id}","input":{input}{rest}}}}}"#
    )
}
fn said(id: usize, body: &str) -> String {
    format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{id}","response":{body}}}}}"#
    )
}

#[test]
fn every_tool_can_reach_the_user() {
    let ls = r#"{"command":"ls"}"#;
    let suggested = r#","permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"ls"}],"behavior":"allow","destination":"localSettings"}]"#;
    let lines = [
        INIT.into(),
        asks(1, "Bash", ls, suggested),
        "?".into(),
        asks(2, "mcp__depo__sil", r#"{"threadId":7}"#, ""),
        "?".into(),
        asks(3, "NotebookEdit", r#"{"notebook_path":"/a"}"#, ""),
        "?".into(),
        asks(4, "Bash", ls, ""),
        "?".into(),
        asks(5, "Bash", ls, r#","suppress_always_allow_rule":true"#),
        "?".into(),
        END.into(),
    ];
    let Some(turn) = play(
        "claude::every_tool_can_reach_the_user",
        Connection::Claude,
        &lines.join("\n"),
        vec![
            Say::Now(Answer::Session),
            Say::Now(Answer::Allow),
            Say::Now(Answer::Session),
            Say::Now(note("Önce testleri çalıştır.")),
            Say::Now(Answer::Session),
        ],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(
        turn.answers(),
        [
            said(
                1,
                r#"{"behavior":"allow","updatedInput":{"command":"ls"},"updatedPermissions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"ls"}],"behavior":"allow","destination":"session"}]}"#
            ),
            said(2, r#"{"behavior":"allow","updatedInput":{"threadId":7}}"#),
            said(
                3,
                r#"{"behavior":"allow","updatedInput":{"notebook_path":"/a"},"updatedPermissions":[{"type":"addRules","rules":[{"toolName":"NotebookEdit"}],"behavior":"allow","destination":"session"}]}"#
            ),
            said(
                4,
                r#"{"behavior":"deny","message":"Huddlemux izin vermedi. Kullanıcının notu: Önce testleri çalıştır."}"#
            ),
            said(
                5,
                r#"{"behavior":"deny","message":"Huddlemux izin vermedi."}"#
            ),
        ]
    );
    // Claude gets the note, so there is nothing to tell the user.
    assert!(turn.notices.is_empty());
    assert!(!turn.answers().concat().contains("ettings"));
    // The whole input of a tool nobody knows, and no word that it is known.
    assert_eq!(turn.asked[1].detail, r#"{"threadId":7}"#);
    let known: Vec<_> = turn.asked.iter().map(Ask::known).collect();
    assert_eq!(known, [true, false, false, true, true]);
    let offers = turn.asked.iter().map(|ask| ask.session.as_deref());
    let whole = |what: &str| format!("Bu sohbet kapanana kadar {what} için izin istenmez.");
    assert_eq!(
        offers.collect::<Vec<_>>(),
        [
            Some(whole("aynı komut").as_str()),
            Some(whole("“mcp__depo__sil” aracının bütün çağrıları").as_str()),
            Some(whole("“NotebookEdit” aracının bütün çağrıları").as_str()),
            Some(whole("bütün Bash komutları").as_str()),
            None
        ]
    );
}

#[test]
fn questions_are_answered_and_plans_wait_for_a_message() {
    let asked = r#"[{"question":"Hangisi?","header":"Şema","multiSelect":true,"options":[{"label":"Bir","description":"a"},{"label":"İki","description":""}]},{"question":"Adı?","header":"Ad","multiSelect":false,"options":[{"label":"x","description":""},{"label":"y","description":""}]}]"#;
    let question = |id: usize| {
        let input = format!(r#"{{"questions":{asked}}}"#);
        asks(id, "AskUserQuestion", &input, "")
    };
    let plan = |id: usize| asks(id, "ExitPlanMode", r##"{"plan":"# Plan\n\n1. Bir"}"##, "");
    let lines = [
        INIT.into(),
        question(1),
        "?".into(),
        question(2),
        "?".into(),
        plan(3),
        "?".into(),
        plan(4),
        "?".into(),
        END.into(),
    ];
    let Some(turn) = play(
        "claude::questions_are_answered_and_plans_wait_for_a_message",
        Connection::Claude,
        &lines.join("\n"),
        vec![
            Say::Now(rows(&[&["İki", "Bir"], &["Kendi adı"]])),
            Say::Now(note("Sen seç.")),
            Say::Now(Answer::Allow),
            Say::Now(note("Testleri ekle.")),
        ],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    let wait =
        "Plan kullanıcıya ulaştı. Uygulamaya başlama. Kullanıcının bir sonraki mesajını bekle.";
    assert_eq!(
        turn.answers(),
        [
            said(
                1,
                &format!(
                    r#"{{"behavior":"allow","updatedInput":{{"questions":{asked},"answers":{{"Hangisi?":"İki, Bir","Adı?":"Kendi adı"}}}}}}"#
                )
            ),
            said(
                2,
                r#"{"behavior":"deny","message":"Kullanıcı soruyu yanıtlamadı. Kullanıcının notu: Sen seç."}"#
            ),
            said(3, &format!(r#"{{"behavior":"deny","message":"{wait}"}}"#)),
            said(
                4,
                &format!(
                    r#"{{"behavior":"deny","message":"{wait} Kullanıcının notu: Testleri ekle."}}"#
                )
            ),
        ]
    );
    assert_eq!(turn.actions(), ["Soru", "Soru", "Plan", "Plan"]);
    assert!(turn.asked[2].plan && turn.asked[2].detail == "# Plan\n\n1. Bir");
    let kinds: Vec<_> = turn.asked[0]
        .questions
        .iter()
        .map(|q| (q.many, q.free))
        .collect();
    assert_eq!(kinds, [(true, true), (false, true)]);
}

#[test]
fn a_request_that_claude_takes_back_is_not_answered_with_a_yes() {
    let cancel = r#"{"type":"control_cancel_request","request_id":"1"}"#;
    let ls = r#"{"command":"ls"}"#;
    let lines = [
        INIT,
        &asks(1, "Bash", ls, ""),
        cancel,
        "?",
        &asks(2, "Bash", ls, ""),
        END,
        "?",
    ];
    let Some(turn) = play(
        "claude::a_request_that_claude_takes_back_is_not_answered_with_a_yes",
        Connection::Claude,
        &lines.join("\n"),
        vec![Say::Late(Answer::Allow), Say::Late(Answer::Session)],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    let no = r#"{"behavior":"deny","message":"Huddlemux izin vermedi."}"#;
    assert_eq!(turn.answers(), [said(1, no), said(2, no)]);
    assert_eq!(turn.text, "Bitti");
}

#[test]
fn a_request_can_be_taken_back_behind_many_lines() {
    // While one tool asks, Claude Code goes on writing the next call bit by bit.
    let piece = r#"{"type":"stream_event","session_id":"s","event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"a"}}}"#;
    let mut lines = vec![INIT, piece, piece];
    let asks = asks(1, "Bash", r#"{"command":"ls"}"#, "");
    lines.insert(1, &asks);
    lines.extend([piece; 5000]);
    let cancel = r#"{"type":"control_cancel_request","request_id":"1"}"#;
    lines.extend([cancel, "?", END]);
    let Some(turn) = play(
        "claude::a_request_can_be_taken_back_behind_many_lines",
        Connection::Claude,
        &lines.join("\n"),
        vec![Say::Late(Answer::Allow)],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    let no = r#"{"behavior":"deny","message":"Huddlemux izin vermedi."}"#;
    assert_eq!(turn.answers(), [said(1, no)]);
}

#[test]
fn a_whole_file_is_shown_before_it_is_written() {
    // About as long as a file of a project may be.
    let file = "let sayı = 1;\\n".repeat(1500);
    let input = format!(r#"{{"file_path":"/x/uzun.rs","content":"{file}"}}"#);
    let lines = [INIT, &asks(1, "Write", &input, ""), "?", END];
    let Some(turn) = play(
        "claude::a_whole_file_is_shown_before_it_is_written",
        Connection::Claude,
        &lines.join("\n"),
        vec![Say::Now(Answer::Allow)],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(turn.asked[0].detail, input);
    assert!(turn.answers()[0].contains(r#""behavior":"allow""#));
}
