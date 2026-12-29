//! The screen of a terminal in the window. What is typed goes straight to the program. While
//! something changes the screen looks for itself, after that the app says when to look.
use super::{
    colors::Colors,
    glyphs::{Face, Shapes},
    hands::{self, Desk, Hands, Place},
    live::{Live, Size as Grid},
    paint::{Canvas, Caret},
};
use crate::{app::Msg, theme::Ink, view::El};
use alacritty_terminal::{
    index::{Column, Point as Cell},
    term::{TermMode, point_to_viewport},
};
use iced::{
    Element, Event, Length, Pixels, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, InputMethod, Layout, Renderer as _, Shell, Widget,
        input_method::{self, Preedit, Purpose},
        layout, mouse, renderer,
        text::{self, Renderer as _},
        widget::{Id, Operation, Tree, operation::Focusable, tree},
    },
    alignment::Vertical,
    window,
};
use std::{
    cell::RefCell,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) const SCREEN: &str = "terminal-screen";
/// The empty strip around the text.
const PAD: Point = Point::new(12., 8.);
/// The screen looks for itself so often, and so long after the last change.
const FRAME: Duration = Duration::from_millis(16);
const CALM: Duration = Duration::from_millis(300);
/// While an edge is dragged the program hears of a new size only so often.
const SIZES: Duration = Duration::from_millis(80);
const BLINK: Duration = Duration::from_millis(530);
/// Then it stops, so that a window that nobody uses rests.
const TIRED: Duration = Duration::from_secs(20);

pub(super) struct Glass {
    pub live: Arc<Live>,
    pub size: f32,
    pub c: Ink,
}
impl From<Glass> for El<'_> {
    fn from(glass: Glass) -> Self {
        Element::new(glass)
    }
}
struct State {
    live: Arc<Live>,
    focus: bool,
    /// The window has the keyboard.
    window: bool,
    /// The program believes that it has it.
    told: bool,
    hands: Hands,
    news: u64,
    changed: Option<Instant>,
    /// Since when the caret stands still.
    typed: Option<Instant>,
    lit: bool,
    sized: Option<((u16, u16), Instant)>,
    preedit: Option<Preedit>,
    shapes: RefCell<Shapes>,
}
impl State {
    fn new(live: Arc<Live>) -> Self {
        Self {
            live,
            focus: false,
            window: true,
            told: false,
            hands: Hands::default(),
            news: 0,
            changed: None,
            typed: None,
            lit: true,
            sized: None,
            preedit: None,
            shapes: RefCell::default(),
        }
    }
    fn active(&self) -> bool {
        self.focus && self.window
    }
    fn caret(&self) -> Caret {
        match () {
            () if self.live.over() || !self.lit => Caret::None,
            () if self.active() => Caret::Full,
            () => Caret::Hollow,
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        // From now on somebody has to be told.
        self.live.watch(false)
    }
}
impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focus
    }
    fn focus(&mut self) {
        self.focus = true;
        self.typed = None
    }
    fn unfocus(&mut self) {
        self.focus = false;
        self.preedit = None
    }
}

impl Glass {
    fn place(&self, bounds: Rectangle) -> Place {
        let face = Face::of(self.size);
        let count = |room: f32, one: f32| ((room.max(0.) / one) as usize).clamp(1, 1000);
        Place {
            bounds,
            corner: Point::new(bounds.x + PAD.x, bounds.y + PAD.y),
            face,
            columns: count(bounds.width - 2. * PAD.x, face.cell.width).max(2),
            rows: count(bounds.height - 2. * PAD.y, face.cell.height),
        }
    }
    /// The program hears of the size, but not of each on the way to another one.
    fn sizes(&self, state: &mut State, place: Place, now: Instant, shell: &mut Shell<'_, Msg>) {
        let size = (place.columns as u16, place.rows as u16);
        let last = state.sized;
        if last.is_some_and(|(last, _)| last == size) {
            return;
        }
        if let Some((_, at)) = last
            && now.saturating_duration_since(at) < SIZES
        {
            return shell.request_redraw_at(at + SIZES);
        }
        state.sized = Some((size, now));
        let cell = place.face.cell;
        let cell = (cell.width.round() as u16, cell.height.round() as u16);
        self.live.resize(Grid::new(size.0, size.1, cell));
    }
    /// Looks whether something is new, and when to look again.
    fn looks(&self, state: &mut State, now: Instant, shell: &mut Shell<'_, Msg>) {
        let new = |state: &mut State| {
            let news = self.live.news();
            let new = std::mem::replace(&mut state.news, news) != news;
            if new {
                state.changed = Some(now)
            }
            new
        };
        new(state);
        let calm = |at: Instant| now.saturating_duration_since(at) >= CALM;
        if state.changed.is_none_or(calm) {
            self.live.watch(false);
            // It may have written while nobody was to be told yet.
            if !new(state) {
                return;
            }
        }
        self.live.watch(true);
        shell.request_redraw_at(now + FRAME)
    }
    fn blinks(&self, state: &mut State, now: Instant, shell: &mut Shell<'_, Msg>) {
        let since = now.saturating_duration_since(*state.typed.get_or_insert(now));
        let blinks = state.active() && self.live.term().cursor_style().blinking;
        if !blinks || since >= TIRED {
            state.lit = true;
            return;
        }
        let turns = (since.as_millis() / BLINK.as_millis()) as u32;
        state.lit = turns.is_multiple_of(2);
        shell.request_redraw_at(now + (BLINK * (turns + 1)).saturating_sub(since))
    }
    /// Some programs want to know whether anybody looks at them.
    fn tells_focus(&self, state: &mut State) {
        let active = state.active();
        if std::mem::replace(&mut state.told, active) != active
            && self.live.mode().contains(TermMode::FOCUS_IN_OUT)
        {
            let sign: &[u8] = if active { b"\x1b[I" } else { b"\x1b[O" };
            self.live.answer(sign.to_vec())
        }
    }
    /// Where the caret stands in the window.
    fn caret_at(&self, place: Place) -> Rectangle {
        let term = self.live.term();
        let at = term.grid().cursor.point;
        let at = point_to_viewport(term.grid().display_offset(), at);
        let Cell { line, column } = at.unwrap_or(Cell::new(0, Column(0)));
        let cell = place.face.cell;
        let x = place.corner.x + column.0.min(place.columns) as f32 * cell.width;
        let y = place.corner.y + line.min(place.rows) as f32 * cell.height;
        Rectangle::new(Point::new(x, y), cell)
    }
    fn frame(
        &self,
        state: &mut State,
        place: Place,
        cursor: mouse::Cursor,
        now: Instant,
        desk: &mut Desk,
    ) {
        self.live.paint(Colors::of(self.c));
        self.sizes(state, place, now, desk.shell);
        self.looks(state, now, desk.shell);
        self.blinks(state, now, desk.shell);
        self.tells_focus(state);
        state.hands.crawl(desk, cursor.position(), now);
        if state.active() {
            desk.shell.request_input_method(&InputMethod::Enabled {
                cursor: self.caret_at(place),
                purpose: Purpose::Terminal,
                preedit: state.preedit.as_ref().map(Preedit::as_ref),
            })
        }
    }
    fn hears(state: &mut State, desk: &mut Desk, event: &input_method::Event) {
        match event {
            input_method::Event::Opened => state.preedit = Some(Preedit::new()),
            input_method::Event::Closed => state.preedit = None,
            input_method::Event::Preedit(content, selection) => {
                state.preedit = Some(Preedit {
                    content: content.clone(),
                    selection: selection.clone(),
                    text_size: Some(Pixels(desk.place.face.size)),
                })
            }
            input_method::Event::Commit(text) => {
                let text: String = text.chars().filter(|c| !c.is_control()).collect();
                if !desk.live.over() {
                    desk.live.keys(text.into_bytes())
                }
            }
        }
        desk.shell.capture_event();
        desk.shell.request_redraw()
    }
    fn mouse(state: &mut State, desk: &mut Desk, event: &mouse::Event, cursor: mouse::Cursor) {
        let over = cursor.position_over(desk.place.bounds);
        match (event, over) {
            (mouse::Event::ButtonPressed(button), Some(at)) if !desk.shell.is_event_captured() => {
                if !state.focus {
                    // The message box gives the keyboard away only for the left button.
                    let gets = super::Act::Pick(desk.live.id);
                    desk.shell.publish(gets.into())
                }
                state.focus();
                state.hands.press(desk, *button, at);
                desk.shell.capture_event();
                desk.shell.request_redraw()
            }
            (mouse::Event::ButtonPressed(_), _) => {
                if state.focus {
                    state.unfocus();
                    desk.shell.request_redraw()
                }
            }
            (mouse::Event::ButtonReleased(_), _) => state.hands.lift(desk, cursor.position()),
            (mouse::Event::CursorMoved { .. }, _) => {
                if let Some(at) = cursor.position() {
                    state.hands.moves(desk, at, over.is_some())
                }
            }
            (mouse::Event::CursorLeft, _) => state.hands.look(desk, None),
            (mouse::Event::WheelScrolled { delta }, Some(at))
                if !desk.shell.is_event_captured() =>
            {
                state.hands.wheel(desk, *delta, at);
                desk.shell.capture_event()
            }
            _ => {}
        }
    }
    /// The bar at the right that shows how far the text is scrolled.
    fn bar(&self, r: &mut Renderer, bounds: Rectangle) {
        let Some((at, share)) = hands::reached(&self.live).filter(|(at, _)| *at < 1.) else {
            return;
        };
        let high = (bounds.height * share).max(24.);
        let y = bounds.y + (bounds.height - high) * at;
        let bounds = Rectangle::new(
            Point::new(bounds.x + bounds.width - 6., y),
            Size::new(4., high),
        );
        let mut quad = renderer::Quad {
            bounds,
            ..Default::default()
        };
        quad.border.radius = 2.0.into();
        r.fill_quad(quad, self.c.muted.scale_alpha(0.6))
    }
    /// Says where an address leads before it is opened: the words may say something else.
    fn sign(&self, r: &mut Renderer, bounds: Rectangle, address: &str) {
        const HIGH: f32 = 24.;
        const LETTER: f32 = 12.;
        let one = LETTER * 0.62;
        let most = ((bounds.width - 40.) / one).max(8.) as usize;
        let key = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        let words = crate::lang::say("ile tıkla:");
        let words = format!("{key} {words} {address}");
        let words = crate::view::cut(&words, most);
        let wide = (words.chars().count() as f32 * one + 20.).min(bounds.width - 16.);
        let at = Point::new(bounds.x + 8., bounds.y + bounds.height - HIGH - 8.);
        let place = Rectangle::new(at, Size::new(wide, HIGH));
        r.with_layer(place, |r| {
            let mut quad = renderer::Quad {
                bounds: place,
                ..Default::default()
            };
            quad.border = iced::border::rounded(6).color(self.c.edge).width(1);
            r.fill_quad(quad, self.c.panel);
            let words = text::Text {
                content: words,
                bounds: Size::new(f32::INFINITY, HIGH),
                size: Pixels(LETTER),
                line_height: text::LineHeight::Absolute(Pixels(HIGH)),
                font: crate::theme::mono(),
                align_x: text::Alignment::Left,
                align_y: Vertical::Top,
                shaping: text::Shaping::default(),
                wrapping: text::Wrapping::None,
            };
            r.fill_text(words, Point::new(at.x + 10., at.y), self.c.fg, place)
        })
    }
}

impl Widget<Msg, Theme, Renderer> for Glass {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.live.clone()))
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if !Arc::ptr_eq(&state.live, &self.live) {
            // The keyboard stays: who goes to the next terminal wants to type there.
            let focus = state.focus;
            *state = State::new(self.live.clone());
            state.focus = focus
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        view: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(view) else {
            return;
        };
        let state = tree.state.downcast_ref::<State>();
        let place = self.place(bounds);
        let colors = Colors::of(self.c);
        let ground = renderer::Quad {
            bounds: clip,
            ..Default::default()
        };
        r.fill_quad(ground, colors.bg);
        let mut shapes = state.shapes.borrow_mut();
        shapes.begin(place.face);
        let mut canvas = Canvas {
            r,
            clip,
            corner: place.corner,
            face: place.face,
            colors,
            shapes: &mut shapes,
            link: state.hands.link.as_ref(),
            caret: state.caret(),
        };
        canvas.draw(&self.live.term());
        self.bar(r, bounds);
        if let Some(link) = &state.hands.link {
            self.sign(r, bounds, &link.address)
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let place = self.place(layout.bounds());
        let mut desk = Desk {
            live: &self.live,
            place,
            clipboard,
            shell,
        };
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                self.frame(state, place, cursor, *now, &mut desk)
            }
            Event::Window(window::Event::Focused) => state.window = true,
            Event::Window(window::Event::Unfocused) => {
                state.window = false;
                state.hands.held = Default::default();
                desk.shell.request_redraw()
            }
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(held)) => {
                state.hands.held = *held
            }
            Event::Keyboard(event) if state.focus && !desk.shell.is_event_captured() => {
                state.typed = None;
                state.hands.key(&mut desk, event)
            }
            Event::InputMethod(event) if state.focus => Self::hears(state, &mut desk, event),
            Event::Mouse(event) => Self::mouse(state, &mut desk, event, cursor),
            Event::Touch(event) => {
                let over = cursor.is_over(place.bounds);
                state.hands.touch(&mut desk, event, over)
            }
            _ => {}
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        match state.hands.marks() || cursor.is_over(layout.bounds()) {
            true => state.hands.pointer(&self.live),
            false => mouse::Interaction::None,
        }
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _: &Renderer,
        op: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        op.focusable(Some(&Id::new(SCREEN)), layout.bounds(), state);
        // What stands on the screen can be read like any other text.
        #[cfg(test)]
        op.text(None, layout.bounds(), &self.live.shown())
    }
}
