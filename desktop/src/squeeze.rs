//! Parts that give way when there is not enough room for all of them.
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
    way: Way,
    gap: f32,
}
enum Way {
    /// Below each other. The part with this number takes only what the others leave.
    Below(usize),
    /// Two parts at the ends of a line, or the second one below the first.
    Ends,
    /// One line in which the first part keeps this width, as far as it needs it.
    Line(f32),
}
/// Puts the parts below each other. The one with the number `soft` gives way when
/// there is not enough room for all of them, so it should scroll.
pub fn squeeze<'a, const N: usize>(parts: [El<'a>; N], soft: usize, gap: f32) -> El<'a> {
    El::new(Squeeze {
        parts: parts.into(),
        way: Way::Below(soft),
        gap,
    })
}
/// Puts two groups of buttons at the ends of a line. Where both do not fit, the second one
/// takes a line of its own, so no button loses its words.
pub fn ends<'a>(left: El<'a>, right: El<'a>, gap: f32) -> El<'a> {
    El::new(Squeeze {
        parts: vec![left, right],
        way: Way::Ends,
        gap,
    })
}
/// Puts the others behind `first` in one line. `first` takes what is left and keeps at least
/// `least`: from the first one that would take more, the others are left out.
pub fn line<'a>(first: El<'a>, others: Vec<El<'a>>, least: f32, gap: f32) -> El<'a> {
    El::new(Squeeze {
        parts: std::iter::once(first).chain(others).collect(),
        way: Way::Line(least),
        gap,
    })
}
impl Squeeze<'_> {
    fn below(
        &mut self,
        soft: usize,
        tree: &mut Tree,
        r: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let Size { width, height } = limits.max();
        let count = self.parts.len();
        let mut left = height - self.gap * count.saturating_sub(1) as f32;
        let mut nodes = vec![layout::Node::default(); count];
        let firm = (0..count).filter(|i| *i != soft);
        for i in firm.chain([soft]) {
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
    /// Each part as large as it wants to be in this room.
    fn free(&mut self, tree: &mut Tree, r: &Renderer, room: Size) -> Vec<layout::Node> {
        let limits = layout::Limits::new(Size::ZERO, room);
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        parts
            .map(|(part, tree)| part.as_widget_mut().layout(tree, r, &limits))
            .collect()
    }
    fn ends(&mut self, tree: &mut Tree, r: &Renderer, room: Size) -> layout::Node {
        let mut nodes = self.free(tree, r, room);
        let [left, right] = [nodes[0].size(), nodes[1].size()];
        let beside = left.width + self.gap + right.width <= room.width;
        let (top, low, height) = if beside {
            let height = left.height.max(right.height);
            let middle = |part: Size| (height - part.height) / 2.;
            (middle(left), middle(right), height)
        } else {
            let low = left.height + self.gap;
            (0., low, low + right.height)
        };
        nodes[0].move_to_mut(Point::new(0., top));
        nodes[1].move_to_mut(Point::new((room.width - right.width).max(0.), low));
        layout::Node::with_children(Size::new(room.width, height), nodes)
    }
    fn line(&mut self, least: f32, tree: &mut Tree, r: &Renderer, room: Size) -> layout::Node {
        let mut nodes = self.free(tree, r, room);
        let least = nodes[0].size().width.min(least);
        let mut left = room.width;
        let fits = |node: &&layout::Node| {
            left -= node.size().width + self.gap;
            left >= least
        };
        // What is left out has no place, and so nobody draws or asks it.
        let shown = 1 + nodes[1..].iter().take_while(fits).count();
        nodes.truncate(shown);
        let others = nodes[1..].iter().map(|n| n.size().width + self.gap);
        let first = room.width - others.sum::<f32>();
        let limits = layout::Limits::new(Size::ZERO, Size::new(first.max(0.), room.height));
        let part = self.parts[0].as_widget_mut();
        nodes[0] = part.layout(&mut tree.children[0], r, &limits);
        let height = nodes.iter().map(|n| n.size().height).fold(0., f32::max);
        let mut x = 0.;
        for (i, node) in nodes.iter_mut().enumerate() {
            let size = node.size();
            node.move_to_mut(Point::new(x, (height - size.height) / 2.));
            x += self.gap + if i == 0 { first } else { size.width }
        }
        layout::Node::with_children(Size::new(room.width, height), nodes)
    }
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
        match self.way {
            Way::Below(soft) => self.below(soft, tree, r, limits),
            Way::Ends => self.ends(tree, r, limits.max()),
            Way::Line(least) => self.line(least, tree, r, limits.max()),
        }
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
