//! One row of code as it is drawn: its letters, shaped and in their colours.
use super::{
    LINE, TEXT,
    letters::{Paragraph, TAB, simple, sized, walk},
};
use iced::{
    Color, Font, Point,
    advanced::{
        graphics::text::cosmic_text::Cursor,
        text::{Hit, Paragraph as _, Span},
    },
};
use std::{borrow::Cow, ops::Range};

pub struct Shape {
    pub drawn: Paragraph,
    /// Where the tabs of the row are. They are drawn as spaces.
    tabs: Vec<usize>,
    /// Bytes of what is drawn before the row begins.
    lead: usize,
}
/// Code is read from the left, also when the first word in it is not. This
/// sign says so to the renderer, which draws nothing for it.
const LEFT: &str = "\u{200e}";

impl Shape {
    /// `parts` have a colour of their own. They stand in order. Some letters
    /// are wider beside each other than alone, as in Arabic. When a row needs
    /// more than its room, it is set smaller: nothing may hide at its end.
    pub fn new(text: &str, parts: &[(Range<usize>, Color)], room: f32) -> Self {
        let shape = Self::large(text, parts, TEXT);
        if shape.drawn.min_width() <= room {
            return shape;
        }
        // Spaces may hang over the end.
        let wide = shape.reach(0..text.trim_end().len()).1;
        if wide <= room || !wide.is_finite() {
            return shape;
        }
        Self::large(text, parts, TEXT * room / wide)
    }
    fn large(text: &str, parts: &[(Range<usize>, Color)], size: f32) -> Self {
        let shape = Self::led("", text, parts, size);
        if shape.drawn.buffer().layout_runs().any(|run| run.rtl) {
            return Self::led(LEFT, text, parts, size);
        }
        shape
    }
    fn led(lead: &str, text: &str, parts: &[(Range<usize>, Color)], size: f32) -> Self {
        let tabs: Vec<_> = text.match_indices('\t').map(|(at, _)| at).collect();
        let mut shown = Cow::Borrowed(text);
        if !tabs.is_empty() || !lead.is_empty() {
            shown = Cow::Owned(lead.to_owned() + &text.replace('\t', &" ".repeat(TAB)))
        }
        let mut shape = Self {
            drawn: Paragraph::default(),
            tabs,
            lead: lead.len(),
        };
        let mut spans: Vec<Span<'_, (), Font>> = Vec::new();
        let mut at = 0;
        for &(ref part, color) in parts {
            let (from, to) = (shape.there(part.start), shape.there(part.end));
            if from > at {
                spans.push(Span::new(&shown[at..from]))
            }
            spans.push(Span::new(&shown[from..to]).color(color));
            at = to
        }
        shape.drawn = if spans.is_empty() {
            Paragraph::with_text(sized(shown.as_ref(), size))
        } else {
            spans.push(Span::new(&shown[at..]));
            Paragraph::with_spans(sized(&spans[..], size))
        };
        shape
    }
    /// From where to where a part of the row reaches.
    pub fn reach(&self, part: Range<usize>) -> (f32, f32) {
        let end = |at| Cursor::new(0, self.there(at));
        let run = self.drawn.buffer().layout_runs().next();
        let reach = run.and_then(|run| run.highlight(end(part.start), end(part.end)));
        reach.map_or((0., 0.), |(x, wide)| (x, x + wide))
    }
    /// The place in the row that is next to this one on the screen.
    pub fn place(&self, x: f32) -> usize {
        if x <= 0. {
            return 0;
        }
        if let Some(at) = self.letter_at(x) {
            return self.back(at);
        }
        let hit = self.drawn.hit_test(Point::new(x, LINE / 2.));
        hit.map_or(0, |Hit::CharOffset(at)| self.back(at))
    }
    /// A fallback face can draw several glyphs for one letter. Testing each
    /// separately takes the pointer back to the beginning at every glyph.
    fn letter_at(&self, x: f32) -> Option<usize> {
        let run = self.drawn.buffer().layout_runs().next()?;
        if simple(run.text) {
            return None;
        }
        let hit = run.glyphs.iter().find(|g| g.x <= x && x <= g.x + g.w)?;
        let at = hit.start.max(self.lead);
        let mut found = None;
        walk(run.text, |letter, _| {
            if letter.contains(&at) {
                found = Some(letter)
            }
        });
        let letter = found?;
        // Leave ligatures spanning several letters to the renderer.
        if hit.end > letter.end {
            return None;
        }
        let mut glyphs = run
            .glyphs
            .iter()
            .filter(|g| g.start < letter.end && g.end > letter.start);
        let first = glyphs.next()?;
        let last = glyphs.next_back().unwrap_or(first);
        let right = x >= first.x.midpoint(last.x + last.w);
        let past = right != first.level.is_rtl();
        Some(if past { letter.end } else { letter.start })
    }
    /// The place in what is drawn for one in the row.
    fn there(&self, at: usize) -> usize {
        // The shaper can fold LEFT into the first visible glyph. Include it
        // whenever that glyph is coloured or selected.
        if at == 0 {
            return 0;
        }
        self.lead + at + self.tabs.partition_point(|&tab| tab < at) * (TAB - 1)
    }
    /// The other way round. A place inside a tab goes to its nearer end.
    fn back(&self, at: usize) -> usize {
        let at = at.saturating_sub(self.lead);
        for (i, &tab) in self.tabs.iter().enumerate() {
            let start = tab + i * (TAB - 1);
            if at < start + TAB {
                let into = at.saturating_sub(start);
                return at.min(start) - i * (TAB - 1) + usize::from(2 * into >= TAB);
            }
        }
        at - self.tabs.len() * (TAB - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::letters::column, *};

    fn plain(text: &str) -> Shape {
        Shape::new(text, &[], f32::INFINITY)
    }

    #[test]
    fn places_are_found_where_they_are_drawn() {
        for text in ["let ağaç = 1;", "\tif x {\t// not", "a\t", "\t\t", ""] {
            let shape = plain(text);
            for (at, c) in text.char_indices() {
                let (from, to) = shape.reach(at..at + c.len_utf8());
                let wide = if c == '\t' { 4. } else { 1. };
                assert!((to - from - wide * column()).abs() < 0.1, "{text}: {at}");
                let near = 0.3 * (to - from);
                assert_eq!(shape.place(from + near), at, "{text}");
                assert_eq!(shape.place(to - near), at + c.len_utf8(), "{text}");
            }
            assert_eq!(shape.place(9999.), text.len());
            assert_eq!(shape.place(-5.), 0);
        }
    }

    #[test]
    fn colours_move_no_letter() {
        let text = "\tlet ağaç = \"kök\"; // 日本";
        let word = text.find("ağaç").unwrap();
        let quote = text.find('"').unwrap();
        let parts = [
            (1..4, Color::WHITE),
            (word..word + 6, Color::BLACK),
            (quote..quote + 6, Color::WHITE),
        ];
        let painted = Shape::new(text, &parts, f32::INFINITY);
        let plain = plain(text);
        for (at, _) in text.char_indices() {
            let (a, b) = (painted.reach(0..at), plain.reach(0..at));
            assert!((a.1 - b.1).abs() < 0.1, "{at}: {a:?} {b:?}");
        }
    }

    #[test]
    fn code_is_read_from_the_left_whatever_it_says() {
        assert_eq!(plain("שלום").place(0.), 0);
        let text = "\t\"שלום\": sayi, // son";
        for shape in [
            plain(text),
            Shape::new(text, &[(1..11, Color::WHITE)], f32::INFINITY),
        ] {
            let at = |part: &str| {
                let from = text.find(part).unwrap();
                shape.reach(from..from + part.len())
            };
            let near = |a: f32, b: f32| (a - b).abs() < 0.1;
            assert!(near(at("\t").0, 0.) && near(at("\t").1, 4. * column()));
            assert!(near(at("\"שלום\"").0, 4. * column()));
            assert!(at("\"שלום\"").1 < at("sayi").0 && at("sayi").1 < at("// son").0);
            assert!(near(at("// son").1, shape.drawn.min_width()));
            assert_eq!((shape.place(0.), shape.place(9999.)), (0, text.len()));
            let word = text.find("sayi").unwrap();
            assert_eq!(shape.place(at("sayi").0 + 1.), word);
        }
    }

    #[test]
    fn the_first_quote_beside_a_direction_mark_can_be_selected() {
        let text = "\"א\": 1, ";
        for shape in [
            plain(text),
            Shape::new(text, &[(0..4, Color::WHITE)], f32::INFINITY),
        ] {
            let (from, to) = shape.reach(0..1);
            assert!(from.abs() < 0.1 && to > from, "{from}..{to}");
            assert_eq!(shape.place(0.3 * to), 0);
            assert_eq!(shape.place(0.7 * to), 1);
        }
    }

    #[test]
    fn a_modifier_drawn_beside_its_letter_has_one_midpoint() {
        let shape = plain("x\ta🏽y");
        let (from, to) = shape.reach(2..7);
        let near = 0.4 * (to - from);
        assert_eq!(shape.place(from + near), 2);
        assert_eq!(shape.place(to - near), 7);
    }

    #[test]
    fn a_letter_of_several_parts_is_never_split() {
        let text = "g\u{306}a👍🏽b";
        let shape = plain(text);
        let whole = shape.reach(0..text.len()).1;
        let mut found = Vec::new();
        let mut x = 0.;
        while x < whole + 5. {
            found.push(shape.place(x));
            x += 1.
        }
        found.dedup();
        assert_eq!(found, [0, 3, 4, 12, 13]);
    }
}
