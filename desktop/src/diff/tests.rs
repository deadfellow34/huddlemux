//! The lines of a file as people meet them: drawn, pressed, dragged over and
//! copied, in a window without a screen.
use super::{BAR, File, Kind, LINE, Look, body, cards, letters::column, read, state::State, tints};
use crate::{app::Msg, theme::Ink, view::El};
use iced::{
    Color, Event, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, clipboard,
        layout::{Limits, Node},
        renderer::{Headless, Style},
        widget::{Id, Operation, Tree, operation::black_box},
    },
    keyboard::{self, Key, Modifiers, key::Named},
    mouse,
    widget::button,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

mod cards;
mod whole;

const ROOM: f32 = 600.;
const VIEW: Size = Size::new(ROOM, 400.);
/// Two blocks: seven lines, then two.
const PATCH: &str = "--- a/a.rs\n+++ b/a.rs\n@@ -3,4 +3,5 @@ fn bul()\n let bir = 1;\n-let iki = 2;\n+let ikinci = 2;\n+\tlet üç = \"ağaç\";\n \n son();\n@@ -20 +21 @@\n-eski\n+yeni\n";

#[derive(Default)]
struct Board(String);
impl Clipboard for Board {
    fn read(&self, _: clipboard::Kind) -> Option<String> {
        None
    }
    fn write(&mut self, kind: clipboard::Kind, words: String) {
        assert_eq!(kind, clipboard::Kind::Standard);
        self.0 = words
    }
}

/// The lines of one file and what the window keeps of them.
struct Stage {
    r: iced::Renderer,
    file: File,
    wrap: bool,
    shown: u32,
    mark: Option<u32>,
    tools: bool,
    /// Cards under lines, with their heights. With them lines can be chosen.
    cards: Option<Vec<(std::ops::Range<usize>, f32)>>,
    /// The lines that were chosen last.
    chosen: Option<Msg>,
    tree: Option<Tree>,
    node: Node,
    board: Board,
    /// Another part of the window has taken the next events already.
    busy: bool,
    /// Whether the lines took the last event, and what came of it.
    taken: bool,
    said: usize,
}
fn file(patch: &str) -> File {
    read(patch).0.remove(0)
}
impl Stage {
    fn new(patch: &str) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let face = crate::theme::face();
        let new = <iced::Renderer as Headless>::new(face, iced::Pixels(14.), Some("tiny-skia"));
        let mut stage = Self {
            r: runtime.block_on(new).unwrap(),
            file: file(patch),
            wrap: false,
            shown: u32::MAX,
            mark: None,
            tools: true,
            cards: None,
            chosen: None,
            tree: None,
            node: Node::default(),
            board: Board::default(),
            busy: false,
            taken: false,
            said: 0,
        };
        stage.view();
        stage
    }
    /// Builds the view again, as the app does after every message.
    fn view(&mut self) -> El<'static> {
        let tools = |_| -> El<'static> {
            button(crate::lang::text("sor"))
                .padding(0)
                .on_press(Msg::Escape)
                .into()
        };
        let notes = |_: &File, _: &super::Page| {
            let cards = self.cards.as_ref()?.iter();
            Some(super::Between {
                loose: Vec::new(),
                cards: cards.map(|own| cards::card(own.clone())).collect(),
                take: Some(Box::new(|_, lines| crate::along::Act::Pick(lines).into())),
            })
        };
        let look = Look {
            wrap: self.wrap,
            shown: self.shown,
            mark: self.mark,
            tools: self.tools.then_some(&tools as _),
            notes: Some(&notes),
            ..Look::new(ROOM)
        };
        let mut el = body(&self.file, look, Ink::palette(0, true));
        let tree = self.tree.get_or_insert_with(Tree::empty);
        tree.diff(&el);
        let wide = if self.wrap { ROOM } else { f32::INFINITY };
        let limits = Limits::new(Size::ZERO, Size::new(wide, f32::INFINITY));
        self.node = el.as_widget_mut().layout(tree, &self.r, &limits);
        el
    }
    fn state(&self) -> &State {
        // With cards there is a place for others above the lines.
        let mut tree = self.tree.as_ref().unwrap();
        while tree.tag != iced::advanced::widget::tree::Tag::of::<State>() {
            tree = tree.children.last().unwrap()
        }
        tree.state.downcast_ref::<State>()
    }
    fn draw(&mut self, view: Rectangle) {
        self.draw_with(view, mouse::Cursor::Unavailable)
    }
    fn draw_with(&mut self, view: Rectangle, pointer: mouse::Cursor) {
        let el = self.view();
        let light = Style::default();
        self.r.reset(Rectangle::with_size(VIEW));
        el.as_widget().draw(
            self.tree.as_ref().unwrap(),
            &mut self.r,
            &Theme::Dark,
            &light,
            Layout::new(&self.node),
            pointer,
            &view,
        )
    }
    fn send(&mut self, event: Event, cursor: mouse::Cursor) {
        let mut el = self.view();
        let mut said = Vec::new();
        let mut shell = Shell::new(&mut said);
        if self.busy {
            shell.capture_event()
        }
        el.as_widget_mut().update(
            self.tree.as_mut().unwrap(),
            &event,
            Layout::new(&self.node),
            cursor,
            &self.r,
            &mut self.board,
            &mut shell,
            &Rectangle::with_size(VIEW),
        );
        self.taken = shell.is_event_captured();
        self.said = said.len();
        self.chosen = said.pop()
    }
    /// The middle of the left edge of a letter: a row, and a column in it.
    fn at(&self, row: usize, column_of: f32) -> Point {
        let state = self.state();
        let x = state.columns.code + column_of * column();
        Point::new(x + 0.5, state.top(row) + LINE / 2.)
    }
    fn mouse(&mut self, event: mouse::Event, at: Point) {
        self.send(Event::Mouse(event), mouse::Cursor::Available(at))
    }
    fn press(&mut self, at: Point) {
        self.mouse(mouse::Event::ButtonPressed(mouse::Button::Left), at)
    }
    fn release(&mut self, at: Point) {
        self.mouse(mouse::Event::ButtonReleased(mouse::Button::Left), at)
    }
    fn drag(&mut self, from: Point, to: Point) {
        self.press(from);
        self.mouse(mouse::Event::CursorMoved { position: to }, to);
        self.release(to)
    }
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        };
        self.send(Event::Keyboard(event), mouse::Cursor::Unavailable)
    }
    fn named(&mut self, key: Named, modifiers: Modifiers) {
        self.key(Key::Named(key), modifiers)
    }
    /// What a copy gives now. The old words stay when there is none.
    fn copied(&mut self) -> String {
        self.board.0 = "nothing".into();
        self.key(Key::Character("c".into()), Modifiers::COMMAND);
        self.board.0.clone()
    }
}

#[test]
fn lines_are_copied_without_numbers_and_signs() {
    let mut s = Stage::new(PATCH);
    // From the middle of the first line to the middle of the fourth one.
    s.drag(s.at(0, 4.), s.at(3, 12.));
    assert_eq!(
        s.copied(),
        "bir = 1;\nlet iki = 2;\nlet ikinci = 2;\n\tlet üç ="
    );
    assert!(s.taken);
    // Upwards it is the same.
    s.drag(s.at(3, 12.), s.at(0, 4.));
    assert!(s.copied().starts_with("bir = 1;\n") && s.copied().ends_with("\tlet üç ="));
}

#[test]
fn a_selection_goes_on_over_the_bar_between_two_blocks() {
    let mut s = Stage::new(PATCH);
    s.drag(s.at(5, 0.), s.at(7, 4.));
    assert_eq!(s.copied(), "son();\neski\nyeni");
    // On the bar itself it ends with the lines above.
    let bar = Point::new(300., s.state().tops[1] - BAR / 2.);
    s.drag(s.at(5, 0.), bar);
    assert_eq!(s.copied(), "son();");
    // Beside, above and below the lines it takes them to their ends.
    let numbers = Point::new(4., s.at(4, 0.).y);
    s.drag(s.at(5, 3.), numbers);
    assert_eq!(s.copied(), "\nson");
    s.drag(s.at(6, 2.), Point::new(5000., 5000.));
    assert_eq!(s.copied(), "ki\nyeni");
    s.drag(s.at(1, 3.), Point::new(-50., -500.));
    assert_eq!(s.copied(), "let bir = 1;\nlet");
}

#[test]
fn words_and_lines_are_taken_with_two_and_three_presses() {
    // iced counts presses together that are at most 300 ms apart. On a computer that is
    // busy with other tests they can come later, and then they say nothing.
    let quick = Duration::from_millis(300);
    let presses = || {
        let mut s = Stage::new(PATCH);
        let at = s.at(3, 14.);
        let mut last = Instant::now();
        std::array::from_fn::<_, 3, _>(|_| {
            let before = std::mem::replace(&mut last, Instant::now());
            s.press(at);
            let soon = before.elapsed() <= quick;
            s.release(at);
            soon.then(|| s.copied())
        })
    };
    let told = (0..50).find_map(|_| {
        let [one, two, three] = presses();
        Some([one?, two?, three?])
    });
    let whole = "\tlet üç = \"ağaç\";";
    assert_eq!(
        told.expect("three quick presses"),
        ["nothing", "ağaç", whole]
    );
}

#[test]
fn shift_and_the_keys_change_one_end() {
    let mut s = Stage::new(PATCH);
    let (from, to) = (s.at(0, 4.), s.at(1, 3.));
    s.drag(from, from);
    s.send(
        Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::SHIFT)),
        mouse::Cursor::Unavailable,
    );
    s.drag(to, to);
    assert_eq!(s.copied(), "bir = 1;\nlet");
    s.named(Named::ArrowRight, Modifiers::SHIFT);
    s.named(Named::ArrowRight, Modifiers::SHIFT);
    assert_eq!(s.copied(), "bir = 1;\nlet i");
    s.named(Named::ArrowUp, Modifiers::SHIFT);
    assert_eq!(s.copied(), "b");
    s.named(Named::ArrowDown, Modifiers::SHIFT);
    s.named(Named::End, Modifiers::SHIFT);
    assert_eq!(s.copied(), "bir = 1;\nlet iki = 2;");
    s.named(Named::Home, Modifiers::SHIFT);
    assert_eq!(s.copied(), "bir = 1;\n");
    // Other keys are left to the rest of the window.
    s.named(Named::Tab, Modifiers::SHIFT);
    assert!(!s.taken);
    s.key(Key::Character("a".into()), Modifiers::COMMAND);
    assert_eq!(s.copied(), s.state().page.text);
}

#[test]
fn a_selection_ends_where_somebody_goes_on() {
    let mut s = Stage::new(PATCH);
    let none = Modifiers::empty();
    // Nothing is selected, so the keys belong to others.
    s.named(Named::Escape, none);
    assert!(!s.taken);
    assert_eq!((s.copied(), s.taken), ("nothing".into(), false));
    s.key(Key::Character("a".into()), Modifiers::COMMAND);
    assert!(!s.taken);
    let (from, to) = (s.at(0, 0.), s.at(0, 3.));
    s.drag(from, to);
    s.named(Named::Escape, none);
    assert_eq!((s.copied(), s.taken), ("nothing".into(), false));
    // A press beside the lines.
    s.drag(from, to);
    s.send(
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        mouse::Cursor::Unavailable,
    );
    assert_eq!(s.copied(), "nothing");
}

#[test]
fn what_somebody_else_took_is_left_alone() {
    let mut s = Stage::new(PATCH);
    let (from, to) = (s.at(0, 0.), s.at(0, 3.));
    s.drag(from, to);
    // The same keys in a field that somebody writes in.
    s.busy = true;
    assert_eq!(s.copied(), "nothing");
    s.busy = false;
    assert_eq!(s.copied(), "let");
    // A press on something that covers the lines.
    s.busy = true;
    s.drag(s.at(1, 0.), s.at(1, 7.));
    s.busy = false;
    assert_eq!(s.copied(), "nothing");
}

#[test]
fn the_buttons_over_a_block_still_work() {
    let mut s = Stage::new(PATCH);
    let (from, to) = (s.at(0, 0.), s.at(0, 3.));
    s.drag(from, to);
    let sign = Point::new(8., s.state().tops[1] - BAR / 2.);
    s.press(sign);
    s.release(sign);
    assert_eq!(s.said, 1);
    assert_eq!(s.copied(), "nothing");
    // It began no selection either.
    s.mouse(mouse::Event::CursorMoved { position: to }, to);
    assert_eq!(s.copied(), "nothing");
}

#[test]
fn a_broken_line_is_copied_as_one() {
    let long = "kelime ".repeat(60);
    let mut s = Stage::new(&format!(
        "--- a/a.md\n+++ b/a.md\n@@ -1 +1,2 @@\n-{long}\n+kısa\n+{long}son\n"
    ));
    assert_eq!(s.state().rows.count(), 3);
    assert!(s.state().size.width > ROOM);
    s.wrap = true;
    s.view();
    let count = s.state().rows.count();
    assert!(count > 10 && s.state().size.width == ROOM);
    s.drag(s.at(0, 0.), Point::new(5000., 5000.));
    let whole = format!("{long}\nkısa\n{long}son");
    assert_eq!(s.copied(), whole);
    // A row further down in the same line, by keys and by the pointer.
    s.drag(s.at(1, 0.), s.at(2, 6.));
    let part = s.copied();
    assert!(part.starts_with("kelime ") && part.ends_with(" kelime"));
    assert!(!part.contains('\n'));
    s.named(Named::ArrowUp, Modifiers::SHIFT);
    assert_eq!(s.copied(), "kelime");
    // The selection stays with its words when the lines are broken anew.
    s.wrap = false;
    assert_eq!(s.copied(), "kelime");
}

#[test]
fn only_lines_that_are_shown_are_selected() {
    let mut s = Stage::new(PATCH);
    s.shown = 3;
    s.drag(s.at(1, 0.), Point::new(5000., 5000.));
    assert_eq!(s.copied(), "let iki = 2;\nlet ikinci = 2;");
    s.key(Key::Character("a".into()), Modifiers::COMMAND);
    assert_eq!(s.copied(), "let bir = 1;\nlet iki = 2;\nlet ikinci = 2;");
    for key in [Named::ArrowRight, Named::ArrowDown] {
        s.named(key, Modifiers::SHIFT);
        assert_eq!(s.copied(), "let bir = 1;\nlet iki = 2;\nlet ikinci = 2;");
    }
    // Neither the lines after them nor the bar of the next block are drawn.
    assert_eq!(s.state().size.height, BAR + 3. * LINE);
}

#[test]
fn a_patch_that_grows_keeps_what_was_selected() {
    let mut s = Stage::new(PATCH);
    s.drag(s.at(0, 4.), s.at(1, 3.));
    s.file = file(&format!("{PATCH}+bir tane daha\n"));
    assert_eq!(s.copied(), "bir = 1;\nlet");
    // In another text the same places say something else.
    s.file = file(&PATCH.replace("bir = 1", "iki = 7"));
    assert_eq!(s.copied(), "nothing");
}

#[test]
fn a_drag_ends_with_the_lines_that_it_was_over() {
    let mut s = Stage::new(PATCH);
    let start = s.at(0, 0.);
    s.press(start);
    // Cut behind its "@@", so there is a block and nothing in it.
    s.file = file(&PATCH[..PATCH.find(" let bir").unwrap()]);
    s.mouse(mouse::Event::CursorMoved { position: start }, start);
    s.named(Named::ArrowDown, Modifiers::SHIFT);
    assert_eq!(s.copied(), "nothing");
    // The next ones are not selected before somebody presses them.
    s.file = file(PATCH);
    let end = s.at(0, 3.);
    s.mouse(mouse::Event::CursorMoved { position: end }, end);
    assert_eq!(s.copied(), "nothing");
}

#[test]
fn a_patch_that_is_read_again_keeps_its_colours() {
    let mut s = Stage::new(PATCH);
    let first = s.state().page.clone();
    // A permission card reads its patch anew for every view.
    s.file = file(PATCH);
    s.view();
    assert!(Arc::ptr_eq(&first, &s.state().page));
    s.file.path = "a.txt".into();
    s.view();
    assert!(!Arc::ptr_eq(&first, &s.state().page));
}

#[test]
fn a_patch_that_was_cut_anywhere_is_drawn() {
    let long = format!("{PATCH}+{}\n", "uzun 👍🏽 satır\t".repeat(12));
    let mut s = Stage::new(PATCH);
    for end in (0..=long.len()).filter(|&i| long.is_char_boundary(i)) {
        for file in read(&long[..end]).0 {
            s.file = file;
            // What is drawn anew begins with an empty window.
            s.tree = None;
            for wrap in [false, true] {
                s.wrap = wrap;
                s.draw(Rectangle::with_size(VIEW))
            }
        }
    }
}

#[test]
fn a_bar_that_says_nothing_is_not_drawn() {
    let top = |blocks: &str| {
        let mut s = Stage::new(&format!("--- a/a\n+++ b/a\n{blocks}"));
        s.view();
        (s.file.bare(), s.state().tops[0])
    };
    let one = "@@ -1,2 +1,2 @@\n bir\n-iki\n+iki buçuk\n";
    assert_eq!(top(one), (true, 0.));
    // Another block has its own buttons, so this one has them as well.
    let two = format!("{one}@@ -9 +9,2 @@\n dokuz\n+on\n");
    assert_eq!(top(&two), (false, BAR));
    // Lines are left out, or it says where it is.
    let later = "@@ -5,2 +5,3 @@\n beş\n altı\n+yedi\n";
    assert_eq!(top(later), (false, BAR));
    let named = "@@ -1,2 +1,3 @@ fn ilk()\n bir\n iki\n+üç\n";
    assert_eq!(top(named), (false, BAR));
}

#[test]
fn a_file_with_one_side_has_one_column_of_numbers() {
    let columns = |blocks: &str| {
        let mut s = Stage::new(&format!("--- a/a\n+++ b/a\n{blocks}"));
        s.view();
        let columns = s.state().columns;
        let [old, new] = columns.numbers.unwrap();
        (old == new, columns.code)
    };
    let (_, both) = columns("@@ -1 +1 @@\n-bir\n+iki\n");
    for one in [
        "@@ -0,0 +1,2 @@\n+bir\n+iki\n",
        "@@ -1,2 +0,0 @@\n-bir\n-iki\n",
    ] {
        let (same, code) = columns(one);
        assert!(same && code < both - 30., "{one}");
    }
    for two in ["@@ -1 +1 @@\n bir\n", "@@ -1,2 +1 @@\n bir\n-iki\n"] {
        assert_eq!(columns(two), (false, both), "{two}");
    }
}

#[test]
fn only_rows_in_view_are_shaped() {
    let lines: String = (0..5000).map(|i| format!("+satır {i}\n")).collect();
    let mut s = Stage::new(&format!("--- a/a\n+++ b/a\n@@ -0,0 +1,5000 @@\n{lines}"));
    for (y, rows) in [(0., 20), (40_000., 20), (40_007., 21), (99_800., 10)] {
        s.draw(Rectangle::new(Point::new(0., y), VIEW));
        assert_eq!(s.state().shaped(), rows, "at {y}");
    }
    // Nothing is left to draw behind them.
    assert!(s.state().seen(200_000., 200_400.).is_empty());
}

#[test]
fn rows_are_shaped_anew_where_the_renderer_would_mix_them_up() {
    let s = Stage::new(PATCH);
    let rows = |at: Point, dark: bool| {
        let mut rows = Vec::new();
        s.state().each(0..3, at, Ink::palette(0, dark), |_, shape| {
            rows.push(shape.drawn.downgrade())
        });
        rows
    };
    let start = Point::new(9., 9.);
    let first = rows(start, true);
    let alive = || first.iter().filter(|row| row.upgrade().is_some()).count();
    rows(start, true);
    assert_eq!(alive(), 3, "nothing changed");
    // Moved by one row, each stands where another one was.
    let moved = rows(start + Vector::new(0., LINE), true);
    assert_eq!(alive(), 0);
    rows(start + Vector::new(0., LINE), false);
    assert!(moved.iter().all(|row| row.upgrade().is_none()), "colours");
}

/// A colour with some transparency on top of another one, as the pixels say it.
fn over(top: Color, under: Color) -> Color {
    let mix = |a: f32, b: f32| a * top.a + b * (1. - top.a);
    Color::from_rgb(
        mix(top.r, under.r),
        mix(top.g, under.g),
        mix(top.b, under.b),
    )
}

#[test]
fn a_frame_shows_what_changed_and_what_somebody_looks_for() {
    let c = Ink::palette(0, true);
    let mut s = Stage::new(PATCH);
    s.wrap = true;
    let tint = |kind| over(tints::line(kind, false, c).unwrap(), c.bg);
    let (gone, come) = (tint(Kind::Removed), tint(Kind::Added));
    let mark = over(tints::line(Kind::Same, true, c).unwrap(), c.bg);
    let words = |kind, line| over(tints::word(kind, c), line);
    // Just below the top of a row there is no letter yet.
    let place = |s: &Stage, row, column| s.at(row, column) - Vector::new(0., LINE / 2. - 1.);
    let sees = |s: &mut Stage, places: &[(Point, Color)]| {
        s.draw(Rectangle::with_size(VIEW));
        let size = Size::new(VIEW.width as u32, VIEW.height as u32);
        let pixels = Headless::screenshot(&mut s.r, size, 1., c.bg);
        for (i, (at, color)) in places.iter().enumerate() {
            let from = (at.y as usize * size.width as usize + at.x as usize) * 4;
            let seen = &pixels[from..from + 3];
            let wanted = color.into_rgba8();
            let near = seen.iter().zip(&wanted).all(|(a, b)| a.abs_diff(*b) <= 2);
            assert!(near, "place {i}: {seen:?}, not {wanted:?}");
        }
    };
    // "let iki = 2;" became "let ikinci = 2;".
    let places = [
        (place(&s, 0, 0.), c.bg),
        (place(&s, 1, 0.), gone),
        (place(&s, 1, 3.6), gone),
        (place(&s, 1, 4.2), words(Kind::Removed, gone)),
        (place(&s, 1, 7.2), gone),
        (place(&s, 2, 4.2), words(Kind::Added, come)),
        (place(&s, 2, 9.6), words(Kind::Added, come)),
        (place(&s, 2, 10.2), come),
        (place(&s, 2, 60.), come),
        (place(&s, 4, 0.), c.bg),
    ];
    sees(&mut s, &places);
    // The line that somebody looks for has one tint from end to end.
    s.mark = Some(4);
    let places = [
        (place(&s, 1, 0.), gone),
        (place(&s, 2, 0.), mark),
        (place(&s, 2, 4.2), mark),
        (place(&s, 2, 60.), mark),
        (place(&s, 3, 60.), come),
    ];
    sees(&mut s, &places);
    // Selected letters, and the break behind them.
    s.mark = None;
    let (from, to) = (s.at(0, 4.), s.at(1, 3.));
    s.drag(from, to);
    let chosen = c.chosen();
    let places = [
        (place(&s, 0, 3.5), c.bg),
        (place(&s, 0, 4.2), chosen),
        (place(&s, 0, 12.3), chosen),
        (place(&s, 0, 13.), c.bg),
        (place(&s, 1, 2.6), chosen),
        (place(&s, 1, 3.2), gone),
    ];
    sees(&mut s, &places)
}

/// Every text that can be read, and where the line that stands out is.
#[derive(Default)]
struct Told {
    texts: Vec<(String, Rectangle)>,
    mark: Option<Rectangle>,
}
impl Operation for Told {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        each(self)
    }
    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        self.texts.push((text.to_owned(), bounds))
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&Id::new(super::MARK)) {
            self.mark = Some(bounds)
        }
    }
}
impl Stage {
    fn told(&mut self) -> Told {
        let mut told = Told::default();
        let mut el = self.view();
        el.as_widget_mut().operate(
            self.tree.as_mut().unwrap(),
            Layout::new(&self.node),
            &self.r,
            &mut black_box(&mut told),
        );
        told
    }
}

#[test]
fn the_line_somebody_looks_for_says_where_it_is() {
    let long = "kelime ".repeat(60);
    let mut s = Stage::new(&format!(
        "--- a/a.md\n+++ b/a.md\n@@ -8 +8,3 @@\n-{long}\n+{long}\n+bu\n+son\n"
    ));
    assert_eq!(s.file.find(9), Some(2));
    assert_eq!((s.file.find(8), s.file.find(11)), (Some(1), None));
    assert!(s.told().mark.is_none());
    s.mark = Some(9);
    assert_eq!(s.told().mark.unwrap().y, BAR + 2. * LINE);
    // Long lines before it move it down when they are broken.
    s.wrap = true;
    let mark = s.told().mark.unwrap();
    assert!(mark.y > BAR + 8. * LINE && mark.height == LINE);
    let texts = s.told().texts;
    let bu = texts.iter().find(|(text, _)| text.ends_with("bu\nson"));
    assert!(bu.is_some_and(|(_, at)| at.y + at.height == mark.y + 2. * LINE));
}

#[test]
fn line_numbers_that_no_file_has_break_nothing() {
    let most = u32::MAX;
    let mut s = Stage::new(&format!(
        "--- a/a\n+++ b/a\n@@ -{most},2 +{most},3 @@\n eski\n+yeni\n+son\n@@ -1 +1 @@\n-a\n+b\n"
    ));
    assert_eq!((s.file.find(most), s.file.find(1)), (Some(0), Some(4)));
    assert_eq!(s.file.find(most - 1), None);
    s.mark = Some(most);
    s.draw(Rectangle::with_size(VIEW));
    assert!(s.told().mark.is_some());
}

#[test]
fn a_card_that_somebody_decides_about_hides_nothing_beside_it() {
    let s = Stage::new(PATCH);
    let long = "kelime ".repeat(60);
    let files = [file(&format!(
        "--- a/a.md\n+++ b/a.md\n@@ -1 +1 @@\n-kısa\n+{long}\n"
    ))];
    let mut el = cards(&files, ROOM, 99, false, Ink::palette(0, true));
    let mut tree = Tree::new(&el);
    let limits = Limits::new(Size::ZERO, Size::new(ROOM, f32::INFINITY));
    let node = el.as_widget_mut().layout(&mut tree, &s.r, &limits);
    let mut told = Told::default();
    el.as_widget_mut().operate(
        &mut tree,
        Layout::new(&node),
        &s.r,
        &mut black_box(&mut told),
    );
    let line = told.texts.iter().find(|(text, _)| *text == long);
    let at = line.expect("the long line").1;
    assert!(
        at.height > 3. * LINE && at.x + at.width <= ROOM,
        "{at:?} in {ROOM}"
    );
}

#[test]
fn a_bar_tells_what_is_left_out() {
    let mut s = Stage::new(PATCH);
    s.tools = false;
    let bars = |s: &mut Stage| -> Vec<String> {
        let texts = s.told().texts.into_iter().map(|(text, _)| text);
        texts
            .filter(|t| t.contains("değişmeyen") || t == "…")
            .collect()
    };
    assert_eq!(bars(&mut s), ["2 değişmeyen satır", "13 değişmeyen satır"]);
    // The first line of a file needs no bar when nothing can be done with it.
    s.file = file("--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\n");
    assert!(bars(&mut s).is_empty());
    assert_eq!(s.state().tops, [0.]);
    // Two changes that do not say where they are.
    s.file = file("a.rs\n-b\n+c\n-e\n+f\n");
    assert_eq!(bars(&mut s), ["…"]);
}

/// Throws the same numbers in every run.
struct Dice(u64);
impl Dice {
    fn throw(&mut self, sides: usize) -> usize {
        let next = self.0.wrapping_mul(6364136223846793005);
        self.0 = next.wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % sides
    }
    fn pick<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.throw(all.len())].clone()
    }
}
/// Files that can follow each other in one place: other ones, longer and
/// shorter ones, and some without any lines.
fn many_files() -> Vec<File> {
    let long = "uzun 👍🏽 satır\tg\u{306} ".repeat(12);
    let whole = format!(
        "{PATCH}@@ -40 +40,3 @@\n-{long}\n+{long}son\n+\u{3000}日本\n+\"שלום\": ǱǱ\u{e810} 1\n"
    );
    let ends = (0..=whole.len()).filter(|&i| whole.is_char_boundary(i));
    let mut files: Vec<_> = ends.flat_map(|end| read(&whole[..end]).0).collect();
    files.extend(read(&whole.replace("let", "l")).0);
    files.extend([File::created("boş.rs", ""), File::deleted("a", "\n\n")]);
    files.retain(|file| !file.hunks.is_empty());
    files
}
impl Stage {
    /// Something that can happen to the lines from one view to the next.
    fn happen(&mut self, dice: &mut Dice, files: &[File]) {
        use Named::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, End, Home};
        let place = |dice: &mut Dice, most: usize| dice.throw(most) as f32 - 50.;
        let at = Point::new(place(dice, 700), place(dice, 500));
        let keys = [Modifiers::empty(), Modifiers::COMMAND, Modifiers::ALT];
        match dice.throw(13) {
            12 => self.cards = cards::some(dice),
            0 => self.file = dice.pick(files),
            1 => self.wrap = !self.wrap,
            2 => self.shown = dice.pick(&[0, 1, 3, 8, u32::MAX]),
            3 => self.mark = dice.pick(&[None, Some(0), Some(4), Some(21)]),
            4 => self.tools = !self.tools,
            5 | 6 => self.press(at),
            7 | 8 => self.mouse(mouse::Event::CursorMoved { position: at }, at),
            9 => self.release(at),
            10 => {
                let key = dice.pick(&[ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Home, End]);
                self.named(key, Modifiers::SHIFT | dice.pick(&keys))
            }
            _ => {
                let key = Key::Character(dice.pick(&["a", "c"]).into());
                self.key(key, Modifiers::COMMAND)
            }
        }
        let top = Point::new(0., place(dice, 900));
        self.draw(Rectangle::new(top, VIEW));
        self.told();
    }
}

#[test]
fn nothing_that_happens_between_two_views_breaks_them() {
    let files = many_files();
    for seed in 1..5 {
        let (mut dice, mut s) = (Dice(seed), Stage::new(PATCH));
        for step in 0..1500 {
            s.happen(&mut dice, &files);
            let (page, range) = (&s.state().page, s.state().range());
            let part = page.text.get(range.clone());
            assert!(part.is_some(), "seed {seed}, step {step}: {range:?}");
        }
    }
}
