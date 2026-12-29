//! Draws the shapes over a picture. The page in the window and the file that is written
//! both come from here, only the scale is another one.
use super::{
    letters::{self, Page},
    shape::{Bounds, Dot, Figure, Ink, PAD, Shape, upon},
};
use crate::mosaic::{self, Area};
use image::RgbaImage;
use tiny_skia::{
    Color, FillRule, IntSize, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Shader,
    Stroke, Transform,
};

/// Which part of the picture is seen, and pixels of the result for one of its points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub crop: Area,
    pub scale: f32,
}
impl Look {
    pub fn size(self) -> (u32, u32) {
        let side = |long: u32| ((long as f32 * self.scale).round() as u32).max(1);
        (side(self.crop.w), side(self.crop.h))
    }
    fn at(self, dot: Dot) -> (f32, f32) {
        let x = (dot.x - self.crop.x as f32) * self.scale;
        (x, (dot.y - self.crop.y as f32) * self.scale)
    }
    /// What such a part of the picture touches in the result.
    pub fn touched(self, own: Bounds) -> Option<Area> {
        let (x, y) = self.at(Dot { x: own.x, y: own.y });
        let seen = Bounds {
            x: x - 1.,
            y: y - 1.,
            w: own.w * self.scale + 2.,
            h: own.h * self.scale + 2.,
        };
        seen.whole(self.size())
    }
    /// The picture itself at this scale.
    pub fn ground(self, picture: &RgbaImage) -> RgbaImage {
        use image::imageops::{FilterType, crop_imm, resize};
        let Area { x, y, w, h } = self.crop;
        let part = crop_imm(picture, x, y, w, h);
        match self.size() {
            size if size == (w, h) => part.to_image(),
            (w, h) => resize(&*part, w, h, FilterType::Triangle),
        }
    }
    /// The same out of a smaller copy of the picture, when that has enough points.
    pub fn quick(self, (w, h): (u32, u32), copy: &RgbaImage) -> Option<RgbaImage> {
        let by = copy.width() as f32 / w as f32;
        if self.scale > by {
            return None;
        }
        let side = |from: u32, long: u32, most: u32, all: u32| {
            let point = |v: u32| ((v as f32 / all as f32 * most as f32).round() as u32).min(most);
            let from = point(from).min(most - 1);
            (from, (point(long)).clamp(1, most - from))
        };
        let (x, across) = side(self.crop.x, self.crop.w, copy.width(), w);
        let (y, down) = side(self.crop.y, self.crop.h, copy.height(), h);
        let part = image::imageops::crop_imm(copy, x, y, across, down);
        let (w, h) = self.size();
        Some(image::imageops::resize(
            &*part,
            w,
            h,
            image::imageops::FilterType::Triangle,
        ))
    }
}

fn paint(ink: Ink, opacity: f32) -> Paint<'static> {
    let [r, g, b] = ink;
    let mut color = Color::from_rgba8(r, g, b, 255);
    color.apply_opacity(opacity);
    Paint {
        shader: Shader::SolidColor(color),
        anti_alias: true,
        ..Paint::default()
    }
}
fn stroke(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}
/// One part of the result while it is drawn.
struct Sheet {
    map: Pixmap,
    look: Look,
    area: Area,
    to: Transform,
}
impl Sheet {
    fn new(ground: &RgbaImage, look: Look, area: Area) -> Option<Self> {
        let mut pixels = mosaic::part(ground.as_raw(), ground.width(), area);
        for p in pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .filter(|p| p[3] < 255)
        {
            let a = u16::from(p[3]);
            p[..3]
                .iter_mut()
                .for_each(|v| *v = (u16::from(*v) * a / 255) as u8)
        }
        let s = look.scale;
        let (x, y) = look.at(Dot::default());
        Some(Self {
            map: Pixmap::from_vec(pixels, IntSize::from_wh(area.w, area.h)?)?,
            look,
            area,
            to: Transform::from_row(s, 0., 0., s, x - area.x as f32, y - area.y as f32),
        })
    }
    fn done(self) -> Vec<u8> {
        let mut pixels = self.map.take();
        for p in pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .filter(|p| p[3] > 0 && p[3] < 255)
        {
            let a = u16::from(p[3]);
            p[..3]
                .iter_mut()
                .for_each(|v| *v = (u16::from(*v) * 255 / a).min(255) as u8)
        }
        pixels
    }
    fn line(&mut self, path: &Path, width: f32, ink: Ink) {
        let shade = paint(upon(ink), 0.45);
        let more = stroke(width * 1.35 + 1.2 / self.look.scale);
        self.map.stroke_path(path, &shade, &more, self.to, None);
        let own = paint(ink, 1.);
        self.map
            .stroke_path(path, &own, &stroke(width), self.to, None)
    }
    fn fill(&mut self, path: &Path, ink: Ink) {
        let own = paint(ink, 1.);
        self.map
            .fill_path(path, &own, FillRule::Winding, self.to, None)
    }
    fn arrow(&mut self, a: Dot, b: Dot, width: f32, ink: Ink) {
        let long = (b.x - a.x).hypot(b.y - a.y).max(0.01);
        let (dx, dy) = ((b.x - a.x) / long, (b.y - a.y) / long);
        let head = (width * 4.4).min(long);
        let half = head * 0.42;
        let back = |by: f32| Dot {
            x: b.x - dx * by,
            y: b.y - dy * by,
        };
        let (foot, neck) = (back(head), back(head * 0.8));
        // In one path, so that the shade is not seen between its parts.
        let mut path = PathBuilder::new();
        path.move_to(a.x, a.y);
        path.line_to(neck.x, neck.y);
        path.move_to(b.x, b.y);
        path.line_to(foot.x - dy * half, foot.y + dx * half);
        path.line_to(foot.x + dy * half, foot.y - dx * half);
        path.close();
        if let Some(path) = path.finish() {
            self.line(&path, width, ink);
            self.fill(&path, ink)
        }
    }
    fn pen(&mut self, dots: &[Dot], width: f32, ink: Ink) {
        let Some(first) = dots.first() else { return };
        let mut path = PathBuilder::new();
        path.move_to(first.x, first.y);
        // Through the middles between the dots, which takes the corners out of a hand.
        for pair in dots.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            path.quad_to(a.x, a.y, (a.x + b.x) / 2., (a.y + b.y) / 2.)
        }
        let last = dots.last().unwrap_or(first);
        path.line_to(last.x, last.y + if dots.len() == 1 { 0.01 } else { 0. });
        if let Some(path) = path.finish() {
            self.line(&path, width, ink)
        }
    }
    fn write(&mut self, words: &str, size: f32, at: Dot, ink: Ink) {
        let (x, y) = self.look.at(at);
        let at = (x - self.area.x as f32, y - self.area.y as f32);
        let mut page = Page {
            size: (self.area.w, self.area.h),
            pixels: self.map.data_mut(),
        };
        letters::draw(&mut page, words, size * self.look.scale, at, ink)
    }
    fn words(&mut self, at: Dot, words: &str, (w, h): (f32, f32), size: f32, ink: Ink) {
        let (px, py) = (PAD.0 * size, PAD.1 * size);
        let round = size * 0.3;
        let ground = rounded(at, (w + 2. * px, h + 2. * py), round);
        let Some(ground) = ground else { return };
        let shade = paint(upon(ink), 0.35);
        let thin = stroke(2. / self.look.scale);
        self.map.stroke_path(&ground, &shade, &thin, self.to, None);
        self.fill(&ground, ink);
        let at = Dot {
            x: at.x + px,
            y: at.y + py,
        };
        self.write(words, size, at, upon(ink))
    }
    fn number(&mut self, at: Dot, n: u32, half: f32, ink: Ink) {
        let Some(round) = PathBuilder::from_circle(at.x, at.y, half) else {
            return;
        };
        self.line(&round, half * 0.16, upon(ink));
        self.fill(&round, ink);
        let words = n.to_string();
        // Two signs need smaller ones.
        let size = half * if n < 10 { 1.25 } else { 1. };
        let (w, h) = letters::measure(&words, size);
        let at = Dot {
            x: at.x - w / 2.,
            y: at.y - h / 2.,
        };
        self.write(&words, size, at, upon(ink))
    }
    fn blur(&mut self, cells: &super::blur::Cells, own: Bounds) {
        let (x, y) = self.look.at(Dot { x: own.x, y: own.y });
        let s = self.look.scale;
        // To the next whole pixel on every side: no line of what is below stays.
        let (left, top) = (x.floor(), y.floor());
        let (right, low) = ((x + own.w * s).ceil(), (y + own.h * s).ceil());
        let area = self.area;
        let row = area.w as usize * 4;
        let pixels = self.map.data_mut();
        for py in area.y.max(top as u32)..(area.y + area.h).min(low as u32) {
            for px in area.x.max(left as u32)..(area.x + area.w).min(right as u32) {
                let at = |p: u32, from: u32| (p as f32 + 0.5) / s + from as f32;
                let crop = self.look.crop;
                let [r, g, b] = cells.at(at(px, crop.x), at(py, crop.y));
                let from = (py - area.y) as usize * row + (px - area.x) as usize * 4;
                pixels[from..from + 4].copy_from_slice(&[r, g, b, 255])
            }
        }
    }
    fn shape(&mut self, shape: &Shape) {
        let (ink, wide) = (shape.ink, shape.thick);
        match &shape.figure {
            Figure::Arrow(a, b) => self.arrow(*a, *b, wide, ink),
            Figure::Frame(a, b) => {
                let own = Bounds::of(*a, *b);
                let corner = Dot { x: own.x, y: own.y };
                if let Some(path) = rounded(corner, (own.w, own.h), wide * 0.8) {
                    self.line(&path, wide, ink)
                }
            }
            Figure::Pen(dots) => self.pen(dots, wide, ink),
            Figure::Words(at, words, room) => self.words(*at, words, *room, wide, ink),
            Figure::Number(at, n) => self.number(*at, *n, wide, ink),
            Figure::Blur(cells) => self.blur(cells, shape.bounds()),
        }
    }
}
fn rounded(at: Dot, (w, h): (f32, f32), round: f32) -> Option<Path> {
    let (w, h) = (w.max(0.1), h.max(0.1));
    let r = round.min(w / 2.).min(h / 2.);
    let own = Rect::from_xywh(at.x, at.y, w, h)?;
    let mut path = PathBuilder::new();
    let (l, t, rr, b) = (own.left(), own.top(), own.right(), own.bottom());
    path.move_to(l + r, t);
    path.line_to(rr - r, t);
    path.quad_to(rr, t, rr, t + r);
    path.line_to(rr, b - r);
    path.quad_to(rr, b, rr - r, b);
    path.line_to(l + r, b);
    path.quad_to(l, b, l, b - r);
    path.line_to(l, t + r);
    path.quad_to(l, t, l + r, t);
    path.close();
    path.finish()
}
/// A smaller copy of a large picture for the window, so that a new size is there at once.
pub fn copy(picture: &RgbaImage) -> Option<RgbaImage> {
    /// As wide as a large screen.
    const MOST: u32 = 3840;
    let (w, h) = picture.dimensions();
    let long = w.max(h);
    if long < MOST * 3 / 2 {
        return None;
    }
    let side = |own: u32| ((u64::from(own) * u64::from(MOST) / u64::from(long)) as u32).max(1);
    let filter = image::imageops::FilterType::Triangle;
    Some(image::imageops::resize(picture, side(w), side(h), filter))
}
/// One part of the result, four bytes for each pixel. `ground` is the picture at this scale.
pub fn draw<'a>(
    ground: &RgbaImage,
    look: Look,
    shapes: impl IntoIterator<Item = &'a Shape>,
    area: Area,
) -> Option<Vec<u8>> {
    let mut sheet = Sheet::new(ground, look, area)?;
    for shape in shapes {
        if look
            .touched(shape.bounds())
            .is_some_and(|own| own.meets(area))
        {
            sheet.shape(shape)
        }
    }
    Some(sheet.done())
}
/// The whole picture with its shapes, at the size of the file.
pub fn whole<'a>(
    picture: &RgbaImage,
    crop: Area,
    shapes: impl IntoIterator<Item = &'a Shape>,
) -> Option<RgbaImage> {
    let look = Look { crop, scale: 1. };
    let ground = look.ground(picture);
    let (w, h) = ground.dimensions();
    let area = Area { x: 0, y: 0, w, h };
    // Without its shapes it must not go out: one of them may hide something.
    RgbaImage::from_raw(w, h, draw(&ground, look, shapes, area)?)
}
