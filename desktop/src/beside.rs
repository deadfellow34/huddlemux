//! A menu that opens at the thing that was pressed, wherever that has scrolled to.
use crate::{app::Msg, layer::Through, view::El};
use iced::{
    Event, Length, Point, Rectangle, Renderer, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{
            Id, Operation, Tree, operate,
            operation::{Outcome, Scrollable},
        },
    },
};
use std::any::Any;

/// Air between the thing and its menu.
const GAP: f32 = 4.;
/// The least air between the menu and the edge of the window.
const EDGE: f32 = 8.;

/// Looks for the part with this name and tells where it stands in the window.
pub fn find(name: Id) -> Task<Option<Rectangle>> {
    operate(Find {
        name,
        moved: Vector::ZERO,
        inner: Vector::ZERO,
        found: None,
    })
}
struct Find {
    name: Id,
    /// How far everything here is scrolled, and what the next scroller adds.
    moved: Vector,
    inner: Vector,
    found: Option<Rectangle>,
}
impl Operation<Option<Rectangle>> for Find {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Option<Rectangle>>)) {
        let outer = self.moved;
        self.moved = outer + std::mem::take(&mut self.inner);
        each(self);
        self.moved = outer
    }
    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        moved: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.inner = moved
    }
    fn container(&mut self, name: Option<&Id>, bounds: Rectangle) {
        if name == Some(&self.name) {
            self.found = Some(bounds - self.moved)
        }
    }
    // The menu is open by now, so its page is covered.
    fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Any) {
        if let Some(through) = state.downcast_mut::<Through>() {
            through.0 = true
        }
    }
    fn finish(&self) -> Outcome<Option<Rectangle>> {
        Outcome::Some(self.found)
    }
}

/// Below the thing, or above it when there is no room; never past the window.
fn place(at: Rectangle, menu: Size, window: Size) -> Point {
    let x = at.x.min(window.width - EDGE - menu.width).max(EDGE);
    let below = at.y + at.height + GAP;
    let above = at.y - GAP - menu.height;
    let last = window.height - EDGE - menu.height;
    let y = if below <= last {
        below
    } else if above >= EDGE {
        above
    } else {
        last.max(EDGE)
    };
    Point::new(x, y)
}
struct Beside<'a> {
    menu: El<'a>,
    at: Option<Rectangle>,
    prefer_above: bool,
}
/// Puts a menu beside this part of the window. Until the place is known, nothing of
/// the menu is drawn.
pub fn beside(menu: El<'_>, at: Option<Rectangle>) -> El<'_> {
    El::new(Beside {
        menu,
        at,
        prefer_above: false,
    })
}

pub fn above(menu: El<'_>, at: Option<Rectangle>) -> El<'_> {
    El::new(Beside {
        menu,
        at,
        prefer_above: true,
    })
}
impl Widget<Msg, Theme, Renderer> for Beside<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.menu)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.menu]);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let window = limits.max();
        let room = Size::new(
            (window.width - 2. * EDGE).max(0.),
            (window.height - 2. * EDGE).max(0.),
        );
        let limits = layout::Limits::new(Size::ZERO, room);
        let menu = self.menu.as_widget_mut();
        let menu = menu.layout(&mut tree.children[0], r, &limits);
        let anchor = self.at.unwrap_or_default();
        let mut at = place(anchor, menu.size(), window);
        if self.prefer_above {
            at.y = (anchor.y - GAP - menu.size().height).max(EDGE);
        }
        layout::Node::with_children(window, vec![menu.move_to(at)])
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if self.at.is_some() {
            let inner = layout.children().next().expect("the menu");
            let menu = self.menu.as_widget();
            menu.draw(&tree.children[0], r, theme, style, inner, cursor, viewport)
        }
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        let inner = layout.children().next().expect("the menu");
        let menu = self.menu.as_widget_mut();
        op.traverse(&mut |op| menu.operate(&mut tree.children[0], inner, r, op))
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        let inner = layout.children().next().expect("the menu");
        self.menu.as_widget_mut().update(
            &mut tree.children[0],
            event,
            inner,
            cursor,
            r,
            clipboard,
            shell,
            viewport,
        )
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        let inner = layout.children().next().expect("the menu");
        let menu = self.menu.as_widget();
        menu.mouse_interaction(&tree.children[0], inner, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        moved: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let inner = layout.children().next().expect("the menu");
        let menu = self.menu.as_widget_mut();
        menu.overlay(&mut tree.children[0], inner, r, viewport, moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_stands_at_its_button_and_inside_the_window() {
        let window = Size::new(760., 520.);
        let menu = Size::new(260., 200.);
        let dots = |x, y| Rectangle::new(Point::new(x, y), Size::new(34., 34.));
        let at = |x, y| place(dots(x, y), menu, window);
        assert_eq!(at(56., 100.), Point::new(56., 138.));
        // Above it, when it would end below the window.
        assert_eq!(at(56., 400.), Point::new(56., 196.));
        // Room on neither side: as low as it can be.
        let tall = Size::new(260., 480.);
        assert_eq!(place(dots(56., 250.), tall, window), Point::new(56., 32.));
        assert_eq!(at(700., 100.).x, 492.);
        assert_eq!(at(-40., 100.).x, EDGE);
        let huge = Size::new(260., 900.);
        assert_eq!(place(dots(56., 250.), huge, window).y, EDGE);
    }
}
