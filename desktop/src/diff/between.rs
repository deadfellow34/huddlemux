//! What stands between the lines of a file: cards under some of them, and a
//! sign beside the line under the pointer that takes lines for a new one.
use super::{LINE, code::fill, page::Page, patch::File};
use crate::lang::text;
use crate::{
    app::Msg,
    theme::{Ink, RADIUS, colors, surface},
    view::{El, small_style},
};
use iced::{
    Border, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{Layout, Renderer as _, layout, mouse, overlay, renderer, widget::Tree},
    widget::container,
};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

/// What the sign does, for whoever rests on it.
const HINT: &str = "Not yaz. Birkaç satır için sürükle, seçili satırlarda N yeter.";
const DELAY: Duration = Duration::from_millis(350);
/// Side of the sign, and its room to the edge.
const SIDE: f32 = 18.;
const LEFT: f32 = 3.;

/// Cards with the lines that they are about, each under the last of them, and
/// what becomes of lines that somebody chose.
pub struct Between<'a> {
    /// Cards whose lines are not there any more. They stand over the first one.
    pub loose: Vec<El<'a>>,
    pub cards: Vec<(Range<usize>, El<'a>)>,
    pub take: Option<Ask<'a>>,
}
pub(super) type Ask<'a> = Box<dyn Fn(&Page, Range<usize>) -> Msg + 'a>;
/// Asks what stands between the lines of a file.
pub type Notes<'a, 'b> = &'b dyn Fn(&File, &Page) -> Option<Between<'a>>;

/// The words over the sign.
pub(super) fn hint<'a>() -> El<'a> {
    container(small_style(text(HINT)))
        .padding(8)
        .style(|theme| {
            let c = colors(theme);
            surface(c.layer, c.line(), RADIUS).color(c.fg)
        })
        .into()
}
/// Whether the sign stands over a number that begins here.
pub(super) fn covers(x: f32) -> bool {
    x < LEFT + SIDE + 1.
}
fn place(corner: Point, top: f32) -> Rectangle {
    let at = Point::new(corner.x + LEFT, corner.y + top + (LINE - SIDE) / 2.);
    Rectangle::new(at, Size::new(SIDE, SIDE))
}
/// The sign on a row. `hot`: a press here chooses the line.
pub(super) fn sign(
    r: &mut Renderer,
    (corner, top): (Point, f32),
    clip: Rectangle,
    hot: bool,
    c: Ink,
) {
    let bounds = place(corner, top);
    // A piece of it would look like another sign.
    if bounds.intersection(&clip).map(|seen| seen.size()) != Some(bounds.size()) {
        return;
    }
    let quad = renderer::Quad {
        bounds,
        border: Border::default().rounded(5),
        ..Default::default()
    };
    let (face, ink) = match hot {
        true => (c.send, c.bg),
        false => (c.strong, c.fg),
    };
    r.fill_quad(quad, face);
    let middle = bounds.center();
    for (wide, high) in [(10., 2.), (2., 10.)] {
        let at = Point::new(middle.x - wide / 2., middle.y - high / 2.);
        fill(r, Rectangle::new(at, Size::new(wide, high)), clip, ink)
    }
}

/// Since when the pointer rests beside the code, and whether the words are shown.
#[derive(Default)]
pub(super) struct Rest {
    since: Option<Instant>,
    row: Option<usize>,
    pub shown: bool,
}
impl Rest {
    /// The pointer is beside this row, or nowhere there. Gives when to look again.
    pub fn moved(&mut self, row: Option<usize>, now: Instant) -> Option<Instant> {
        if self.row == row {
            return None;
        }
        // Whoever has read it goes on without waiting, and without the words.
        self.since = row.filter(|_| self.row.is_none()).map(|_| now);
        (self.row, self.shown) = (row, false);
        self.since.map(|since| since + DELAY)
    }
    /// True when the words appear.
    pub fn due(&mut self, now: Instant) -> bool {
        let due = self.since.is_some_and(|since| now >= since + DELAY);
        if due {
            (self.since, self.shown) = (None, true)
        }
        due
    }
    pub fn over(&mut self) {
        (self.since, self.shown) = (None, false)
    }
    /// The row whose words are shown.
    pub fn row(&self) -> Option<usize> {
        self.row.filter(|_| self.shown)
    }
}
/// The words float over the page.
pub(super) struct Hint<'a, 'b> {
    pub words: &'b mut El<'a>,
    pub tree: &'b mut Tree,
    /// The sign that they are about.
    pub sign: Rectangle,
}
impl<'a, 'b> Hint<'a, 'b> {
    pub fn over(
        words: &'b mut El<'a>,
        tree: &'b mut Tree,
        (corner, top): (Point, f32),
        moved: Vector,
    ) -> overlay::Element<'b, Msg, Theme, Renderer> {
        let sign = place(corner, top) + moved;
        overlay::Element::new(Box::new(Hint { words, tree, sign }))
    }
}
impl overlay::Overlay<Msg, Theme, Renderer> for Hint<'_, '_> {
    fn layout(&mut self, r: &Renderer, window: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, window);
        let node = self.words.as_widget_mut().layout(self.tree, r, &limits);
        let size = node.size();
        let above = self.sign.y - size.height - 6.;
        let y = match above < 0. {
            true => self.sign.y + SIDE + 6.,
            false => above,
        };
        let x = self.sign.x.min(window.width - size.width - 6.).max(0.);
        node.move_to(Point::new(x, y))
    }
    fn draw(
        &self,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let (words, view) = (self.words.as_widget(), layout.bounds());
        words.draw(self.tree, r, theme, style, layout, cursor, &view)
    }
}
