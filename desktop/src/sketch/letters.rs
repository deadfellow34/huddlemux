//! Words on a picture, in the typeface of the window. The window and the file get them
//! from here, so both look the same.
use super::shape::Ink;
use iced::{
    advanced::graphics::text::{
        cosmic_text::{Buffer, Color, FontSystem, Metrics, Shaping, SwashCache},
        font_system, to_attributes,
    },
    font::Weight,
};

/// The height of a line for a letter of one point.
const LINE: f32 = 1.25;
/// Longer words do not fit on any picture.
pub const MOST: usize = 200;

fn laid(fonts: &mut FontSystem, words: &str, size: f32) -> (Buffer, f32) {
    let mut buffer = Buffer::new(fonts, Metrics::new(size.max(1.), size.max(1.) * LINE));
    let look = to_attributes(crate::theme::weight(Weight::Semibold));
    buffer.set_size(fonts, None, None);
    buffer.set_text(fonts, words, &look, Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    let wide = buffer
        .layout_runs()
        .map(|run| run.line_w)
        .fold(0., f32::max);
    (buffer, wide)
}
/// The room that words of this size take.
pub fn measure(words: &str, size: f32) -> (f32, f32) {
    // Another thread that failed with it may have left it locked.
    let wide = match font_system().write() {
        Ok(mut fonts) => laid(fonts.raw(), words, size).1,
        Err(_) => words.chars().count() as f32 * size * 0.6,
    };
    (wide, size * LINE)
}
/// Pixels with their opacity already in them, a part of a larger picture.
pub struct Page<'a> {
    pub pixels: &'a mut [u8],
    pub size: (u32, u32),
}
/// Writes with the upper left corner of the words at this place of the page.
pub fn draw(page: &mut Page<'_>, words: &str, size: f32, at: (f32, f32), ink: Ink) {
    let Ok(mut fonts) = font_system().write() else {
        return;
    };
    let fonts = fonts.raw();
    let (buffer, _) = laid(fonts, words, size);
    let (left, top) = (at.0.round() as i32, at.1.round() as i32);
    let [r, g, b] = ink;
    let mut cache = SwashCache::new();
    let ink = Color::rgb(r, g, b);
    buffer.draw(fonts, &mut cache, ink, |x, y, w, h, color| {
        for (x, y) in (0..h as i32).flat_map(|dy| (0..w as i32).map(move |dx| (x + dx, y + dy))) {
            dot(page, left + x, top + y, color)
        }
    })
}
fn dot(page: &mut Page<'_>, x: i32, y: i32, color: Color) {
    let inside = |v: i32, most: u32| u32::try_from(v).ok().filter(|v| *v < most);
    let Some((x, y)) = inside(x, page.size.0).zip(inside(y, page.size.1)) else {
        return;
    };
    let from = (y as usize * page.size.0 as usize + x as usize) * 4;
    let a = u32::from(color.a());
    let own = [color.r(), color.g(), color.b(), 255];
    for (old, new) in page.pixels[from..from + 4].iter_mut().zip(own) {
        *old = ((u32::from(new) * a + u32::from(*old) * (255 - a) + 127) / 255) as u8
    }
}
