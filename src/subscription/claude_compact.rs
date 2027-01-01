//! A Claude chat that makes a summary of itself: after /compact, or on its own when the
//! context is nearly full. Claude Code works on that for a minute or two without a word, and
//! its answer to the command is empty.
use super::{
    WORDS,
    codex_compact::{DONE, PHASE},
    shown,
};
use crate::{
    json::Value,
    stream::{Event, Sink},
    time,
};

const UNSUMMED: &str = "Claude konuşmayı özetleyemedi, sohbet olduğu gibi duruyor";
/// Whether a notice says that there is no summary.
pub(super) fn told(notice: &str) -> bool {
    notice.starts_with(UNSUMMED)
}
/// The same with the reason, if Claude Code gave one.
fn unsummed(why: &str) -> String {
    match &*shown(why, WORDS) {
        "" => UNSUMMED.into(),
        why => format!("{UNSUMMED}: {why}"),
    }
}

#[derive(Default)]
pub(super) struct Summary {
    /// The user asked for the one that was made last.
    asked: bool,
}
impl Summary {
    /// Reads a line of the kind "system". What is not about a summary changes nothing.
    pub fn see(&mut self, line: &Value<'_>, out: &mut dyn Sink) {
        match line["subtype"].text() {
            "status" if line["status"].text() == "compacting" => {
                out.state().progress.phase = PHASE.into()
            }
            "status" if line["compact_result"].exists() => {
                out.state().progress.phase = "Yanıt bekleniyor".into();
                if line["compact_result"].text() == "failed" {
                    out.event(Event::Notice(unsummed(line["compact_error"].text())))
                }
            }
            "compact_boundary" => self.made(&line["compact_metadata"], out),
            _ => return,
        }
        out.refresh()
    }
    /// The summary has taken the place of the conversation.
    fn made(&mut self, facts: &Value<'_>, out: &mut dyn Sink) {
        self.asked = facts["trigger"].text() == "manual";
        out.event(Event::Mark(None));
        let state = out.state();
        state.invalidate();
        // An older Claude Code does not say how much is left. Then the next answer does.
        if let Some(left) = facts["post_tokens"].number::<u64>().filter(|n| *n > 0) {
            state.context = Some(left);
            state.estimated = true;
            state.measured = Some(time::now())
        }
    }
    /// What the window shows for the last line of a turn that has said nothing.
    pub fn answer<'a>(&mut self, words: &'a str) -> &'a str {
        match std::mem::take(&mut self.asked) && words.trim().is_empty() {
            true => DONE,
            false => words,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::window::Window, *};
    use crate::json;

    #[cfg(unix)]
    #[test]
    fn a_summary_that_failed_is_told() {
        use crate::subscription::window::{DONE, claude};
        let failed = |why: &str| {
            format!(
                r#"{{"type":"system","subtype":"status","status":null,"compact_result":"failed"{why},"session_id":"d"}}"#
            )
        };
        let plain = "Claude konuşmayı özetleyemedi, sohbet olduğu gibi duruyor";
        for (why, says) in [
            ("", plain.to_owned()),
            (
                r#","compact_error":"Not enough messages to compact.""#,
                format!("{plain}: Not enough messages to compact."),
            ),
        ] {
            let (result, window) = claude(&[&failed(why), DONE]);
            assert!(result.is_ok());
            assert_eq!(window.told, [&*says]);
            assert!(told(&says));
        }
        let fine = r#"{"type":"system","subtype":"status","status":null,"compact_result":"success","session_id":"d"}"#;
        assert_eq!(claude(&[fine, DONE]).1.told, [""; 0]);
    }
    #[test]
    fn a_summary_shows_that_it_is_made_and_what_is_left() {
        let mut window = Window::new();
        let mut summary = Summary::default();
        window.state().context = Some(90_000);
        let mut see = |line: &str| {
            summary.see(&json::parse(line.as_bytes()).unwrap(), &mut window);
            let state = window.state();
            (state.progress.phase.clone(), state.context)
        };
        let compacting = r#"{"type":"system","subtype":"status","status":"compacting"}"#;
        assert_eq!(see(compacting), (PHASE.into(), Some(90_000)));
        // One that did not work out leaves everything as it was.
        let failed = r#"{"type":"system","subtype":"status","status":null,"compact_result":"failed","compact_error":"x"}"#;
        assert_eq!(see(failed), ("Yanıt bekleniyor".into(), Some(90_000)));
        let made = r#"{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"auto","post_tokens":2472}}"#;
        assert_eq!(see(made).1, Some(2472));
        let older = r#"{"type":"system","subtype":"compact_boundary"}"#;
        assert_eq!(see(older).1, None);
        // The words are only for the one who asked, and only once.
        assert_eq!(summary.answer(""), "");
        let asked = r#"{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"manual"}}"#;
        summary.see(&json::parse(asked.as_bytes()).unwrap(), &mut window);
        assert_eq!([summary.answer(""), summary.answer("")], [DONE, ""]);
    }
}
