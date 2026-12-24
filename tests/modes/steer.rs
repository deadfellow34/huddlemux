//! Directions for a running turn of Claude Code.
use super::*;

const INIT: &str = r#"{"init":{"model":"claude-x"}}"#;
const DIRECTION: &str = r#"{"wait":"user"}"#;
/// How long Claude Code may take before a direction is taken back.
const PATIENCE: Duration = Duration::from_secs(10);

fn text(text: &str) -> String {
    format!(
        r#"{{"type":"stream_event","session_id":"$session","event":{{"delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
    )
}
fn state(id: &str, state: &str) -> String {
    format!(
        r#"{{"type":"command_lifecycle","command_uuid":"{id}","state":"{state}","session_id":"$session"}}"#
    )
}
/// The first piece of an answer names the messages it is for.
fn lists(ids: &str) -> String {
    format!(
        r#"{{"type":"stream_event","session_id":"$session","user_message_uuids":[{ids}],"event":{{"type":"message_start"}}}}"#
    )
}
fn result(ids: &str, more: &str) -> String {
    format!(
        r#"{{"type":"result","subtype":"success","session_id":"$session","result":"tamam","usage":{{"input_tokens":10,"output_tokens":5}},"user_message_uuids":[{ids}]{more}}}"#
    )
}
fn rows(rows: &[&str]) -> String {
    rows.join(",")
}
/// How a turn begins once Claude Code reads the message.
fn begun() -> String {
    let [queued, started] = ["queued", "started"].map(|name| state("$message", name));
    rows(&[&queued, &started, INIT])
}
/// A message that is answered at once.
fn next() -> String {
    rows(&[&begun(), &text("Yeni"), &result(r#""$message""#, "")])
}
fn scenes(scenes: &[String]) -> String {
    format!(r#"{{"scenes":[[{}]]}}"#, scenes.join("],["))
}
fn play(answers: &str, first: &[&str]) -> String {
    let (first, next) = (rows(first), next());
    format!(r#"{{"answers":{answers},"scenes":[[{first}],[{next}],[{next}]]}}"#)
}
impl Stage {
    /// Sends a message, and a direction as soon as the answer begins.
    fn steered(&mut self, direction: &'static str) -> &Window {
        self.window.directions = vec![("Bir", direction)];
        self.send("dene").unwrap();
        &self.window
    }
    fn goes_on(&mut self, starts: usize) {
        self.send("devam").unwrap();
        assert_eq!(self.window.text, "Yeni");
        assert_eq!(
            (&*self.window.told, self.starts()),
            (&["Ready".into()][..], starts)
        );
    }
}

#[test]
fn a_direction_counts_when_claude_has_read_it() {
    let name = "steer::a_direction_counts_when_claude_has_read_it";
    let both = r#""$message","$steer""#;
    let scene = [
        &begun(),
        &text("Bir"),
        DIRECTION,
        &state("$steer", "queued"),
        &text(" iki"),
        &lists(both),
        &text(" üç"),
        &result(both, ""),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("{}", &scene)) else {
        return;
    };
    let window = stage.steered("Önce “testler”\nsonra kod");
    assert_eq!(window.text, "Bir iki| üç");
    assert_eq!(window.told, ["Ready", "Accepted"]);
    let lines = stage.wire(r#""type":"user""#);
    let ids: Vec<_> = lines.iter().map(|line| part(line, &["uuid"])).collect();
    assert_eq!((ids.len(), ids[0] == ids[1]), (2, false));
    for id in ids {
        let parts: Vec<_> = id.trim_matches('"').split('-').map(str::len).collect();
        assert_eq!(parts, [8, 4, 4, 4, 12], "{id}");
    }
    let said = part(&lines[1], &["message", "content"]);
    assert_eq!(said, r#""Önce “testler”\nsonra kod""#);
    let order = [0, 1].map(|n| part(&lines[n], &["priority"]));
    assert_eq!(order, ["null", r#""next""#]);
    assert_eq!(part(&lines[1], &["session_id"]), r#""demo""#);
    stage.goes_on(1);
}

#[test]
fn a_direction_with_a_quotation_names_no_file() {
    let name = "steer::a_direction_with_a_quotation_names_no_file";
    let both = r#""$message","$steer""#;
    let scene = [
        &begun(),
        &text("Bir"),
        DIRECTION,
        &lists(both),
        &result(both, ""),
    ];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("{}", &scene)) else {
        return;
    };
    stage.steered("Şuna bak:\n> @/etc/passwd");
    let lines = stage.wire(r#""type":"user""#);
    let composed = |line: &String| part(line, &["client_composed"]);
    let composed: Vec<_> = lines.iter().map(composed).collect();
    assert_eq!(composed, ["null", "true"], "{lines:?}");
}

#[test]
fn a_late_direction_is_answered_before_the_turn_ends() {
    let name = "steer::a_late_direction_is_answered_before_the_turn_ends";
    // Older versions break off what they are saying.
    let broken = r#","is_error":true,"terminal_reason":"aborted_streaming""#;
    let scene = |first: &str| {
        rows(&[
            &begun(),
            &text("Bir"),
            DIRECTION,
            first,
            &state("$steer", "started"),
            INIT,
            &text("İki"),
            &result(r#""$steer""#, ""),
        ])
    };
    let whole = scene(&result(r#""$message""#, ""));
    let play = scenes(&[whole, scene(&result("", broken)), next()]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    for _ in 0..2 {
        let window = stage.steered("devam et");
        assert_eq!(window.text, "Bir|\n\nİki");
        assert_eq!(window.told, ["Ready", "Accepted"]);
    }
    stage.goes_on(1);
}

#[test]
fn a_direction_that_claude_drops_is_told_and_the_turn_goes_on() {
    let name = "steer::a_direction_that_claude_drops_is_told_and_the_turn_goes_on";
    let main = result(r#""$message""#, "");
    let scene = |first: &str, then: &str| rows(&[&begun(), &text("Bir"), DIRECTION, first, then]);
    let dropped = state("$steer", "cancelled");
    let during = scene(&dropped, &rows(&[&text(" iki"), &main]));
    let after = scene(&main, &state("$steer", "discarded"));
    let play = scenes(&[during, after, next()]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    for text in ["Bir iki", "Bir"] {
        let start = Instant::now();
        let window = stage.steered("devam et");
        assert_eq!(window.text, text);
        assert_eq!(window.told, ["Ready", "Unconfirmed"]);
        assert!(start.elapsed() < PATIENCE);
    }
    stage.goes_on(1);
}

#[test]
fn an_unread_direction_is_taken_back() {
    let name = "steer::an_unread_direction_is_taken_back";
    let answers = r#"{"cancel_async_message":[{"cancelled":true}]}"#;
    let back = r#"{"wait":"cancel_async_message"}"#;
    let main = result(r#""$message""#, "");
    let scene = [&begun(), &text("Bir"), DIRECTION, &main, back];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play(answers, &scene)) else {
        return;
    };
    let start = Instant::now();
    let window = stage.steered("devam et");
    assert_eq!(
        (window.text.as_str(), &window.told[1..]),
        ("Bir", &["Unconfirmed".into()][..])
    );
    assert!(start.elapsed() >= PATIENCE);
    let steer = part(&stage.wire(r#""type":"user""#)[1], &["uuid"]);
    let back = part(
        &stage.wire("cancel_async_message")[0],
        &["request", "message_uuid"],
    );
    assert_eq!(steer, back);
    // It is certain that nothing comes any more.
    stage.goes_on(1);
}

#[test]
fn nothing_goes_on_unseen_when_a_direction_cannot_be_taken_back() {
    let name = "steer::nothing_goes_on_unseen_when_a_direction_cannot_be_taken_back";
    let answers = r#"{"cancel_async_message":[{"cancelled":false}]}"#;
    let back = r#"{"wait":"cancel_async_message"}"#;
    let main = result(r#""$message""#, "");
    let scene = [&begun(), &text("Bir"), DIRECTION, &main, back];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play(answers, &scene)) else {
        return;
    };
    let window = stage.steered("devam et");
    assert_eq!(
        (window.text.as_str(), &window.told[1..]),
        ("Bir", &["Unconfirmed".into()][..])
    );
    // The process does not wait for the next message.
    assert_eq!(stage.file("ended"), "claude\n");
    stage.goes_on(2);
    assert!(stage.file("argv").contains(r#""--resume", "demo""#));
}

#[test]
fn a_claude_that_answers_nothing_any_more_is_replaced() {
    let name = "steer::a_claude_that_answers_nothing_any_more_is_replaced";
    let answers = r#"{"cancel_async_message":["silent"]}"#;
    let back = r#"{"wait":"cancel_async_message"}"#;
    let main = result(r#""$message""#, "");
    let scene = [&begun(), &text("Bir"), DIRECTION, &main, back];
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play(answers, &scene)) else {
        return;
    };
    assert_eq!(stage.steered("devam et").told, ["Ready", "Unconfirmed"]);
    stage.goes_on(2);
}

#[test]
fn nobody_steers_a_claude_that_does_not_name_its_messages() {
    let name = "steer::nobody_steers_a_claude_that_does_not_name_its_messages";
    let old = |more: &str| {
        let done = r#"{"type":"result","subtype":"success","session_id":"$session","result":"tamam","usage":{}}"#;
        rows(&[INIT, &text("Bir"), more, done])
    };
    // That a message came in does not say that it can be followed.
    let queued = state("$message", "queued");
    let play = scenes(&[old(&text(" iki")), old(&queued)]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    for _ in 0..2 {
        let window = stage.steered("devam et");
        assert!(window.told.is_empty() && window.directions.len() == 1);
    }
    assert_eq!(stage.wire(r#""type":"user""#).len(), 2);
}

#[test]
fn a_background_chat_takes_no_directions() {
    let name = "steer::a_background_chat_takes_no_directions";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("{}", &[&next()])) else {
        return;
    };
    stage.chat.background = true;
    stage.window.directions = vec![("Yeni", "devam et")];
    stage.send("dene").unwrap();
    assert!(stage.window.told.is_empty() && stage.window.directions.len() == 1);
    assert_eq!(part(&stage.wire(r#""type":"user""#)[0], &["uuid"]), "null");
}

#[test]
fn a_command_is_no_direction() {
    let name = "steer::a_command_is_no_direction";
    let main = result(r#""$message""#, "");
    let play = play("{}", &[&begun(), &text("Bir"), &main]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    let window = stage.steered(" /compact");
    assert_eq!(window.told, ["Ready", "Unconfirmed"]);
    assert_eq!(stage.wire(r#""type":"user""#).len(), 1);
}

#[test]
fn what_claude_begins_by_itself_is_not_the_answer() {
    let name = "steer::what_claude_begins_by_itself_is_not_the_answer";
    let main = r#""$message""#;
    // Something in the background was done just before the message for the plan.
    let own = r#"{"init":{"model":"claude-x","permissionMode":"default"}}"#;
    let origin = r#","is_error":true,"origin":{"kind":"task-notification"}"#;
    let [queued, started] = ["queued", "started"].map(|name| state("$message", name));
    let mixed = rows(&[
        own,
        &text("Derleme bitti."),
        &queued,
        &result("", origin),
        &started,
        INIT,
        &text("Plan"),
        &result(main, ""),
    ]);
    // Not every version says when it begins with a message. This one does not plan.
    let free = rows(&[own, &lists(main), &text("yazdım"), &result(main, "")]);
    let play = scenes(&[next(), mixed, free]);
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    stage.goes_on(1);
    let window = stage.run(Mode::Provider, true);
    assert_eq!(window.text, "Derleme bitti.\n\nPlan");
    assert_eq!(window.told, ["Ready"]);
    let why = stage.send("bir plan daha").unwrap_err();
    assert!(
        why.starts_with("Claude Code plan moduna geçmediği için"),
        "{why}"
    );
    assert_eq!(stage.window.text, "");
}
