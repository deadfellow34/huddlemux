//! What a sub-agent of Codex is asked to say of its task.
//!
//! Since its agents write to each other in sealed letters, Codex shows nobody the words with
//! which one was started, also not its own user. So each one is asked to begin with its task
//! in its own words. A window shows that in the place of the words that nobody can read.
use super::{Pipe, codex_mode};
use crate::{
    json::{self, Value, quote},
    stream::Sink,
};
use std::path::Path;

/// How the message with the task begins, in any language.
pub const MARK: &str = "Task:";
const HINT: &str = "Before anything else, write one short message that begins with `Task:` and says in your own words, in the language of the user, what you were asked to do: the goal, the scope and any limits. Then do the work.";
/// The first version that is known to take the wish.
const SINCE: (u32, u32) = (0, 179);
const CREW: &str = "multi_agent_v2";
const WISH: &str = "subagent_developer_instructions";

/// The task that a sub-agent tells with its first words, and what it says after that: one
/// that needs no tool has its answer there. None: the words are about something else.
pub fn task(words: &str) -> Option<(&str, &str)> {
    let words = words.trim_start().trim_start_matches(['*', '`']);
    let words = words.strip_prefix(MARK)?.trim_start_matches(['*', '`']);
    let words = words.trim();
    let end = ["\n\n", "\n\r\n"].iter().filter_map(|gap| words.find(gap));
    let (task, rest) = words.split_at(end.min().unwrap_or(words.len()));
    (!task.is_empty()).then(|| (task.trim_end(), rest.trim_start()))
}
/// The version of the program that answered so: `huddlemux/0.179.0 (…)`.
pub(super) fn version(agent: &str) -> Option<(u32, u32)> {
    let version = agent.split_once('/').map_or("", |(_, rest)| rest);
    let mut parts = version.split(['.', '-', ' ']).map(str::parse::<u32>);
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => Some((major, minor)),
        _ => None,
    }
}
/// Whether that one takes the wish.
pub(super) fn takes(version: Option<(u32, u32)>) -> bool {
    version.is_some_and(|version| version >= SINCE)
}
/// The entry for the settings of a new thread with the wish. None: the user has a wish of
/// their own there, or nobody knows.
fn field(config: &Value<'_>) -> Option<String> {
    if !config.exists() {
        return None;
    }
    let own = &config["features"][CREW];
    if own[WISH].exists() {
        return None;
    }
    let hint = quote(HINT);
    Some(match own {
        // The whole of it would be replaced, and with that what the user has switched.
        Value::Bool(on) => {
            format!(r#""features.{CREW}":{{"enabled":{on},"{WISH}":{hint}}}"#)
        }
        _ => format!(r#""features.{CREW}.{WISH}":{hint}"#),
    })
}
/// The same for a chat in this folder.
pub(super) fn wish(
    pipe: &mut Pipe,
    cwd: &Path,
    out: &mut dyn Sink,
) -> Result<Option<String>, String> {
    let line = codex_mode::config(pipe, cwd, out)?;
    let v = json::parse(&line).unwrap_or(Value::Null);
    Ok(field(&v["result"]["config"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(config: &str) -> Option<String> {
        field(&json::parse(config.as_bytes()).unwrap())
    }

    #[test]
    fn a_sub_agent_is_asked_for_its_task_unless_the_user_asks_it_something_else() {
        let plain = asked(r#"{"model":"gpt-x","features":{"network_proxy":null}}"#).unwrap();
        let whole = format!("{{{plain}}}");
        let v = json::parse(whole.as_bytes()).unwrap();
        let key = "features.multi_agent_v2.subagent_developer_instructions";
        assert_eq!(v[key].text(), HINT);
        assert_eq!(asked(r#"{"features":null}"#), Some(plain.clone()));
        let table = r#"{"features":{"multi_agent_v2":{"max_concurrent_threads_per_session":3}}}"#;
        assert_eq!(asked(table), Some(plain));
        // What the user has switched stays as it is.
        for on in [true, false] {
            let config = format!(r#"{{"features":{{"multi_agent_v2":{on}}}}}"#);
            let whole = format!("{{{}}}", asked(&config).unwrap());
            let v = json::parse(whole.as_bytes()).unwrap();
            let set = &v["features.multi_agent_v2"];
            assert_eq!((set["enabled"].yes(), set[WISH].text()), (on, HINT));
        }
        let own = r#"{"features":{"multi_agent_v2":{"subagent_developer_instructions":"mine"}}}"#;
        assert_eq!(asked(own), None);
        assert_eq!(field(&Value::Null), None, "nobody knows the settings");
    }

    #[test]
    fn only_a_codex_that_knows_the_wish_hears_it() {
        for new in [
            "huddlemux/0.179.0 (Mac OS 26.5.0; arm64)",
            "huddlemux/0.180.0-alpha.1 (Windows)",
            "huddlemux/1.0.0",
        ] {
            assert!(takes(version(new)), "{new}");
        }
        for old in ["", "huddlemux", "huddlemux/0.178.9 (x)", "huddlemux/neu"] {
            assert!(!takes(version(old)), "{old}");
        }
    }

    #[test]
    fn the_first_words_are_the_task_only_with_the_mark() {
        assert_eq!(task("Task: Dosyayı oku.\n"), Some(("Dosyayı oku.", "")));
        assert_eq!(task("**Task:** Lies es."), Some(("Lies es.", "")));
        assert_eq!(task("`Task:` Lies es."), Some(("Lies es.", "")));
        let both = Some(("Lies\nes.", "Drei Wörter.\n\nFertig."));
        assert_eq!(task("Task: Lies\nes.\n\nDrei Wörter.\n\nFertig."), both);
        assert_eq!(task("Task: Lies\r\nes.\r\n\r\nDrei.").unwrap().1, "Drei.");
        assert_eq!(task("Task:"), None);
        assert_eq!(task("Tasks: drei"), None);
        assert_eq!(task("Önce dosyaya bakıyorum. Task: x"), None);
    }
}
