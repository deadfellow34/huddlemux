//! Words that somebody looks for in chats, on this computer and over SSH: what makes no
//! difference between two texts, and where words stand in one.
use std::ops::Range;

mod raw;
pub use raw::Raw;

/// Lower case and without the marks of Turkish letters, so that "caba" finds
/// "Çaba" and "ISIK" finds "ışık".
pub fn letters(c: char) -> impl Iterator<Item = char> {
    // macOS writes the marks in the names of files after their letters.
    let apart = |c: &char| ('\u{300}'..='\u{36f}').contains(c);
    let base = |c| match c {
        'ç' => 'c',
        'ğ' => 'g',
        'ı' | 'î' => 'i',
        'ö' => 'o',
        'ş' => 's',
        'ü' | 'û' => 'u',
        'â' => 'a',
        other => other,
    };
    c.to_lowercase().filter(move |c| !apart(c)).map(base)
}

/// Stands between two texts of a message, so no words are found across them.
pub const BREAK: char = '\0';

/// Words in the form in which they are compared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words(String);

fn spelled(c: char) -> impl Iterator<Item = char> {
    // The end of a line is a blank like any other.
    letters(if c.is_whitespace() { ' ' } else { c })
}
/// A text in the form in which it is compared.
pub fn plain(text: &str) -> String {
    normalize(text, |_, _| {})
}

// Report only the boundaries where normalized byte offsets change. A
// decomposed mark adds to the previous letter's original byte range.
fn normalize(text: &str, mut changed: impl FnMut(usize, usize)) -> String {
    if text.is_ascii() {
        let bytes = text
            .bytes()
            .map(|b| {
                if b.is_ascii_whitespace() || b == 11 {
                    b' '
                } else {
                    b.to_ascii_lowercase()
                }
            })
            .collect();
        return String::from_utf8(bytes).expect("ASCII");
    }
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        if c.is_ascii() {
            out.push(if c.is_whitespace() {
                ' '
            } else {
                c.to_ascii_lowercase()
            });
        } else {
            let before = out.len();
            out.extend(spelled(c));
            if out.len() - before != c.len_utf8() {
                changed(out.len(), i + c.len_utf8());
            }
        }
    }
    out
}

impl Words {
    pub fn new(typed: &str) -> Self {
        Self(plain(&typed.trim().replace(BREAK, "")))
    }
    pub fn none(&self) -> bool {
        self.0.is_empty()
    }
    pub fn text(&self) -> &str {
        &self.0
    }
    /// How often they stand in a text made by `plain`.
    pub fn count(&self, plain: &str) -> usize {
        if self.none() {
            return 0;
        }
        plain.matches(&self.0).count()
    }
    /// Where they stand in a text as it was written.
    pub fn find(&self, text: &str) -> Vec<Range<usize>> {
        if self.none() {
            return Vec::new();
        }
        // Keep a sparse index of byte shifts, not an offset for every byte.
        // Matches are ordered. Walk forward from the nearest checkpoint and
        // absorb combining marks following the last matching letter.
        let mut checkpoints = Vec::new();
        let mut next = 0;
        let plain = normalize(text, |at, original| {
            if original >= next {
                checkpoints.push((at, original));
                next = original + 512;
            }
        });
        if checkpoints.is_empty() {
            return plain
                .match_indices(&self.0)
                .map(|(at, word)| at..at + word.len())
                .collect();
        }
        let mut checkpoints = checkpoints.into_iter().peekable();
        let (mut pos, mut src) = (0, 0);
        let mut original = |offset| {
            while let Some((at, i)) = checkpoints.next_if(|&(at, _)| at <= offset) {
                (pos, src) = (at, i);
            }
            for c in text[src..].chars() {
                let n = if c.is_ascii() {
                    1
                } else {
                    spelled(c).map(char::len_utf8).sum()
                };
                if pos + n > offset {
                    break;
                }
                pos += n;
                src += c.len_utf8();
            }
            src
        };
        plain
            .match_indices(&self.0)
            .map(|(at, word)| original(at)..original(at + word.len()))
            .collect()
    }
}
