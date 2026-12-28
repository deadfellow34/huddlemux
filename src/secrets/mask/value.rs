//! What stands behind the name of a password or a key.
use super::{
    boundary,
    look::{chain, count, expression, fold, hidden, key, made, path, rules, setting, stand_in},
    named::{Sort, is_secret, sort},
    run,
};
use std::ops::Range;

pub(super) struct Value<'a> {
    text: &'a str,
    name: &'a str,
    sort: Sort,
    /// The place of the sign.
    sign: usize,
}
impl<'a> Value<'a> {
    pub(super) fn new(text: &'a str, name: &'a str, sort: Sort, sign: usize) -> Self {
        Self {
            text,
            name,
            sort,
            sign,
        }
    }
    fn signed(&self, sign: char) -> bool {
        self.text[self.sign..].starts_with(sign)
    }
    /// Where the value stands in the rest of the line, if it is one to hide.
    pub(super) fn after(&self, rest: Range<usize>) -> Option<Range<usize>> {
        let line = &self.text[..rest.end];
        let blank = |c: char| c == ' ' || c == '\t';
        let mut from = run(line, rest.start, blank);
        let tight = from == rest.start;
        // The end of bold words: "**Şifre:** …".
        for _ in 0..2 {
            from += usize::from(line[from..].starts_with('*'));
        }
        from = run(line, from, blank);
        if hidden(&line[from..]) {
            None
        } else if from == rest.end {
            self.below(rest.end)
        } else if self.sort == Sort::Header {
            self.header(from..rest.end)
        } else {
            let bare = || self.bare(from..rest.end, tight);
            self.quoted(from..rest.end).unwrap_or_else(bare)
        }
    }
    /// `Authorization: Bearer …` and `Cookie: a=…; b=…`, up to the quote around them.
    fn header(&self, rest: Range<usize>) -> Option<Range<usize>> {
        const WAYS: [&str; 5] = ["bearer", "basic", "token", "digest", "apikey"];
        /// What a cookie may do is no secret.
        const RIGHTS: [&str; 6] = [
            "samesite", "secure", "httponly", "path", "domain", "max-age",
        ];
        let quote = |c: char| "\"'`\\".contains(c);
        let line = &self.text[..rest.end];
        let start = run(line, rest.start, quote);
        let end = run(line, start, |c| !quote(c));
        let all = &self.text[start..end];
        let way = all
            .split(' ')
            .next()
            .filter(|way| WAYS.contains(&fold(way).as_str()));
        let from = start + way.map_or(0, |way| (way.len() + 1).min(all.len()));
        let value = self.text[from..end].trim();
        if stand_in(value) || hidden(value) || is_secret(value) {
            return None;
        }
        let first = value.split_whitespace().next()?;
        let pair = first.split_once('=').map(|(name, _)| fold(name));
        let right = pair
            .as_ref()
            .is_some_and(|name| RIGHTS.contains(&name.as_str()));
        let one = way.is_some() && value == first && !expression(first, is_secret);
        (!right && (one || pair.is_some() || made(first, 8))).then_some(from..end)
    }
    /// None if there are no quotes at all.
    fn quoted(&self, rest: Range<usize>) -> Option<Option<Range<usize>>> {
        let at = rest.start + usize::from(self.text[rest.start..].starts_with('\\'));
        let open = self.text[at..rest.end].chars().next()?;
        let close = match open {
            '"' | '\'' | '`' => open,
            '“' => '”',
            '‘' => '’',
            '«' => '»',
            _ => return None,
        };
        let start = at + open.len_utf8();
        let end = self.text[start..rest.end]
            .find(close)
            .map_or(rest.end, |n| start + n);
        let inner = self.text[start..end].trim_end_matches('\\');
        let words = inner.split_whitespace().count();
        let looks = words == 1 && made(inner, 6) && !count(inner);
        let code = open == '`' && (expression(inner, is_secret) || path(inner));
        let label = |word| sort(word, "").is_some();
        let hides = match self.sort {
            _ if stand_in(inner) || hidden(inner) || is_secret(inner) || code => false,
            _ if self.signed('|') => looks,
            // A label of a form is no password.
            Sort::Word => words < 2 || !rules(inner) && !inner.split(' ').any(label),
            Sort::Token | Sort::Header if open == '`' => looks,
            Sort::Token | Sort::Header => words == 1 && !count(inner),
            Sort::Maybe => key(inner),
        };
        Some(hides.then(|| start..start + inner.len()))
    }
    fn bare(&self, rest: Range<usize>, tight: bool) -> Option<Range<usize>> {
        /// So much of a value tells what it is. A line of nothing but names would take a look
        /// at all the others for each of them.
        const ENOUGH: usize = 1024;
        let text = &self.text[..rest.end];
        let inner = |c: char| !c.is_whitespace() && c != '"' && c != '`';
        let near = boundary(text, rest.start + ENOUGH);
        let raw = run(&text[..near], rest.start, inner);
        let whole = &text[rest.start..raw];
        let end = rest.start + ending(whole);
        let value = &text[rest.start..end];
        if self.sort == Sort::Maybe && !self.signed('|') && !key(value) {
            return None;
        }
        // `Option<String>` and `<password>` are no values.
        if text[end..].starts_with('<') || self.other(value, whole, tight) {
            return None;
        }
        let looks = made(value, 4) && !path(value);
        match self.sort {
            _ if self.signed('|') => looks && !count(value),
            Sort::Word if tight || looks => true,
            Sort::Word => return self.clause(rest),
            Sort::Token | Sort::Header if count(value) => false,
            Sort::Token | Sort::Header => tight && self.signed('=') || looks && value.len() >= 6,
            Sort::Maybe => true,
        }
        .then(|| {
            // It goes on behind what was looked at.
            let more = raw == near && near < rest.end;
            let all = || rest.start + ending(&text[rest.start..run(text, near, inner)]);
            rest.start..if more { all() } else { end }
        })
    }
    /// Whether something else than a value stands here, with all that is glued to it.
    fn other(&self, value: &str, whole: &str, tight: bool) -> bool {
        // "Parola: password=…" gets its own turn.
        let pair = value
            .split_once(['=', ':'])
            .is_some_and(|(name, _)| is_secret(name));
        // `[type=password]:focus`
        let style = tight && self.signed(':') && self.text[..self.sign].ends_with([']', ')']);
        pair || style
            || stand_in(value)
            || expression(whole, is_secret)
            || chain(value)
            || fold(value) == fold(self.name)
    }
    /// The few plain words that are a whole statement: "Şifre: kelebek". A longer one tells
    /// something about passwords.
    fn clause(&self, rest: Range<usize>) -> Option<Range<usize>> {
        let text = &self.text[rest.clone()];
        let ends = |(i, c): &(usize, char)| {
            ".,;!?".contains(*c) && !text[i + 1..].starts_with(|c: char| !c.is_whitespace())
        };
        let end = text
            .char_indices()
            .find(ends)
            .map_or(text.len(), |(i, _)| i);
        let words = text[..end].trim_end_matches([' ', ')', '*', '|', '}', ']']);
        // `password = input;` takes it from a variable.
        let code = self.signed('=') && (text.ends_with(';') || words.contains('.'));
        let few = words.split_whitespace().count() <= 4;
        (few && !code && !rules(words) && !is_secret(words))
            .then_some(rest.start..rest.start + words.len())
    }

    /// The line below `end` that has words, if it is only one, and where it stands.
    fn next(&self, end: usize) -> Option<Range<usize>> {
        let mut at = end;
        for _ in 0..3 {
            let start = at + self.text[at..].find('\n')? + 1;
            let line = self.text[start..].lines().next().unwrap_or_default();
            at = start + line.len();
            if line.trim().is_empty() || line.trim_start().starts_with("```") {
                continue;
            }
            let word = line.trim_matches(|c: char| c.is_whitespace() || "`\"'".contains(c));
            let from = start + line.find(word)?;
            let open = word.is_empty() || word.ends_with([':', '{', '(', ',']);
            let shown = stand_in(word) || word.starts_with(super::MARK) || is_secret(word);
            let shown = shown || self.signed('=') && setting(word);
            let one = !word.contains(char::is_whitespace) && !expression(word, is_secret);
            return (one && !open && !shown).then(|| from..from + word.len());
        }
        None
    }
    /// A value on a line of its own, also in a block of code. A name may stand above it.
    fn below(&self, end: usize) -> Option<Range<usize>> {
        let first = self.next(end)?;
        let word = &self.text[first.clone()];
        let plain = |word: &str| word.chars().all(char::is_alphanumeric);
        let hides = match self.sort {
            Sort::Word => made(word, 4) || plain(word),
            Sort::Token | Sort::Header => made(word, 6) && !count(word) && !path(word),
            Sort::Maybe => key(word),
        };
        let second = self.next(first.end).filter(|second| {
            let between = &self.text[first.end..second.start];
            self.sort == Sort::Word && between.matches('\n').count() == 1 && !made(word, 4)
        });
        hides.then(|| first.start..second.map_or(first.end, |second| second.end))
    }
    /// The same below a name without a sign. Plain words can be the text under a title.
    pub(super) fn copied(&self, end: usize) -> Option<Range<usize>> {
        let spot = self.next(end)?;
        let word = &self.text[spot.clone()];
        let hides = match self.sort {
            Sort::Word | Sort::Token => made(word, 6) && !count(word) && !path(word),
            Sort::Header | Sort::Maybe => key(word),
        };
        hides.then_some(spot)
    }
}
/// Where a value without quotes ends: before the next name, and before the end of a sentence.
fn ending(whole: &str) -> usize {
    let named = |rest: &str| {
        let rest = rest.trim_start_matches(['"', '\'', ' ']);
        let end = run(rest, 0, |c| c.is_alphanumeric() || "_-. ".contains(c));
        end > 0 && rest[end..].starts_with(['=', ':', '"', '\''])
    };
    let next = |(i, c): &(usize, char)| {
        *c == '<' || "&;,".contains(*c) && named(&whole[i + c.len_utf8()..])
    };
    let cut = whole
        .char_indices()
        .find(next)
        .map_or(whole.len(), |(i, _)| i);
    let signs = ['.', ',', ';', ':', ')', ']', '}', '*', '\'', '|', '\\'];
    whole[..cut].trim_end_matches(signs).len()
}
