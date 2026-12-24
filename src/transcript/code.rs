//! Blocks of code between fences, and their colours.
use super::Lines;
use crate::paint::*;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// No language: a listing, a drawing or plain words.
    Bare,
    Diff,
    /// How the language begins a comment.
    Code(&'static str),
}
#[derive(Clone)]
pub(super) struct Fence {
    sign: char,
    size: usize,
    deep: usize,
    kind: Kind,
}
impl Fence {
    /// The fence that a line opens, and the name it gives.
    pub fn open(s: &str) -> Option<(Self, &str)> {
        let text = s.trim();
        let sign = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let name = text.trim_start_matches(sign);
        let size = text.len() - name.len();
        if size < 3 || (sign == '`' && name.contains('`')) {
            return None;
        }
        let name = name.trim();
        let word = name.split([' ', ',', '{']).next().unwrap_or("");
        let kind = match word.to_ascii_lowercase().as_str() {
            "" | "text" | "txt" | "plain" | "plaintext" => Kind::Bare,
            "diff" | "patch" => Kind::Diff,
            "python" | "py" | "sh" | "bash" | "zsh" | "fish" | "shell" | "console" | "yaml"
            | "yml" | "toml" | "ruby" | "rb" | "perl" | "r" | "make" | "makefile"
            | "dockerfile" | "docker" | "powershell" | "ps1" | "pwsh" | "ini" | "conf"
            | "elixir" | "nix" | "graphql" => Kind::Code("#"),
            "sql" | "lua" | "haskell" | "hs" | "ada" | "elm" => Kind::Code("--"),
            _ => Kind::Code("//"),
        };
        let deep = s.len() - s.trim_start().len();
        let fence = Self {
            sign,
            size,
            deep,
            kind,
        };
        Some((fence, name))
    }
    pub fn closed_by(&self, s: &str) -> bool {
        let s = s.trim();
        s.len() >= self.size && s.chars().all(|c| c == self.sign)
    }
    /// Whether arrows and boxes in it may be a drawing.
    pub fn draws(&self) -> bool {
        self.kind == Kind::Bare
    }
    pub fn paint(&self, s: &str, out: &mut Lines) {
        // A fence inside a list stands deeper, and its lines with it.
        let blank = s.len() - s.trim_start_matches(' ').len();
        let s = &s[blank.min(self.deep)..];
        match self.kind {
            Kind::Bare => out.add(CODE, s),
            Kind::Diff => out.add(change(s), s),
            Kind::Code(comment) => syntax(s, comment, out),
        }
    }
}
fn change(s: &str) -> &'static str {
    if ["+++ ", "--- ", "diff ", "index "]
        .iter()
        .any(|head| s.starts_with(head))
    {
        return DIM;
    }
    match s.as_bytes().first() {
        Some(b'+') => GREEN,
        Some(b'-') => ROSE,
        Some(b'@') => SKY,
        _ => BODY,
    }
}
/// The end of a text in quotes.
fn quote(s: &str, sign: char) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        if !escaped && c == sign {
            return Some(i + 1);
        }
        escaped = c == '\\' && !escaped;
    }
    (sign != '\'').then_some(s.len())
}
fn syntax(text: &str, comment: &str, out: &mut Lines) {
    let mut s = text;
    let start = text.trim_start();
    if comment == "//" && ["/*", "* ", "*/"].iter().any(|c| start.starts_with(c)) {
        out.add(DIM, s);
        return;
    }
    while let Some(c) = s.chars().next() {
        let before = text[..text.len() - s.len()].chars().next_back();
        // "https://" and "$#" are no comments.
        let free = match comment {
            "//" => before != Some(':'),
            _ => before.is_none_or(char::is_whitespace),
        };
        if free && s.starts_with(comment) {
            out.add(DIM, s);
            break;
        }
        // An apostrophe and a Rust lifetime open no text.
        let lone =
            c == '\'' && before.is_some_and(|b| b.is_alphanumeric() || matches!(b, '&' | '<'));
        let end = (matches!(c, '"' | '\'' | '`') && !lone)
            .then(|| quote(s, c))
            .flatten();
        let (len, color) = if let Some(end) = end {
            (end, GREEN)
        } else if c.is_alphanumeric() || c == '_' {
            let n = s
                .find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .unwrap_or(s.len());
            let color = match &s[..n] {
                "fn" | "pub" | "let" | "mut" | "const" | "struct" | "enum" | "use" | "import"
                | "class" | "def" | "from" | "if" | "else" | "match" | "in" | "for" | "while"
                | "async" | "await" | "return" | "impl" | "function" | "var" | "export"
                | "type" | "true" | "false" | "null" => PURPLE,
                _ if c.is_ascii_digit() => GOLD,
                _ if s[n..].starts_with(['(', '!']) => MINT,
                _ => CODE,
            };
            (n, color)
        } else {
            (c.len_utf8(), DIM)
        };
        out.add(color, &s[..len]);
        s = &s[len..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors(name: &str, line: &str) -> Vec<(String, String)> {
        let mut out = Lines::new(500);
        Fence::open(name).unwrap().0.paint(line, &mut out);
        out.end();
        out.lines.remove(0)
    }
    #[test]
    fn only_a_difference_has_removed_lines() {
        for (name, line, color) in [
            ("```diff", "- eski", ROSE),
            ("```patch", "+yeni", GREEN),
            ("```diff", "@@ -1 +1 @@", SKY),
            ("```diff", "--- a/x.rs", DIM),
            ("```", "- madde", CODE),
            ("```text", "+ madde", CODE),
            ("```python", "# açıklama", DIM),
            ("```rust", "// açıklama", DIM),
        ] {
            assert_eq!(colors(name, line), [(color.into(), line.into())], "{name}")
        }
        assert_ne!(colors("```yaml", "- madde")[0].0, ROSE);
        let url = colors("```bash", "curl https://a.b # not");
        assert_eq!(url.last().unwrap().1, " # not");
        let life = colors("```rust", "fn a<'a>(s: &'a str) -> &'a str");
        assert!(life.iter().all(|(color, _)| color != GREEN), "{life:?}");
    }
    #[test]
    fn a_longer_fence_holds_a_shorter_one() {
        let (fence, name) = Fence::open("  ````markdown").unwrap();
        assert_eq!(name, "markdown");
        assert!(!fence.closed_by("```") && fence.closed_by("````"));
        assert!(Fence::open("```a``` satır içi").is_none());
    }
}
