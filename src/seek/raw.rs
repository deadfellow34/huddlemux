//! Where words can stand in a log, without reading its JSON. That would take
//! many times as long, and most of a log is the output of tools.
use super::{Words, plain};

/// Marks of Markdown. They are not drawn, so words may go on across them.
const MARKS: &[u8] = b"*_`~";
/// Something that says nothing about the words.
const SKIP: char = '\u{1}';
/// Letters and digits with one spelling in a log, capitals aside. Those that
/// are seldom met come first.
const SURE: &str = "qjzxwvkbypfhm3456789012dlrtne";

/// The words, ready to be looked for in raw lines. It may point at a line in
/// which they are not found later, but it passes none that has them.
pub struct Raw {
    letters: Vec<char>,
    /// What each ASCII byte is compared as.
    ascii: [char; 128],
    /// The letter that is looked for first, by its place in the words.
    rare: Option<(usize, u8)>,
}
impl Raw {
    pub fn new(words: &Words) -> Self {
        let mut letters: Vec<char> = Vec::new();
        for c in words.text().chars() {
            // Several blanks count as one: a paragraph may be broken anywhere.
            if c != ' ' || letters.last() != Some(&' ') {
                letters.push(c)
            }
        }
        let ascii = std::array::from_fn(|b| {
            let c = b as u8 as char;
            let skipped = MARKS.contains(&(b as u8)) && !letters.contains(&c);
            match plain(c.encode_utf8(&mut [0; 4])).chars().next() {
                Some(c) if !skipped => c,
                _ => SKIP,
            }
        });
        let rare = SURE.bytes().find_map(|b| {
            let at = letters.iter().position(|c| *c == b as char)?;
            Some((at, b))
        });
        Self {
            letters,
            ascii,
            rare,
        }
    }
    /// The last place in some lines where the words may stand. It is inside
    /// the line that holds them.
    pub fn last(&self, lines: &[u8]) -> Option<usize> {
        let Some((at, letter)) = self.rare else {
            // Every letter has several spellings, so no place can be skipped.
            let first = *self.letters.first()?;
            let may = |b: u8| self.ascii.get(b as usize).is_none_or(|c| *c == first);
            let may = |i: &usize| lines[*i] == b'\\' || may(lines[*i]);
            let mut places = (0..lines.len()).rev().filter(may);
            return places.find(|&i| self.follow(lines, i, 0));
        };
        let mut end = lines.len();
        while let Some(i) = back(letter, letter.to_ascii_uppercase(), &lines[..end]) {
            if self.follow(lines, i + 1, at + 1) && self.lead(lines, i, at) {
                return Some(i);
            }
            end = i
        }
        None
    }
    /// Whether the words from their letter `n` on stand after `i`.
    fn follow(&self, lines: &[u8], i: usize, n: usize) -> bool {
        self.agree(self.letters[n..].iter(), i, |i| match *lines.get(i)? {
            b'\\' => {
                let (c, bytes) = escaped(&lines[i + 1..]);
                Some((c, i + bytes))
            }
            b @ 0..=127 => Some((self.ascii[b as usize], i + 1)),
            _ => {
                let (c, bytes) = decoded(&lines[i..]);
                Some((c, i + bytes))
            }
        })
    }
    /// Whether the words up to their letter `n` stand before `i`.
    fn lead(&self, lines: &[u8], i: usize, n: usize) -> bool {
        self.agree(self.letters[..n].iter().rev(), i, |i| {
            let start = begin(&lines[..i])?;
            let c = match lines[start] {
                b'\\' if start + 1 < i => escaped(&lines[start + 1..i]).0,
                b @ 0..=127 => self.ascii[b as usize],
                _ => decoded(&lines[start..i]).0,
            };
            Some((c, start))
        })
    }
    /// Goes along the text with `next`, which gives the letter at a place and
    /// the place after it, as long as these letters stand there.
    fn agree<'a>(
        &self,
        mut letters: impl Iterator<Item = &'a char>,
        mut i: usize,
        next: impl Fn(usize) -> Option<(char, usize)>,
    ) -> bool {
        let Some(mut want) = letters.next() else {
            return true;
        };
        let mut blank = false;
        while let Some((c, after)) = next(i) {
            i = after;
            if c == SKIP {
                continue;
            }
            for c in super::letters(if c.is_whitespace() { ' ' } else { c }) {
                if c == ' ' && blank {
                    continue;
                }
                if c != *want {
                    return false;
                }
                blank = c == ' ';
                match letters.next() {
                    Some(letter) => want = letter,
                    None => return true,
                }
            }
        }
        false
    }
}
/// Where the last letter of a text begins: at its byte, or at the backslash
/// of an escape.
fn begin(text: &[u8]) -> Option<usize> {
    let last = text.len().checked_sub(1)?;
    if text[last] >= 128 {
        // The other bytes of a letter begin with the bits 10.
        let back = text.iter().rev().take(4).position(|b| *b >= 0xc0);
        return Some(last - back.unwrap_or(0));
    }
    // After an even number of backslashes comes no escape.
    let escape = |i: usize| {
        let row = text[..=i].iter().rev().take_while(|b| **b == b'\\').count();
        row % 2 == 1
    };
    let unit = |end: usize| {
        let i = end.checked_sub(6)?;
        (text[i..].starts_with(b"\\u") && escape(i)).then_some(i)
    };
    if let Some(i) = unit(text.len()) {
        // The second half of a letter follows its first half.
        let low = matches!(text[i + 2], b'd' | b'D') && text[i + 3] > b'B';
        return Some(if low { unit(i).unwrap_or(i) } else { i });
    }
    let short = last.checked_sub(1).filter(|&i| escape(i));
    Some(short.unwrap_or(last))
}
/// The letter after a backslash, and how many bytes both take.
fn escaped(rest: &[u8]) -> (char, usize) {
    let unit = |at: usize| {
        let hex = rest.get(at..at + 4)?;
        u32::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
    };
    match rest.first() {
        Some(b'n' | b't' | b'r' | b'f') => (' ', 2),
        Some(b'u') => match unit(1) {
            // Letters beyond the first 65,536 are written as two halves.
            Some(high @ 0xd800..=0xdbff) if rest.get(5..7) == Some(b"\\u") => {
                let low = unit(7).unwrap_or_default().wrapping_sub(0xdc00) & 0x3ff;
                let c = char::from_u32(0x10000 + ((high - 0xd800) << 10) + low);
                (c.unwrap_or(SKIP), 12)
            }
            Some(code) => (char::from_u32(code).unwrap_or(SKIP), 6),
            None => (SKIP, 2),
        },
        Some(&b) if b.is_ascii() => (b as char, 2),
        _ => (SKIP, 1),
    }
}
fn decoded(rest: &[u8]) -> (char, usize) {
    let bytes = match rest[0] {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => return (SKIP, 1),
    };
    let c = rest.get(..bytes).and_then(|b| std::str::from_utf8(b).ok());
    match c.and_then(|c| c.chars().next()) {
        Some(c) => (c, bytes),
        None => (SKIP, 1),
    }
}
/// The last place of one of two bytes. Logs are long, so eight bytes are looked at at once.
fn back(a: u8, b: u8, lines: &[u8]) -> Option<usize> {
    const LOW: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = LOW << 7;
    let (x, y) = (LOW * u64::from(a), LOW * u64::from(b));
    // Whether one of the eight is zero. A one behind a zero may pass for one too.
    let zero = |word: u64| word.wrapping_sub(LOW) & !word & HIGH;
    let mut end = lines.len();
    while let Some(eight) = lines[..end].last_chunk::<8>() {
        let word = u64::from_le_bytes(*eight);
        if zero(word ^ x) | zero(word ^ y) != 0 {
            break;
        }
        end -= 8
    }
    // Then one by one, where one of them is near or nothing is left.
    lines[..end].iter().rposition(|c| *c == a || *c == b)
}
