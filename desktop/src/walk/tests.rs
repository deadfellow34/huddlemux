use super::*;
use crate::{app::Doc, testing::Window};

const HEAD: f32 = crate::header::HEADER_H;

/// Twenty questions with answers of different lengths, at its end.
fn long() -> (App, Window) {
    let (mut a, _) = App::new();
    a.prefs.clock = false;
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    for n in 0..20 {
        t.add_doc(Doc::new(true, format!("Soru {n}.\n\nikinci satır")));
        t.add_doc(Doc::new(false, "Bir satır.\n\n".repeat(4 + n % 6)))
    }
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    assert!(a.current().follow);
    (a, w)
}
/// Presses a key while the message box has the keyboard.
fn key(a: &mut App, w: &mut Window, key: Named, m: Modifiers) {
    for msg in w.key(a, key, m) {
        let task = a.update(msg);
        w.carry(a, task);
    }
    w.settle(a)
}
fn focused(w: &mut Window, a: &App) {
    w.carry(a, crate::app::focus());
}
/// The question at the top of the view.
fn top(a: &App, w: &mut Window) -> Option<usize> {
    (0..20).find(|n| {
        let spot = w.spot(a, &format!("Soru {n}."));
        spot.is_some_and(|at| (0. ..90.).contains(&(at.y - HEAD)))
    })
}

#[test]
fn pages_turn_while_the_box_is_empty() {
    let (mut a, mut w) = long();
    focused(&mut w, &a);
    let none = Modifiers::empty();
    key(&mut a, &mut w, Named::PageUp, none);
    let page = a.current().scroll;
    assert!(!a.current().follow && page > 100., "{page}");
    key(&mut a, &mut w, Named::PageUp, none);
    assert!(a.current().scroll > page + 100.);
    key(&mut a, &mut w, Named::Home, none);
    assert!(w.spot(&a, "Soru 0.").is_some_and(|at| at.y < 200.));
    key(&mut a, &mut w, Named::PageDown, none);
    assert!(w.spot(&a, "Soru 0.").is_none_or(|at| at.y < HEAD));
    key(&mut a, &mut w, Named::End, none);
    assert!(a.current().follow);
    // In a message they move the caret.
    a.tab().draft = iced::widget::text_editor::Content::with_text("Taslak");
    key(&mut a, &mut w, Named::PageUp, none);
    key(&mut a, &mut w, Named::Home, none);
    assert!(a.current().follow && a.current().scroll < 1.);
}
#[test]
fn alt_and_an_arrow_go_from_one_question_to_the_next() {
    let (mut a, mut w) = long();
    focused(&mut w, &a);
    // A message that is being written stays as it is.
    a.tab().draft = iced::widget::text_editor::Content::with_text("Taslak");
    let up = |a: &mut App, w: &mut Window| key(a, w, Named::ArrowUp, Modifiers::ALT);
    let down = |a: &mut App, w: &mut Window| key(a, w, Named::ArrowDown, Modifiers::ALT);
    up(&mut a, &mut w);
    let first = top(&a, &mut w).expect("a question at the top");
    for n in 1..=3 {
        up(&mut a, &mut w);
        assert_eq!(top(&a, &mut w), Some(first - n));
    }
    down(&mut a, &mut w);
    assert_eq!(top(&a, &mut w), Some(first - 2));
    assert_eq!(a.current().draft.text().trim_end(), "Taslak");
    // The last ones cannot stand at the top any more: the end is shown.
    for _ in 0..8 {
        down(&mut a, &mut w)
    }
    assert!(a.current().scroll < 1.);
}
#[test]
fn a_letter_typed_with_altgr_is_no_step() {
    let altgr = Modifiers::CTRL | Modifiers::ALT;
    let up = Key::Named(Named::ArrowUp);
    assert_eq!(pressed(&up, altgr, true), None);
    assert_eq!(pressed(&up, Modifiers::ALT, false), Some(Act::Own(false)));
    let q = Key::Character("q".into());
    assert_eq!(pressed(&q, Modifiers::ALT, true), None);
    let home = Key::Named(Named::Home);
    assert_eq!(pressed(&home, Modifiers::empty(), false), None);
    assert_eq!(pressed(&home, Modifiers::SHIFT, true), None);
}
#[test]
fn the_keys_are_left_to_what_stands_in_front_of_the_chat() {
    let (mut a, _) = long();
    assert!(a.walks());
    let _ = a.update(Msg::Page(Page::Settings));
    assert!(!a.walks());
    let _ = a.update(Msg::Page(Page::Chat));
    let _ = a.update(crate::palette::Move::Open(crate::palette::Level::All, String::new()).into());
    assert!(!a.walks());
}
#[test]
fn a_question_is_found_in_the_list_of_ones_own() {
    let (mut a, mut w) = long();
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    let _ = a.update(Msg::Popup(Some(crate::app::Popup::Chat)));
    w.texts(&a);
    w.settle(&mut a);
    w.click(&mut a, TITLE);
    let shown = w.texts(&a);
    let at = |words: &str| shown.iter().position(|t| t == words);
    // The last one is on top, and only its first line is there.
    assert!(a.palette_open(), "{shown:?}");
    assert!(at("Soru 19.").unwrap() < at("Soru 18.").unwrap());
    let _ = a.update(crate::palette::Move::Typed("soru 3".into()).into());
    let task = a.update(crate::palette::Move::Enter.into());
    w.carry(&a, task);
    assert!(!a.palette_open() && !a.current().follow);
    w.settle(&mut a);
    assert!(w.spot(&a, "Soru 3.").is_some());
}
/// An older part of the chat has come.
fn comes(a: &mut App, messages: &[(bool, &str)], end: Option<u64>) {
    let t = a.current();
    let doc = |&(user, text): &(bool, &str)| Doc::new(user, text.into());
    let docs = messages.iter().map(doc).collect();
    let page = crate::app::History {
        homeless: false,
        chat: t.chat.clone(),
        docs: crate::story::past::Page::new(docs),
        end,
        log: None,
    };
    let (id, seq) = (t.id, t.history_gen);
    let _ = a.update(Msg::Loaded(id, seq, Ok(Box::new(page))));
}
fn titles(a: &App) -> Vec<&str> {
    a.palette.items.iter().map(|i| i.title.as_str()).collect()
}
#[test]
fn the_list_says_what_is_missing_and_reads_it() {
    use crate::palette::Move;
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    let t = a.tab();
    t.chat.source = Some("/yok/kayit.jsonl".into());
    t.add_doc(Doc::new(false, "Yanıt".into()));
    t.end = Some(9000);
    // None of the user is in the part that was read.
    assert_eq!(a.no_own(), None);
    let _ = a.update(Move::Open(Level::Own, String::new()).into());
    assert_eq!(titles(&a), [LOAD]);
    let mut w = Window::new();
    let shown = w.texts(&a);
    assert!(shown.iter().any(|t| t == "Bu liste henüz tam değil"));
    let _ = a.update(Move::Enter.into());
    assert!(a.palette_open() && a.current().loading);
    assert_eq!(titles(&a), ["Önceki mesajlar yükleniyor…"]);
    // Only work of the assistant came, so it reads on by itself.
    comes(&mut a, &[(false, "Adım")], Some(6000));
    assert!(a.current().loading && a.palette_open());
    comes(
        &mut a,
        &[(true, "Ortadaki soru"), (false, "Yanıt")],
        Some(3000),
    );
    assert!(!a.current().loading);
    assert_eq!(titles(&a), ["Ortadaki soru", LOAD]);
    assert_eq!(a.palette.at, 0, "what has come is where the row was");
    // Words that are not there yet still lead to the rest.
    let _ = a.update(Move::Typed("ilk".into()).into());
    assert_eq!(titles(&a), [LOAD]);
    let _ = a.update(Move::Enter.into());
    comes(&mut a, &[(true, "İlk soru")], None);
    assert_eq!(titles(&a), ["İlk soru"]);
    let task = a.update(Move::Enter.into());
    w.carry(&a, task);
    assert!(!a.palette_open() && a.current().docs[0].raw == "İlk soru");
}
#[test]
fn a_part_that_cannot_be_read_is_not_tried_again_and_again() {
    use crate::palette::Move;
    let (mut a, _) = long();
    let t = a.tab();
    t.chat.source = Some("/yok/kayit.jsonl".into());
    t.end = Some(9000);
    let _ = a.update(Move::Open(Level::Own, String::new()).into());
    assert_eq!(titles(&a).len(), 21);
    let _ = a.update(Move::Run(20).into());
    let (id, seq) = (a.current().id, a.current().history_gen);
    let _ = a.update(Msg::Loaded(id, seq, Err("Okunamadı.".into())));
    assert!(!a.current().loading && a.palette_open());
    assert_eq!(titles(&a)[20], LOAD);
    // While an answer runs nothing older can be read.
    a.tab().busy = true;
    let _ = a.update(Msg::Release);
    assert!(matches!(a.palette.items[20].go, Go::Not(_)));
}
#[test]
fn an_empty_chat_has_no_messages_to_list() {
    let (a, _) = App::new();
    assert_eq!(a.no_own(), Some("Sohbet henüz boş"));
    assert_eq!(line("\n  \n  İlk satır  \nikinci"), "İlk satır");
    assert_eq!(line("  \n"), "Görsel");
}
/// A question, and an answer with a message in its middle.
fn steered() -> (App, Window) {
    use crate::worker::Output;
    use huddlemux_core::stream::Steering;
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    a.prefs.clock = false;
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    (t.turn, t.busy) = (1, true);
    t.begin_attempt("Soru 0.".into(), None);
    t.apply_output(Output::Delta("Bir satır.\n\n".repeat(60)));
    t.on_way("Soru 1.".into(), None);
    t.apply_output(Output::Steering(Steering::Accepted));
    t.apply_output(Output::Delta("Bir satır.\n\n".repeat(60)));
    let mut w = Window::new();
    w.texts(&a);
    w.come_to_rest(&mut a);
    (a, w)
}
#[test]
fn a_message_inside_an_answer_is_a_step_of_its_own() {
    let (mut a, mut w) = steered();
    let mut step = |a: &mut App, down: bool| {
        let task = a.walk(Act::Own(down));
        w.carry(a, task);
        w.come_to_rest(a);
        top(a, &mut w)
    };
    assert_eq!(step(&mut a, false), Some(1));
    assert_eq!(step(&mut a, false), Some(0));
    assert_eq!(step(&mut a, true), Some(1));
    // After the last one comes the end.
    step(&mut a, true);
    assert!(a.current().follow);
}
#[test]
fn the_list_leads_to_the_message_and_not_to_the_top_of_its_answer() {
    let (mut a, mut w) = steered();
    let _ = a.update(crate::palette::Move::Open(Level::Own, String::new()).into());
    assert_eq!(titles(&a), ["Soru 1.", "Soru 0."]);
    let task = a.update(crate::palette::Move::Enter.into());
    w.carry(&a, task);
    w.come_to_rest(&mut a);
    assert_eq!(top(&a, &mut w), Some(1));
}
