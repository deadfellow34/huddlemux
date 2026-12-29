//! Gives a scene its pixels. It runs beside the window; the lock on the fonts, which the
//! window needs as well, is only held for one line of words at a time.
use super::scene::{Dash, Item, Pen, Scene, Side, Step, Type};
use crate::theme::{Ink, face, mono, weight};
use iced::{
    Color, Font, Point, Size,
    advanced::graphics::text::{
        cosmic_text::{Buffer, Metrics, Shaping, SwashCache, SwashContent},
        font_system, to_attributes,
    },
    font::{Style, Weight},
};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, StrokeDash, Transform,
};

/// No drawing gets more pixels than this.
const MOST: f32 = 12_000_000.;
/// Nor a side longer than this.
const SIDE: f32 = 8192.;

/// Nor is more painted for it, counting all that lies on each other. A formula can lay
/// thousands of large boxes on one place, which would take a computer for a long time.
const WORK: f32 = 400_000_000.;

/// The letters of the fonts are not made larger than this.
const TALL: f32 = 1200.;

/// Pixels in rows from the top, four bytes for each: red, green, blue and how much it covers.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}
/// The scale at which a scene of this size can be drawn at most.
pub fn bounded(scene: &Scene, scale: f32) -> f32 {
    let (w, h) = (scene.size.width.max(1.), scene.size.height.max(1.));
    scale
        .min(SIDE / w)
        .min(SIDE / h)
        .min((MOST / (w * h)).sqrt())
}
/// So many points of the page an item covers at most.
fn area(item: &Item, page: Size) -> f32 {
    let all = page.width * page.height;
    let own = match item {
        Item::Words { text, kind, .. } => text.chars().count() as f32 * kind.size * kind.size,
        Item::Shape {
            steps, fill, pen, ..
        } => {
            let (mut low, mut high) = (page, Size::ZERO);
            let mut reach = |p: &Point| {
                low = Size::new(low.width.min(p.x.max(0.)), low.height.min(p.y.max(0.)));
                high = Size::new(high.width.max(p.x), high.height.max(p.y))
            };
            for step in steps {
                match step {
                    Step::Move(a) | Step::Line(a) => reach(a),
                    Step::Quad(a, b) => [a, b].into_iter().for_each(&mut reach),
                    Step::Curve(a, b, c) => [a, b, c].into_iter().for_each(&mut reach),
                    Step::Close => {}
                }
            }
            let side = |low: f32, high: f32, most: f32| (high.min(most) - low).max(0.);
            let wide = side(low.width, high.width, page.width);
            let tall = side(low.height, high.height, page.height);
            let inner = fill.map_or(0., |_| wide * tall);
            inner + pen.map_or(0., |pen| (wide + tall) * 2. * pen.width)
        }
    };
    own.min(all)
}
/// `scale` is the number of pixels for one point of the scene. `ground` is what lies behind all
/// of it; without one it can be put on any colour.
pub fn paint(scene: &Scene, c: &Ink, scale: f32, ground: Option<Color>) -> Option<Pixels> {
    if !scene.sound() || !scale.is_finite() || scale <= 0. {
        return None;
    }
    let scale = bounded(scene, scale);
    let side = |n: f32| ((n * scale).ceil() as u32).max(1);
    let (width, height) = (side(scene.size.width), side(scene.size.height));
    let mut map = Pixmap::new(width, height)?;
    if let Some(ground) = ground {
        map.fill(tone(ground))
    }
    let mut swash = SwashCache::new();
    let mut work = 0.;
    for item in &scene.items {
        work += area(item, scene.size) * scale * scale;
        if work > WORK {
            return None;
        }
        match item {
            Item::Shape {
                steps,
                fill,
                pen,
                crisp,
            } => {
                let pen = pen.map(|pen| broad(pen, scale, *crisp));
                let snap = pen.filter(|_| *crisp).map(|pen| pen.width);
                let Some(path) = path(steps, scale, snap, *crisp) else {
                    continue;
                };
                if let Some(tone) = fill {
                    let paint = solid(tone.color(c));
                    map.fill_path(
                        &path,
                        &paint,
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    )
                }
                if let Some(pen) = pen {
                    let paint = solid(pen.tone.color(c));
                    map.stroke_path(&path, &paint, &stroke(pen), Transform::identity(), None)
                }
            }
            Item::Words {
                at,
                side,
                text,
                kind,
                tone,
            } => letters(
                &mut map,
                &mut swash,
                (*at, *side),
                text,
                *kind,
                tone.color(c),
                scale,
            ),
        }
    }
    // The window mixes neighbours without a look at how much they cover, so black that covers
    // nothing would be seen as a dark line around everything.
    let empty = tone(c.fg.scale_alpha(0.)).to_color_u8();
    let bytes = map.pixels().iter().flat_map(|p| {
        let p = if p.alpha() == 0 {
            empty
        } else {
            p.demultiply()
        };
        [p.red(), p.green(), p.blue(), p.alpha()]
    });
    Some(Pixels {
        width,
        height,
        bytes: bytes.collect(),
    })
}
fn tone(color: Color) -> tiny_skia::Color {
    let part = |v: f32| v.clamp(0., 1.);
    tiny_skia::Color::from_rgba(part(color.r), part(color.g), part(color.b), part(color.a))
        .unwrap_or(tiny_skia::Color::BLACK)
}
fn solid<'a>(color: Color) -> Paint<'a> {
    let mut paint = Paint::default();
    paint.set_color(tone(color));
    paint.anti_alias = true;
    paint
}
/// The pen in pixels. One that runs along the pixels has a whole number of them.
fn broad(pen: Pen, scale: f32, crisp: bool) -> Pen {
    let width = pen.width * scale;
    let width = if crisp { width.round() } else { width };
    Pen {
        width: width.max(1.),
        ..pen
    }
}
fn stroke(pen: Pen) -> Stroke {
    let dash = match pen.dash {
        Dash::Whole => None,
        Dash::Short => StrokeDash::new(vec![pen.width * 2.4, pen.width * 2.4], 0.),
        Dash::Long => StrokeDash::new(vec![pen.width * 5., pen.width * 3.6], 0.),
    };
    Stroke {
        width: pen.width,
        line_cap: LineCap::Butt,
        line_join: LineJoin::Round,
        dash,
        ..Default::default()
    }
}
fn path(steps: &[Step], scale: f32, pen: Option<f32>, crisp: bool) -> Option<Path> {
    // The middle of a line of one pixel lies in the middle of a pixel.
    let half = pen.map_or(0., |width| (width as u32 % 2) as f32 / 2.);
    let grid = |v: f32| match crisp {
        true => (v * scale - half).round() + half,
        false => v * scale,
    };
    let p = |p: Point| (grid(p.x), grid(p.y));
    let mut path = PathBuilder::new();
    for step in steps {
        match *step {
            Step::Move(a) => path.move_to(p(a).0, p(a).1),
            Step::Line(a) => path.line_to(p(a).0, p(a).1),
            Step::Quad(a, b) => path.quad_to(p(a).0, p(a).1, p(b).0, p(b).1),
            Step::Curve(a, b, c) => {
                let [a, b, c] = [a, b, c].map(p);
                path.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1)
            }
            Step::Close => path.close(),
        }
    }
    path.finish()
}
/// The face of the app for these words.
pub fn font(kind: Type) -> Font {
    let own = match (kind.mono, kind.bold) {
        (true, _) => mono(),
        (false, true) => weight(Weight::Semibold),
        (false, false) => face(),
    };
    match kind.slanted {
        true => Font {
            style: Style::Italic,
            ..own
        },
        false => own,
    }
}
fn letters(
    map: &mut Pixmap,
    swash: &mut SwashCache,
    (at, side): (Point, Side),
    text: &str,
    kind: Type,
    color: Color,
    scale: f32,
) {
    // A drawing without its words is still better than a window that stands.
    let Ok(mut fonts) = font_system().write() else {
        return;
    };
    let fonts = fonts.raw();
    let size = (kind.size * scale).clamp(1., TALL);
    let metrics = Metrics::new(size, size * 1.4);
    let mut buffer = Buffer::new_empty(metrics);
    buffer.set_size(fonts, None, None);
    let attributes = to_attributes(font(kind));
    buffer.set_text(fonts, text, &attributes, Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    for run in buffer.layout_runs().take(1) {
        let left = match side {
            Side::Left => 0.,
            Side::Middle => run.line_w / 2.,
            Side::Right => run.line_w,
        };
        let x = at.x * scale - left;
        let y = (at.y * scale - metrics.line_height / 2. + run.line_y).round();
        for glyph in run.glyphs {
            let glyph = glyph.physical((x, y), 1.);
            let Some(image) = swash.get_image_uncached(fonts, glyph.cache_key) else {
                continue;
            };
            let place = image.placement;
            let corner = (glyph.x + place.left, glyph.y - place.top);
            let colored = match image.content {
                SwashContent::Mask => false,
                SwashContent::Color => true,
                SwashContent::SubpixelMask => continue,
            };
            stamp(map, corner, place.width, &image.data, colored, color)
        }
    }
}
/// Lays a letter over what is there: its shape in this colour, or a coloured picture.
fn stamp(
    map: &mut Pixmap,
    (left, top): (i32, i32),
    width: u32,
    data: &[u8],
    colored: bool,
    color: Color,
) {
    if width == 0 {
        return;
    }
    let (across, down) = (map.width() as i32, map.height() as i32);
    let step = if colored { 4 } else { 1 };
    let bytes = map.data_mut();
    for (n, dot) in data.chunks_exact(step).enumerate() {
        let x = left + (n % width as usize) as i32;
        let y = top + (n / width as usize) as i32;
        if x < 0 || y < 0 || x >= across || y >= down {
            continue;
        }
        let (rgb, cover) = match dot {
            [r, g, b, a] => (
                [*r, *g, *b].map(|v| f32::from(v) / 255.),
                f32::from(*a) / 255.,
            ),
            [a, ..] => ([color.r, color.g, color.b], f32::from(*a) / 255. * color.a),
            [] => continue,
        };
        let from = (y as usize * across as usize + x as usize) * 4;
        let Some(under) = bytes.get_mut(from..from + 4) else {
            continue;
        };
        let rest = 1. - cover;
        for (n, v) in under.iter_mut().enumerate() {
            let over = rgb.get(n).map_or(cover, |v| v * cover);
            *v = (over * 255. + f32::from(*v) * rest).round().clamp(0., 255.) as u8
        }
        // A colour is never stronger than what it covers.
        let alpha = under[3];
        under[..3].iter_mut().for_each(|v| *v = (*v).min(alpha))
    }
}

#[cfg(test)]
mod tests {
    use super::super::scene::{Tone, at, polygon, rounded};
    use super::*;

    fn scene(size: Size) -> Scene {
        let mut scene = Scene {
            size,
            ..Default::default()
        };
        let edge = Some(Pen::new(Tone::Rim, 1.));
        scene.crisp(rounded(2., 2., 20., 12., 3.), Some(Tone::Node), edge);
        scene.words(at(12., 8.), Side::Middle, "ş", Type::new(10.), Tone::Fg);
        scene
    }
    #[test]
    fn a_scene_becomes_pixels_of_the_asked_scale() {
        let c = Ink::new(true);
        let one = paint(&scene(Size::new(24., 16.)), &c, 1., None).unwrap();
        assert_eq!((one.width, one.height), (24, 16));
        assert_eq!(one.bytes.len(), 24 * 16 * 4);
        let dot = |x: usize, y: usize| &one.bytes[(y * 24 + x) * 4..][..4];
        assert_eq!(dot(0, 0)[3], 0, "nothing beside the box");
        assert_eq!(dot(5, 5)[3], 255, "the box covers");
        let [r, g, b, _] = c.fg.into_rgba8();
        assert_eq!(dot(0, 0)[..3], [r, g, b], "not black, which would be seen");
        let whole = paint(&scene(Size::new(24., 16.)), &c, 1., Some(c.sunken)).unwrap();
        assert!(whole.bytes.chunks(4).all(|dot| dot[3] == 255));
        let two = paint(&scene(Size::new(24., 16.)), &c, 1.5, None).unwrap();
        assert_eq!((two.width, two.height), (36, 24));
        assert_ne!(
            one,
            paint(&scene(Size::new(24., 16.)), &Ink::new(false), 1., None).unwrap()
        );
    }
    #[test]
    fn what_paints_one_place_over_and_over_is_refused() {
        let filled = |count: usize| {
            let corners = [at(0., 0.), at(1000., 0.), at(1000., 1000.), at(0., 1000.)];
            let mut scene = Scene {
                size: Size::new(1000., 1000.),
                items: Vec::new(),
            };
            for _ in 0..count {
                scene.shape(polygon(&corners), Some(Tone::Fg), None)
            }
            scene
        };
        assert!(paint(&filled(3), &Ink::new(true), 1., None).is_some());
        assert!(paint(&filled(3000), &Ink::new(true), 3., None).is_none());
    }
    #[test]
    fn no_scene_takes_too_much_memory() {
        let c = Ink::new(true);
        let wide = scene(Size::new(5900., 5900.));
        let pixels = paint(&wide, &c, 4., None).unwrap();
        assert!(pixels.bytes.len() <= 4 * 12_100_000);
        for size in [
            Size::new(f32::NAN, 5.),
            Size::new(1e9, 5.),
            Size::new(0., 5.),
        ] {
            assert!(paint(&scene(size), &c, 1., None).is_none(), "{size:?}");
        }
        assert!(paint(&scene(Size::new(9., 9.)), &c, f32::NAN, None).is_none());
    }
}
