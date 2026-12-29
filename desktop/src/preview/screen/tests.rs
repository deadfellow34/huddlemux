use super::*;
use crate::{app::App, extra, panel::Tab, preview::engine::Engine, testing::Window};
use iced::mouse::{Cursor, Event as Pointer, ScrollDelta};

/// The window with a page in the panel, and what the browser was told.
struct Set {
    app: App,
    window: Window,
}
impl Set {
    fn new() -> Self {
        let mut app = App::new().0;
        (app.width, app.height) = (1400., 800.);
        let mut window = Window::of(Room::new(1400., 800.));
        let _ = app.update(super::super::show("localhost:5173"));
        assert!(app.panel_shows(Tab::Preview));
        window.texts(&app);
        window.settle(&mut app);
        let mut own = Self { app, window };
        own.sent();
        own
    }
    fn sent(&mut self) -> Vec<Order> {
        let engine: &Engine = self.app.extra.preview.engine.as_ref().unwrap();
        engine.sent.as_ref().unwrap()()
    }
    fn page(&mut self) -> Rectangle {
        let (width, height) = (self.app.width, self.app.height);
        let room = self.app.panel_room();
        // The bar and its buttons stand over it.
        Rectangle::new(
            Point::new(width - room, 150.),
            Room::new(room, height - 150.),
        )
    }
    fn at(&mut self, x: f32, y: f32) -> Cursor {
        let page = self.page();
        Cursor::Available(Point::new(page.x + x, page.y + y))
    }
    fn send(&mut self, event: impl Into<Event>, x: f32, y: f32) -> Vec<Msg> {
        let at = self.at(x, y);
        self.window.send(&self.app, &event.into(), at)
    }
    fn press(&mut self) {
        let down = Event::Mouse(Pointer::ButtonPressed(mouse::Button::Left));
        let up = Event::Mouse(Pointer::ButtonReleased(mouse::Button::Left));
        self.send(down, 100., 100.);
        self.send(up, 100., 100.);
    }
}

#[test]
fn the_pointer_and_the_keyboard_go_to_the_page() {
    let mut set = Set::new();
    set.press();
    let sent = set.sent();
    let [
        Order::Press(Press::Down, Button::Left, 1, a),
        Order::Press(Press::Up, _, _, b),
    ] = &sent[..]
    else {
        panic!("{sent:?}")
    };
    assert!(a.x == b.x && a.x > 60. && !b.drags);
    assert!(set.app.extra.preview.typing());
    let told = set.window.press(&set.app, "a", Modifiers::empty());
    assert!(told.is_empty(), "{told:?}");
    assert!(matches!(&set.sent()[0], Order::Key(key) if key.down && key.key == "a"));
    // The clipboard and the way back are asked for by name.
    set.window.press(&set.app, "c", Modifiers::COMMAND);
    set.window.press(&set.app, "r", Modifiers::COMMAND);
    set.window.key(&set.app, Named::ArrowLeft, Modifiers::ALT);
    let sent = set.sent();
    let own: Vec<_> = sent
        .iter()
        .filter(|order| !matches!(order, Order::Key(_)))
        .collect();
    assert_eq!(
        own,
        [&Order::Copy(false), &Order::Reload, &Order::Walk(false)]
    );
    // The shortcuts of the window go on working.
    set.window.press(&set.app, "k", Modifiers::COMMAND);
    assert!(set.sent().is_empty());
    assert!(
        !set.app.heeds(&Msg::NextFocus(false)),
        "Tab belongs to the page"
    );
    let told = set.window.key(&set.app, Named::F6, Modifiers::empty());
    assert!(
        matches!(told[..], [Msg::Extra(extra::Act::Leave)]),
        "{told:?}"
    );
}

#[test]
fn a_press_elsewhere_gives_the_keyboard_back() {
    let mut set = Set::new();
    set.press();
    let down = Event::Mouse(Pointer::ButtonPressed(mouse::Button::Left));
    set.send(down, -300., 100.);
    assert!(!set.app.extra.preview.typing());
    set.sent();
    set.window.press(&set.app, "a", Modifiers::empty());
    assert!(set.sent().is_empty());
}

#[test]
fn the_wheel_scrolls_as_far_as_it_looks() {
    let mut set = Set::new();
    let turn = Pointer::WheelScrolled {
        delta: ScrollDelta::Pixels { x: 0., y: -30. },
    };
    set.send(Event::Mouse(turn), 100., 100.);
    let sent = set.sent();
    assert!(matches!(sent[..], [Order::Wheel(_, 0., 30.)]), "{sent:?}");
    let _ = set.app.update(Act::Size(Size::Desktop).into());
    set.window.settle(&mut set.app);
    let sent = set.sent();
    let Some(Order::View(view)) = sent.last() else {
        panic!("{sent:?}")
    };
    let zoom = view.zoom;
    assert!(view.size.0 == 1280 && zoom < 0.7);
    set.send(Event::Mouse(turn), 100., 100.);
    let sent = set.sent();
    let [Order::Wheel(at, _, y)] = sent[..] else {
        panic!("{sent:?}")
    };
    assert!((y - 30. / zoom).abs() < 0.01 && at.x > 100.);
}

#[test]
fn picking_asks_what_stands_there_and_presses_nothing() {
    let mut set = Set::new();
    let _ = set.app.update(Act::Pick(true).into());
    let moved = Pointer::CursorMoved {
        position: Point::ORIGIN,
    };
    set.send(Event::Mouse(moved), 50., 60.);
    set.press();
    let sent = set.sent();
    assert!(
        matches!(sent[..], [Order::Look(..), Order::Take(..)]),
        "{sent:?}"
    );
    let told = set.window.key(&set.app, Named::Escape, Modifiers::empty());
    assert!(matches!(
        told[..],
        [Msg::Extra(extra::Act::Preview(Act::Pick(false)))]
    ));
    crate::layer::took_escape();
}
