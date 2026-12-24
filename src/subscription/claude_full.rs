//! Claude Code ends a turn that met a used-up quota like any other failed one: its last
//! line has no code for it. What it said about the quota before tells them apart, or the
//! words of that line, because it only reports a quota when something about it changes.
use crate::{
    failure::{Failure, Kind},
    json::Value,
};

/// Whether this report refuses the message. With usage that is paid for on top the answer
/// goes on all the same.
pub(super) fn refuses(report: &Value<'_>) -> bool {
    report["status"].text() == "rejected" && !report["isUsingOverage"].yes()
}
/// Why a turn failed, from its last line. `refused`: the quota was refused during the turn.
pub(super) fn judge(line: &Value<'_>, refused: bool) -> Failure {
    let told = Failure::provider(line);
    let full = refused || says_full(line["result"].text());
    if told.kind == Kind::Unknown && full {
        return Failure::of(Kind::Quota);
    }
    told
}
/// "You've hit your weekly limit", "5-hour limit reached" and the like. A server that is
/// busy speaks of limits too, but says "rate limit" or "not your usage limit".
fn says_full(words: &str) -> bool {
    let words = words.to_lowercase();
    let own = words
        .split_once("hit your ")
        .is_some_and(|(_, rest)| rest.contains("limit"));
    let reached = words.contains("limit reached") && !words.contains("rate limit");
    own || reached || words.contains("out of extra usage")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn kind(line: &str, refused: bool) -> Kind {
        judge(&json::parse(line.as_bytes()).unwrap(), refused).kind
    }
    fn says(words: &str) -> Kind {
        let line = format!(
            r#"{{"type":"result","subtype":"success","is_error":true,"result":{}}}"#,
            json::quote(words)
        );
        kind(&line, false)
    }

    #[test]
    fn a_used_up_quota_is_known_by_its_words() {
        for words in [
            "You've hit your limit · resets 3pm (Europe/Istanbul)",
            "You've hit your weekly limit · resets Dec 27",
            "Claude AI usage limit reached|1766491200",
            "5-hour limit reached ∙ resets 3pm",
            "You're out of extra usage · resets 3pm",
        ] {
            assert_eq!(says(words), Kind::Quota, "{words}");
        }
        for words in [
            "",
            "API Error: Rate limit reached",
            "API Error: Server is temporarily limiting requests (not your usage limit)",
            "API Error: 500 Internal server error",
            "Prompt is too long",
        ] {
            assert_eq!(says(words), Kind::Unknown, "{words}");
        }
    }
    #[test]
    fn a_refusal_counts_unless_the_line_names_another_reason() {
        let line = r#"{"type":"result","subtype":"error_during_execution"}"#;
        assert_eq!(kind(line, true), Kind::Quota);
        assert_eq!(kind(line, false), Kind::Unknown);
        let line = r#"{"type":"result","subtype":"error_max_turns"}"#;
        assert_eq!(kind(line, true), Kind::Length);
    }
    #[test]
    fn usage_that_is_paid_for_on_top_is_no_refusal() {
        for (report, refused) in [
            (r#"{"status":"rejected"}"#, true),
            (r#"{"status":"rejected","isUsingOverage":false}"#, true),
            (r#"{"status":"rejected","isUsingOverage":true}"#, false),
            (r#"{"status":"allowed_warning"}"#, false),
            ("{}", false),
        ] {
            let report = json::parse(report.as_bytes()).unwrap();
            assert_eq!(refuses(&report), refused);
        }
    }
}
