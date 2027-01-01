use super::*;
use crate::{app::App, testing::Window, worker::Output};
use huddlemux_core::stream::Event;
use iced::{
    keyboard::{Modifiers, key::Named},
    widget::text_editor::Edit,
};

fn app() -> App {
    let mut a = App::new().0;
    a.tab().chat.connection = Connection::Claude;
    a.tab().chat.cwd = std::env::temp_dir();
    a
}
fn tells(a: &mut App, words: &str) {
    hears(a, a.current().turn, Event::Next(words.into()))
}
fn hears(a: &mut App, turn: u64, event: Event) {
    let _ = a.update(Msg::Wire(crate::worker::Wire {
        id: a.current().id,
        turn,
        value: Output::Notice(event),
        #[cfg(feature = "visual-test")]
        arrived: Instant::now(),
    }));
}
fn tab(a: &mut App) -> bool {
    let mut w = Window::new();
    w.focus(a);
    let sent = w.key(a, Named::Tab, Modifiers::empty());
    let took = sent
        .iter()
        .any(|m| matches!(m, Msg::Extra(extra::Act::Next)));
    for msg in sent {
        let _ = a.update(msg);
    }
    took
}

#[test]
fn tab_takes_the_words_and_only_once() {
    let mut a = app();
    assert!(a.next_words().is_none());
    tells(&mut a, "Testleri de\nçalıştır");
    assert_eq!(a.next_words(), Some("Testleri de çalıştır"));
    assert!(a.next_hint().unwrap().ends_with("Tab ile al"));
    assert!(tab(&mut a));
    assert_eq!(a.current().draft.text(), "Testleri de çalıştır");
    a.tab().draft = Content::new();
    assert!(a.next_words().is_none() && !tab(&mut a));
}
#[test]
fn a_key_or_another_turn_puts_them_away() {
    let mut a = app();
    tells(&mut a, "Devam et");
    let _ = a.update(Msg::Edit(Action::Edit(Edit::Insert('x'))));
    assert!(a.next_words().is_none());
    let _ = a.update(Msg::Edit(Action::Edit(Edit::Backspace)));
    assert!(a.current().draft.is_empty() && a.next_words().is_none());
    // Moving the caret is no answer to them.
    tells(&mut a, "Devam et");
    let _ = a.update(Msg::Edit(Action::Move(Motion::Left)));
    assert!(a.next_words().is_some());
    a.tab().turn += 1;
    assert!(a.next_words().is_none());
    // Whoever writes already is not disturbed.
    a.tab().draft = Content::with_text("taslak");
    tells(&mut a, "Devam et");
    a.tab().draft = Content::new();
    assert!(a.next_words().is_none());
}
#[test]
fn only_claude_code_is_asked_and_only_when_the_user_wants_it() {
    let mut a = app();
    assert!(a.wants_next(a.current()));
    a.tab().chat.connection = Connection::Codex;
    assert!(!a.wants_next(a.current()));
    a.tab().chat.connection = Connection::Claude;
    tells(&mut a, "Devam et");
    a.prefs.reading.next = false;
    assert!(!a.wants_next(a.current()) && a.next_words().is_none());
}
#[test]
fn long_words_end_before_the_edge_and_are_taken_whole() {
    let mut a = app();
    let long = "Bu değişiklikten sonra bütün testleri çalıştır ".repeat(6);
    tells(&mut a, &long);
    let hint = a.next_hint().unwrap();
    assert!(hint.contains('…') && hint.ends_with("Tab ile al"), "{hint}");
    let wide = measure(&hint, a.prefs.font as f32, crate::theme::face());
    assert!(wide < a.chat_width(), "{wide}");
    let _ = a.next_takes();
    assert_eq!(a.current().draft.text(), long.trim());
    tells(&mut a, &"a ".repeat(MOST));
    assert!(a.next_words().is_none());
}
/// Codex can give up a goal after its answer has ended.
#[test]
fn a_notice_between_two_turns_is_shown() {
    let mut a = app();
    let says = "Codex hedefte durdu, hedefin token bütçesi bitti.";
    let turn = a.current().turn;
    hears(&mut a, turn + 1, Event::Notice(says.into()));
    assert_eq!(a.current().notice, "", "it is of another turn");
    hears(&mut a, turn, Event::Notice(says.into()));
    assert_eq!(a.current().notice, says);
}
