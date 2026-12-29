//! Finds the formulas in the source of an answer: `$…$`, `$$…$$`, `\(…\)` and `\[…\]`.
//! Markdown knows none of them and would take their signs for its own, so each one is
//! written as code before it is read: one in a sentence with a sign in front that nobody
//! sees, one that stands alone as a block of the language "math". Dollars are money and
//! names of a shell as well. In doubt the text stays as it is.
mod likely;

use crate::markup::{inside, under};
use likely::{alone, in_sentence, own_words, signed};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};
use std::{borrow::Cow, ops::Range};

/// The language of a block that is a formula. Others write it as well.
pub const MATH: &str = "math";
/// The word behind it while the formula is still being written.
pub const HALF: &str = "open";
/// Longer than any row of these that a formula has.
const FENCE: &str = "~~~~~~~~";
/// In front of a formula in a sentence. It has no width, and copying leaves it out.
pub const SIGN: char = crate::prose::JOINER;
/// The longest formula in a sentence, and the longest block.
const LINE: usize = 400;
const BLOCK: usize = 6000;
/// More are not looked for in one text.
const MOST: usize = 2000;

/// A quick look before the text is read.
pub fn may(text: &str) -> bool {
    memchr::memchr(b'$', text.as_bytes()).is_some() || text.contains("\\(") || text.contains("\\[")
}
/// A formula in a sentence, without the signs around it.
pub fn bare(code: &str) -> Option<&str> {
    let code = code.strip_prefix(SIGN)?;
    let within = |open: &str, close: &str| {
        let inner = code.strip_prefix(open)?.strip_suffix(close)?;
        (!inner.is_empty()).then_some(inner)
    };
    within("$$", "$$")
        .or_else(|| within("$", "$"))
        .or_else(|| within("\\(", "\\)"))
        .or_else(|| within("\\[", "\\]"))
}
/// The source as Markdown is to read it.
pub fn written(text: &str) -> Cow<'_, str> {
    if !may(text) {
        return Cow::Borrowed(text);
    }
    let mut seeker = Seeker {
        text,
        closed: closed(text),
        done: String::new(),
        from: 0,
        found: 0,
        known: [(0, false); 4],
    };
    seeker.run();
    if seeker.found == 0 {
        return Cow::Borrowed(text);
    }
    seeker.done.push_str(&text[seeker.from..]);
    Cow::Owned(seeker.done)
}
/// Where a dollar is no beginning: in code, in tags and in addresses.
fn closed(text: &str) -> Vec<Range<usize>> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut all: Vec<Range<usize>> = Vec::new();
    for (event, at) in Parser::new_ext(text, options).into_offset_iter() {
        let at = match event {
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) | Event::Code(_) => at,
            Event::InlineHtml(_) | Event::Html(_) => at,
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) => {
                match link_type {
                    LinkType::Autolink | LinkType::Email => at,
                    // Only its address. The words can have a formula.
                    _ => match text[at.clone()].rfind("](") {
                        Some(n) => at.start + n..at.end,
                        None => continue,
                    },
                }
            }
            _ => continue,
        };
        all.push(at)
    }
    all.sort_by_key(|at| (at.start, at.end));
    all
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Dollar,
    Dollars,
    Round,
    Square,
}
impl Kind {
    fn signs(self) -> (&'static str, &'static str) {
        match self {
            Self::Dollar => ("$", "$"),
            Self::Dollars => ("$$", "$$"),
            Self::Round => ("\\(", "\\)"),
            Self::Square => ("\\[", "\\]"),
        }
    }
}
struct Seeker<'a> {
    text: &'a str,
    closed: Vec<Range<usize>>,
    done: String,
    /// So much of the text is in `done`.
    from: usize,
    found: usize,
    /// For each kind: up to where there is no end of one, and whether an empty line is there.
    known: [(usize, bool); 4],
}
impl<'a> Seeker<'a> {
    fn run(&mut self) {
        let (bytes, mut at) = (self.text.as_bytes(), 0);
        while let Some(n) = memchr::memchr2(b'$', b'\\', &bytes[at..]) {
            at += n;
            if self.found >= MOST {
                return;
            }
            if let Some(end) = self.shut(at) {
                at = end;
                continue;
            }
            let kind = match (bytes[at], bytes.get(at + 1)) {
                // "$", "$$" and "$$$" are signs for how dear something is.
                (b'$', Some(b'$')) if bytes.get(at + 2) == Some(&b'$') => {
                    at += bytes[at..].iter().take_while(|b| **b == b'$').count();
                    continue;
                }
                (b'$', Some(b'$')) => Kind::Dollars,
                (b'$', _) => Kind::Dollar,
                (_, Some(b'(')) => Kind::Round,
                (_, Some(b'[')) => Kind::Square,
                // Something that is escaped.
                _ => {
                    at += 1 + self.text[at + 1..].chars().next().map_or(0, char::len_utf8);
                    continue;
                }
            };
            at = match self.formula(kind, at) {
                Some(end) => end,
                None => at + kind.signs().0.len(),
            }
        }
    }
    /// The end of the code or the address that this place is in.
    fn shut(&self, at: usize) -> Option<usize> {
        let next = self.closed.partition_point(|range| range.start <= at);
        // An inner one can end before the one around it.
        let around = self.closed[..next].iter().rev().take(4);
        around.map(|range| range.end).max().filter(|end| *end > at)
    }
    /// Where the sign stands that ends it, in the same paragraph.
    fn end(&mut self, kind: Kind, from: usize) -> Option<usize> {
        let close = kind.signs().1.as_bytes();
        let most = match kind {
            Kind::Dollar | Kind::Round => LINE,
            Kind::Dollars | Kind::Square => BLOCK,
        };
        let bytes = self.text.as_bytes();
        // What an earlier look has passed need not be read again.
        let (known, over) = self.known[kind as usize];
        if from < known && over {
            return None;
        }
        let mut at = from.max(known);
        while at < bytes.len() && at - from <= most {
            if bytes[at..].starts_with(close) {
                return Some(at);
            }
            match bytes[at] {
                b'\\' => at += 2,
                b'\n' if kind == Kind::Dollar || blank(&self.text[at + 1..]) => {
                    self.known[kind as usize] = (at + 1, true);
                    return None;
                }
                _ => at += 1,
            }
        }
        self.known[kind as usize] = (at, false);
        None
    }
    /// Writes the formula that begins here, and gives its end. None when it is none.
    fn formula(&mut self, kind: Kind, at: usize) -> Option<usize> {
        let (open, close) = kind.signs();
        let from = at + open.len();
        let line = self.text[..at].rfind('\n').map_or(0, |n| n + 1);
        let whole = self.text[line..].lines().next().unwrap_or_default();
        let lead = whole.len() - inside(whole).len();
        let first = at == line + lead;
        let inner = inside(whole);
        let small = inner.starts_with('|') || inner.starts_with('#');
        let Some(end) = self.end(kind, from) else {
            return self.half(kind, first && !small, at, line + lead);
        };
        let (tex, after) = (&self.text[from..end], end + close.len());
        if kind == Kind::Dollars && self.text[after..].starts_with('$') || fenced(tex) {
            return None;
        }
        // It cannot have a part of some code in it.
        let next = self.closed.partition_point(|range| range.start < after);
        if next > 0 && self.closed[next - 1].end > at {
            return None;
        }
        let rest = self.text[after..]
            .lines()
            .next()
            .unwrap_or_default()
            .trim_end();
        let dots = rest.len() < 3 && rest.chars().all(|c| ".,;:!".contains(c));
        let block = matches!(kind, Kind::Dollars | Kind::Square);
        if block && !small && first && dots && alone(tex, kind == Kind::Square) {
            self.block(at, line + lead, tex, rest);
            return Some(after + rest.len());
        }
        if kind == Kind::Square && !signed(tex) {
            return None;
        }
        let near = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let before = self.text[..at].chars().next_back();
        let round = matches!(kind, Kind::Round | Kind::Square);
        if round && (before.is_some_and(called) || noted(tex)) {
            return None;
        }
        let next = self.text[after..].chars().next();
        if !in_sentence(tex, kind == Kind::Dollar, near(before), next) {
            return None;
        }
        if block && !small {
            self.block(at, line + lead, tex, "");
            return Some(after);
        }
        if tex.contains(['`', '\n']) {
            return None;
        }
        self.copy(at);
        self.found += 1;
        self.done.push('`');
        self.done.push(SIGN);
        self.done.push_str(&self.text[at..after]);
        self.done.push('`');
        self.from = after;
        Some(after)
    }
    fn copy(&mut self, to: usize) {
        self.done.push_str(&self.text[self.from..to])
    }
    /// A block whose end has not come yet is code already, so that its signs are not taken
    /// for those of Markdown while it is written.
    fn half(&mut self, kind: Kind, first: bool, at: usize, inner: usize) -> Option<usize> {
        let block = matches!(kind, Kind::Dollars | Kind::Square) && first;
        if !block || self.text.len() - at > BLOCK {
            return None;
        }
        let rest = &self.text[at + 2..];
        let goes_on = rest.trim_start_matches([' ', '\r']).starts_with('\n');
        let ends = rest.trim().is_empty() || rest.trim_end().contains("\n\n");
        if !goes_on || ends || own_words(rest) || fenced(rest) {
            return None;
        }
        self.copy(at);
        self.found += 1;
        self.fence(inner, rest.trim_matches(['\n', '\r', ' ']), true);
        self.from = self.text.len();
        Some(self.text.len())
    }
    /// Begins a block of code, in the list or the quotation that this line is in.
    fn fence(&mut self, inner: usize, tex: &str, half: bool) {
        let lead = under(self.text, inner);
        let quoted = lead.contains('>');
        self.done.push_str(FENCE);
        self.done.push_str(MATH);
        if half {
            self.done.push(' ');
            self.done.push_str(HALF)
        }
        for line in tex.lines() {
            let sign = |c: char| c == ' ' || c == '\t' || quoted && c == '>';
            let line = line.trim_start_matches(sign).trim_end();
            // The last line of a quotation can have nothing but its sign.
            if !line.is_empty() {
                self.done.push('\n');
                self.done.push_str(&lead);
                self.done.push_str(line)
            }
        }
    }
    fn block(&mut self, at: usize, inner: usize, tex: &str, dots: &str) {
        let lead = under(self.text, inner);
        self.copy(at);
        self.found += 1;
        if at != inner {
            self.done.push('\n');
            self.done.push_str(&lead)
        }
        self.fence(inner, &[tex.trim(), dots].concat(), false);
        self.done.push('\n');
        self.done.push_str(&lead);
        self.done.push_str(FENCE);
        self.from = at + tex.len() + 4 + dots.len();
        // The sentence goes on below it.
        let rest = &self.text[self.from..];
        let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if !rest[gap..].is_empty() && !rest[gap..].starts_with(['\n', '\r']) {
            self.from += gap;
            self.done.push('\n');
            self.done.push_str(&lead)
        }
    }
}
/// Whether the first line of the text is empty, also inside a quotation.
fn blank(text: &str) -> bool {
    let line = text.lines().next().unwrap_or_default();
    line.trim_matches([' ', '\t', '>', '\r']).is_empty() && !text.is_empty()
}

/// A line in it would close the block that it is written as.
fn fenced(tex: &str) -> bool {
    tex.contains("~~~") && tex.lines().any(|line| inside(line).starts_with("~~~"))
}
/// "dp\[i+1\]" is a place in a list, and "f\(x\)" a call. Scripts without blanks between
/// words have formulas right behind a word.
fn called(before: char) -> bool {
    before.is_alphanumeric() && before < '\u{2e80}'
}
/// "\[^1\]" leads to a footnote.
fn noted(tex: &str) -> bool {
    let number = tex.trim().strip_prefix('^');
    number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}
#[cfg(test)]
mod tests;
