//! What is known, and how a text is found in it.
use super::figures;
use std::collections::HashMap;

/// A capture is translated as well, and what it holds, but not without end.
const DEPTH: u8 = 3;
/// A pattern with fewer letters would fit nearly every text.
const LETTERS: usize = 2;
/// One with fewer than these, "{} yok", is asked only after the parts of a text.
const HEAVY: usize = 7;
/// A text is known with and without these at its end.
const ENDS: [&str; 3] = [".", "…", ":"];
/// Holes with these names hold what somebody named or wrote.
const NAMES: [&str; 20] = [
    "name", "title", "file", "path", "branch", "dir", "sample", "names", "main", "other", "short",
    "given", "project", "address", "message", "question", "quote", "prompt", "text", "server",
];
/// Letters of the longest word behind a figure, "bin".
const UNIT: usize = 3;
/// Letters of the longest ending of a name, "’ndan".
const ENDING: usize = 4;
/// Holes with these names hold a number.
const NUMBERS: [&str; 2] = ["n", "count"];

/// A text that begins with a hole does not begin with the end of another text.
const BREAKS: [&str; 5] = ["\n", ". ", "? ", " · ", ": "];

/// Where a text is taken apart.
const SIGNS: [&str; 7] = ["\n", " · ", "  ", ": ", ", ", " – ", " ("];

/// A text in English, and how many letters of it are still what they were.
struct Told {
    words: String,
    left: usize,
}
impl Told {
    fn all(words: &str) -> Self {
        let words = words.to_owned();
        Self { words, left: 0 }
    }
    fn none(words: &str) -> Self {
        // `figures` sees to these at the end.
        let left = if figures::only(words) {
            0
        } else {
            letters(words)
        };
        let words = words.to_owned();
        Self { words, left }
    }
    /// `part` is what it was.
    fn add(&mut self, told: Option<Self>, part: &str) {
        let told = told.unwrap_or_else(|| Self::none(part));
        self.words.push_str(&told.words);
        self.left += told.left
    }
}

struct Pattern {
    /// The words around the holes; one more than there are holes.
    around: Vec<String>,
    holes: Vec<String>,
    english: Vec<Piece>,
    /// Which holes hold a number.
    counted: Vec<bool>,
    letters: usize,
}
enum Piece {
    Words(String),
    Hole(usize),
}
#[derive(Default)]
pub struct Table {
    whole: HashMap<String, String>,
    /// The heaviest come first.
    patterns: Vec<Pattern>,
    /// Which patterns begin with a letter; None for those that begin with a hole.
    first: HashMap<Option<char>, Vec<usize>>,
}

/// The words around the holes, and the names in the holes.
pub fn split(line: &str) -> (Vec<String>, Vec<String>) {
    let (mut around, mut holes, mut rest) = (vec![String::new()], vec![], line);
    while let Some(at) = rest.find('{') {
        let end = rest[at..].find('}').map(|end| at + end);
        let hole = end.map(|end| &rest[at + 1..end]);
        match hole.filter(|hole| {
            hole.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_:?.".contains(c))
        }) {
            Some(hole) => {
                around.last_mut().unwrap().push_str(&rest[..at]);
                around.push(String::new());
                holes.push(hole.to_owned());
                rest = &rest[at + hole.len() + 2..];
            }
            None => {
                around.last_mut().unwrap().push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
    }
    around.last_mut().unwrap().push_str(rest);
    (around, holes)
}
/// One line of the files, without the signs that keep it on a line.
fn plain(line: &str) -> String {
    let (mut out, mut chars) = (String::new(), line.chars());
    while let Some(c) = chars.next() {
        out.push(match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(other) => other,
                None => '\\',
            },
            (c, _) => c,
        })
    }
    out
}
pub fn lines(file: &str) -> impl Iterator<Item = (String, String)> {
    let pairs = file.lines().filter_map(|line| line.split_once('\t'));
    pairs.map(|(from, to)| (plain(from), plain(to)))
}
/// "Claude", "main.rs": one word that is most likely a name.
fn name(words: &str) -> bool {
    let sign = |c: char| !c.is_alphabetic() || c.is_uppercase();
    !words.contains(' ') && words.contains(sign)
}
/// "Codex’e", "Claude’un": the name without what Turkish puts behind it. "14:30’da" is a time.
fn bare(words: &str) -> Option<String> {
    let (name, end) = words.rsplit_once('’')?;
    let long = name.split(' ').count() > 3 || end.is_empty() || letters(end) > ENDING;
    if long || name.is_empty() || !end.chars().all(char::is_lowercase) {
        return None;
    }
    let time = name.contains(':') && letters(name) == 0;
    Some(if time {
        format!("at {name}")
    } else {
        name.to_owned()
    })
}
/// Whether a hole of this name holds a number and nothing else.
fn number(hole: &str) -> bool {
    NUMBERS.contains(&hole) || hole.contains(":0")
}
fn letters(words: &str) -> usize {
    words.chars().filter(|c| c.is_alphabetic()).count()
}

impl Pattern {
    fn new(from: &str, to: &str) -> Option<Self> {
        let (around, holes) = split(from);
        let letters = around.iter().map(|words| letters(words)).sum();
        if holes.is_empty() || letters < LETTERS {
            return None;
        }
        let (words, named) = split(to);
        let mut used = vec![false; holes.len()];
        let mut counted: Vec<_> = holes.iter().map(|hole| number(hole)).collect();
        let mut english = vec![];
        for (i, words) in words.into_iter().enumerate() {
            if i > 0 {
                // The first one of this name that is not in its place yet.
                let own = (0..holes.len()).find(|j| !used[*j] && holes[*j] == named[i - 1])?;
                used[own] = true;
                counted[own] |= figures::counts(&words);
                english.push(Piece::Hole(own))
            }
            english.push(Piece::Words(words))
        }
        Some(Self {
            around,
            holes,
            english,
            counted,
            letters,
        })
    }
    /// What stands in the holes, if the words around them fit.
    fn fits<'a>(&self, words: &'a str) -> Option<Vec<&'a str>> {
        let (first, last) = (self.around.first()?, self.around.last()?);
        let mut rest = words.strip_prefix(first.as_str())?;
        rest = rest.strip_suffix(last.as_str())?;
        let mut held = vec![];
        for (i, next) in self.around[1..self.around.len() - 1].iter().enumerate() {
            // Two holes side by side: the first one takes all of it.
            let at = match next.is_empty() {
                true => rest.len(),
                false => rest.find(next.as_str())?,
            };
            let (own, after) = rest.split_at(at);
            held.push(own);
            debug_assert_eq!(held.len(), i + 1);
            rest = &after[next.len()..];
        }
        held.push(rest);
        // "Çıktının 4. satırında" goes on behind the point.
        let digit = |own: &str, at: usize| own[..at].ends_with(|c: char| c.is_ascii_digit());
        let breaks = |own: &str| {
            let mut all = BREAKS.iter().flat_map(|sign| own.match_indices(sign));
            all.any(|(at, sign)| sign != ". " || !digit(own, at))
        };
        if first.is_empty() && breaks(held[0]) {
            return None;
        }
        // Only the end of a pattern goes on over several lines.
        let within = if last.is_empty() {
            held.len() - 1
        } else {
            held.len()
        };
        if held[..within].iter().any(|own| own.contains('\n')) {
            return None;
        }
        let mut holes = self.counted.iter().zip(&self.holes).zip(&held);
        holes
            .all(|((counted, hole), own)| {
                // One that is named so holds nothing else: "3", "+3", "(3", "2,4 Mn".
                let alone = number(hole);
                let start = match alone {
                    true => own,
                    false => own.rsplit(' ').next().unwrap_or_default(),
                };
                let digit = |c: char| c.is_ascii_digit() || "+(".contains(c);
                let short = !alone || letters(own) <= UNIT;
                !counted || own.is_empty() || start.starts_with(digit) && short
            })
            .then_some(held)
    }
    /// Whether what this hole holds is somebody’s own words.
    fn foreign(&self, hole: usize) -> bool {
        NAMES.contains(&self.holes[hole].as_str())
            || self.around[hole].ends_with('“') && self.around[hole + 1].starts_with('”')
    }
}

impl Table {
    pub fn read(files: &[&str]) -> Self {
        let mut table = Self::default();
        for (from, to) in files.iter().flat_map(|file| lines(file)) {
            match split(&from).1.is_empty() {
                true => drop(table.whole.insert(from, to)),
                false => table.patterns.extend(Pattern::new(&from, &to)),
            }
        }
        // One that asks for a number comes before one that takes everything.
        let order = |p: &Pattern| (p.letters, p.counted.iter().filter(|own| **own).count());
        table
            .patterns
            .sort_by_key(|pattern| std::cmp::Reverse(order(pattern)));
        for (i, pattern) in table.patterns.iter().enumerate() {
            let first = pattern.around[0].chars().next();
            table.first.entry(first).or_default().push(i)
        }
        table
    }
    pub fn whole(&self, words: &str) -> Option<&str> {
        self.whole.get(words).map(String::as_str)
    }
    /// The English for a text, None if it stays as it is.
    pub fn say(&self, words: &str) -> Option<String> {
        // The space that keeps two words on a line is one for the table.
        let even = words.replace('\u{a0}', " ");
        let told = self.part(&even, 0).map(|told| told.words);
        let new = figures::english(told.as_deref().unwrap_or(&even));
        new.or(told).filter(|new| new != words)
    }
    fn part(&self, words: &str, depth: u8) -> Option<Told> {
        if letters(words) == 0 || depth > DEPTH {
            return None;
        }
        let bare = words.trim();
        if bare.len() < words.len() && self.whole(words).is_none() {
            // The spaces around a text are none of its words, unless the table has them.
            let at = words.len() - words.trim_start().len();
            return self.known(words, depth).or_else(|| {
                let mut told = self.part(bare, depth)?;
                let (before, after) = (&words[..at], &words[at + bare.len()..]);
                told.words = format!("{before}{}{after}", told.words);
                Some(told)
            });
        }
        if let Some(told) = self.known(words, depth) {
            return Some(told);
        }
        let parts = self.pieces(words, depth);
        if parts.as_ref().is_some_and(|told| told.left == 0) {
            return parts;
        }
        let light = self.pattern(words, depth, false);
        let both = light.into_iter().chain(parts);
        both.min_by_key(|told| told.left)
    }
    /// A text that is known as one, whatever stands at its end.
    fn known(&self, words: &str, depth: u8) -> Option<Told> {
        let whole = |words: &str| Some(Told::all(self.whole(words)?));
        let told = Self::ends(words, whole);
        told.or_else(|| Self::ends(words, |words| self.pattern(words, depth, true)))
    }
    fn ends(words: &str, one: impl Fn(&str) -> Option<Told>) -> Option<Told> {
        if let Some(told) = one(words) {
            return Some(told);
        }
        let end = ENDS.iter().find(|end| words.ends_with(**end));
        if let Some(end) = end {
            let mut told = one(words.strip_suffix(end)?)?;
            told.words.push_str(end);
            return Some(told);
        }
        ENDS.iter().find_map(|end| {
            let mut told = one(&format!("{words}{end}"))?;
            told.words = told.words.strip_suffix(end)?.to_owned();
            Some(told)
        })
    }
    /// `heavy`: only those that say enough to be sure.
    fn pattern(&self, words: &str, depth: u8, heavy: bool) -> Option<Told> {
        let list = |first| self.first.get(&first).into_iter().flatten().copied();
        // Both are in order, the smaller number is the heavier pattern.
        let (mut own, mut any) = (list(words.chars().next()).peekable(), list(None).peekable());
        let all = std::iter::from_fn(|| match (own.peek(), any.peek()) {
            (Some(a), Some(b)) if a < b => own.next(),
            (Some(_), None) => own.next(),
            _ => any.next(),
        });
        let mut all = all.map(|i| &self.patterns[i]);
        all.find_map(|one| match (one.letters >= HEAVY, heavy) {
            (false, true) => None,
            (_, true) => self.filled(one, &one.fits(words)?, depth, true),
            (_, false) => self.filled(one, &one.fits(words)?, depth, false),
        })
    }
    /// The English of a pattern with what the holes hold. Unless it is `sure`, a word
    /// in a hole says that this was the wrong pattern.
    fn filled(&self, one: &Pattern, held: &[&str], depth: u8, sure: bool) -> Option<Told> {
        let mut out = Told::all("");
        for piece in &one.english {
            let hole = match piece {
                Piece::Words(words) => {
                    out.words.push_str(words);
                    continue;
                }
                Piece::Hole(hole) => *hole,
            };
            let words = held[hole];
            let told = match one.foreign(hole) {
                true => match self.whole(words) {
                    Some(told) => Told::all(told),
                    None if !sure && words.contains(' ') => return None,
                    None => Told::all(words),
                },
                false => self.part(words, depth + 1).unwrap_or_else(|| {
                    match (bare(words), name(words)) {
                        (Some(name), _) => Told::all(&name),
                        (_, true) => Told::all(words),
                        (_, false) => Told::none(words),
                    }
                }),
            };
            if !sure && told.left > 0 {
                return None;
            }
            out.words.push_str(&told.words);
            out.left += told.left
        }
        Some(out)
    }
    /// Several texts that stand one behind the other: where they are taken apart so that the
    /// least is left over.
    fn pieces(&self, words: &str, depth: u8) -> Option<Told> {
        let mut best = None::<Told>;
        let signs = SIGNS.iter().filter(|sign| words.contains(**sign));
        let ways = signs.map(|sign| {
            let mut out = Told::all("");
            for (i, part) in words.split(sign).enumerate() {
                if i > 0 {
                    out.words.push_str(sign)
                }
                out.add(self.part(part, depth + 1), part)
            }
            out
        });
        for told in ways.chain(self.sentences(words, depth)) {
            if told.left == 0 {
                return Some(told);
            }
            if told.left < best.as_ref().map_or(letters(words), |best| best.left) {
                best = Some(told)
            }
        }
        best
    }
    /// The longest rows of sentences that are known.
    fn sentences(&self, words: &str, depth: u8) -> Option<Told> {
        let ends = words.match_indices(". ").chain(words.match_indices("? "));
        let mut ends: Vec<_> = ends.map(|(at, _)| at + 1).chain([words.len()]).collect();
        if !(2..=12).contains(&ends.len()) {
            return None;
        }
        ends.sort_unstable();
        let (mut from, mut out) = (0, Told::all(""));
        while from < words.len() {
            let mut rows = ends.iter().rev().copied();
            let known = rows.find_map(|end| {
                let row = end > from && end - from < words.len();
                Some((end, self.known(row.then(|| &words[from..end])?, depth + 1)?))
            });
            let next = ends.iter().copied().find(|end| *end > from)?;
            let end = known.as_ref().map_or(next, |(end, _)| *end);
            // One that is not known as a whole may have parts that are.
            let told = known.map(|(_, told)| told);
            let told = told.or_else(|| self.part(&words[from..end], depth + 1));
            out.add(told, &words[from..end]);
            from = end;
            if words[from..].starts_with(' ') {
                out.words.push(' ');
                from += 1
            }
        }
        Some(out)
    }
}
