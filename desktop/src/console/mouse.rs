//! What a program hears of the mouse, and the addresses that the mouse points at.
use super::live::Screen;
use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line, Point},
    term::{
        TermMode,
        cell::{Cell, Flags},
    },
};
use iced::keyboard::Modifiers;
use std::ops::RangeInclusive;

/// The longest address that is looked at, in cells.
const LONG: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Button {
    Left,
    Middle,
    Right,
    None,
    Up,
    Down,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Press,
    Release,
    Move,
}
/// The signs for something that happened with the mouse over this cell, if the program wants
/// to know of it.
pub(super) fn report(
    button: Button,
    kind: Kind,
    held: Modifiers,
    (column, row): (usize, usize),
    mode: TermMode,
) -> Option<Vec<u8>> {
    let wanted = match kind {
        Kind::Move if button == Button::None => mode.contains(TermMode::MOUSE_MOTION),
        Kind::Move => mode.intersects(TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG),
        _ => mode.intersects(TermMode::MOUSE_MODE),
    };
    if !wanted {
        return None;
    }
    let sgr = mode.contains(TermMode::SGR_MOUSE);
    let mut sign = match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
        Button::None => 3,
        Button::Up => 64,
        Button::Down => 65,
    };
    if kind == Kind::Release && !sgr {
        sign = 3
    }
    if kind == Kind::Move {
        sign += 32
    }
    let part = |on: bool, value: u32| if on { value } else { 0 };
    sign += part(held.shift(), 4) + part(held.alt(), 8) + part(held.control(), 16);
    let (x, y) = (column + 1, row + 1);
    if sgr {
        let end = if kind == Kind::Release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{sign};{x};{y}{end}").into_bytes());
    }
    // The old way has one byte for each number.
    let byte = |n: usize| u8::try_from(n + 32).ok();
    let sign = byte(sign as usize)?;
    Some(vec![0x1b, b'[', b'M', sign, byte(x)?, byte(y)?])
}

/// An address on the screen and the cells that show it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Link {
    pub address: String,
    pub cells: RangeInclusive<Point>,
}
/// The first and the last cell of a line that may go on over several rows.
fn whole(term: &Screen, at: Point) -> (Point, Point) {
    let last = Column(term.columns() - 1);
    let goes_on = |line: Line| term.grid()[line][last].flags.contains(Flags::WRAPLINE);
    let (mut top, mut bottom) = (at.line, at.line);
    let rows = LONG / term.columns().max(1);
    while top > term.topmost_line() && (at.line - top).0 < rows as i32 && goes_on(top - 1) {
        top -= 1
    }
    while bottom < term.bottommost_line() && (bottom - at.line).0 < rows as i32 && goes_on(bottom) {
        bottom += 1
    }
    (Point::new(top, Column(0)), Point::new(bottom, last))
}
/// The signs of a line, each with its cell.
fn signs(term: &Screen, from: Point, to: Point) -> Vec<(char, Point)> {
    let hidden = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
    let mut all = Vec::new();
    for line in from.line.0..=to.line.0 {
        for column in 0..term.columns() {
            let at = Point::new(Line(line), Column(column));
            let cell: &Cell = &term.grid()[at];
            if !cell.flags.intersects(hidden) {
                all.push((cell.c, at))
            }
        }
    }
    all
}
/// The end of an address that begins here. What closes a sentence or a bracket around it does
/// not belong to it.
fn end(text: &[(char, Point)]) -> usize {
    let ends = |c: char| c.is_whitespace() || c.is_control() || "\"'<>`{}|\\^│".contains(c);
    let mut long = text
        .iter()
        .position(|(c, _)| ends(*c))
        .unwrap_or(text.len());
    let count = |upto: usize, sign: char| text[..upto].iter().filter(|(c, _)| *c == sign).count();
    while let Some((last, _)) = long.checked_sub(1).map(|at| text[at]) {
        let open = match last {
            ')' => count(long, ')') > count(long, '('),
            ']' => count(long, ']') > count(long, '['),
            last => ".,;:!?".contains(last),
        };
        if !open {
            break;
        }
        long -= 1
    }
    long
}
/// The address under this cell: one that the program has given to its words, or one that
/// stands there to be read.
pub(super) fn link(term: &Screen, at: Point) -> Option<Link> {
    let inside = at.line >= term.topmost_line() && at.line <= term.bottommost_line();
    if !inside || at.column >= term.columns() {
        return None;
    }
    let (from, to) = whole(term, at);
    let text = signs(term, from, to);
    let here = text.iter().rposition(|(_, cell)| *cell <= at)?;
    if let Some(own) = term.grid()[at].hyperlink() {
        let same =
            |(_, cell): &(char, Point)| term.grid()[*cell].hyperlink().as_ref() == Some(&own);
        let first = here - text[..here].iter().rev().take_while(|c| same(c)).count();
        // None when the cell is the hidden half of a sign that was written over.
        let after = text[here..].iter().take_while(|c| same(c)).count();
        let last = here + after.checked_sub(1)?;
        let address = own.uri().to_owned();
        return crate::platform::web_address(&address).then(|| Link {
            address,
            cells: text[first].1..=text[last].1,
        });
    }
    for scheme in ["https://", "http://"] {
        let begins = |from: usize| {
            let mut signs = text[from..].iter().map(|(c, _)| *c);
            scheme.chars().all(|c| signs.next() == Some(c))
        };
        // From the cell backwards, so the nearest one is found.
        let Some(first) = (0..=here).rev().find(|from| begins(*from)) else {
            continue;
        };
        let long = end(&text[first..]);
        if first + long <= here || long <= scheme.len() {
            continue;
        }
        let address: String = text[first..first + long].iter().map(|(c, _)| c).collect();
        let cells = text[first].1..=text[first + long - 1].1;
        if crate::platform::web_address(&address) {
            return Some(Link { address, cells });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{super::live::Live, *};

    fn at(line: i32, column: usize) -> Point {
        Point::new(Line(line), Column(column))
    }
    #[test]
    fn a_program_hears_of_the_mouse_only_when_it_wants_to() {
        let none = Modifiers::empty();
        let of = |button, kind, held, mode| {
            report(button, kind, held, (4, 2), mode).map(|b| String::from_utf8(b).unwrap())
        };
        let click = TermMode::MOUSE_REPORT_CLICK;
        let sgr = click | TermMode::SGR_MOUSE;
        let (left, press) = (Button::Left, Kind::Press);
        assert_eq!(of(left, press, none, TermMode::NONE), None);
        assert_eq!(of(left, press, none, sgr).unwrap(), "\x1b[<0;5;3M");
        assert_eq!(of(left, Kind::Release, none, sgr).unwrap(), "\x1b[<0;5;3m");
        let held = Modifiers::CTRL | Modifiers::SHIFT;
        assert_eq!(
            of(Button::Right, press, held, sgr).unwrap(),
            "\x1b[<22;5;3M"
        );
        assert_eq!(of(Button::Up, press, none, sgr).unwrap(), "\x1b[<64;5;3M");
        assert_eq!(of(left, press, none, click).unwrap(), "\x1b[M %#");
        assert_eq!(of(left, Kind::Release, none, click).unwrap(), "\x1b[M#%#");
        // Moves are for those who ask for them.
        assert_eq!(of(left, Kind::Move, none, sgr), None);
        let drag = sgr | TermMode::MOUSE_DRAG;
        assert_eq!(of(left, Kind::Move, none, drag).unwrap(), "\x1b[<32;5;3M");
        assert_eq!(of(Button::None, Kind::Move, none, drag), None);
        let all = sgr | TermMode::MOUSE_MOTION;
        assert_eq!(
            of(Button::None, Kind::Move, none, all).unwrap(),
            "\x1b[<35;5;3M"
        );
        // A place that does not fit into a byte cannot be told the old way.
        assert_eq!(report(left, press, none, (300, 0), click), None);
    }
    #[test]
    fn an_address_is_found_under_the_mouse_also_over_two_rows() {
        let text = "bak (https://a.example/yol_(1)). son\r\nhttp://b.example/cok/uzun/bir/yol/burada?a=1&b=2 x";
        let live = Live::still(1, 30, 6, text.as_bytes());
        let term = live.term();
        let address = |line, column| link(&term, at(line, column)).map(|l| l.address);
        let first = "https://a.example/yol_(1)";
        assert_eq!(address(0, 5).as_deref(), Some(first));
        assert_eq!(address(0, 29).as_deref(), Some(first));
        assert_eq!((address(0, 1), address(0, 4)), (None, None));
        // The end of the first line stands in the second row.
        assert_eq!(address(1, 0), None);
        let second = "http://b.example/cok/uzun/bir/yol/burada?a=1&b=2";
        assert_eq!(address(2, 3).as_deref(), Some(second));
        assert_eq!(address(3, 3).as_deref(), Some(second));
        assert_eq!(address(3, 19), None);
        let cells = link(&term, at(3, 3)).unwrap().cells;
        assert_eq!((*cells.start(), *cells.end()), (at(2, 0), at(3, 17)));
        assert_eq!(link(&term, at(99, 0)), None);
    }
    #[test]
    fn words_with_an_address_of_the_program_lead_only_to_pages() {
        let text = "\x1b]8;;https://a.example/x\x1b\\belge\x1b]8;;\x1b\\ \x1b]8;;file:///etc/passwd\x07dosya\x1b]8;;\x07";
        let live = Live::still(1, 40, 4, text.as_bytes());
        let term = live.term();
        let found = link(&term, at(0, 2)).unwrap();
        assert_eq!(found.address, "https://a.example/x");
        assert_eq!(
            (*found.cells.start(), *found.cells.end()),
            (at(0, 0), at(0, 4))
        );
        assert_eq!(link(&term, at(0, 8)), None);
    }
    #[test]
    fn the_half_of_a_sign_that_was_written_over_leads_nowhere() {
        let live = Live::still(1, 20, 4, b"");
        let written = "\x1b[H\x1b]8;;https://a.b\x07漢\x1b]8;;\x07\r\x1b[X";
        live.write_screen(written.as_bytes());
        let term = live.term();
        assert!(term.grid()[at(0, 1)].hyperlink().is_some());
        for column in 0..20 {
            assert_eq!(link(&term, at(0, column)), None)
        }
    }
}
