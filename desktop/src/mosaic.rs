//! A picture that changes often, such as a page in the preview or one that somebody draws
//! on. It is cut into pieces, and only pieces that changed go to the graphics card again.
//! Small pieces are also there at once: iced hands larger pictures to another thread and
//! draws nothing in their place for a moment.
use iced::{
    Rectangle, Renderer,
    advanced::image::{FilterMethod, Handle, Image, Renderer as _},
};

/// iced uploads less than two megabytes at once.
const PIECE: u32 = 2 * 1024 * 1024 - 1;

/// A part of a picture, in its own points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}
impl Area {
    pub fn meets(self, other: Self) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
}
#[derive(Clone, Debug)]
struct Piece {
    at: Area,
    handle: Handle,
}
#[derive(Clone, Debug)]
pub struct Mosaic {
    size: (u32, u32),
    pieces: Vec<Piece>,
}
/// The pixels of one part, four bytes each. `row` is the width of the whole picture.
pub fn part(pixels: &[u8], row: u32, at: Area) -> Vec<u8> {
    let (row, x, w) = (row as usize * 4, at.x as usize * 4, at.w as usize * 4);
    let lines = (at.y..at.y + at.h).map(|y| y as usize * row + x);
    let mut own = Vec::with_capacity(w * at.h as usize);
    lines.for_each(|from| own.extend_from_slice(&pixels[from..from + w]));
    own
}
fn same(pixels: &[u8], row: u32, piece: &Piece) -> bool {
    let Handle::Rgba { pixels: old, .. } = &piece.handle else {
        return false;
    };
    let (row, at) = (row as usize * 4, piece.at);
    let (x, w) = (at.x as usize * 4, at.w as usize * 4);
    old.chunks_exact(w).enumerate().all(|(i, line)| {
        let from = (at.y as usize + i) * row + x;
        pixels[from..from + w] == *line
    })
}
impl Mosaic {
    /// Bands from side to side, for a picture that comes as a whole.
    fn bands((width, height): (u32, u32)) -> impl Iterator<Item = Area> {
        let high = (PIECE / (width.max(1) * 4)).clamp(1, 256);
        let from = (0..height).step_by(high as usize);
        from.map(move |y| Area {
            x: 0,
            y,
            w: width,
            h: high.min(height - y),
        })
    }
    /// Squares, for one of which small parts are drawn again.
    fn squares((width, height): (u32, u32)) -> impl Iterator<Item = Area> {
        const SIDE: u32 = 512;
        let line = move |y: u32| {
            (0..width).step_by(SIDE as usize).map(move |x| Area {
                x,
                y,
                w: SIDE.min(width - x),
                h: SIDE.min(height - y),
            })
        };
        (0..height).step_by(SIDE as usize).flat_map(line)
    }
    /// None when there are not as many pixels as the size says.
    pub fn new(pixels: &[u8], size: (u32, u32)) -> Option<Self> {
        let whole = size.0 as usize * size.1 as usize * 4;
        if whole == 0 || pixels.len() != whole {
            return None;
        }
        let piece = |at| Piece {
            at,
            handle: Handle::from_rgba(at.w, at.h, part(pixels, size.0, at)),
        };
        let pieces = Self::bands(size).map(piece).collect();
        Some(Self { size, pieces })
    }
    /// The next picture in the place of this one. What looks the same stays.
    pub fn next(&self, pixels: &[u8], size: (u32, u32)) -> Option<Self> {
        if size != self.size || pixels.len() != size.0 as usize * size.1 as usize * 4 {
            return Self::new(pixels, size);
        }
        let mut next = self.clone();
        for piece in &mut next.pieces {
            if !same(pixels, size.0, piece) {
                let at = piece.at;
                piece.handle = Handle::from_rgba(at.w, at.h, part(pixels, size.0, at))
            }
        }
        Some(next)
    }
    /// One whose parts somebody draws.
    pub fn drawn(size: (u32, u32), mut draw: impl FnMut(Area) -> Vec<u8>) -> Self {
        let mut piece = |at: Area| Piece {
            at,
            handle: Handle::from_rgba(at.w, at.h, draw(at)),
        };
        let pieces = Self::squares(size).map(&mut piece).collect();
        Self { size, pieces }
    }
    /// Draws those parts again that the test picks.
    pub fn redraw(&mut self, stale: impl Fn(Area) -> bool, mut draw: impl FnMut(Area) -> Vec<u8>) {
        for piece in self.pieces.iter_mut().filter(|piece| stale(piece.at)) {
            let at = piece.at;
            piece.handle = Handle::from_rgba(at.w, at.h, draw(at))
        }
    }
    pub fn size(&self) -> (u32, u32) {
        self.size
    }
    /// Fills these bounds. Neighbours share their edges, so no line shows between them.
    pub fn draw(&self, r: &mut Renderer, bounds: Rectangle, clip: Rectangle) {
        let across = bounds.width / self.size.0 as f32;
        let down = bounds.height / self.size.1 as f32;
        for piece in &self.pieces {
            let at = piece.at;
            let x = |x: u32| bounds.x + x as f32 * across;
            let y = |y: u32| bounds.y + y as f32 * down;
            let place = Rectangle {
                x: x(at.x),
                y: y(at.y),
                width: x(at.x + at.w) - x(at.x),
                height: y(at.y + at.h) - y(at.y),
            };
            if let Some(seen) = place.intersection(&clip) {
                let picture = Image::new(piece.handle.clone())
                    .filter_method(FilterMethod::Linear)
                    .snap(true);
                r.draw_image(picture, place, seen)
            }
        }
    }
    /// It holds the very same pieces, and not only ones that look alike.
    pub fn same(&self, other: &Self) -> bool {
        let mut both = self.pieces.iter().zip(&other.pieces);
        self.size == other.size && both.all(|(a, b)| a.handle.id() == b.handle.id())
    }
    #[cfg(test)]
    pub fn point(&self, x: u32, y: u32) -> [u8; 4] {
        let at = Area { x, y, w: 1, h: 1 };
        let piece = self.pieces.iter().find(|piece| piece.at.meets(at)).unwrap();
        let Handle::Rgba { pixels, .. } = &piece.handle else {
            unreachable!()
        };
        let from = ((y - piece.at.y) * piece.at.w + x - piece.at.x) as usize * 4;
        pixels[from..from + 4].try_into().unwrap()
    }
    #[cfg(test)]
    fn ids(&self) -> Vec<iced::advanced::image::Id> {
        self.pieces.iter().map(|piece| piece.handle.id()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(size: (u32, u32)) -> Vec<u8> {
        let point = |i: u32| [(i % 251) as u8, (i / 251 % 256) as u8, 7, 255];
        (0..size.0 * size.1).flat_map(point).collect()
    }

    #[test]
    fn the_pieces_cover_the_picture_once_and_are_small() {
        for size in [(1, 1), (600, 700), (1650, 1875), (3840, 2160), (513, 511)] {
            for areas in [
                Mosaic::bands(size).collect::<Vec<_>>(),
                Mosaic::squares(size).collect(),
            ] {
                let points: u32 = areas.iter().map(|a| a.w * a.h).sum();
                assert_eq!(points, size.0 * size.1, "{size:?}");
                assert!(areas.iter().all(|a| a.w * a.h * 4 < 2 * 1024 * 1024));
                let apart = |i: usize| areas[i + 1..].iter().all(|a| !a.meets(areas[i]));
                assert!((0..areas.len()).all(apart));
            }
        }
    }

    #[test]
    fn only_what_changed_is_new() {
        let size = (300, 900);
        let mut pixels = picture(size);
        let first = Mosaic::new(&pixels, size).unwrap();
        let second = first.next(&pixels, size).unwrap();
        assert_eq!(first.ids(), second.ids());
        let at = (700 * 300 + 5) * 4;
        pixels[at] ^= 1;
        let third = second.next(&pixels, size).unwrap();
        let (old, new) = (second.ids(), third.ids());
        let other = old.iter().zip(&new).filter(|(a, b)| a != b).count();
        assert_eq!((other, old.len()), (1, 4));
        assert!(Mosaic::new(&pixels, (300, 901)).is_none());
        assert!(third.next(&pixels, (900, 300)).is_some());
    }

    #[test]
    fn a_part_has_the_right_points() {
        let size = (7, 5);
        let pixels = picture(size);
        let at = Area {
            x: 2,
            y: 1,
            w: 3,
            h: 2,
        };
        let own = part(&pixels, 7, at);
        assert_eq!(own.len(), 24);
        assert_eq!(own[..4], pixels[(7 + 2) * 4..][..4]);
        assert_eq!(own[20..], pixels[(14 + 4) * 4..][..4]);
    }
}
