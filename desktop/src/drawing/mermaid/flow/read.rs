//! The words of a line of a flowchart, one after the other.
use crate::drawing::{
    graph::{Look, Tip},
    scene::Dash,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Arrow {
    pub tips: [Tip; 2],
    pub dash: Dash,
    pub bold: bool,
    pub hidden: bool,
    pub label: String,
    pub least: usize,
}
pub struct Reader<'a> {
    rest: &'a str,
}
/// The brackets of each shape, the longest first.
const SHAPES: [(&str, &str, Look); 16] = [
    ("(((", ")))", Look::Ring),
    ("((", "))", Look::Circle),
    ("([", "])", Look::Stadium),
    ("[(", ")]", Look::Drum),
    ("[[", "]]", Look::Subroutine),
    ("{{", "}}", Look::Hexagon),
    ("[/", "/]", Look::LeanRight),
    ("[/", "\\]", Look::Trapezoid),
    ("[\\", "\\]", Look::LeanLeft),
    ("[\\", "/]", Look::Funnel),
    ("[", "]", Look::Box),
    ("(", ")", Look::Round),
    ("{", "}", Look::Diamond),
    (">", "]", Look::Flag),
    ("[|", "|]", Look::Box),
    ("(-", "-)", Look::Stadium),
];
impl<'a> Reader<'a> {
    pub fn new(line: &'a str) -> Self {
        Self { rest: line.trim() }
    }
    pub fn over(&self) -> bool {
        self.rest.is_empty()
    }
    fn skip(&mut self, len: usize) {
        self.rest = self.rest[len..].trim_start()
    }
    pub fn takes(&mut self, sign: &str) -> bool {
        let there = self.rest.starts_with(sign);
        if there {
            self.skip(sign.len())
        }
        there
    }
    /// A name. A stroke or a dot belongs to it only between two letters: "a-b", not "a-->b".
    pub fn id(&mut self) -> Option<&'a str> {
        let mut end = 0;
        let mut signs = self.rest.char_indices().peekable();
        while let Some((at, c)) = signs.next() {
            let next = signs.peek().map(|(_, c)| *c);
            let joins = end > 0 && next.is_some_and(char::is_alphanumeric);
            if !(c.is_alphanumeric() || c == '_' || "-./:".contains(c) && joins) {
                break;
            }
            end = at + c.len_utf8()
        }
        let id = &self.rest[..end];
        // No blank may stand before a bracket, but many write one.
        self.skip(end);
        (!id.is_empty()).then_some(id)
    }
    pub fn class(&mut self) -> Option<&'a str> {
        if !self.takes(":::") {
            return None;
        }
        self.id()
    }
    /// The shape of a box and its words. The outer None is a bracket without its other one.
    pub fn look(&mut self) -> Option<Option<(Look, String)>> {
        if self.rest.starts_with("@{") {
            return self.told().map(Some);
        }
        let mut begun = false;
        for (open, close, look) in SHAPES {
            let Some(inner) = self.rest.strip_prefix(open) else {
                continue;
            };
            begun = true;
            let Some(end) = closes(inner, open, close) else {
                continue;
            };
            let words = inner[..end].to_owned();
            self.skip(open.len() + end + close.len());
            return Some(Some((look, words)));
        }
        (!begun).then_some(None)
    }
    /// `@{ shape: diam, label: "Karar" }`
    fn told(&mut self) -> Option<(Look, String)> {
        let end = self.rest.find('}')?;
        let inner = &self.rest[2..end];
        let value = |name: &str| {
            let at = inner.find(&format!("{name}:"))?;
            let rest = inner[at + name.len() + 1..].trim_start();
            match rest.strip_prefix('"') {
                Some(rest) => rest.split('"').next(),
                None => rest.split(',').next().map(str::trim),
            }
        };
        let look = match value("shape").unwrap_or("rect") {
            "rect" | "proc" | "process" | "rectangle" => Look::Box,
            "rounded" | "event" => Look::Round,
            "stadium" | "pill" | "terminal" => Look::Stadium,
            "fr-rect" | "subproc" | "subprocess" | "subroutine" => Look::Subroutine,
            "cyl" | "db" | "database" | "cylinder" => Look::Drum,
            "circle" | "circ" => Look::Circle,
            "dbl-circ" | "double-circle" => Look::Ring,
            "diam" | "decision" | "diamond" | "question" => Look::Diamond,
            "hex" | "hexagon" | "prepare" => Look::Hexagon,
            "lean-r" | "lean-right" | "in-out" => Look::LeanRight,
            "lean-l" | "lean-left" | "out-in" => Look::LeanLeft,
            "trap-b" | "trapezoid" | "priority" => Look::Trapezoid,
            "trap-t" | "inv-trapezoid" | "manual" => Look::Funnel,
            "odd" => Look::Flag,
            "text" => Look::Bare,
            _ => Look::Box,
        };
        let words = value("label").unwrap_or_default().to_owned();
        self.skip(end + 1);
        Some((look, words))
    }
    /// The words between two strokes on both sides of a line.
    fn quoted(&mut self) -> Option<String> {
        if !self.takes("|") {
            return Some(String::new());
        }
        let end = self.rest.find('|')?;
        let words = self.rest[..end].to_owned();
        self.skip(end + 1);
        Some(words)
    }
    pub fn arrow(&mut self) -> Option<Arrow> {
        self.named();
        if self.rest.starts_with("~~~") {
            let len = self.run('~');
            self.skip(len);
            let mut arrow = Arrow::plain(len - 2);
            arrow.hidden = true;
            return Some(arrow);
        }
        let first = self.rest.chars().next()?;
        let tip = match first {
            '<' => Tip::Arrow,
            'o' => Tip::Circle,
            'x' => Tip::Cross,
            _ => Tip::None,
        };
        if tip != Tip::None {
            self.rest = &self.rest[1..]
        }
        let mut arrow = if self.rest.starts_with("-.") {
            self.dotted()?
        } else if self.rest.starts_with("==") {
            Arrow {
                bold: true,
                ..self.whole('=')?
            }
        } else if self.rest.starts_with("--") {
            self.whole('-')?
        } else {
            return None;
        };
        arrow.tips[0] = tip;
        self.rest = self.rest.trim_start();
        let words = self.quoted()?;
        if !words.is_empty() {
            arrow.label = words
        }
        Some(arrow)
    }
    /// "e1@-->" gives a line a name.
    fn named(&mut self) {
        if let Some((id, rest)) = self.rest.split_once('@')
            && !id.is_empty()
            && id.chars().all(|c| c.is_alphanumeric() || c == '_')
            && rest.starts_with(['-', '=', '<', '~'])
        {
            self.rest = rest
        }
    }
    fn run(&self, sign: char) -> usize {
        self.rest.len() - self.rest.trim_start_matches(sign).len()
    }
    /// The tip at the end of a line. A letter is one only when no word begins with it.
    fn tip(&mut self) -> Tip {
        let mut signs = self.rest.chars();
        let first = signs.next();
        let alone = signs.next().is_none_or(|c| c.is_whitespace() || c == '|');
        let tip = match first {
            Some('>') => Tip::Arrow,
            Some('o') if alone => Tip::Circle,
            Some('x') if alone => Tip::Cross,
            _ => return Tip::None,
        };
        self.rest = &self.rest[1..];
        tip
    }
    /// `-->`, `---`, and `-- words -->`
    fn whole(&mut self, sign: char) -> Option<Arrow> {
        let long = self.run(sign);
        self.rest = &self.rest[long..];
        let tip = self.tip();
        if tip != Tip::None || long > 2 {
            let mut arrow = Arrow::plain(if tip == Tip::None { long - 2 } else { long - 1 });
            arrow.tips[1] = tip;
            return Some(arrow);
        }
        let double: String = [sign, sign].iter().collect();
        let end = self.rest.find(&double)?;
        let words = self.rest[..end].trim().to_owned();
        self.rest = &self.rest[end..];
        let long = self.run(sign);
        self.rest = &self.rest[long..];
        let tip = self.tip();
        let mut arrow = Arrow::plain(if tip == Tip::None {
            long.max(3) - 2
        } else {
            long - 1
        });
        (arrow.tips[1], arrow.label) = (tip, words);
        (!arrow.label.is_empty()).then_some(arrow)
    }
    /// `-.->`, `-.-`, and `-. words .->`
    fn dotted(&mut self) -> Option<Arrow> {
        self.rest = &self.rest[1..];
        let mut dots = self.run('.');
        self.rest = &self.rest[dots..];
        let mut words = String::new();
        if !self.rest.starts_with('-') {
            let end = self.rest.find(".-")?;
            words = self.rest[..end].trim().to_owned();
            self.rest = &self.rest[end..];
            dots = self.run('.');
            self.rest = &self.rest[dots..]
        }
        self.rest = self.rest.strip_prefix('-')?;
        let mut arrow = Arrow::plain(dots);
        arrow.tips[1] = self.tip();
        (arrow.dash, arrow.label) = (Dash::Short, words);
        Some(arrow)
    }
}
impl Arrow {
    fn plain(least: usize) -> Self {
        Self {
            tips: [Tip::None, Tip::None],
            dash: Dash::Whole,
            bold: false,
            hidden: false,
            label: String::new(),
            least: least.clamp(1, 6),
        }
    }
}
/// Where the bracket stands that closes one. Words in quotes can have any sign, and others
/// can have whole pairs of the same bracket.
fn closes(inner: &str, open: &str, close: &str) -> Option<usize> {
    let lead = inner.len() - inner.trim_start().len();
    if let Some(quoted) = inner[lead..].strip_prefix('"')
        && let Some(end) = quoted.find('"')
    {
        let after = lead + end + 2;
        let gap = inner[after..].len() - inner[after..].trim_start().len();
        if inner[after + gap..].starts_with(close) {
            return Some(after + gap);
        }
    }
    if close.len() > 1 {
        return inner.find(close);
    }
    let mut deep = 0;
    for (at, c) in inner.char_indices() {
        if inner[at..].starts_with(close) {
            if deep == 0 {
                return Some(at);
            }
            deep -= 1
        } else if open.len() == 1 && open != ">" && open.starts_with(c) {
            deep += 1
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow(source: &str) -> (Arrow, String) {
        let mut reader = Reader::new(source);
        let arrow = reader.arrow().unwrap_or_else(|| panic!("{source}"));
        (arrow, reader.rest.trim().to_owned())
    }
    #[test]
    fn every_kind_of_line_is_read() {
        for (source, tips, label, least) in [
            ("--> B", [Tip::None, Tip::Arrow], "", 1),
            ("---> B", [Tip::None, Tip::Arrow], "", 2),
            ("--- B", [Tip::None, Tip::None], "", 1),
            ("-->|evet| B", [Tip::None, Tip::Arrow], "evet", 1),
            ("-- evet --> B", [Tip::None, Tip::Arrow], "evet", 1),
            ("-- evet --- B", [Tip::None, Tip::None], "evet", 1),
            ("--o B", [Tip::None, Tip::Circle], "", 1),
            ("x--x B", [Tip::Cross, Tip::Cross], "", 1),
            ("<--> B", [Tip::Arrow, Tip::Arrow], "", 1),
            ("==> B", [Tip::None, Tip::Arrow], "", 1),
            ("== çok ==> B", [Tip::None, Tip::Arrow], "çok", 1),
            ("-.-> B", [Tip::None, Tip::Arrow], "", 1),
            ("-.- B", [Tip::None, Tip::None], "", 1),
            ("-. belki .-> B", [Tip::None, Tip::Arrow], "belki", 1),
            ("~~~ B", [Tip::None, Tip::None], "", 1),
            ("e1@--> B", [Tip::None, Tip::Arrow], "", 1),
        ] {
            let (arrow, rest) = arrow(source);
            assert_eq!(rest, "B", "{source}");
            assert_eq!(
                (arrow.tips, arrow.label.as_str(), arrow.least),
                (tips, label, least),
                "{source}"
            );
        }
    }
    #[test]
    fn shapes_are_told_by_their_brackets() {
        for (source, look, words) in [
            ("[a]", Look::Box, "a"),
            ("[a (b) [c]]", Look::Box, "a (b) [c]"),
            ("[\"a ] b\"]", Look::Box, "\"a ] b\""),
            ("[/api/users]", Look::Box, "/api/users"),
            ("[/a/]", Look::LeanRight, "a"),
            ("[/a\\]", Look::Trapezoid, "a"),
            ("(a)", Look::Round, "a"),
            ("([a])", Look::Stadium, "a"),
            ("[(a)]", Look::Drum, "a"),
            ("[(a) b]", Look::Box, "(a) b"),
            ("((a))", Look::Circle, "a"),
            ("(((a)))", Look::Ring, "a"),
            ("{a?}", Look::Diamond, "a?"),
            ("{{a}}", Look::Hexagon, "a"),
            (">a]", Look::Flag, "a"),
            ("@{ shape: diam, label: \"a, b\" }", Look::Diamond, "a, b"),
        ] {
            let mut reader = Reader::new(source);
            assert_eq!(
                reader.look(),
                Some(Some((look, words.to_owned()))),
                "{source}"
            );
            assert!(reader.over(), "{source}");
        }
        for source in ["[a", "((a)", "{a", "@{ shape"] {
            assert_eq!(Reader::new(source).look(), None, "{source}");
        }
    }
}
