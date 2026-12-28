//! What agy 1.6.4 asks before a step, as it was recorded: its names, its order and its answers.
use super::*;
use crate::{
    refusal::ENDED,
    stream::{Answer, Ask},
};

/// A window that gives one answer to every card.
struct Answers(
    crate::subscription::window::Window,
    Option<Answer>,
    Vec<Ask>,
    Vec<Tool>,
);
impl Sink for Answers {
    fn state(&mut self) -> &mut crate::hud::Hud {
        self.0.state()
    }
    fn push(&mut self, text: &str) {
        self.0.push(text)
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::Tool(tool) => self.3.push(tool),
            event => self.0.event(event),
        }
    }
    fn cancelled(&self) -> bool {
        false
    }
    fn request(&mut self, _: u64, ask: &Ask) -> Option<Answer> {
        self.2.push(ask.clone());
        self.1.clone()
    }
}
const RUN: &str = r#""toolCallId":"c","name":"run_command","kind":"execute","title":"echo merhaba > a.txt","rawInput":{"CommandLine":"echo merhaba > a.txt","WaitMsBeforeAsync":5000,"toolSummary":"Write merhaba to a.txt"}"#;
const WRITE: &str = r#""toolCallId":"c","name":"write_file","kind":"edit","title":"File b.txt","locations":[{"path":"/kargo/b.txt"}],"rawInput":{"Content":"one\\ntwo\\nthree\\n","Overwrite":true,"Path":"/kargo/b.txt"}"#;
const WROTE: &str =
    r#","content":[{"type":"diff","path":"/kargo/b.txt","newText":"one\\ntwo\\nthree\\n"}]"#;
const EDIT: &str = r#""toolCallId":"c","name":"edit_file","kind":"edit","title":"File b.txt","locations":[{"path":"/kargo/b.txt"}],"rawInput":{"Path":"/kargo/b.txt","Replacement":"2","Target":"two"}"#;
const EDITED: &str =
    r#","content":[{"type":"diff","path":"/kargo/b.txt","newText":"2","oldText":"two"}]"#;

/// One step that agy asks about, and what came of it. `ends` is what it does with the answer.
fn step(name: &str, call: &str, diff: &str, answer: Answer, ends: &str) -> (Answers, String) {
    let update = |kind: &str, state: &str| {
        told(&format!(
            r#"{{"sessionUpdate":"{kind}",{call},"status":"{state}"}}"#
        ))
    };
    let asks = format!(
        r#"echo '{{"jsonrpc":"2.0","id":"1","method":"session/request_permission","params":{{"sessionId":"s","toolCall":{{"sessionUpdate":"tool_call",{call},"status":"pending"{diff}}},"options":[{{"optionId":"allow","name":"Allow","kind":"allow_once"}},{{"optionId":"deny","name":"Deny","kind":"reject_once"}}]}}}}'"#
    );
    let script = [
        "read a",
        &update("tool_call", "in_progress"),
        &update("tool_call_update", "pending"),
        &asks,
        "read b\necho \"$b\" > heard",
        &update("tool_call_update", "in_progress"),
        ends,
        DONE,
        "read c",
    ];
    let (dir, mut agent) = client(name, &script.join("\n"));
    let window = crate::subscription::window::Window::new();
    let mut out = Answers(window, Some(answer), vec![], vec![]);
    agent.send("dene", &[], &mut out).unwrap();
    drop(agent);
    let heard = fs::read_to_string(dir.join("heard")).unwrap();
    fs::remove_dir_all(dir).unwrap();
    (out, heard)
}
#[test]
fn each_step_that_agy_asks_about_gets_a_card_with_all_of_it() {
    let over =
        told(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c","status":"completed"}"#);
    let run = r#""CommandLine":"echo merhaba > a.txt""#;
    for (name, call, diff, shows) in [
        ("agy-asks-run", RUN, "", vec![run]),
        ("agy-asks-write", WRITE, WROTE, vec!["+one\n+two\n+three"]),
        ("agy-asks-edit", EDIT, EDITED, vec!["\n-two\n", "\n+2\n"]),
    ] {
        let (out, heard) = step(name, call, diff, Answer::Allow, &over);
        assert_eq!(out.2.len(), 1, "{name}: {:?}", out.3);
        let ask = &out.2[0];
        let whole = shows.iter().all(|part| ask.detail.contains(part));
        assert!(whole, "{name}: {}", ask.detail);
        // It offers no lasting yes here, so there is none to press.
        assert!(!ask.lasting && ask.session.is_none() && ask.fits());
        assert!(heard.contains(r#""id":"1""#) && heard.contains(r#""optionId":"allow""#));
        assert_eq!(out.3.last().unwrap().status, "Tamamlandı", "{name}");
        assert!(out.0.told.is_empty(), "{:?}", out.0.told);
    }
}
/// It tells such a step as one that failed, and says nothing more in this turn.
#[test]
fn a_step_that_was_turned_down_is_no_error_and_the_end_without_a_word_is_explained() {
    let failed = told(&format!(
        r#"{{"sessionUpdate":"tool_call_update",{RUN},"status":"failed","rawOutput":"permission check failed: user denied permission to run command","content":[{{"type":"content","content":{{"type":"text","text":"permission check failed: user denied permission to run command"}}}}]}}"#
    ));
    let (mut out, heard) = step("agy-denied", RUN, "", Answer::Deny, &failed);
    assert!(heard.contains(r#""optionId":"deny""#), "{heard}");
    assert_eq!(out.3.last().unwrap().status, "Reddedildi");
    assert!(out.state().progress.active.is_empty());
    assert_eq!(out.0.told, [ENDED]);
    // With words behind it nothing has to be explained.
    let says =
        told(r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Peki"}}"#);
    let ends = format!("{failed}\n{says}");
    let (out, _) = step("agy-denied-says", RUN, "", Answer::Deny, &ends);
    assert_eq!((out.0.said.as_str(), out.0.told.len()), ("Peki", 0));
}
/// One line can be a whole minified file. The rest of the change is short enough for a card.
#[test]
fn a_change_of_which_a_line_is_missing_gets_no_card() {
    let over = told(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c","status":"failed"}"#);
    let call = r#""toolCallId":"c","name":"write_file","kind":"edit","title":"File b.js""#;
    let part = |path: &str, text: &str| {
        format!(r#"{{"type":"diff","path":"/kargo/{path}","newText":"{text}"}}"#)
    };
    let long = format!("// zararsiz\\\\n{}", "x();".repeat(80_000));
    let (small, long) = (part("a.js", "a"), part("b.js", &long));
    for (name, parts, cards) in [
        ("agy-whole", small.clone(), 1),
        ("agy-cut", long.clone(), 0),
        ("agy-cut-first", format!("{long},{small}"), 0),
        ("agy-cut-last", format!("{small},{long}"), 0),
    ] {
        let diff = format!(r#","content":[{parts}]"#);
        let (out, heard) = step(name, call, &diff, Answer::Allow, &over);
        assert_eq!(out.2.len(), cards, "{name}");
        let yes = heard.contains(r#""optionId":"allow""#);
        assert_eq!(yes, cards == 1, "{name}: {heard}");
        let told = out.3.iter().any(|step| step.reason == crate::refusal::DIFF);
        assert_eq!(told, cards == 0, "{name}");
    }
}
