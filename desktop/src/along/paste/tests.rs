use super::*;
use crate::{
    app::Msg,
    pictures,
    testing::{WINDOW, Window},
};
use huddlemux_core::json;
use iced::{
    keyboard::{Modifiers, key::Named},
    widget::text_editor::Content,
};

fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a
}
/// What the clipboard gives after Ctrl+V.
fn paste(a: &mut App, text: &str) {
    let tab = a.current().id;
    let _ = a.update(pictures::Act::Text(tab, Some(text.into())).into());
}
fn long_text(lines: usize) -> String {
    let lines = (1..=lines).map(|i| format!("satır {i}"));
    lines.collect::<Vec<_>>().join("\n")
}
fn sees(a: &App, words: &str) -> bool {
    let texts = Window::new().texts(a);
    texts.iter().any(|text| text.contains(words))
}

#[test]
fn a_text_is_long_by_its_lines_or_its_letters() {
    assert!(!long(&"satır\n".repeat(LINES)));
    assert!(long(&"satır\n".repeat(LINES + 1)));
    assert!(!long(&"a".repeat(BYTES)) && long(&"a".repeat(BYTES + 1)));
    let much = |text: String| Paste::new(&text).much();
    assert_eq!(much("satır\r\n".repeat(1240)), "1.240 satır");
    assert_eq!(much("ş".repeat(9000)), "9.000 karakter");
    for (n, words) in [
        (0, "0"),
        (999, "999"),
        (1000, "1.000"),
        (1234567, "1.234.567"),
    ] {
        assert_eq!(grouped(n), words)
    }
}
#[test]
fn the_window_shows_the_beginning_of_a_long_text() {
    let paste = Paste::new("bir\niki");
    assert_eq!(paste.seen(), ("bir\niki", 0));
    let paste = Paste::new(&vec!["satır"; 1000].join("\n"));
    assert_eq!(paste.seen().1, 1000 - SEEN);
    let paste = Paste::new(&"ş".repeat(PART));
    let (seen, left) = paste.seen();
    assert!(seen.len() <= PART && left == 0);
}
#[test]
fn a_long_paste_waits_beside_the_words_and_goes_with_them() {
    let mut a = app();
    a.tab().draft = Content::with_text("Bunda hata nerede?");
    paste(&mut a, " kısa");
    assert!(a.current().along.is_empty());
    let text = long_text(130);
    paste(&mut a, &text);
    assert_eq!(
        a.current().draft.text().trim_end(),
        " kısaBunda hata nerede?"
    );
    assert!(sees(&a, "130 satır yapıştırıldı") && a.writes());
    let sent = a.current().written().text;
    let words =
        format!(" kısaBunda hata nerede?\n\nYapıştırılan metin (130 satır):\n```\n{text}\n```");
    assert_eq!(sent.trim_end(), words);
    assert!(a.current().along.size(0) >= sent.len() - " kısaBunda hata nerede?".len());
    // Without any words it can be sent as well.
    a.tab().draft = Content::new();
    assert!(a.writes() && a.current().written().text.starts_with("Yapıştırılan metin"));
}
#[test]
fn a_pasted_text_can_be_read_moved_and_removed() {
    let mut a = app();
    let mut w = Window::new();
    a.tab().draft = Content::with_text("Bak:");
    paste(&mut a, &long_text(500));
    w.settle_on(&mut a, "500 satır yapıştırıldı");
    assert!(a.sheet() && sees(&a, "Yapıştırılan metin, 500 satır"));
    assert!(sees(&a, "… 100 satır daha"));
    // Escape closes only the window.
    let _ = a.update(Msg::Escape);
    assert!(!a.sheet() && a.current().along.pastes.len() == 1);
    w.settle_on(&mut a, "500 satır yapıştırıldı");
    w.click(&mut a, "Çıkar");
    assert!(!a.sheet() && a.current().along.is_empty());
    let toast = a.toast.as_ref().expect("a way back");
    assert!(format!("{toast:?}").contains("1 yapıştırılan metin silindi."));
    w.click(&mut a, "Geri al");
    assert_eq!(a.current().along.told(), "1 yapıştırılan metin");
    w.settle_on(&mut a, "500 satır yapıştırıldı");
    w.click(&mut a, "Kutuya yaz");
    let draft = a.current().draft.text();
    assert!(draft.starts_with("Bak:\n\nsatır 1\n") && draft.trim_end().ends_with("satır 500"));
    assert!(!a.sheet() && a.current().along.is_empty());
}
#[test]
fn a_command_keeps_a_long_text_in_the_box() {
    let mut a = app();
    a.tab().draft = Content::with_text("/ask claude ");
    paste(&mut a, &long_text(200));
    assert!(a.current().along.is_empty());
    assert_eq!(a.current().draft.line_count(), 200);
    // The keys that always paste into the box.
    let mut a = app();
    let mut w = Window::new();
    w.focus(&a);
    let sent = w.press(&a, "v", Modifiers::COMMAND | Modifiers::SHIFT);
    let plain = |m: &Msg| matches!(m, Msg::Picture(pictures::Act::Plain));
    assert!(sent.iter().any(plain), "{sent:?}");
    let tab = a.current().id;
    let _ = a.update(pictures::Act::Typed(tab, Some(long_text(200))).into());
    assert!(a.current().along.is_empty() && a.current().draft.line_count() == 200);
    let _ = w.key(&a, Named::Escape, Modifiers::empty());
}
#[test]
fn a_message_that_is_too_long_says_so_before_it_is_sent() {
    let mut a = app();
    paste(&mut a, &"uzun bir satır\n".repeat(8000));
    assert!(!a.writes());
    assert!(sees(&a, "en fazla 96 KiB olabilir"));
    // What is no text for a message at all is not taken.
    paste(&mut a, &"a".repeat(MOST + 1));
    assert!(a.current().along.pastes.len() == 1 && a.toast.is_some());
    for _ in 0..COUNT + 3 {
        paste(&mut a, &long_text(150));
    }
    assert_eq!(a.current().along.pastes.len(), COUNT);
}
#[test]
fn pasted_texts_are_kept_with_the_draft() {
    let mut along = crate::along::sample("Bu ne?");
    along.lay(Paste::new("a \"b\"\n\tc"));
    along.lay(Paste::new(&long_text(150)));
    assert_eq!(along.told(), "1 satır notu ve 2 yapıştırılan metin");
    let kept = along.encode();
    let read = Along::decode(&json::parse(kept.as_bytes()).unwrap());
    assert_eq!(read.spoken("x".into()), along.spoken("x".into()));
    assert_eq!(read.told(), along.told());
    // Where there is too little room the notes stay longest.
    let room = along.size(0) - 200;
    assert_eq!(
        along.clone().within(room).told(),
        "1 satır notu ve 1 yapıştırılan metin"
    );
    let notes = crate::along::sample("Bu ne?").size(0);
    assert_eq!(along.clone().within(notes).told(), "1 satır notu");
    assert!(along.clone().within(10).is_empty());
    // Two windows had the same text.
    assert_eq!(along.clone().join(read).told(), along.told());
}
