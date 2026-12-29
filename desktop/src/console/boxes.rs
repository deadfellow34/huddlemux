//! Frames, blocks and dots, drawn as shapes. In the letters of a font they have gaps between
//! the rows, and many fonts have none of them.
use iced::{Point, Rectangle, Size};

/// How a line leaves the middle of a cell to one side.
#[derive(Clone, Copy, PartialEq)]
enum Arm {
    None,
    Thin,
    Thick,
    Double,
}
/// The arms of 2500 to 257F to the left, right, top and bottom: 0 none, 1 thin, 2 thick,
/// 3 double. Rows of sixteen. Those that are no lines from the middle are 0000.
const ARMS: [&str; 8] = [
    "1100 2200 0011 0022 0000 0000 0000 0000 0000 0000 0000 0000 0101 0201 0102 0202",
    "1001 2001 1002 2002 0110 0210 0120 0220 1010 2010 1020 2020 0111 0211 0121 0112",
    "0122 0221 0212 0222 1011 2011 1021 1012 1022 2021 2012 2022 1101 2101 1201 2201",
    "1102 2102 1202 2202 1110 2110 1210 2210 1120 2120 1220 2220 1111 2111 1211 2211",
    "1121 1112 1122 2121 1221 2112 1212 2221 2212 2122 1222 2222 0000 0000 0000 0000",
    "3300 0033 0301 0103 0303 3001 1003 3003 0310 0130 0330 3010 1030 3030 0311 0133",
    "0333 3011 1033 3033 3301 1103 3303 3310 1130 3330 3311 1133 3333 0000 0000 0000",
    "0000 0000 0000 0000 1000 0010 0100 0001 2000 0020 0200 0002 1200 0012 2100 0021",
];
/// Dots of a round corner.
const DOTS: usize = 14;

/// One piece of a sign.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Piece {
    pub at: Rectangle,
    /// How much of the colour it has.
    pub ink: f32,
    pub round: bool,
}
fn piece(x: f32, y: f32, width: f32, height: f32) -> Piece {
    Piece {
        at: Rectangle::new(Point::new(x, y), Size::new(width, height)),
        ink: 1.,
        round: false,
    }
}

/// The shapes of a sign in a cell of this size, or none if a font has to draw it. `one` is how
/// thick a thin line is.
pub(super) fn pieces(sign: char, cell: Size, one: f32) -> Option<Vec<Piece>> {
    match sign {
        '\u{2504}'..='\u{250b}' | '\u{254c}'..='\u{254f}' => Some(dashes(sign, cell, one)),
        '\u{256d}'..='\u{2570}' => Some(corner(sign, cell, one)),
        '\u{2571}'..='\u{2573}' => None,
        '\u{2500}'..='\u{257f}' => Some(lines(arms(sign), cell, one)),
        '\u{2580}'..='\u{259f}' => Some(block(sign, cell)),
        '\u{2800}'..='\u{28ff}' => Some(braille(sign, cell)),
        _ => None,
    }
}
fn arms(sign: char) -> [Arm; 4] {
    let n = sign as usize - 0x2500;
    let word = ARMS[n / 16].split(' ').nth(n % 16).unwrap_or("0000");
    let mut all = word.bytes().map(|arm| match arm {
        b'1' => Arm::Thin,
        b'2' => Arm::Thick,
        b'3' => Arm::Double,
        _ => Arm::None,
    });
    [(); 4].map(|()| all.next().unwrap_or(Arm::None))
}
/// The lines from the middle to the sides.
fn lines([left, right, up, down]: [Arm; 4], cell: Size, one: f32) -> Vec<Piece> {
    let mut all = Vec::new();
    let room = (cell, one);
    arm(&mut all, room, right, left, [up, down], (false, false));
    arm(&mut all, room, left, right, [up, down], (false, true));
    arm(&mut all, room, down, up, [left, right], (true, false));
    arm(&mut all, room, up, down, [left, right], (true, true));
    all
}
/// One of them. `over` lies on the other side of the middle, `beside` are the two that cross
/// it, the one with the smaller number first. (stands, goes back): it goes down or to the
/// right, and with `back` the other way.
fn arm(
    all: &mut Vec<Piece>,
    (cell, one): (Size, f32),
    own: Arm,
    over: Arm,
    beside: [Arm; 2],
    (stands, back): (bool, bool),
) {
    let (long, wide) = match stands {
        true => (cell.height, cell.width),
        false => (cell.width, cell.height),
    };
    // Two lines of a double one stand so far beside the middle.
    let gap = one * 1.5;
    let side = if back { -1. } else { 1. };
    let double = beside.map(|arm| arm == Arm::Double);
    let mut line = |shift: f32, thick: f32, from: f32| {
        let (middle, far) = (long / 2. + from * side, if back { 0. } else { long });
        // The corner is filled.
        let near = middle - side * thick.max(one) / 2.;
        let (from, to) = (near.min(far), near.max(far));
        let across = wide / 2. + shift - thick / 2.;
        all.push(match stands {
            true => piece(across, from, thick, to - from),
            false => piece(from, across, to - from, thick),
        })
    };
    let single = match (over == Arm::None, double) {
        (true, [true, true]) => gap,
        (true, [false, false]) | (false, _) => 0.,
        (true, _) => -gap,
    };
    match own {
        Arm::None => {}
        Arm::Thin => line(0., one, single),
        Arm::Thick => line(0., one * 2., single),
        Arm::Double => {
            for (at, shift) in [(0, -gap), (1, gap)] {
                // It ends at the near line of the one that crosses on its side, or goes round
                // the corner of the one on the other side.
                let from = match (double[at], double[1 - at]) {
                    (true, _) => gap,
                    (false, true) => -gap,
                    _ => 0.,
                };
                line(shift, one, from)
            }
        }
    }
}
fn dashes(sign: char, cell: Size, one: f32) -> Vec<Piece> {
    let n = sign as u32;
    let parts = match n {
        0x2504..=0x2507 => 3,
        0x2508..=0x250b => 4,
        _ => 2,
    };
    let (stands, thick) = match n {
        0x254c.. => (n >= 0x254e, n % 2 == 1),
        _ => (n % 4 >= 2, n % 2 == 1),
    };
    let one = one * if thick { 2. } else { 1. };
    let long = if stands { cell.height } else { cell.width };
    let step = long / parts as f32;
    let part = |i: usize| {
        let from = step * (i as f32 + 0.2);
        match stands {
            true => piece((cell.width - one) / 2., from, one, step * 0.6),
            false => piece(from, (cell.height - one) / 2., step * 0.6, one),
        }
    };
    (0..parts).map(part).collect()
}
/// A round corner: two short lines and dots between them.
fn corner(sign: char, cell: Size, one: f32) -> Vec<Piece> {
    let radius = cell.width.min(cell.height) / 2.;
    let (x, y) = (cell.width / 2., cell.height / 2.);
    // Whether the lines go to the right, and down.
    let (right, down) = match sign {
        '\u{256d}' => (true, true),
        '\u{256e}' => (false, true),
        '\u{256f}' => (false, false),
        _ => (true, false),
    };
    let (sx, sy) = (if right { 1. } else { -1. }, if down { 1. } else { -1. });
    let far = (
        if right { cell.width } else { 0. },
        if down { cell.height } else { 0. },
    );
    let mut all = Vec::with_capacity(DOTS + 2);
    let (from, to) = (x + sx * radius, far.0);
    all.push(piece(from.min(to), y - one / 2., (to - from).abs(), one));
    let (from, to) = (y + sy * radius, far.1);
    all.push(piece(x - one / 2., from.min(to), one, (to - from).abs()));
    for i in 0..DOTS {
        let turn = std::f32::consts::FRAC_PI_2 * (i as f32 + 0.5) / DOTS as f32;
        let at_x = x + sx * radius * (1. - turn.cos());
        let at_y = y + sy * radius * (1. - turn.sin());
        // The last ones would look over the edge.
        let inside = |at: f32, long: f32| (at - one / 2.).clamp(0., long - one);
        let dot = piece(
            inside(at_x, cell.width),
            inside(at_y, cell.height),
            one,
            one,
        );
        all.push(Piece { round: true, ..dot })
    }
    all.retain(|piece| piece.at.width > 0. && piece.at.height > 0.);
    all
}
fn block(sign: char, Size { width, height }: Size) -> Vec<Piece> {
    let n = sign as u32 - 0x2580;
    let (x, y) = (width / 2., height / 2.);
    let shade = |ink| Piece {
        ink,
        ..piece(0., 0., width, height)
    };
    let one = match n {
        0 => piece(0., 0., width, y),
        // From the bottom, one eighth more each time.
        1..=8 => {
            let high = height * n as f32 / 8.;
            piece(0., height - high, width, high)
        }
        9..=15 => piece(0., 0., width * (16 - n) as f32 / 8., height),
        0x10 => piece(x, 0., width - x, height),
        0x11 => shade(0.25),
        0x12 => shade(0.5),
        0x13 => shade(0.75),
        0x14 => piece(0., 0., width, height / 8.),
        0x15 => piece(width * 7. / 8., 0., width / 8., height),
        // Quarters: top left, top right, bottom left, bottom right.
        n => {
            let quarters: [u8; 10] = [
                0b0010, 0b0001, 0b1000, 0b1011, 0b1001, 0b1110, 0b1101, 0b0100, 0b0110, 0b0111,
            ];
            let own = quarters[n as usize - 0x16];
            let places = [
                (0b1000, 0., 0.),
                (0b0100, x, 0.),
                (0b0010, 0., y),
                (0b0001, x, y),
            ];
            let own = places.into_iter().filter(|(bit, ..)| own & bit != 0);
            return own.map(|(_, left, top)| piece(left, top, x, y)).collect();
        }
    };
    vec![one]
}
fn braille(sign: char, cell: Size) -> Vec<Piece> {
    let dots = sign as u32 - 0x2800;
    let size = (cell.width / 4.).min(cell.height / 8.).max(1.);
    // The bits go down the left side, then the right one, and the last row came later.
    let places = [
        (0, 0),
        (0, 1),
        (0, 2),
        (1, 0),
        (1, 1),
        (1, 2),
        (0, 3),
        (1, 3),
    ];
    let own = places.into_iter().enumerate();
    let own = own.filter(|(bit, _)| dots & 1 << bit != 0);
    own.map(|(_, (column, row))| {
        let x = cell.width * (0.25 + 0.5 * column as f32) - size / 2.;
        let y = cell.height * (0.125 + 0.25 * row as f32) - size / 2.;
        Piece {
            round: true,
            ..piece(x, y, size, size)
        }
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: Size = Size::new(8., 18.);
    /// The sides that the lines of a sign reach: left, right, top, bottom.
    fn sides(sign: char) -> [bool; 4] {
        let all = pieces(sign, CELL, 1.).unwrap();
        let any = |of: &dyn Fn(Rectangle) -> bool| all.iter().any(|p| of(p.at));
        [
            any(&|at| at.x <= 0.),
            any(&|at| at.x + at.width >= CELL.width - 0.01),
            any(&|at| at.y <= 0.),
            any(&|at| at.y + at.height >= CELL.height - 0.01),
        ]
    }
    #[test]
    fn frames_reach_the_edges_so_that_they_join() {
        for (signs, wanted) in [
            ("─━═", [true, true, false, false]),
            ("│┃║", [false, false, true, true]),
            ("┌╔╭┏╒╓", [false, true, false, true]),
            ("┐╗╮┓", [true, false, false, true]),
            ("└╚╰┗", [false, true, true, false]),
            ("┘╝╯┛", [true, false, true, false]),
            ("├╠┣╟╞", [false, true, true, true]),
            ("┤╣┫", [true, false, true, true]),
            ("┬╦┳", [true, true, false, true]),
            ("┴╩┻", [true, true, true, false]),
            ("┼╬╋╪╫", [true; 4]),
        ] {
            for sign in signs.chars() {
                assert_eq!(sides(sign), wanted, "{sign}")
            }
        }
    }
    #[test]
    fn every_piece_stays_in_its_cell() {
        let all = ('\u{2500}'..='\u{259f}').chain('\u{2800}'..='\u{28ff}');
        for sign in all {
            let Some(pieces) = pieces(sign, CELL, 1.) else {
                assert!("╱╲╳".contains(sign), "{sign}");
                continue;
            };
            assert!(!pieces.is_empty() || sign == '\u{2800}', "{sign:?}");
            for Piece { at, .. } in pieces {
                let inside = at.x > -0.01 && at.y > -0.01;
                let inside = inside && at.x + at.width < CELL.width + 0.01;
                assert!(
                    inside && at.y + at.height < CELL.height + 0.01,
                    "{sign} {at:?}"
                );
                assert!(at.width > 0. && at.height > 0., "{sign} {at:?}")
            }
        }
        assert_eq!(pieces('a', CELL, 1.), None);
    }
    #[test]
    fn blocks_fill_what_their_name_says() {
        let share = |sign| {
            let all = pieces(sign, CELL, 1.).unwrap();
            let all = all.iter().map(|p| p.at.width * p.at.height * p.ink);
            all.sum::<f32>() / (CELL.width * CELL.height)
        };
        for (sign, wanted) in [
            ('█', 1.),
            ('▀', 0.5),
            ('▄', 0.5),
            ('▌', 0.5),
            ('▐', 0.5),
            ('▁', 0.125),
            ('▏', 0.125),
            ('░', 0.25),
            ('▓', 0.75),
            ('▖', 0.25),
            ('▚', 0.5),
            ('▟', 0.75),
        ] {
            assert!(
                (share(sign) - wanted).abs() < 0.001,
                "{sign}: {}",
                share(sign)
            );
        }
        assert_eq!(pieces('⣿', CELL, 1.).unwrap().len(), 8);
        assert_eq!(pieces('⠁', CELL, 1.).unwrap().len(), 1);
    }
}
