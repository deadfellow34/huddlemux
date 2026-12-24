//! A row whose words stand on the edge of the text around it, while its tint
//! and the area that can be pressed reach a little over both sides.
use crate::{app::Msg, view::El};
use iced::{
    Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
};

struct Bleed<'a> {
    content: El<'a>,
    side: f32,
}
/// `content` has at least `side` pixels of padding at its left and right.
pub fn bleed(content: El<'_>, side: f32) -> El<'_> {
    El::new(Bleed { content, side })
}
fn inner<'a>(layout: Layout<'a>) -> Layout<'a> {
    layout.children().next().expect("the content of the row")
}

impl Widget<Msg, Theme, Renderer> for Bleed<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content])
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let wide = |size: Size| Size::new(size.width + 2. * self.side, size.height);
        let limits = layout::Limits::new(limits.min(), wide(limits.max()));
        let node = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], r, &limits);
        let size = Size::new(
            (node.size().width - 2. * self.side).max(0.),
            node.size().height,
        );
        layout::Node::with_children(size, vec![node.move_to(Point::new(-self.side, 0.))])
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
        self.content.as_widget().draw(
            &tree.children[0],
            r,
            theme,
            style,
            inner(layout),
            cursor,
            viewport,
        )
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], inner(layout), r, op)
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            inner(layout),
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
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            inner(layout),
            cursor,
            viewport,
            r,
        )
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        v: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], inner(layout), r, viewport, v)
    }
}
