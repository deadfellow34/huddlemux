//! What is selected of a page. Its ends are places in the text of the page, so
//! several lines are nothing special, and the copy is a part of that text:
//! numbers and signs were never in it.
use super::{letters, page::Page, words};
use std::ops::Range;

/// What a selection grows by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Letter,
    Word,
    Line,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Select {
    /// Where it began: a place, or the word or the line around it.
    begun: Range<usize>,
    /// The end that moves with the pointer and with the keys.
    end: usize,
}
impl Select {
    pub fn new(page: &Page, at: usize, unit: Unit) -> Self {
        let begun = around(page, at, unit);
        Self {
            end: begun.end,
            begun,
        }
    }
    pub fn range(&self) -> Range<usize> {
        if self.end < self.begun.start {
            return self.end..self.begun.end;
        }
        self.begun.start..self.end.max(self.begun.end)
    }
    /// Takes everything up to a place, and what it began with.
    pub fn reach(&mut self, page: &Page, at: usize, unit: Unit) {
        let part = around(page, at, unit);
        self.end = if part.start < self.begun.start {
            part.start
        } else {
            part.end
        }
    }
    /// The end that the keys move. From here on they can also shrink the word
    /// that the selection began with.
    pub fn loose(&mut self) -> usize {
        let Range { start, end } = self.range();
        let (still, moving) = if self.end < self.begun.start {
            (end, start)
        } else {
            (start, end)
        };
        self.begun = still..still;
        self.end = moving;
        moving
    }
    pub fn turn_to(&mut self, at: usize) {
        self.end = at
    }
}
fn around(page: &Page, at: usize, unit: Unit) -> Range<usize> {
    let line = page.line(page.line_at(at));
    match unit {
        Unit::Letter => at..at,
        Unit::Word => word(&page.text[line.clone()], at - line.start, line.start),
        Unit::Line => line,
    }
}
/// The word around a place, or the space or the sign there.
fn word(line: &str, at: usize, from: usize) -> Range<usize> {
    let words = words::split(line);
    let blank = |i: usize| line[words[i].clone()].trim().is_empty();
    let after = words.partition_point(|word| word.start <= at);
    let Some(this) = after.checked_sub(1) else {
        return from..from;
    };
    let (mut first, mut last) = (this, this);
    // Several spaces belong together, every other sign stands alone.
    while blank(this) && first > 0 && blank(first - 1) {
        first -= 1
    }
    while blank(this) && last + 1 < words.len() && blank(last + 1) {
        last += 1
    }
    from + words[first].start..from + words[last].end
}
/// Where a key leads from a place.
pub fn next(page: &Page, at: usize, ahead: bool, unit: Unit) -> usize {
    let line = page.line(page.line_at(at));
    let (code, here) = (&page.text[line.clone()], at - line.start);
    let real = |word: &Range<usize>| code[word.clone()].contains(char::is_alphanumeric);
    let words = || words::split(code).into_iter().filter(real);
    match (unit, ahead) {
        (Unit::Line, false) => line.start,
        (Unit::Line, true) => line.end,
        // The break between two lines is a letter too.
        (_, false) if at == line.start => at.saturating_sub(1),
        (_, true) if at == line.end => (at + 1).min(page.text.len()),
        (Unit::Letter, false) => line.start + letters::before(code, here),
        (Unit::Letter, true) => line.start + letters::after(code, here),
        (Unit::Word, false) => {
            let before = words().take_while(|word| word.start < here).last();
            line.start + before.map_or(0, |word| word.start)
        }
        (Unit::Word, true) => {
            let after = words().find(|word| word.end > here);
            line.start + after.map_or(code.len(), |word| word.end)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::patch::read;
    use super::*;
    use std::sync::Arc;

    fn page() -> Arc<Page> {
        // let ağaç = kök;
        //     (empty)
        //     sag̃lam  yol
        let patch =
            "--- a/x\n+++ b/x\n@@ -1 +1,3 @@\n-let ağaç = kök;\n+\n+  sag\u{306}lam   yol()\n";
        read(patch).0[0].page()
    }
    fn at(page: &Page, words: &str) -> usize {
        page.text.find(words).unwrap()
    }

    #[test]
    fn a_selection_grows_in_both_ways_from_where_it_began() {
        let page = page();
        let part = |select: &Select| page.text[select.range()].to_owned();
        let mut select = Select::new(&page, at(&page, "ağaç"), Unit::Letter);
        assert!(select.range().is_empty());
        select.reach(&page, at(&page, " ="), Unit::Letter);
        assert_eq!(part(&select), "ağaç");
        select.reach(&page, 0, Unit::Letter);
        assert_eq!(part(&select), "let ");
        // Over several lines, also over an empty one.
        select.reach(&page, at(&page, "yol"), Unit::Letter);
        assert_eq!(part(&select), "ağaç = kök;\n\n  sag\u{306}lam   ");
    }

    #[test]
    fn words_and_lines_are_taken_whole() {
        let page = page();
        let part = |select: &Select| page.text[select.range()].to_owned();
        let mut select = Select::new(&page, at(&page, "aç"), Unit::Word);
        assert_eq!(part(&select), "ağaç");
        select.reach(&page, at(&page, "ök"), Unit::Word);
        assert_eq!(part(&select), "ağaç = kök");
        // Backwards the word that it began with stays in it.
        select.reach(&page, 1, Unit::Word);
        assert_eq!(part(&select), "let ağaç");
        let spaces = Select::new(&page, at(&page, "  yol"), Unit::Word);
        assert_eq!(part(&spaces), "   ");
        let end = Select::new(&page, page.text.len(), Unit::Word);
        assert_eq!(part(&end), ")");
        let mut line = Select::new(&page, at(&page, "aç"), Unit::Line);
        assert_eq!(part(&line), "let ağaç = kök;");
        line.reach(&page, at(&page, "yol"), Unit::Line);
        assert_eq!(part(&line), page.text);
        // An empty line has no word and no letter.
        let empty = at(&page, "\n\n") + 1;
        assert!(Select::new(&page, empty, Unit::Word).range().is_empty());
    }

    #[test]
    fn keys_move_one_end() {
        let page = page();
        let mut select = Select::new(&page, at(&page, "ğaç"), Unit::Word);
        let from = select.loose();
        select.turn_to(next(&page, from, false, Unit::Letter));
        assert_eq!(&page.text[select.range()], "ağa");
        // A letter of two parts is one step.
        let sound = at(&page, "g\u{306}");
        assert_eq!(next(&page, sound, true, Unit::Letter), sound + 3);
        assert_eq!(next(&page, sound + 3, false, Unit::Letter), sound);
        // Steps lead over the end of a line and stop at the end of the page.
        let end = at(&page, "\n");
        assert_eq!(next(&page, end, true, Unit::Letter), end + 1);
        assert_eq!(next(&page, end + 1, false, Unit::Letter), end);
        assert_eq!(next(&page, 0, false, Unit::Letter), 0);
        let last = page.text.len();
        assert_eq!(next(&page, last, true, Unit::Letter), last);
        // Words, and the ends of a line.
        let tree = at(&page, "ağaç");
        assert_eq!(next(&page, tree, true, Unit::Word), at(&page, " ="));
        assert_eq!(next(&page, at(&page, "="), false, Unit::Word), tree);
        assert_eq!(next(&page, end - 1, true, Unit::Word), end);
        assert_eq!(next(&page, tree, true, Unit::Line), end);
        assert_eq!(next(&page, tree, false, Unit::Line), 0);
    }

    #[test]
    fn every_place_of_a_page_can_be_left_by_every_key() {
        let page = page();
        for (at, _) in page.text.char_indices().chain([(page.text.len(), ' ')]) {
            for unit in [Unit::Letter, Unit::Word, Unit::Line] {
                for ahead in [false, true] {
                    let to = next(&page, at, ahead, unit);
                    assert!(page.text.is_char_boundary(to));
                    assert!(if ahead { to >= at } else { to <= at });
                    let mut select = Select::new(&page, at, unit);
                    select.reach(&page, to, unit);
                    assert!(page.text.get(select.range()).is_some());
                }
            }
        }
    }
}
