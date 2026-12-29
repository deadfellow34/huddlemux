//! What a drawing consists of, before it has pixels: shapes and words with roles instead of
//! colours. So one scene serves every theme and every size.
use crate::theme::Ink;
use iced::{Color, Point, Size, Vector};

/// The role of a colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Fg,
    Muted,
    /// Lines that join things.
    Line,
    /// The ground of the whole drawing.
    Ground,
    /// A box and its edge.
    Node,
    Rim,
    /// What holds several boxes together.
    Group,
    GroupRim,
    /// Lines to read a chart by.
    Grid,
    Note,
    NoteRim,
    /// What is urgent.
    Danger,
    /// One of a row of colours that tell parts of a chart apart.
    Series(u8),
    /// A colour the author chose. The theme decides how strong it is: as a ground, as an
    /// edge, or as it is for words.
    Tint([u8; 3]),
    TintRim([u8; 3]),
    Word([u8; 3]),
}
fn mix(a: Color, b: Color, part: f32) -> Color {
    let of = |a: f32, b: f32| a + (b - a) * part;
    Color::from_rgb(of(a.r, b.r), of(a.g, b.g), of(a.b, b.b))
}
fn light(c: Color) -> f32 {
    let of = |v: f32| match v <= 0.04045 {
        true => v / 12.92,
        false => ((v + 0.055) / 1.055).powf(2.4),
    };
    0.2126 * of(c.r) + 0.7152 * of(c.g) + 0.0722 * of(c.b)
}
pub fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
/// The colour, moved towards the text until it can be seen on this ground.
fn seen(color: Color, ground: Color, fg: Color, least: f32) -> Color {
    let steps = (0..=10).map(|n| mix(color, fg, n as f32 / 10.));
    let mut found = fg;
    for step in steps {
        found = step;
        if contrast(step, ground) >= least {
            break;
        }
    }
    found
}
/// Colours that stay apart for every kind of sight, on dark and on light grounds. The order
/// matters: neighbours are the ones that differ most. The last one is for all that follow.
const SERIES: [(u32, u32); 9] = [
    (0x338ced, 0x257de0),
    (0xe76624, 0xf47230),
    (0x00a888, 0x00b894),
    (0xd28e05, 0xf2a600),
    (0xe24d8b, 0xee7fac),
    (0x0aac23, 0x008a17),
    (0x9887ef, 0x6a4ce2),
    (0xeb6263, 0xec4647),
    (0x8a8a88, 0x8f8f8c),
];
impl Tone {
    pub fn color(self, c: &Ink) -> Color {
        let dark = light(c.bg) < 0.2;
        let own = |[r, g, b]: [u8; 3]| Color::from_rgb8(r, g, b);
        match self {
            Self::Fg => c.fg,
            Self::Muted => c.muted,
            Self::Line => mix(c.strong, c.fg, 0.25),
            Self::Ground => c.sunken,
            Self::Node => c.layer,
            Self::Rim => c.strong,
            Self::Group => c.fg.scale_alpha(0.045),
            Self::GroupRim => c.line(),
            Self::Grid => c.fg.scale_alpha(0.13),
            Self::Note => mix(c.sunken, c.gold, 0.14),
            Self::NoteRim => mix(c.sunken, c.gold, 0.5),
            Self::Danger => c.red,
            Self::Series(n) => {
                let (on_dark, on_light) = SERIES[(n as usize).min(SERIES.len() - 1)];
                let rgb = if dark { on_dark } else { on_light };
                Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
            }
            Self::Tint(rgb) => mix(c.layer, own(rgb), if dark { 0.3 } else { 0.24 }),
            Self::TintRim(rgb) => seen(own(rgb), c.sunken, c.fg, 3.),
            Self::Word(rgb) => seen(own(rgb), c.sunken, c.fg, 4.5),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Curve(Point, Point, Point),
    Close,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dash {
    Whole,
    Short,
    Long,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub tone: Tone,
    pub width: f32,
    pub dash: Dash,
}
impl Pen {
    pub fn new(tone: Tone, width: f32) -> Self {
        let dash = Dash::Whole;
        Self { tone, width, dash }
    }
    pub fn dash(self, dash: Dash) -> Self {
        Self { dash, ..self }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Side {
    Left,
    #[default]
    Middle,
    Right,
}
/// How words are set. The size is that of the letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f32,
    pub bold: bool,
    pub slanted: bool,
    pub mono: bool,
}
impl Type {
    pub const fn new(size: f32) -> Self {
        Self {
            size,
            bold: false,
            slanted: false,
            mono: false,
        }
    }
    pub const fn bold(self) -> Self {
        Self { bold: true, ..self }
    }
    pub const fn slanted(self) -> Self {
        Self {
            slanted: true,
            ..self
        }
    }
    /// The height of a line of it.
    pub fn line(self) -> f32 {
        (self.size * 1.4).round()
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Shape {
        steps: Vec<Step>,
        fill: Option<Tone>,
        pen: Option<Pen>,
        /// Straight edges are set on whole pixels.
        crisp: bool,
    },
    /// One line. `at` is the middle of its height, and the side of it that `side` names.
    Words {
        at: Point,
        side: Side,
        text: String,
        kind: Type,
        tone: Tone,
    },
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub size: Size,
    pub items: Vec<Item>,
}

/// The control points of a quarter of a circle.
const ROUND: f32 = 0.5523;
pub fn at(x: f32, y: f32) -> Point {
    Point::new(x, y)
}
/// A rectangle with its corner at `x`, `y`.
pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Step> {
    let r = r.min(w / 2.).min(h / 2.).max(0.);
    let (right, down) = (x + w, y + h);
    if r < 0.1 {
        return polygon(&[at(x, y), at(right, y), at(right, down), at(x, down)]);
    }
    let k = r * (1. - ROUND);
    vec![
        Step::Move(at(x + r, y)),
        Step::Line(at(right - r, y)),
        Step::Curve(at(right - k, y), at(right, y + k), at(right, y + r)),
        Step::Line(at(right, down - r)),
        Step::Curve(
            at(right, down - k),
            at(right - k, down),
            at(right - r, down),
        ),
        Step::Line(at(x + r, down)),
        Step::Curve(at(x + k, down), at(x, down - k), at(x, down - r)),
        Step::Line(at(x, y + r)),
        Step::Curve(at(x, y + k), at(x + k, y), at(x + r, y)),
        Step::Close,
    ]
}
pub fn polygon(points: &[Point]) -> Vec<Step> {
    let mut steps = open(points);
    steps.push(Step::Close);
    steps
}
/// Lines from point to point.
pub fn open(points: &[Point]) -> Vec<Step> {
    let step = |(n, p): (usize, &Point)| match n {
        0 => Step::Move(*p),
        _ => Step::Line(*p),
    };
    points.iter().enumerate().map(step).collect()
}
pub fn oval(middle: Point, rx: f32, ry: f32) -> Vec<Step> {
    let (x, y) = (middle.x, middle.y);
    let (kx, ky) = (rx * ROUND, ry * ROUND);
    vec![
        Step::Move(at(x, y - ry)),
        Step::Curve(at(x + kx, y - ry), at(x + rx, y - ky), at(x + rx, y)),
        Step::Curve(at(x + rx, y + ky), at(x + kx, y + ry), at(x, y + ry)),
        Step::Curve(at(x - kx, y + ry), at(x - rx, y + ky), at(x - rx, y)),
        Step::Curve(at(x - rx, y - ky), at(x - kx, y - ry), at(x, y - ry)),
        Step::Close,
    ]
}
/// The largest letters. A formula can ask for some that no picture could hold.
const LETTER: f32 = 200.;
impl Scene {
    pub fn shape(&mut self, steps: Vec<Step>, fill: Option<Tone>, pen: Option<Pen>) {
        self.items.push(Item::Shape {
            steps,
            fill,
            pen,
            crisp: false,
        })
    }
    /// The same for edges that run along the pixels.
    pub fn crisp(&mut self, steps: Vec<Step>, fill: Option<Tone>, pen: Option<Pen>) {
        self.items.push(Item::Shape {
            steps,
            fill,
            pen,
            crisp: true,
        })
    }
    pub fn words(&mut self, at: Point, side: Side, text: &str, kind: Type, tone: Tone) {
        if !text.is_empty() {
            self.items.push(Item::Words {
                at,
                side,
                text: text.to_owned(),
                kind,
                tone,
            })
        }
    }
    /// Lines under each other around their middle.
    pub fn lines(&mut self, middle: Point, side: Side, lines: &[String], kind: Type, tone: Tone) {
        let first = middle.y - kind.line() * (lines.len() as f32 - 1.) / 2.;
        for (n, text) in lines.iter().enumerate() {
            let y = first + kind.line() * n as f32;
            self.words(at(middle.x, y), side, text, kind, tone)
        }
    }
    pub fn moved(mut self, by: Vector) -> Self {
        for item in &mut self.items {
            match item {
                Item::Words { at, .. } => *at += by,
                Item::Shape { steps, .. } => {
                    for step in steps {
                        *step = match *step {
                            Step::Move(a) => Step::Move(a + by),
                            Step::Line(a) => Step::Line(a + by),
                            Step::Quad(a, b) => Step::Quad(a + by, b + by),
                            Step::Curve(a, b, c) => Step::Curve(a + by, b + by, c + by),
                            Step::Close => Step::Close,
                        }
                    }
                }
            }
        }
        self
    }
    /// Whether every place in it is a number, and all of it of a size that can be drawn.
    pub fn sound(&self) -> bool {
        let point = |p: &Point| p.x.is_finite() && p.y.is_finite();
        let step = |step: &Step| match step {
            Step::Move(a) | Step::Line(a) => point(a),
            Step::Quad(a, b) => point(a) && point(b),
            Step::Curve(a, b, c) => point(a) && point(b) && point(c),
            Step::Close => true,
        };
        let size = |n: f32| n.is_finite() && n > 0. && n <= super::LONGEST;
        size(self.size.width)
            && size(self.size.height)
            && self.items.iter().all(|item| match item {
                Item::Shape { steps, .. } => steps.iter().all(step),
                Item::Words { at, kind, .. } => {
                    point(at) && kind.size.is_finite() && kind.size <= LETTER
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_without_measure_are_refused() {
        for (size, good) in [
            (14., true),
            (LETTER, true),
            (5000., false),
            (f32::NAN, false),
        ] {
            let mut scene = Scene {
                size: Size::new(20., 20.),
                items: Vec::new(),
            };
            scene.words(at(4., 4.), Side::Left, "中", Type::new(size), Tone::Fg);
            assert_eq!(scene.sound(), good, "{size}");
        }
    }

    #[test]
    fn every_role_can_be_seen_in_every_theme() {
        for theme in 0..crate::theme::THEMES.len() as u8 {
            for dark in [true, false] {
                let c = Ink::palette(theme, dark);
                let on = |tone: Tone, ground: Tone| contrast(tone.color(&c), ground.color(&c));
                for ground in [Tone::Ground, Tone::Node, Tone::Note] {
                    assert!(on(Tone::Fg, ground) >= 4.5, "{theme} {ground:?}");
                }
                for line in [Tone::Line, Tone::Rim, Tone::Danger] {
                    assert!(on(line, Tone::Ground) >= 2.9, "{theme} {line:?}");
                }
                for n in 0..SERIES.len() as u8 {
                    let seen = on(Tone::Series(n), Tone::Ground);
                    // Names and numbers stand beside each of them.
                    assert!(seen >= 1.7, "{theme} {dark} {n} {seen}");
                }
                for rgb in [[255, 153, 255], [0, 0, 128], [0, 0, 0], [255, 255, 255]] {
                    assert!(on(Tone::Fg, Tone::Tint(rgb)) >= 4.5, "{theme} {rgb:?}");
                    assert!(
                        on(Tone::TintRim(rgb), Tone::Ground) >= 3.,
                        "{theme} {rgb:?}"
                    );
                    assert!(on(Tone::Word(rgb), Tone::Ground) >= 4.5, "{theme} {rgb:?}");
                }
            }
        }
    }
}
