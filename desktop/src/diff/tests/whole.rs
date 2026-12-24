//! Nothing of a line may hide behind the right edge, whatever letters it has:
//! somebody decides about a change by what the card shows.
use super::{
    super::{TEXT, state::Wish},
    *,
};
use iced::advanced::text::Paragraph as _;

/// Letters that need more than a column each, or more room beside each other
/// than alone, and some that are read from the right.
const WIDE: [&str; 13] = [
    "\u{1f1}",
    "\u{1c4}",
    "˂",
    "هآ",
    "ᠧ᠃",
    "\u{302e}〻",
    "ղչ",
    "\u{fdfd}",
    "\u{12219}",
    "🇹🇷",
    "日本",
    "א",
    "\"א\": 1, ",
];

/// A row as it is drawn.
#[derive(Debug)]
struct Seen {
    /// Where its letters begin and end behind the numbers, and their room.
    from: f32,
    to: f32,
    room: f32,
    size: f32,
    text: String,
}
impl Seen {
    fn whole(&self) -> bool {
        // Letters that nobody can read hide just as well.
        let clear = self.size > 0.5 * TEXT;
        self.from.abs() < 1. && self.from < self.to && self.to <= self.room && clear
    }
}
impl Stage {
    /// Shows one new line, broken to the width of the window.
    fn line(line: &str) -> Self {
        let mut s = Self::new(&format!("--- a/a\n+++ b/a\n@@ -0,0 +1 @@\n+{line}\n"));
        s.wrap = true;
        s.view();
        s
    }
    fn rows(&self) -> Vec<Seen> {
        let state = self.state();
        let mut rows = Vec::new();
        let all = 0..state.rows.count();
        state.each(all, Point::ORIGIN, Ink::palette(0, true), |row, shape| {
            let text = &state.page.text[state.rows.text(&state.page, row)];
            let start = state.columns.code + state.rows.indent(&state.page, row);
            let (from, to) = shape.reach(0..text.trim_end().len());
            rows.push(Seen {
                from,
                to,
                room: ROOM - start,
                size: shape.drawn.size().0,
                text: text.to_owned(),
            })
        });
        rows
    }
}

#[test]
fn a_row_is_drawn_whole() {
    for letters in WIDE {
        for line in [
            letters.repeat(90),
            format!("{} rm -r son", letters.repeat(45)),
            format!("    {letters}").repeat(30),
        ] {
            let rows = Stage::line(&line).rows();
            for row in &rows {
                assert!(row.whole(), "{letters}: {row:?}")
            }
            let whole: String = rows.into_iter().map(|row| row.text).collect();
            assert_eq!(whole, line);
        }
    }
}

#[test]
fn a_letter_without_an_end_hides_no_other() {
    // A face of macOS says that this one goes on for ever. With a sign behind
    // it that asks for a picture, its width is not even a number.
    for letter in ["\u{e810}", "\u{e810}\u{fe0f}"] {
        for before in ["a = 1;", &"kelime ".repeat(7), &"kelime".repeat(7)] {
            let line = format!("{before}son{letter}; rm -r {}", "son ".repeat(90));
            let mut s = Stage::line(&line);
            for wrap in [true, false] {
                s.wrap = wrap;
                s.draw(Rectangle::with_size(VIEW));
                assert!(s.state().size.width.is_finite());
                let rows = s.rows();
                for row in rows.iter().filter(|row| wrap && row.text != letter) {
                    assert!(row.whole() && row.size == TEXT, "{row:?}")
                }
                let whole: String = rows.into_iter().map(|row| row.text).collect();
                assert_eq!(whole, line);
            }
        }
    }
}

#[test]
fn marks_push_nothing_over_the_edge() {
    let marks = "\u{31e}\u{312}".repeat(60);
    for line in [
        format!("a = 1 #ไa{marks}; rm -r son"),
        format!("a = 1 #ไ {marks}ไ; rm -r son"),
        format!("a = 1 #ไ{}; rm -r son", "x\u{31e}".repeat(60)),
    ] {
        let rows = Stage::line(&line).rows();
        for row in &rows {
            assert!(row.to <= row.room && row.size == TEXT, "{row:?}")
        }
        let whole: String = rows.into_iter().map(|row| row.text).collect();
        assert_eq!(whole, line);
    }
}

#[test]
fn a_narrow_window_makes_no_letter_smaller() {
    let page = file(PATCH).page();
    let wish = |room| Wish {
        lines: 99,
        room,
        wrap: true,
        bar: BAR,
        bare: false,
    };
    for room in [0., 40., 120., 200., ROOM] {
        let mut state = State::new(page.clone());
        state.lay_out(wish(room), Vec::new());
        let all = 0..state.rows.count();
        state.each(all, Point::ORIGIN, Ink::palette(0, true), |_, shape| {
            assert_eq!(shape.drawn.size().0, TEXT, "{room}")
        });
    }
}
