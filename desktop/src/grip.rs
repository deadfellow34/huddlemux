//! An edge of the window that can be drawn to make room. It shows a grip as soon as the
//! pointer comes near, for an edge that looks like any other line is found by nobody.
use crate::{
    app::{Drag, Msg},
    panel::HANDLE,
    theme::{Ink, surface},
    view::El,
};
use iced::{
    Border, Event, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
};

/// The grip in the middle of the edge.
const LONG: f32 = 44.;
const THICK: f32 = 4.;

struct Grip {
    side: Drag,
    /// It is drawn at this moment.
    held: bool,
    c: Ink,
}
pub(crate) fn grip<'a>(side: Drag, held: bool, c: Ink) -> El<'a> {
    El::new(Grip { side, held, c })
}
impl Grip {
    fn lies(&self) -> bool {
        self.side == Drag::Bottom
    }
    fn mark(&self, bounds: Rectangle) -> Rectangle {
        let size = match self.lies() {
            true => Size::new(LONG.min(bounds.width), THICK),
            false => Size::new(THICK, LONG.min(bounds.height)),
        };
        let at = bounds.center();
        Rectangle::new(
            Point::new(at.x - size.width / 2., at.y - size.height / 2.),
            size,
        )
    }
}
fn quad(bounds: Rectangle, radius: f32) -> renderer::Quad {
    renderer::Quad {
        bounds,
        border: Border::default().rounded(radius),
        ..Default::default()
    }
}
impl Widget<Msg, Theme, Renderer> for Grip {
    /// Whether the pointer is over it, as it was drawn last.
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<bool>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(false)
    }
    fn size(&self) -> Size<Length> {
        match self.lies() {
            true => Size::new(Length::Fill, HANDLE.into()),
            false => Size::new(HANDLE.into(), Length::Fill),
        }
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let size = self.size();
        layout::atomic(limits, size.width, size.height)
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        // It belongs to the panel beside it, so the page ends in one line.
        let ground = surface(self.c.panel, self.c.panel, 0.).background;
        r.fill_quad(quad(bounds, 0.), ground.unwrap_or(self.c.panel.into()));
        if self.lies() {
            let line = Rectangle {
                height: 1.,
                ..bounds
            };
            r.fill_quad(quad(line, 0.), self.c.edge)
        }
        let over = *tree.state.downcast_ref::<bool>();
        if over || self.held {
            let ink = if self.held { self.c.fg } else { self.c.muted };
            r.fill_quad(quad(self.mark(bounds), THICK / 2.), ink)
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        let over = cursor.is_over(layout.bounds());
        let known = tree.state.downcast_mut::<bool>();
        if matches!(event, Event::Mouse(_)) && *known != over {
            *known = over;
            shell.request_redraw()
        }
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && over
        {
            shell.publish(Msg::Drag(self.side));
            shell.capture_event()
        }
    }
    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        match cursor.is_over(layout.bounds()) || self.held {
            true if self.lies() => mouse::Interaction::ResizingVertically,
            true => mouse::Interaction::ResizingHorizontally,
            false => mouse::Interaction::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::App, testing::Window};

    #[test]
    fn the_edge_of_the_list_is_drawn_and_a_wide_window_gives_it_more_room() {
        let (mut a, _) = App::new();
        (a.left, a.prefs.left) = (true, 256.);
        for (width, most) in [(1366., 409.8), (2560., 480.), (1000., 380.)] {
            a.width = width;
            let mut w = Window::of(Size::new(width, 800.));
            w.texts(&a);
            let over = mouse::Cursor::Available(Point::new(a.left_width() - HANDLE / 2., 400.));
            let press = mouse::Event::ButtonPressed(mouse::Button::Left);
            let told = w.send(&a, &Event::Mouse(press), over);
            assert!(told.iter().any(|m| matches!(m, Msg::Drag(Drag::Left))));
            let _ = a.update(Msg::Drag(Drag::Left));
            let _ = a.update(Msg::Move(Point::new(900., 400.)));
            let _ = a.update(Msg::Release);
            assert!(
                (a.left_width() - most).abs() < 0.1,
                "{width}: {}",
                a.left_width()
            );
        }
        // A smaller window takes less of it, and the wish stays for the large one.
        a.prefs.left = 480.;
        a.width = 1366.;
        assert!(a.left_width() < 410. && a.prefs.left == 480.);
    }
}
