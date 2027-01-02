//! A bounded JSON reader for individual JSONL records. Unescaped text borrows the line.
use std::borrow::Cow;
use std::ops::Index;

#[derive(Debug)]
pub enum Value<'a> {
    Null,
    Bool(bool),
    Number(&'a str),
    String(Cow<'a, str>),
    Array(Vec<Value<'a>>),
    Object(Vec<(Cow<'a, str>, Value<'a>)>),
}

impl<'a> Index<&str> for Value<'a> {
    type Output = Self;
    fn index(&self, key: &str) -> &Self {
        match self {
            Self::Object(obj) => obj
                .iter()
                .rev()
                .find(|(k, _)| k == key)
                .map_or(&Value::Null, |(_, v)| v),
            _ => &Value::Null,
        }
    }
}

impl Value<'_> {
    /// For files that will be edited and written back. Looking up the last
    /// occurrence of a repeated key would silently discard its other value.
    pub fn unique_object(&self) -> bool {
        let Self::Object(fields) = self else {
            return false;
        };
        let mut names = std::collections::HashSet::new();
        fields.iter().all(|(key, _)| names.insert(key))
    }
    pub fn text(&self) -> &str {
        if let Self::String(s) = self { s } else { "" }
    }
    pub fn number<T: std::str::FromStr>(&self) -> Option<T> {
        if let Self::Number(s) = self {
            s.parse().ok()
        } else {
            None
        }
    }
    pub fn yes(&self) -> bool {
        matches!(self, Self::Bool(true))
    }
    pub fn exists(&self) -> bool {
        !matches!(self, Self::Null)
    }
    pub fn items(&self) -> &[Self] {
        if let Self::Array(a) = self { a } else { &[] }
    }
}

pub fn parse(line: &[u8]) -> Option<Value<'_>> {
    let mut p = Parser {
        rest: std::str::from_utf8(line).ok()?,
        budget: 100_000,
    };
    let value = p.value(0)?;
    p.space();
    p.rest.is_empty().then_some(value)
}
struct Parser<'a> {
    rest: &'a str,
    budget: usize,
}
impl<'a> Parser<'a> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\r', '\n', '\t']);
    }
    fn take(&mut self, s: &str) -> bool {
        if let Some(t) = self.rest.strip_prefix(s) {
            self.rest = t;
            true
        } else {
            false
        }
    }
    fn value(&mut self, depth: usize) -> Option<Value<'a>> {
        if depth > 64 || self.budget == 0 {
            return None;
        }
        self.budget -= 1;
        self.space();
        match self.rest.as_bytes().first()? {
            b'"' => Some(Value::String(self.string()?)),
            b'{' => {
                self.rest = &self.rest[1..];
                self.space();
                let mut v = Vec::new();
                if !self.take("}") {
                    loop {
                        self.space();
                        let key = self.string()?;
                        self.space();
                        self.take(":").then_some(())?;
                        v.push((key, self.value(depth + 1)?));
                        self.space();
                        if self.take("}") {
                            break;
                        }
                        self.take(",").then_some(())?;
                    }
                }
                Some(Value::Object(v))
            }
            b'[' => {
                self.rest = &self.rest[1..];
                self.space();
                let mut v = Vec::new();
                if !self.take("]") {
                    loop {
                        v.push(self.value(depth + 1)?);
                        self.space();
                        if self.take("]") {
                            break;
                        }
                        self.take(",").then_some(())?;
                    }
                }
                Some(Value::Array(v))
            }
            b't' => self.take("true").then_some(Value::Bool(true)),
            b'f' => self.take("false").then_some(Value::Bool(false)),
            b'n' => self.take("null").then_some(Value::Null),
            b'-' | b'0'..=b'9' => self.number().map(Value::Number),
            _ => None,
        }
    }
    fn digits(&mut self) -> Option<()> {
        let len = self.rest.len();
        self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        (len > self.rest.len()).then_some(())
    }
    fn number(&mut self) -> Option<&'a str> {
        let input = self.rest;
        self.take("-");
        if !self.take("0") {
            self.digits()?
        }
        if self.take(".") {
            self.digits()?
        }
        if self.take("e") || self.take("E") {
            if !self.take("+") {
                self.take("-");
            }
            self.digits()?;
        }
        Some(&input[..input.len() - self.rest.len()])
    }
    fn hex(&mut self) -> Option<u32> {
        let part = self.rest.get(..4)?;
        if !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.rest = &self.rest[4..];
        u32::from_str_radix(part, 16).ok()
    }
    /// What stands behind `\u`. JavaScript can cut a sign such as an emoji in two. Half of
    /// one is no text, so another sign takes its place, and what follows it stays.
    fn escape(&mut self) -> Option<char> {
        let code = self.hex()?;
        let next = self.rest;
        if (0xd800..=0xdbff).contains(&code)
            && self.take("\\u")
            && let Some(low @ 0xdc00..=0xdfff) = self.hex()
        {
            return char::from_u32(0x10000 + ((code - 0xd800) << 10) + low - 0xdc00);
        }
        self.rest = next;
        Some(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
    }
    fn string(&mut self) -> Option<Cow<'a, str>> {
        self.take("\"").then_some(())?;
        let mut decoded = None::<String>;
        loop {
            let n = self
                .rest
                .bytes()
                .position(|b| b == b'"' || b == b'\\' || b < 32)?;
            let raw = &self.rest[..n];
            self.rest = &self.rest[n..];
            if self.take("\"") {
                return Some(if let Some(mut out) = decoded {
                    out.push_str(raw);
                    Cow::Owned(out)
                } else {
                    Cow::Borrowed(raw)
                });
            }
            self.take("\\").then_some(())?;
            let out = decoded.get_or_insert_with(String::new);
            out.push_str(raw);
            let esc = *self.rest.as_bytes().first()?;
            self.rest = self.rest.get(1..)?;
            out.push(match esc {
                b'"' | b'\\' | b'/' => esc as char,
                b'b' => '\x08',
                b'f' => '\x0c',
                b'r' => '\r',
                b'n' => '\n',
                b't' => '\t',
                b'u' => self.escape()?,
                _ => return None,
            });
        }
    }
}

pub fn quote(text: &str) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(text.len() + 2);
    s.push('"');
    for ch in text.chars() {
        match ch {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(s, "\\u{:04x}", c as u32);
            }
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

impl<'a> Value<'a> {
    /// The entry of an object, which is there afterwards. None when this is no object.
    pub fn entry(&mut self, key: &str) -> Option<&mut Value<'a>> {
        let Self::Object(all) = self else {
            return None;
        };
        let at = all.iter().position(|(k, _)| k == key).unwrap_or_else(|| {
            all.push((key.to_owned().into(), Self::Null));
            all.len() - 1
        });
        Some(&mut all[at].1)
    }
}
impl Value<'_> {
    /// For a file that people read and keep in Git: one entry in a line.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.lines(&mut out, 0);
        out.push('\n');
        out
    }
    fn lines(&self, out: &mut String, depth: usize) {
        fn all<T>(
            out: &mut String,
            depth: usize,
            ends: [char; 2],
            rows: &[T],
            one: impl Fn(&mut String, &T),
        ) {
            out.push(ends[0]);
            for (i, row) in rows.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                out.push_str(&"  ".repeat(depth + 1));
                one(out, row)
            }
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push(ends[1])
        }
        match self {
            Self::Array(a) if !a.is_empty() => {
                all(out, depth, ['[', ']'], a, |out, v| v.lines(out, depth + 1))
            }
            Self::Object(o) if !o.is_empty() => all(out, depth, ['{', '}'], o, |out, (k, v)| {
                out.push_str(&quote(k));
                out.push_str(": ");
                v.lines(out, depth + 1)
            }),
            _ => out.push_str(&self.encode()),
        }
    }
    pub fn encode(&self) -> String {
        match self {
            Self::Null => "null".into(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => n.to_string(),
            Self::String(s) => quote(s),
            Self::Array(a) => format!(
                "[{}]",
                a.iter().map(Value::encode).collect::<Vec<_>>().join(",")
            ),
            Self::Object(o) => format!(
                "{{{}}}",
                o.iter()
                    .map(|(k, v)| format!("{}:{}", quote(k), v.encode()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_and_unicode() {
        let obj =
            parse(br#"{"a":[{"s":"T\u00fcrk\u00e7e \ud83c\udf0d \n \" \\","n":1e2}],"a2":null}"#)
                .unwrap();
        let first = &obj["a"].items()[0];
        assert_eq!(first["s"].text(), "Türkçe 🌍 \n \" \\");
        assert_eq!(first["n"].number::<f64>(), Some(100.0));
        assert!(!obj["b"]["missing"].exists());
    }
    #[test]
    fn a_file_for_people_has_one_entry_in_a_line() {
        let mut v = parse(br#"{"a":[1,{"b":"x"}],"c":{},"d":[]}"#).unwrap();
        *v.entry("e").unwrap() = Value::Bool(true);
        *v.entry("c").unwrap() = Value::Null;
        let text = v.pretty();
        let told = "{\n  \"a\": [\n    1,\n    {\n      \"b\": \"x\"\n    }\n  ],\n  \"c\": null,\n  \"d\": [],\n  \"e\": true\n}\n";
        assert_eq!(text, told);
        assert_eq!(parse(text.as_bytes()).unwrap().encode(), v.encode());
        assert!(Value::Null.entry("x").is_none());
    }
    #[test]
    fn half_a_sign_does_not_take_the_record_away() {
        for (json, text) in [
            (r#""a\ud83c""#, "a\u{fffd}"),
            (r#""\udf0d b""#, "\u{fffd} b"),
            (r#""\ud83c b""#, "\u{fffd} b"),
            (r#""\ud83c\n\ud83c\u0041""#, "\u{fffd}\n\u{fffd}A"),
            (r#""\ud83c\ud83c\udf0d""#, "\u{fffd}🌍"),
            (r#""\udf0d\ud83c""#, "\u{fffd}\u{fffd}"),
        ] {
            let line = format!(r#"{{"text":{json},"tokens":7}}"#);
            let v = parse(line.as_bytes()).unwrap();
            assert_eq!(v["text"].text(), text, "{json}");
            assert_eq!(v["tokens"].number(), Some(7));
            // What goes back to a program is what was shown.
            assert_eq!(parse(v.encode().as_bytes()).unwrap().encode(), v.encode());
        }
    }
    #[test]
    fn invalid_records_are_rejected() {
        for s in [
            r#""\ud8""#,
            r#""\ud83c\u00""#,
            r#""\ud83c\x""#,
            r#""\ud83c"#,
            r#"{"a":2"#,
            r#""\ü""#,
            "1.",
            "1 2",
            "01",
            "[1,]",
            "true false",
            &"[".repeat(1000),
        ] {
            assert!(parse(s.as_bytes()).is_none(), "{s}");
        }
    }
}
