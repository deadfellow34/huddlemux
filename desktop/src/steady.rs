//! Holds the reader's place in the message list. iced keeps the distance to
//! the end, so the text under the reader's eyes would slide away with every
//! line a running answer gains. Here the topmost message in view keeps its
//! place instead. It happens in the pass that lays the list out: no frame is
//! drawn with the text moved.
use crate::{app::Msg, own::Placed, view::El};
use iced::{
    Event, Length, Rectangle, Renderer, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{
            Id, Operation, Tree,
            operation::{Outcome, Scrollable, scrollable::AbsoluteOffset},
            tree,
        },
    },
    touch,
    widget::container,
    window,
};

/// The message list.
pub const LIST: &str = "messages";
/// Room left above a message that is brought into view.
const ABOVE: f32 = 6.;
/// The text that holds the words the reader was led to.
const MARKED: &str = "marked";
/// Words this close to an edge of the view are not in view: the bar they were
/// typed in covers a part of it.
const EDGE: f32 = 64.;

/// The name a message has in the list, so its place is found again.
pub fn name(key: u64) -> Id {
    Id::from(format!("message-{key}"))
}
/// A message and where its top is, counted from the top of the view.
struct Held {
    id: Id,
    top: f32,
}
#[derive(Default)]
struct Kept {
    held: Option<Held>,
    /// The middle button scrolls the list.
    pull: Option<Pull>,
    /// The pointer is outside of the window.
    away: bool,
}
/// As in a browser: a click switches it on and the next one off. A button that is held and
/// pulled scrolls until it is let go.
#[derive(Clone, Copy)]
struct Pull {
    from: iced::Point,
    held: bool,
    /// It went so far from there that the list has moved.
    far: bool,
}
/// The way of the pointer that iced takes for a pull.
const PULL: f32 = 20.;
impl Kept {
    /// Takes an event. True when the pull ends with it and the list does not know that: by
    /// itself it scrolls on until something else is pressed.
    fn pulls(&mut self, event: &Event, cursor: mouse::Cursor, view: Rectangle) -> bool {
        use mouse::{Button::Middle, Event::*};
        match event {
            Event::Mouse(CursorLeft) => self.away = true,
            Event::Mouse(CursorEntered) => self.away = false,
            _ => {}
        }
        match event {
            Event::Mouse(ButtonPressed(Middle)) if self.pull.is_none() => {
                self.pull = cursor.position_over(view).map(|from| Pull {
                    from,
                    held: true,
                    far: false,
                });
                false
            }
            Event::Mouse(CursorMoved { position }) => {
                self.away = false;
                if let Some(pull) = self.pull.as_mut().filter(|pull| pull.held) {
                    let way = *position - pull.from;
                    pull.far |= way.x.abs() >= PULL || way.y.abs() >= PULL
                }
                false
            }
            Event::Mouse(ButtonReleased(Middle)) => match &mut self.pull {
                Some(pull) if pull.held && !pull.far => {
                    pull.held = false;
                    false
                }
                Some(pull) if pull.held => self.pull.take().is_some(),
                _ => false,
            },
            Event::Window(window::Event::Unfocused) => self.pull.take().is_some(),
            // A dialog came in front of the list, which hears of no click any more.
            Event::Window(window::Event::RedrawRequested(_))
                if !self.away && cursor == mouse::Cursor::Unavailable =>
            {
                self.pull.take().is_some()
            }
            // These end it in the list as well.
            Event::Mouse(ButtonPressed(_) | WheelScrolled { .. })
            | Event::Keyboard(_)
            | Event::Touch(_) => {
                self.pull = None;
                false
            }
            _ => false,
        }
    }
}
struct Steady<'a> {
    list: El<'a>,
    name: &'static str,
    hold: bool,
}
/// `list` scrolls and is anchored to its end. `hold` is off while it follows
/// that end.
pub fn steady(list: El<'_>, hold: bool) -> El<'_> {
    steady_in(list, LIST, hold)
}
/// The same for a list with another name.
pub fn steady_in<'a>(list: El<'a>, name: &'static str, hold: bool) -> El<'a> {
    El::new(Steady { list, name, hold })
}

/// The name of a piece inside a message.
pub fn piece(key: u64, n: usize) -> Id {
    Id::from(format!("message-{key}-{n}"))
}
/// Scrolls the list so that this message starts at the top of the view. It has
/// to be among those that are laid out.
pub fn reveal(key: u64) -> Task<Msg> {
    bring(name(key), ABOVE)
}
/// The same for a piece of it, with this much of what stands above.
pub fn reveal_piece(key: u64, n: usize, above: f32) -> Task<Msg> {
    bring(piece(key, n), above)
}
fn bring(id: Id, above: f32) -> Task<Msg> {
    struct Reveal(Id, Look, f32);
    impl Operation<Msg> for Reveal {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
            if !std::mem::take(&mut self.1.skip) {
                each(self)
            }
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            view: Rectangle,
            content: Rectangle,
            translation: Vector,
            state: &mut dyn Scrollable,
        ) {
            if id == Some(&Id::new(LIST)) {
                self.1.scrollable(id, view, content, translation, state)
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            let id = id.filter(|id| **id == self.0);
            self.1.container(id, bounds)
        }
        fn finish(&self) -> Outcome<Msg> {
            match self.1.messages.first() {
                Some((_, at)) => {
                    Outcome::Chain(Box::new(Start(LIST, at.y - self.1.origin - self.2)))
                }
                None => Outcome::None,
            }
        }
    }
    iced::advanced::widget::operate(Reveal(id, Look::default(), above))
}
/// Reads where these pieces of a message stand, counted from its top. Nothing is said when
/// the message is not laid out.
pub fn pieces(key: u64, numbers: Vec<usize>) -> Task<Vec<Placed>> {
    struct Places {
        message: Id,
        pieces: Vec<(usize, Id)>,
        top: Option<f32>,
        placed: Vec<Placed>,
    }
    impl Operation<Vec<Placed>> for Places {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Vec<Placed>>)) {
            if self.placed.len() < self.pieces.len() {
                each(self)
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            let Some(id) = id else { return };
            if *id == self.message {
                self.top = Some(bounds.y)
            } else if let (Some(top), Some((piece, _))) =
                (self.top, self.pieces.iter().find(|(_, one)| one == id))
            {
                self.placed.push(Placed {
                    piece: *piece,
                    top: bounds.y - top,
                    height: bounds.height,
                })
            }
        }
        fn finish(&self) -> Outcome<Vec<Placed>> {
            match self.top {
                Some(_) => Outcome::Some(self.placed.clone()),
                None => Outcome::None,
            }
        }
    }
    let named = |n| (n, piece(key, n));
    iced::advanced::widget::operate(Places {
        message: name(key),
        pieces: numbers.into_iter().map(named).collect(),
        top: None,
        placed: Vec::new(),
    })
}

/// Names a text, so that words in it can be brought into view.
pub fn marked(text: El<'_>) -> El<'_> {
    container(text).id(MARKED).into()
}
/// Brings words of a message into view, unless they are there already. `down`
/// says how far into the text that is `marked` they are. A message that does
/// not show the words is brought to the top.
pub fn lead_to(key: u64, down: f32) -> Task<Msg> {
    struct Lead {
        message: Id,
        down: f32,
        /// The view, how far it is scrolled, and the top of what it shows.
        view: Rectangle,
        moved: f32,
        origin: f32,
        top: Option<f32>,
        words: Option<f32>,
    }
    impl Operation<Msg> for Lead {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
            each(self)
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            view: Rectangle,
            content: Rectangle,
            translation: Vector,
            _: &mut dyn Scrollable,
        ) {
            if id == Some(&Id::new(LIST)) {
                (self.view, self.moved, self.origin) = (view, translation.y, content.y)
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&self.message) {
                self.top = Some(bounds.y)
            } else if id == Some(&Id::new(MARKED)) {
                self.words = Some(bounds.y + bounds.height * self.down)
            }
        }
        fn finish(&self) -> Outcome<Msg> {
            let height = self.view.height;
            let start = match (self.words, self.top) {
                (Some(words), _) => {
                    let y = words - self.origin;
                    let seen = y - self.moved;
                    if (EDGE..height - EDGE).contains(&seen) {
                        return Outcome::None;
                    }
                    y - height * 0.35
                }
                (None, Some(top)) => top - self.origin - ABOVE,
                (None, None) => return Outcome::None,
            };
            Outcome::Chain(Box::new(Start(LIST, start)))
        }
    }
    iced::advanced::widget::operate(Lead {
        message: name(key),
        down,
        view: Rectangle::default(),
        moved: 0.,
        origin: 0.,
        top: None,
        words: None,
    })
}

/// Reads where the messages are, without looking into them.
#[derive(Default)]
struct Look {
    /// Top of the content, and how far it is scrolled.
    origin: f32,
    moved: f32,
    messages: Vec<(Id, Rectangle)>,
    skip: bool,
}
impl Operation for Look {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        if !std::mem::take(&mut self.skip) {
            each(self)
        }
    }
    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        content: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.origin = content.y;
        self.moved = translation.y
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        self.skip = id.is_some();
        self.messages.extend(id.map(|id| (id.clone(), bounds)))
    }
}
/// Scrolls the list until its view starts here.
struct Start(&'static str, f32);
impl<T> Operation<T> for Start {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<T>)) {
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
        if id != Some(&Id::new(self.0)) {
            return;
        }
        let left = (content.height - view.height - self.1.max(0.)).max(0.);
        state.scroll_to(AbsoluteOffset {
            x: None,
            y: Some(left),
        })
    }
}

impl Steady<'_> {
    fn look(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer) -> Look {
        let mut look = Look::default();
        self.list
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, r, &mut look);
        look
    }
    /// Remembers what the reader sees at the top.
    fn note(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer) {
        let look = self.look(tree, layout, r);
        let from = look.origin + look.moved;
        let first = look
            .messages
            .into_iter()
            .find(|(_, at)| at.y + at.height > from + 1.);
        tree.state.downcast_mut::<Kept>().held = first.map(|(id, at)| Held {
            id,
            top: at.y - from,
        })
    }
}
impl Widget<Msg, Theme, Renderer> for Steady<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Kept>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Kept::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.list)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.list]);
    }
    fn size(&self) -> Size<Length> {
        self.list.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let node = self
            .list
            .as_widget_mut()
            .layout(&mut tree.children[0], r, limits);
        if !self.hold {
            return node;
        }
        let look = self.look(tree, Layout::new(&node), r);
        let start = tree
            .state
            .downcast_ref::<Kept>()
            .held
            .as_ref()
            .and_then(|held| {
                let (_, at) = look.messages.iter().find(|(id, _)| *id == held.id)?;
                Some(at.y - look.origin - held.top)
            });
        if let Some(start) = start.filter(|start| (start - look.moved).abs() > 0.5) {
            self.list.as_widget_mut().operate(
                &mut tree.children[0],
                Layout::new(&node),
                r,
                &mut Start(self.name, start),
            )
        }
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
        self.list
            .as_widget()
            .draw(&tree.children[0], r, theme, style, layout, cursor, viewport)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        self.list
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, r, op);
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
        let kept = tree.state.downcast_mut::<Kept>();
        let ends = kept.pulls(event, cursor, layout.bounds());
        // Such an event ends what the list does with the pointer and can begin nothing.
        let end = ends.then_some(Event::Touch(touch::Event::FingerLost {
            id: touch::Finger(u64::MAX),
            position: iced::Point::ORIGIN,
        }));
        for event in end.iter().chain([event]) {
            self.list.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                r,
                clipboard,
                shell,
                viewport,
            );
        }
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
        self.list
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        v: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        self.list
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, r, viewport, v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{App, Doc},
        testing::Window,
        worker::Output,
    };
    use iced::Point;
    use std::{
        collections::HashMap,
        time::{Duration, Instant},
    };

    /// Where every drawn message is in the window.
    fn places(w: &mut Window, a: &App) -> HashMap<u64, f32> {
        #[derive(Default)]
        struct Places {
            moved: f32,
            found: Vec<(Id, f32)>,
        }
        impl Operation for Places {
            fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
                each(self)
            }
            fn scrollable(
                &mut self,
                id: Option<&Id>,
                _: Rectangle,
                _: Rectangle,
                translation: Vector,
                _: &mut dyn Scrollable,
            ) {
                if id == Some(&Id::new("messages")) {
                    self.moved = translation.y
                }
            }
            fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
                self.found
                    .extend(id.map(|id| (id.clone(), bounds.y - self.moved)))
            }
        }
        let mut places = Places::default();
        w.operate(a, &mut places);
        let keys = a.current().docs.iter().map(|d| d.key);
        keys.filter_map(|key| {
            let (_, y) = places.found.iter().find(|(id, _)| *id == name(key))?;
            Some((key, *y))
        })
        .collect()
    }
    /// A chat whose running answer has this many paragraphs, scrolled up.
    fn reading(paragraphs: usize, up: f32) -> (App, Window) {
        let (mut a, _) = App::new();
        a.prefs.clock = false;
        let t = a.tab();
        t.chat.cwd = "/proje".into();
        for n in 0..14 {
            t.add_doc(Doc::new(n % 2 == 0, format!("{n}. mesaj\n\nikinci satır")))
        }
        t.turn = 1;
        t.busy = true;
        t.begin_attempt("Soru".into(), None);
        t.apply_output(Output::Delta(LINE.repeat(paragraphs)));
        let mut w = Window::new();
        w.operate(&a, &mut Look::default());
        w.settle(&mut a);
        assert!(a.current().follow);
        w.wheel(&mut a, up);
        assert!(!a.current().follow, "{}", a.current().scroll);
        (a, w)
    }
    const LINE: &str = "Bir satır daha geldi.\n\n";

    #[test]
    fn what_is_read_stays_where_it_is_while_the_answer_grows() {
        // The answer fills the view, shows under older messages, or is not
        // in view at all.
        for (paragraphs, up) in [(40, 330.), (3, 90.), (1, 420.)] {
            let (mut a, mut w) = reading(paragraphs, up);
            let (before, left) = (places(&mut w, &a), a.current().scroll);
            for _ in 0..6 {
                a.tab().apply_output(Output::Delta(LINE.repeat(3)));
                // Already in the frame that shows the new text.
                for (key, y) in places(&mut w, &a) {
                    let was = before.get(&key).copied().unwrap_or(y);
                    assert!((was - y).abs() <= 1., "{paragraphs}: {was} {y}");
                }
                w.settle(&mut a);
                assert!(!a.current().follow);
            }
            // The app knows how far the end has moved away, unless the answer
            // was too far to be drawn.
            let grown = a.current().scroll - left;
            assert!((grown > 18. * 25.) != (up > 400.), "{paragraphs}: {grown}");
        }
    }

    /// Frames that come one after the other, with the time between them.
    fn frames(w: &mut Window, a: &mut App, at: Point, begun: Instant, from: u64) {
        for n in from..from + 10 {
            let now = begun + Duration::from_millis(16 * n);
            let event = Event::Window(window::Event::RedrawRequested(now));
            for msg in w.send(a, &event, mouse::Cursor::Available(at)) {
                let _ = a.update(msg);
            }
        }
    }
    fn mouse(w: &mut Window, a: &mut App, event: mouse::Event, at: Point) {
        for msg in w.send(a, &Event::Mouse(event), mouse::Cursor::Available(at)) {
            let _ = a.update(msg);
        }
    }

    #[test]
    fn the_middle_button_pulls_the_list_until_it_is_let_go() {
        use mouse::{Button, Event::*};
        let begun = Instant::now();
        let at = Point::new(700., 400.);
        let to = at + Vector::new(0., -150.);
        // It is let go on the list, outside of the window, and behind a dialog that opened by
        // itself.
        for case in ["list", "outside", "dialog"] {
            let (mut a, mut w) = reading(40, 90.);
            mouse(&mut w, &mut a, ButtonPressed(Button::Middle), at);
            let before = a.current().scroll;
            mouse(&mut w, &mut a, CursorMoved { position: to }, to);
            frames(&mut w, &mut a, to, begun, 0);
            let pulled = a.current().scroll - before;
            assert!(pulled > 100., "{case}: it goes up: {pulled}");
            let away = Point::new(700., -40.);
            let there = if case == "outside" { away } else { to };
            a.projects = case == "dialog";
            mouse(&mut w, &mut a, ButtonReleased(Button::Middle), there);
            a.projects = false;
            let before = a.current().scroll;
            mouse(&mut w, &mut a, CursorMoved { position: to }, to);
            frames(&mut w, &mut a, to, begun, 20);
            assert_eq!(a.current().scroll, before, "{case}");
        }
    }

    #[test]
    fn a_click_of_the_middle_button_scrolls_until_the_next_one() {
        use mouse::{Button, Event::*};
        let begun = Instant::now();
        let at = Point::new(700., 400.);
        let to = at + Vector::new(0., -120.);
        for case in ["middle", "left", "dialog"] {
            let (mut a, mut w) = reading(40, 90.);
            mouse(&mut w, &mut a, ButtonPressed(Button::Middle), at);
            // A hand is never quite still.
            let near = at + Vector::new(3., -4.);
            mouse(&mut w, &mut a, CursorMoved { position: near }, near);
            mouse(&mut w, &mut a, ButtonReleased(Button::Middle), near);
            let before = a.current().scroll;
            mouse(&mut w, &mut a, CursorMoved { position: to }, to);
            frames(&mut w, &mut a, to, begun, 0);
            let pulled = a.current().scroll - before;
            assert!(pulled > 100., "{case}: no button is held: {pulled}");
            match case {
                "middle" => {
                    mouse(&mut w, &mut a, ButtonPressed(Button::Middle), to);
                    mouse(&mut w, &mut a, ButtonReleased(Button::Middle), to)
                }
                "left" => mouse(&mut w, &mut a, ButtonPressed(Button::Left), to),
                _ => {
                    a.projects = true;
                    frames(&mut w, &mut a, to, begun, 10);
                    a.projects = false
                }
            }
            let before = a.current().scroll;
            mouse(&mut w, &mut a, CursorMoved { position: at }, at);
            mouse(&mut w, &mut a, CursorMoved { position: to }, to);
            frames(&mut w, &mut a, to, begun, 30);
            assert_eq!(a.current().scroll, before, "{case}");
        }
    }

    #[test]
    fn only_a_pull_ends_and_only_once() {
        use mouse::{Button, Event::*};
        let at = Point::new(50., 50.);
        let view = Rectangle::new(Point::ORIGIN, Size::new(100., 100.));
        let mut kept = Kept::default();
        let mut hears = |event: Event| kept.pulls(&event, mouse::Cursor::Available(at), view);
        let away = || Event::Window(window::Event::Unfocused);
        let middle = |down: bool| match down {
            true => Event::Mouse(ButtonPressed(Button::Middle)),
            false => Event::Mouse(ButtonReleased(Button::Middle)),
        };
        let far = || {
            Event::Mouse(CursorMoved {
                position: Point::new(50., 90.),
            })
        };
        assert!(!hears(away()) && !hears(middle(false)));
        assert!(!hears(middle(true)) && hears(away()) && !hears(middle(false)));
        assert!(!hears(middle(true)) && !hears(far()) && hears(middle(false)));
        assert!(!hears(middle(false)));
        // A click goes on until the window is left, or the list ends it by itself.
        assert!(!hears(middle(true)) && !hears(middle(false)) && !hears(far()) && hears(away()));
        assert!(!hears(middle(true)) && !hears(Event::Mouse(ButtonPressed(Button::Left))));
        assert!(!hears(middle(false)));
        // Beside the list nothing begins.
        let mut kept = Kept::default();
        let beside = mouse::Cursor::Available(Point::new(500., 50.));
        assert!(!kept.pulls(&middle(true), beside, view) && kept.pull.is_none());
    }

    #[test]
    fn a_followed_answer_stays_at_its_end() {
        let (mut a, mut w) = reading(3, 90.);
        w.wheel(&mut a, -10_000.);
        assert!(a.current().follow);
        let last = a.current().docs.last().unwrap().key;
        let top = places(&mut w, &a)[&last];
        a.tab().apply_output(Output::Delta(LINE.repeat(4)));
        w.settle(&mut a);
        assert!(places(&mut w, &a)[&last] < top - 60.);
        assert!(a.current().follow);
    }

    #[test]
    fn a_message_out_of_view_is_measured_as_soon_as_it_is_drawn() {
        let (mut a, _) = App::new();
        let t = a.tab();
        for n in 0..20 {
            t.add_doc(Doc::new(n % 2 == 0, format!("{n}. mesaj")))
        }
        // Its estimate counts lines the page of a long block does not show.
        let code = "satır\n".repeat(900);
        t.add_doc(Doc::new(false, format!("```\n{code}```")));
        let mut w = Window::new();
        w.operate(&a, &mut Look::default());
        // Up to the first message before a frame was drawn.
        w.operate(
            &a,
            &mut iced::advanced::widget::operation::scrollable::snap_to::<()>(
                Id::new("messages"),
                iced::widget::scrollable::RelativeOffset {
                    x: None,
                    y: Some(1.),
                },
            ),
        );
        w.settle(&mut a);
        let first = a.current().docs[0].key;
        let shown = places(&mut w, &a);
        assert!(shown.get(&first).is_some_and(|y| *y < 200.), "{shown:?}");
    }
    #[test]
    fn a_message_is_brought_to_the_top_of_the_view() {
        let (mut a, _) = App::new();
        for n in 0..40 {
            let text = format!("{n}. mesaj\n\n").repeat(1 + n % 5);
            a.tab().add_doc(Doc::new(n % 2 == 0, text))
        }
        let mut w = Window::new();
        w.operate(&a, &mut Look::default());
        w.settle(&mut a);
        // The tasks the app returns are carried out by hand.
        let key = a.current().docs[17].key;
        let _ = a.tab().show(17);
        let mut found = Look::default();
        w.operate(&a, &mut Only(&mut found, name(key)));
        let (_, at) = found
            .messages
            .first()
            .expect("drawn before it is scrolled to");
        w.operate::<()>(&a, &mut Start(LIST, at.y - found.origin - ABOVE));
        w.settle(&mut a);
        let y = places(&mut w, &a)[&key];
        let list = crate::header::HEADER_H;
        assert!((y - list - ABOVE).abs() <= 1., "{y}");
        assert!(!a.current().follow);
        // A message that is not there changes nothing.
        let _ = a.tab().show(99);
    }
    /// Reads one message of the list.
    struct Only<'a>(&'a mut Look, Id);
    impl Operation for Only<'_> {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
            each(self)
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            view: Rectangle,
            content: Rectangle,
            translation: Vector,
            state: &mut dyn Scrollable,
        ) {
            if id == Some(&Id::new(LIST)) {
                self.0.scrollable(id, view, content, translation, state)
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&self.1) {
                self.0.container(id, bounds)
            }
        }
    }
}
