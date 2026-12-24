//! The messages of a chat. Notices which words are marked in them, copies them in
//! one piece, and holds the bar beside them.
use super::{
    Act,
    part::{Catch, Drag, Found, let_go, pressed},
};
use crate::{app::Msg, prose::JOINER, view::El};
use iced::{
    Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, clipboard, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    keyboard::{
        self, Key, Modifiers,
        key::{Code, Named, Physical},
    },
    widget::{Column, space},
    window,
};
use std::{rc::Rc, sync::Arc};

/// Takes the marked words into the message.
pub(super) const KEYS: &str = "Mod Shift E";
/// Air between the bar and the line under the pointer, and to the edge.
const GAP: f32 = 18.;
const EDGE: f32 = 8.;

struct Hold<'a> {
    list: El<'a>,
    /// Names of the messages in the list.
    keys: Vec<u64>,
    /// Room without anything while no bar is shown.
    bar: El<'a>,
    shown: bool,
    tab: u64,
    drag: Rc<Drag>,
}
struct State {
    keys: Vec<u64>,
    tab: u64,
    modifiers: Modifiers,
    words: Option<Arc<str>>,
    /// They are in more than one text.
    many: bool,
    /// Where the button went down and where it was let go, and the first text
    /// with marks at that time.
    from: Point,
    to: Point,
    first: Option<Point>,
}
/// Messages with their names, and the bar for the words that are marked in them.
pub(crate) fn hold<'a>(
    list: Vec<(u64, El<'a>)>,
    bar: Option<El<'a>>,
    tab: u64,
    drag: &Rc<Drag>,
) -> El<'a> {
    let (keys, list): (Vec<_>, Vec<_>) = list.into_iter().unzip();
    El::new(Hold {
        list: Column::with_children(list).width(Length::Fill).into(),
        keys,
        shown: bar.is_some(),
        bar: bar.unwrap_or_else(|| space().into()),
        tab,
        drag: drag.clone(),
    })
}

fn key(event: &Event) -> Option<(&Key, Modifiers)> {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            Some((key, *modifiers))
        }
        _ => None,
    }
}
fn letter(event: &Event, letter: &str) -> Option<Modifiers> {
    let (key, modifiers) = key(event)?;
    let same = matches!(key, Key::Character(c) if c.eq_ignore_ascii_case(letter));
    (same && modifiers.command()).then_some(modifiers)
}
/// Whether marked words are asked for.
pub(super) fn copies(event: &Event) -> bool {
    letter(event, "c").is_some()
}
fn copy() -> Event {
    let key = Key::Character("c".into());
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: Physical::Code(Code::KeyC),
        location: keyboard::Location::Standard,
        modifiers: Modifiers::COMMAND,
        text: None,
        repeat: false,
    })
}
/// Moves the end of the marks, which each text would do on its own.
fn stretches(event: &Event) -> bool {
    let arrow = |key: &Key| {
        use Named::*;
        let ends = [ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Home, End];
        matches!(key, Key::Named(key) if ends.contains(key))
    };
    letter(event, "a").is_some()
        || key(event).is_some_and(|(key, modifiers)| modifiers.shift() && arrow(key))
}
/// Marked words of several texts as one: cells of a row stay beside each other, and
/// paragraphs apart.
fn joined(parts: &[Found]) -> String {
    let mut all = String::new();
    let mut last: Option<&Found> = None;
    for part in parts {
        let gap = last.map(|last| {
            let end = last.bounds.y + last.bounds.height;
            match (last.cell && part.cell, part.bounds.y - end) {
                (true, gap) if gap < 0. => "\t",
                (true, _) => "\n",
                (false, gap) if gap < 9. => "\n",
                (false, _) => "\n\n",
            }
        });
        all.push_str(gap.unwrap_or_default());
        all.push_str(part.words.trim_end_matches('\n'));
        last = Some(part)
    }
    all
}

impl Hold<'_> {
    /// Asks every text for its marked words, and tells where the first ones are.
    fn gather(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        viewport: &Rectangle,
    ) -> Option<String> {
        self.drag.take();
        let state = tree.state.downcast_mut::<State>();
        let changed = |to| Event::Keyboard(keyboard::Event::ModifiersChanged(to));
        // The texts look at the keys that are held, not at those of the event.
        let events = [
            changed(Modifiers::COMMAND),
            copy(),
            changed(state.modifiers),
        ];
        let (mut loose, mut unheard) = (Catch::default(), Vec::new());
        for event in events {
            let list = self.list.as_widget_mut();
            let (tree, mut quiet) = (&mut tree.children[0], Shell::new(&mut unheard));
            list.update(
                tree, &event, layout, cursor, r, &mut loose, &mut quiet, viewport,
            )
        }
        let parts = self.drag.take();
        let first = parts.first().map(|part| part.bounds.position());
        if let Some((old, new)) = state.first.zip(first) {
            // Messages above may have come, gone or grown.
            (state.from, state.to) = (state.from + (new - old), state.to + (new - old))
        }
        (state.first, state.many) = (first, parts.len() > 1);
        let words = match parts.is_empty() {
            true => loose.0?,
            false => joined(&parts),
        };
        Some(words.replace(JOINER, "")).filter(|words| !words.trim().is_empty())
    }
}
impl Widget<Msg, Theme, Renderer> for Hold<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State {
            keys: self.keys.clone(),
            tab: self.tab,
            modifiers: Modifiers::default(),
            words: None,
            many: false,
            from: Point::ORIGIN,
            to: Point::ORIGIN,
            first: None,
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.list), Tree::new(&self.bar)]
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.tab != self.tab {
            *tree = Tree {
                tag: self.tag(),
                state: self.state(),
                children: self.children(),
            };
            return;
        }
        // Only the messages near the view are in the list. Each keeps its marks when
        // others come and go.
        if state.keys != self.keys {
            let mut old: Vec<_> = std::mem::take(&mut tree.children[0].children)
                .into_iter()
                .map(Some)
                .collect();
            let known = |key| state.keys.iter().position(|old| old == key);
            let keep = |key| old.get_mut(known(key)?)?.take();
            let kept = self.keys.iter().map(keep);
            tree.children[0].children = kept.map(|old| old.unwrap_or_else(Tree::empty)).collect();
            state.keys.clone_from(&self.keys)
        }
        tree.diff_children(&[&self.list, &self.bar]);
    }
    fn size(&self) -> Size<Length> {
        self.list.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.list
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
        let list = self.list.as_widget();
        list.draw(&tree.children[0], r, theme, style, layout, cursor, viewport)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        #[cfg(feature = "visual-test")]
        super::scenes::act(self, tree, layout, r, op);
        let list = self.list.as_widget_mut();
        list.operate(&mut tree.children[0], layout, r, op)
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
        if copies(event)
            && let Some(words) = self.gather(tree, layout, cursor, r, viewport)
        {
            clipboard.write(clipboard::Kind::Standard, words);
            return shell.capture_event();
        }
        let state = tree.state.downcast_mut::<State>();
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.modifiers = *modifiers
        }
        if self.shown && letter(event, "e").is_some_and(|held| held.shift() && !held.alt()) {
            shell.publish(Act::Add.into());
            return shell.capture_event();
        }
        if state.many && stretches(event) {
            return shell.capture_event();
        }
        if pressed(event) {
            self.drag.end();
            state.from = cursor.position().unwrap_or(state.from);
            state.first = None
        }
        let list = self.list.as_widget_mut();
        let inner = &mut tree.children[0];
        list.update(inner, event, layout, cursor, r, clipboard, shell, viewport);

        let marked = state.words.is_some();
        let frame = matches!(event, Event::Window(window::Event::RedrawRequested(_)));
        let ends = let_go(event);
        if ends {
            self.drag.end();
            state.to = cursor.land().position().unwrap_or(state.to)
        }
        // A press takes the old marks away; the bar waits until the button is up.
        let words = match () {
            _ if pressed(event) => None,
            _ if ends || (frame || key(event).is_some()) && (marked || self.shown) => {
                self.gather(tree, layout, cursor, r, viewport)
            }
            _ => return,
        };
        let state = tree.state.downcast_mut::<State>();
        if state.words.as_deref() != words.as_deref() || words.is_none() && self.shown {
            state.words = words.map(Arc::from);
            shell.publish(Act::Marked(self.tab, state.words.clone()).into())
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
        let state = tree.state.downcast_ref::<State>();
        let (from, to) = (state.from + moved, state.to + moved);
        let [list, bar] = &mut tree.children[..] else {
            return None;
        };
        let inner = self.list.as_widget_mut();
        let inner = inner.overlay(list, layout, r, viewport, moved);
        // It leaves the window with the words.
        let seen =
            from.y.max(to.y) >= viewport.y && from.y.min(to.y) <= viewport.y + viewport.height;
        let float = (self.shown && state.words.is_some() && seen).then(|| {
            let float = Float {
                bar: &mut self.bar,
                tree: bar,
                view: *viewport,
                from,
                to,
            };
            overlay::Element::new(Box::new(float))
        });
        let all: Vec<_> = inner.into_iter().chain(float).collect();
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }
}

/// The bar over the page.
struct Float<'a, 'b> {
    bar: &'b mut El<'a>,
    tree: &'b mut Tree,
    view: Rectangle,
    from: Point,
    to: Point,
}
/// Over the marked words, or under them when they begin at the top of the view.
fn stand(bar: Size, view: Rectangle, from: Point, to: Point) -> Point {
    let above = from.y.min(to.y) - GAP - bar.height;
    let below = from.y.max(to.y) + GAP;
    let (first, last) = (view.y + EDGE, view.y + view.height - EDGE - bar.height);
    let y = match above {
        y if y >= first => y,
        _ if below <= last => below,
        _ => first,
    };
    let x = to.x - bar.width / 2.;
    let right = view.x + view.width - EDGE - bar.width;
    Point::new(x.min(right).max(view.x + EDGE), y.min(last).max(view.y))
}
impl overlay::Overlay<Msg, Theme, Renderer> for Float<'_, '_> {
    fn layout(&mut self, r: &Renderer, window: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, window);
        let node = self.bar.as_widget_mut().layout(self.tree, r, &limits);
        let at = stand(node.size(), self.view, self.from, self.to);
        node.move_to(at)
    }
    fn draw(
        &self,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let (bar, view) = (self.bar.as_widget(), Rectangle::with_size(Size::INFINITE));
        bar.draw(self.tree, r, theme, style, layout, cursor, &view)
    }
    fn operate(&mut self, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.bar.as_widget_mut().operate(self.tree, layout, r, op)
    }
    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
    ) {
        let (bar, view) = (self.bar.as_widget_mut(), layout.bounds());
        bar.update(self.tree, event, layout, cursor, r, clipboard, shell, &view);
        // A press beside the words of the bar would take the marks away.
        if pressed(event) && cursor.is_over(view) {
            shell.capture_event()
        }
    }
    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
    ) -> mouse::Interaction {
        let (bar, view) = (self.bar.as_widget(), layout.bounds());
        let inner = bar.mouse_interaction(self.tree, layout, cursor, &view, r);
        match cursor.is_over(view) {
            true => inner.max(mouse::Interaction::Idle),
            false => inner,
        }
    }
    fn overlay<'c>(
        &'c mut self,
        layout: Layout<'c>,
        r: &Renderer,
    ) -> Option<overlay::Element<'c, Msg, Theme, Renderer>> {
        let view = Rectangle::with_size(Size::INFINITE);
        let bar = self.bar.as_widget_mut();
        bar.overlay(self.tree, layout, r, &view, Vector::ZERO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_stands_beside_the_words_and_in_the_view() {
        let view = Rectangle::new(Point::new(200., 50.), Size::new(600., 500.));
        let bar = Size::new(300., 34.);
        let stand = |from: (f32, f32), to: (f32, f32)| {
            let at = stand(bar, view, from.into(), to.into());
            (at.x, at.y)
        };
        assert_eq!(stand((400., 300.), (500., 340.)), (350., 248.));
        assert_eq!(stand((500., 340.), (400., 300.)), (250., 248.));
        // Neither past a side nor over the header.
        assert_eq!(stand((210., 300.), (210., 300.)), (208., 248.));
        assert_eq!(stand((790., 300.), (795., 300.)), (492., 248.));
        assert_eq!(stand((400., 60.), (500., 90.)), (350., 108.));
        // Everything in view is marked.
        assert_eq!(stand((400., 60.), (500., 540.)), (350., 58.));
    }
    #[test]
    fn texts_are_copied_in_one_piece() {
        let part = |cell, x: f32, y: f32, words: &str| Found {
            bounds: Rectangle::new(Point::new(x, y), Size::new(100., 20.)),
            cell,
            words: words.into(),
        };
        let page = [
            part(false, 0., 0., "Başlık"),
            part(false, 0., 32., "bir"),
            part(false, 0., 57., "iki\n"),
            part(true, 0., 100., "a"),
            part(true, 120., 100., "b"),
            part(true, 0., 144., "c"),
        ];
        assert_eq!(joined(&page), "Başlık\n\nbir\niki\n\na\tb\nc");
    }
}
