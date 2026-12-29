//! The way of what a program writes onto the screen, with limits. A few letters may ask the
//! emulator for a lot: to repeat a sign, to pile marks on one cell, or to keep a name that
//! never ends. The other end may be any computer, so none of this may fill the memory or keep
//! the window waiting.
use super::live::Screen;
use alacritty_terminal::{
    index::{Column, Point},
    term::cell::Flags,
    vte::ansi::{
        Attr, CharsetIndex, ClearMode, CursorShape, CursorStyle, Handler, Hyperlink, KeyboardModes,
        KeyboardModesApplyBehavior, LineClearMode, Mode, PrivateMode, Processor, Rgb,
        StandardCharset, TabulationClearMode,
    },
};
use std::{ops::DerefMut, time::Instant};

/// So much is written before somebody else may have the screen.
const PIECE: usize = 4096;
/// Signs that a piece may write beyond its own length, by repeating: more than a full screen.
const MORE: usize = 256 * 1024;
/// So much of a picture that is shown at once is held back. A larger one comes in parts.
const HELD: usize = 256 * 1024;
/// The longest order with a text in it, such as one for the clipboard.
const LONG: usize = 512 * 1024;
/// Digits of a number in an order. No screen has more rows or columns.
const DIGITS: usize = 4;
/// Marks on one letter, letters of a title, and those of an address and its name.
const MARKS: usize = 16;
const TITLE: usize = 256;
const ADDRESS: usize = 2048;
/// All addresses of one terminal. Every cell may keep one of its own.
const ADDRESSES: usize = 32 * 1024 * 1024;

/// Where the parser stands, as far as the limits have to know it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum At {
    #[default]
    Text,
    Escape,
    /// In an order with numbers, after so many digits of one.
    Order(usize),
    /// In an order with a text, which is so long already.
    Words(usize),
    /// In the rest of one that was cut off.
    Rest,
}
impl At {
    /// Goes on by one byte, which may become another one. Says whether it is kept.
    fn takes(&mut self, byte: &mut u8) -> bool {
        const CANCEL: u8 = 0x18;
        let (now, kept) = match (*self, *byte) {
            (Self::Rest, 0x07 | CANCEL | 0x1a) => (Self::Text, false),
            (_, 0x1b) => (Self::Escape, true),
            (_, CANCEL | 0x1a) | (Self::Words(_), 0x07) => (Self::Text, true),
            (Self::Text, _) => (Self::Text, true),
            (Self::Escape, b'[') => (Self::Order(0), true),
            (Self::Escape, b']') => (Self::Words(0), true),
            (Self::Escape, b' '..=b'~') => (Self::Text, true),
            (Self::Order(_), b'@'..=b'~') => (Self::Text, true),
            (Self::Order(0), b'0') => (Self::Order(0), true),
            (Self::Order(n), b'0'..=b'9') => (Self::Order(n + 1), n < DIGITS),
            (Self::Order(_), b' '..=b'?') => (Self::Order(0), true),
            // The parser takes these without leaving the order.
            (Self::Escape | Self::Order(_), _) => (*self, true),
            (Self::Words(LONG..), _) => {
                *byte = CANCEL;
                (Self::Rest, true)
            }
            (Self::Words(n), _) => (Self::Words(n + 1), true),
            (Self::Rest, _) => (Self::Rest, false),
        };
        *self = now;
        kept
    }
}

#[derive(Default)]
pub(super) struct Flow {
    parser: Processor,
    at: At,
    /// Letters of all addresses until now.
    addresses: usize,
}
impl Flow {
    /// Writes a part onto the screen, and lets go of it in between.
    pub fn takes<S: DerefMut<Target = Screen>>(&mut self, mut part: Vec<u8>, term: impl Fn() -> S) {
        part.retain_mut(|byte| self.at.takes(byte));
        for piece in part.chunks(PIECE) {
            let mut term = term();
            self.guards(&mut term, piece.len(), |parser, term| {
                parser.advance(term, piece);
                if parser.sync_bytes_count() > HELD {
                    parser.stop_sync(term)
                }
            })
        }
    }
    /// When changes that are held back have to be shown.
    pub fn until(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }
    /// Shows them.
    pub fn lets_go(&mut self, term: &mut Screen) {
        self.guards(term, 0, |parser, term| parser.stop_sync(term))
    }
    fn guards(
        &mut self,
        term: &mut Screen,
        bytes: usize,
        what: impl FnOnce(&mut Processor, &mut Guard),
    ) {
        let left = bytes + self.parser.sync_bytes_count() + MORE;
        let addresses = &mut self.addresses;
        let mut guard = Guard {
            term,
            left,
            addresses,
        };
        what(&mut self.parser, &mut guard)
    }
}

/// The screen, for the parser.
struct Guard<'a> {
    term: &'a mut Screen,
    /// Signs that may still be written.
    left: usize,
    addresses: &'a mut usize,
}
impl Guard<'_> {
    /// The cell that a mark would go to, when it has as many as it can take.
    fn full(&self) -> Option<Point> {
        let cursor = &self.term.grid().cursor;
        let (line, mut column) = (cursor.point.line, cursor.point.column.0);
        if !cursor.input_needs_wrap {
            column = column.saturating_sub(1)
        }
        let row = &self.term.grid()[line];
        if row[Column(column)].flags.contains(Flags::WIDE_CHAR_SPACER) {
            column = column.saturating_sub(1)
        }
        let marks = row[Column(column)].zerowidth().map_or(0, <[char]>::len);
        (marks >= MARKS).then(|| Point::new(line, Column(column)))
    }
}
/// Everything that needs no limit goes on as it is.
macro_rules! passes {
    ($($name:ident($($arg:ident: $kind:ty),*);)*) => {
        $(#[inline]
        fn $name(&mut self, $($arg: $kind),*) {
            Handler::$name(&mut *self.term, $($arg),*)
        })*
    };
}
impl Handler for Guard<'_> {
    #[inline]
    fn input(&mut self, c: char) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        let full = if c.is_ascii() { None } else { self.full() };
        let Some(at) = full else {
            return self.term.input(c);
        };
        // Whether it is a mark shows only afterwards.
        let kept = self.term.grid()[at].clone();
        self.term.input(c);
        let cell = &mut self.term.grid_mut()[at];
        if cell.zerowidth().is_some_and(|marks| marks.len() > MARKS) {
            *cell = kept
        }
    }
    fn set_title(&mut self, title: Option<String>) {
        let title = title.map(|title| title.chars().take(TITLE).collect());
        self.term.set_title(title)
    }
    fn set_hyperlink(&mut self, link: Option<Hyperlink>) {
        let link = link.filter(|link| {
            let long = link.uri.len() + link.id.as_ref().map_or(0, String::len);
            let fits = long <= ADDRESS && *self.addresses + long <= ADDRESSES;
            if fits {
                *self.addresses += long
            }
            fits
        });
        self.term.set_hyperlink(link)
    }
    passes! {
        decaln();
        goto(line: i32, column: usize);
        goto_line(line: i32);
        goto_col(column: usize);
        insert_blank(count: usize);
        move_up(rows: usize);
        move_down(rows: usize);
        move_forward(columns: usize);
        move_backward(columns: usize);
        move_down_and_cr(rows: usize);
        move_up_and_cr(rows: usize);
        identify_terminal(sign: Option<char>);
        device_status(what: usize);
        report_keyboard_mode();
        push_keyboard_mode(mode: KeyboardModes);
        pop_keyboard_modes(count: u16);
        set_keyboard_mode(mode: KeyboardModes, how: KeyboardModesApplyBehavior);
        put_tab(count: u16);
        backspace();
        carriage_return();
        linefeed();
        bell();
        substitute();
        newline();
        set_horizontal_tabstop();
        scroll_up(rows: usize);
        scroll_down(rows: usize);
        insert_blank_lines(rows: usize);
        delete_lines(rows: usize);
        erase_chars(count: usize);
        delete_chars(count: usize);
        move_backward_tabs(count: u16);
        move_forward_tabs(count: u16);
        save_cursor_position();
        restore_cursor_position();
        clear_line(mode: LineClearMode);
        clear_screen(mode: ClearMode);
        clear_tabs(mode: TabulationClearMode);
        reset_state();
        reverse_index();
        terminal_attribute(attribute: Attr);
        set_mode(mode: Mode);
        unset_mode(mode: Mode);
        report_mode(mode: Mode);
        set_private_mode(mode: PrivateMode);
        unset_private_mode(mode: PrivateMode);
        report_private_mode(mode: PrivateMode);
        set_scrolling_region(top: usize, bottom: Option<usize>);
        set_keypad_application_mode();
        unset_keypad_application_mode();
        set_active_charset(index: CharsetIndex);
        configure_charset(index: CharsetIndex, charset: StandardCharset);
        set_color(index: usize, color: Rgb);
        reset_color(index: usize);
        dynamic_color_sequence(prefix: String, index: usize, end: &str);
        clipboard_store(board: u8, base64: &[u8]);
        clipboard_load(board: u8, end: &str);
        push_title();
        pop_title();
        text_area_size_pixels();
        text_area_size_chars();
        set_cursor_style(style: Option<CursorStyle>);
        set_cursor_shape(shape: CursorShape);
    }
}

#[cfg(test)]
mod tests {
    use super::{super::live::Live, *};
    use alacritty_terminal::index::Line;

    fn cut(parts: &[&[u8]]) -> Vec<u8> {
        let mut at = At::default();
        let all = parts.iter().flat_map(|part| part.iter().copied());
        let mut all: Vec<u8> = all.collect();
        all.retain_mut(|byte| at.takes(byte));
        all
    }
    #[test]
    fn what_programs_usually_write_stays_as_it_is() {
        let usual = "ç\x1b[38;2;10;200;30ma\x1b[?2026h\x1b[0000012;80Hb\x1b]0;ad 123456\x07\
                     123456\x1bP1$r0m\x1b\\\x1b(B\x1b]8;;https://ornek.example/123456\x1b\\c";
        assert_eq!(cut(&[usual.as_bytes()]), usual.as_bytes());
        assert_eq!(cut(&[b"\x1b[65535bx65535"]), b"\x1b[6553bx65535");
    }
    #[test]
    fn a_text_without_an_end_is_cut_off() {
        let long = vec![b'a'; 3 * LONG];
        for end in [&b"\x07"[..], b"\x1b\\", b"\x18"] {
            let all = cut(&[b"\x1b]0;", &long, end, b"\x1b[1msonra"]);
            assert!(all.len() < LONG + 32 && all.contains(&0x18));
            assert!(all.ends_with(b"\x1b[1msonra"));
        }
    }
    #[test]
    fn a_letter_keeps_only_so_many_marks() {
        let live = Live::still(1, 20, 4, b"");
        let one = "\u{301}\x1b[65535b".repeat(5);
        live.write_screen(format!("e{one}x漢{one}y").as_bytes());
        // One after the other as well, and the letters behind them are not lost.
        live.write_screen(format!("\r\nk{}z", "\u{301}".repeat(500)).as_bytes());
        let term = live.term();
        let at = |line, column| &term.grid()[Point::new(Line(line), Column(column))];
        let marks = |line, column| at(line, column).zerowidth().map_or(0, <[char]>::len);
        assert_eq!(
            (marks(0, 0), marks(0, 2), marks(1, 0)),
            (MARKS, MARKS, MARKS)
        );
        assert_eq!((at(0, 1).c, at(0, 4).c, at(1, 1).c), ('x', 'y', 'z'));
    }
    #[test]
    fn repeated_signs_and_held_changes_have_an_end() {
        let begun = Instant::now();
        let live = Live::still(1, 100, 30, b"");
        let many = "a\x1b[65535b".repeat(3 * HELD / 9);
        // One that holds everything back until it is shown at once is the worst.
        live.write_screen(format!("\x1b[?2026h{many}").as_bytes());
        live.write_screen(b"\x1b[?2026l\x1b[2J\x1b[Hson");
        assert_eq!(live.shown(), "son");
        assert!(begun.elapsed().as_secs() < 30, "{:?}", begun.elapsed());
        // A whole row is filled as ever.
        live.write_screen(b"\x1b[2J\x1b[H-\x1b[99b");
        assert_eq!(live.shown(), "-".repeat(100));
    }
    #[test]
    fn a_long_address_makes_no_link() {
        let link = |long: usize| {
            let address = format!("https://ornek.example/{}", "a".repeat(long));
            let live = Live::still(1, 20, 4, b"");
            live.write_screen(format!("\x1b]8;;{address}\x07ad\x1b]8;;\x07").as_bytes());
            let term = live.term();
            let cell = &term.grid()[Point::new(Line(0), Column(0))];
            assert_eq!(cell.c, 'a');
            cell.hyperlink().is_some()
        };
        assert!(link(100) && !link(ADDRESS));
    }
}
