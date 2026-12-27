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
            out.extend(letters(c));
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
                    letters(c).map(char::len_utf8).sum()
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
/// Cuts a stretch at matching marks in reading order. Marks come from
/// `Words::find` or the path scanner and have nondecreasing starts and ends.
/// A syntax-highlighted block may ask for thousands of consecutive stretches.
/// Start at the first possible intersection and yield runs without allocating.
pub fn cut(
    stretch: Range<usize>,
    marks: &[Mark],
) -> impl Iterator<Item = (Range<usize>, Option<bool>)> {
    let mut at = stretch.start;
    let mut marks = &marks[marks.partition_point(|m| m.at.end <= at)..];
    std::iter::from_fn(move || {
        if at >= stretch.end {
            return None;
        }
        while marks.first().is_some_and(|m| m.at.end <= at) {
            marks = &marks[1..];
        }
        let (end, here) = match marks.first() {
            Some(m) if m.at.start <= at => (m.at.end.min(stretch.end), Some(m.here)),
            Some(m) => (m.at.start.min(stretch.end), None),
            None => (stretch.end, None),
        };
        let range = at..end;
        at = end;
        Some((range, here))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_offsets_match_the_byte_map_across_checkpoint_boundaries() {
        let text = format!(
            "{}{}",
            "a".repeat(509),
            "\u{301}İşık\u{300}\u{2002}Çaba🙂 ẞ,\u{b}ABcİ İ\u{307}Z\n".repeat(200)
        );
        let mut folded = String::new();
        let mut offsets = Vec::new();
        for (i, c) in text.char_indices() {
            folded.extend(letters(c));
            offsets.resize(folded.len(), i);
        }
        assert_eq!(plain(&text), folded);
        offsets.push(text.len());
        for query in [
            "a", "isik", "caba🙂", "ß, a", "abcİ", "i", "z", "🙂", "k c", "ci i", "aİ", "z i",
        ] {
            let words = Words::new(query);
            let expected: Vec<_> = folded
                .match_indices(words.text())
                .map(|(i, word)| offsets[i]..offsets[i + word.len()])
                .collect();
            assert_eq!(words.find(&text), expected, "{query}");
        }
        let ascii: String = (0..=127u8).map(char::from).collect();
        assert_eq!(
            plain(&ascii),
            ascii.chars().flat_map(letters).collect::<String>()
        );
    }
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
        let runs = |range| cut(range, &marks).collect::<Vec<_>>();
        assert_eq!(
            runs(0..10),
            [
                (0..2, None),
                (2..4, Some(false)),
                (4..6, None),
                (6..9, Some(true)),
                (9..10, None)
            ]
        );
        // A mark that begins before a stretch and ends behind it.
        assert_eq!(runs(7..8), [(7..8, Some(true))]);
        assert_eq!(runs(3..7).len(), 3);
        assert_eq!(runs(4..6), [(4..6, None)]);
        assert_eq!(runs(3..3), []);
        assert_eq!(within(&marks, 3..7), [mark(0..1, false), mark(3..4, true)]);
        assert_eq!(within(&marks, 4..6), []);
    }

    #[test]
    fn cuts_match_a_linear_scan_across_many_small_tokens() {
        let marks: Vec<_> = (0..240)
            .step_by(5)
            .map(|start| Mark {
                at: start..start + 4,
                here: start == 100,
            })
            .collect();
        for from in 0..250 {
            for len in [0, 1, 3, 9, 75] {
                let expected: Vec<_> = (from..from + len)
                    .map(|i| marks.iter().find(|m| m.at.contains(&i)).map(|m| m.here))
                    .collect();
                let runs = cut(from..from + len, &marks);
                let actual: Vec<_> = runs.flat_map(|(r, here)| r.map(move |_| here)).collect();
                assert_eq!(actual, expected);
            }
        }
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
