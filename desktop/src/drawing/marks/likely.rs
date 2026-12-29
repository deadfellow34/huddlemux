//! Whether what stands between two signs is a formula, or money, or something of a shell.

/// Names that are written as they are, longer than two letters.
const NAMES: [&str; 20] = [
    "sin", "cos", "tan", "cot", "log", "exp", "lim", "max", "min", "sup", "inf", "mod", "det",
    "dim", "gcd", "ker", "deg", "var", "cov", "arg",
];
/// Whether every bracket has its other one. "[0, 1)" has as well.
fn paired(tex: &str) -> bool {
    let (mut braces, mut round, mut last) = (0i32, 0i32, ' ');
    for c in tex.chars() {
        // An escaped brace is only a sign.
        if last != '\\' {
            match c {
                '{' => braces += 1,
                '}' => braces -= 1,
                _ => {}
            }
        }
        match c {
            '(' | '[' => round += 1,
            ')' | ']' => round -= 1,
            _ => {}
        }
        if braces < 0 {
            return false;
        }
        last = if last == '\\' && c == '\\' { ' ' } else { c }
    }
    braces == 0 && (round == 0 || tex.contains("\\left") || tex.contains("\\right"))
}
/// The text without its commands, and without words that are marked as such.
fn stripped(tex: &str) -> String {
    let mut left = String::with_capacity(tex.len());
    let mut rest = tex;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        let named = match c {
            '\\' => {
                let len = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
                let name = &rest[..len];
                let skip = rest.chars().next().map_or(0, char::len_utf8);
                rest = &rest[len.max(skip)..];
                name.starts_with("text")
                    || name.starts_with("math")
                    || name == "operatorname"
                    || name == "begin"
                    || name == "end"
            }
            '_' | '^' => true,
            _ => {
                left.push(c);
                continue;
            }
        };
        left.push(' ');
        if named && let Some(inner) = rest.strip_prefix('{') {
            rest = inner.find('}').map_or("", |n| &inner[n + 1..])
        }
    }
    left
}
/// Whether it has words of a language, which a formula only has with a sign for them.
fn worded(tex: &str) -> bool {
    let text = stripped(tex);
    let money = tex.trim_start().starts_with(|c: char| c.is_ascii_digit());
    let mut from = 0;
    while let Some(n) = text[from..].find(char::is_alphabetic) {
        let start = from + n;
        let run = &text[start..];
        let run = &run[..run.find(|c: char| !c.is_alphabetic()).unwrap_or(run.len())];
        from = start + run.len();
        let greek = |c: char| ('Α'..='ω').contains(&c);
        if run.chars().any(|c| !c.is_ascii() && !greek(c)) {
            return true;
        }
        let before = text[..start].chars().next_back();
        let after = text[from..].chars().next();
        let blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let word = match run.chars().count() {
            0 | 1 => false,
            // "dx", and "TL" in "10 TL".
            2 if run.starts_with('d') => false,
            2 => blank(before) && blank(after) || money && !before.is_some_and(|c| c.is_numeric()),
            _ => !NAMES.contains(&run),
        };
        if word {
            return true;
        }
    }
    false
}
fn commanded(tex: &str) -> bool {
    let mut parts = tex.split('\\').skip(1);
    parts.any(|part| part.starts_with(|c: char| c.is_ascii_alphabetic()))
}
/// Signs that prose and money seldom have.
pub fn signed(tex: &str) -> bool {
    commanded(tex) || tex.contains(['^', '_', '=', '<', '>', '+', '≤', '≥', '→', '≈'])
}
/// A line of a program between two signs on lines of their own, as in SQL.
pub(super) fn own_words(tex: &str) -> bool {
    !commanded(tex) && worded(tex) && (tex.contains(';') || !signed(tex))
}
/// One that stands on lines of its own. Brackets are escaped for other reasons as well:
/// "\[1\]" is the number of a source.
pub(super) fn alone(tex: &str, brackets: bool) -> bool {
    let text = tex.trim();
    let some = text.contains(|c: char| c.is_alphanumeric() || c == '\\');
    let sure = !brackets || signed(text);
    some && sure && paired(text) && !own_words(text)
}
/// One in a sentence. `strict` is for a single dollar. `near`: a letter or a number stands
/// right before it. `next` is what follows.
pub(super) fn in_sentence(tex: &str, strict: bool, near: bool, next: Option<char>) -> bool {
    let text = tex.trim();
    if strict {
        // "^(a|b)$|^(c|d)$": what stands between two ends of a pattern.
        if text.starts_with('|') && !(text.len() > 1 && text.ends_with('|')) {
            return false;
        }
        let edges = tex.len() == text.len();
        let follows = next.is_some_and(|c| c.is_alphanumeric() || "({$_".contains(c));
        if !edges || near || follows {
            return false;
        }
    }
    let some = text.contains(|c: char| c.is_alphanumeric()) || commanded(text);
    let shell = text.contains(['"', ';', '@', '#', '?', '`'])
        || text.contains(['&', '%']) && !text.contains(['\\']);
    // "5+" of "$5+$3", and "a*" of "**$5**".
    let cut = text.ends_with([
        '+', '-', '*', '/', '=', '<', '>', ',', ':', '.', '_', '^', '|',
    ]) && !(text.ends_with('|') && text.starts_with('|') && text.len() > 1)
        && !text.ends_with("^*")
        || text.starts_with(['*', '/', ',', '.', ':']);
    if !some || shell || cut || !paired(text) || worded(text) {
        return false;
    }
    let letters = text.contains(|c: char| c.is_alphabetic());
    let blanks = text.contains(char::is_whitespace);
    // "$5, 6$" is no list of numbers for certain.
    signed(text) || !blanks || letters && text.contains([',', '-', '*', '/', '|', '('])
}
