//! A piece of a file can begin in the middle of a comment, or of a text over
//! several lines. The scanner would take the end of it for a beginning and
//! give the wrong colour to everything after it.
use super::{Role, grammar, long};

/// How much of a piece belongs to something that began above it.
pub fn begun(source: &str, language: Option<&str>) -> Option<(usize, Role)> {
    let grammar = grammar(language)?;
    let found = grammar.block.iter().find_map(|&(open, close)| {
        if open == close {
            return closing(source, open).map(|end| (end, Role::Text));
        }
        // Two brackets that close stand in code as well.
        let end = (close != "]]").then(|| closed(source, open, close))?;
        Some((end?, Role::Comment))
    });
    let found = found.or_else(|| {
        let end = if grammar.quotes.contains('`') {
            quoted(source, '`')
        } else {
            let quoted = || raw(source).or_else(|| quoted(source, '"'));
            long::allowed(grammar).then(quoted)?
        };
        Some((end?, Role::Text))
    });
    let starred =
        || (grammar.block.iter().any(|(open, _)| *open == "/*")).then(|| stars(source))?;
    found.or_else(|| Some((starred()?, Role::Comment)))
}
/// The line around a place, up to it and from it on.
fn around(source: &str, at: usize) -> (&str, &str) {
    let from = source[..at].rfind('\n').map_or(0, |i| i + 1);
    let to = source[at..].find('\n').map_or(source.len(), |i| at + i);
    (&source[from..at], &source[at..to])
}
/// Behind a "*/" without a beginning. One in a path like "src/*/x" or in a
/// text closes nothing.
fn closed(source: &str, open: &str, close: &str) -> Option<usize> {
    let at = source.find(close)?;
    let end = at + close.len();
    let (before, _) = around(source, at);
    let (_, after) = around(source, end);
    let alone = before.trim().is_empty() || after.trim().is_empty();
    let quoted = before.contains(['"', '\'', '`']);
    (alone && !quoted && !source[..at].contains(open)).then_some(end)
}
/// Behind the end of a text like r#"..."# without its beginning.
fn raw(source: &str) -> Option<usize> {
    let ends = |&(at, _): &(usize, &str)| {
        let code = source[at + 1..].trim_start_matches('#');
        code.starts_with('\n') || long::follows(code)
    };
    let (at, _) = source.match_indices("\"#").find(ends)?;
    let code = source[at + 1..].trim_start_matches('#');
    (!source[..at].contains("r#")).then_some(source.len() - code.len())
}
/// Behind the first quote, when it stands alone at the start of its line and
/// more code follows than a text would begin with.
fn quoted(source: &str, quote: char) -> Option<usize> {
    let at = source.find(quote)?;
    let (before, _) = around(source, at);
    let (_, after) = around(source, at + 1);
    let code = after.trim_start_matches('#');
    let closes = before.trim().is_empty() && !after.contains(quote) && long::follows(code);
    closes.then_some(at + 1 + after.len() - code.len())
}
/// The end of lines that go on with a star, as in the notes above a function.
/// A single one can be a product, or the rule for everything in a style sheet.
fn stars(source: &str) -> Option<usize> {
    let starred = |line: &&str| {
        let line = line.trim();
        line == "*" || line.starts_with("* ")
    };
    let lines = source.split_inclusive('\n').take_while(starred);
    let lines: Vec<_> = lines.collect();
    let code = |line: &str| line.trim_end().ends_with(['{', '}', ';', ',', ')']);
    let end = lines.iter().map(|line| line.len()).sum();
    (!lines.is_empty() && !(lines.len() == 1 && code(lines[0]))).then_some(end)
}
/// Behind the first mark of a kind that opens and closes alike, when it can
/// only close: nothing in front of it opens a text, and either one mark is
/// left over or the next one opens a text for sure.
fn closing(source: &str, mark: &str) -> Option<usize> {
    let mut marks = source.match_indices(mark).map(|(at, _)| at);
    let at = marks.next()?;
    let paired = marks.clone().count() % 2 == 1;
    if paired && !marks.next().is_some_and(|next| opening(source, next)) {
        return None;
    }
    let end = at + mark.len();
    let (before, _) = around(source, at);
    let (_, after) = around(source, end);
    let alone = before.trim().is_empty();
    // Letters directly behind a mark stand in the text that it opens.
    let inside = after.starts_with(|c: char| c.is_alphanumeric());
    let closes = !inside && (!alone || after.trim().is_empty()) && !opening(source, at);
    closes.then_some(end)
}
/// Whether the code before a mark waits for a text.
fn opening(source: &str, at: usize) -> bool {
    let waits = |line: &str| {
        let line = line.trim_end();
        line.ends_with(['=', '(', '[', '{', ',', ':']) || line.ends_with("return")
    };
    let (before, _) = around(source, at);
    if before.trim().is_empty() {
        let above = source[..at - before.len()].lines();
        let above = above.rev().find(|line| !line.trim().is_empty());
        return above.is_some_and(waits);
    }
    // Letters directly before it only say what kind of text begins.
    waits(before.trim_end_matches(|c: char| c.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(source: &str, language: &str) -> Option<String> {
        begun(source, Some(language)).map(|(end, _)| source[..end].to_owned())
    }

    #[test]
    fn a_comment_that_began_above_ends_where_it_closes() {
        let source = " * Dosyayı okur.\n * @param yol\n */\nfunction oku(yol) {}\n";
        assert_eq!(
            cut(source, "js").as_deref(),
            Some(" * Dosyayı okur.\n * @param yol\n */")
        );
        let loose = "eski not */\nint a;";
        assert_eq!(cut(loose, "c").as_deref(), Some("eski not */"));
        assert_eq!(
            cut("  bir not\n-->\n<p>", "html").as_deref(),
            Some("  bir not\n-->")
        );
        // The end of the comment is not in the piece.
        assert_eq!(
            cut(" * bir\n *\n * iki\n", "java").as_deref(),
            Some(" * bir\n *\n * iki\n")
        );
    }

    #[test]
    fn a_quote_alone_at_the_start_of_its_line_closes_a_text() {
        let source = "    where silindi = 0\n\";\nlet a = \"b\";";
        assert_eq!(
            cut(source, "rust").as_deref(),
            Some("    where silindi = 0\n\"")
        );
        // The end of a raw text is known from its sign, also behind quotes.
        assert_eq!(
            cut("  {\"b\": \"#\"}\n\"#)?;\nson()", "rs").as_deref(),
            Some("  {\"b\": \"#\"}\n\"#")
        );
        assert_eq!(cut("a(r#\"b\"#);", "rs"), None);
        for source in [
            "f(\n    \", \",\n)",
            "\")\".into()",
            "\"\nselect\n\";",
            "a(b);\nlet c = \"\n\";",
        ] {
            assert_eq!(cut(source, "rust"), None, "{source}");
        }
        // Here no text goes over a line.
        assert_eq!(cut("bir\n\";", "js"), None);
    }

    #[test]
    fn a_text_between_two_backticks_ends_like_that_as_well() {
        let source = "  <p>${ad}</p>\n`;\nconst a = `b`;";
        assert_eq!(cut(source, "ts").as_deref(), Some("  <p>${ad}</p>\n`"));
        let source = "ad: ortak\n\t`,\n}, {\n\tin: `\nbir\n`,";
        assert_eq!(cut(source, "go").as_deref(), Some("ad: ortak\n\t`"));
        for source in [
            "f(\n  `, `,\n)",
            "a = [\n  `\n  bir\n  `,\n]",
            "a = `\nbir\n`;",
            "`${a}`.trim()",
        ] {
            assert_eq!(cut(source, "js"), None, "{source}");
        }
        // They run something here.
        assert_eq!(cut("bir\n`;", "sh"), None);
    }

    #[test]
    fn the_end_of_one_text_and_the_beginning_of_the_next_are_told_apart() {
        for source in [
            "    Bir.\n    \"\"\"\n    return a\n\ndef b():\n    \"\"\"İki\n",
            "    Bir.\n    \"\"\"\n    return a\n\ndef b():\n    \"\"\"\n    İki\n",
            "    Bir.\"\"\"\n    return a\n\nsorgu = \"\"\"\nselect\n",
        ] {
            let head = &source[..source.find("\"\"\"").unwrap() + 3];
            assert_eq!(cut(source, "py").as_deref(), Some(head), "{source}");
        }
        for source in [
            // A text that nobody uses, as a remark.
            "a = 1\n\"\"\"\nBir.\n\"\"\"\nb = 2\n",
            "a = 1\n\"\"\"Bir.\n\"\"\"\nb = 2\n",
            "def a():\n    \"\"\"Bir.\"\"\"\n    return 1\n",
            "def a():\n    \"\"\"\n    Bir.\n    \"\"\"\n    return 1\n",
        ] {
            assert_eq!(cut(source, "py"), None, "{source}");
        }
    }

    #[test]
    fn what_begins_in_the_piece_is_left_to_the_scanner() {
        for (source, language) in [
            ("/* bir */\nint a;", "c"),
            ("int a; /* bir\n * iki */", "c"),
            ("let yol = \"src/*/x\";", "rs"),
            ("// src/*/mod.rs içindekiler", "rs"),
            ("*sayi = 5;\n*diger = 6;", "c"),
            ("a = t[t[1]]", "lua"),
            ("x = 1", "py"),
            ("* { margin: 0 }\np {}", "css"),
            ("    * oran;\nson()", "rs"),
            ("* bir\n* iki", "sh"),
            ("*/ yok", "md"),
        ] {
            assert_eq!(cut(source, language), None, "{source}");
        }
    }

    #[test]
    fn a_text_in_triple_quotes_can_only_close_when_nothing_opens_it() {
        let closes = [
            (
                "    Kayıt.\n    \"\"\"\n    return a\n",
                "    Kayıt.\n    \"\"\"",
            ),
            ("bitti.\"\"\"\nreturn a", "bitti.\"\"\""),
            ("\"\"\"\nreturn a", "\"\"\""),
        ];
        for (source, head) in closes {
            assert_eq!(cut(source, "py").as_deref(), Some(head), "{source}");
        }
        for source in [
            "def f():\n    \"\"\"\n    Kayıt.\n",
            "def f():\n    \"\"\"Kayıt.\n",
            "not = \"\"\"\nbir\n",
            "sor(f\"\"\"\nbir\n",
            "return \"\"\"\nbir\n",
            "\"\"\"bir\"\"\"\nreturn a",
        ] {
            assert_eq!(cut(source, "py"), None, "{source}");
        }
        assert_eq!(
            begun("\"\"\"\na", Some("py")).map(|(_, role)| role),
            Some(Role::Text)
        );
    }
}
