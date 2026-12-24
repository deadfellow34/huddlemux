//! Cards between the lines, and lines that somebody chooses for a new one.
use super::*;
use crate::along::Act;
use iced::widget::{button, space};
use std::ops::Range;

pub(super) fn card((lines, high): (Range<usize>, f32)) -> (Range<usize>, El<'static>) {
    let face = button(space()).padding(0).width(200).height(high);
    (lines, face.on_press(Msg::Escape).into())
}
/// Any cards, also at lines that no file has.
pub(super) fn some(dice: &mut Dice) -> Option<Vec<(Range<usize>, f32)>> {
    let mut card = || {
        let from = dice.throw(12);
        (from..from + dice.throw(4), dice.pick(&[0., 7., 60.]))
    };
    let cards = [card(), card(), card()];
    let count = dice.throw(5);
    (count > 0).then(|| cards.into_iter().take(count - 1).collect())
}
impl Stage {
    fn with(cards: &[(Range<usize>, f32)]) -> Self {
        let mut s = Self::new(PATCH);
        s.cards = Some(cards.to_vec());
        s.view();
        s
    }
    /// A place on the numbers of a row.
    fn beside(&self, row: usize) -> Point {
        Point::new(12., self.at(row, 0.).y)
    }
    fn chosen(&self) -> Option<Range<usize>> {
        match &self.chosen {
            Some(Msg::Along(Act::Pick(lines))) => Some(lines.clone()),
            _ => None,
        }
    }
}

#[test]
fn a_card_stands_under_the_last_of_its_lines() {
    let s = Stage::with(&[(1..3, 50.), (7..8, 30.), (2..3, 20.)]);
    let tops: Vec<_> = (0..8).map(|row| s.state().top(row)).collect();
    let plain = Stage::with(&[]);
    let plain: Vec<_> = (0..8).map(|row| plain.state().top(row)).collect();
    let moved: Vec<_> = tops.iter().zip(&plain).map(|(a, b)| a - b).collect();
    assert_eq!(moved, [0., 0., 0., 70., 70., 70., 70., 70.]);
    // Two under one line follow each other, and the last one makes room below.
    let gap = |i| s.state().gap(i);
    assert_eq!((gap(0), gap(2)), (tops[2] + LINE, tops[2] + LINE + 50.));
    assert_eq!(s.state().size.height, gap(1) + 30.);
}

#[test]
fn a_selection_goes_over_a_card_and_leaves_it_out() {
    let mut s = Stage::with(&[(1..2, 50.)]);
    s.drag(s.at(0, 4.), s.at(2, 3.));
    assert_eq!(s.copied(), "bir = 1;\nlet iki = 2;\nlet");
    // On the card itself it ends with the line above.
    let on = Point::new(300., s.state().gap(0) + 25.);
    s.drag(s.at(0, 0.), on);
    assert_eq!(s.copied(), "let bir = 1;\nlet iki = 2;");
    // What stands there takes its own presses.
    let on = Point::new(100., s.state().gap(0) + 25.);
    s.press(on);
    s.release(on);
    assert_eq!((s.said, s.copied()), (1, "nothing".into()));
}

#[test]
fn a_press_beside_the_code_chooses_the_line() {
    let mut s = Stage::with(&[]);
    let at = s.beside(2);
    s.press(at);
    assert!(s.taken && s.chosen().is_none(), "the button is still held");
    s.release(at);
    assert_eq!(s.chosen(), Some(2..3));
    // Several are chosen like letters, upwards as well.
    s.drag(s.beside(4), s.beside(1));
    assert_eq!(s.chosen(), Some(1..5));
    // They are seen as chosen, and can still be copied.
    assert!(s.copied().starts_with("let iki = 2;\nlet ikinci"));
    // An empty line is a line.
    s.drag(s.beside(4), s.beside(4));
    assert_eq!(s.chosen(), Some(4..5), "a press here begins anew each time");
}

#[test]
fn selected_lines_are_chosen_as_they_are() {
    let mut s = Stage::with(&[]);
    s.drag(s.at(0, 4.), s.at(3, 3.));
    assert!(s.chosen().is_none(), "code is only selected");
    let at = s.beside(2);
    s.drag(at, at);
    assert_eq!(s.chosen(), Some(0..4));
    let at = s.beside(5);
    s.drag(at, at);
    assert_eq!(s.chosen(), Some(5..6), "another line begins anew");
    // The same with a key, and only while something is selected.
    s.drag(s.at(1, 0.), s.at(2, 3.));
    s.key(Key::Character("n".into()), Modifiers::empty());
    assert!(s.taken);
    assert_eq!(s.chosen(), Some(1..3));
    s.named(Named::Escape, Modifiers::empty());
    s.key(Key::Character("n".into()), Modifiers::empty());
    assert!(!s.taken && s.chosen().is_none());
}

#[test]
fn lines_that_nobody_can_note_are_only_read() {
    let mut s = Stage::new(PATCH);
    let at = s.beside(2);
    s.drag(at, at);
    assert!(s.chosen().is_none());
    assert_eq!(s.copied(), "nothing", "a press there began a selection");
    s.drag(s.at(1, 0.), s.at(2, 3.));
    s.key(Key::Character("n".into()), Modifiers::empty());
    assert!(!s.taken);
}

#[test]
fn the_line_under_the_pointer_has_a_sign_beside_it() {
    let c = Ink::palette(0, true);
    let mut s = Stage::with(&[]);
    // Without letters: between the upper end of the plus and its edge.
    let face = |s: &mut Stage, pointer: Point, row: usize| {
        s.draw_with(
            Rectangle::with_size(VIEW),
            mouse::Cursor::Available(pointer),
        );
        let size = Size::new(VIEW.width as u32, VIEW.height as u32);
        let pixels = Headless::screenshot(&mut s.r, size, 1., c.bg);
        let at = (s.state().top(row) + 13.) as usize * size.width as usize + 8;
        [pixels[at * 4], pixels[at * 4 + 1], pixels[at * 4 + 2]]
    };
    let rgb = |color: Color| <[u8; 3]>::try_from(&color.into_rgba8()[..3]).unwrap();
    let over = s.at(0, 9.);
    assert_eq!(face(&mut s, over, 0), rgb(c.strong));
    let beside = s.beside(0);
    assert_eq!(face(&mut s, beside, 0), rgb(c.send), "a press works here");
    assert_eq!(face(&mut s, beside, 4), rgb(c.bg));
    // Where nobody hears of it, there is none.
    s.cards = None;
    assert_eq!(face(&mut s, beside, 0), rgb(c.bg));
}

#[test]
fn a_file_is_shown_by_its_changed_lines_alone() {
    let lines = [
        ('+', 7, "a"),
        ('-', 11, "b"),
        ('+', 12, "c"),
        ('+', 13, "d"),
    ];
    let file = File::changed("a.rs", lines.into_iter());
    let hidden: Vec<_> = (0..file.hunks.len()).map(|i| file.hidden(i)).collect();
    assert_eq!(hidden, [Some(6), Some(4)]);
    let page = file.page();
    let numbers = page.lines.iter().map(|line| match line.kind {
        Kind::Removed => line.old,
        _ => line.new,
    });
    assert_eq!(numbers.collect::<Vec<_>>(), [7, 11, 12, 13]);
    // From another computer they come in any order.
    let odd = [
        ('-', u32::MAX, "a"),
        ('+', 0, "b"),
        ('-', 3, "c"),
        ('+', 1, "d"),
    ];
    assert_eq!(File::changed("a.rs", odd.into_iter()).lines(), 4);
}
