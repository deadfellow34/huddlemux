//! A hook of the user can stop a message before the model reads it, or the work on it. The turn
//! then ends like any other, so whoever waits for an answer has to learn why none came.
use super::{WORDS, shown};
use crate::json::Value;

const MESSAGE: &str = "Bir hook mesajını durdurdu, asistan onu okumadı";
const WORK: &str = "Bir hook Codex’i durdurdu";
const STEP: &str = "Bir hook Codex’in bir adımını engelledi";
/// What else Claude Code warns about beside an answer.
const WARNS: &str = "Claude Code uyardı";

/// Whether a notice is one of these.
pub(super) fn told(notice: &str) -> bool {
    [MESSAGE, WORK, STEP, WARNS]
        .iter()
        .any(|says| notice.starts_with(says))
}
fn say(what: &str, why: &str) -> String {
    match &*shown(why, WORDS) {
        "" => what.into(),
        why => format!("{what}: {why}"),
    }
}
/// What Claude Code warns about in a line of its own. The words of its other levels are for
/// its own terminal.
pub(super) fn claude(line: &Value<'_>) -> Option<String> {
    let words = line["content"].text().trim();
    let warns = line["type"].text() == "system"
        && line["subtype"].text() == "informational"
        && line["level"].text() == "warning";
    if !warns || words.is_empty() {
        return None;
    }
    // A newer one says the reason by itself. In the words the command of the hook stands first.
    let reason = line["prompt_submit_outcome"]["reason"].text().trim();
    if !reason.is_empty() {
        return Some(say(MESSAGE, reason));
    }
    let stops = ["operation blocked by hook", "Operation stopped by hook"];
    let why = stops.iter().find_map(|says| words.split_once(says));
    Some(match why {
        // The message itself stands behind the reason, also behind none at all.
        Some((_, why)) => {
            let why = why.split("Original prompt:").next().unwrap_or_default();
            let why = why.trim_start_matches(':').trim();
            say(MESSAGE, why.split("\n\n").next().unwrap_or_default())
        }
        None => say(WARNS, words),
    })
}
/// What a hook of Codex has stopped. `run` tells of one hook that is done.
pub(super) fn codex(run: &Value<'_>) -> Option<String> {
    let what = match (run["eventName"].text(), run["status"].text()) {
        ("userPromptSubmit", "blocked" | "stopped") => MESSAGE,
        // With a no to the end of a turn the hook only has Codex go on.
        ("stop" | "subagentStop", "blocked") => return None,
        (_, "blocked") => STEP,
        (_, "stopped") => WORK,
        _ => return None,
    };
    let entries = run["entries"].items().iter();
    // The context is for the model.
    let why = entries.filter(|entry| entry["kind"].text() != "context");
    let why: Vec<_> = why.map(|entry| entry["text"].text().trim()).collect();
    Some(say(what, &why.join(" · ")))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::subscription::{
        codex_stop::tests::conn,
        window::{DONE, Window, claude},
    };

    /// As Claude Code 2.1.358 words it. The message stands behind the reason.
    #[test]
    fn a_message_that_a_hook_of_claude_stops_is_told() {
        let warns = |level: &str, words: &str| {
            format!(
                r#"{{"type":"system","subtype":"informational","level":"{level}","content":"{words}","session_id":"d"}}"#
            )
        };
        let key = format!("sk-ant-api03-{}", "a1B2c3D4".repeat(5));
        let blocked = format!(
            "UserPromptSubmit operation blocked by hook:\\nSecret {key} found\\n\\nOriginal prompt: dene"
        );
        let (result, window) = claude(&[&warns("warning", &blocked), DONE]);
        assert!(result.is_ok());
        let [line] = &window.told[..] else {
            panic!("{:?}", window.told)
        };
        assert!(line.starts_with("Bir hook mesajını durdurdu, asistan onu okumadı: Secret "));
        assert!(!line.contains("a1B2") && !line.contains("dene"), "{line}");
        assert!(told(line));
        // Recorded from 2.1.358.
        let recorded = r#"{"type":"system","subtype":"informational","content":"UserPromptSubmit operation blocked by hook:\n[sh kontrol.sh]: Yasak kelime\n\n\nOriginal prompt: deneme","level":"warning","prevent_continuation":true,"prompt_submit_outcome":{"kind":"blocked_by_hook","prompt_kept":false,"reason":"Yasak kelime"},"session_id":"d"}"#;
        assert_eq!(
            claude(&[recorded, DONE]).1.told,
            ["Bir hook mesajını durdurdu, asistan onu okumadı: Yasak kelime"]
        );
        // A hook need not give a reason. The message is none.
        let silent = "UserPromptSubmit operation blocked by hook:\\n\\n\\nOriginal prompt: gizli";
        let (_, window) = claude(&[&warns("warning", silent), DONE]);
        assert_eq!(window.told, [MESSAGE]);
        let other = warns("warning", "The model is old.");
        let (_, window) = claude(&[&other, &other, DONE]);
        assert_eq!(window.told, ["Claude Code uyardı: The model is old."; 2]);
        assert!(told(&window.told[0]));
        let quiet = warns("info", &blocked);
        assert_eq!(claude(&[&quiet, DONE]).1.told, [""; 0]);
    }
    #[test]
    fn what_a_hook_of_codex_stops_is_told() {
        let says = |event: &str, status: &str| {
            let hook = format!(
                r#"{{"method":"hook/completed","params":{{"threadId":"d","turnId":"t2","run":{{"eventName":"{event}","status":"{status}","entries":[{{"kind":"context","text":"x"}},{{"kind":"feedback","text":"Yasak kelime"}}]}}}}}}"#
            );
            let mut codex = conn(&format!(
                r#"read ask; echo '{{"id":5,"result":{{"turn":{{"id":"t2"}}}}}}
{hook}
{{"method":"turn/completed","params":{{"threadId":"d","turn":{{"id":"t2","status":"completed"}}}}}}'; read end"#
            ));
            let mut window = Window::new();
            codex.codex_turn(Some("[]"), &mut window).unwrap();
            assert!(window.told.iter().all(|line| told(line)));
            window.told
        };
        let message = "Bir hook mesajını durdurdu, asistan onu okumadı: Yasak kelime";
        assert_eq!(says("userPromptSubmit", "blocked"), [message]);
        assert_eq!(says("userPromptSubmit", "stopped"), [message]);
        let work = "Bir hook Codex’i durdurdu: Yasak kelime";
        assert_eq!(says("postToolUse", "stopped"), [work]);
        let step = "Bir hook Codex’in bir adımını engelledi: Yasak kelime";
        assert_eq!(says("preToolUse", "blocked"), [step]);
        // With this one the hook only has Codex go on.
        assert_eq!(says("stop", "blocked"), [""; 0]);
        assert_eq!(says("preToolUse", "completed"), [""; 0]);
    }
}
