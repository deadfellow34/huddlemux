//! The lower edge of something that scrolls, as long as there is more below it: the
//! last lines fade out, and a button leads on.
use crate::{app::Msg, view::El};
use iced::{
    Background, Color, Degrees, Event, Length, Rectangle, Renderer, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{
            Id, Operation, Tree, operate,
            operation::{Focusable, Outcome, Scrollable, scrollable},
            tree,
        },
    },
    gradient::Linear,
};

/// Height of the fading edge.
const EDGE: f32 = 24.;
const FOOTER_EDGE: f32 = 9.;
/// Keep at least two lines of the list readable above the page-down button.
const MIN_LIST: f32 = 48.;
const BUTTON_GAP: f32 = 6.;

/// The part of the content in view, and how much of it lies above and below.
#[derive(Default, Clone, Copy)]
struct Cut {
    view: Rectangle,
    content_height: f32,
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
/// `list` scrolls and stands on `tone`. `more` stands below it while there is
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

/// Follow Tab and Shift+Tab only. Wheel scrolling must not snap back to focus.
pub(crate) fn show_focus() -> Task<Msg> {
    operate(ShowFocus::default()).discard()
}

#[derive(Default)]
struct ShowFocus {
    target: Option<Id>,
    entering: Option<(Id, Rectangle)>,
    body: Option<(Id, Rectangle)>,
    delta: f32,
}
impl Operation for ShowFocus {
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        view: Rectangle,
        _: Rectangle,
        moved: Vector,
        _: &mut dyn Scrollable,
    ) {
        use crate::preferences::{INDEX, PINNED, PREFERENCES, USAGE};
        let lists = [
            crate::dialog::BODY,
            crate::navigation::MENU_LIST,
            INDEX,
            PINNED,
            PREFERENCES,
            USAGE,
        ];
        if let Some(id) = id.filter(|id| lists.into_iter().any(|name| **id == Id::new(name))) {
            self.entering = Some((id.clone(), view + moved));
        }
    }
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        // The fixed search field, page-down button and footer are outside the body.
        let outer = self.body.clone();
        if let Some(list) = self.entering.take() {
            self.body = Some(list);
        }
        each(self);
        self.body = outer;
    }
    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if let Some((id, view)) = &self.body
            && state.is_focused()
        {
            self.target = Some(id.clone());
            let room = (view.height - bounds.height).max(0.);
            let margin = (room * 0.5).min(18.);
            let top = bounds.y - view.y;
            if top < 0. {
                self.delta = top - margin;
            } else if top > room - FOOTER_EDGE.min(margin) {
                self.delta = top - room + margin;
            }
        }
    }
    fn finish(&self) -> Outcome<()> {
        if self.delta == 0. {
            return Outcome::None;
        }
        let by = scrollable::AbsoluteOffset {
            x: 0.,
            y: self.delta,
        };
        Outcome::Chain(Box::new(scrollable::scroll_by(
            self.target
                .clone()
                .unwrap_or_else(|| Id::new(crate::dialog::BODY)),
            by,
        )))
    }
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
            content_height: content.height,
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
        let button = self.more.as_mut().map(|more| {
            more.as_widget_mut()
                .layout(&mut tree.children[1], r, &limits.loose())
        });
        // Compare the whole content with the full viewport, regardless of scroll
        // offset. Reaching the end hides the button without moving the last row.
        let footer = |tree: &Tree| {
            button.as_ref().is_some_and(|b| {
                limits.max().height >= MIN_LIST + BUTTON_GAP + b.size().height
                    && Self::state_of(tree).content_height > limits.max().height + 1.
            })
        };
        let layout_list = |this: &mut Self, tree: &mut Tree, reserve: bool| {
            let gap = button
                .as_ref()
                .filter(|_| reserve)
                .map_or(0., |b| b.size().height + BUTTON_GAP);
            let list = this.list.as_widget_mut().layout(
                &mut tree.children[0],
                r,
                &limits.shrink(Size::new(0., gap)),
            );
            this.note(tree, Layout::new(&list), r);
            list
        };
        // Use the last measurement so only transitions need a second pass.
        let had = footer(tree);
        let mut list = layout_list(self, tree, had);
        let needs = footer(tree);
        if had != needs {
            list = layout_list(self, tree, needs);
        }
        let mut size = list.size();
        let Some(button) = button.filter(|_| needs) else {
            return layout::Node::with_children(size, vec![list]);
        };
        let own = button.size();
        size.width = size.width.max(own.width);
        let at = [(size.width - own.width) / 2., size.height + BUTTON_GAP];
        size.height += own.height + BUTTON_GAP;
        layout::Node::with_children(size, vec![list, button.move_to(at)])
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
        let list = self.list.as_widget();
        list.draw(state, r, theme, style, place, cursor, viewport);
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
        let height = if self.more.is_some() {
            FOOTER_EDGE
        } else {
            EDGE
        }
        .min(at.height);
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
            && let Some(seen) = layout.bounds().intersection(viewport)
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

#[test]
fn tab_and_shift_tab_reveal_tool_actions_without_moving_the_toolbar() {
    use crate::{app::App, testing::Window};

    let size = Size::new(560., 530.);
    let mut app = App::new().0;
    app.tab().chat.cwd = std::env::temp_dir().join("tool-focus");
    let _ = app.update(Msg::Size(size));
    // A command suggestion behind the dialog must not consume Tab.
    app.tab().draft = iced::widget::text_editor::Content::with_text("/ti");
    assert!(app.chosen().is_some());
    let _ = app.suite_act(crate::suite::Act::Open(crate::suite::DialogKind::Hub));
    let mut window = Window::of(size);
    let first = |w: &mut Window, a: &App| w.spot(a, "Gelen kutusu").unwrap().y;
    let start = first(&mut window, &app);
    let toolbar = window.spot(&app, "Düzenle").unwrap();
    let step = |w: &mut Window, app: &mut App, back| {
        let task = app.update(Msg::NextFocus(back));
        w.carry(app, task);
    };
    for _ in 0..20 {
        step(&mut window, &mut app, false);
    }
    let down = first(&mut window, &app);
    assert!(down < start - 50.);
    assert_eq!(window.spot(&app, "Düzenle"), Some(toolbar));
    for _ in 0..14 {
        step(&mut window, &mut app, true);
    }
    assert!(first(&mut window, &app) > down + 50.);
    assert_eq!(window.spot(&app, "Düzenle"), Some(toolbar));
    assert_eq!(app.current().draft.text(), "/ti");
}

#[test]
fn overflow_button_has_its_own_row_and_yields_to_short_or_tiny_lists() {
    use crate::{kit, testing::renderer, theme::Ink};

    let r = renderer();
    let c = Ink::new(false);
    let body = iced::widget::space().width(Length::Fill).height(210);
    let mut el = kit::more_below(kit::scroll(body), "test-list", 0., c.layer, c);
    let mut tree = Tree::new(&el);
    let mut at = |height| {
        let limits = layout::Limits::new(Size::ZERO, Size::new(320., height));
        el.as_widget_mut().layout(&mut tree, &r, &limits)
    };
    for height in [140., 140., 210., 200., 50., 240.] {
        let node = at(height);
        let list = node.children()[0].bounds();
        assert!((node.size().height - height.min(210.)).abs() < 0.01);
        if (100.0..210.0).contains(&height) {
            let more = node.children()[1].bounds();
            assert!(more.y >= list.y + list.height + BUTTON_GAP);
            assert!(more.y + more.height <= node.size().height + 0.01);
        } else {
            assert_eq!(node.children().len(), 1);
            assert_eq!(list.height, node.size().height);
        }
    }
}
