//! Hides a part of a picture. A mosaic over letters can be guessed back: whoever knows the
//! typeface tries words until the squares are the same. So these squares only look like
//! one. All of them have the one tone of the whole part, rounded roughly, and differ by
//! chance alone. What was below, and where, is nowhere in the picture any more.
use crate::mosaic::Area;
use image::RgbaImage;
use std::{
    hash::{BuildHasher, RandomState},
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    pub area: Area,
    side: u32,
    across: u32,
    inks: Arc<[[u8; 3]]>,
}
/// The side of a square, only for the eye.
fn side(area: Area) -> u32 {
    let short = area.w.min(area.h);
    (short / 3).clamp(14, 90)
}
/// The tone of a part. A few points are enough for it, however large the part is. They lie
/// a little by chance: in even steps they could all meet the strokes of the letters.
fn tone(picture: &RgbaImage, area: Area, chance: &RandomState) -> [u8; 3] {
    const MOST: u32 = 64;
    /// So rough that it says nothing about the words below.
    const STEP: u64 = 32;
    let (across, down) = (area.w.min(MOST), area.h.min(MOST));
    let place = |i: u32, count: u32, long: u32, chance: u32| {
        let at = |i: u32| (u64::from(i) * u64::from(long) / u64::from(count)) as u32;
        at(i) + chance % (at(i + 1) - at(i)).max(1)
    };
    let (mut sums, mut seen) = ([0u64; 3], 0u64);
    for row in 0..down {
        for column in 0..across {
            let off = chance.hash_one((row, column));
            let x = area.x + place(column, across, area.w, off as u32);
            let y = area.y + place(row, down, area.h, (off >> 32) as u32);
            let [r, g, b, a] = picture.get_pixel(x, y).0;
            // What cannot be seen says nothing about itself.
            let a = u64::from(a);
            sums.iter_mut()
                .zip([r, g, b])
                .for_each(|(sum, v)| *sum += u64::from(v) * a);
            seen += a
        }
    }
    sums.map(|sum| match sum.checked_div(seen) {
        Some(v) => ((v + STEP / 2) / STEP * STEP).min(255) as u8,
        None => 128,
    })
}
impl Cells {
    /// The same `chance` gives the same squares, so they do not flicker while somebody drags.
    pub fn new(picture: &RgbaImage, area: Area, chance: &RandomState) -> Self {
        let side = side(area);
        let (across, down) = (area.w.div_ceil(side), area.h.div_ceil(side));
        // Away from white and black, where nothing would be seen of the squares.
        let tone = tone(picture, area, chance).map(|v| i64::from(v.clamp(40, 215)));
        let ink = |i: u32| {
            let off = (chance.hash_one(i) % 57) as i64 - 28;
            tone.map(|v| (v + off).clamp(0, 255) as u8)
        };
        Self {
            area,
            side,
            across,
            inks: (0..across * down).map(ink).collect(),
        }
    }
    /// The colour at a point of the picture inside of the area.
    pub fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let place = |v: f32, from: u32, long: u32| {
            let v = (v - from as f32).clamp(0., long as f32 - 1.);
            v as u32 / self.side
        };
        let x = place(x, self.area.x, self.area.w);
        let y = place(y, self.area.y, self.area.h);
        self.inks[(y * self.across + x) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// Black strokes on white. The letters of a photo can be this large.
    fn letters(width: u32, shift: u32) -> RgbaImage {
        RgbaImage::from_fn(400, 160, |x, y| {
            let on = (x + shift) % width < width / 3 && (30..130).contains(&y);
            Rgba(if on { [0, 0, 0, 255] } else { [255; 4] })
        })
    }

    #[test]
    fn two_words_give_the_very_same_squares() {
        let area = Area {
            x: 10,
            y: 10,
            w: 380,
            h: 140,
        };
        let chance = RandomState::new();
        let new = |width, shift| Cells::new(&letters(width, shift), area, &chance);
        for (width, other) in [(6, 2), (60, 25), (120, 50)] {
            assert_eq!(new(width, 0).inks, new(width, other).inks, "{width}");
        }
        let again = Cells::new(&letters(60, 0), area, &RandomState::new());
        assert_ne!(new(60, 0), again, "chance is in it");
    }

    #[test]
    fn squares_have_the_tone_of_the_part() {
        let picture = RgbaImage::from_pixel(300, 300, Rgba([250, 10, 10, 255]));
        let area = Area {
            x: 20,
            y: 20,
            w: 260,
            h: 260,
        };
        let cells = Cells::new(&picture, area, &RandomState::new());
        assert!(
            cells
                .inks
                .iter()
                .all(|[r, g, b]| *r > 180 && *g < 80 && *b < 80)
        );
    }

    #[test]
    fn what_is_clear_does_not_come_to_light() {
        let picture = RgbaImage::from_pixel(60, 60, Rgba([255, 0, 0, 0]));
        let area = Area {
            x: 0,
            y: 0,
            w: 60,
            h: 60,
        };
        let [r, g, b] = Cells::new(&picture, area, &RandomState::new()).at(3., 3.);
        assert!(r.abs_diff(g) < 25 && g.abs_diff(b) < 25, "{r} {g} {b}");
    }
}
