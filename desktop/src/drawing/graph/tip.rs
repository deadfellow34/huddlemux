//! The tips at the ends of lines.
use crate::drawing::scene::{Pen, Scene, Tone, open, oval, polygon};
use iced::{Point, Vector};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tip {
    None,
    Arrow,
    Open,
    Circle,
    Cross,
    Hollow,
    Diamond,
    DiamondHollow,
    /// How many there are, in the signs of tables: bars, a ring and a foot.
    One,
    MaybeOne,
    Many,
    MaybeMany,
}
impl Tip {
    /// How much of the end of a line it takes.
    pub fn length(self) -> f32 {
        match self {
            Self::None => 0.,
            Self::Arrow | Self::Open | Self::Circle => 9.,
            Self::Cross | Self::One => 12.,
            Self::Hollow => 13.,
            Self::Diamond | Self::DiamondHollow => 16.,
            Self::MaybeOne | Self::Many | Self::MaybeMany => 20.,
        }
    }
    /// So much of the line is left out, because the tip covers it.
    pub fn covers(self) -> f32 {
        match self {
            Self::Arrow => 7.,
            Self::Circle => 8.,
            Self::Hollow => 12.,
            Self::Diamond | Self::DiamondHollow => 15.,
            _ => 0.,
        }
    }
}
/// The tip of a line that ends at `end` and goes towards `to`.
pub fn point(scene: &mut Scene, tip: Tip, end: Point, to: Vector, pen: Pen) {
    let side = Vector::new(-to.y, to.x);
    // A place so far back on the line, and so far beside it.
    let p = |back: f32, off: f32| end - to * back + side * off;
    let bar = |scene: &mut Scene, back: f32| {
        scene.shape(open(&[p(back, -6.), p(back, 6.)]), None, Some(pen))
    };
    let foot = |scene: &mut Scene| {
        for off in [-6., 6.] {
            scene.shape(open(&[p(11., 0.), p(0., off)]), None, Some(pen))
        }
    };
    let ring = |scene: &mut Scene, back: f32| {
        scene.shape(oval(p(back, 0.), 4., 4.), Some(Tone::Ground), Some(pen))
    };
    match tip {
        Tip::None => {}
        Tip::Arrow => {
            let steps = polygon(&[p(0., 0.), p(9., 4.4), p(9., -4.4)]);
            scene.shape(steps, Some(pen.tone), None)
        }
        Tip::Open => {
            let steps = open(&[p(8., 5.), p(0.5, 0.), p(8., -5.)]);
            scene.shape(steps, None, Some(pen))
        }
        Tip::Circle => ring(scene, 4.5),
        Tip::Cross => {
            for by in [-1., 1.] {
                let steps = open(&[p(3., 4. * by), p(11., -4. * by)]);
                scene.shape(steps, None, Some(pen))
            }
        }
        Tip::Hollow => {
            let steps = polygon(&[p(0.5, 0.), p(12., 6.5), p(12., -6.5)]);
            scene.shape(steps, Some(Tone::Ground), Some(pen))
        }
        Tip::Diamond | Tip::DiamondHollow => {
            let steps = polygon(&[p(0.5, 0.), p(7.75, 4.8), p(15., 0.), p(7.75, -4.8)]);
            let ground = if tip == Tip::Diamond {
                pen.tone
            } else {
                Tone::Ground
            };
            scene.shape(steps, Some(ground), Some(pen))
        }
        Tip::One => {
            bar(scene, 6.);
            bar(scene, 10.)
        }
        Tip::MaybeOne => {
            bar(scene, 6.);
            ring(scene, 14.)
        }
        Tip::Many => {
            foot(scene);
            bar(scene, 15.)
        }
        Tip::MaybeMany => {
            foot(scene);
            ring(scene, 15.5)
        }
    }
}
/// A line from point to point with a tip at each end.
pub fn line(scene: &mut Scene, points: &[Point], tips: [Tip; 2], pen: Pen) {
    let [first, second, before, last] = match points {
        [a, b] => [*a, *b, *a, *b],
        [a, b, .., c, d] => [*a, *b, *c, *d],
        _ => return,
    };
    let ends = [(first, first - second), (last, last - before)];
    let ends = ends.map(|(place, to)| (place, to * (1. / to.x.hypot(to.y).max(0.001))));
    let mut points = points.to_vec();
    let far = points.len() - 1;
    points[0] = first - ends[0].1 * tips[0].covers();
    points[far] = last - ends[1].1 * tips[1].covers();
    scene.shape(open(&points), None, Some(pen));
    for (tip, (place, to)) in tips.into_iter().zip(ends) {
        point(scene, tip, place, to, Pen::new(pen.tone, 1.4))
    }
}
