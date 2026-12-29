//! Colours for code. A small scanner finds the comments, strings, numbers and
//! words of a language; the rest keeps the colour of the text. It cannot
//! fail: code it does not understand is drawn in one colour.
mod begun;
mod long;

pub use begun::begun;
use std::{ops::Range, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Plain,
    Comment,
    Text,
    Number,
    /// A word of the language itself.
    Word,
    /// Something with a name: a function, a type, a key.
    Name,
    Added,
    Removed,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Words, calls and types.
    Code,
    /// Names stand before ":" or "=".
    Keys,
    /// The first word of a line runs, and "$" starts a name.
    Shell,
    /// Names stand in angle brackets.
    Markup,
    /// Whole lines, by their first character.
    Diff,
}
struct Grammar {
    names: &'static str,
    shape: Shape,
    /// Start a comment that ends with its line.
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    quotes: &'static str,
    words: &'static str,
    keywords: OnceLock<Vec<&'static str>>,
}

impl Grammar {
    /// The list is fixed per grammar. Avoid re-splitting all keywords for
    /// each identifier when a code block is drawn again.
    fn keyword(&self, word: &str) -> bool {
        let index = self.keywords.get_or_init(|| {
            let mut words = self.words.split_ascii_whitespace().collect::<Vec<_>>();
            words.sort_unstable();
            words
        });
        if self.names.starts_with("sql") {
            index.iter().any(|w| w.eq_ignore_ascii_case(word))
        } else {
            index.binary_search(&word).is_ok()
        }
    }
}
const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];
const fn code(
    names: &'static str,
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    quotes: &'static str,
    words: &'static str,
) -> Grammar {
    Grammar {
        names,
        shape: Shape::Code,
        line,
        block,
        quotes,
        words,
        keywords: OnceLock::new(),
    }
}
static GRAMMARS: [Grammar; 16] = [
    code(
        "rust rs",
        &["//"],
        C_BLOCK,
        "\"'",
        "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while",
    ),
    code(
        "python py python3 pycon",
        &["#"],
        &[("\"\"\"", "\"\"\""), ("'''", "'''")],
        "\"'",
        "and as assert async await break case class continue def del elif else except False finally for from global if import in is lambda match None nonlocal not or pass raise return self True try while with yield",
    ),
    code(
        "javascript js mjs cjs jsx typescript ts mts tsx vue svelte",
        &["//"],
        C_BLOCK,
        "\"'`",
        "abstract any as async await boolean break case catch class const continue declare default delete do else enum export extends false finally for from function if implements import in instanceof interface keyof let namespace never new null number of private protected public readonly return satisfies set static string super switch this throw true try type typeof undefined unknown var void while yield",
    ),
    code(
        "go golang",
        &["//"],
        C_BLOCK,
        "\"'`",
        "break case chan const continue default defer else fallthrough false for func go goto if import interface map nil package range return select struct switch true type var",
    ),
    code(
        "java kotlin kt scala groovy dart",
        &["//"],
        C_BLOCK,
        "\"'",
        "abstract as async await boolean break by case catch char class companion const continue data default do double else enum extends false final finally float for fun if implements import in int interface internal is long new null object open override package private protected public return sealed static super suspend switch this throw throws true try typealias val var void when while yield",
    ),
    code(
        "c h cpp c++ cc cxx hpp cs csharp c# objc swift zig",
        &["//"],
        C_BLOCK,
        "\"'",
        "alignas async auto await bool break case catch char class const constexpr continue default defer delete do double else enum explicit extension extern false final float for foreach func guard if import in init inline int internal is let long namespace new nil noexcept null nullptr operator out override private protected public readonly ref return self short signed sizeof static string struct super switch template this throw throws true try typedef typename union unsigned using var virtual void volatile when where while yield",
    ),
    code(
        "php",
        &["//", "#"],
        C_BLOCK,
        "\"'",
        "abstract and array as break case catch class clone const continue declare default do echo else elseif extends false final finally fn for foreach function global if implements include instanceof interface isset match namespace new null or print private protected public readonly require return static switch throw trait true try unset use var while yield",
    ),
    code(
        "ruby rb elixir ex exs crystal",
        &["#"],
        &[],
        "\"'",
        "alias and attr_accessor attr_reader begin break case class def defmodule defp do else elsif end ensure false fn for if in include module new next nil not or private protected raise redo require rescue retry return self super then true undef unless until use when while yield",
    ),
    code(
        "lua",
        &["--"],
        &[("--[[", "]]")],
        "\"'",
        "and break do else elseif end false for function goto if in local nil not or repeat return then true until while",
    ),
    code(
        "sql postgres postgresql mysql sqlite",
        &["--"],
        C_BLOCK,
        "'\"",
        "ADD ALTER AND AS ASC BEGIN BETWEEN BY CASE CHECK COLUMN COMMIT CONSTRAINT CREATE DEFAULT DELETE DESC DISTINCT DROP ELSE END EXISTS FOREIGN FROM FULL GROUP HAVING IF IN INDEX INNER INSERT INTO IS JOIN KEY LEFT LIKE LIMIT NOT NULL OFFSET ON OR ORDER OUTER PRIMARY REFERENCES RETURNING RIGHT ROLLBACK SELECT SET TABLE THEN UNION UNIQUE UPDATE USING VALUES VIEW WHEN WHERE WITH",
    ),
    code(
        "css scss sass less",
        &["//"],
        C_BLOCK,
        "\"'",
        "auto block flex grid important inherit initial none unset @apply @font-face @import @include @keyframes @layer @media @mixin @supports @use",
    ),
    Grammar {
        names: "json jsonc json5",
        shape: Shape::Keys,
        line: &["#", "//"],
        block: C_BLOCK,
        quotes: "\"'",
        words: "true false null yes no on off",
        keywords: OnceLock::new(),
    },
    // Here "apps/*" is a pattern for files and begins no comment.
    Grammar {
        names: "yaml yml toml ini conf env properties",
        shape: Shape::Keys,
        line: &["#"],
        block: &[],
        quotes: "\"'",
        words: "true false null yes no on off",
        keywords: OnceLock::new(),
    },
    Grammar {
        names: "bash sh zsh shell fish console terminal powershell ps1 pwsh cmd bat batch dockerfile docker makefile make",
        shape: Shape::Shell,
        line: &["#"],
        block: &[],
        quotes: "\"'",
        words: "case do done elif else esac exit export fi for function if in local return set then until while ADD ARG CMD COPY ENTRYPOINT ENV EXPOSE FROM RUN USER WORKDIR",
        keywords: OnceLock::new(),
    },
    Grammar {
        names: "html xml svg xhtml plist",
        shape: Shape::Markup,
        line: &[],
        block: &[("<!--", "-->")],
        quotes: "\"'",
        words: "",
        keywords: OnceLock::new(),
    },
    Grammar {
        names: "diff patch",
        shape: Shape::Diff,
        line: &[],
        block: &[],
        quotes: "",
        words: "",
        keywords: OnceLock::new(),
    },
];

/// What a fence names its language, for reading.
pub fn title(language: Option<&str>) -> String {
    let word = first(language);
    let known = match word.to_ascii_lowercase().as_str() {
        "" => "Kod",
        "text" | "txt" | "plaintext" | "plain" => "Metin",
        "rust" | "rs" => "Rust",
        "python" | "py" | "python3" => "Python",
        "javascript" | "js" | "mjs" | "cjs" => "JavaScript",
        "typescript" | "ts" => "TypeScript",
        "jsx" => "JSX",
        "tsx" => "TSX",
        "go" | "golang" => "Go",
        "java" => "Java",
        "kotlin" | "kt" => "Kotlin",
        "swift" => "Swift",
        "c" | "h" => "C",
        "cpp" | "c++" | "cc" | "hpp" => "C++",
        "cs" | "csharp" | "c#" => "C#",
        "php" => "PHP",
        "ruby" | "rb" => "Ruby",
        "sql" => "SQL",
        "json" | "jsonc" => "JSON",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "html" => "HTML",
        "xml" => "XML",
        "css" => "CSS",
        "scss" => "SCSS",
        "bash" | "sh" | "zsh" | "shell" | "console" | "terminal" => "Terminal",
        "powershell" | "ps1" | "pwsh" => "PowerShell",
        "diff" | "patch" => "Fark",
        "markdown" | "md" => "Markdown",
        "dockerfile" | "docker" => "Dockerfile",
        "mermaid" | "mmd" => "Mermaid",
        "math" | "latex" | "tex" => "LaTeX",
        _ => return word.to_owned(),
    };
    known.to_owned()
}
/// "rust,ignore" and "ts title=x" name their language first.
fn first(language: Option<&str>) -> &str {
    language
        .unwrap_or_default()
        .split([',', ' ', '{', ':'])
        .next()
        .unwrap_or_default()
}
fn grammar(language: Option<&str>) -> Option<&'static Grammar> {
    let word = first(language).to_ascii_lowercase();
    if word.is_empty() {
        return None;
    }
    GRAMMARS
        .iter()
        .find(|g| g.names.split(' ').any(|name| name == word))
}

/// The first name of a language that is known under any of its names.
pub fn known(name: &str) -> Option<&'static str> {
    grammar(Some(name))?.names.split(' ').next()
}

/// Ranges with their roles, in order and without a hole. None when the
/// language is not known.
pub fn scan(source: &str, language: Option<&str>) -> Option<Vec<(Range<usize>, Role)>> {
    let grammar = grammar(language)?;
    let mut out = Marks(Vec::new());
    if grammar.shape == Shape::Diff {
        let mut start = 0;
        for line in source.split_inclusive('\n') {
            let end = start + line.len();
            let role = match line.as_bytes()[0] {
                b'+' if line.starts_with("+++ ") => Role::Comment,
                b'-' if line.starts_with("--- ") => Role::Comment,
                b'+' => Role::Added,
                b'-' => Role::Removed,
                b'@' => Role::Word,
                b'd' | b'i' if line.starts_with("diff ") || line.starts_with("index ") => {
                    Role::Comment
                }
                _ => Role::Plain,
            };
            out.add(start..end, role);
            start = end;
        }
        return Some(out.0);
    }
    let mut scan = Scan {
        source,
        grammar,
        at: 0,
        fresh: true,
        lone: 0,
    };
    while scan.at < source.len() {
        let start = scan.at;
        let role = scan.next();
        debug_assert!(scan.at > start);
        out.add(start..scan.at, role)
    }
    Some(out.0)
}
struct Marks(Vec<(Range<usize>, Role)>);
impl Marks {
    /// Neighbours of one role become one range.
    fn add(&mut self, range: Range<usize>, role: Role) {
        match self.0.last_mut() {
            Some((last, r)) if *r == role => last.end = range.end,
            _ => self.0.push((range, role)),
        }
    }
}
struct Scan<'a> {
    source: &'a str,
    grammar: &'static Grammar,
    at: usize,
    /// Nothing but space stands before this on its line or command.
    fresh: bool,
    /// Up to here no apostrophe closes a text. Looking for one behind each of
    /// them would take minutes in a long line.
    lone: usize,
}
fn part_of_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
/// Where a text that opened with this quote ends. It goes on in the next line
/// only if it may have `many` of them.
fn closing(body: &str, quote: char, many: bool) -> Option<usize> {
    let mut skip = false;
    for (i, c) in body.char_indices() {
        match c {
            _ if skip => skip = false,
            '\\' => skip = true,
            '\n' if !many => return None,
            _ if c == quote => return Some(i),
            _ => {}
        }
    }
    None
}
impl Scan<'_> {
    fn rest(&self) -> &str {
        &self.source[self.at..]
    }
    fn before(&self) -> Option<char> {
        self.source[..self.at].chars().next_back()
    }
    /// Moves behind what `test` accepts.
    fn pass(&mut self, test: impl Fn(char) -> bool) {
        let rest = &self.source[self.at..];
        self.at += rest.find(|c| !test(c)).unwrap_or(rest.len())
    }
    fn next(&mut self) -> Role {
        let shape = self.grammar.shape;
        let c = self.rest().chars().next().expect("a character is left");
        if c == '\n' {
            self.at += 1;
            self.fresh = true;
            return Role::Plain;
        }
        if c.is_whitespace() {
            self.pass(|c| c.is_whitespace() && c != '\n');
            return Role::Plain;
        }
        let fresh = std::mem::take(&mut self.fresh);
        if let Some(role) = self.comment(fresh) {
            return role;
        }
        if self.grammar.quotes.contains(c)
            && let Some(role) = self.quoted(c)
        {
            return role;
        }
        if c.is_ascii_digit() {
            return self.number();
        }
        if shape == Shape::Shell && c == '$' {
            return self.variable(fresh);
        }
        if part_of_word(c) || c == '@' && self.grammar.words.contains('@') {
            return self.word(fresh);
        }
        self.at += c.len_utf8();
        // Another command follows these in a shell line.
        self.fresh = shape == Shape::Shell && "|&;(".contains(c);
        Role::Plain
    }
    fn comment(&mut self, fresh: bool) -> Option<Role> {
        let block = self.grammar.block.iter();
        if let Some((open, close)) = block
            .clone()
            .find(|(open, _)| self.rest().starts_with(open))
        {
            let body = &self.rest()[open.len()..];
            let len = body.find(close).map_or(body.len(), |i| i + close.len());
            self.at += open.len() + len;
            // A text in triple quotes is a string wherever it is used.
            return Some(if open.starts_with(['"', '\'']) {
                Role::Text
            } else {
                Role::Comment
            });
        }
        let start = |s: &&&str| self.rest().starts_with(**s);
        let sign = self.grammar.line.iter().find(start)?;
        // "http://", "C#" and "$#" are no comments.
        let apart = fresh || self.before().is_none_or(char::is_whitespace);
        let glued = matches!(self.before(), Some(':' | '"' | '$'));
        if *sign == "#" && !apart || glued {
            return None;
        }
        self.pass(|c| c != '\n');
        Some(Role::Comment)
    }
    fn quoted(&mut self, quote: char) -> Option<Role> {
        let (before, rest) = self.source.split_at(self.at);
        let body = &rest[1..];
        if quote == '"'
            && let Some(len) = long::raw(self.grammar, before, body)
        {
            self.at += 1 + len;
            return Some(Role::Text);
        }
        if quote == '\'' && self.at < self.lone {
            return None;
        }
        let many = quote == '`';
        let Some(end) = closing(body, quote, many) else {
            // Something that opens but never closes on its line: a lifetime
            // in Rust, an apostrophe in a shell comment, a cut-off text.
            if quote == '\'' {
                let line = body.find('\n').unwrap_or(body.len());
                self.lone = self.at + 1 + line;
                return None;
            }
            self.at += 1;
            if quote == '"'
                && let Some(len) = long::text(self.grammar, before, body)
            {
                self.at += len;
                return Some(Role::Text);
            }
            self.pass(|c| many || c != '\n');
            return Some(Role::Text);
        };
        // Between two lifetimes stands code, not text.
        let rust = self.grammar.names.starts_with("rust");
        if rust && quote == '\'' && body[..end].chars().count() > 1 && !body.starts_with('\\') {
            return None;
        }
        self.at += 1 + end + 1;
        let key = self.grammar.shape == Shape::Keys
            && self.rest().trim_start_matches([' ', '\t']).starts_with(':');
        Some(if key { Role::Name } else { Role::Text })
    }
    fn number(&mut self) -> Role {
        let rest = self.rest().as_bytes();
        let mut n = 0;
        while let Some(&b) = rest.get(n) {
            let range = b == b'.' && !rest.get(n + 1).is_some_and(u8::is_ascii_alphanumeric);
            if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'%') || range {
                break;
            }
            n += 1
        }
        self.at += n.max(1);
        Role::Number
    }
    fn variable(&mut self, fresh: bool) -> Role {
        self.at += 1;
        // A prompt: "$ cargo test".
        if fresh && self.rest().starts_with(' ') {
            self.fresh = true;
            return Role::Comment;
        }
        if self.rest().starts_with('{') {
            self.pass(|c| c != '}' && c != '\n');
            if self.rest().starts_with('}') {
                self.at += 1
            }
        } else {
            self.pass(|c| part_of_word(c) || c == ':')
        }
        Role::Number
    }
    fn word(&mut self, fresh: bool) -> Role {
        let (start, shape) = (self.at, self.grammar.shape);
        // An open tag stands directly after its bracket.
        let tag = shape == Shape::Markup && matches!(self.before(), Some('<' | '/'));
        if self.rest().starts_with('@') {
            self.at += 1
        }
        let dashes = shape != Shape::Code || self.grammar.words.contains('@');
        self.pass(|c| part_of_word(c) || dashes && c == '-');
        if shape == Shape::Shell {
            self.pass(|c| part_of_word(c) || matches!(c, '-' | '.' | '/' | ':'))
        }
        let word = &self.source[start..self.at];
        let sql = self.grammar.names.starts_with("sql");
        let known = self.grammar.keyword(word);
        let rest = self.rest();
        let after = rest.trim_start_matches([' ', '\t']);
        match shape {
            Shape::Keys if fresh && after.starts_with([':', '=']) => Role::Name,
            Shape::Shell if known => {
                self.fresh = matches!(word, "then" | "do" | "else" | "RUN" | "CMD");
                Role::Word
            }
            _ if known => Role::Word,
            Shape::Shell if fresh => {
                // "NAME=value command" sets something for the command.
                if rest.starts_with('=') {
                    return Role::Number;
                }
                Role::Name
            }
            Shape::Markup if tag => Role::Word,
            Shape::Markup if rest.starts_with('=') => Role::Name,
            Shape::Code => {
                let first = word.chars().next();
                let kind = first.is_some_and(char::is_uppercase) && !sql;
                if kind || rest.starts_with(['(', '!']) && !rest.starts_with("!=") {
                    Role::Name
                } else {
                    Role::Plain
                }
            }
            _ => Role::Plain,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of `source` that got `role`.
    fn with<'a>(source: &'a str, language: &str, role: Role) -> Vec<&'a str> {
        scan(source, Some(language))
            .unwrap()
            .into_iter()
            .filter(|(_, r)| *r == role)
            .map(|(range, _)| source[range].trim())
            .collect()
    }

    #[test]
    fn keywords_keep_the_case_rules_of_each_language() {
        for grammar in &GRAMMARS {
            for word in grammar.words.split_ascii_whitespace() {
                assert!(grammar.keyword(word));
            }
            assert!(!grammar.keyword("sözcük"));
        }
        assert!(grammar(Some("sql")).unwrap().keyword("sElEcT"));
        assert!(!grammar(Some("rs")).unwrap().keyword("LET"));
    }

    #[test]
    fn nothing_is_lost_or_moved_in_any_language() {
        let nasty = [
            "",
            "\n\n",
            "'",
            "\"",
            "\"\\",
            "a'b\"c`d",
            "/* açık",
            "<!-- <a b='",
            "$ ${ $",
            "0..10 1.5e3 0xFF 7.",
            "# şifre: \"ğüşıöç\" // 🙂",
            "diff --git a b\n+ek\n-çık\n@@ -1 +1 @@\n",
            "fn f<'a>(x: &'a str) -> char { 'x' }",
        ];
        for language in GRAMMARS.iter().flat_map(|g| g.names.split(' ')) {
            for source in nasty {
                let marks = scan(source, Some(language)).unwrap();
                let mut at = 0;
                for (range, _) in &marks {
                    assert!(
                        range.start == at && range.end > at,
                        "{language}: {source:?}"
                    );
                    at = range.end;
                    // Cuts only between characters.
                    let _ = &source[range.clone()];
                }
                assert_eq!(at, source.len(), "{language}: {source:?}");
            }
        }
        assert!(scan("x", Some("brainfuck")).is_none());
        assert!(scan("x", None).is_none());
    }

    #[test]
    fn code_shows_its_words_calls_and_texts() {
        let source = "def getir(no: str) -> Kargo:\n    # Boş numara gitmez.\n    raise ValueError(\"Takip gerekli\")\n    n = 3.5";
        assert_eq!(with(source, "python", Role::Word), ["def", "raise"]);
        assert_eq!(
            with(source, "py", Role::Name),
            ["getir", "Kargo", "ValueError"]
        );
        assert_eq!(with(source, "py", Role::Comment), ["# Boş numara gitmez."]);
        assert_eq!(with(source, "py", Role::Text), ["\"Takip gerekli\""]);
        assert_eq!(with(source, "py", Role::Number), ["3.5"]);
        // A docstring is one text over its lines.
        let doc = "\"\"\"İki\nsatır\"\"\"\nx";
        assert_eq!(with(doc, "py", Role::Text), ["\"\"\"İki\nsatır\"\"\""]);
    }

    #[test]
    fn a_text_goes_over_lines_where_the_language_allows_it() {
        let query = "let q = \"\n    select \\\"no\\\"\n\";\nlet n = 1;";
        assert_eq!(
            with(query, "rust", Role::Text),
            ["\"\n    select \\\"no\\\"\n\""]
        );
        assert_eq!(with(query, "rust", Role::Word), ["let", "let"]);
        let raw = "f(r#\"{\"a\":\n \"b\"}\"#, 1)";
        assert_eq!(with(raw, "rs", Role::Text), ["\"{\"a\":\n \"b\"}\"#"]);
        let php = "$q = \"select\n  1\";";
        assert_eq!(with(php, "php", Role::Text), ["\"select\n  1\""]);
        // Elsewhere a text without an end on its line was cut off.
        assert_eq!(with("a = \"x\nif b", "js", Role::Text), ["\"x"]);
        // These quotes close a text that began before the piece.
        let end = "  son\" if a {\nlet b = 1;";
        assert_eq!(with(end, "rust", Role::Word), ["let"]);
        let end = "  son\";\nlet a = 1;\nlet b = \"x\";";
        assert_eq!(with(end, "rust", Role::Word), ["let", "let"]);
    }

    #[test]
    fn many_quotes_that_close_nothing_cost_no_more_than_their_line() {
        let start = std::time::Instant::now();
        for language in ["rust", "js", "py", "yaml", "sh"] {
            let line = format!("'{}\nx = 's'", "\\'".repeat(50_000));
            assert_eq!(with(&line, language, Role::Text), ["'s'"], "{language}");
        }
        // Looking for the end of each one anew takes minutes.
        assert!(start.elapsed().as_secs() < 20);
    }

    #[test]
    fn a_lifetime_is_not_an_open_text() {
        let source = "fn f<'a>(x: &'a str) -> char { let c = 'x'; '\\n' }";
        assert_eq!(with(source, "rust", Role::Text), ["'x'", "'\\n'"]);
        assert_eq!(with("println!(\"{x}\")", "rs", Role::Name), ["println"]);
        assert_eq!(with("a != b", "rs", Role::Name), [""; 0]);
        assert_eq!(with("for i in 0..10 {}", "rs", Role::Number), ["0", "10"]);
    }

    #[test]
    fn addresses_are_not_comments() {
        let source = "fetch(`https://ornek.com/a`) // iste";
        assert_eq!(with(source, "ts", Role::Comment), ["// iste"]);
        let yaml = "adres: http://ornek.com/a # yerel";
        assert_eq!(with(yaml, "yaml", Role::Comment), ["# yerel"]);
        assert_eq!(with(yaml, "yaml", Role::Name), ["adres"]);
    }

    #[test]
    fn a_pattern_for_files_begins_no_comment() {
        let yaml = "packages:\n  - apps/*\n  - \"libs/**\"\nad: ortak";
        assert_eq!(with(yaml, "yaml", Role::Comment), [""; 0]);
        assert_eq!(with(yaml, "yaml", Role::Name), ["packages", "ad"]);
        let npm = "//registry.npmjs.org/:_authToken=x\n; not";
        assert_eq!(with(npm, "conf", Role::Comment), [""; 0]);
        // Data for programs that read comments keeps them.
        let json = "{\"a\": 1, /* bir\niki */ \"b\": 2} // son";
        assert_eq!(
            with(json, "jsonc", Role::Comment),
            ["/* bir\niki */", "// son"]
        );
    }

    #[test]
    fn data_shows_its_keys() {
        let source = "{\"havuz\": {\"boyut\": 8, \"etkin\": true, \"ad\": \"ana\"}}";
        assert_eq!(
            with(source, "json", Role::Name),
            ["\"havuz\"", "\"boyut\"", "\"etkin\"", "\"ad\""]
        );
        assert_eq!(with(source, "json", Role::Text), ["\"ana\""]);
        assert_eq!(with(source, "json", Role::Word), ["true"]);
        assert_eq!(with("[paket]\nad = \"x\"", "toml", Role::Name), ["ad"]);
    }

    #[test]
    fn a_shell_line_shows_what_runs() {
        let source = "$ cd app && cargo test --all | tee $CIKTI # son";
        assert_eq!(with(source, "bash", Role::Name), ["cd", "cargo", "tee"]);
        assert_eq!(with(source, "bash", Role::Number), ["$CIKTI"]);
        assert_eq!(with(source, "bash", Role::Comment), ["$", "# son"]);
        assert_eq!(
            with("RUST_LOG=1 ortak", "sh", Role::Number),
            ["RUST_LOG", "1"]
        );
    }

    #[test]
    fn markup_and_diffs_have_their_own_marks() {
        let page = "<a href=\"x\">Bağ</a><!-- son -->";
        assert_eq!(with(page, "html", Role::Word), ["a", "a"]);
        assert_eq!(with(page, "html", Role::Name), ["href"]);
        assert_eq!(with(page, "html", Role::Comment), ["<!-- son -->"]);
        let patch = "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-eski\n+yeni\n aynı\n";
        assert_eq!(with(patch, "diff", Role::Added), ["+yeni"]);
        assert_eq!(with(patch, "diff", Role::Removed), ["-eski"]);
        assert_eq!(with(patch, "diff", Role::Plain), ["aynı"]);
        assert_eq!(
            with("select a from B", "sql", Role::Word),
            ["select", "from"]
        );
    }

    #[test]
    fn a_fence_gets_a_readable_name() {
        assert_eq!(title(Some("rust,ignore")), "Rust");
        assert_eq!(title(Some("sh")), "Terminal");
        assert_eq!(title(Some("brainfuck")), "brainfuck");
        assert_eq!(title(None), "Kod");
        assert!(scan("let x = 1;", Some("rust,ignore")).is_some());
    }
}
