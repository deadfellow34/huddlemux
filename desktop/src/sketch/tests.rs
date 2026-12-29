use super::{raster::whole, *};
use crate::testing::{Window, run};
use iced::{Event, Point, keyboard::Modifiers, mouse};
use image::Rgba;

const RED: [u8; 3] = INKS[0].0;

fn dot(x: f32, y: f32) -> Dot {
    Dot { x, y }
}
/// White, with a black part in the middle that stands for a secret.
fn picture() -> RgbaImage {
    let black = |x: u32, y: u32| (300..500).contains(&x) && (180..220).contains(&y);
    RgbaImage::from_fn(800, 400, |x, y| {
        let on = black(x, y) && (x / 3 + y / 4) % 2 == 0;
        Rgba(if on { [0, 0, 0, 255] } else { [255; 4] })
    })
}
fn sketch(picture: RgbaImage) -> Sketch {
    let mut own = Sketch::new(1, "a.png".into(), Doc::default());
    own.picture = Some(Arc::new(picture));
    own
}
fn drag(own: &mut Sketch, tool: Tool, a: Dot, b: Dot) {
    own.tool = tool;
    let _ = own.down(a);
    own.moved(b);
    own.finish()
}
fn made(own: &Sketch) -> RgbaImage {
    let shapes = own.doc.shapes.iter().map(|shape| &**shape);
    whole(own.picture.as_ref().unwrap(), own.crop(), shapes).unwrap()
}
fn near(p: &Rgba<u8>, ink: [u8; 3]) -> bool {
    p.0.iter().zip(ink).all(|(a, b)| a.abs_diff(b) < 12)
}

#[test]
fn the_file_has_every_point_and_what_was_drawn() {
    let mut own = sketch(picture());
    drag(&mut own, Tool::Arrow, dot(20., 20.), dot(220., 20.));
    drag(&mut own, Tool::Frame, dot(20., 60.), dot(120., 160.));
    own.tool = Tool::Number;
    let _ = own.down(dot(700., 60.));
    let _ = own.down(dot(700., 160.));
    let file = made(&own);
    assert_eq!(file.dimensions(), (800, 400));
    assert!(near(file.get_pixel(100, 20), RED) && near(file.get_pixel(20, 110), RED));
    assert!(near(file.get_pixel(690, 60), RED));
    // What nobody drew on is the same to the last bit.
    let old = picture();
    let far = |x: u32, y: u32| file.get_pixel(x, y) == old.get_pixel(x, y);
    assert!((250..600).all(|x| (100..390).all(|y| far(x, y))));
    let numbers = own
        .doc
        .shapes
        .iter()
        .filter_map(|shape| match shape.figure {
            Figure::Number(_, n) => Some(n),
            _ => None,
        });
    assert_eq!(numbers.collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn a_hidden_part_is_nowhere_in_the_file() {
    let mut own = sketch(picture());
    drag(&mut own, Tool::Blur, dot(290., 170.), dot(510., 230.));
    let file = made(&own);
    let inside = (290..510).flat_map(|x| (170..230).map(move |y| (x, y)));
    let mut colours = std::collections::HashSet::new();
    for (x, y) in inside {
        let p = file.get_pixel(x, y);
        assert!(p.0[0] > 30, "a black point at {x}, {y}");
        colours.insert(p.0);
    }
    assert!(colours.len() < 60, "{} colours", colours.len());
    assert_eq!(file.get_pixel(289, 200).0, [255; 4]);
}

#[test]
fn a_crop_takes_the_edges_and_can_be_taken_back() {
    let mut own = sketch(picture());
    drag(&mut own, Tool::Frame, dot(320., 150.), dot(420., 250.));
    drag(&mut own, Tool::Crop, dot(310., 140.), dot(510., 260.));
    let file = made(&own);
    assert_eq!(file.dimensions(), (200, 120));
    assert!(
        near(file.get_pixel(10, 60), RED),
        "the frame has moved with the picture"
    );
    // A hand that slipped cuts nothing.
    drag(&mut own, Tool::Crop, dot(320., 150.), dot(323., 152.));
    assert_eq!(made(&own).dimensions(), (200, 120));
    own.undo();
    assert_eq!(made(&own).dimensions(), (800, 400));
    own.redo();
    assert_eq!(made(&own).dimensions(), (200, 120));
}

#[test]
fn steps_go_back_and_on_until_something_new_is_drawn() {
    let mut own = sketch(picture());
    assert!(!own.changed());
    for i in 0..3 {
        drag(&mut own, Tool::Pen, dot(10., 10. + i as f32), dot(90., 10.));
    }
    own.undo();
    own.undo();
    assert_eq!(own.doc.shapes.len(), 1);
    own.redo();
    assert_eq!(own.doc.shapes.len(), 2);
    drag(&mut own, Tool::Arrow, dot(10., 10.), dot(90., 90.));
    own.redo();
    assert_eq!((own.doc.shapes.len(), own.next.len()), (3, 0));
    // A press without a way is no arrow.
    drag(&mut own, Tool::Arrow, dot(50., 50.), dot(50.5, 50.));
    assert_eq!(own.doc.shapes.len(), 3);
}

#[test]
fn words_stand_on_their_own_ground() {
    let mut own = sketch(picture());
    own.tool = Tool::Words;
    let _ = own.down(dot(40., 40.));
    own.finish();
    assert!(own.doc.is_empty(), "nothing was written");
    let _ = own.down(dot(40., 40.));
    own.draft = Some(Draft::Words(dot(40., 40.), "Şurası".into()));
    own.finish();
    let bounds = own.doc.shapes[0].bounds();
    assert!(bounds.w > 60. && bounds.h > 25.);
    let file = made(&own);
    let area = bounds.whole((800, 400)).unwrap();
    let all =
        (area.x..area.x + area.w).flat_map(|x| (area.y..area.y + area.h).map(move |y| (x, y)));
    let count = |ink| {
        all.clone()
            .filter(|(x, y)| near(file.get_pixel(*x, *y), ink))
            .count()
    };
    assert!(count(RED) > 500 && count([255; 3]) > 100);
}

/// The window shows a part of the drawing again only where something has changed.
#[test]
fn the_window_shows_what_the_file_will_have() {
    let mut own = sketch(picture());
    let room = (800., 400.);
    let _ = own.drawing(room, 1.);
    drag(&mut own, Tool::Arrow, dot(20., 20.), dot(220., 120.));
    drag(&mut own, Tool::Blur, dot(290., 170.), dot(560., 230.));
    let _ = own.drawing(room, 1.);
    drag(&mut own, Tool::Frame, dot(500., 100.), dot(700., 300.));
    own.undo();
    let _ = own.drawing(room, 1.);
    own.redo();
    let (mosaic, look) = own.drawing(room, 1.).unwrap();
    assert_eq!((look.scale, mosaic.size()), (1., (800, 400)));
    let file = made(&own);
    for (x, y) in (0..800)
        .step_by(7)
        .flat_map(|x| (0..400).step_by(5).map(move |y| (x, y)))
    {
        assert_eq!(mosaic.point(x, y), file.get_pixel(x, y).0, "{x}, {y}");
    }
    // On a small page the whole picture is still there.
    let (mosaic, look) = own.drawing((400., 400.), 1.).unwrap();
    assert_eq!((look.scale, mosaic.size()), (0.5, (400, 200)));
}

#[test]
fn a_clear_picture_stays_clear() {
    let mut own = sketch(RgbaImage::from_pixel(200, 100, Rgba([200, 40, 80, 120])));
    drag(&mut own, Tool::Arrow, dot(10., 10.), dot(90., 10.));
    let file = made(&own);
    let p = file.get_pixel(150, 80).0;
    assert!(
        p[3] == 120 && p[0].abs_diff(200) < 4 && p[1].abs_diff(40) < 4,
        "{p:?}"
    );
}

struct Set {
    app: App,
    window: Window,
    source: PathBuf,
}
impl Set {
    fn new(name: &str) -> Self {
        let name = format!("ortak-sketch-{}-{name}.png", std::process::id());
        let source = std::env::temp_dir().join(name);
        picture().save(&source).unwrap();
        let mut app = App::new().0;
        (app.width, app.height) = (1366., 728.);
        let add = app.add_pictures(vec![source.clone()]);
        run(&mut app, add, |_| true);
        assert_eq!(app.current().pictures.len(), 1);
        let mut window = Window::of(iced::Size::new(1366., 728.));
        window.texts(&app);
        Self {
            app,
            window,
            source,
        }
    }
    fn act(&mut self, act: Act) {
        let task = self.app.update(act.into());
        run(&mut self.app, task, |msg| {
            matches!(msg, Msg::Extra(_) | Msg::Picture(_))
        })
    }
    fn key(&self) -> u64 {
        self.app.current().pictures[0].key()
    }
    fn open(&mut self) {
        self.act(Act::Open(self.key()));
        assert!(self.app.sketch().unwrap().picture.is_some())
    }
    fn send(&mut self, event: mouse::Event, x: f32, y: f32) {
        let at = mouse::Cursor::Available(Point::new(x, y));
        for msg in self.window.send(&self.app, &Event::Mouse(event), at) {
            let _ = self.app.update(msg);
        }
    }
    fn path(&self) -> PathBuf {
        self.app.current().pictures[0].file.path.clone()
    }
}
impl Drop for Set {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.source);
    }
}

#[test]
fn a_drawing_takes_the_place_of_the_picture_and_opens_again() {
    let mut set = Set::new("swap");
    set.open();
    let moved = mouse::Event::CursorMoved {
        position: Point::ORIGIN,
    };
    set.send(mouse::Event::ButtonPressed(mouse::Button::Left), 500., 300.);
    set.send(moved, 700., 500.);
    set.send(
        mouse::Event::ButtonReleased(mouse::Button::Left),
        700.,
        500.,
    );
    assert_eq!(set.app.sketch().unwrap().doc.shapes.len(), 1);
    set.act(Act::Done);
    let first = set.path();
    assert!(first != set.source && !set.app.sketches());
    let drawn = image::open(&first).unwrap().into_rgba8();
    assert!(drawn.dimensions() == (800, 400) && drawn != picture());
    assert_eq!(image::open(&set.source).unwrap().into_rgba8(), picture());
    // It opens with what was drawn, on the picture from before.
    set.open();
    let own = set.app.sketch().unwrap();
    assert!(own.source == set.source.clone() && own.doc.shapes.len() == 1 && !own.changed());
    // Its steps can still be taken back, and then the picture is the old one.
    let _ = set.app.update(Act::Undo.into());
    assert!(set.app.sketch().unwrap().doc.is_empty());
    set.act(Act::Done);
    assert_eq!(set.path(), set.source);
    let _ = std::fs::remove_file(first);
}

#[test]
fn a_drawing_that_was_not_written_is_written_again() {
    let mut set = Set::new("again");
    set.open();
    let own = set.app.sketch().unwrap();
    drag(own, Tool::Blur, dot(5., 5.), dot(90., 90.));
    let _lost = set.app.update(Act::Done.into());
    let shot = set.app.current().pictures[0].key();
    let read = set.app.extra.drawings.0[&shot].read;
    let tab = set.app.current().id;
    let failed = crate::pictures::Act::Swapped(tab, read, shot, Err("dolu".into()));
    let _ = set.app.update(failed.into());
    assert!(set.app.current().error.contains("Çizim kaydedilemedi"));
    assert_eq!(set.path(), set.source);
    // "Bitti" alone is enough, though nothing new was drawn.
    set.open();
    assert!(set.app.sketch().unwrap().changed());
    set.act(Act::Done);
    assert_ne!(set.path(), set.source);
    let _ = std::fs::remove_file(set.path());
}

#[test]
fn the_newest_drawing_wins_and_follows_its_message() {
    let mut set = Set::new("newest");
    set.open();
    let own = set.app.sketch().unwrap();
    drag(own, Tool::Frame, dot(5., 5.), dot(90., 90.));
    let _slow = set.app.update(Act::Done.into());
    let shot = set.app.current().pictures[0].key();
    let (old, tab) = (set.app.extra.drawings.0[&shot].read, set.app.current().id);
    set.open();
    let own = set.app.sketch().unwrap();
    drag(own, Tool::Blur, dot(300., 180.), dot(500., 220.));
    let second = set.app.update(Act::Done.into());
    // The message goes to another folder meanwhile, and has another chat there.
    set.app.settle_in(set.app.active, std::env::temp_dir());
    assert_ne!(set.app.current().id, tab);
    assert!(set.app.current().opening.pending());
    run(&mut set.app, second, |_| true);
    let newest = set.path();
    assert_ne!(newest, set.source);
    let late = huddlemux_core::picture::Picture::open(&set.source).unwrap();
    let late = crate::pictures::Act::Swapped(tab, old, shot, Ok(late));
    let _ = set.app.update(late.into());
    assert_eq!(set.path(), newest, "the first one came last");
    assert!(!set.app.current().opening.pending());
    let _ = std::fs::remove_file(newest);
}

#[test]
fn a_copy_of_a_message_has_pictures_of_its_own() {
    let set = Set::new("copy");
    let own = &set.app.current().pictures;
    let copy = crate::pictures::again(own);
    assert!(copy[0].key() != own[0].key() && copy[0].file.path == own[0].file.path);
}

#[test]
fn a_smaller_copy_shows_the_same() {
    let picture = RgbaImage::from_fn(6000, 3000, |x, _| {
        Rgba(if x < 3000 {
            [200, 0, 0, 255]
        } else {
            [0, 0, 200, 255]
        })
    });
    let copy = raster::copy(&picture).unwrap();
    assert_eq!(copy.dimensions(), (3840, 1920));
    let look = |x, w, scale| Look {
        crop: Area {
            x,
            y: 0,
            w,
            h: 3000,
        },
        scale,
    };
    let all = look(0, 6000, 0.1).quick((6000, 3000), &copy).unwrap();
    assert_eq!(all.dimensions(), (600, 300));
    assert!(all.get_pixel(290, 9).0[0] > 190 && all.get_pixel(310, 9).0[2] > 190);
    let right = look(3000, 3000, 0.2).quick((6000, 3000), &copy).unwrap();
    assert!(right.dimensions() == (600, 600) && right.get_pixel(5, 5).0[2] > 190);
    assert!(
        look(0, 500, 1.).quick((6000, 3000), &copy).is_none(),
        "too few points"
    );
    assert!(raster::copy(&RgbaImage::new(4000, 100)).is_none());
}

#[test]
fn the_message_waits_for_a_drawing_that_is_written() {
    let mut set = Set::new("wait");
    set.open();
    let own = set.app.sketch().unwrap();
    drag(own, Tool::Frame, dot(5., 5.), dot(90., 90.));
    let _written = set.app.update(Act::Done.into());
    assert!(set.app.waits_for_files(&Msg::Send));
}

#[test]
fn escape_asks_before_a_drawing_is_lost() {
    let mut set = Set::new("escape");
    set.open();
    let own = set.app.sketch().unwrap();
    drag(own, Tool::Frame, dot(5., 5.), dot(90., 90.));
    let _ = set.app.update(Msg::Escape);
    assert!(set.app.sketches());
    let said = set.window.texts(&set.app);
    assert!(
        said.iter()
            .any(|text| text.contains("Çizdiklerin silinsin mi?")),
        "{said:?}"
    );
    let _ = set.app.update(Act::Stay.into());
    let _ = set.app.update(Act::Undo.into());
    let _ = set.app.update(Msg::Escape);
    assert!(!set.app.sketches(), "nothing was left to lose");
    assert_eq!(set.path(), set.source);
}

#[test]
fn keys_choose_the_tools_but_not_while_somebody_writes() {
    let mut set = Set::new("keys");
    set.open();
    let press = |set: &mut Set, letter: &str, held| {
        for msg in set.window.press(&set.app, letter, held) {
            let _ = set.app.update(msg);
        }
    };
    set.window.texts(&set.app);
    press(&mut set, "4", Modifiers::empty());
    assert_eq!(set.app.sketch().unwrap().tool, Tool::Words);
    let _ = set.app.update(Act::Down(dot(50., 50.)).into());
    press(&mut set, "2", Modifiers::empty());
    assert_eq!(set.app.sketch().unwrap().tool, Tool::Words);
    let _ = set.app.update(Act::Write("Bak".into()).into());
    let _ = set.app.update(Act::Written.into());
    press(&mut set, "z", Modifiers::COMMAND);
    assert!(set.app.sketch().unwrap().doc.is_empty());
    press(&mut set, "y", Modifiers::COMMAND);
    assert_eq!(set.app.sketch().unwrap().doc.shapes.len(), 1);
}
