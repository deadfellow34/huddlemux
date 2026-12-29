//! The few words that say which file, command or search a step was about. They stand only
//! in this window, so they are what was asked, and nothing is held back. Whatever leaves it,
//! for a phone, a note or a shared page, goes through `public` in the core.
use super::{
    deed::Deed,
    home::{does, entered, shorten},
};
use crate::turn::Step;
use huddlemux_core::model::clean;

/// No row is so wide.
const MOST: usize = 300;

/// What a row says about its step in a project that is in `dir`. Empty when nothing is known.
pub fn about(step: &Step, dir: &str) -> String {
    let deed = Deed::of(&step.name);
    if let [first, rest @ ..] = step.files.as_slice() {
        let name = line(&inside(&first.path, dir));
        return match rest.len() {
            0 => name,
            n => format!("{name} ve {n} dosya daha"),
        };
    }
    let input = match deed {
        Deed::Run => entered(&step.input, dir),
        _ => &step.input,
    };
    let mut lines = input.lines().filter(|l| !l.trim().is_empty());
    let asked = lines.next();
    // The core names a command only in part.
    if deed != Deed::Run && !step.detail.is_empty() {
        return step.detail.clone();
    }
    let Some(asked) = asked else {
        return step.detail.clone();
    };
    match deed {
        Deed::Fetch => line(host(asked)),
        Deed::Read | Deed::Change | Deed::Look => line(&inside(asked, dir)),
        Deed::Run => {
            let does = does(input, dir);
            let more = if lines.next().is_some() { " …" } else { "" };
            line(&inside(does.lines().next().unwrap_or(asked), "")) + more
        }
        _ => line(asked),
    }
}
fn line(text: &str) -> String {
    let mut chars = text.chars();
    let mut line = clean(&chars.by_ref().take(MOST).collect::<String>());
    if chars.next().is_some() {
        line.push('…')
    }
    line
}
/// What the list of background work says of a command, or of what the assistant called it.
pub fn named(title: &str, dir: &str) -> String {
    line(&does(title, dir))
}
/// Without the way to the project. A file elsewhere shows only its name.
fn inside(text: &str, dir: &str) -> String {
    let text = shorten(text.trim(), dir);
    let absolute = text.starts_with('/') || text.get(1..3) == Some(":\\");
    if absolute && !text.contains(char::is_whitespace) {
        let name = text.rsplit(['/', '\\']).next();
        return name.unwrap_or_default().to_owned();
    }
    text
}
fn host(url: &str) -> &str {
    let rest = url.trim().split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // Whatever stands before "@" is a name and a password.
    host.rsplit('@').next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turn::Attempt;
    use huddlemux_core::{connection::Connection, stream::Tool};

    fn row(kind: &str, detail: &str, input: &str, patch: &str) -> String {
        let mut a = Attempt::queued(1, 1, Connection::Codex, String::new(), None, None);
        a.step(&Tool {
            id: "1".into(),
            kind: kind.into(),
            detail: detail.into(),
            input: input.into(),
            patch: patch.into(),
            ..Default::default()
        });
        about(&a.steps[0], "/Users/deniz/kargo")
    }

    #[test]
    fn a_row_names_what_its_step_was_about() {
        for (kind, detail, input, shown) in [
            (
                "Read",
                "src/a.rs",
                "/Users/deniz/kargo/src/a.rs",
                "src/a.rs",
            ),
            // The core names only files with a well-known ending.
            ("Read", "", "/Users/deniz/kargo/Dockerfile", "Dockerfile"),
            ("Read", "", "/Users/deniz/notlar/ozel.txt", "ozel.txt"),
            ("Read", "", r"C:\Users\deniz\notlar\ozel.txt", "ozel.txt"),
            ("Bash", "", "pytest -q tests/a.py", "pytest -q tests/a.py"),
            ("Bash", "cargo test", "cargo test -p a", "cargo test -p a"),
            ("Bash", "", "cd /Users/deniz/kargo && make", "make"),
            ("Bash", "", "cd /Users/deniz/kargo\nmake", "make"),
            ("Bash", "", "cd /Users/deniz/kargo\nmake\nls", "make …"),
            ("Bash", "", "cat /Users/deniz/kargo/a.rs", "cat a.rs"),
            ("Bash", "", "\nls src\nls tests\n", "ls src …"),
            ("execute", "", "export A=1\nset -e\nmake", "make …"),
            ("execute", "", "export A=1", "export A=1"),
            ("execute", "", "d=\"/var/T/x.2Eu\"; npm test", "npm test"),
            (
                "execute",
                "",
                "d=\"/var/T/x.2Eu\"\nnpm test\nls",
                "npm test …",
            ),
            ("Grep", "", "depo.baglan\nsrc", "depo.baglan"),
            ("fetch", "", "https://a:b@ornek.dev/x?y=1", "ornek.dev"),
            (
                "MCP",
                "",
                "github · get_issue\n{\"id\":4}",
                "github · get_issue",
            ),
        ] {
            assert_eq!(row(kind, detail, input, ""), shown, "{input:?}");
        }
        assert_eq!(row("Bash", "", "", ""), "");
        // Another computer may tell no more than this.
        assert_eq!(row("Bash", "cargo test", "", ""), "cargo test");
        let two = "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-a\n+b\n--- a/src/b.rs\n+++ b/src/b.rs\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(row("Edit", "", "", two), "src/a.rs ve 1 dosya daha");
    }
    #[test]
    fn a_command_is_named_as_it_is_and_never_fills_the_window() {
        for command in ["TOKEN=abc make", "echo $HOME", "curl https://ornek.dev"] {
            assert_eq!(row("Bash", "", command, ""), command)
        }
        let long = row("Bash", "", &format!("echo {}", "ş".repeat(9000)), "");
        assert!(long.chars().count() == MOST + 1 && long.ends_with('…'));
    }
}
