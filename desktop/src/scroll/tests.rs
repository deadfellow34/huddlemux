use super::*;
use crate::kit;
use iced::{
    advanced::clipboard,
    widget::{column, space},
};

const VIEW: Size = Size::new(300., 400.);

/// A list of iced in a window, and what it says about where it is.
struct Page {
    build: Box<dyn Fn() -> El<'static>>,
    tree: Tree,
    r: Renderer,
    at: Point,
}
impl Page {
    fn new(build: impl Fn() -> El<'static> + 'static) -> Self {
        Self {
            tree: Tree::new(build()),
            build: Box::new(build),
            r: crate::testing::renderer(),
            at: Point::ORIGIN,
        }
    }
    fn send(&mut self, event: Event) -> Vec<(f32, f32)> {
        let mut el = (self.build)();
        self.tree.diff(&el);
        let limits = layout::Limits::new(Size::ZERO, VIEW);
        let page = el.as_widget_mut();
        let node = page.layout(&mut self.tree, &self.r, &limits);
        let mut told = Vec::new();
        let mut shell = Shell::new(&mut told);
        page.update(
            &mut self.tree,
            &event,
            Layout::new(&node),
            mouse::Cursor::Available(self.at),
            &self.r,
            &mut clipboard::Null,
            &mut shell,
            &Rectangle::with_size(VIEW),
        );
        let place = |msg| match msg {
            Msg::Scrolled(top, end) => (top, end),
            _ => panic!("only where it is"),
        };
        told.into_iter().map(place).collect()
    }
    fn go(&mut self, x: f32, y: f32) -> Vec<(f32, f32)> {
        self.at = Point::new(x, y);
        self.send(Event::Mouse(mouse::Event::CursorMoved {
            position: self.at,
        }))
    }
    fn press(&mut self) -> Vec<(f32, f32)> {
        let left = mouse::Button::Left;
        self.send(Event::Mouse(mouse::Event::ButtonPressed(left)))
    }
    fn release(&mut self) {
        let left = mouse::Button::Left;
        self.send(Event::Mouse(mouse::Event::ButtonReleased(left)));
    }
    fn wheel(&mut self, y: f32) -> Vec<(f32, f32)> {
        let delta = mouse::ScrollDelta::Pixels { x: 0., y };
        self.send(Event::Mouse(mouse::Event::WheelScrolled { delta }))
    }
    fn way(&self) -> Way {
        let state = self.tree.state.downcast_ref::<State>();
        state.ways(Rectangle::with_size(VIEW), [true, false], kit::SCROLL_LANE)[0]
    }
}
fn list(height: f32, below: bool) -> Page {
    Page::new(move || {
        let list = kit::scroll(column![space().height(height)])
            .height(400)
            .width(300);
        let list = if below { list.anchor_bottom() } else { list };
        let told =
            |v: Viewport| Msg::Scrolled(v.absolute_offset_reversed().y, v.absolute_offset().y);
        list.on_scroll(told).into()
    })
}
const LANE: f32 = 292.;

#[test]
fn a_thumb_is_long_enough_to_be_grabbed() {
    let way = |track: f32, content: f32, moved: f32| Way {
        from: 10.,
        track,
        view: track,
        content,
        moved,
    };
    let long = way(600., 400_000., 0.);
    assert_eq!((long.thumb(), long.native()), (32., 2.));
    assert!(long.small() && long.start() == 10.);
    let end = way(600., 400_000., 399_400.);
    assert_eq!(end.start() + end.thumb(), 610.);
    // Where the one of iced is long enough it stays.
    assert!(!way(600., 1200., 0.).small() && !way(600., 300., 0.).small());
    // In a very low list the thumb leaves room to move.
    assert_eq!(way(40., 4000., 0.).thumb(), 20.);
}

#[test]
fn the_list_follows_the_thumb_and_does_not_jump_when_it_is_taken() {
    for below in [false, true] {
        let mut page = list(200_400., below);
        // Somewhere in the list, by the wheel.
        page.wheel(if below { 80_000. } else { -120_000. });
        let way = page.way();
        assert!((way.moved - 120_000.).abs() < 1., "{way:?}");
        let y = way.start() + 5.;
        page.go(LANE, y);
        page.press();
        assert!((page.way().moved - 120_000.).abs() < 2., "{:?}", page.way());
        // A tenth of its way is a tenth of the list.
        let step = (way.track - way.thumb()) / 10.;
        let told = page.go(LANE - 200., y + step);
        assert!((page.way().moved - 140_000.).abs() < 2., "{:?}", page.way());
        // The chat hears of it at once, so it can draw what is there now.
        let (top, end) = *told.last().expect("told");
        assert!((top + end - 200_000.).abs() < 1., "{top} {end}");
        page.go(LANE, 5_000.);
        assert_eq!(page.way().moved, 200_000.);
        page.go(LANE, -5_000.);
        assert_eq!(page.way().moved, 0.);
        page.release();
        page.go(LANE, 300.);
        assert_eq!(page.way().moved, 0., "nobody has it any more");
    }
}

#[test]
fn a_press_beside_the_thumb_brings_it_there() {
    let mut page = list(200_400., false);
    page.go(LANE, 200.);
    page.press();
    let way = page.way();
    assert!((way.moved - 100_000.).abs() < 2., "{way:?}");
    assert!((way.start() + way.thumb() / 2. - 200.).abs() < 0.1);
    page.go(LANE, 200. + (way.track - way.thumb()) / 4.);
    assert!((page.way().moved - 150_000.).abs() < 2.);
    page.release();
    // The wheel goes on from there.
    page.wheel(-100.);
    assert!((page.way().moved - 150_100.).abs() < 2.);
}

#[test]
fn a_short_list_is_left_to_iced() {
    let mut page = list(800., false);
    assert!(page.go(LANE, 100.).is_empty() && !page.way().small());
    page.press();
    page.go(LANE, 150.);
    assert_eq!(page.way().moved, 100.);
}
