//! The lower edge of something that scrolls, as long as there is more below it: the
//! last lines fade out, and a button leads on.
use crate::{app::Msg, view::El};
use iced::{
    Background, Color, Degrees, Event, Length, Rectangle, Renderer, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Id, Operation, Tree, operate, operation::Scrollable, tree},
    },
    gradient::Linear,
};

/// Height of the fading edge.
const EDGE: f32 = 24.;
/// Air between the button and the edge.
const UNDER: f32 = 6.;

/// The part of the content in view, and how much of it lies above and below.
#[derive(Default, Clone, Copy)]
struct Cut {
    view: Rectangle,
    above: f32,
    below: f32,
}

struct Fade<'a> {
    list: El<'a>,
    /// The colour the lower end fades into.
    tone: Option<Color>,
    /// Room at the left and at the right that does not fade, such as for the scroller.
    sides: [f32; 2],
    more: Option<El<'a>>,
    /// The line over what has been scrolled away.
    line: Option<Color>,
}
/// `list` scrolls and stands on `tone`. `more` stands on its lower edge while there is
/// more below.
pub fn fade<'a>(list: El<'a>, tone: Color, sides: [f32; 2], more: Option<El<'a>>) -> El<'a> {
    El::new(Fade {
        list,
        tone: Some(tone),
        sides,
        more,
        line: None,
    })
}
/// `page` holds something that scrolls. A line stands over it as soon as a part of it is
/// above the view.
pub fn ruled<'a>(page: El<'a>, line: Color) -> El<'a> {
    El::new(Fade {
        list: page,
        tone: None,
        sides: [0.; 2],
        more: None,
        line: Some(line),
    })
}
/// Scrolls the list with this name on by most of what it shows.
pub fn further(list: &'static str) -> Task<Msg> {
    struct Further(Id);
    impl Operation for Further {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
            each(self)
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            view: Rectangle,
            content: Rectangle,
            _: Vector,
            state: &mut dyn Scrollable,
        ) {
            if id == Some(&self.0) {
                let on = iced::widget::scrollable::AbsoluteOffset {
                    x: 0.,
                    y: view.height * 0.8,
                };
                state.scroll_by(on, view, content)
            }
        }
    }
    operate(Further(Id::new(list))).discard()
}

/// Reads what the first list in here shows.
#[derive(Default)]
struct Look(Option<Cut>);
impl Operation for Look {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        if self.0.is_none() {
            each(self)
        }
    }
    fn scrollable(
        &mut self,
        _: Option<&Id>,
        view: Rectangle,
        content: Rectangle,
        moved: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.0 = self.0.or(Some(Cut {
            view,
            above: moved.y,
            below: content.height - view.height - moved.y,
        }))
    }
}
impl Fade<'_> {
    fn note(&mut self, tree: &mut Tree, list: Layout<'_>, r: &Renderer) {
        let mut look = Look::default();
        let part = self.list.as_widget_mut();
        part.operate(&mut tree.children[0], list, r, &mut look);
        // The view is kept from the corner of the list, which may move.
        let from = list.position() - iced::Point::ORIGIN;
        let cut = look.0.unwrap_or_default();
        *tree.state.downcast_mut::<Cut>() = Cut {
            view: cut.view - from,
            ..cut
        }
    }
    fn state_of(tree: &Tree) -> Cut {
        *tree.state.downcast_ref::<Cut>()
    }
    fn cut(&self, tree: &Tree) -> bool {
        self.tone.is_some() && Self::state_of(tree).below > 1.
    }
}
impl Widget<Msg, Theme, Renderer> for Fade<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Cut>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Cut::default())
    }
    fn children(&self) -> Vec<Tree> {
        std::iter::once(&self.list)
            .chain(&self.more)
            .map(Tree::new)
            .collect()
    }
    fn diff(&self, tree: &mut Tree) {
        let parts: Vec<_> = std::iter::once(&self.list).chain(&self.more).collect();
        tree.diff_children(&parts)
    }
    fn size(&self) -> Size<Length> {
        self.list.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let list = self.list.as_widget_mut();
        let list = list.layout(&mut tree.children[0], r, limits);
        self.note(tree, Layout::new(&list), r);
        let size = list.size();
        let mut nodes = vec![list];
        if let Some(more) = &mut self.more {
            let limits = layout::Limits::new(Size::ZERO, size);
            let more = more.as_widget_mut();
            let more = more.layout(&mut tree.children[1], r, &limits);
            let own = more.size();
            let x = (size.width - own.width) / 2.;
            nodes.push(more.move_to([x, size.height - own.height - UNDER]))
        }
        layout::Node::with_children(size, nodes)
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
        let mut parts = layout.children().zip(&tree.children);
        let (place, state) = parts.next().expect("the list");
        // What is under the button is not under the pointer.
        let button = layout.children().nth(1);
        let over = self.cut(tree) && button.is_some_and(|b| cursor.is_over(b.bounds()));
        let beside = if over {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        let list = self.list.as_widget();
        list.draw(state, r, theme, style, place, beside, viewport);
        let at = place.bounds();
        let cut = Self::state_of(tree);
        if let Some(line) = self.line.filter(|_| cut.above > 1.) {
            let view = cut.view + (at.position() - iced::Point::ORIGIN);
            let quad = renderer::Quad {
                bounds: Rectangle { height: 1., ..view },
                ..Default::default()
            };
            r.with_layer(*viewport, |r| r.fill_quad(quad, line))
        }
        let Some(tone) = self.tone.filter(|_| self.cut(tree)) else {
            return;
        };
        let height = EDGE.min(at.height);
        let edge = Rectangle {
            x: at.x + self.sides[0],
            y: at.y + at.height - height,
            width: (at.width - self.sides[0] - self.sides[1]).max(0.),
            height,
        };
        if let Some(seen) = edge.intersection(viewport) {
            r.with_layer(seen, |r| {
                let quad = renderer::Quad {
                    bounds: edge,
                    ..Default::default()
                };
                let fade = Linear::new(Degrees(180.))
                    .add_stop(0., tone.scale_alpha(0.))
                    .add_stop(1., tone);
                r.fill_quad(quad, Background::Gradient(fade.into()))
            })
        }
        if let (Some(more), Some((place, state))) = (&self.more, parts.next())
            && let Some(seen) = at.intersection(viewport)
        {
            let more = more.as_widget();
            r.with_layer(seen, |r| {
                more.draw(state, r, theme, style, place, cursor, viewport)
            })
        }
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        let cut = self.cut(tree);
        let mut parts = layout.children();
        let place = parts.next().expect("the list");
        let list = self.list.as_widget_mut();
        list.operate(&mut tree.children[0], place, r, op);
        if let (Some(more), Some(place), true) = (&mut self.more, parts.next(), cut) {
            let more = more.as_widget_mut();
            more.operate(&mut tree.children[1], place, r, op)
        }
        // It may have scrolled the list.
        self.note(tree, place, r)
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
        let mut parts = layout.children();
        let place = parts.next().expect("the list");
        let cut = self.cut(tree);
        if let (Some(more), Some(place), true) = (&mut self.more, parts.next(), cut) {
            let tree = &mut tree.children[1];
            let more = more.as_widget_mut();
            more.update(tree, event, place, cursor, r, clipboard, shell, viewport);
            if shell.is_event_captured() {
                return;
            }
        }
        let list = self.list.as_widget_mut();
        let state = &mut tree.children[0];
        list.update(state, event, place, cursor, r, clipboard, shell, viewport);
        self.note(tree, place, r)
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        let mut parts = layout.children();
        let place = parts.next().expect("the list");
        if let (Some(more), Some(place), true) = (&self.more, parts.next(), self.cut(tree))
            && cursor.is_over(place.bounds())
        {
            let more = more.as_widget();
            return more.mouse_interaction(&tree.children[1], place, cursor, viewport, r);
        }
        let list = self.list.as_widget();
        list.mouse_interaction(&tree.children[0], place, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        moved: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let place = layout.children().next().expect("the list");
        let list = self.list.as_widget_mut();
        list.overlay(&mut tree.children[0], place, r, viewport, moved)
    }
}
