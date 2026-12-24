//! Letters as people see them: how wide each is in the face for code, and
//! where a text may be cut without taking one apart.
use super::{LINE, TEXT};
use iced::{
    Font, Pixels, Size,
    advanced::text::{self, Paragraph as _},
    alignment::Vertical,
    widget::text_input::Value,
};
use std::{cell::RefCell, collections::HashMap, ops::Range, sync::OnceLock};

pub type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;
/// Columns of a tab.
pub const TAB: usize = 4;
/// Most characters of a letter: a family of four has eleven. More of them are
/// a heap of marks, and that may be larger than a row.
const PARTS: usize = 16;
/// Kinds of letters whose width is kept. After so many it begins anew.
const KINDS: usize = 4096;
/// Columns of a letter that never ends. Some faces have a few. No row has so
/// many, so nothing is ever put behind one.
const ENDLESS: f32 = 2000.;

/// One line in the face for code.
pub fn line<C>(content: C) -> text::Text<C, Font> {
    sized(content, TEXT)
}
pub fn sized<C>(content: C, size: f32) -> text::Text<C, Font> {
    text::Text {
        content,
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: text::LineHeight::Absolute(Pixels(LINE)),
        font: crate::theme::mono(),
        align_x: text::Alignment::Left,
        align_y: Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: text::Wrapping::None,
    }
}
/// The face for code has all of these letters, and none of them joins the one
/// before it. That holds for nearly all code, also with Turkish words in it.
pub fn simple(text: &str) -> bool {
    // U+0180 begins with this byte. From there on it lacks some of them.
    text.bytes().all(|b| b < 0xc6)
}
/// Tells the place of every letter and the character it begins with.
pub fn walk(text: &str, mut each: impl FnMut(Range<usize>, char)) {
    if simple(text) {
        for (i, c) in text.char_indices() {
            each(i..i + c.len_utf8(), c)
        }
        return;
    }
    let letters = Value::new(text);
    let mut at = 0;
    let mut tell = |letter: &str| {
        if let Some(c) = letter.chars().next() {
            each(at..at + letter.len(), c)
        }
        at += letter.len()
    };
    for i in 0..letters.len() {
        let letter = letters.select(i, i + 1).to_string();
        if letter.chars().nth(PARTS).is_none() {
            tell(&letter);
            continue;
        }
        for part in letter.chars() {
            tell(part.encode_utf8(&mut [0; 4]))
        }
    }
}
/// Where the letter before a place begins.
pub fn before(text: &str, at: usize) -> usize {
    let mut found = 0;
    walk(text, |letter, _| {
        if letter.start < at {
            found = letter.start
        }
    });
    found
}
/// Where the letter after a place ends.
pub fn after(text: &str, at: usize) -> usize {
    let mut found = None;
    walk(text, |letter, _| {
        if found.is_none() && letter.end > at {
            found = Some(letter.end)
        }
    });
    found.unwrap_or(text.len())
}

/// Width of one column.
pub fn column() -> f32 {
    static COLUMN: OnceLock<f32> = OnceLock::new();
    *COLUMN.get_or_init(|| {
        let ten = Paragraph::with_text(line("0123456789")).min_width();
        (ten / 10.).max(1.)
    })
}
/// The face for code lacks some letters, and those of another one are as wide
/// as they like. One that is taken for narrow would hide the end of its line.
pub fn width(letter: &str, c: char) -> f32 {
    thread_local!(static WIDTHS: RefCell<HashMap<String, f32>> = RefCell::default());
    if c == '\t' {
        return TAB as f32 * column();
    }
    if simple(letter) {
        return column();
    }
    WIDTHS.with_borrow_mut(|widths| {
        if let Some(width) = widths.get(letter) {
            return *width;
        }
        if widths.len() >= KINDS {
            widths.clear()
        }
        let width = measured(letter);
        widths.insert(letter.to_owned(), width);
        width
    })
}
fn measured(letter: &str) -> f32 {
    let drawn = Paragraph::with_text(line(letter));
    // The limit comes first: a sum without an end may be no number at all,
    // and the larger one of that and zero is zero.
    let runs = drawn.buffer().layout_runs();
    let runs = runs.map(|run| run.line_w.min(ENDLESS * column()));
    let alone = runs.fold(0f32, f32::max);
    alone + loose(letter, alone > 0.) as f32 * column()
}
/// Marks that may leave their letter: those made for every script, and those
/// of another script than the letter. They stand over it and take no room,
/// but beside Thai or a script of India the renderer gives each a column.
fn loose(letter: &str, seen: bool) -> usize {
    // Most scripts have so many places in a row for themselves.
    let script = |c: char| c as u32 / 128;
    let own = letter.chars().next().filter(|_| seen).map(script);
    let leaves = |&c: &char| match c {
        '\u{300}'..='\u{36f}' | '\u{591}'..='\u{5c7}' | '\u{1ab0}'..='\u{1aff}' => true,
        '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}' => true,
        // The parts of a picture stay together everywhere.
        '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f000}'.. => false,
        _ => Some(script(c)) != own,
    };
    letter.chars().filter(leaves).count()
}
/// Width of a text, at least as much as it takes when it is drawn.
pub fn span(text: &str) -> f32 {
    if simple(text) {
        let letters = text.bytes().filter(|b| b & 0xc0 != 0x80).count();
        let tabs = text.bytes().filter(|&b| b == b'\t').count();
        return (letters + tabs * (TAB - 1)) as f32 * column();
    }
    let mut sum = 0.;
    walk(text, |at, c| sum += width(&text[at], c));
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(text: &str) -> Vec<&str> {
        let mut out = Vec::new();
        walk(text, |at, _| out.push(&text[at]));
        out
    }

    #[test]
    fn marks_stay_with_their_letter() {
        assert_eq!(letters("ağı"), ["a", "ğ", "ı"]);
        // The same letter written in two parts, as macOS does in file names.
        assert_eq!(letters("ag\u{306}ı"), ["a", "g\u{306}", "ı"]);
        assert_eq!(letters("a👩‍💻b"), ["a", "👩‍💻", "b"]);
        let family = "👨🏻\u{200d}👩🏻\u{200d}👧🏻\u{200d}👦🏻";
        assert_eq!(letters(family), [family]);
        assert!(letters("").is_empty());
        // A heap of marks could be larger than a row.
        let heap = "a".to_owned() + &"\u{31e}".repeat(40);
        assert_eq!((letters(&heap).len(), letters(&heap)[0]), (41, "a"));
        let word = "ag\u{306}ı";
        assert_eq!((before(word, 4), after(word, 1)), (1, 4));
        assert_eq!((before(word, 0), after(word, 99)), (0, word.len()));
    }

    #[test]
    fn a_letter_that_is_not_measured_is_one_column_wide() {
        for c in ' '..='\u{2ff}' {
            let letter = c.to_string();
            // The soft hyphen and its like are spelled out before.
            let shown = huddlemux_core::stream::visible(&letter) == letter;
            if simple(&letter) && shown {
                let drawn = Paragraph::with_text(line(letter.as_str())).min_width();
                assert!(drawn < 1.1 * column(), "{letter}: {drawn}");
            }
        }
    }

    #[test]
    fn a_letter_is_measured_also_after_very_many_others() {
        for c in ('\u{4e00}'..).take(KINDS + 9) {
            span(c.encode_utf8(&mut [0; 4]));
        }
        let wide = "\u{fdfd}";
        let drawn = Paragraph::with_text(line(wide)).min_width();
        assert!(span(wide) > drawn - 0.5, "{} for {drawn}", span(wide));
    }

    #[test]
    fn a_text_is_as_wide_as_its_columns() {
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(span("ağaç"), 4. * column()));
        assert!(near(span("\tab"), 6. * column()));
        assert_eq!(span(""), 0.);
        // What is drawn is never wider than what was reckoned.
        for text in [
            "let ağaç = \"şöğü İı\";",
            "日本語のテキスト",
            "a → b ✓ ❤\u{fe0f} 👩‍💻",
            "e\u{301}e\u{301}",
            "\u{fdfd}",
            "\u{3000}\u{3000}日本",
            "a\u{2003}\u{2009}\u{202f}b",
            // Behind a Thai letter these marks do not stand over theirs.
            "ไa\u{31e}\u{312}\u{31e}\u{312}",
            "ไՙ\u{592}\u{5b7}\u{592}\u{5b7}",
            "\u{31e}\u{312}\u{31e}\u{312}ไ",
        ] {
            let drawn = Paragraph::with_text(line(text)).min_width();
            let reckoned = span(text);
            assert!(reckoned > drawn - 0.5, "{text}: {reckoned} for {drawn}");
        }
    }
}
