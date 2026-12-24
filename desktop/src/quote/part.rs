//! One text of an answer. iced_selection marks words inside of a text; here marking
//! goes on from one text into the next.
use crate::{app::Msg, view::El};
use iced::{
    Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, clipboard, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    touch,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// The name of every part, for tests and pictures.
#[cfg(any(test, feature = "visual-test"))]
pub(super) const NAME: &str = "part-of-an-answer";
/// About a line. Beside the first or the last one the pointer is not in the text yet.
const LINE: f32 = 20.;

/// What the texts of a chat know of each other while words are marked.
#[derive(Default)]
pub(crate) struct Drag {
    /// Where the button went down on one of them.
    from: Cell<Option<Point>>,
    found: RefCell<Vec<Found>>,
}
/// Marked words of one text.
pub(super) struct Found {
    pub bounds: Rectangle,
    pub cell: bool,
    pub words: String,
}
impl Drag {
    pub(super) fn end(&self) {
        self.from.set(None)
    }
    /// What the texts have said since the last time, in reading order.
    pub(super) fn take(&self) -> Vec<Found> {
        self.found.take()
    }
}
/// A clipboard that nobody else sees.
#[derive(Default)]
pub(super) struct Catch(pub Option<String>);
impl Clipboard for Catch {
    fn read(&self, _: clipboard::Kind) -> Option<String> {
        None
    }
    fn write(&mut self, _: clipboard::Kind, contents: String) {
        self.0 = Some(contents)
    }
}

pub(super) fn pressed(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
    )
}
pub(super) fn let_go(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
    )
}
fn moved(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Touch(touch::Event::FingerMoved { .. })
    )
}

/// Where the marks begin in a text that the pointer comes to from another one: at
/// its first letter or at its last one. `slack`: so much of its height counts as
/// the line that the pointer is beside.
fn entry(part: Rectangle, slack: f32, from: Point, at: Point) -> Option<Point> {
    let (end, right) = (part.y + part.height, part.x + part.width);
    let slack = slack.min(part.height);
    let before = |p: Point, line: f32| p.y < part.y || p.y <= part.y + line && p.x < part.x;
    let after = |p: Point, line: f32| p.y > end || p.y >= end - line && p.x > right;
    if before(from, part.height) && !before(at, slack) {
        return Some(Point::new(part.x + 0.1, part.y + 0.1));
    }
    let last = Point::new(right - 0.1, end - 0.1);
    (after(from, part.height) && !after(at, slack)).then_some(last)
}

struct Part<'a> {
    text: El<'a>,
    /// Which message and which of its texts this is.
    key: Key,
    /// A cell of a table has others beside it.
    cell: bool,
    drag: Rc<Drag>,
}
pub(crate) type Key = (u64, usize);
struct State {
    key: Key,
    /// The marks came here from another text.
    reached: bool,
}
/// Lets marks begin and go on in this text.
pub(crate) fn part<'a>(text: El<'a>, key: Key, cell: bool, drag: &Rc<Drag>) -> El<'a> {
    El::new(Part {
        text,
        key,
        cell,
        drag: drag.clone(),
    })
}
impl Part<'_> {
    /// Where the pointer is for this text. Past the side of a cell its lines are
    /// marked to the end.
    fn aim(&self, part: Rectangle, cursor: mouse::Cursor) -> mouse::Cursor {
        let Some(at) = cursor.land().position() else {
            return cursor;
        };
        if !self.cell || self.drag.from.get().is_none() {
            return cursor;
        }
        let aim = match at.x {
            x if x < part.x => Point::new(at.x, part.y - 1.),
            x if x > part.x + part.width => Point::new(at.x, part.y + part.height + 1.),
            _ => return cursor,
        };
        let beside = (part.y..=part.y + part.height).contains(&at.y);
        if beside {
            mouse::Cursor::Available(aim)
        } else {
            cursor
        }
    }
}
impl Widget<Msg, Theme, Renderer> for Part<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State {
            key: self.key,
            reached: false,
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.text)]
    }
    fn diff(&self, tree: &mut Tree) {
        // The marks belong to the words, not to the place in the list.
        if tree.state.downcast_ref::<State>().key != self.key {
            (tree.state, tree.children) = (self.state(), self.children());
            return;
        }
        tree.diff_children(&[&self.text]);
    }
    fn size(&self) -> Size<Length> {
        self.text.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.text
            .as_widget_mut()
            .layout(&mut tree.children[0], r, limits)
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
        let text = self.text.as_widget();
        text.draw(&tree.children[0], r, theme, style, layout, cursor, viewport)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        #[cfg(any(test, feature = "visual-test"))]
        op.container(Some(&NAME.into()), layout.bounds());
        let text = self.text.as_widget_mut();
        text.operate(&mut tree.children[0], layout, r, op)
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
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let mut cursor = cursor;
        let mut begin = None;
        if pressed(event) {
            state.reached = false;
            if cursor.is_over(bounds) {
                self.drag.from.set(cursor.position())
            }
        } else if moved(event) {
            let slack = if self.cell { bounds.height } else { LINE };
            let way = self.drag.from.get().zip(cursor.land().position());
            begin = way
                .filter(|(from, _)| !state.reached && !bounds.contains(*from))
                .filter(|_| bounds.width > 1. && viewport.intersects(&bounds))
                .and_then(|(from, at)| entry(bounds, slack, from, at));
            state.reached |= begin.is_some();
            cursor = self.aim(bounds, cursor)
        } else if let_go(event) && state.reached {
            // The button did not go down on a link here.
            cursor = mouse::Cursor::Unavailable
        }
        let text = self.text.as_widget_mut();
        let tree = &mut tree.children[0];
        if let Some(at) = begin {
            let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
            let at = mouse::Cursor::Available(at);
            let mut unheard = Vec::new();
            let mut quiet = Shell::new(&mut unheard);
            text.update(tree, &press, layout, at, r, clipboard, &mut quiet, viewport)
        }
        if !super::hold::copies(event) {
            return text.update(tree, event, layout, cursor, r, clipboard, shell, viewport);
        }
        let mut catch = Catch::default();
        text.update(tree, event, layout, cursor, r, &mut catch, shell, viewport);
        if let Some(words) = catch.0 {
            self.drag.found.borrow_mut().push(Found {
                bounds,
                cell: self.cell,
                words,
            })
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
        let text = self.text.as_widget();
        text.mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        moved: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let text = self.text.as_widget_mut();
        text.overlay(&mut tree.children[0], layout, r, viewport, moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn marks_go_on_at_the_near_end_of_a_text() {
        let part = Rectangle::new(at(100., 100.), Size::new(200., 60.));
        let enter = |from, to| entry(part, LINE, from, to);
        let (start, end) = (Some(at(100.1, 100.1)), Some(at(299.9, 159.9)));
        // From above, once the pointer is in it or past it.
        assert_eq!(enter(at(150., 40.), at(150., 90.)), None);
        assert_eq!(enter(at(150., 40.), at(150., 101.)), start);
        assert_eq!(enter(at(150., 40.), at(50., 105.)), None);
        assert_eq!(enter(at(150., 40.), at(50., 140.)), start);
        assert_eq!(enter(at(150., 40.), at(150., 900.)), start);
        // From below.
        assert_eq!(enter(at(150., 200.), at(150., 170.)), None);
        assert_eq!(enter(at(150., 200.), at(150., 150.)), end);
        assert_eq!(enter(at(150., 200.), at(150., 10.)), end);
        // A pointer that goes away from it marks nothing.
        assert_eq!(enter(at(150., 40.), at(150., 10.)), None);
        assert_eq!(enter(at(150., 200.), at(150., 900.)), None);
        // The next cell of a row is not reached before the pointer is there.
        let cell = |from, to| entry(part, part.height, from, to);
        assert_eq!(cell(at(50., 150.), at(80., 150.)), None);
        assert_eq!(cell(at(50., 150.), at(101., 150.)), start);
    }
}
