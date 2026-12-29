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
    let task = a.update(Act::Go(key, None).into());
    for msg in w.carry(&a, task) {
        let _ = a.update(msg);
    }
    w.settle(&mut a);
    // It is in view now, and nothing covers it.
    assert_eq!(line(&a), None);
    let at = w.spot(&a, "3. soru").unwrap();
    assert!(at.y > 40. && at.y < 200., "{at:?}");
}

/// A running answer that two messages went into, each with more text around it than the
/// view holds.
fn steered() -> (App, Window) {
    use crate::worker::Output;
    use huddlemux_core::stream::Steering;
    let (mut a, _) = App::new();
    a.prefs.clock = false;
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    (t.turn, t.busy) = (1, true);
    t.begin_attempt("İlk soru".into(), None);
    let text = || Output::Delta("Bir satır.\n\n".repeat(60));
    t.apply_output(text());
    for word in ["Canlı soru", "Son soru"] {
        t.on_way(word.into(), None);
        t.apply_output(Output::Steering(Steering::Accepted));
        t.apply_output(text())
    }
    let mut w = Window::new();
    w.texts(&a);
    w.come_to_rest(&mut a);
    (a, w)
}
#[test]
fn a_message_that_went_into_a_running_answer_stands_above_like_any_other() {
    let (mut a, mut w) = steered();
    assert!(a.current().follow && line(&a).is_none());
    let mut told = Vec::new();
    for _ in 0..200 {
        w.wheel(&mut a, 60.);
        let now = line(&a);
        if told.last() != Some(&now) {
            told.push(now)
        }
    }
    let all = [
        Some("Son soru"),
        None,
        Some("Canlı soru"),
        None,
        Some("İlk soru"),
        None,
    ];
    let told: Vec<_> = told.iter().map(Option::as_deref).collect();
    assert_eq!(told, all);
}
#[test]
fn a_press_goes_to_the_message_inside_the_answer() {
    let (mut a, mut w) = steered();
    // It keeps its place while the answer goes on.
    let more = crate::worker::Output::Delta("Bir satır.\n\n".repeat(20));
    a.tab().apply_output(more);
    w.come_to_rest(&mut a);
    w.wheel(&mut a, 600.);
    assert_eq!(line(&a).as_deref(), Some("Son soru"));
    let own = a.current().asked_above().unwrap();
    let go = Act::Go(a.current().docs[own.doc].key, own.piece);
    let task = a.update(go.into());
    w.carry(&a, task);
    w.come_to_rest(&mut a);
    assert_eq!(line(&a), None);
    let at = w.spot(&a, "Son soru").unwrap();
    assert!(at.y > 40. && at.y < 200., "{at:?}");
}
#[test]
fn an_answer_that_takes_the_place_of_the_same_one_is_measured_again() {
    let (mut a, mut w) = steered();
    let before = a.current().docs[1].placed.clone();
    assert_eq!(before.len(), 2);
    // As after a new connection over SSH.
    let doc = &mut a.tab().docs[1];
    (doc.key, doc.placed) = (doc.key + 1_000_000, Vec::new());
    w.come_to_rest(&mut a);
    assert_eq!(a.current().docs[1].placed, before);
}
