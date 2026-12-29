//! A list that scrolls, with a thumb that can always be grabbed. The one of iced shrinks to two
//! pixels in a long chat. The list stays the one of iced, with its wheel, its anchor and its
//! messages: where its thumb would be too small, a larger one is drawn in its place, and the
//! pointer is told to iced where it would be on the small one.
use crate::{app::Msg, view::El};
use iced::{
    Color, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Id, Operation, Tree, operation, tree},
    },
    touch,
    widget::{
        Scrollable,
        scrollable::{Direction, Scroller, Status, Style, Viewport},
    },
};
use std::{cell::Cell, rc::Rc};

/// A thumb is at least so long, and never more than half of its way.
const LEAST: f32 = 32.;
/// Iced draws no shorter one.
const NATIVE: f32 = 2.;

/// The thumbs that iced does not draw: down and across.
#[derive(Default)]
struct Shared {
    hidden: Cell<[bool; 2]>,
    looks: Cell<[Option<Scroller>; 2]>,
}
pub struct Scroll<'a> {
    list: Scrollable<'a, Msg>,
    /// How wide the place of a thumb is, and the thumb in it.
    lane: [f32; 2],
    /// The ways that it goes: down and across.
    goes: [bool; 2],
    shared: Rc<Shared>,
}
impl<'a> Scroll<'a> {
    pub(crate) fn new(
        content: impl Into<El<'a>>,
        direction: Direction,
        lane: [f32; 2],
        style: fn(&Theme, Status) -> Style,
    ) -> Self {
        let shared = Rc::<Shared>::default();
        let looks = shared.clone();
        let style = move |theme: &Theme, status| {
            let mut style = style(theme, status);
            let rails = [&mut style.vertical_rail, &mut style.horizontal_rail];
            let mut own = [None; 2];
            for (at, rail) in rails.into_iter().enumerate() {
                if looks.hidden.get()[at] {
                    own[at] = Some(rail.scroller);
                    rail.scroller.background = Color::TRANSPARENT.into()
                }
            }
            looks.looks.set(own);
            style
        };
        Self {
            goes: [direction.vertical(), direction.horizontal()].map(|bar| bar.is_some()),
            list: Scrollable::with_direction(content, direction).style(style),
            lane,
            shared,
        }
    }
    fn with(self, change: impl FnOnce(Scrollable<'a, Msg>) -> Scrollable<'a, Msg>) -> Self {
        Self {
            list: change(self.list),
            ..self
        }
    }
    pub fn id(self, id: impl Into<Id>) -> Self {
        self.with(|list| list.id(id))
    }
    pub fn width(self, width: impl Into<Length>) -> Self {
        self.with(|list| list.width(width))
    }
    pub fn height(self, height: impl Into<Length>) -> Self {
        self.with(|list| list.height(height))
    }
    pub fn anchor_bottom(self) -> Self {
        self.with(Scrollable::anchor_bottom)
    }
    pub fn auto_scroll(self, on: bool) -> Self {
        self.with(|list| list.auto_scroll(on))
    }
    pub fn on_scroll(self, f: impl Fn(Viewport) -> Msg + 'a) -> Self {
        self.with(|list| list.on_scroll(f))
    }
}

/// One way in which a list scrolls, in the coordinates of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    from: f32,
    track: f32,
    view: f32,
    content: f32,
    /// How much of the content lies before the view.
    moved: f32,
}
impl Way {
    fn overflows(&self) -> bool {
        self.content > self.view
    }
    /// The thumb of iced.
    fn native(&self) -> f32 {
        (self.track * self.view / self.content).max(NATIVE)
    }
    fn thumb(&self) -> f32 {
        LEAST.min(self.track / 2.).max(self.native())
    }
    /// The one of iced is too small.
    fn small(&self) -> bool {
        self.overflows() && self.thumb() > self.native()
    }
    /// How far the list has gone, from 0 to 1.
    fn part(&self) -> f32 {
        (self.moved / (self.content - self.view)).clamp(0., 1.)
    }
    fn start(&self) -> f32 {
        self.from + self.part() * (self.track - self.thumb())
    }
    /// Where the pointer would be on the thumb of iced. `held`: which part of that one it has.
    fn there(&self, part: f32, held: f32) -> f32 {
        let native = self.native();
        self.from + native * held + part * (self.track - native)
    }
    /// How far the list goes when the pointer, which has the thumb `off` its start, is here.
    fn dragged(&self, pointer: f32, off: f32) -> f32 {
        ((pointer - self.from - off) / (self.track - self.thumb())).clamp(0., 1.)
    }
    /// Where the thumb of iced has to be touched to take it, and the part of it that this is.
    fn grab(&self) -> (f32, f32) {
        let native = self.native();
        let start = self.from + self.moved * self.track / self.content;
        // A thumb that iced has made longer sticks out at the end.
        let at = (start + native / 2.).min(self.from + self.track - 0.1);
        (at, (at - start) / native)
    }
}
#[derive(Clone, Copy, Debug)]
struct Grab {
    across: bool,
    /// From the start of the thumb to the pointer.
    off: f32,
    held: f32,
}
#[derive(Default)]
struct State {
    grab: Option<Grab>,
    content: Size,
    moved: Vector,
}
impl State {
    /// Down and across.
    fn ways(&self, at: Rectangle, goes: [bool; 2], lane: f32) -> [Way; 2] {
        let below = goes[1] && self.content.width > at.width;
        let beside = goes[0] && self.content.height > at.height;
        let less = |on: bool| if on { lane } else { 0. };
        [
            Way {
                from: at.y,
                track: (at.height - less(below)).max(0.),
                view: at.height,
                content: self.content.height,
                moved: self.moved.y,
            },
            Way {
                from: at.x,
                track: (at.width - less(beside)).max(0.),
                view: at.width,
                content: self.content.width,
                moved: self.moved.x,
            },
        ]
    }
}
/// Reads how far the list is, without looking at what is in it.
#[derive(Default)]
struct Look(Option<(Size, Vector)>);
impl Operation for Look {
    fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn Operation)) {}
    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        content: Rectangle,
        moved: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        self.0 = Some((content.size(), moved))
    }
}

struct Thumbs<'a> {
    list: El<'a>,
    lane: [f32; 2],
    goes: [bool; 2],
    shared: Rc<Shared>,
}
impl<'a> From<Scroll<'a>> for El<'a> {
    fn from(list: Scroll<'a>) -> Self {
        El::new(Thumbs {
            lane: list.lane,
            goes: list.goes,
            shared: list.shared,
            list: list.list.into(),
        })
    }
}
impl Thumbs<'_> {
    fn note(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer) {
        let mut look = Look::default();
        let list = self.list.as_widget_mut();
        list.operate(&mut tree.children[0], layout, r, &mut look);
        let state = tree.state.downcast_mut::<State>();
        (state.content, state.moved) = look.0.unwrap_or_default()
    }
    /// The ways with a thumb of our own.
    fn own(&self, state: &State, at: Rectangle) -> [Option<Way>; 2] {
        let [down, across] = state.ways(at, self.goes, self.lane[0]);
        let own = |way: Way, goes: bool| Some(way).filter(|way| goes && way.small());
        [own(down, self.goes[0]), own(across, self.goes[1])]
    }
    /// The place where a way has its thumb.
    fn lane(&self, way: Way, across: bool, at: Rectangle) -> Rectangle {
        let lane = self.lane[0];
        match across {
            false => Rectangle {
                x: at.x + at.width - lane,
                y: way.from,
                width: lane,
                height: way.track,
            },
            true => Rectangle {
                x: way.from,
                y: at.y + at.height - lane,
                width: way.track,
                height: lane,
            },
        }
    }
    /// The thumb itself, in the middle of that.
    fn face(&self, way: Way, across: bool, at: Rectangle) -> Rectangle {
        let lane = self.lane(way, across, at);
        let (thin, long) = (self.lane[1], way.thumb());
        let size = match across {
            false => Size::new(thin, long),
            true => Size::new(long, thin),
        };
        let corner = match across {
            false => Point::new(lane.center_x() - thin / 2., way.start()),
            true => Point::new(way.start(), lane.center_y() - thin / 2.),
        };
        Rectangle::new(corner, size)
    }
    /// The pointer as iced has to see it.
    fn pointer(&self, way: Way, across: bool, at: Rectangle, to: f32) -> mouse::Cursor {
        let lane = self.lane(way, across, at).center();
        mouse::Cursor::Available(match across {
            false => Point::new(lane.x, to),
            true => Point::new(to, lane.y),
        })
    }
}
impl Widget<Msg, Theme, Renderer> for Thumbs<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.list)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.list))
    }
    fn size(&self) -> Size<Length> {
        self.list.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.list.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let list = self.list.as_widget_mut();
        let node = list.layout(&mut tree.children[0], r, limits);
        self.note(tree, Layout::new(&node), r);
        node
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
        let at = layout.bounds();
        let own = self.own(tree.state.downcast_ref(), at);
        self.shared.hidden.set(own.map(|way| way.is_some()));
        let list = self.list.as_widget();
        list.draw(&tree.children[0], r, theme, style, layout, cursor, viewport);
        let Some(seen) = at.intersection(viewport) else {
            return;
        };
        for (n, look) in self.shared.looks.take().into_iter().enumerate() {
            let (Some(way), Some(look)) = (own[n], look) else {
                continue;
            };
            let bounds = self.face(way, n == 1, at);
            let quad = renderer::Quad {
                bounds,
                border: look.border,
                ..Default::default()
            };
            r.with_layer(seen, |r| r.fill_quad(quad, look.background))
        }
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        let list = self.list.as_widget_mut();
        list.operate(&mut tree.children[0], layout, r, op);
        // It may have scrolled the list.
        self.note(tree, layout, r)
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
        let at = layout.bounds();
        self.note(tree, layout, r);
        let own = self.own(tree.state.downcast_ref(), at);
        let mut grab = tree.state.downcast_ref::<State>().grab;
        let mut tell = |this: &mut Self, event: &Event, cursor| {
            let list = this.list.as_widget_mut();
            let state = &mut tree.children[0];
            list.update(state, event, layout, cursor, r, clipboard, shell, viewport)
        };
        let point = cursor.land().position();
        match (pointed(event), grab, point) {
            (Some(Pointed::Pressed), None, Some(point)) => {
                let lanes = own.into_iter().enumerate();
                let mut lanes = lanes.filter_map(|(n, way)| Some((way?, n == 1)));
                let over = |way: Way, across| self.lane(way, across, at).contains(point);
                // Something that lies over the list has the pointer.
                let free = cursor.position().is_some();
                match lanes.find(|&(way, across)| free && over(way, across)) {
                    Some((way, across)) => {
                        let pointer = if across { point.x } else { point.y };
                        let inside = pointer - way.start();
                        let (first, held) = way.grab();
                        // Beside the thumb its middle comes to the pointer.
                        let (off, part) = match (0. ..way.thumb()).contains(&inside) {
                            true => (inside, way.part()),
                            false => (way.thumb() / 2., way.dragged(pointer, way.thumb() / 2.)),
                        };
                        grab = Some(Grab { across, off, held });
                        let touched = self.pointer(way, across, at, first);
                        tell(self, event, touched);
                        // Iced takes its thumb and is a little off when that is very short.
                        let to = self.pointer(way, across, at, way.there(part, held));
                        tell(self, &moved(event, to), to)
                    }
                    None => tell(self, event, cursor),
                }
            }
            (Some(Pointed::Moved), Some(held), Some(point)) => {
                match own[usize::from(held.across)] {
                    Some(way) => {
                        let pointer = if held.across { point.x } else { point.y };
                        let to = way.there(way.dragged(pointer, held.off), held.held);
                        let to = self.pointer(way, held.across, at, to);
                        tell(self, &moved(event, to), to)
                    }
                    // The list has become short meanwhile.
                    None => tell(self, event, cursor),
                }
            }
            (Some(Pointed::Released), ..) => {
                grab = None;
                tell(self, event, cursor)
            }
            _ => tell(self, event, cursor),
        }
        tree.state.downcast_mut::<State>().grab = grab;
        self.note(tree, layout, r)
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        let list = self.list.as_widget();
        list.mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        moved: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let list = self.list.as_widget_mut();
        list.overlay(&mut tree.children[0], layout, r, viewport, moved)
    }
}

enum Pointed {
    Pressed,
    Moved,
    Released,
}
fn pointed(event: &Event) -> Option<Pointed> {
    use mouse::{Button::Left, Event::*};
    use touch::Event::*;
    Some(match event {
        Event::Mouse(ButtonPressed(Left)) | Event::Touch(FingerPressed { .. }) => Pointed::Pressed,
        Event::Mouse(CursorMoved { .. }) | Event::Touch(FingerMoved { .. }) => Pointed::Moved,
        Event::Mouse(ButtonReleased(Left))
        | Event::Touch(FingerLifted { .. } | FingerLost { .. }) => Pointed::Released,
        _ => return None,
    })
}
/// The pointer goes there in the same way as it came.
fn moved(event: &Event, to: mouse::Cursor) -> Event {
    let position = to.position().unwrap_or_default();
    match event {
        Event::Touch(
            touch::Event::FingerPressed { id, .. } | touch::Event::FingerMoved { id, .. },
        ) => Event::Touch(touch::Event::FingerMoved { id: *id, position }),
        _ => Event::Mouse(mouse::Event::CursorMoved { position }),
    }
}

#[cfg(test)]
mod tests;
