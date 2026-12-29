//! Reads the plain values of a TOML file. Only what a list of names needs: an array is
//! passed over, and a file that is not TOML gives nothing at all.

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Plain {
    Text(String),
    Flag(bool),
    /// A number, a date or an array.
    Other,
}
/// Deeper tables than this are no settings.
const DEEP: usize = 16;

struct Reader<'a> {
    rest: &'a str,
    found: Vec<(Vec<String>, Plain)>,
}
/// The beginning of a table or one of its lines, which can have several values.
pub(crate) struct Part {
    pub at: std::ops::Range<usize>,
    pub path: Vec<String>,
    pub found: Vec<(Vec<String>, Plain)>,
}
/// Every value with the names that lead to it. None when the file is not TOML.
pub(super) fn read(text: &str) -> Option<Vec<(Vec<String>, Plain)>> {
    let parts = parts(text)?.into_iter();
    Some(parts.flat_map(|part| part.found).collect())
}
/// The same with the place of each in the text. Comments are of none.
pub(crate) fn parts(text: &str) -> Option<Vec<Part>> {
    let mut r = Reader {
        rest: text.strip_prefix('\u{feff}').unwrap_or(text),
        found: Vec::new(),
    };
    let mut table = Vec::new();
    let mut parts = Vec::new();
    loop {
        r.skip(true);
        if r.rest.is_empty() {
            return Some(parts);
        }
        let from = text.len() - r.rest.len();
        if r.takes('[') {
            let many = r.takes('[');
            table = r.path()?;
            if !r.takes(']') || many && !r.takes(']') {
                return None;
            }
        } else {
            r.pair(&table, 0)?
        }
        let found = std::mem::take(&mut r.found);
        let path = found.first().map_or(&table, |(path, _)| path).clone();
        let at = from..text.len() - r.rest.len();
        parts.push(Part { at, path, found });
        r.skip(false);
        if !r.rest.is_empty() && !r.rest.starts_with('\n') {
            return None;
        }
    }
}
impl Reader<'_> {
    /// Passes over space and comments, and over the ends of lines too.
    fn skip(&mut self, lines: bool) {
        loop {
            let space = |c: char| c == ' ' || c == '\t' || c == '\r' || lines && c == '\n';
            self.rest = self.rest.trim_start_matches(space);
            if !self.rest.starts_with('#') {
                return;
            }
            self.rest = &self.rest[self.rest.find('\n').unwrap_or(self.rest.len())..]
        }
    }
    fn takes(&mut self, sign: char) -> bool {
        self.skip(false);
        let rest = self.rest.strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }
    fn path(&mut self) -> Option<Vec<String>> {
        let mut path = Vec::new();
        loop {
            self.skip(false);
            path.push(if self.rest.starts_with(['"', '\'']) {
                self.text()?
            } else {
                let bare = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
                let end = self.rest.find(|c| !bare(c)).unwrap_or(self.rest.len());
                let (name, rest) = self.rest.split_at(end);
                self.rest = rest;
                (!name.is_empty()).then(|| name.to_owned())?
            });
            if !self.takes('.') {
                return Some(path);
            }
        }
    }
    fn pair(&mut self, table: &[String], deep: usize) -> Option<()> {
        let path = [table.to_vec(), self.path()?].concat();
        if !self.takes('=') {
            return None;
        }
        self.value(path, deep)
    }
    fn value(&mut self, path: Vec<String>, deep: usize) -> Option<()> {
        self.skip(false);
        if deep > DEEP {
            return None;
        }
        let plain = match self.rest.chars().next()? {
            '"' | '\'' => Plain::Text(self.text()?),
            '{' => {
                self.takes('{');
                return self.table(&path, deep);
            }
            '[' => {
                self.takes('[');
                self.array(deep)?;
                Plain::Other
            }
            _ => {
                let end = self.rest.find([',', ']', '}', '\n', '#']);
                let (word, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
                self.rest = rest;
                match word.trim() {
                    "" => return None,
                    "true" => Plain::Flag(true),
                    "false" => Plain::Flag(false),
                    _ => Plain::Other,
                }
            }
        };
        self.found.push((path, plain));
        Some(())
    }
    fn table(&mut self, path: &[String], deep: usize) -> Option<()> {
        loop {
            self.skip(true);
            if self.takes('}') {
                return Some(());
            }
            self.pair(path, deep + 1)?;
            self.skip(true);
            if !self.takes(',') && !self.rest.starts_with('}') {
                return None;
            }
        }
    }
    /// What is in an array has no name, so it is read and forgotten.
    fn array(&mut self, deep: usize) -> Option<()> {
        let before = self.found.len();
        loop {
            self.skip(true);
            if self.takes(']') {
                self.found.truncate(before);
                return Some(());
            }
            self.value(Vec::new(), deep + 1)?;
            self.skip(true);
            if !self.takes(',') && !self.rest.starts_with(']') {
                return None;
            }
        }
    }
    fn text(&mut self) -> Option<String> {
        let quote = if self.rest.starts_with('"') {
            "\""
        } else {
            "'"
        };
        let long = quote.repeat(3);
        let end = if self.rest.starts_with(&long) {
            &long
        } else {
            quote
        };
        let body = &self.rest[end.len()..];
        let (mut out, mut at) = (String::new(), 0);
        while !body[at..].starts_with(end) {
            let c = body[at..].chars().next()?;
            at += c.len_utf8();
            if c == '\n' && end.len() == 1 {
                return None;
            }
            if c == '\\' && quote == "\"" {
                let next = body[at..].chars().next()?;
                at += next.len_utf8();
                // The other signs are of no use in a name.
                out.push(if matches!(next, '"' | '\\') {
                    next
                } else {
                    ' '
                })
            } else {
                out.push(c)
            }
        }
        // Up to two quotes can stand right before the three that end it.
        while end.len() == 3 && body[at + 1..].starts_with(end) {
            out.push_str(quote);
            at += 1
        }
        self.rest = &body[at + end.len()..];
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, path: &str) -> Option<Plain> {
        let all = read(text)?;
        let found = all.into_iter().find(|(p, _)| p.join("/") == path);
        found.map(|(_, value)| value)
    }

    #[test]
    fn values_are_found_by_the_names_that_lead_to_them() {
        let text = "\u{feff}model = \"gpt\" # not\r\n\n[mcp_servers.\"iki söz\"]\ncommand = 'C:\\npx.cmd'\n\
            args = [\n  \"-y\", # bir\n  [\"]\"],\n]\nenabled = false\nenv = { A = \"x\", b.c = 1 }\n\
            [[many]]\nlong = \"\"\"a\n[no]\nb = 1\"\"\"\n[z]\nday = 2026-01-01\n";
        let text_of = |s: &str| Some(Plain::Text(s.into()));
        assert_eq!(at(text, "model"), text_of("gpt"));
        assert_eq!(
            at(text, "mcp_servers/iki söz/command"),
            text_of("C:\\npx.cmd")
        );
        assert_eq!(at(text, "mcp_servers/iki söz/args"), Some(Plain::Other));
        assert_eq!(
            at(text, "mcp_servers/iki söz/enabled"),
            Some(Plain::Flag(false))
        );
        assert_eq!(at(text, "mcp_servers/iki söz/env/A"), text_of("x"));
        assert_eq!(at(text, "mcp_servers/iki söz/env/b/c"), Some(Plain::Other));
        assert_eq!(at(text, "many/long"), text_of("a\n[no]\nb = 1"));
        assert_eq!(at(text, "z/day"), Some(Plain::Other));
        let ends = "a = \"\"\"x \"y\"\"\"\"\nb = \'\'\'\'\'\'\nc = 1";
        assert_eq!(at(ends, "a"), text_of("x \"y\""));
        assert_eq!(at(ends, "b"), text_of(""));
        assert_eq!(read(text).unwrap().len(), 8);
    }

    #[test]
    fn what_is_no_toml_gives_nothing() {
        let deep = format!("a = {}", "[".repeat(100_000));
        for text in [
            "a",
            "a =",
            "[a",
            "a = \"b",
            "a = 1 2 = 3\n]",
            "{}",
            "a = {b",
            &deep,
        ] {
            assert_eq!(read(text), None, "{}", &text[..text.len().min(20)]);
        }
        assert_eq!(read(""), Some(vec![]));
    }
}
