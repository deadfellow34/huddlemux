//! What is looked for, and where it stands in a text. Upper and lower case and
//! the marks of Turkish letters make no difference.
use crate::seek;
use std::{cell::Cell, ops::Range, rc::Rc};

/// Stands between two texts of a message, so no words are found across them.
pub const BREAK: char = '\0';

/// Words in the form in which they are compared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words(String);

fn letters(c: char) -> impl Iterator<Item = char> {
    // The end of a line is a blank like any other.
    seek::letters(if c.is_whitespace() { ' ' } else { c })
}
/// A text in the form in which it is compared.
pub fn plain(text: &str) -> String {
    text.chars().flat_map(letters).collect()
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
        let mut plain = String::with_capacity(text.len());
        // For every byte of `plain` the letter it comes from.
        let mut from = Vec::with_capacity(text.len());
        for (i, c) in text.char_indices() {
            plain.extend(letters(c));
            from.resize(plain.len(), i)
        }
        let found = plain.match_indices(&self.0);
        found
            .map(|(at, words)| {
                let last = from[at + words.len() - 1];
                let mut rest = text[last..].char_indices().skip(1);
                // A mark that is written after its letter belongs to it.
                let next = rest.find(|(_, c)| letters(*c).next().is_some());
                from[at]..next.map_or(text.len(), |(i, _)| last + i)
            })
            .collect()
    }
}

/// One place where the words stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub at: Range<usize>,
    /// The reader went to this one.
    pub here: bool,
}
/// Marks the words in one part of a message while it is drawn. The part is
/// drawn in the order it was read, so counting is enough to know a place.
#[derive(Clone)]
pub struct Sought<'a> {
    words: &'a Words,
    here: Option<usize>,
    met: Rc<Cell<usize>>,
}
impl<'a> Sought<'a> {
    pub fn new(words: &'a Words, here: Option<usize>) -> Self {
        Self {
            words,
            here,
            met: Rc::default(),
        }
    }
    /// The places in the next text of the part.
    pub fn marks(&self, text: &str) -> Vec<Mark> {
        let first = self.met.get();
        let found = self.words.find(text).into_iter().enumerate();
        let marks: Vec<_> = found
            .map(|(n, at)| Mark {
                at,
                here: self.here == Some(first + n),
            })
            .collect();
        self.met.set(first + marks.len());
        marks
    }
    /// How many places were drawn.
    #[cfg(test)]
    pub fn met(&self) -> usize {
        self.met.get()
    }
}
/// The marks in one stretch of a text, counted from where it begins.
pub fn within(marks: &[Mark], stretch: Range<usize>) -> Vec<Mark> {
    let seen = marks
        .iter()
        .filter(|m| m.at.start < stretch.end && m.at.end > stretch.start);
    seen.map(|m| Mark {
        at: m.at.start.max(stretch.start) - stretch.start
            ..m.at.end.min(stretch.end) - stretch.start,
        here: m.here,
    })
    .collect()
}
/// Cuts a stretch of a text where a mark begins or ends. A piece without a
/// mark comes with None.
pub fn cut(stretch: Range<usize>, marks: &[Mark]) -> Vec<(Range<usize>, Option<bool>)> {
    let mut pieces = Vec::new();
    let mut at = stretch.start;
    for mark in marks {
        let (start, end) = (mark.at.start.max(at), mark.at.end.min(stretch.end));
        if start >= end {
            continue;
        }
        if at < start {
            pieces.push((at..start, None))
        }
        pieces.push((start..end, Some(mark.here)));
        at = end
    }
    if at < stretch.end {
        pieces.push((at..stretch.end, None))
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(typed: &str, text: &'a str) -> Vec<&'a str> {
        let words = Words::new(typed);
        let places = words.find(text);
        assert_eq!(places.len(), words.count(&plain(text)), "{typed}: {text}");
        places.into_iter().map(|at| &text[at]).collect()
    }

    #[test]
    fn words_are_found_as_they_were_written() {
        assert_eq!(
            found("caba", "Çaba, çabası ve ÇABA"),
            ["Çaba", "çaba", "ÇABA"]
        );
        assert_eq!(
            found("ISIK", "ışık Işık IŞIK isik"),
            ["ışık", "Işık", "IŞIK", "isik"]
        );
        assert_eq!(
            found("istanbul", "İSTANBUL İstanbul"),
            ["İSTANBUL", "İstanbul"]
        );
        assert_eq!(found("  iki satır ", "iki\nsatır"), ["iki\nsatır"]);
        assert_eq!(found("aa", "aaaa a"), ["aa", "aa"]);
        assert_eq!(found("日本", "日本語と日本"), ["日本", "日本"]);
        assert!(found("", "metin").is_empty() && found("  ", "a  b").is_empty());
        // Letters whose marks were written apart, as in names from macOS.
        assert_eq!(found("dağ", "dag\u{306}lar"), ["dag\u{306}"]);
        assert_eq!(found("dag\u{306}", "dağ"), ["dağ"]);
        // One letter that becomes two when it is written small.
        assert_eq!(found("ẞ", "Maß ẞ").len(), 2);
        assert!(found("a\0b", "a\0b").is_empty());
    }

    #[test]
    fn a_text_is_cut_where_marks_begin_and_end() {
        let mark = |at: Range<usize>, here| Mark { at, here };
        let marks = [mark(2..4, false), mark(6..9, true)];
        assert_eq!(
            cut(0..10, &marks),
            [
                (0..2, None),
                (2..4, Some(false)),
                (4..6, None),
                (6..9, Some(true)),
                (9..10, None)
            ]
        );
        // A mark that begins before a stretch and ends behind it.
        assert_eq!(cut(7..8, &marks), [(7..8, Some(true))]);
        assert_eq!(cut(3..7, &marks).len(), 3);
        assert_eq!(cut(4..6, &marks), [(4..6, None)]);
        assert_eq!(cut(3..3, &marks), []);
        assert_eq!(within(&marks, 3..7), [mark(0..1, false), mark(3..4, true)]);
        assert_eq!(within(&marks, 4..6), []);
    }

    #[test]
    fn places_are_counted_from_text_to_text() {
        let words = Words::new("a");
        let sought = Sought::new(&words, Some(2));
        let here = |text| {
            sought
                .marks(text)
                .iter()
                .map(|m| m.here)
                .collect::<Vec<_>>()
        };
        assert_eq!(here("a a"), [false, false]);
        assert!(here("b").is_empty());
        assert_eq!(here("a a"), [true, false]);
        assert_eq!(sought.met(), 4);
    }
}
