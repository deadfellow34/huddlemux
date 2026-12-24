//! The marks of Markdown inside a line, and the signs at its beginning.
use super::Lines;
use crate::paint::*;

/// Signs around words and what they stand for, the longest first.
const MARKS: [(&str, &str); 6] = [
    ("***", BOTH),
    ("**", BOLD),
    ("__", BOLD),
    ("~~", STRUCK),
    ("*", ITALIC),
    ("_", ITALIC),
];
/// An answer cannot nest its marks deeper than the stack allows.
const DEPTH: usize = 8;
/// So far the end of a link is looked for.
const LINK: usize = 1024;
/// So many brackets of a line may turn out to be no link.
const BRACKETS: usize = 200;

/// A letter right before a sign, except in scripts that put no space between words.
fn letter(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() && cells(c) == 1)
}
/// The words after an opening sign. "2 * 3", "a_b" and "*.rs" have none.
fn opened<'a>(s: &'a str, before: Option<char>, mark: &str) -> Option<&'a str> {
    let sign = mark.chars().next()?;
    let body = s.strip_prefix(mark)?;
    let first = body.chars().next()?;
    let glob = mark == "*" && (first == '.' || before == Some('/')) || body.starts_with("/*");
    let emoji = matches!(first, '\u{fe0f}' | '\u{20e3}');
    let edge = !letter(before) && before != Some('\\');
    (edge && !glob && !emoji && first != sign && !first.is_whitespace()).then_some(body)
}
/// Whether a sign between these words can close a mark.
fn closes(sign: char, body: &str, rest: &str) -> bool {
    let mut after = rest.chars();
    let next = after.next();
    // "__init__.py" and "*_a.txt" go on after the sign.
    let name = next == Some('.') && letter(after.next());
    let joined = sign == '_' && (letter(next) || next == Some('('));
    !name && !joined && !body.ends_with(|c: char| c.is_whitespace() || matches!(c, '/' | '\\'))
}
/// How many bytes the same sign takes at the start of `s`.
fn run(s: &str, sign: char) -> usize {
    s.len() - s.trim_start_matches(sign).len()
}
/// A piece of code at the start of `s`, and what follows it.
fn span(s: &str) -> Option<(&str, &str)> {
    let size = run(s, '`');
    let body = &s[size..];
    let mut at = 0;
    while let Some(i) = body[at..].find('`') {
        at += i;
        let run = run(&body[at..], '`');
        if run == size {
            let code = &body[..at];
            let bare = code.strip_prefix(' ').and_then(|c| c.strip_suffix(' '));
            let code = bare.filter(|c| !c.trim().is_empty()).unwrap_or(code);
            return Some((code, &body[at + run..]));
        }
        at += run
    }
    None
}
/// The words up to the sign that closes a mark, and what follows it.
fn between<'a>(body: &'a str, mark: &str) -> Option<(&'a str, &'a str)> {
    let sign = mark.chars().next()?;
    let mut at = 0;
    while let Some(c) = body[at..].chars().next() {
        let s = &body[at..];
        if c == '`' {
            at = span(s).map_or(at + run(s, c), |(_, rest)| body.len() - rest.len());
            continue;
        }
        if c != sign {
            at += c.len_utf8();
            continue;
        }
        let run = run(s, sign);
        // In "**a *b***" the last sign closes two marks.
        let inner = 3usize.saturating_sub(mark.len());
        let both = run == 3 && inner > 0 && sign != '~' && body[..at].contains(&s[..inner]);
        let end = at + if both { inner } else { 0 };
        if (run == mark.len() || both) && closes(sign, &body[..at], &s[run..]) {
            return Some((&body[..end], &s[run..]));
        }
        at += run
    }
    None
}
/// Where the bracket ends that `s` begins with.
fn bracket(s: &str, open: char, close: char) -> Option<(&str, &str)> {
    let mut deep = 0usize;
    for (i, c) in s.char_indices().take(LINK) {
        if c == open {
            deep += 1
        } else if c == close {
            deep = deep.checked_sub(1)?;
            if deep == 0 {
                return Some((&s[open.len_utf8()..i], &s[i + close.len_utf8()..]));
            }
        } else if deep == 0 {
            return None;
        }
    }
    None
}
/// A heading keeps its colour, and the styles of nested marks add up.
fn over(base: &str, style: &str) -> String {
    let cut = |s: &str| match s.strip_suffix(";9") {
        Some(s) => (s.to_owned(), true),
        None if s == STRUCK => (String::new(), true),
        None => (s.to_owned(), false),
    };
    let ((base, a), (style, b)) = (cut(base), cut(style));
    let main = match (base.as_str(), style.as_str()) {
        (base, "") => base,
        (SKY, BOLD | ITALIC | BOTH) => SKY,
        (BOLD, ITALIC) | (ITALIC, BOLD) | (BOTH, BOLD | ITALIC) => BOTH,
        (_, style) => style,
    };
    match (main, a || b) {
        ("" | BODY, true) => STRUCK.into(),
        (main, true) => format!("{main};{STRUCK}"),
        (main, false) => main.into(),
    }
}

/// Hands each piece of a line to `put` with its style. Returns the first mark
/// that nothing closes.
fn walk(
    text: &str,
    base: &str,
    depth: usize,
    put: &mut dyn FnMut(&str, &str),
) -> Option<&'static str> {
    let mut s = text;
    let mut open = None;
    // A sign that nothing closes from here on is not looked for again.
    let mut gone = [false; MARKS.len()];
    let mut brackets = 0;
    while let Some(c) = s.chars().next() {
        let before = text[..text.len() - s.len()].chars().next_back();
        if c == '`' {
            if let Some((code, rest)) = span(s) {
                put(&over(base, MINT), code);
                s = rest;
                continue;
            }
            open = open.or(Some("`"));
        }
        let found = MARKS
            .iter()
            .zip(&mut gone)
            .find_map(|((mark, style), gone)| {
                let body = opened(s, before, mark).filter(|_| !*gone && depth < DEPTH)?;
                let found = between(body, mark);
                if found.is_none() {
                    *gone = true;
                    open = open.or(Some(*mark))
                }
                found.map(|(body, rest)| (over(base, style), body, rest))
            });
        if let Some((style, body, rest)) = found {
            walk(body, &style, depth + 1, put);
            s = rest;
            continue;
        }
        brackets += usize::from(c == '[');
        if c == '['
            && depth < DEPTH
            && brackets < BRACKETS
            && let Some((title, rest)) = bracket(s, '[', ']')
            && let Some((url, rest)) = bracket(rest, '(', ')')
        {
            walk(title, &over(base, SKY), depth + 1, put);
            if title.trim_matches('`') != url {
                put(&over(base, DIM), &format!(" ({url})"))
            }
            s = rest;
            continue;
        }
        // Signs that stand for nothing stay together, so half of them is not tried again.
        let own = if matches!(c, '*' | '_' | '~' | '`') {
            run(s, c)
        } else {
            c.len_utf8()
        };
        let next = s[own..]
            .find(['`', '*', '_', '~', '['])
            .map_or(s.len(), |i| own + i);
        put(base, &s[..next]);
        s = &s[next..];
    }
    open
}
pub(super) fn inline(text: &str, base: &str, out: &mut Lines) {
    walk(text, base, 0, &mut |color, s| out.add(color, s));
}
/// The first mark that the text opens and does not close.
pub(super) fn unclosed(text: &str) -> Option<&'static str> {
    walk(text, BODY, 0, &mut |_, _| ())
}
/// Text that is still arriving, with its bold words and its code closed, so that
/// they have their colour before the closing sign is there.
pub(super) fn closed(text: &str) -> String {
    let words = text.trim_end_matches(['*', '`', '~']);
    let mark = unclosed(text);
    if words.len() < text.len() && (words.is_empty() || words.ends_with(' ')) {
        return words.into();
    }
    match mark {
        Some(mark @ ("***" | "**" | "`")) if !words.trim_end().is_empty() => {
            format!("{}{mark}", words.trim_end())
        }
        _ => text.into(),
    }
}

/// How deep an item of a list stands, its sign and its words.
pub(super) fn item(s: &str) -> Option<(usize, &str, &str)> {
    let words = s.trim_start();
    let deep = s.len() - words.len();
    if let Some(rest) = ["- ", "* ", "+ "]
        .iter()
        .find_map(|m| words.strip_prefix(m))
    {
        return Some((deep, "• ", rest.trim_start()));
    }
    let n = words.find(|c: char| !c.is_ascii_digit())?;
    let rest = words[n..].strip_prefix(['.', ')'])?.strip_prefix(' ')?;
    (1..=3)
        .contains(&n)
        .then(|| (deep, &words[..=n], rest.trim_start()))
}
/// A line across: three or more equal signs and nothing else.
pub(super) fn ruled(s: &str) -> bool {
    let signs = s.chars().filter(|c| *c != ' ');
    ['-', '*', '_']
        .iter()
        .any(|m| signs.clone().count() >= 3 && signs.clone().all(|c| c == *m))
}
pub(super) fn heading(s: &str) -> Option<&str> {
    let (hash, words) = s.split_once(' ')?;
    ((1..=6).contains(&hash.len()) && hash.chars().all(|c| c == '#')).then_some(words)
}
/// The bars of a quote, and its words.
pub(super) fn quoted(mut s: &str) -> (usize, &str) {
    let mut bars = 0;
    while let Some(rest) = s.trim_start().strip_prefix('>')
        && (bars > 0 || !s.starts_with("    "))
        && (rest.is_empty() || rest.starts_with([' ', '>']))
        && bars < 4
    {
        s = rest.strip_prefix(' ').unwrap_or(rest);
        bars += 1
    }
    (bars, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(s: &str, base: &str) -> String {
        let mut out = String::new();
        let mut last = (String::new(), String::new());
        let mut put = |color: &str, text: &str| {
            if last.0 == color {
                last.1.push_str(text);
                return;
            }
            let (color, text) = std::mem::replace(&mut last, (color.into(), text.into()));
            let name = match color.as_str() {
                BODY | "" => return out.push_str(&text),
                MINT => "kod",
                SKY => "mavi",
                DIM => "gri",
                other => other,
            };
            out.push_str(&format!("<{name}>{text}</>"))
        };
        walk(s, base, 0, &mut put);
        put("son", "");
        out
    }
    #[test]
    fn marks_nest_and_other_signs_stay() {
        for (s, want) in [
            (
                "Bu *eğik* ve _eğik_ söz.",
                "Bu <3>eğik</> ve <3>eğik</> söz.",
            ),
            ("**kalın** ve __kalın__", "<1>kalın</> ve <1>kalın</>"),
            ("***ikisi*** de", "<1;3>ikisi</> de"),
            ("**`kod` kalında**", "<kod>kod</><1> kalında</>"),
            ("**kalın *eğik***!", "<1>kalın </><1;3>eğik</>!"),
            (
                "*eğik ve **kalın** söz*",
                "<3>eğik ve </><1;3>kalın</><3> söz</>",
            ),
            ("~~silik~~ ~ev ~5", "<9>silik</> ~ev ~5"),
            ("~~a **b**~~", "<9>a </><1;9>b</>"),
            ("**dosya**yı", "<1>dosya</>yı"),
            ("**/model** ve **.env**", "<1>/model</> ve <1>.env</>"),
            ("``a`b`` ve `**x**`", "<kod>a`b</> ve <kod>**x**</>"),
            (
                "**[ad](https://a.b/c_(d))** son",
                "<mavi>ad</><gri> (https://a.b/c_(d))</> son",
            ),
            (
                "[`a.rs`](a.rs) ve dizi[1] (x)",
                "<kod>a.rs</> ve dizi[1] (x)",
            ),
        ] {
            assert_eq!(show(s, BODY), want)
        }
        for s in [
            "snake_case_adı ve __init__.py",
            "2 * 3 * 4, 2*3*4 ve 2**3**4",
            "*.rs, lib/*.rs ve src/**/*.rs, a/**/b",
            "log_*.txt|test_*.txt",
            "https://a.b/c_d_e?x=1*2*3",
            "C:\\*a* yarım **kalın ve `kod",
            "**** ** * []",
        ] {
            assert_eq!(show(s, BODY), s)
        }
        assert_eq!(
            show("Ad **kalın** `kod`", SKY),
            "<mavi>Ad kalın </><kod>kod</>"
        );
    }
    #[test]
    fn no_line_loses_a_letter_or_takes_long() {
        let signs = [
            '*', '_', '`', '~', '[', ']', '(', ')', ' ', 'a', 'ğ', '界', '>',
        ];
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let letters = |s: &str| s.replace(|c: char| !c.is_alphanumeric(), "");
        for _ in 0..20_000 {
            let s: String = (0..next(16)).map(|_| signs[next(signs.len())]).collect();
            let mut kept = String::new();
            walk(&s, BODY, 0, &mut |_, t| kept.push_str(t));
            // A link whose address is its title stands once.
            if !s.contains("](") {
                assert_eq!(letters(&kept), letters(&s), "{s:?}")
            }
        }
        let start = std::time::Instant::now();
        for s in ["*a ", "**a _b ", "*_", "[", "`a``b", "~~a **b *c ", "**a"] {
            unclosed(&s.repeat(8192 / s.len()));
        }
        assert!(start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
    }
    #[test]
    fn arriving_words_have_their_style_early() {
        for (s, want) in [
            ("bu **kal", "bu **kal**"),
            ("bu **kalın*", "bu **kalın**"),
            ("bu **", "bu "),
            ("`a b", "`a b`"),
            ("**a** ve *.rs", "**a** ve *.rs"),
            ("**bitti**", "**bitti**"),
        ] {
            assert_eq!(closed(s), want)
        }
    }
    #[test]
    fn signs_at_the_beginning() {
        assert_eq!(item("    - a"), Some((4, "• ", "a")));
        assert_eq!(item("  12) f"), Some((2, "12)", "f")));
        for s in ["2026. yıl", "3.5 kat", "-x", "a - b"] {
            assert_eq!(item(s), None)
        }
        assert!(["---", "***", "- - -"].into_iter().all(ruled));
        assert!(!["--", "-- x", "", "-*-"].into_iter().any(ruled));
        assert_eq!(quoted("> > a"), (2, "a"));
        assert_eq!(quoted(">5 kat"), (0, ">5 kat"));
    }
}
