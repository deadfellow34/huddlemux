//! Why a turn of Claude Code failed. Its last line says little about that in one field: the
//! status of the request, the way the turn ended and the name of the error each know a part.
//! A used-up quota looks like any other refused request. What Claude Code said about the quota
//! before tells them apart, or the words of the last line, because it only reports a quota
//! when something about it changes.
use crate::{
    failure::{self, Failure, Kind, says_full},
    json::Value,
};

/// The name that Claude Code gives a message of its own instead of a model: what it says about
/// an error, or what a command like /compact prints. No model has written it.
const OWN: &str = "<synthetic>";
/// Whether a model has written this message, so that its name and its tokens count.
pub(super) fn written(message: &Value<'_>) -> bool {
    message["model"].text() != OWN
}
/// Whether this report refuses the message. With usage that is paid for on top the answer
/// goes on all the same.
pub(super) fn refuses(report: &Value<'_>) -> bool {
    report["status"].text() == "rejected" && !report["isUsingOverage"].yes()
}
/// What the line says without its words. `named` is the error of the message before it.
fn told(line: &Value<'_>, named: &str) -> Kind {
    match line["terminal_reason"].text() {
        "prompt_too_long" | "blocking_limit" | "rapid_refill_breaker" => return Kind::Length,
        _ if line["stop_reason"].text() == "refusal" => return Kind::Refused,
        _ => (),
    }
    match (line["api_error"].text(), named) {
        ("connection_failed" | "network_edge_blocked", _) => return Kind::Offline,
        ("request_too_large", _) => return Kind::Length,
        (_, "authentication_failed" | "oauth_org_not_allowed") => return Kind::Login,
        (_, "billing_error") => return Kind::Quota,
        (_, "rate_limit") => return Kind::Limit,
        (_, "model_not_found") => return Kind::Model,
        (_, "max_output_tokens") => return Kind::Length,
        (_, "server_error" | "overloaded") => return Kind::Busy,
        _ => (),
    }
    // Claude Code asks for a new sign-in after a 403 as well.
    match line["api_error_status"].number().unwrap_or(0) {
        403 => Kind::Login,
        404 => Kind::Model,
        413 => Kind::Length,
        code => failure::status(code),
    }
}
/// What the safety check took a request for, from the lines before the last one.
#[derive(Default)]
pub(super) struct Safety(String);
impl Safety {
    /// The end of the message has it, and newer versions send a line of its own too.
    pub fn observe(&mut self, line: &Value<'_>) {
        let delta = &line["event"]["delta"];
        if delta["stop_reason"].text() == "refusal" {
            self.0 = delta["stop_details"]["category"].text().into()
        }
        let own = line["api_refusal_category"].text();
        if line["subtype"].text() == "model_refusal_no_fallback" && !own.is_empty() {
            self.0 = own.into()
        }
    }
}
/// Why a turn failed, from its last line. `refused`: the quota was refused during the turn.
pub(super) fn judge(line: &Value<'_>, named: &str, refused: bool, safety: &Safety) -> Failure {
    if line["stop_reason"].text() == "refusal" && told(line, named) == Kind::Refused {
        return Failure::refused(&safety.0);
    }
    let mut failure = Failure::provider(line);
    if failure.kind == Kind::Unknown {
        failure = Failure {
            number: line["api_error_status"].number(),
            ..Failure::of(told(line, named))
        }
    }
    let full = refused || says_full(line["result"].text());
    if full && matches!(failure.kind, Kind::Unknown | Kind::Limit) {
        return Failure::of(Kind::Quota);
    }
    failure
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn kind(line: &str, refused: bool) -> Kind {
        judge(
            &json::parse(line.as_bytes()).unwrap(),
            "",
            refused,
            &Safety::default(),
        )
        .kind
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
            "You're out of usage credits. Run /usage-credits to keep using Fable",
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
    fn a_refusal_says_what_the_safety_check_took_it_for() {
        let end = r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"refusal","stop_details":{"type":"refusal","category":"bio","explanation":"SECRET"}}}}"#;
        let own = r#"{"type":"system","subtype":"model_refusal_no_fallback","api_refusal_category":"cyber","api_refusal_explanation":"SECRET"}"#;
        let bare = r#"{"type":"system","subtype":"model_refusal_no_fallback","api_refusal_category":null}"#;
        let retried = r#"{"type":"system","subtype":"model_refusal_fallback","api_refusal_category":"cyber"}"#;
        let last = r#"{"type":"result","subtype":"success","is_error":true,"stop_reason":"refusal","result":"SECRET"}"#;
        for (lines, code) in [
            (vec![end], "refused_bio"),
            (vec![own], "refused_cyber"),
            (vec![end, own], "refused_cyber"),
            (vec![end, bare], "refused_bio"),
            (vec![retried], "refused_safety"),
            (vec![], "refused_safety"),
        ] {
            let mut safety = Safety::default();
            for line in lines {
                safety.observe(&json::parse(line.as_bytes()).unwrap())
            }
            let f = judge(&json::parse(last.as_bytes()).unwrap(), "", false, &safety);
            assert_eq!((f.kind, f.code), (Kind::Refused, code));
        }
    }
    #[test]
    fn the_last_line_says_why_without_its_words() {
        // As Claude Code 2.1.358 ends a turn. The second field is the error of the message
        // before it, which older versions send alone.
        for (fields, named, kind) in [
            (
                r#""terminal_reason":"api_error","api_error_status":401,"api_error_type":"authentication_error""#,
                "authentication_failed",
                Kind::Login,
            ),
            (
                r#""api_error_status":403,"api_error_type":"permission_error""#,
                "",
                Kind::Login,
            ),
            (
                r#""terminal_reason":"api_error","api_error_status":404"#,
                "model_not_found",
                Kind::Model,
            ),
            (
                r#""terminal_reason":"prompt_too_long","api_error_status":400"#,
                "invalid_request",
                Kind::Length,
            ),
            (
                r#""terminal_reason":"api_error","api_error_status":429,"api_error_type":"rate_limit_error""#,
                "rate_limit",
                Kind::Limit,
            ),
            (r#""api_error_status":529"#, "server_error", Kind::Busy),
            (r#""api_error_status":500"#, "", Kind::Busy),
            (
                r#""api_error_status":null,"api_error":"connection_failed""#,
                "server_error",
                Kind::Offline,
            ),
            (r#""api_error_status":400"#, "billing_error", Kind::Quota),
            (
                r#""api_error_status":null,"stop_reason":"refusal""#,
                "invalid_request",
                Kind::Refused,
            ),
            (r#""api_error_status":400"#, "unknown", Kind::Unknown),
            (r#""terminal_reason":"model_error""#, "", Kind::Unknown),
        ] {
            let line = format!(
                r#"{{"type":"result","subtype":"success","is_error":true,{fields},"result":"API Error"}}"#
            );
            let line = json::parse(line.as_bytes()).unwrap();
            assert_eq!(
                judge(&line, named, false, &Safety::default()).kind,
                kind,
                "{fields}"
            );
        }
        // A used-up quota has the status of any other refused request.
        let line = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"api_error_type":"rate_limit_error","result":"You've hit your limit · resets 3pm"}"#;
        let line = json::parse(line.as_bytes()).unwrap();
        assert_eq!(
            judge(&line, "rate_limit", false, &Safety::default()).kind,
            Kind::Quota
        );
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
