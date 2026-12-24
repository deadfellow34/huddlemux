//! A column in which one part takes only the room that the others leave.
use crate::{app::Msg, view::El};
use iced::{
    Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
};

struct Squeeze<'a> {
    parts: Vec<El<'a>>,
    soft: usize,
    gap: f32,
}
/// Puts the parts below each other. The one with the number `soft` gives way when
/// there is not enough room for all of them, so it should scroll.
pub fn squeeze<'a, const N: usize>(parts: [El<'a>; N], soft: usize, gap: f32) -> El<'a> {
    El::new(Squeeze {
        parts: parts.into(),
        soft,
        gap,
    })
}
impl Widget<Msg, Theme, Renderer> for Squeeze<'_> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts)
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let Size { width, height } = limits.max();
        let count = self.parts.len();
        let mut left = height - self.gap * count.saturating_sub(1) as f32;
        let mut nodes = vec![layout::Node::default(); count];
        let firm = (0..count).filter(|i| *i != self.soft);
        for i in firm.chain([self.soft]) {
            let limits = layout::Limits::new(Size::ZERO, Size::new(width, left.max(0.)));
            let part = self.parts[i].as_widget_mut();
            nodes[i] = part.layout(&mut tree.children[i], r, &limits);
            left -= nodes[i].size().height
        }
        let mut y = 0.;
        for node in &mut nodes {
            node.move_to_mut(Point::new(0., y));
            y += node.size().height + self.gap
        }
        layout::Node::with_children(Size::new(width, (y - self.gap).max(0.)), nodes)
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
        let places = tree.children.iter().zip(layout.children());
        for (part, (tree, layout)) in self.parts.iter().zip(places) {
            let part = part.as_widget();
            part.draw(tree, r, theme, style, layout, cursor, viewport)
        }
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        op.container(None, layout.bounds());
        op.traverse(&mut |op| {
            let places = tree.children.iter_mut().zip(layout.children());
            for (part, (tree, layout)) in self.parts.iter_mut().zip(places) {
                part.as_widget_mut().operate(tree, layout, r, op)
            }
        })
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
        let places = tree.children.iter_mut().zip(layout.children());
        for (part, (tree, layout)) in self.parts.iter_mut().zip(places) {
            let part = part.as_widget_mut();
            part.update(tree, event, layout, cursor, r, clipboard, shell, viewport)
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        let places = tree.children.iter().zip(layout.children());
        let each = self.parts.iter().zip(places).map(|(part, (tree, layout))| {
            let part = part.as_widget();
            part.mouse_interaction(tree, layout, cursor, viewport, r)
        });
        each.max().unwrap_or_default()
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        moved: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        overlay::from_children(&mut self.parts, tree, layout, r, viewport, moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::renderer;
    use iced::widget::{container, space};

    /// How high three parts of 40, 300 and 50 points become in a room.
    fn heights(room: f32) -> Vec<f32> {
        let part = |height: f32| container(space().height(height)).into();
        let mut all = squeeze([part(40.), part(300.), part(50.)], 1, 10.);
        let mut tree = Tree::new(&all);
        let limits = layout::Limits::new(Size::ZERO, Size::new(400., room));
        let node = all.as_widget_mut().layout(&mut tree, &renderer(), &limits);
        assert!(node.size().height <= room.max(110.));
        node.children().iter().map(|n| n.size().height).collect()
    }

    #[test]
    fn one_part_gives_way_and_the_others_keep_their_height() {
        assert_eq!(heights(800.), [40., 300., 50.]);
        assert_eq!(heights(260.), [40., 150., 50.]);
        assert_eq!(heights(110.), [40., 0., 50.]);
    }
}
