//! Claude Code launch arguments that follow the picked effort.
use crate::{catalog::parts, chat::Chat, hands, json::quote};

/// Process-local `--settings` for a Claude Code turn: the display preference,
/// plus ultracode when it was picked, and whether it may use its own memory if the user
/// has decided that. Never enables extended thinking.
pub(super) fn settings(
    chat: &Chat,
    memory: Option<bool>,
    deny: &[String],
    check: bool,
) -> Option<String> {
    if check || chat.background {
        return None;
    }
    let mut all = String::from(r#"{"showThinkingSummaries":true"#);
    if chat.effort.as_deref().is_some_and(|e| parts(e).1) {
        all.push_str(r#","ultracode":true"#)
    }
    if let Some(on) = memory {
        all.push_str(&format!(r#","autoMemoryEnabled":{on}"#))
    }
    // A sub-agent asks by itself about what it does, so starting one needs no question.
    let allow = hands::wanted(chat).then(hands::tool_names);
    let rules = [
        ("allow", allow.unwrap_or_default()),
        ("deny", deny.to_vec()),
    ];
    let rules = rules.iter().filter(|(_, rules)| !rules.is_empty());
    let rules = rules.map(|(kind, rules)| {
        let rules: Vec<_> = rules.iter().map(|rule| quote(rule)).collect();
        format!(r#""{kind}":[{}]"#, rules.join(","))
    });
    let rules: Vec<_> = rules.collect();
    if !rules.is_empty() {
        all.push_str(&format!(r#","permissions":{{{}}}"#, rules.join(",")))
    }
    Some(all + "}")
}

/// The `--effort` level for Claude Code. Ultracode is a setting beside it: without
/// a level, Claude Code keeps its own default.
pub(super) fn effort(chat: &Chat) -> Option<&str> {
    parts(chat.effort.as_deref()?).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::ULTRACODE, connection::Connection, json};

    fn chat(effort: Option<&str>) -> Chat {
        let mut chat = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        chat.effort = effort.map(String::from);
        chat
    }

    #[test]
    fn ultracode_goes_into_settings_and_the_level_beside_it() {
        for (pick, level) in [(ULTRACODE, None), ("high+ultracode", Some("high"))] {
            let on = chat(Some(pick));
            let text = settings(&on, None, &[], false).unwrap();
            let v = json::parse(text.as_bytes()).unwrap();
            assert!(v["ultracode"].yes());
            assert!(v["showThinkingSummaries"].yes());
            assert_eq!(effort(&on), level);
        }
    }

    #[test]
    fn effort_levels_pass_through_unchanged() {
        let high = chat(Some("max"));
        assert_eq!(effort(&high), Some("max"));
        let text = settings(&high, None, &[], false).unwrap();
        let v = json::parse(text.as_bytes()).unwrap();
        assert!(!v["ultracode"].exists() && !v["autoMemoryEnabled"].exists());
        for on in [true, false] {
            let text = settings(&high, Some(on), &[], false).unwrap();
            let v = json::parse(text.as_bytes()).unwrap();
            assert_eq!(v["autoMemoryEnabled"].yes(), on);
            assert!(v["autoMemoryEnabled"].exists());
        }
        assert_eq!(effort(&chat(None)), None);
    }

    #[test]
    fn checks_and_background_turns_send_no_settings() {
        let on = chat(Some("low+ultracode"));
        assert_eq!(settings(&on, Some(true), &[], true), None);
        let mut background = on.clone();
        background.background = true;
        assert_eq!(
            settings(&background, Some(true), &["Bash(*x*)".into()], false),
            None
        );
        assert_eq!(effort(&background), Some("low"));
    }
    #[test]
    fn the_tools_for_other_sub_agents_need_no_permission() {
        let mut chat = chat(None);
        chat.hands.by = hands::By::Codex;
        let text = settings(&chat, None, &["Agent".into()], false).unwrap();
        let v = json::parse(text.as_bytes()).unwrap();
        let rules = &v["permissions"];
        assert_eq!(rules["allow"].items().len(), 4);
        assert_eq!(
            rules["allow"].items()[0].text(),
            "mcp__huddlemux__start_agent"
        );
        assert_eq!(rules["deny"].items()[0].text(), "Agent");
    }
    #[test]
    fn blocked_commands_go_along_as_rules_of_claude_code() {
        let rules = crate::rules::Rules {
            deny: vec!["git push --force".into(), "say \"x\"".into(), "Sudo".into()],
            ..Default::default()
        };
        let text = settings(&chat(None), None, &rules.for_claude(), false).unwrap();
        let v = json::parse(text.as_bytes()).unwrap();
        let deny: Vec<_> = v["permissions"]["deny"]
            .items()
            .iter()
            .map(|r| r.text())
            .collect();
        let wanted = [
            "Bash(*git push --force*)",
            "PowerShell(*git push --force*)",
            "Bash(*say \"x\"*)",
            "PowerShell(*say \"x\"*)",
            "Bash(Sudo *)",
            "PowerShell(Sudo *)",
            "Bash(sudo *)",
            "PowerShell(sudo *)",
            "Bash(git push* --force*)",
            "PowerShell(git push* --force*)",
        ];
        assert_eq!(deny[..wanted.len()], wanted);
        assert!(deny.contains(&"Bash(* git -* push* -f*)"), "{deny:?}");
    }
}
