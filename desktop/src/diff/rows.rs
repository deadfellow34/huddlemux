//! How the lines of a page fall into rows. A long line goes on in further
//! rows when it has to stay within a width.
use super::{
    letters::{column, walk, width},
    page::Page,
};
use std::ops::Range;

/// Columns after which a line is broken in any case. Nobody scrolls further
/// sideways, and a minified file would be one row of a million letters.
const MOST: f32 = 1000.;
/// Columns that a row keeps in the narrowest window.
const LEAST: f32 = 8.;
/// Spaces may reach over the end of a row by this many columns.
const HANG: f32 = 40.;

struct Row {
    line: usize,
    /// Where it begins in the text of the page.
    from: usize,
}
#[derive(Default)]
pub struct Rows {
    rows: Vec<Row>,
    /// The first row of every block, and behind them the number of rows.
    firsts: Vec<usize>,
    /// Width of the longest row.
    pub widest: f32,
    /// Room for a row.
    wide: f32,
}
impl Rows {
    /// The rows of the first `lines` lines. Without a width they are as long
    /// as their lines.
    pub fn new(page: &Page, lines: usize, wide: Option<f32>) -> Self {
        let most = MOST * column();
        let wide = wide.map_or(most, |wide| wide.clamp(LEAST * column(), most));
        let lines = lines.min(page.lines.len());
        let mut all = Self {
            rows: Vec::with_capacity(lines),
            firsts: Vec::with_capacity(page.blocks.len() + 1),
            widest: 0.,
            wide,
        };
        let mate = page.mate();
        for block in &page.blocks {
            all.firsts.push(all.rows.len());
            for line in block.lines.start..block.lines.end.min(lines) {
                let first = all.rows.len();
                let from = page.lines[line].from;
                all.rows.push(Row { line, from });
                let own = page.width(line);
                if own > wide {
                    let more = |at| Row {
                        line,
                        from: from + at,
                    };
                    cut(page.code(line), wide, |at| all.rows.push(more(at)))
                }
                // The line beside it may need more rows.
                let beside = mate.as_ref().map_or(0, |mate| count(mate, line, wide));
                let taken = all.rows.len() - first;
                let from = page.line(line).end;
                all.rows.extend((taken..beside).map(|_| Row { line, from }));
                all.widest = all.widest.max(own.min(wide))
            }
        }
        all.firsts.push(all.rows.len());
        all
    }
    pub fn count(&self) -> usize {
        self.rows.len()
    }
    /// The rows of a block.
    pub fn block(&self, block: usize) -> Range<usize> {
        self.firsts[block]..self.firsts[block + 1]
    }
    /// The block of a row.
    pub fn block_at(&self, row: usize) -> usize {
        // Blocks without rows share the first row of the next one.
        let after = self.firsts.partition_point(|&first| first <= row);
        after
            .saturating_sub(1)
            .min(self.firsts.len().saturating_sub(2))
    }
    pub fn line(&self, row: usize) -> usize {
        self.rows[row].line
    }
    /// A row that begins its line, and has its number.
    pub fn begins(&self, row: usize) -> bool {
        row == 0 || self.rows[row - 1].line != self.rows[row].line
    }
    /// The first row of a line.
    pub fn of_line(&self, line: usize) -> usize {
        self.rows.partition_point(|row| row.line < line)
    }
    /// The row around a place of the text. The place between two rows of one
    /// line belongs to the second.
    pub fn of_place(&self, at: usize) -> usize {
        let after = self.rows.partition_point(|row| row.from <= at);
        after.saturating_sub(1)
    }
    /// The part of the text in a row.
    pub fn text(&self, page: &Page, row: usize) -> Range<usize> {
        let end = match self.rows.get(row + 1) {
            Some(next) if next.line == self.rows[row].line => next.from,
            _ => page.line(self.rows[row].line).end,
        };
        self.rows[row].from..end
    }
    /// How far a row is moved in. Further rows of a line stand under its text.
    pub fn indent(&self, page: &Page, row: usize) -> f32 {
        if self.begins(row) {
            return 0.;
        }
        indent(page.code(self.line(row)), self.wide)
    }
}
/// How many rows a line takes.
fn count(page: &Page, line: usize, wide: f32) -> usize {
    let mut rows = 1;
    if page.width(line) > wide {
        cut(page.code(line), wide, |_| rows += 1)
    }
    rows
}
/// Every frame asks for this, and a line can be nothing but spaces. So it
/// reads no more of them than can count.
fn indent(line: &str, wide: f32) -> f32 {
    let (most, mut sum) = (wide / 3., 0.);
    for (at, c) in line.char_indices().take(MOST as usize) {
        if sum >= most || !c.is_whitespace() {
            break;
        }
        sum += width(&line[at..at + c.len_utf8()], c)
    }
    sum.min(most)
}
/// Tells where a line goes on in a further row: behind a space when there is
/// one in the second half of the row, or else between two letters.
fn cut(line: &str, wide: f32, mut each: impl FnMut(usize)) {
    let further = wide - indent(line, wide);
    let mut room = wide;
    // How long the row is up to here, and up to the last word in it.
    let (mut long, mut word) = (0., None);
    let (mut blank, mut inked) = (false, false);
    walk(line, |at, c| {
        let letter = &line[at.clone()];
        let own = width(letter, c);
        // One with a mark over it can be seen.
        let space = letter.trim_start().is_empty();
        if blank && !space && inked {
            word = Some((at.start, long))
        }
        let hang = if space { HANG * column() } else { 0. };
        // A very wide letter may not even fit behind its word.
        while long > 0. && long + own > room + hang {
            let (from, before) = word
                .filter(|(_, before)| *before > room / 2.)
                .unwrap_or((at.start, long));
            each(from);
            long -= before;
            (room, word) = (further, None)
        }
        (blank, inked) = (space, inked || !space);
        long += own
    })
}

#[cfg(test)]
mod tests {
    use super::super::{letters::span, patch::read};
    use super::*;
    use std::sync::Arc;

    fn page(lines: &[&str]) -> Arc<Page> {
        let patch: String = lines.iter().map(|line| format!("+{line}\n")).collect();
        let head = format!("--- a/x\n+++ b/x\n@@ -0,0 +1,{} @@\n", lines.len());
        read(&(head + &patch)).0[0].page()
    }
    /// The rows of a text in a width of so many columns.
    fn broken(line: &str, columns: f32) -> Vec<String> {
        let page = page(&[line]);
        // A little more than the columns, as after a division.
        let rows = Rows::new(&page, 1, Some((columns + 0.01) * column()));
        let text = |row| page.text[rows.text(&page, row)].to_owned();
        (0..rows.count()).map(text).collect()
    }

    #[test]
    fn a_long_line_goes_on_behind_a_space() {
        assert_eq!(broken("bir iki üç dört", 15.), ["bir iki üç dört"]);
        assert_eq!(broken("bir iki üç dört", 14.), ["bir iki üç ", "dört"]);
        // A space may hang over the end, and never begins the next row.
        assert_eq!(broken("bir ikiler üç", 10.), ["bir ikiler ", "üç"]);
        // No short row before a long word.
        assert_eq!(
            broken("a bcdefghijklmnopq", 10.),
            ["a bcdefghi", "jklmnopq"]
        );
    }

    #[test]
    fn a_space_with_a_mark_is_no_space() {
        let line = "bir iki".to_owned() + &" \u{1f3fb}".repeat(9);
        for row in broken(&line, 20.) {
            assert!(span(row.trim_end()) <= 20.1 * column(), "{row}")
        }
    }

    #[test]
    fn further_rows_stand_under_the_text_of_the_line() {
        let page = page(&["    bir iki üç dört beş"]);
        let rows = Rows::new(&page, 1, Some(16.01 * column()));
        assert_eq!(rows.count(), 2);
        assert_eq!(rows.indent(&page, 0), 0.);
        assert!((rows.indent(&page, 1) - 4. * column()).abs() < 0.01);
        // Not deeper than a third of the room.
        let deep = super::tests::page(&["\t\t\t\tbir iki üç dört beş"]);
        let rows = Rows::new(&deep, 1, Some(18. * column()));
        assert!((rows.indent(&deep, 1) - 6. * column()).abs() < 0.01);
        // Keep the ideographic space and force wrapping even on systems
        // without a Japanese font, where the fallback glyphs can be narrow.
        let wide =
            super::tests::page(&["\u{3000}日本語のテキスト日本語のテキスト 123456789012345678901"]);
        let rows = Rows::new(&wide, 1, Some(20. * column()));
        assert!(rows.count() > 1);
        assert!((rows.indent(&wide, 1) - span("\u{3000}")).abs() < 0.01);
    }

    #[test]
    fn nothing_is_lost_and_no_row_is_too_wide() {
        for line in [
            "  let ağaç = topla(birinci_değer, ikinci_değer, üçüncü_değer);",
            "\tif x {\treturn \"日本語のテキスト日本語のテキスト\" }",
            "g\u{306}g\u{306}g\u{306}g\u{306}g\u{306}g\u{306}g\u{306}g\u{306}g\u{306}g\u{306}",
            "🇹🇷🇹🇷🇹🇷🇹🇷👍🏽👍🏽👍🏽👍🏽❤\u{fe0f}❤\u{fe0f}❤\u{fe0f}",
            "a                                                                      b",
            "                                                                       b",
        ] {
            for columns in 8..40 {
                let wide = columns as f32 * column();
                let page = page(&[line]);
                let rows = Rows::new(&page, 1, Some(wide));
                let mut whole = String::new();
                for row in 0..rows.count() {
                    let text = &page.text[rows.text(&page, row)];
                    let own = rows.indent(&page, row) + span(text.trim_end());
                    assert!(own <= wide + 0.1, "{line}: {own} in {wide}");
                    assert!(!text.starts_with('\u{306}') && !text.is_empty());
                    whole += text
                }
                assert_eq!(whole, page.text);
            }
        }
    }

    #[test]
    fn places_find_their_rows() {
        let page = page(&["bir iki üç dört", "", "beş"]);
        let rows = Rows::new(&page, 3, Some(9. * column()));
        assert_eq!(rows.count(), 4);
        let begins: Vec<_> = (0..4).map(|row| rows.begins(row)).collect();
        assert_eq!(begins, [true, false, true, true]);
        assert_eq!((rows.of_line(1), rows.of_line(2)), (2, 3));
        for row in 0..rows.count() {
            assert_eq!(rows.of_place(rows.text(&page, row).start), row);
        }
        assert_eq!(rows.block(0), 0..4);
        // Only some of the lines are shown.
        assert_eq!(Rows::new(&page, 1, None).count(), 1);
        assert_eq!(Rows::new(&page, 0, None).count(), 0);
    }

    #[test]
    fn a_minified_line_is_broken_even_without_a_width() {
        let line = "x".repeat(2500);
        let page = page(&[&line, "kısa"]);
        let rows = Rows::new(&page, 2, None);
        assert_eq!(rows.count(), 4);
        assert!((rows.widest - MOST * column()).abs() < 1.);
    }
}
