//! A small drawing that lies on whole pixels.
//!
//! The renderer rounds every corner of a picture on its own. One that lies on
//! half a pixel, or is not a whole number of pixels large, is then drawn a row
//! larger or smaller than it was painted, and a thin line in it can vanish.
use crate::view::El;
use iced::{
    Color, Length, Rectangle, Size,
    advanced::{
        Layout, Widget,
        layout::{self, Limits},
        renderer,
        svg::{self, Handle, Renderer as _},
        widget::Tree,
    },
    mouse,
};

struct Sign {
    drawing: Handle,
    color: Color,
    size: f32,
}
/// It has one colour. In a drawing with colours of its own the renderer makes every
/// soft edge too dark, which shows as dots around a light shape.
pub fn sign<'a>(drawing: String, color: Color, size: f32) -> El<'a> {
    El::new(Sign {
        drawing: Handle::from_memory(drawing.into_bytes()),
        color,
        size,
    })
}
/// Keeps a corner away from the middle between two pixels, also where a
/// scrolled page moves it by a part of one.
const NUDGE: f32 = 0.03;

/// The length that one renderer rounds up and the other one down to the same
/// number of pixels. A few scales such as 1.35 have none for some sizes. Then the
/// one that rounds up counts: it draws nearly every window. The other one draws a
/// complete sign as well, only a pixel smaller.
fn whole(size: f32, scale: f32) -> f32 {
    let pixels = (size * scale).round().max(1.);
    let size = pixels / scale;
    let near = [size, size.next_down(), size.next_up()];
    let exact = near.into_iter().find(|s| s * scale == pixels);
    exact.unwrap_or(size.next_down())
}
fn place(bounds: Rectangle, scale: f32) -> Rectangle {
    let side = whole(bounds.width, scale);
    let shift = (bounds.width - side) / 2.;
    let at = |v: f32| (((v + shift) * scale).round() + NUDGE) / scale;
    Rectangle {
        x: at(bounds.x),
        y: at(bounds.y),
        width: side,
        height: side,
    }
}

impl<M, T> Widget<M, T, iced::Renderer> for Sign {
    fn size(&self) -> Size<Length> {
        Size::new(self.size.into(), self.size.into())
    }
    fn layout(&mut self, _: &mut Tree, _: &iced::Renderer, limits: &Limits) -> layout::Node {
        layout::atomic(limits, self.size, self.size)
    }
    fn draw(
        &self,
        _: &Tree,
        r: &mut iced::Renderer,
        _: &T,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let place = place(layout.bounds(), crate::graphics::scale());
        let picture = svg::Svg {
            color: Some(Color {
                a: 1.,
                ..self.color
            }),
            opacity: self.color.a,
            ..svg::Svg::new(self.drawing.clone())
        };
        r.draw_svg(picture, place, place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALES: [f32; 10] = [1., 1.1, 1.25, 1.35, 1.5, 1.75, 2., 2.25, 2.5, 3.];

    /// Rows a picture gets on the screen, by the way wgpu places it.
    fn rows(y: f32, height: f32, scale: f32) -> f32 {
        ((y + height) * scale).round_ties_even() - (y * scale).round_ties_even()
    }

    #[test]
    fn a_sign_gets_as_many_rows_as_it_was_painted_with() {
        let mut lost = 0;
        for scale in SCALES {
            for size in [9., 11., 12., 13., 14., 15., 16., 18., 22., 26.] {
                for quarter in 0..400 {
                    let y = quarter as f32 * 0.25;
                    let bounds = Rectangle::new([0., y].into(), Size::new(size, size));
                    let p = place(bounds, scale);
                    let painted = (p.height * scale).ceil();
                    assert_eq!(painted, (size * scale).round(), "{size} at {scale}");
                    // The other renderer cuts the rest off.
                    let smaller = painted - (p.height * scale).trunc();
                    let usual = scale % 0.25 == 0.;
                    assert!(smaller <= f32::from(!usual), "{size} at {scale}");
                    assert_eq!(rows(p.y, p.height, scale), painted, "{y} at {scale}");
                    assert!((p.y - y).abs() * scale < 1.1);
                    // Scrolling moves a page by whole steps of the layout.
                    for step in [1., 2., 3., 7.] {
                        let moved = rows(p.y - step, p.height, scale);
                        assert_eq!(moved, painted, "{y} - {step} at {scale}");
                    }
                    lost += usize::from(rows(y, size, scale) < (size * scale).ceil());
                }
            }
        }
        assert!(lost > 1000, "the reason for all of this is gone: {lost}");
    }
}
