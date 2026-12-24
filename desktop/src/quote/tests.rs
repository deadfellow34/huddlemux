use super::{part, *};
use crate::{
    app::Doc,
    open::Open,
    testing::{WINDOW, Window},
};
use iced::{
    Event, Point, Rectangle, Vector,
    advanced::widget::{Id, Operation, operation::Scrollable},
    keyboard::Modifiers,
    mouse::{self, Button, Cursor},
};

const ANSWER: &str =
    "İlk paragraf burada.\n\nİkincisi `kod` da taşır.\n\n- bir\n- iki\n\nSon paragraf uzun.";

/// Where the texts of the answers are in the window.
#[derive(Default)]
struct Parts {
    moved: Vector,
    inner: Vector,
    found: Vec<Rectangle>,
}
impl Operation for Parts {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        let outer = self.moved;
        self.moved = outer + std::mem::take(&mut self.inner);
        each(self);
        self.moved = outer
    }
    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        moved: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.inner = moved
    }
    fn container(&mut self, name: Option<&Id>, bounds: Rectangle) {
        if name == Some(&Id::new(part::NAME)) {
            self.found.push(bounds - self.moved)
        }
    }
}
fn parts(w: &mut Window, a: &App) -> Vec<Rectangle> {
    let mut parts = Parts::default();
    w.operate(a, &mut parts);
    parts.found
}
fn start(part: Rectangle) -> Point {
    part.position() + Vector::new(1., 4.)
}
fn end(part: Rectangle) -> Point {
    Point::new(part.x + part.width - 1., part.y + part.height - 4.)
}
fn app(answer: &str) -> (App, Window) {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.tab().add_doc(Doc::new(true, "Anlat".into()));
    a.tab().add_doc(Doc::new(false, answer.into()));
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    (a, w)
}
/// Moves the pointer with the button held; gives what this leads to.
fn drag(w: &mut Window, a: &mut App, from: Point, to: Point) -> Vec<Msg> {
    let events = [
        (mouse::Event::ButtonPressed(Button::Left), from),
        (mouse::Event::CursorMoved { position: to }, to),
        (mouse::Event::ButtonReleased(Button::Left), to),
    ];
    let mut all = Vec::new();
    for (event, at) in events {
        for msg in w.send(a, &Event::Mouse(event), Cursor::Available(at)) {
            all.push(msg.clone());
            let _ = a.update(msg);
        }
    }
    all
}

#[test]
fn words_are_marked_across_the_texts_of_an_answer() {
    let (mut a, mut w) = app(ANSWER);
    let p = parts(&mut w, &a);
    assert_eq!(p.len(), 5);
    drag(&mut w, &mut a, start(p[0]), end(p[1]));
    let two = "İlk paragraf burada.\n\nİkincisi kod da taşır.";
    assert_eq!(a.marked(), Some(two));
    // Upwards as well, and the points of a list stay close to each other.
    drag(&mut w, &mut a, end(p[4]), start(p[1]));
    let rest = "İkincisi kod da taşır.\n\nbir\niki\n\nSon paragraf uzun.";
    assert_eq!(a.marked(), Some(rest));
    // One text alone as before.
    drag(&mut w, &mut a, start(p[4]), end(p[4]));
    assert_eq!(a.marked(), Some("Son paragraf uzun."));
    // Whoever comes back with the pointer has left the second text again.
    let events = [
        (mouse::Event::ButtonPressed(Button::Left), start(p[0])),
        (
            mouse::Event::CursorMoved {
                position: end(p[1]),
            },
            end(p[1]),
        ),
        (
            mouse::Event::CursorMoved {
                position: end(p[0]),
            },
            end(p[0]),
        ),
        (mouse::Event::ButtonReleased(Button::Left), end(p[0])),
    ];
    for (event, at) in events {
        for msg in w.send(&a, &Event::Mouse(event), Cursor::Available(at)) {
            let _ = a.update(msg);
        }
    }
    assert_eq!(a.marked(), Some("İlk paragraf burada."));
    // Ctrl+C takes them, and a press elsewhere lets them go.
    w.press(&a, "c", Modifiers::COMMAND);
    assert!(w.taken);
    drag(&mut w, &mut a, Point::new(5., 5.), Point::new(5., 5.));
    assert_eq!(a.marked(), None);
}
#[test]
fn a_table_is_marked_cell_by_cell() {
    let (mut a, mut w) = app("| Ad | Açıklama |\n|---|---|\n| bir | ilk |\n| iki | son |");
    let p = parts(&mut w, &a);
    assert_eq!(p.len(), 6);
    drag(&mut w, &mut a, start(p[2]), end(p[4]));
    assert_eq!(a.marked(), Some("bir\tilk\niki"));
    drag(&mut w, &mut a, start(p[2]), end(p[3]));
    assert_eq!(a.marked(), Some("bir\tilk"));
}
#[test]
fn marked_words_go_into_the_message_as_a_quote() {
    let (mut a, mut w) = app(ANSWER);
    let p = parts(&mut w, &a);
    a.tab().draft = iced::widget::text_editor::Content::with_text("Bak:");
    drag(&mut w, &mut a, start(p[0]), end(p[1]));
    let keys = Modifiers::COMMAND | Modifiers::SHIFT;
    for msg in w.press(&a, "e", keys) {
        let _ = a.update(msg);
    }
    let text = "Bak:\n\n> İlk paragraf burada.\n>\n> İkincisi kod da taşır.\n\n";
    assert_eq!(a.current().draft.text(), text);
    assert_eq!(a.current().draft.cursor().position.line, 6);
    // The bar has done its work.
    assert_eq!(a.marked(), None);
    w.settle(&mut a);
    assert_eq!(a.marked(), None);
}
#[test]
fn a_side_question_is_asked_about_marked_words() {
    let (mut a, mut w) = app(ANSWER);
    let _ = a.update(Act::Aside.into());
    assert!(a.current().side.is_none() && a.toast.is_some());
    let p = parts(&mut w, &a);
    drag(&mut w, &mut a, start(p[4]), end(p[4]));
    let bar = a.marked_bar(crate::theme::Ink::new(true)).expect("the bar");
    let words = w.read(bar);
    assert_eq!(
        words,
        [
            "Mesaja ekle",
            "Yan soru sor",
            "Çevir",
            "Sadeleştir",
            "Kopyala"
        ]
    );
    let _ = a.update(Act::Aside.into());
    assert!(a.current().side.is_some() && a.sheet());
    assert!(w.texts(&a).iter().any(|text| text == "Yan soru"));
}
#[test]
fn links_open_with_a_press_and_not_at_the_end_of_marks() {
    let (mut a, mut w) = app("Önce şunu oku.\n\n[Belge](https://example.org/a)");
    let p = parts(&mut w, &a);
    let opens = |all: &[Msg]| all.iter().any(|m| matches!(m, Msg::Editor(Open::Link(_))));
    let link = p[1].center();
    assert!(opens(&drag(&mut w, &mut a, link, link)));
    assert!(!opens(&drag(&mut w, &mut a, start(p[0]), link)));
    assert!(a.marked().is_some());
    assert!(!opens(&drag(&mut w, &mut a, start(p[0]), start(p[1]))));
}
#[test]
fn marks_stay_on_their_words_while_the_chat_moves() {
    let (mut a, mut w) = app(ANSWER);
    for i in 0..40 {
        a.tab()
            .add_doc(Doc::new(i % 2 == 0, format!("Mesaj {i}\n\nve sonu")));
    }
    w.texts(&a);
    w.settle(&mut a);
    let seen = |p: &Rectangle| p.y > 80. && p.y < WINDOW.height - 200.;
    let p = parts(&mut w, &a).into_iter().find(seen).expect("a text");
    drag(&mut w, &mut a, start(p), end(p));
    let words = a.marked().expect("marked words").to_owned();
    // Messages above come into the list and others leave it.
    w.wheel(&mut a, 120.);
    w.settle(&mut a);
    assert_eq!(a.marked(), Some(&*words));
    // Far away nothing of it is left, and nothing else is marked instead.
    w.wheel(&mut a, 4000.);
    w.settle(&mut a);
    assert_eq!(a.marked(), None);
}
