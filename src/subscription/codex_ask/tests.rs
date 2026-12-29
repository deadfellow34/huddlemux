use super::*;
use crate::{
    json::parse,
    refusal::{CODEX_TOOL, DIFF, DIRECTORY, EMPTY, FORM_RULE, LONG, NETWORK, PERMISSIONS, UNKNOWN},
};

/// The MCP approval as Codex 0.179 sends it, with these values in it.
fn approval(meta: &str) -> String {
    format!(
        r#"{{"threadId":"t","turnId":"u","serverName":"depo","mode":"form","message":"Allow?","_meta":{{"codex_approval_kind":"mcp_tool_call"{meta}}},"requestedSchema":{{"type":"object","properties":{{}}}}}}"#
    )
}
fn ask(method: &str, params: &str) -> Ask {
    let v = parse(params.as_bytes()).unwrap();
    let ask = read(method, &v, Some("diff")).unwrap_or_else(|why| panic!("{params}: {why}"));
    assert!(ask.fits() && (ask.known() || !ask.permission()), "{params}");
    ask
}
/// What Codex gets for an answer of the user, and the reason beside it.
fn sent(method: &str, params: &str, answer: Answer) -> (String, Option<Why>) {
    let ask = ask(method, params);
    let answer = ask.settle(answer);
    result(method, &parse(params.as_bytes()).unwrap(), &ask, &answer)
}
fn rows(rows: &[&[&str]]) -> Answer {
    let row = |r: &&[&str]| r.iter().map(|s| (*s).to_owned()).collect();
    Answer::Choices(rows.iter().map(row).collect())
}

#[test]
fn a_request_is_shown_completely_or_explained() {
    let long = quote(&"x".repeat(crate::stream::ROOM));
    // A tab is written out on the card, so the visible text is what counts.
    let tabs = "\t".repeat(crate::stream::ROOM / 8 + 1);
    let host = r#"{"command":null,"networkApprovalContext":{"host":"a.b","protocol":"https"}}"#;
    let approval = approval(r#","tool_name":"sil","tool_params":{}"#);
    for (method, params, patch, answer) in [
        (COMMAND, r#"{"command":"ls"}"#, None, Ok("Komut")),
        (COMMAND, r#"{"command":""}"#, None, Err(EMPTY)),
        (COMMAND, "{}", None, Err(EMPTY)),
        (COMMAND, host, None, Ok("Ağ erişimi")),
        (
            COMMAND,
            r#"{"networkApprovalContext":{"host":"a.b"}}"#,
            None,
            Err(NETWORK),
        ),
        (
            COMMAND,
            r#"{"networkApprovalContext":{"host":" ","protocol":"https"}}"#,
            None,
            Err(NETWORK),
        ),
        (
            COMMAND,
            &format!(r#"{{"command":{long}}}"#),
            None,
            Err(LONG),
        ),
        // A part of the host that nobody would see.
        (
            COMMAND,
            r#"{"networkApprovalContext":{"host":"a","protocol":"https","port":22}}"#,
            None,
            Err(UNKNOWN),
        ),
        (
            COMMAND,
            r#"{"command":"ls","networkApprovalContext":"a"}"#,
            None,
            Err(UNKNOWN),
        ),
        // It would run something, and the card would speak of a host alone.
        (
            COMMAND,
            r#"{"command":["rm","a"],"networkApprovalContext":{"host":"a","protocol":"https"}}"#,
            None,
            Err(UNKNOWN),
        ),
        (COMMAND, r#"{"command":{"line":"ls"}}"#, None, Err(UNKNOWN)),
        (CHANGE, "{}", Some("diff"), Ok("Dosya değişikliği")),
        (
            CHANGE,
            r#"{"grantRoot":null}"#,
            Some("diff"),
            Ok("Dosya değişikliği"),
        ),
        (
            CHANGE,
            r#"{"grantRoot":"/x"}"#,
            Some("diff"),
            Err(DIRECTORY),
        ),
        (CHANGE, r#"{"reason":"ı"}"#, None, Err(DIFF)),
        (CHANGE, "{}", Some(""), Err(EMPTY)),
        (CHANGE, "{}", Some(&tabs), Err(LONG)),
        (ACCESS, "{}", None, Err(PERMISSIONS)),
        (QUESTION, "{}", None, Err(refusal::QUESTION)),
        (FORM, "{}", None, Err(refusal::FORM)),
        (FORM, &approval, None, Ok("MCP aracı")),
        // The same approval as a question neither names its arguments nor is
        // its answer documented.
        (
            QUESTION,
            r#"{"questions":[{"id":"mcp_tool_call_approval_7","header":"a","question":"b","options":[{"label":"Allow"}]}]}"#,
            None,
            Err(CODEX_TOOL),
        ),
        ("item/tool/call", "{}", None, Err(UNKNOWN)),
        ("", r#"{"command":"ls"}"#, None, Err(UNKNOWN)),
    ] {
        let card = read(method, &parse(params.as_bytes()).unwrap(), patch);
        let action = card.as_ref().map(|ask| ask.action.as_str());
        assert_eq!(action.map_err(|why| *why), answer, "{method} {params}");
    }
    let params = r#"{"command":"ls","cwd":"/x","proposedExecpolicyAmendment":["ls"]}"#;
    assert_eq!(ask(COMMAND, params).detail, params);
    assert_eq!(ask(COMMAND, host).detail, host);
}

/// Both come only with the experimental part of the protocol.
#[test]
fn the_card_of_a_command_names_more_access_but_not_the_answers_it_takes() {
    let request = |line: &str, more: &str| {
        let line = quote(line);
        format!(
            r#"{{"kind":"command","itemId":"exec-1","reason":null,"command":{line},"commandActions":[{{"type":"unknown","command":{line}}}],"proposedExecpolicyAmendment":["/bin/bash","-lc",{line}]{more}}}"#
        )
    };
    let answers = |line: &str| {
        let line = quote(line);
        format!(
            r#","availableDecisions":["accept",{{"acceptWithExecpolicyAmendment":{{"execpolicy_amendment":["/bin/bash","-lc",{line}]}}}},"cancel"]"#
        )
    };
    let access = r#","additionalPermissions":{"network":{"enabled":true},"fileSystem":null}"#;
    // The second one would be too long for a card with the command in it once more.
    for line in ["cargo test".to_owned(), "a".repeat(2200)] {
        for more in ["", access] {
            let plain = request(&line, more);
            let told = request(&line, &(more.to_owned() + &answers(&line)));
            assert_eq!(ask(COMMAND, &told).detail, plain);
        }
    }
}

#[test]
fn a_file_change_says_all_that_comes_with_it() {
    let patch = r#"[{"diff":"+a","kind":{"type":"add"},"path":"/a"}]"#;
    let change = |params: &str| read(CHANGE, &parse(params.as_bytes()).unwrap(), Some(patch));
    // As Codex 0.179 sends it.
    let usual = change(
        r#"{"threadId":"t","turnId":"u","itemId":"f","startedAtMs":1,"reason":null,"grantRoot":null}"#,
    )
    .unwrap();
    assert_eq!(
        (usual.detail.as_str(), usual.session.is_some()),
        (patch, true)
    );
    // One day it may add a key. Then it is shown, and a yes is for this once.
    let new = change(r#"{"itemId":"f","environmentId":"uzak","scope":null}"#).unwrap();
    assert_eq!(
        new.detail,
        r#"[{"diff":"+a","kind":{"type":"add"},"path":"/a"},{"environmentId":"uzak"}]"#
    );
    assert_eq!(new.session, None);
}

#[test]
fn a_yes_for_the_session_is_offered_only_where_codex_takes_one() {
    for (method, params, text) in [
        (COMMAND, r#"{"command":"ls"}"#, Some(SAME_COMMAND)),
        (
            COMMAND,
            r#"{"command":"ls","kind":"command"}"#,
            Some(SAME_COMMAND),
        ),
        // Codex takes no such answer for what is typed into a running program.
        (COMMAND, r#"{"command":"ls","kind":"writeStdin"}"#, None),
        (COMMAND, r#"{"command":"ls","kind":"humanCommand"}"#, None),
        (
            COMMAND,
            r#"{"command":"ls","kind":{"type":"writeStdin"}}"#,
            None,
        ),
        (
            COMMAND,
            r#"{"kind":"humanCommand","networkApprovalContext":{"host":"a","protocol":"http"}}"#,
            None,
        ),
        (
            COMMAND,
            r#"{"command":"ls","networkApprovalContext":{"host":"a","protocol":"http"}}"#,
            None,
        ),
        (
            COMMAND,
            r#"{"command":"ls","availableDecisions":["accept","acceptForSession"]}"#,
            Some(SAME_COMMAND),
        ),
        (
            COMMAND,
            r#"{"command":"ls","availableDecisions":["accept",{"acceptWithExecpolicyAmendment":{}}]}"#,
            None,
        ),
        (
            COMMAND,
            r#"{"networkApprovalContext":{"host":"a","protocol":"http"}}"#,
            Some(SAME_HOST),
        ),
        (CHANGE, "{}", Some(SAME_FILES)),
        (
            ACCESS,
            r#"{"cwd":"/x","permissions":{"network":{"enabled":true}}}"#,
            None,
        ),
        (
            QUESTION,
            r#"{"questions":[{"id":"1","question":"?"}]}"#,
            None,
        ),
    ] {
        let ask = ask(method, params);
        assert_eq!(ask.session.as_deref(), text, "{method} {params}");
        assert!(!ask.lasting && !ask.plan);
    }
}

#[test]
fn an_mcp_tool_is_named_with_all_of_its_arguments() {
    let meta = r#","tool_name":"sil","tool_params":{"id":7},"tool_title":"Depodan sil","connector_name":"Depo","connector_id":"c","tool_description":"uzun","tool_params_display":[],"persist":["session","always"],"new_key":{"a":1}"#;
    let ask = ask(FORM, &approval(meta));
    assert_eq!(
        ask.detail,
        r#"{"Sunucu":"depo","Araç":"sil","Girdi":{"id":7},"Mesaj":"Allow?","Aracın adı":"Depodan sil","Uygulama":"Depo","new_key":{"a":1}}"#
    );
    assert_eq!(
        ask.session.unwrap(),
        "Bu sohbet kapanana kadar “depo” sunucusunun “sil” aracı için, girdisi ne olursa olsun, izin istenmez."
    );
    // Where the server belongs to, and a key that Codex may add one day.
    let far = approval(r#","tool_name":"sil","tool_params":{}"#).replace(
        r#""mode":"form""#,
        r#""mode":"form","environmentId":"uzak","scope":"all","other":null"#,
    );
    assert_eq!(
        self::ask(FORM, &far).detail,
        r#"{"Sunucu":"depo","Araç":"sil","Girdi":{},"Mesaj":"Allow?","Ortam":"uzak","scope":"all"}"#
    );
    let session = |persist: &str| {
        let meta = format!(r#","tool_name":"sil","tool_params":{{}}{persist}"#);
        self::ask(FORM, &approval(&meta)).session.is_some()
    };
    assert!(session(r#","persist":"session""#));
    assert!(!session(r#","persist":["always"]"#));
    assert!(!session(""));
    // Without a name or its arguments, or with fields to fill in, it is no approval.
    let refused = |params: &str| {
        let v = parse(params.as_bytes()).unwrap();
        assert_eq!(read(FORM, &v, None), Err(CODEX_TOOL), "{params}");
    };
    for meta in [
        "",
        r#","tool_name":"sil""#,
        r#","tool_name":"sil","tool_params":null"#,
        r#","tool_params":{}"#,
        r#","tool_name":"a\nb","tool_params":{}"#,
        r#","tool_name":"a\u202eb","tool_params":{}"#,
        r#","tool_name":"a\u200bb","tool_params":{}"#,
    ] {
        refused(&approval(meta));
    }
    let whole = approval(r#","tool_name":"sil","tool_params":{}"#);
    for (from, to) in [
        (
            r#""properties":{}"#,
            r#""properties":{"a":{"type":"string"}}"#,
        ),
        (r#""properties":{}"#, r#""properties":{},"required":["a"]"#),
        (r#""properties":{}"#, r#""properties":null"#),
        (r#""mode":"form""#, r#""mode":"url""#),
        (r#""serverName":"depo""#, r#""serverName":"""#),
    ] {
        refused(&whole.replace(from, to));
    }
}

#[test]
fn every_answer_has_the_form_codex_expects() {
    let decision = |word: &str| (format!(r#""result":{{"decision":"{word}"}}"#), None);
    // Codex takes no words beside a no, and the user hears about that.
    let note = || Answer::DenyWith("Önce test et.".into());
    let noted = |(body, _): (String, _)| (body, Some(refusal::UNSENT));
    for (method, params) in [
        (COMMAND, r#"{"command":"ls"}"#),
        (
            COMMAND,
            r#"{"networkApprovalContext":{"host":"a","protocol":"http"}}"#,
        ),
        (CHANGE, "{}"),
    ] {
        assert_eq!(sent(method, params, Answer::Allow), decision("accept"));
        let session = sent(method, params, Answer::Session);
        assert_eq!(session, decision("acceptForSession"));
        for no in [Answer::Deny, rows(&[&["Evet"]])] {
            assert_eq!(sent(method, params, no), decision("decline"));
        }
        assert_eq!(sent(method, params, note()), noted(decision("decline")));
    }
    // Without the offer it is no answer at all.
    let typed = r#"{"command":"ls","kind":"writeStdin"}"#;
    assert_eq!(sent(COMMAND, typed, Answer::Session), decision("decline"));

    let asked = r#"{"fileSystem":{"write":["/x"]},"network":null}"#;
    let access = format!(r#"{{"cwd":"/x","permissions":{asked}}}"#);
    let granted = |p: &str| {
        let text = format!(r#""result":{{"permissions":{p},"scope":"turn"}}"#);
        (text, None)
    };
    assert_eq!(sent(ACCESS, &access, Answer::Allow), granted(asked));
    for no in [Answer::Deny, Answer::Session] {
        assert_eq!(sent(ACCESS, &access, no), granted("{}"));
    }
    assert_eq!(sent(ACCESS, &access, note()), noted(granted("{}")));

    let tool = approval(r#","tool_name":"sil","tool_params":{},"persist":["session"]"#);
    for (answer, body) in [
        (Answer::Allow, r#"{"action":"accept","content":{}}"#),
        (
            Answer::Session,
            r#"{"action":"accept","_meta":{"persist":"session"},"content":{}}"#,
        ),
        (Answer::Deny, r#"{"action":"decline"}"#),
        (rows(&[&["Evet"]]), r#"{"action":"decline"}"#),
    ] {
        let text = format!(r#""result":{body}"#);
        assert_eq!(sent(FORM, &tool, answer), (text, None));
    }
    let declined = r#""result":{"action":"decline"}"#.to_owned();
    assert_eq!(sent(FORM, &tool, note()), noted((declined, None)));
}

#[test]
fn questions_come_back_under_their_ids_in_the_words_of_codex() {
    // Recorded from Codex, with a second and a third question added.
    let params = r#"{"threadId":"t","turnId":"u","itemId":"call_1","isBlocking":true,"autoResolutionMs":null,"questions":[
        {"id":"scope","header":"Kapsam","question":"Hangisi?","isOther":true,"isSecret":false,"options":[{"label":"Dar (Recommended)","description":"Yalnız bu"},{"label":"Geniş\tkapsam","description":""}]},
        {"id":"key","header":"Anahtar","question":"Nedir?","isOther":false,"isSecret":true,"options":null},
        {"id":"db","header":"","question":"Veritabanı?","options":[{"label":"SQLite","description":"Tek dosya"}]}]}"#;
    let ask = ask(QUESTION, params);
    assert_eq!((ask.action.as_str(), ask.detail.as_str()), ("Soru", ""));
    let kinds: Vec<_> = ask
        .questions
        .iter()
        .map(|q| (q.id.as_str(), q.free, q.secret, q.many, q.options.len()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("scope", true, false, false, 2),
            // Without choices there is nothing but own words.
            ("key", true, true, false, 0),
            // Own words are always possible beside the choices.
            ("db", true, false, false, 1),
        ]
    );
    assert_eq!(ask.questions[0].options[1].label, "Geniş kapsam");
    let answers = |a: Answer| sent(QUESTION, params, a);
    assert_eq!(
        answers(rows(&[&["Geniş kapsam"], &["a\"b"], &[]])).0,
        r#""result":{"answers":{"scope":{"answers":["Geniş\tkapsam"]},"key":{"answers":["a\"b"]},"db":{"answers":[]}}}"#
    );
    assert_eq!(
        answers(rows(&[&["Kendi sözüm"], &[], &["SQLite"]])).0,
        r#""result":{"answers":{"scope":{"answers":["Kendi sözüm"]},"key":{"answers":[]},"db":{"answers":["SQLite"]}}}"#
    );
    for no in [
        Answer::Deny,
        Answer::Allow,
        Answer::Session,
        rows(&[&[], &[], &["SQLite", "Postgres"]]),
        rows(&[&["Geniş kapsam"]]),
    ] {
        assert_eq!(answers(no), (r#""result":{"answers":{}}"#.into(), None));
    }
    let (_, lost) = answers(Answer::DenyWith("Sen seç.".into()));
    assert_eq!(lost, Some(refusal::UNSENT));
}

#[test]
fn a_question_that_cannot_be_shown_whole_is_refused() {
    let one =
        r#"{"id":"a","header":"b","question":"c","options":[{"label":"d","description":"e"}]}"#;
    let options = |n: usize| {
        let list = (0..n).map(|n| format!(r#"{{"label":"{n}","description":""}}"#));
        list.collect::<Vec<_>>().join(",")
    };
    for (questions, ok) in [
        (one.to_owned(), true),
        (
            one.replace(r#"{"label":"d","description":"e"}"#, &options(12)),
            true,
        ),
        (String::new(), false),
        (format!("{one},{one}"), false),
        (one.replace(r#""id":"a""#, r#""id":"""#), false),
        (one.replace(r#""label":"d""#, r#""label":" ""#), false),
        (
            one.replace(r#"[{"label":"d","description":"e"}]"#, "{}"),
            false,
        ),
        (
            one.replace(
                r#"{"label":"d","description":"e"}"#,
                r#"{"label":"d"},{"label":"d "}"#,
            ),
            false,
        ),
        (
            one.replace(r#"{"label":"d","description":"e"}"#, &options(13)),
            false,
        ),
        (
            one.replace(
                r#""question":"c""#,
                &format!(r#""question":{}"#, quote(&"x".repeat(8193))),
            ),
            false,
        ),
        (
            (0..9)
                .map(|n| one.replace(r#""id":"a""#, &format!(r#""id":"{n}""#)))
                .collect::<Vec<_>>()
                .join(","),
            false,
        ),
    ] {
        let params = format!(r#"{{"questions":[{questions}]}}"#);
        let ask = read(QUESTION, &parse(params.as_bytes()).unwrap(), None);
        assert_eq!(ask.is_ok(), ok, "{params}");
        assert!(ok || ask == Err(refusal::QUESTION));
    }
}

#[test]
fn a_form_goes_back_filled_in_or_with_a_reason() {
    let params = r#"{"threadId":"t","turnId":null,"serverName":"depo","mode":"form","message":"Adres?","requestedSchema":{"type":"object","properties":{"adres":{"type":"string","format":"email"},"kopya":{"type":"boolean"}},"required":["adres"]}}"#;
    assert_eq!(
        sent(FORM, params, rows(&[&["a@b.c"], &["Evet"]])),
        (
            r#""result":{"action":"accept","content":{"adres":"a@b.c","kopya":true}}"#.into(),
            None
        )
    );
    let declined = r#""result":{"action":"decline"}"#;
    for answer in [rows(&[&["adresim"], &[]]), rows(&[&[], &["Evet"]])] {
        let (body, why) = sent(FORM, params, answer);
        assert_eq!((body.as_str(), why), (declined, Some(FORM_RULE)));
    }
    for answer in [Answer::Deny, Answer::Allow, Answer::Session] {
        let (body, why) = sent(FORM, params, answer);
        assert_eq!((body.as_str(), why), (declined, None));
    }
}

#[test]
fn only_a_request_of_the_running_turn_is_asked() {
    let running = HashSet::from(["c".to_owned()]);
    let ours = |method: &str, params: &str, turn: &str| {
        let event = format!(r#"{{"id":1,"method":"{method}","params":{params}}}"#);
        super::ours(&parse(event.as_bytes()).unwrap(), "t", turn, &running)
    };
    let command = r#"{"threadId":"t","turnId":"u","itemId":"c","command":"ls"}"#;
    assert!(ours(COMMAND, command, "u"));
    assert!(!ours(COMMAND, command, ""));
    assert!(!ours(COMMAND, command, "v"));
    assert!(!ours(COMMAND, &command.replace(r#""t""#, r#""x""#), "u"));
    // A command that never started, unless it is only about a host.
    let other = command.replace(r#""c""#, r#""network#https#a#443""#);
    assert!(!ours(COMMAND, &other, "u"));
    let host = r#""networkApprovalContext":{"host":"a","protocol":"https"}"#;
    assert!(ours(
        COMMAND,
        &other.replace(r#""command":"ls""#, host),
        "u"
    ));
    let both = other.replace(r#""ls""#, &format!(r#""ls",{host}"#));
    assert!(!ours(COMMAND, &both, "u"));
    for method in [CHANGE, ACCESS, QUESTION] {
        assert!(ours(
            method,
            r#"{"threadId":"t","turnId":"u","itemId":"f"}"#,
            "u"
        ));
        assert!(!ours(method, r#"{"threadId":"t","turnId":"u"}"#, "u"));
        assert!(!ours(method, r#"{"threadId":"t","itemId":"f"}"#, "u"));
    }
    assert!(ours(FORM, r#"{"threadId":"t","turnId":"u"}"#, "u"));
    assert!(ours(FORM, r#"{"threadId":"t","turnId":null}"#, "u"));
    assert!(!ours(FORM, r#"{"threadId":"t","turnId":null}"#, ""));
    assert!(!ours(FORM, r#"{"threadId":"t","turnId":"v"}"#, "u"));
    assert!(!ours(FORM, r#"{"threadId":"x","turnId":null}"#, "u"));
}

#[test]
fn the_wait_ends_with_the_request_or_its_turn() {
    let event = parse(br#"{"id":7,"params":{"threadId":"t","turnId":"u"}}"#).unwrap();
    let over = |line: &str| super::over(&event, &parse(line.as_bytes()).unwrap());
    for (line, ends) in [
        (
            r#"{"method":"serverRequest/resolved","params":{"threadId":"t","requestId":7}}"#,
            true,
        ),
        (
            r#"{"method":"serverRequest/resolved","params":{"threadId":"t","requestId":8}}"#,
            false,
        ),
        (
            r#"{"method":"serverRequest/resolved","params":{"threadId":"t","requestId":"7"}}"#,
            false,
        ),
        (
            r#"{"method":"serverRequest/resolved","params":{"threadId":"t"}}"#,
            false,
        ),
        (
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"u"}}}"#,
            true,
        ),
        (
            r#"{"method":"turn/completed","params":{"threadId":"alt","turn":{"id":"v"}}}"#,
            false,
        ),
        (
            r#"{"method":"item/started","params":{"threadId":"t"}}"#,
            false,
        ),
    ] {
        assert_eq!(over(line), ends, "{line}");
    }
}

#[test]
fn only_known_keys_that_come_once_are_let_through() {
    let only = |text: &str| super::only(&parse(text.as_bytes()).unwrap(), &["a", "b"]);
    assert!(only("{}") && only(r#"{"a":1}"#) && only(r#"{"b":1,"a":2}"#));
    assert!(!only(r#"{"a":1,"c":2}"#) && !only(r#"{"a":1,"a":2}"#));
    assert!(!only("[]") && !only("null"));
}
