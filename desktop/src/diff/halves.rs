//! A patch in two columns, the old lines beside the new ones. Each column is a page of its
//! own, so it has a selection of its own too: a copy holds one version and never both.
//! Lines without a partner stand beside a gap, and a line that needs more rows than its
//! partner makes room for it.
use super::{
    BAR, LINE, Look, bar,
    between::{Ask, Between},
    code::Code,
    page::{Line, Numbers, Page},
    patch::{File, Kind},
    state, tints,
};
use crate::{
    app::Msg,
    theme::{Ink, surface},
    view::El,
};
use iced::{
    Color,
    Length::{Fill, Shrink},
    widget::{container, row, space},
};
use std::{
    ops::Range,
    rc::Rc,
    sync::{Arc, Weak},
};

/// Below this width neither column has room for the lines of a program.
pub const ROOM: f32 = 700.;
/// The line between the columns.
const BETWEEN: f32 = 1.;

/// Two lines that stand beside each other, by their places in the page.
type Pair = [Option<usize>; 2];

pub struct Halves {
    pub old: Arc<Page>,
    pub new: Arc<Page>,
    /// The first line of the page that each pair shows.
    firsts: Vec<usize>,
}
impl Halves {
    pub fn new(page: &Arc<Page>) -> Self {
        let blocks: Vec<Vec<Pair>> = page
            .blocks
            .iter()
            .map(|b| pairs(page, b.lines.clone()))
            .collect();
        let first = |pair: &Pair| pair[0].or(pair[1]).unwrap_or_default();
        let firsts = blocks.iter().flatten().map(first).collect();
        let mut new = None;
        // Each of them knows the other one, and neither keeps it alive.
        let old = Arc::new_cyclic(|old: &Weak<Page>| {
            let other = Arc::new(Page::half(page, &blocks, Numbers::New, old.clone()));
            let mate = Arc::downgrade(&other);
            new = Some(other);
            Page::half(page, &blocks, Numbers::Old, mate)
        });
        let new = new.expect("the other half");
        Self { old, new, firsts }
    }
    /// Whether these are the halves of this page.
    pub fn of(&self, page: &Arc<Page>) -> bool {
        let source = self.old.source.as_ref();
        source.is_some_and(|(whole, _)| Arc::ptr_eq(whole, page))
    }
    /// How many pairs show the first lines of the page.
    fn reach(&self, lines: usize) -> usize {
        self.firsts.partition_point(|&first| first < lines)
    }
}
/// Changed lines stand beside each other in their order, as far as there are two of them.
fn pairs(page: &Page, lines: Range<usize>) -> Vec<Pair> {
    let mut all = Vec::new();
    let (mut gone, mut come) = (Vec::new(), Vec::new());
    let settle = |gone: &mut Vec<usize>, come: &mut Vec<usize>, all: &mut Vec<Pair>| {
        for i in 0..gone.len().max(come.len()) {
            all.push([gone.get(i).copied(), come.get(i).copied()])
        }
        gone.clear();
        come.clear()
    };
    for i in lines {
        match page.lines[i].kind {
            Kind::Removed => {
                // These follow added ones, so they belong to the next change.
                if !come.is_empty() {
                    settle(&mut gone, &mut come, &mut all)
                }
                gone.push(i)
            }
            Kind::Added | Kind::Either => come.push(i),
            Kind::Same => {
                settle(&mut gone, &mut come, &mut all);
                all.push([Some(i), Some(i)])
            }
        }
    }
    settle(&mut gone, &mut come, &mut all);
    all
}
impl Page {
    fn half(from: &Arc<Page>, blocks: &[Vec<Pair>], numbers: Numbers, mate: Weak<Page>) -> Self {
        let side = usize::from(numbers == Numbers::New);
        let mut half = Page::bare(numbers);
        let mut lines = Vec::new();
        for (block, pairs) in from.blocks.iter().zip(blocks) {
            let start = half.lines.len();
            for pair in pairs {
                let line = pair[side];
                let gap = Line {
                    kind: Kind::Same,
                    old: 0,
                    new: 0,
                    from: 0,
                    gap: true,
                };
                let own = line.map_or(gap, |i| from.lines[i]);
                half.put(own, line.map_or("", |i| from.code(i)));
                lines.push(line)
            }
            half.blocks.push(block.over(start..half.lines.len()))
        }
        half.source = Some((from.clone(), lines));
        half.mate = Some(mate);
        half
    }
}

impl File {
    /// Its old and new lines can stand beside each other: it has both, and no conflict.
    pub fn pairs(&self) -> bool {
        self.hunks.iter().all(|hunk| hunk.part.is_none()) && self.page().both()
    }
}
/// What both columns ask about chosen lines.
type Shared<'a> = Rc<dyn Fn(&Page, Range<usize>) -> Msg + 'a>;
/// The lines of the whole patch from the first to the last of these. A gap is none.
fn spans(lines: &[Option<usize>], at: Range<usize>) -> Range<usize> {
    let own = || lines.get(at.clone()).into_iter().flatten().flatten();
    let first = own().min().copied().unwrap_or_default();
    first..own().max().map_or(first, |last| last + 1)
}
/// The blocks of a file in two columns.
/// `take` hears about chosen lines as those of the whole patch.
pub(super) fn body<'a>(file: &File, look: Look<'a, '_>, take: Option<Ask<'a>>, c: Ink) -> El<'a> {
    let halves = file.halves();
    let take: Option<Shared<'a>> = take.map(Rc::from);
    let shown = halves.reach(look.shown as usize);
    let half = ((look.room - BETWEEN) / 2.).floor();
    let look = Look { room: half, ..look };
    let count = halves
        .old
        .blocks
        .iter()
        .take_while(|b| b.lines.start < shown)
        .count();
    let bars: Vec<_> = (0..count).map(|i| bar(file, i, &look, c)).collect();
    let bare = bars.first().is_some_and(Option::is_none);
    // The words over a block stand at the left, their ground goes on at the right.
    let blank = |_: usize| -> El<'a> {
        container(space().width(Fill).height(Fill))
            .style(move |_| surface(tints::bar(c), Color::TRANSPARENT, 0.))
            .into()
    };
    let right = (usize::from(bare)..count).map(blank).collect();
    let column = |page: &Arc<Page>, bars| {
        let code = Code {
            page: page.clone(),
            cards: Vec::new(),
            bars,
            take: None,
            wish: state::Wish {
                lines: shown,
                room: half,
                wrap: true,
                bar: if look.tools.is_some() { BAR } else { LINE },
                bare,
            },
            mark: look.mark,
            c,
        };
        let whole = page.source.clone();
        let own = take.clone().zip(whole).map(|(take, (whole, lines))| {
            Box::new(move |_: &Page, at: Range<usize>| take(&whole, spans(&lines, at))) as Ask<'a>
        });
        let between = Between {
            loose: Vec::new(),
            cards: Vec::new(),
            take: own,
        };
        container(El::from(code.with(between))).width(half)
    };
    let left = column(&halves.old, bars.into_iter().flatten().collect());
    let between = container(space().width(BETWEEN).height(Fill))
        .style(move |_| surface(c.edge, Color::TRANSPARENT, 0.));
    row![left, between, column(&halves.new, right)]
        .height(Shrink)
        .into()
}

#[cfg(test)]
mod tests {
    use super::super::{letters::column, patch::read, rows::Rows, state::State};
    use super::*;

    const PATCH: &str = "--- a/a.rs\n+++ b/a.rs\n@@ -1,5 +1,6 @@\n bir\n-iki\n-üç\n+iki buçuk\n+üç\n+dört\n beş\n-altı\n yedi\n@@ -20,2 +21,1 @@\n yirmi\n-gitti\n";

    fn halves(patch: &str) -> Halves {
        Halves::new(&read(patch).0[0].page())
    }
    fn lines(page: &Page) -> Vec<(u32, u32, &str)> {
        let line = |i: usize| (page.lines[i].old, page.lines[i].new, page.code(i));
        (0..page.lines.len()).map(line).collect()
    }

    #[test]
    fn changed_lines_stand_beside_each_other() {
        let both = halves(PATCH);
        let words = |page: &Page| -> Vec<String> {
            lines(page)
                .iter()
                .map(|(_, _, code)| (*code).to_owned())
                .collect()
        };
        let old = [
            "bir", "iki", "üç", "", "beş", "altı", "yedi", "yirmi", "gitti",
        ];
        let new = [
            "bir",
            "iki buçuk",
            "üç",
            "dört",
            "beş",
            "",
            "yedi",
            "yirmi",
            "",
        ];
        assert_eq!(
            (words(&both.old), words(&both.new)),
            (
                old.map(String::from).to_vec(),
                new.map(String::from).to_vec()
            )
        );
        let gaps = |page: &Page| -> Vec<usize> {
            let all = page.lines.iter().enumerate().filter(|(_, l)| l.gap);
            all.map(|(i, _)| i).collect()
        };
        assert_eq!((gaps(&both.old), gaps(&both.new)), (vec![3], vec![5, 8]));
        // Every line keeps its number, and the blocks stay side by side.
        assert_eq!(lines(&both.old)[7].0, 20);
        assert_eq!(lines(&both.new)[7].1, 21);
        for half in [&both.old, &both.new] {
            assert_eq!(half.blocks[1].lines, 7..9);
            assert!(!half.both());
        }
    }
    #[test]
    fn as_many_pairs_as_lines_are_wanted() {
        let both = halves(PATCH);
        // The first three lines of the patch stand in three pairs.
        assert_eq!([both.reach(3), both.reach(4), both.reach(0)], [3, 3, 0]);
        assert_eq!(both.reach(usize::MAX), 9);
    }
    #[test]
    fn the_colours_are_those_of_the_whole_patch() {
        let page = read(PATCH).0[0].page();
        let both = Halves::new(&page);
        let line = both.new.line(1);
        let changed: Vec<_> = both
            .new
            .changed(0, &line)
            .iter()
            .map(|at| &both.new.text[at.clone()])
            .collect();
        let whole = page.line(3);
        let same: Vec<_> = page
            .changed(0, &whole)
            .iter()
            .map(|at| &page.text[at.clone()])
            .collect();
        assert!(
            !changed.is_empty() && changed == same,
            "{changed:?} {same:?}"
        );
    }
    #[test]
    fn a_long_line_makes_room_beside_its_partner() {
        let long = "kelime ".repeat(30);
        let both = halves(&format!(
            "--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n-kısa\n+{long}\n son\n"
        ));
        let wide = Some(40. * column());
        let (old, new) = (Rows::new(&both.old, 9, wide), Rows::new(&both.new, 9, wide));
        assert!(new.count() > 5 && old.count() == new.count());
        assert_eq!(old.of_line(1), new.of_line(1));
        assert!(old.begins(0) && !old.begins(1) && old.text(&both.old, 0).len() == "kısa".len());
        assert!(old.text(&both.old, 1).is_empty());
    }
    #[test]
    fn a_copy_leaves_the_gaps_out() {
        let both = halves(PATCH);
        let all = |page: &Page| page.taken(0..page.text.len());
        assert_eq!(
            all(&both.old),
            "bir\niki\nüç\nbeş\naltı\nyedi\nyirmi\ngitti"
        );
        assert_eq!(all(&both.new), "bir\niki buçuk\nüç\ndört\nbeş\nyedi\nyirmi");
        let page = read(PATCH).0[0].page();
        assert_eq!(page.taken(0..4), "bir\n");
    }
    #[test]
    fn chosen_lines_are_those_of_the_whole_patch() {
        let both = halves(PATCH);
        let of = |page: &Page, at| spans(&page.source.as_ref().unwrap().1, at);
        // "iki" and "üç" at the left, "iki buçuk" to "dört" at the right.
        assert_eq!((of(&both.old, 1..3), of(&both.new, 1..4)), (1..3, 3..6));
        // The gap beside "dört" is no line.
        assert_eq!((of(&both.old, 2..4), of(&both.old, 3..4)), (2..3, 0..0));
    }
    #[test]
    fn beside_a_gap_nothing_is_chosen() {
        let both = halves(PATCH);
        let mut state = State::new(both.new.clone());
        state.takes = true;
        let wish = state::Wish {
            lines: 9,
            room: 400.,
            wrap: true,
            bar: LINE,
            bare: true,
        };
        state.lay_out(wish, Vec::new());
        let at = |row| iced::Point::new(4., state.top(row) + LINE / 2.);
        assert_eq!(state.row_over(at(4)), Some(4));
        assert!(state.beside_code(at(4)));
        assert!(state.row_over(at(5)).is_none() && !state.beside_code(at(5)));
    }
    #[test]
    fn a_page_with_another_partner_is_another_page() {
        let one = halves(PATCH);
        let mut state = State::new(one.old.clone());
        let two = halves(&PATCH.replace("+dört\n", "+dört ve çok daha uzun\n"));
        state.turn_to(&two.old);
        assert!(Arc::ptr_eq(&state.page, &two.old));
        // The same one is let go: this one has its colours already.
        let same = halves(&PATCH.replace("+dört\n", "+dört ve çok daha uzun\n"));
        state.turn_to(&same.old);
        assert!(Arc::ptr_eq(&state.page, &two.old));
    }
    #[test]
    fn only_a_file_with_both_sides_is_offered() {
        let file = |patch: &str| read(patch).0.remove(0);
        assert!(file(PATCH).pairs());
        assert!(!file("--- /dev/null\n+++ b/a\n@@ -0,0 +1,1 @@\n+bir\n").pairs());
        assert!(!File::plain("a.rs", "bir\n").pairs());
    }
}
