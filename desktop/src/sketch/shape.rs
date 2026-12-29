//! What can be drawn on a picture. Every place is in points of the picture itself, so a
//! drawing is as sharp as the picture, however small it stands in the window.
use super::{blur::Cells, letters};
use crate::mosaic::Area;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Bounds {
    /// Between two corners, in whichever order somebody drew them.
    pub fn of(a: Dot, b: Dot) -> Self {
        Self {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            w: (a.x - b.x).abs(),
            h: (a.y - b.y).abs(),
        }
    }
    fn around(self, room: f32) -> Self {
        Self {
            x: self.x - room,
            y: self.y - room,
            w: self.w + 2. * room,
            h: self.h + 2. * room,
        }
    }
    /// Whole points inside of a picture. None when nothing of it is there.
    pub fn whole(self, (w, h): (u32, u32)) -> Option<Area> {
        let side = |from: f32, long: f32, most: u32| {
            let a = from.floor().clamp(0., most as f32) as u32;
            let b = (from + long).ceil().clamp(0., most as f32) as u32;
            (a, b - a)
        };
        let ((x, w), (y, h)) = (side(self.x, self.w, w), side(self.y, self.h, h));
        (w > 0 && h > 0).then_some(Area { x, y, w, h })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Arrow,
    Frame,
    Pen,
    Words,
    Number,
    Blur,
    Crop,
}
impl Tool {
    /// In the order of the keys 1 to 7.
    pub const ALL: [Self; 7] = [
        Self::Arrow,
        Self::Frame,
        Self::Pen,
        Self::Words,
        Self::Number,
        Self::Blur,
        Self::Crop,
    ];
    pub fn sign(self) -> &'static str {
        match self {
            Self::Arrow => "draw-arrow",
            Self::Frame => "draw-frame",
            Self::Pen => "draw-pen",
            Self::Words => "draw-words",
            Self::Number => "draw-number",
            Self::Blur => "draw-blur",
            Self::Crop => "draw-crop",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Arrow => "Ok (1)",
            Self::Frame => "Kutu (2)",
            Self::Pen => "Serbest kalem (3)",
            Self::Words => "Yazı (4)",
            Self::Number => "Numaralı işaret (5)",
            Self::Blur => "Gizle: altındaki okunamaz olur (6)",
            Self::Crop => "Kırp (7)",
        }
    }
}

pub type Ink = [u8; 3];
/// Seen on light and on dark pictures.
pub const INKS: [(Ink, &str); 6] = [
    ([0xe5, 0x35, 0x3f], "Kırmızı"),
    ([0xf7, 0xb5, 0x00], "Sarı"),
    ([0x1f, 0x9d, 0x55], "Yeşil"),
    ([0x2f, 0x7c, 0xf6], "Mavi"),
    ([0x17, 0x18, 0x1c], "Siyah"),
    ([0xff, 0xff, 0xff], "Beyaz"),
];
/// Black or white, whichever can be read on it.
pub fn upon([r, g, b]: Ink) -> Ink {
    let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if light > 165. {
        [0x17, 0x18, 0x1c]
    } else {
        [255; 3]
    }
}

/// Three widths for everything. A large picture stands smaller in the window, so its lines
/// are wider by as much.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Thick {
    Thin,
    #[default]
    Middle,
    Wide,
}
impl Thick {
    pub const ALL: [(Self, &str); 3] = [
        (Self::Thin, "İnce"),
        (Self::Middle, "Orta"),
        (Self::Wide, "Kalın"),
    ];
    fn pick(self, all: [f32; 3], size: (u32, u32)) -> f32 {
        let unit = (size.0.max(size.1) as f32 / 1000.).max(1.);
        all[self as usize] * unit
    }
    pub fn line(self, size: (u32, u32)) -> f32 {
        self.pick([2.5, 4.5, 8.], size)
    }
    pub fn letter(self, size: (u32, u32)) -> f32 {
        self.pick([15., 21., 32.], size)
    }
    pub fn badge(self, size: (u32, u32)) -> f32 {
        self.pick([11., 15., 22.], size)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Figure {
    Arrow(Dot, Dot),
    Frame(Dot, Dot),
    Pen(Vec<Dot>),
    /// Its upper left corner, the words, and how much room they take.
    Words(Dot, String, (f32, f32)),
    Number(Dot, u32),
    Blur(Cells),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub figure: Figure,
    pub ink: Ink,
    /// The width of a line, the height of a letter, or half of a badge.
    pub thick: f32,
}
/// Room between words and the edge of their ground, for a letter of one point.
pub const PAD: (f32, f32) = (0.5, 0.26);
impl Shape {
    pub fn words(at: Dot, words: &str, ink: Ink, thick: f32) -> Self {
        let room = letters::measure(words, thick);
        Self {
            figure: Figure::Words(at, words.to_owned(), room),
            ink,
            thick,
        }
    }
    /// All that it can touch, with its shade.
    pub fn bounds(&self) -> Bounds {
        let wide = self.thick;
        match &self.figure {
            Figure::Arrow(a, b) => Bounds::of(*a, *b).around(wide * 4.),
            Figure::Frame(a, b) => Bounds::of(*a, *b).around(wide * 1.5 + 2.),
            Figure::Pen(all) => {
                let first = all.first().copied().unwrap_or_default();
                let ends = all.iter().fold((first, first), |(a, b), dot| {
                    let low = Dot {
                        x: a.x.min(dot.x),
                        y: a.y.min(dot.y),
                    };
                    let high = Dot {
                        x: b.x.max(dot.x),
                        y: b.y.max(dot.y),
                    };
                    (low, high)
                });
                Bounds::of(ends.0, ends.1).around(wide * 1.5 + 2.)
            }
            Figure::Words(at, _, (w, h)) => {
                let own = Bounds {
                    x: at.x,
                    y: at.y,
                    w: w + 2. * PAD.0 * wide,
                    h: h + 2. * PAD.1 * wide,
                };
                own.around(3. + wide * 0.2)
            }
            Figure::Number(at, _) => Bounds::of(*at, *at).around(wide * 1.3 + 2.),
            Figure::Blur(cells) => {
                let Area { x, y, w, h } = cells.area;
                Bounds {
                    x: x as f32,
                    y: y as f32,
                    w: w as f32,
                    h: h as f32,
                }
            }
        }
    }
    /// A press without a way is no arrow and no frame.
    pub fn counts(&self) -> bool {
        match &self.figure {
            Figure::Arrow(a, b) => (a.x - b.x).hypot(a.y - b.y) > self.thick,
            Figure::Frame(a, b) => {
                let own = Bounds::of(*a, *b);
                own.w.max(own.h) > self.thick
            }
            Figure::Words(_, words, _) => !words.trim().is_empty(),
            Figure::Pen(all) => !all.is_empty(),
            Figure::Number(..) => true,
            Figure::Blur(cells) => cells.area.w > 2 && cells.area.h > 2,
        }
    }
}
