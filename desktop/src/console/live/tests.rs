//! What programs write becomes the right screen, and what they ask gets the right answer.
//! The parser is one of others; these are the promises that the window builds on.
use super::*;
use alacritty_terminal::{
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::cell::Flags,
    vte::ansi::{CursorShape, NamedColor},
};

/// A terminal without a program, and what would have reached one.
struct Still(Arc<Live>, mpsc::Receiver<Vec<u8>>);
impl Still {
    fn new(columns: u16, rows: u16) -> Self {
        let (wake, _) = tokio::sync::mpsc::unbounded_channel();
        let (live, orders) = Live::new(1, wake);
        live.resize(Size::new(columns, rows, (8, 18)));
        Self(live, orders)
    }
    /// Reads all parts as one stream, as from a program.
    fn hears(&self, parts: &[&[u8]]) {
        let (tx, rx) = mpsc::channel();
        for part in parts {
            tx.send(part.to_vec()).unwrap()
        }
        drop(tx);
        self.0.reads(&rx)
    }
    fn shown(&self) -> String {
        self.0.shown()
    }
    fn answers(&self) -> String {
        let all: Vec<u8> = self.1.try_iter().flatten().collect();
        String::from_utf8(all).unwrap()
    }
}

#[test]
fn letters_may_be_torn_apart_on_their_way() {
    let still = Still::new(20, 4);
    let text = "çığ 漢🙂 e\u{301}x\x1b[31mş".as_bytes();
    let parts: Vec<&[u8]> = text.chunks(1).collect();
    still.hears(&parts);
    let term = still.0.term();
    let at = |column| &term.grid()[Point::new(Line(0), Column(column))];
    assert_eq!((at(0).c, at(1).c, at(2).c), ('ç', 'ı', 'ğ'));
    assert!(at(4).c == '漢' && at(4).flags.contains(Flags::WIDE_CHAR));
    assert!(at(5).flags.contains(Flags::WIDE_CHAR_SPACER));
    assert_eq!(at(6).c, '🙂');
    assert_eq!((at(9).c, at(9).zerowidth()), ('e', Some(&['\u{301}'][..])));
    assert_eq!(at(11).c, 'ş');
}
#[test]
fn a_program_may_move_scroll_insert_and_delete() {
    let still = Still::new(10, 5);
    still.hears(&[b"a\r\nb\r\nc\r\nd\r\ne"]);
    // Only the three rows in the middle move.
    still.hears(&[b"\x1b[2;4r\x1b[4;1H\nx\x1b[r"]);
    assert_eq!(still.shown(), "a\nc\nd\nx\ne");
    still.hears(&[b"\x1b[1;1H\x1b[L1\x1b[2@\x1b[3;1H\x1b[M"]);
    assert_eq!(still.shown(), "1\na\nd\nx");
    still.hears(&[b"\x1b[2J\x1b[H12345\x1b[3D\x1b[P\x1b[K"]);
    assert_eq!(still.shown(), "12");
}
#[test]
fn a_program_with_a_screen_of_its_own_leaves_no_trace() {
    let still = Still::new(20, 4);
    still.hears(&[b"$ vim\r\n", b"\x1b[?1049h\x1b[?1h\x1b[?2004h\x1b[Hbelge"]);
    let mode = still.0.mode();
    let wanted = TermMode::ALT_SCREEN | TermMode::APP_CURSOR | TermMode::BRACKETED_PASTE;
    assert!(mode.contains(wanted));
    assert_eq!(still.shown(), "belge");
    still.hears(&[b"\x1b[?2004l\x1b[?1l\x1b[?1049l$ "]);
    assert_eq!(still.shown(), "$ vim\n$");
    assert!(!still.0.mode().intersects(wanted));
}
#[test]
fn old_lines_are_kept_to_a_limit_and_flow_into_another_width() {
    let still = Still::new(20, 4);
    let many: String = (0..HISTORY + 500)
        .map(|n| format!("satır {n}\r\n"))
        .collect();
    still.hears(&[many.as_bytes()]);
    assert_eq!(still.0.term().history_size(), HISTORY);
    still.hears(&[b"\x1bc", "uzun bir satır burada\r\nson".as_bytes()]);
    assert_eq!(still.shown(), "uzun bir satır burad\na\nson");
    still.0.resize(Size::new(40, 4, (8, 18)));
    assert_eq!(still.shown(), "uzun bir satır burada\nson");
    still.0.resize(Size::new(9, 4, (8, 18)));
    let mut term = still.0.term();
    term.scroll_display(Scroll::Top);
    drop(term);
    assert_eq!(still.shown(), "uzun bir\nsatır bur\nada\nson");
}
#[test]
fn questions_of_a_program_are_answered_but_not_those_about_the_clipboard() {
    let still = Still::new(30, 10);
    still.hears(&[b"abc\x1b[6n\x1b[5n\x1b[c"]);
    let told = still.answers();
    assert!(told.starts_with("\x1b[1;4R\x1b[0n\x1b[?6"), "{told:?}");
    // The ground, so that a program knows whether it is dark, and the size.
    still.0.paint(Colors::of(crate::theme::Ink::new(false)));
    still.hears(&[b"\x1b]11;?\x07\x1b[18t"]);
    let told = still.answers();
    assert!(
        told.starts_with("\x1b]11;rgb:") && told.ends_with("\x1b[8;10;30t"),
        "{told:?}"
    );
    let light = told.as_bytes()["\x1b]11;rgb:".len()];
    assert!(light > b'8', "{told:?}");
    still.hears(&[b"\x1b]52;c;?\x07"]);
    assert_eq!(still.answers(), "");
}
#[test]
fn names_and_offers_are_taken_with_care() {
    let still = Still::new(30, 4);
    still.hears(&[
        "\x1b]0;".as_bytes(),
        "Derleme ".repeat(40).as_bytes(),
        b"\x07",
    ]);
    let title = still.0.said().title.clone();
    assert!(title.starts_with("Derleme") && title.chars().count() <= NAME);
    // "merhaba" in base64.
    still.hears(&[b"\x1b]52;c;bWVyaGFiYQ==\x07"]);
    assert_eq!(still.0.said().offer.as_deref(), Some("merhaba"));
    still.0.said().offer = None;
    let long = format!("\x1b]52;c;{}\x07", "QUFB".repeat(OFFER / 3 + 10));
    still.hears(&[long.as_bytes()]);
    assert_eq!(still.0.said().offer, None);
}
#[test]
fn a_program_ending_during_synchronized_output_shows_its_last_words() {
    let still = Still::new(20, 4);
    still.hears(&[b"old\x1b[?2026h\x1b[2J\x1b[Hlast"]);
    assert_eq!(still.shown(), "last");
}
#[test]
fn manual_input_supersedes_a_line_that_has_not_been_typed_yet() {
    let still = Still::new(20, 4);
    still.0.line(Typed {
        line: "pending".into(),
        runs: true,
    });
    still.0.keys(b"own".to_vec());
    *lock(&still.0.heard) = Instant::now().checked_sub(PATIENCE);
    still.0.types(Instant::now().checked_sub(PATIENCE));
    assert_eq!(still.answers(), "own");
}
#[test]
fn changes_that_belong_together_are_shown_together() {
    let still = Still::new(20, 4);
    still.hears(&[b"eski\x1b[?2026h\x1b[2J\x1b[Hyeni\x1b[?2026l"]);
    assert_eq!(still.shown(), "yeni");
    // A program that never says that it is done does not hold the screen for ever.
    let (tx, rx) = mpsc::channel();
    tx.send(b"\x1b[?2026h\x1b[2J\x1b[Hson".to_vec()).unwrap();
    let live = still.0.clone();
    let reads = thread::spawn(move || live.reads(&rx));
    let until = Instant::now() + Duration::from_secs(5);
    while still.shown() != "son" {
        assert!(Instant::now() < until, "{}", still.shown());
        thread::sleep(Duration::from_millis(10))
    }
    drop(tx);
    reads.join().unwrap();
}
#[test]
fn styles_the_caret_and_marked_text_are_known() {
    let still = Still::new(30, 4);
    still.hears(&[b"\x1b[1;3;4;9;31mA\x1b[0m\x1b[7mB\x1b[0m\x1b[4:3mC\x1b[0m\x1b[5 q\x1b[?25l"]);
    let mut term = still.0.term();
    let at = |term: &Screen, n| term.grid()[Point::new(Line(0), Column(n))].clone();
    let a = at(&term, 0);
    let styles = Flags::BOLD | Flags::ITALIC | Flags::UNDERLINE | Flags::STRIKEOUT;
    assert!(a.flags.contains(styles));
    assert_eq!(
        a.fg,
        alacritty_terminal::vte::ansi::Color::Named(NamedColor::Red)
    );
    assert!(at(&term, 1).flags.contains(Flags::INVERSE));
    assert!(at(&term, 2).flags.contains(Flags::UNDERCURL));
    assert_eq!(term.renderable_content().cursor.shape, CursorShape::Hidden);
    assert!(term.cursor_style().shape == CursorShape::Beam && term.cursor_style().blinking);
    let start = Point::new(Line(0), Column(0));
    let mut marked = Selection::new(SelectionType::Simple, start, Side::Left);
    marked.update(Point::new(Line(0), Column(1)), Side::Right);
    term.selection = Some(marked);
    assert_eq!(term.selection_to_string().as_deref(), Some("AB"));
    drop(term);
    // What somebody types takes the mark away.
    still.0.keys(b"x".to_vec());
    assert!(still.0.term().selection.is_none());
    assert_eq!(still.answers(), "x");
}
#[test]
fn a_program_that_does_not_read_cannot_fill_the_memory() {
    let still = Still::new(20, 4);
    for _ in 0..10 {
        still.0.answer(vec![b'a'; MOST / 4])
    }
    let kept: usize = still.1.try_iter().map(|bytes| bytes.len()).sum();
    assert!(kept <= MOST, "{kept}");
}
