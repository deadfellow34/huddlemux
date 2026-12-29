//! The few signs of the window, drawn as lines. iced's own canvas would bring further packages
//! for them, and here is a processor that draws glass already.
use crate::{
    picture::lens::Plate,
    theme::{ORANGE, QUIET, RED, TEXT},
};
use iced::{Color, Element, widget::image};
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    /// Points to where more is: the panel grows upwards.
    More {
        open: bool,
    },
    Radio(bool),
    Check(bool),
    /// Something is wrong.
    Alert,
    // The steps of the work.
    Done,
    Now,
    Skipped,
    Failed,
    Later,
}

/// Logical pixels.
const SIDE: f32 = 16.0;

/// `scale`: how many pixels of the screen a logical one has.
pub fn icon<'a, Message: 'a>(icon: Icon, scale: f32) -> Element<'a, Message> {
    image(handle(icon, scale))
        .width(SIDE)
        .height(SIDE)
        .filter_method(image::FilterMethod::Nearest)
        .into()
}
/// Each one is drawn once for a scale: a new picture would be painted again in every frame.
fn handle(icon: Icon, scale: f32) -> image::Handle {
    type Drawn = (Icon, f32, image::Handle);
    static DRAWN: LazyLock<Mutex<Vec<Drawn>>> = LazyLock::new(Mutex::default);
    let mut drawn = DRAWN.lock().unwrap_or_else(|broken| broken.into_inner());
    if let Some((.., handle)) = drawn.iter().find(|one| (one.0, one.1) == (icon, scale)) {
        return handle.clone();
    }
    let (side, bytes) = draw(icon, scale);
    let handle = image::Handle::from_rgba(side, side, bytes);
    drawn.retain(|one| one.1 == scale);
    drawn.push((icon, scale, handle.clone()));
    handle
}

fn draw(icon: Icon, scale: f32) -> (u32, Vec<u8>) {
    let side = (SIDE * scale).round().max(1.0) as u32;
    let parts = icon.parts();
    let pixel = |i: u32| {
        let at = |i: u32| (i as f32 + 0.5) / scale;
        let point = (at(i % side), at(i / side));
        let all = parts.iter().fold(Color::TRANSPARENT, |under, part| {
            let cover = (0.5 - part.shape.away(point) * scale).clamp(0.0, 1.0);
            over(under, part.color.scale_alpha(cover))
        });
        all.into_rgba8()
    };
    (side, (0..side * side).flat_map(pixel).collect())
}
fn over(under: Color, above: Color) -> Color {
    let a = above.a + under.a * (1.0 - above.a);
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let one = |under_v: f32, v: f32| (v * above.a + under_v * under.a * (1.0 - above.a)) / a;
    Color {
        r: one(under.r, above.r),
        g: one(under.g, above.g),
        b: one(under.b, above.b),
        a,
    }
}

type Point = (f32, f32);

struct Part {
    shape: Shape,
    color: Color,
}
enum Shape {
    Disc(f32),
    Ring(f32, f32),
    /// Its half width as well.
    Line(&'static [Point], f32),
    Square,
    Frame(f32),
}
const SQUARE: Plate = Plate {
    x: 1.0,
    y: 1.0,
    width: 14.0,
    height: 14.0,
    radius: 4.0,
};

impl Shape {
    /// How far a point lies from it, below zero inside.
    fn away(&self, at: Point) -> f32 {
        let middle = (at.0 - SIDE / 2.0).hypot(at.1 - SIDE / 2.0);
        match *self {
            Shape::Disc(radius) => middle - radius,
            Shape::Ring(radius, half) => (middle - radius).abs() - half,
            Shape::Line(points, half) => {
                let each = points.windows(2).map(|two| segment(at, two[0], two[1]));
                each.fold(f32::MAX, f32::min) - half
            }
            Shape::Square => -SQUARE.edge(at.0, at.1).0,
            Shape::Frame(width) => {
                let inside = SQUARE.edge(at.0, at.1).0;
                (inside - width / 2.0).abs() - width / 2.0
            }
        }
    }
}
fn segment(at: Point, a: Point, b: Point) -> f32 {
    let (px, py, bx, by) = (at.0 - a.0, at.1 - a.1, b.0 - a.0, b.1 - a.1);
    let t = ((px * bx + py * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
    (px - bx * t).hypot(py - by * t)
}

impl Icon {
    fn parts(self) -> Vec<Part> {
        const LINE: f32 = 0.85;
        let faint = TEXT.scale_alpha(0.5);
        let part = |shape, color| Part { shape, color };
        match self {
            Icon::More { open: false } => {
                vec![part(
                    Shape::Line(&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)], LINE),
                    QUIET,
                )]
            }
            Icon::More { open: true } => {
                vec![part(
                    Shape::Line(&[(4.0, 6.5), (8.0, 10.5), (12.0, 6.5)], LINE),
                    QUIET,
                )]
            }
            Icon::Radio(true) => vec![
                part(Shape::Ring(6.25, 0.75), ORANGE),
                part(Shape::Disc(3.25), ORANGE),
            ],
            Icon::Radio(false) => vec![part(Shape::Ring(6.4, 0.6), faint)],
            Icon::Check(true) => vec![
                part(Shape::Square, ORANGE),
                part(
                    Shape::Line(&[(4.7, 8.2), (7.1, 10.6), (11.4, 5.7)], 0.95),
                    Color::BLACK,
                ),
            ],
            Icon::Check(false) => vec![part(Shape::Frame(1.2), faint)],
            Icon::Alert => vec![
                part(Shape::Disc(7.0), RED),
                part(Shape::Line(&[(8.0, 4.5), (8.0, 8.4)], 0.95), Color::BLACK),
                part(Shape::Line(&[(8.0, 11.2), (8.0, 11.3)], 1.0), Color::BLACK),
            ],
            Icon::Done => {
                vec![part(
                    Shape::Line(&[(3.8, 8.4), (6.7, 11.3), (12.2, 5.0)], LINE),
                    QUIET,
                )]
            }
            Icon::Now => vec![part(Shape::Disc(3.5), ORANGE)],
            Icon::Skipped => vec![part(Shape::Line(&[(5.0, 8.0), (11.0, 8.0)], LINE), faint)],
            Icon::Failed => vec![
                part(Shape::Line(&[(4.5, 4.5), (11.5, 11.5)], LINE), RED),
                part(Shape::Line(&[(11.5, 4.5), (4.5, 11.5)], LINE), RED),
            ],
            Icon::Later => vec![part(Shape::Disc(1.75), faint)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_is_drawn_once_for_a_scale() {
        let first = handle(Icon::Done, 1.5);
        assert_eq!(first, handle(Icon::Done, 1.5));
        assert_ne!(first, handle(Icon::Failed, 1.5));
    }

    #[test]
    fn a_ticked_box_is_orange_with_a_dark_tick() {
        let (side, bytes) = draw(Icon::Check(true), 2.0);
        let at = |x: f32, y: f32| {
            let i = ((y * 2.0) as u32 * side + (x * 2.0) as u32) as usize * 4;
            [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]
        };
        assert_eq!(side, 32);
        assert_eq!(at(3.0, 3.0), ORANGE.into_rgba8());
        assert_eq!(at(7.1, 10.6), [0, 0, 0, 255]);
        assert_eq!(at(0.0, 0.0)[3], 0);
    }
}
