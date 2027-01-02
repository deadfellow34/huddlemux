//! The page in the window: shows its picture and hands the pointer and the keyboard on.
//! That goes straight to the browser and not through the messages of the window, so a
//! moving pointer costs the window nothing.
use super::{
    Act,
    element::Mark,
    engine::{Button, Line, Order, Picture, Press, Spot, View},
    keys,
    page::Hand,
    size::Size,
};
use crate::{
    app::Msg,
    shortcuts::{self, Own},
    theme::{Ink, colors, weight},
    view::El,
};
use iced::{
    Color, Event, Length, Point, Rectangle, Renderer, Size as Room, Theme,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, clipboard, input_method, layout,
        mouse::{self, Click, click::Kind},
        renderer::{self, Quad},
        text::{self, Renderer as _},
        widget::{Id, Operation, Tree, operation::Focusable, tree},
    },
    keyboard::{self, Key, Modifiers, key::Named},
};
use std::{cell::Cell, rc::Rc};

pub const ID: &str = "preview-page";
/// Points for a notch of a wheel, where nothing else has turned it into points.
const NOTCH: f32 = 44.;

/// What the window has to know without being told each time.
#[derive(Debug, Default)]
pub struct Shared {
    /// The keyboard writes into the page.
    pub typing: Cell<bool>,
    /// The size that the page was last asked for.
    pub view: Cell<Option<View>>,
}
pub struct Screen<'a> {
    pub line: Option<&'a Line>,
    pub picture: Option<&'a Picture>,
    pub size: Size,
    pub shared: Rc<Shared>,
    pub own: &'a Own,
    /// A press takes the element there and does not reach the page.
    pub picks: bool,
    pub over: Option<&'a Mark>,
    pub hand: Hand,
}
#[derive(Default)]
struct State {
    shared: Rc<Shared>,
    focused: bool,
    click: Option<Click>,
    /// This button went down on the page.
    down: Option<mouse::Button>,
    held: Modifiers,
}
impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focus(&mut self) {
        self.focused = true;
        self.shared.typing.set(true)
    }
    fn unfocus(&mut self) {
        self.focused = false;
        self.shared.typing.set(false)
    }
}
/// The keyboard is given back when the page goes out of view.
impl Drop for State {
    fn drop(&mut self) {
        if self.focused {
            self.shared.typing.set(false)
        }
    }
}
fn button(button: mouse::Button) -> Option<Button> {
    Some(match button {
        mouse::Button::Left => Button::Left,
        mouse::Button::Right => Button::Right,
        mouse::Button::Middle => Button::Middle,
        _ => return None,
    })
}
/// What a key means for the preview itself.
enum Wish {
    Reload,
    Walk(bool),
    Copy(bool),
    Paste,
    Leave,
}
fn meant(key: &Key, m: Modifiers) -> Option<Wish> {
    let alone = m.is_empty();
    match key.as_ref() {
        Key::Named(Named::F5) => Some(Wish::Reload),
        Key::Named(Named::F6) if alone => Some(Wish::Leave),
        Key::Named(Named::ArrowLeft) if m == Modifiers::ALT => Some(Wish::Walk(false)),
        Key::Named(Named::ArrowRight) if m == Modifiers::ALT => Some(Wish::Walk(true)),
        Key::Named(Named::BrowserBack) => Some(Wish::Walk(false)),
        Key::Named(Named::BrowserForward) => Some(Wish::Walk(true)),
        Key::Character(c) if m.command() && !m.alt() => match c {
            "r" | "R" => Some(Wish::Reload),
            "c" | "C" if !m.shift() => Some(Wish::Copy(false)),
            "x" | "X" if !m.shift() => Some(Wish::Copy(true)),
            "v" | "V" => Some(Wish::Paste),
            _ => None,
        },
        _ => None,
    }
}
impl Screen<'_> {
    fn view(&self, bounds: Rectangle) -> View {
        self.size.view(bounds.size(), crate::graphics::scale())
    }
    fn send(&self, order: Order) {
        if let Some(line) = self.line {
            line.send(order)
        }
    }
    fn spot(&self, state: &State, at: Point, place: Rectangle, view: &View) -> Spot {
        let inside = |v: f32, most: u32| (v / view.zoom).clamp(0., most as f32 - 0.01);
        Spot {
            x: inside(at.x - place.x, view.size.0),
            y: inside(at.y - place.y, view.size.1),
            held: keys::held(state.held),
            drags: state.down == Some(mouse::Button::Left),
        }
    }
    /// Says how large the page is now, when that is new.
    fn measures(&self, bounds: Rectangle) {
        // While the panel opens it has no room yet.
        if bounds.width < 40. || bounds.height < 40. {
            return;
        }
        let view = self.view(bounds);
        if self.shared.view.replace(Some(view)) != Some(view) {
            self.send(Order::View(view))
        }
    }
    fn pointer(
        &self,
        state: &mut State,
        event: &mouse::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Msg>,
    ) {
        let view = self.view(bounds);
        let place = self.size.place(bounds, &view);
        let page = place.intersection(&bounds).unwrap_or(place);
        let over = cursor.position_over(page);
        match event {
            mouse::Event::ButtonPressed(pressed) => {
                let Some(at) = over else {
                    if state.focused {
                        state.unfocus()
                    }
                    return;
                };
                state.focus();
                shell.capture_event();
                shell.request_redraw();
                let own = match pressed {
                    mouse::Button::Back => return self.send(Order::Walk(false)),
                    mouse::Button::Forward => return self.send(Order::Walk(true)),
                    pressed => button(*pressed),
                };
                let Some(own) = own else { return };
                if self.picks {
                    if own == Button::Left {
                        let at = self.spot(state, at, place, &view);
                        self.send(Order::Take(at.x, at.y))
                    }
                    return;
                }
                let click = Click::new(at, *pressed, state.click);
                let count = match click.kind() {
                    Kind::Single => 1,
                    Kind::Double => 2,
                    Kind::Triple => 3,
                };
                (state.click, state.down) = (Some(click), Some(*pressed));
                let at = self.spot(state, at, place, &view);
                self.send(Order::Press(Press::Down, own, count, at))
            }
            mouse::Event::ButtonReleased(released) if state.down == Some(*released) => {
                state.down = None;
                let at = cursor
                    .position()
                    .map(|at| self.spot(state, at, place, &view));
                if let Some((own, at)) = button(*released).zip(at) {
                    self.send(Order::Press(Press::Up, own, 1, at))
                }
            }
            mouse::Event::CursorMoved { .. } => {
                // Whoever marks words may leave the page with the button held.
                let at = over.or(state.down.and(cursor.position()));
                let Some(at) = at else { return };
                let at = self.spot(state, at, place, &view);
                self.send(match self.picks {
                    true => Order::Look(at.x, at.y),
                    false => Order::Move(at),
                })
            }
            mouse::Event::WheelScrolled { delta } => {
                let Some(at) = over else { return };
                let (x, y) = match *delta {
                    mouse::ScrollDelta::Lines { x, y } => (x * NOTCH, y * NOTCH),
                    mouse::ScrollDelta::Pixels { x, y } => (x, y),
                };
                let mut at = self.spot(state, at, place, &view);
                // With Ctrl the browser would make the page larger, and nobody could tell.
                at.held = 0;
                self.send(Order::Wheel(at, -x / view.zoom, -y / view.zoom));
                shell.capture_event()
            }
            _ => {}
        }
    }
    fn key(
        &self,
        event: &keyboard::Event,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
    ) {
        match event {
            keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                modifiers,
                text,
                repeat,
                ..
            } => {
                let escape = *key == Key::Named(Named::Escape);
                // The shortcuts of the window stay what they are, also over the page.
                let bound = shortcuts::pressed(self.own, key, modified_key, *modifiers);
                if matches!(bound, Some(Msg::Do(_) | Msg::Nth(_))) {
                    return;
                }
                shell.capture_event();
                if escape {
                    crate::layer::take_escape();
                    if self.picks {
                        return shell.publish(Act::Pick(false).into());
                    }
                }
                match meant(key, *modifiers) {
                    Some(Wish::Reload) => self.send(Order::Reload),
                    Some(Wish::Walk(on)) => self.send(Order::Walk(on)),
                    Some(Wish::Copy(cut)) => self.send(Order::Copy(cut)),
                    Some(Wish::Paste) => {
                        if let Some(words) = clipboard.read(clipboard::Kind::Standard) {
                            self.send(Order::Type(words))
                        }
                    }
                    Some(Wish::Leave) => shell.publish(crate::extra::Act::Leave.into()),
                    None => {
                        let text = text.as_deref();
                        let all =
                            keys::pressed(modified_key, *physical_key, text, *modifiers, *repeat);
                        for own in all {
                            self.send(Order::Key(own))
                        }
                    }
                }
            }
            keyboard::Event::KeyReleased {
                key,
                modified_key,
                physical_key,
                modifiers,
                ..
            } if meant(key, *modifiers).is_none() => {
                let own = keys::key(false, modified_key, *physical_key, None, *modifiers, false);
                self.send(Order::Key(own))
            }
            _ => {}
        }
    }
    /// The element under the pointer, with its name and size.
    fn mark(&self, r: &mut Renderer, mark: &Mark, place: Rectangle, zoom: f32, c: Ink) {
        let own = Rectangle {
            x: place.x + mark.x * zoom,
            y: place.y + mark.y * zoom,
            width: mark.w * zoom,
            height: mark.h * zoom,
        };
        let Some(seen) = own.intersection(&place) else {
            return;
        };
        let tone = Color::from_rgb8(0x2f, 0x7c, 0xf6);
        r.fill_quad(
            Quad {
                bounds: seen,
                border: iced::Border::default().width(1.5).color(tone),
                ..Quad::default()
            },
            tone.scale_alpha(0.16),
        );
        let words = format!("{}  {:.0} × {:.0}", mark.name, mark.w, mark.h);
        let words = crate::view::cut(&words, 70);
        let (face, high) = (weight(iced::font::Weight::Medium), 22.);
        let width = (crate::fit::measure_raw(&words, 12., face) + 16.).min(place.width);
        // Above it, or below where there is no room.
        let y = match own.y - high - 4. > place.y {
            true => own.y - high - 4.,
            false => (seen.y + seen.height + 4.).min(place.y + place.height - high),
        };
        let chip = Rectangle {
            x: seen.x.min(place.x + place.width - width).max(place.x),
            y,
            width,
            height: high,
        };
        r.fill_quad(
            Quad {
                bounds: chip,
                border: iced::Border::default().rounded(5).width(1).color(c.strong),
                ..Quad::default()
            },
            c.layer,
        );
        let inner = chip.shrink([0., 8.]);
        let words = text::Text {
            content: words,
            bounds: inner.size(),
            size: iced::Pixels(12.),
            line_height: text::LineHeight::default(),
            font: face,
            align_x: text::Alignment::Left,
            align_y: iced::alignment::Vertical::Center,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        };
        r.fill_text(words, Point::new(inner.x, inner.center_y()), c.fg, inner)
    }
}
impl Widget<Msg, Theme, Renderer> for Screen<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State {
            shared: self.shared.clone(),
            ..State::default()
        })
    }
    fn size(&self) -> Room<Length> {
        Room::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _: &Renderer,
        op: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        op.focusable(Some(&Id::new(ID)), layout.bounds(), state)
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
        let bounds = layout.bounds();
        match event {
            Event::Window(iced::window::Event::RedrawRequested(_)) => self.measures(bounds),
            Event::Mouse(event) => self.pointer(state, event, bounds, cursor, shell),
            Event::Keyboard(keyboard::Event::ModifiersChanged(held)) => state.held = *held,
            Event::Keyboard(event) if state.focused => self.key(event, clipboard, shell),
            Event::InputMethod(input_method::Event::Commit(words)) if state.focused => {
                self.send(Order::Type(words.clone()));
                shell.capture_event()
            }
            _ => {}
        }
    }
    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        let place = self.size.place(bounds, &self.view(bounds));
        match (cursor.is_over(place), self.picks, self.hand) {
            (false, ..) => mouse::Interaction::None,
            (_, true, _) => mouse::Interaction::Crosshair,
            (.., Hand::Link) => mouse::Interaction::Pointer,
            (.., Hand::Text) => mouse::Interaction::Text,
            // Not none, or what lies below would answer.
            (.., Hand::Arrow) => mouse::Interaction::Idle,
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let c = colors(theme);
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let view = self.view(bounds);
        let place = self.size.place(bounds, &view);
        let ground = |bounds| Quad {
            bounds,
            ..Quad::default()
        };
        r.fill_quad(ground(bounds), c.sunken);
        let Some(picture) = self.picture else { return };
        let own = Rectangle {
            width: picture.view.0 * view.zoom,
            height: picture.view.1 * view.zoom,
            ..place
        };
        let Some(seen) = place.intersection(&clip) else {
            return;
        };
        picture.mosaic.draw(r, own, seen);
        let focused = tree.state.downcast_ref::<State>().focused;
        let over = self.over.filter(|_| self.picks);
        if !focused && over.is_none() {
            return;
        }
        // Pictures lie above everything else of their layer.
        r.with_layer(seen, |r| {
            if focused {
                let edge = iced::Border::default().width(1).color(c.strong);
                let frame = Quad {
                    bounds: seen,
                    border: edge,
                    ..Quad::default()
                };
                r.fill_quad(frame, Color::TRANSPARENT)
            }
            if let Some(over) = over {
                self.mark(r, over, place, view.zoom, c)
            }
        })
    }
}
impl<'a> From<Screen<'a>> for El<'a> {
    fn from(screen: Screen<'a>) -> Self {
        El::new(screen)
    }
}

#[cfg(test)]
mod tests;
