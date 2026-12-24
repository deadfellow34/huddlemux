use super::*;
use crate::{app::Doc, testing::Window, view::El};
use iced::{Event, Point, mouse};

/// Three questions, each with an answer that is longer than the view.
fn long() -> (App, Window) {
    let (mut a, _) = App::new();
    a.prefs.clock = false;
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    for n in 1..=3 {
        t.add_doc(Doc::new(true, format!("\n{n}. soru\nikinci satır")));
        t.add_doc(Doc::new(false, "Bir satır.\n\n".repeat(60)))
    }
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    (a, w)
}
fn line(a: &App) -> Option<String> {
    let line: Option<El<'_>> = a.asked_line(a.ink());
    let texts = Window::new().read(line?);
    texts.into_iter().find(|text| text.contains("soru"))
}

#[test]
fn the_question_of_what_is_read_stands_above_and_then_the_one_before() {
    let (mut a, mut w) = long();
    // At the end there is nothing to say.
    assert!(a.current().follow && line(&a).is_none());
    let mut told = Vec::new();
    for _ in 0..200 {
        w.wheel(&mut a, 60.);
        let now = line(&a);
        // It never lies over a question that is in view.
        if let Some(now) = &now {
            let next = match now.as_str() {
                "1. soru" => "2. soru",
                "2. soru" => "3. soru",
                _ => "yok",
            };
            let spot = w.spot(&a, &format!("{next}\n"));
            let header = 52.;
            assert!(
                spot.is_none_or(|at| at.y > header + TOP + LINE),
                "{now}: {spot:?}"
            );
        }
        if told.last() != Some(&now) {
            told.push(now)
        }
    }
    let all = [
        Some("3. soru"),
        None,
        Some("2. soru"),
        None,
        Some("1. soru"),
        None,
    ];
    let told: Vec<_> = told.iter().map(Option::as_deref).collect();
    assert_eq!(told, all);
}

#[test]
fn a_press_goes_to_the_question_and_the_wheel_goes_on_over_the_line() {
    let (mut a, mut w) = long();
    w.wheel(&mut a, 600.);
    assert_eq!(line(&a).as_deref(), Some("3. soru"));
    let at = w.spot(&a, "3. soru").unwrap();
    let before = a.current().scroll;
    let delta = mouse::ScrollDelta::Pixels { x: 0., y: 90. };
    let turn = Event::Mouse(mouse::Event::WheelScrolled { delta });
    let over = mouse::Cursor::Available(Point::new(at.center_x(), at.center_y()));
    for msg in w.send(&a, &turn, over) {
        let task = a.update(msg);
        for msg in w.carry(&a, task) {
            let _ = a.update(msg);
        }
    }
    w.settle(&mut a);
    let moved = a.current().scroll - before;
    assert!((moved - 90.).abs() < 1., "{moved}");
    let key = a.current().docs[4].key;
    let task = a.update(Act::Go(key).into());
    for msg in w.carry(&a, task) {
        let _ = a.update(msg);
    }
    w.settle(&mut a);
    // It is in view now, and nothing covers it.
    assert_eq!(line(&a), None);
    let at = w.spot(&a, "3. soru").unwrap();
    assert!(at.y > 40. && at.y < 200., "{at:?}");
}
