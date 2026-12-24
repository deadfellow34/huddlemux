//! A place in the window that shows one page after another. iced keeps the
//! state of whatever stands at the same place, so a page would open as far
//! down as the one before it was scrolled. Here every page starts as new.
use crate::{app::Msg, view::El};
use iced::{
    Event, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
};

/// The page that is shown.
struct Shown(u64);
struct Anew<'a> {
    page: u64,
    content: El<'a>,
}
/// `page` tells what is shown; with another one the content is a new one.
pub fn anew(page: u64, content: El<'_>) -> El<'_> {
    El::new(Anew { page, content })
}

impl Widget<Msg, Theme, Renderer> for Anew<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shown>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Shown(self.page))
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        let shown = tree.state.downcast_mut::<Shown>();
        if shown.0 == self.page {
            tree.diff_children(&[&self.content])
        } else {
            shown.0 = self.page;
            tree.children = self.children()
        }
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let content = self.content.as_widget_mut();
        content.layout(&mut tree.children[0], r, limits)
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
        let content = self.content.as_widget();
        content.draw(&tree.children[0], r, theme, style, layout, cursor, viewport)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, r, op)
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
        let content = self.content.as_widget_mut();
        let tree = &mut tree.children[0];
        content.update(tree, event, layout, cursor, r, clipboard, shell, viewport)
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        let content = self.content.as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        v: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let content = self.content.as_widget_mut();
        content.overlay(&mut tree.children[0], layout, r, viewport, v)
    }
}
