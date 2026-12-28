use super::*;
use huddlemux_core::connection::Profile;

/// This one is started without asking for its version first, which has a short
/// time limit.
const ACP: Connection = Connection::LocalAcp(Profile::OpenCode);
const ONCE: &str = r#"{"optionId":"evet","name":"Yes","kind":"allow_once"}"#;
const ALWAYS: &str = r#"{"optionId":"hep","name":"Always for this project","kind":"allow_always"}"#;
const NO: &str = r#"{"optionId":"hayır","name":"No","kind":"reject_once"}"#;

fn asks(id: usize, options: &[&str]) -> String {
    let options = options.join(",");
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"session/request_permission","params":{{"sessionId":"demo","toolCall":{{"toolCallId":"{id}","kind":"execute","title":"Çalıştır","rawInput":{{"command":"ls"}}}},"options":[{options}]}}}}"#
    )
}
fn chose(id: usize, option: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"result":{{"outcome":{{"outcome":"selected","optionId":"{option}"}}}}}}"#
    )
}
fn cancelled(id: usize) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"outcome":{{"outcome":"cancelled"}}}}}}"#)
}

#[test]
fn a_lasting_yes_uses_the_option_of_the_agent() {
    let again = ALWAYS.replace("hep", "hep2");
    let lines = [
        &asks(1, &[ONCE, ALWAYS, NO]),
        "?",
        &asks(2, &[ONCE, ALWAYS, &again, NO]),
        "?",
        // The same id would leave open which of the two is chosen.
        &asks(3, &[ONCE, &ALWAYS.replace("hep", "evet"), NO]),
        "?",
        &asks(4, &[ONCE, ALWAYS, NO]),
        "?",
        &asks(5, &[ONCE, ALWAYS]),
        "?",
    ];
    let Some(turn) = play(
        "acp::a_lasting_yes_uses_the_option_of_the_agent",
        ACP,
        &lines.join("\n"),
        vec![
            Say::Now(Answer::Session),
            Say::Now(Answer::Session),
            Say::Now(note("Önce sor.")),
            Say::Now(Answer::Deny),
        ],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(
        turn.answers(),
        [
            chose(1, "hep"),
            chose(2, "hayır"),
            cancelled(3),
            chose(4, "hayır"),
            cancelled(5),
        ]
    );
    let offer = turn.asked[0].session.as_deref().unwrap();
    assert!(offer.contains("“Always for this project”"), "{offer}");
    assert!(offer.contains("sohbet kapandıktan sonra da"), "{offer}");
    let lasting: Vec<_> = turn
        .asked
        .iter()
        .map(|a| (a.session.is_some(), a.lasting))
        .collect();
    assert_eq!(
        lasting,
        [(true, true), (false, false), (true, true), (true, true)]
    );
    assert_eq!(turn.notices.len(), 1);
    let last = |id: &str| {
        let step = turn.steps.iter().rfind(|t| t.id == id).unwrap();
        step.status.as_str()
    };
    assert_eq!((last("1"), last("2")), ("İzin verildi", "Reddedildi"));
}

#[test]
fn a_lasting_yes_is_offered_only_under_its_whole_name() {
    let named = |id: usize, name: &str| {
        let name = ALWAYS.replace("Always for this project", name);
        asks(id, &[ONCE, &name, NO])
    };
    // The end of the first one lies far to the right.
    let far = format!("Always allow ls{}and rm", " ".repeat(300));
    let lines = [
        &named(1, &far),
        "?",
        &named(2, "Always\u{202e}\\n allow\u{200b} ls"),
        "?",
        &named(3, &"Always ".repeat(60)),
        "?",
    ];
    let Some(turn) = play(
        "acp::a_lasting_yes_is_offered_only_under_its_whole_name",
        ACP,
        &lines.join("\n"),
        vec![
            Say::Now(Answer::Session),
            Say::Now(Answer::Session),
            Say::Now(Answer::Session),
        ],
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    let offers: Vec<_> = turn.asked.iter().map(|a| a.session.as_deref()).collect();
    for (offer, name) in offers.iter().zip(["ls and rm", "<U+200B> ls"]) {
        assert!(offer.unwrap().contains(&format!("{name}”")), "{offer:?}");
    }
    assert_eq!((offers[2], turn.asked[2].lasting), (None, false));
    assert_eq!(
        turn.answers(),
        [chose(1, "hep"), chose(2, "hep"), chose(3, "hayır")]
    );
}

#[test]
fn a_prompt_that_blocks_is_never_too_late() {
    let lines = [&asks(1, &[ONCE, NO]), "?"];
    // The terminal has said "allowed" by then, so the agent must hear the same.
    let Some(turn) = wait(
        "acp::a_prompt_that_blocks_is_never_too_late",
        ACP,
        &lines.join("\n"),
        vec![Say::Blocking(Duration::from_millis(1200), Answer::Allow)],
        Some(Duration::from_secs(1)),
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(turn.answers(), [chose(1, "evet")]);
}

#[test]
fn a_yes_that_comes_with_a_stop_is_a_no() {
    let lines = [&asks(1, &[ONCE, ALWAYS, NO]), "?"];
    let Some(turn) = play(
        "acp::a_yes_that_comes_with_a_stop_is_a_no",
        ACP,
        &lines.join("\n"),
        vec![Say::Stop(Answer::Session)],
    ) else {
        return;
    };
    assert_eq!(turn.answers(), [cancelled(1)]);
}

#[test]
fn an_open_request_waits_as_long_as_the_front_end_says() {
    let lines = [&asks(1, &[ONCE, NO]), "?"];
    // The front end would wait less than the user needs, and hands over a yes.
    let limit = Some(Duration::from_millis(100));
    let Some(turn) = wait(
        "acp::an_open_request_waits_as_long_as_the_front_end_says",
        ACP,
        &lines.join("\n"),
        vec![Say::Late(Answer::Allow)],
        limit,
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(turn.answers(), [cancelled(1)]);
}

#[test]
fn a_front_end_without_a_limit_waits_until_the_answer() {
    let lines = [&asks(1, &[ONCE, NO]), "?"];
    let Some(turn) = wait(
        "acp::a_front_end_without_a_limit_waits_until_the_answer",
        ACP,
        &lines.join("\n"),
        vec![Say::After(Duration::from_millis(700), Answer::Allow)],
        None,
    ) else {
        return;
    };
    assert_eq!(turn.end, Ok(()));
    assert_eq!(turn.answers(), [chose(1, "evet")]);
}

#[test]
fn a_front_end_without_the_room_refuses_a_long_request_with_a_reason() {
    let long = asks(1, &[ONCE, NO]).replace(r#""ls""#, &format!(r#""ls {}""#, "x".repeat(9000)));
    let Some(turn) = show(
        "acp::a_front_end_without_the_room_refuses_a_long_request_with_a_reason",
        ACP,
        &[&long, "?"].join("\n"),
        vec![],
        (Some(LIMIT), 8192),
    ) else {
        return;
    };
    assert_eq!(turn.answers(), [cancelled(1)]);
    let step = turn.steps.last().unwrap();
    assert!(
        step.reason.starts_with("İstek gösterilemeyecek"),
        "{step:?}"
    );
}
