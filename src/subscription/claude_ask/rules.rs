//! What Claude Code may do without asking until its process ends, and the same
//! in words. A rule here is only ever one of the session: with any other place
//! the CLI would write it into the user's settings.
use super::{browser, plain};
use crate::json::{Value, quote};

pub(super) struct Offer {
    pub text: String,
    pub updates: String,
    /// It sets the mode "acceptEdits".
    pub edits: bool,
}
/// More than this would no longer be read by anybody.
const PARTS: usize = 8;
const TEXT: usize = 2000;
/// What the mode "acceptEdits" covers.
const EDITS: &str = "proje klasöründeki dosya değişiklikleri ile mkdir, touch, mv, cp, rm, rmdir ve sed gibi dosya komutları";

/// The CLI proposes what fits the request. That is taken when all of it can be
/// put into words, else the rule is for the whole tool. For the browser that would be every
/// site, also those that only the page wants, so there it is not offered.
pub(super) fn offer(req: &Value<'_>) -> Option<Offer> {
    if req["suppress_always_allow_rule"].yes() || req["managed_rules_only"].yes() {
        return None;
    }
    proposed(req).or_else(|| {
        let tool = req["tool_name"].text();
        (!browser(tool)).then_some(())?;
        Some(Offer {
            text: sentence(&[scope(req, tool, &Value::Null)?]),
            updates: add(&[format!(r#"{{"toolName":{}}}"#, quote(tool))]),
            edits: false,
        })
    })
}
fn sentence(parts: &[String]) -> String {
    let list = match parts {
        [rest @ .., last] if !rest.is_empty() => format!("{} ve {last}", rest.join(", ")),
        _ => parts.concat(),
    };
    format!("Bu sohbet kapanana kadar {list} için izin istenmez.")
}
fn add(rules: &[String]) -> String {
    format!(
        r#"{{"type":"addRules","rules":[{}],"behavior":"allow","destination":"session"}}"#,
        rules.join(",")
    )
}
fn proposed(req: &Value<'_>) -> Option<Offer> {
    let (mut parts, mut folders, mut updates) = (vec![], vec![], vec![]);
    let mut edits = false;
    for update in req["permission_suggestions"].items() {
        updates.push(match update["type"].text() {
            "addRules" if update["behavior"].text() == "allow" => {
                let mut rules = vec![];
                for rule in update["rules"].items() {
                    let (tool, content) = (rule["toolName"].text(), &rule["ruleContent"]);
                    parts.push(scope(req, tool, content)?);
                    let content = match content {
                        Value::Null => String::new(),
                        content => format!(r#","ruleContent":{}"#, content.encode()),
                    };
                    rules.push(format!(r#"{{"toolName":{}{content}}}"#, quote(tool)))
                }
                add(&rules)
            }
            "setMode" if update["mode"].text() == "acceptEdits" => {
                edits = true;
                parts.push(EDITS.to_owned());
                r#"{"type":"setMode","mode":"acceptEdits","destination":"session"}"#.into()
            }
            "addDirectories" => {
                let list = update["directories"].items();
                for folder in list {
                    plain(folder.text()).then_some(())?;
                    folders.push(format!("“{}”", folder.text()))
                }
                let list = list.iter().map(Value::encode).collect::<Vec<_>>().join(",");
                format!(
                    r#"{{"type":"addDirectories","directories":[{list}],"destination":"session"}}"#
                )
            }
            _ => return None,
        })
    }
    let mut text = Vec::new();
    if !parts.is_empty() {
        text.push(sentence(&parts))
    }
    if !folders.is_empty() {
        let list = folders.join(", ");
        text.push(format!(
            "Bu sohbet kapanana kadar {list} proje klasörü gibi sayılır. Claude oradaki dosyaları sormadan okur ve proje klasöründe sormadan yapabildiğini orada da yapar."
        ))
    }
    let text = text.join(" ");
    let said = (1..=PARTS).contains(&(parts.len() + folders.len())) && text.len() <= TEXT;
    said.then(|| Offer {
        text,
        updates: updates.join(","),
        edits,
    })
}
/// What a rule covers. None when that cannot be said, or not on one line.
fn scope(req: &Value<'_>, tool: &str, content: &Value<'_>) -> Option<String> {
    plain(tool).then_some(())?;
    let shell = matches!(tool, "Bash" | "PowerShell");
    // Nothing but wildcards leaves nothing out.
    let all = |rule: &str| rule.contains('*') && rule.trim_matches([' ', ':', '*']).is_empty();
    let rule = match content {
        Value::Null if shell => return Some(format!("bütün {tool} komutları")),
        Value::Null if browser(tool) => {
            return Some(format!("“{tool}” aracının bütün sitelerdeki çağrıları"));
        }
        Value::Null => return Some(format!("“{tool}” aracının bütün çağrıları")),
        Value::String(rule) if shell && all(rule) => return scope(req, tool, &Value::Null),
        Value::String(rule) => rule.as_ref(),
        _ => return None,
    };
    let command = req["input"]["command"].text().trim();
    if shell && tool == req["tool_name"].text() && rule == command && !rule.contains('*') {
        return Some("aynı komut".into());
    }
    if !plain(rule) {
        return None;
    }
    let start = rule.strip_suffix(":*").filter(|s| !s.contains('*'));
    Some(match start {
        Some(start) if shell => format!("“{start}” ile başlayan komutlar"),
        _ if shell && rule.contains('*') => format!("“{rule}” kalıbına uyan komutlar"),
        _ if shell => format!("“{rule}” komutu"),
        _ => format!("“{tool}({rule})” kuralına uyan istekler"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn asked(tool: &str, command: &str, rest: &str) -> Option<Offer> {
        let command = quote(command);
        let request = format!(r#"{{"tool_name":"{tool}","input":{{"command":{command}}}{rest}}}"#);
        offer(&parse(request.as_bytes()).unwrap())
    }
    fn proposed(tool: &str, command: &str, list: &str) -> Offer {
        let list = format!(r#","permission_suggestions":{list}"#);
        asked(tool, command, &list).unwrap()
    }

    #[test]
    fn the_proposal_of_the_cli_is_kept_for_the_session_only() {
        // As recorded from the CLI, which would write the first two to the project.
        for (tool, command, list, text, updates) in [
            (
                "Bash",
                "git status",
                r#"[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"git status"}],"behavior":"allow","destination":"localSettings"}]"#,
                "Bu sohbet kapanana kadar aynı komut için izin istenmez.",
                r#"{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"git status"}],"behavior":"allow","destination":"session"}"#,
            ),
            (
                "Bash",
                "cd alt && npm run test",
                r#"[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"npm run test:*"},{"toolName":"Read","ruleContent":"//alt/**"}],"behavior":"allow","destination":"localSettings"}]"#,
                "Bu sohbet kapanana kadar “npm run test” ile başlayan komutlar ve “Read(//alt/**)” kuralına uyan istekler için izin istenmez.",
                r#"{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"npm run test:*"},{"toolName":"Read","ruleContent":"//alt/**"}],"behavior":"allow","destination":"session"}"#,
            ),
            (
                "Write",
                "",
                r#"[{"type":"setMode","mode":"acceptEdits","destination":"session"}]"#,
                "Bu sohbet kapanana kadar proje klasöründeki dosya değişiklikleri ile mkdir, touch, mv, cp, rm, rmdir ve sed gibi dosya komutları için izin istenmez.",
                r#"{"type":"setMode","mode":"acceptEdits","destination":"session"}"#,
            ),
            (
                "Bash",
                "ls > /başka/a",
                r#"[{"type":"addDirectories","directories":["/başka"],"destination":"session"}]"#,
                "Bu sohbet kapanana kadar “/başka” proje klasörü gibi sayılır. Claude oradaki dosyaları sormadan okur ve proje klasöründe sormadan yapabildiğini orada da yapar.",
                r#"{"type":"addDirectories","directories":["/başka"],"destination":"session"}"#,
            ),
        ] {
            let offer = proposed(tool, command, list);
            assert_eq!(offer.text, text);
            assert_eq!(offer.updates, updates);
            assert_eq!(offer.edits, list.contains("setMode"));
        }
    }

    #[test]
    fn a_rule_says_what_it_covers() {
        let text = |command: &str, rule: &str| {
            let list = format!(
                r#"[{{"type":"addRules","behavior":"allow","rules":[{{"toolName":"Bash","ruleContent":{}}}]}}]"#,
                quote(rule)
            );
            let text = proposed("Bash", command, &list).text;
            let part = text.strip_prefix("Bu sohbet kapanana kadar ").unwrap();
            part.strip_suffix(" için izin istenmez.")
                .unwrap()
                .to_owned()
        };
        assert_eq!(text("ls -la", "ls:*"), "“ls” ile başlayan komutlar");
        assert_eq!(text("ls -la", "ls *"), "“ls *” kalıbına uyan komutlar");
        assert_eq!(text("ls -la", "pwd"), "“pwd” komutu");
        assert_eq!(text("a\nb", "a\nb"), "aynı komut");
        // The star of a command matches anything once it is a rule.
        assert_eq!(
            text("rm *.log", "rm *.log"),
            "“rm *.log” kalıbına uyan komutlar"
        );
        assert_eq!(text("a", "a * b:*"), "“a * b:*” kalıbına uyan komutlar");
        // A rule that leaves nothing out says so.
        for all in ["*", ":*", " :*", "**"] {
            assert_eq!(text("ls -la", all), "bütün Bash komutları", "{all}");
        }
    }

    #[test]
    fn a_yes_for_the_browser_never_reaches_further_than_claude_code_proposed() {
        let tool = "mcp__claude-in-chrome__computer";
        let asked = |rule: &str| {
            let list = format!(r#","permission_suggestions":[{rule}]"#);
            asked(tool, "ls", &list)
        };
        // Nothing that can be said is no yes for all sites.
        assert!(asked("").is_none());
        assert!(asked(r#"{"type":"setMode","mode":"auto","destination":"session"}"#).is_none());
        let whole = format!(
            r#"{{"type":"addRules","behavior":"allow","rules":[{{"toolName":"{tool}"}}]}}"#
        );
        let text = asked(&whole).unwrap().text;
        assert!(text.contains("bütün sitelerdeki çağrıları"), "{text}");
        let site = whole.replace(r#"computer""#, r#"computer","ruleContent":"domain:a.dev""#);
        let text = asked(&site).unwrap().text;
        assert!(text.contains("computer(domain:a.dev)"), "{text}");
    }

    #[test]
    fn without_a_usable_proposal_the_rule_is_the_whole_tool() {
        let whole = |tool: &str, text: &str, rest: &str| {
            let offer = asked(tool, "ls", rest).unwrap();
            assert_eq!(
                offer.text,
                format!("Bu sohbet kapanana kadar {text} için izin istenmez."),
                "{rest}"
            );
            assert_eq!(
                offer.updates,
                format!(
                    r#"{{"type":"addRules","rules":[{{"toolName":"{tool}"}}],"behavior":"allow","destination":"session"}}"#
                )
            );
        };
        whole("Bash", "bütün Bash komutları", "");
        whole(
            "mcp__depo__sil",
            "“mcp__depo__sil” aracının bütün çağrıları",
            "",
        );
        let long = quote(&"x".repeat(TEXT));
        for list in [
            "[]",
            "null",
            r#"[{"type":"setMode","mode":"bypassPermissions","destination":"session"}]"#,
            r#"[{"type":"addRules","behavior":"deny","rules":[{"toolName":"Read"}]}]"#,
            r#"[{"type":"removeRules","behavior":"allow","rules":[{"toolName":"Read"}]}]"#,
            r#"[{"type":"addRules","behavior":"allow","rules":[]}]"#,
            r#"[{"type":"addRules","behavior":"allow","rules":[{"ruleContent":"ls"}]}]"#,
            r#"[{"type":"addRules","behavior":"allow","rules":[{"toolName":"Bash","ruleContent":5}]}]"#,
            r#"[{"type":"addRules","behavior":"allow","rules":[{"toolName":"Bash","ruleContent":"a\nb"}]}]"#,
            r#"[{"type":"addRules","behavior":"allow","rules":[{"toolName":"Bash","ruleContent":"a\u202eb"}]}]"#,
            r#"[{"type":"addDirectories","directories":[""]}]"#,
            &format!(r#"[{{"type":"addDirectories","directories":[{long}]}}]"#),
        ] {
            let rest = format!(r#","permission_suggestions":{list}"#);
            whole("Bash", "bütün Bash komutları", &rest);
        }
        assert!(asked("Bash", "ls", r#","suppress_always_allow_rule":true"#).is_none());
        // The CLI would take the rule and still ask every time.
        assert!(asked("Bash", "ls", r#","managed_rules_only":true"#).is_none());
        assert!(asked("Bash", "ls", r#","suppress_always_allow_rule":false"#).is_some());
    }
}
