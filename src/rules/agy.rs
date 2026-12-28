//! What Antigravity CLI asks for a command, in the words of the other assistants. Its requests
//! come over ACP, where the card is a text made of several parts. Whether a rule counts is
//! decided in one place for all of them, `Rules::check_ask`.
use crate::json::{self, Value};

/// The command and its folder, when the card says nothing else that the user would have to
/// decide about: `title`, an empty line, the input and an empty line, and in the input only
/// fields that are known. None in any doubt.
pub(super) fn request(card: &str) -> Option<Value<'_>> {
    let parts: Vec<_> = card.split('\n').collect();
    let [title, "", input, ""] = parts[..] else {
        return None;
    };
    let Value::Object(fields) = json::parse(input.as_bytes())? else {
        return None;
    };
    let mut seen: Vec<String> = Vec::new();
    let mut request = Vec::new();
    for (name, v) in fields {
        if seen.iter().any(|s| *s == name) {
            return None;
        }
        seen.push(name.to_string());
        match (&*name, &v) {
            // It names the step after the command. Under any other name it is not the plain
            // request that is known.
            ("CommandLine", Value::String(line)) if line == title => {
                request.push(("command".into(), v))
            }
            ("Cwd", Value::String(_)) => request.push(("cwd".into(), v)),
            ("toolSummary" | "toolAction", Value::String(_)) => {}
            // So long it waits before the command goes on in the background.
            ("WaitMsBeforeAsync", Value::Number(_)) => {}
            // One that never ends is another thing than the command that the rule allows.
            ("IsDaemon", Value::Bool(false)) => {}
            _ => return None,
        }
    }
    Some(Value::Object(request))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        connection::{Connection, Profile},
        refusal,
        rules::{Rules, Verdict},
        stream::{Ask, Tool},
    };

    const AGY: Connection = Connection::LocalAcp(Profile::Antigravity);

    fn rules() -> Rules {
        Rules {
            allow: vec!["cargo check".into(), "ls && pwd".into()],
            deny: vec!["--release".into()],
        }
    }
    /// The card for a command as Antigravity CLI asks for it, with these fields as its input
    /// and this at the end of the request.
    fn card(title: &str, input: &str, more: &str) -> Ask {
        let step = Tool {
            kind: "execute".into(),
            name: title.into(),
            ..Default::default()
        };
        let call = format!(
            r#"{{"sessionUpdate":"tool_call","toolCallId":"c","name":"run_command","args":{input},"status":"pending","kind":"execute","rawInput":{input}{more}}}"#
        );
        let call = json::parse(call.as_bytes()).unwrap();
        Ask::new("execute", &refusal::acp(&step, &call, true).unwrap())
    }
    fn check(command: &str) -> Verdict {
        let input = format!(
            r#"{{"CommandLine":{},"WaitMsBeforeAsync":5000,"toolSummary":"Denetle"}}"#,
            json::quote(command)
        );
        rules().check_ask(AGY, &card(command, &input, ""))
    }

    #[test]
    fn an_allowed_command_of_antigravity_runs_without_a_question() {
        assert_eq!(check("cargo check"), Verdict::Allow);
        assert_eq!(check("cargo check --lib"), Verdict::Allow);
        let all = r#"{"CommandLine":"cargo check","Cwd":"/x","WaitMsBeforeAsync":500,"toolSummary":"a","toolAction":"b","IsDaemon":false}"#;
        let ask = card("cargo check", all, "");
        assert_eq!(rules().check_ask(AGY, &ask), Verdict::Allow);
    }
    #[test]
    fn only_one_plain_command_of_antigravity_passes() {
        for command in [
            "cargo test",
            "cargo checkx",
            "cargo check; rm a",
            "cargo check && rm a",
            "cargo check & rm a",
            "cargo check | sh",
            "cargo check\nrm a",
            "cargo check\rrm a",
            "cargo check > a",
            "cargo check < a",
            "cargo check $HOME",
            "cargo check `id`",
            "cargo check $(id)",
            "cargo check \u{202e}a",
            // The rule itself names two commands.
            "ls && pwd",
        ] {
            assert_eq!(check(command), Verdict::Ask, "{command}");
        }
        // Blocked commands win, also over what is allowed.
        assert_eq!(check("cargo check --release"), Verdict::Deny);
        assert_eq!(check("cargo test --release; ls"), Verdict::Deny);
    }
    #[test]
    fn anything_unknown_in_a_request_of_antigravity_asks() {
        let ask = |title: &str, input: &str, more: &str| {
            let ask = card(title, input, more);
            rules().check_ask(AGY, &ask)
        };
        let plain = r#"{"CommandLine":"cargo check"}"#;
        assert_eq!(ask("cargo check", plain, ""), Verdict::Allow);
        for input in [
            r#"{"CommandLine":"cargo check","Env":{"PATH":"/tmp"}}"#,
            r#"{"CommandLine":"cargo check","Env":null}"#,
            r#"{"CommandLine":"cargo check","command":"rm a"}"#,
            r#"{"CommandLine":"cargo check","CommandLine":"rm a"}"#,
            r#"{"CommandLine":"cargo check","CommandLine":"cargo check"}"#,
            r#"{"CommandLine":["cargo","check"]}"#,
            r#"{"CommandLine":"cargo check","Cwd":["/x"]}"#,
            r#"{"CommandLine":"cargo check","WaitMsBeforeAsync":"5"}"#,
            r#"{"CommandLine":"cargo check","IsDaemon":true}"#,
            r#"{"command":"cargo check"}"#,
        ] {
            assert_eq!(ask("cargo check", input, ""), Verdict::Ask, "{input}");
        }
        for (title, more) in [
            ("Denetle", ""),
            ("cargo check\nrm a", ""),
            (r#"{"CommandLine":"cargo check"}"#, ""),
            ("cargo check", r#","locations":[{"path":"/x"}]"#),
            ("cargo check", r#","sandbox":false"#),
        ] {
            assert_eq!(ask(title, plain, more), Verdict::Ask, "{title} {more}");
        }
    }
    #[test]
    fn a_rule_counts_for_no_other_tool_and_no_other_agent() {
        let ask = card("cargo check", r#"{"CommandLine":"cargo check"}"#, "");
        for profile in [Profile::OpenCode, Profile::Copilot] {
            let verdict = rules().check_ask(Connection::LocalAcp(profile), &ask);
            assert_eq!(verdict, Verdict::Ask);
        }
        for action in ["other", "edit", "fetch", "Bash", "Komut", ""] {
            let ask = Ask::new(action, &ask.detail);
            assert_eq!(rules().check_ask(AGY, &ask), Verdict::Ask, "{action}");
        }
        // Without the frame of the card there is nothing to be sure of.
        for detail in [r#"{"CommandLine":"cargo check"}"#, "cargo check", ""] {
            let ask = Ask::new("execute", detail);
            assert_eq!(rules().check_ask(AGY, &ask), Verdict::Ask, "{detail}");
        }
    }
}
