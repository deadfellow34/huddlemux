//! Looks for the end of a quote, a `$(` or a text in a command line.
use super::{Doubts, Way};
use std::ops::Range;

/// So many quotes and `$(` within each other are looked at.
const NESTED: usize = 16;
/// So long is a `${x:-y}` whose end is looked for.
const NAME: usize = 256;
/// So many signs may be looked at for each one of the text, and so many more.
const EACH: usize = 8;
const MORE: usize = 400_000;

/// The end of a text for a program, as it stands behind `<<`.
pub(super) struct Doc {
    pub name: Vec<char>,
    /// Where the name ends.
    pub end: usize,
    /// `<<-` takes the tabs before each line away.
    tabs: bool,
    /// With any quote in the name nothing in the text runs.
    pub quoted: bool,
    /// One word that every shell reads in the same way.
    pub plain: bool,
}
pub(super) struct Ahead<'a> {
    pub text: &'a [char],
    pub way: Way,
    pub doubts: Doubts,
    left: usize,
    nested: usize,
    /// It was given up before the end was found.
    pub lost: bool,
}
impl<'a> Ahead<'a> {
    pub fn new(text: &'a [char], way: Way) -> Self {
        Self {
            text,
            way,
            doubts: Doubts::default(),
            left: MORE + EACH * text.len(),
            nested: 0,
            lost: false,
        }
    }
    fn loose(&self) -> bool {
        self.way == Way::Loose
    }
    fn get(&self, at: usize) -> Option<char> {
        self.text.get(at).copied()
    }
    fn step(&mut self, signs: usize) -> Option<()> {
        self.lost |= self.left < signs;
        self.left = self.left.checked_sub(signs)?;
        Some(())
    }

    /// Where the quote ends whose text begins here, and the parts of it that a shell reads as
    /// commands.
    pub fn quote(
        &mut self,
        mut at: usize,
        quote: char,
        escapes: bool,
    ) -> Option<(usize, Vec<Range<usize>>)> {
        let mut own = Vec::new();
        let mut dollar = false;
        while let Some(c) = self.get(at) {
            self.step(1)?;
            let second = std::mem::take(&mut dollar);
            let end = match c {
                c if c == quote => return Some((at, own)),
                '\\' if escapes => {
                    at += 2;
                    continue;
                }
                '$' if quote == '"' => {
                    dollar = !second;
                    self.dollar(at, second)
                }
                '`' if quote == '"' => {
                    self.doubts.bash = true;
                    match self.loose() {
                        true => None,
                        false => self.tick(at + 1),
                    }
                }
                _ => None,
            };
            if let Some(end) = end {
                own.push(at..end + 1);
                (at, dollar) = (end, false)
            }
            at += 1
        }
        None
    }
    /// The end of a `$(` within quotes. `second` tells that it is the end of `$$`, which some
    /// shells take for a word of its own.
    fn dollar(&mut self, at: usize, second: bool) -> Option<usize> {
        match self.get(at + 1) {
            Some('{') => {
                self.variable(at + 2);
                None
            }
            Some('(') => {
                if second {
                    self.unsure();
                    (self.doubts.zsh, self.doubts.dash) = (true, true);
                    if matches!(self.way, Way::Zsh | Way::Dash) {
                        return None;
                    }
                }
                let end = self.inner(at + 2);
                self.doubts.flat |= end.is_none();
                end
            }
            _ => None,
        }
    }
    /// Where the `$(` ends whose inner part begins here. None as soon as anything in it has no
    /// end: to go on would mean to look at the same signs again and again.
    pub fn inner(&mut self, at: usize) -> Option<usize> {
        if self.nested == NESTED {
            self.lost = true;
            return None;
        }
        self.nested += 1;
        let end = self.closes(at);
        self.nested -= 1;
        end
    }
    fn closes(&mut self, mut at: usize) -> Option<usize> {
        let mut open = 1;
        let mut docs = Vec::new();
        // Whether a word begins here, and whether a `$` stands before it.
        let (mut starts, mut dollar) = (true, false);
        while let Some(c) = self.get(at) {
            self.step(1)?;
            let begins = std::mem::take(&mut starts);
            let after = std::mem::take(&mut dollar);
            match c {
                '\\' => {
                    self.doubts.bash = true;
                    at += 1;
                    // The line goes on in the next one, for some shells with a new word.
                    starts = self.get(at) == Some('\n')
                }
                '\'' => at = self.single(at, after)?,
                '"' => at = self.quote(at + 1, '"', true)?.0,
                '`' => {
                    self.doubts.bash = true;
                    if !self.loose() {
                        at = self.tick(at + 1)?
                    }
                }
                '$' => dollar = !after,
                '{' if after => self.variable(at + 1),
                '(' => match self.math(at) {
                    Some(end) => at = end,
                    None => (open, starts) = (open + 1, true),
                },
                ')' if open == 1 => return Some(at),
                ')' => (open, starts) = (open - 1, true),
                // Not every shell looks for a comment or the end of a `case` in there.
                '#' if begins => self.unsure(),
                'c' if begins && self.text[at..].starts_with(&['c', 'a', 's', 'e', ' ']) => {
                    self.unsure()
                }
                '<' if self.text[at..].starts_with(&['<', '<', '<']) => at += 2,
                '<' if self.get(at + 1) == Some('<') => {
                    let doc = self.name(at + 2);
                    at = doc.end - 1;
                    docs.push(doc)
                }
                '\n' => {
                    starts = true;
                    for doc in docs.drain(..).filter(|doc: &Doc| !doc.name.is_empty()) {
                        match self.doc(at + 1, &doc) {
                            Some((_, next)) => at = next - 1,
                            None => self.unsure(),
                        }
                    }
                }
                ' ' | '\t' | ';' | '&' | '|' => starts = true,
                _ => {}
            }
            at += 1
        }
        None
    }
    fn unsure(&mut self) {
        self.doubts.bash = true;
        self.doubts.flat = true
    }
    /// The end of the `'` that stands here, or this place when it has none.
    fn single(&mut self, at: usize, dollar: bool) -> Option<usize> {
        if dollar {
            self.doubts.bash = true;
            self.doubts.dash = true
        }
        let escapes = dollar && matches!(self.way, Way::Bash | Way::Zsh);
        let end = self.quote(at + 1, '\'', escapes);
        (!self.lost).then(|| end.map_or(at, |(end, _)| end))
    }
    /// Where the next backtick stands that ends a command.
    pub fn tick(&mut self, mut at: usize) -> Option<usize> {
        while let Some(c) = self.get(at) {
            self.step(1)?;
            match c {
                '`' => return Some(at),
                '\\' => at += 2,
                _ => at += 1,
            }
        }
        None
    }
    /// The end of `((1 << 2))`, whose signs mean something else. What only looks like it are two
    /// commands within each other.
    pub fn math(&mut self, at: usize) -> Option<usize> {
        if self.get(at + 1) != Some('(') {
            return None;
        }
        self.doubts.bash = true;
        if self.loose() {
            return None;
        }
        let (mut open, mut at) = (0, at + 2);
        while let Some(c) = self.get(at) {
            self.step(1)?;
            match c {
                '(' => open += 1,
                ')' if open == 0 => return (self.get(at + 1) == Some(')')).then_some(at + 1),
                ')' => open -= 1,
                '\'' | '"' | '\\' | '`' | '\n' => {
                    self.doubts.flat = true;
                    return None;
                }
                _ => {}
            }
            at += 1
        }
        None
    }
    /// `${x:-'y'}` has quotes that not every shell sees. Two `"` with a plain text between them
    /// are the same for all of them.
    pub fn variable(&mut self, at: usize) {
        if !self.plain(at) {
            self.unsure()
        }
    }
    fn plain(&self, at: usize) -> bool {
        // `${ x; }` is a command.
        let mut before = '{';
        let (mut open, mut quoted) = (1, false);
        for &c in self.text[at.min(self.text.len())..].iter().take(NAME) {
            match c {
                '{' if before == '$' => open += 1,
                '}' => open -= 1,
                '"' => quoted = !quoted,
                ' ' | '\t' if before == '{' => return false,
                // Here a comment could begin.
                '#' if matches!(before, ' ' | '\t') => return false,
                ' ' | '\t' => {}
                c if c.is_whitespace() || "'\\`;&|<>(".contains(c) => return false,
                _ => {}
            }
            if open == 0 {
                return !quoted;
            }
            before = c
        }
        false
    }

    /// The name after `<<`.
    pub fn name(&mut self, mut at: usize) -> Doc {
        let tabs = self.get(at) == Some('-');
        at += usize::from(tabs);
        while matches!(self.get(at), Some(' ' | '\t')) {
            at += 1
        }
        let (from, mut name, mut quoted) = (at, Vec::new(), false);
        while let Some(c) = self.get(at) {
            let blank = match self.loose() {
                true => c.is_whitespace(),
                false => matches!(c, ' ' | '\t' | '\n'),
            };
            if blank || ";&|<>()".contains(c) {
                break;
            }
            at += 1;
            match c {
                '\'' | '"' => {
                    quoted = true;
                    let rest = &self.text[at..];
                    let end = rest.iter().position(|next| *next == c || *next == '\n');
                    let end = end.unwrap_or(rest.len());
                    name.extend(&rest[..end]);
                    at += end + usize::from(rest.get(end) == Some(&c))
                }
                '\\' => {
                    quoted = true;
                    name.extend(self.get(at));
                    at = (at + 1).min(self.text.len())
                }
                '$' | '`' => {
                    self.unsure();
                    name.push(c)
                }
                c => name.push(c),
            }
        }
        let fits = |c: &char| c.is_alphanumeric() || "_-.".contains(*c);
        let around = self.text[from..at].len() - name.len();
        let first = self.get(from);
        let plain = name.iter().all(fits)
            && !name.first().is_some_and(|c| *c == '-')
            && match around {
                0 => true,
                1 => first == Some('\\'),
                2 => matches!(first, Some('\'' | '"')) && self.get(at - 1) == first,
                _ => false,
            };
        Doc {
            name,
            end: at,
            tabs,
            quoted,
            plain,
        }
    }
    /// Where the text up to a line with this name ends, and what comes after that line.
    pub fn doc(&mut self, mut from: usize, doc: &Doc) -> Option<(usize, usize)> {
        while from < self.text.len() {
            let rest = &self.text[from..];
            let len = rest.iter().position(|c| *c == '\n').unwrap_or(rest.len());
            let next = (from + len + 1).min(self.text.len());
            self.step(len + 1)?;
            let line = &rest[..len];
            let begins = line.iter().take_while(|c| doc.tabs && **c == '\t').count();
            let whole = line[begins..] == doc.name;
            // It was meant as the end, and is none for a shell of Unix.
            let nearly = || {
                let blank = |c: &&char| c.is_whitespace();
                let before = line.iter().take_while(blank).count();
                let after = line.iter().rev().take_while(blank).count();
                before + after < len && line[before..len - after] == doc.name
            };
            if whole || self.loose() && nearly() {
                self.doubts.bash |= !whole;
                return Some((from, next));
            }
            from = next.max(from + 1)
        }
        None
    }
}

/// What a sign behind a backslash means in `$'…'`, and how many signs that takes. None for one
/// that stands for nothing else.
pub(in crate::rules) fn escape(text: &[char]) -> Option<(char, usize)> {
    let number = |from: usize, most: usize, radix: u32| {
        let digits = text[from.min(text.len())..].iter().take(most);
        let digits = digits.map_while(|c| c.to_digit(radix));
        digits.fold((0u32, from), |(n, at), digit| {
            (n.wrapping_mul(radix).wrapping_add(digit), at + 1)
        })
    };
    // Of these only the last eight bits count.
    let byte = |(n, end): (u32, usize)| (n & 0xff, end);
    let (code, end) = match text.first()? {
        'x' if text.get(1) == Some(&'{') => {
            let (code, end) = byte(number(2, usize::MAX, 16));
            (code, end + usize::from(text.get(end) == Some(&'}')))
        }
        'x' => byte(number(1, 2, 16)),
        'u' => number(1, 4, 16),
        'U' => number(1, 8, 16),
        '0'..='7' => byte(number(0, 3, 8)),
        'a' => (7, 1),
        'b' => (8, 1),
        't' => (9, 1),
        'n' => (10, 1),
        'v' => (11, 1),
        'f' => (12, 1),
        'r' => (13, 1),
        'e' | 'E' => (27, 1),
        c @ ('\'' | '"' | '\\' | '?') => (*c as u32, 1),
        _ => return None,
    };
    let empty = end == 1 && matches!(text[0], 'x' | 'u' | 'U');
    let sign = char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
    (!empty).then_some((sign, end))
}
