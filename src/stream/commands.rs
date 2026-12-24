//! Slash commands a provider offers. Names and descriptions are untrusted text.
use crate::{json::Value, model::clean};
use std::collections::HashSet;

const COUNT: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandInfo {
    pub name: String,
    pub description: String,
    pub hint: String,
}
impl CommandInfo {
    /// What a provider says about one command, in bounds.
    pub(crate) fn told(name: &str, description: &str, hint: &str) -> Self {
        Self {
            name: short(name, 80),
            description: short(description, 240),
            hint: short(hint, 120),
        }
    }
    /// Reads the list of ACP (`input.hint`) and of Claude Code (`argumentHint`).
    pub(crate) fn list(rows: &Value<'_>) -> Vec<Self> {
        let mut seen = HashSet::new();
        rows.items()
            .iter()
            .filter_map(|row| {
                let name = short(row["name"].text().trim_start_matches('/'), 80);
                (!name.is_empty() && seen.insert(name.clone())).then(|| Self {
                    name,
                    description: short(row["description"].text(), 240),
                    hint: hint(row),
                })
            })
            .take(COUNT)
            .collect()
    }
}
fn hint(row: &Value<'_>) -> String {
    let own = &row["argumentHint"];
    if let [first, rest @ ..] = own.items() {
        // An unquoted `[a|b]` in a command file reaches us as a list.
        let words = rest
            .iter()
            .take(7)
            .fold(first.text().to_owned(), |s, w| s + ", " + w.text());
        return short(&format!("[{words}]"), 120);
    }
    let text = own.text();
    short(
        if text.is_empty() {
            row["input"]["hint"].text()
        } else {
            text
        },
        120,
    )
}
fn short(text: &str, max: usize) -> String {
    // Cleaning only shortens, so a little more than the limit is enough to read.
    let text = clean(&text.chars().take(max * 4).collect::<String>());
    if text.chars().count() <= max {
        return text;
    }
    text.chars().take(max - 1).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn info(name: &str, description: &str, hint: &str) -> CommandInfo {
        CommandInfo {
            name: name.into(),
            description: description.into(),
            hint: hint.into(),
        }
    }

    #[test]
    fn both_providers_give_the_same_fields() {
        let acp = parse(
            r#"[{"name":"plan","description":"Planı\n göster","input":{"hint":"konu"}},
            {"name":"özet","description":null,"input":null},{"description":"adsız"},{"name":"plan"}]"#
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(
            CommandInfo::list(&acp),
            [info("plan", "Planı göster", "konu"), info("özet", "", "")]
        );
        let claude = parse(
            br#"[{"name":"/review","description":"Review\u202e a PR","argumentHint":"[pr]"},
            {"name":"mem","argumentHint":["set|get","all"]},{"name":"x","argumentHint":[]}]"#,
        )
        .unwrap();
        assert_eq!(
            CommandInfo::list(&claude),
            [
                info("review", "Review a PR", "[pr]"),
                info("mem", "", "[set|get, all]"),
                info("x", "", "")
            ]
        );
    }

    #[test]
    fn the_list_is_bounded_in_count_and_length() {
        let long = "ş".repeat(5000);
        let rows = (0..1000)
            .map(|n| {
                format!(r#"{{"name":"k{n}{long}","description":"{long}","argumentHint":"{long}"}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        let list = CommandInfo::list(&parse(format!("[{rows}]").as_bytes()).unwrap());
        assert_eq!(list.len(), COUNT);
        assert!(list.iter().all(|c| {
            c.name.chars().count() == 80
                && c.description.chars().count() == 240
                && c.hint.chars().count() == 120
                && c.description.ends_with('…')
        }));
        assert!(CommandInfo::list(&parse(b"{}").unwrap()).is_empty());
    }
}
