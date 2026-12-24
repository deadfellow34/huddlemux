use super::*;
use crate::{
    app::Popup,
    data::{Library, Row},
    palette::{Level, Move},
    shared::tests::Home,
    testing::{Window, run},
    worker::Request,
};
use huddlemux_core::{chat::Chat, connection::Connection};
use std::sync::Arc;

const KEY: &str = "Codex · ChatGPT:kargo";

/// One chat with a name in the archive, open and in view.
fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    let mut chat = Chat::at(Connection::Codex, std::env::temp_dir(), None).unwrap();
    chat.id = Some("kargo".into());
    let row = Row {
        title: "Kargo takibi".into(),
        query: String::new(),
        key: KEY.into(),
        chat: chat.clone(),
        last: 100,
    };
    a.library = Arc::new(Library {
        rows: vec![row],
        ..Library::default()
    });
    a.ready = true;
    let t = a.tab();
    (t.chat, t.title) = (chat, "Kargo takibi".into());
    a.arrange();
    a
}
fn toast(a: &App) -> String {
    format!("{:?}", a.toast)
}

#[test]
fn the_menu_and_the_palette_offer_it() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(Msg::Popup(Some(Popup::Chat)));
    w.click(&mut a, TITLE);
    assert!(a.alone.asked.contains(KEY) && a.popup.is_none());
    // Pressed twice, it opens one window.
    let which = a.this_chat();
    assert_eq!(a.no_window(which), Some("Penceresi açılıyor"));
    let _ = a.update(Act::Called(KEY.into(), Found::None).into());
    assert!(toast(&a).contains("“Kargo takibi” ayrı pencerede açılıyor."));
    assert!(a.chat_named(KEY).tab.is_none(), "its window has it");
    assert!(
        a.chat_named(KEY).row.is_some(),
        "and the list still says so"
    );
    let _ = a.update(Act::Sent(KEY.into(), Ok(())).into());
    // From the palette, for a chat that is in view again.
    let _ = a.update(Msg::Open(0));
    let _ = a.update(Move::Open(Level::All, "ayri pencere".into()).into());
    let _ = a.update(Move::Enter.into());
    assert!(a.alone.asked.contains(KEY));
}
#[test]
fn a_failed_start_brings_the_chat_back_and_says_why() {
    let mut a = app();
    let which = a.this_chat();
    let _ = a.update(Act::Open(which).into());
    let _ = a.update(Act::Called(KEY.into(), Found::None).into());
    let _ = a.update(Act::Sent(KEY.into(), Err("Çıkış kodu 7.".into())).into());
    assert_eq!(a.current().title, "Kargo takibi");
    let said = toast(&a);
    assert!(
        said.contains("açılamadı, burada duruyor. Çıkış kodu 7."),
        "{said}"
    );
    assert_eq!(a.no_window(a.this_chat()), None, "it can be tried again");
}
#[test]
fn a_chat_that_is_open_elsewhere_stays_as_it_is_here() {
    let mut a = app();
    let which = a.this_chat();
    let _ = a.update(Act::Open(which).into());
    let _ = a.update(Act::Called(KEY.into(), Found::Came).into());
    assert!(toast(&a).contains("öne getirildi"));
    assert_eq!(a.current().title, "Kargo takibi");
}
#[test]
fn a_chat_with_something_going_on_says_why_it_stays() {
    let mut a = app();
    let mut w = Window::new();
    let which = a.this_chat();
    assert_eq!(a.no_window(which), None);
    a.tab().busy = true;
    let why = "Yanıt sürerken yapılamaz";
    let _ = a.update(Msg::Popup(Some(Popup::Chat)));
    assert!(w.texts(&a).iter().any(|text| text == why));
    let _ = a.update(Act::Open(which).into());
    assert!(a.alone.asked.is_empty() && toast(&a).contains(why));
    let ask = Request::new(a.current().id, 0, 4, "Bash".into(), "{}".into());
    a.tab().pending.push(ask);
    assert_eq!(a.no_window(which), Some("Önce sorulan isteği yanıtla"));
    a.tab().pending.clear();
    a.tab().busy = false;
    // An answer that begins while the other windows are being asked.
    let _ = a.update(Act::Open(which).into());
    a.tab().busy = true;
    let _ = a.update(Act::Called(KEY.into(), Found::None).into());
    assert!(a.current().title == "Kargo takibi" && toast(&a).contains(why));
    a.tab().busy = false;
    a.tab().chat.id = None;
    a.library = Default::default();
    a.arrange();
    assert_eq!(a.no_window(a.this_chat()), Some("Önce bir mesaj gönder"));
}
#[test]
fn a_run_is_only_for_the_name_of_a_chat() {
    let run = |first: &str, rest: &[&str]| {
        let rest: Vec<_> = rest.iter().map(|s| (*s).to_owned()).collect();
        arrive(Some(first), &rest).map(|own| own.is_ok())
    };
    assert_eq!(run("--ssh", &[KEY]), None);
    assert_eq!(run("--chat", &[]), None);
    assert_eq!(run("--chat", &[KEY]), Some(false), "tests open no window");
}
#[test]
fn the_window_that_is_there_hears_that_it_is_wanted() {
    let home = Home::new("alone");
    let wait = LOOK * 10;
    assert_eq!(call(&home.0, KEY, wait), Found::None);
    let own = enter(&home.0, KEY).ok().unwrap();
    assert_eq!(enter(&home.0, KEY).err(), Some(THERE), "one for each chat");
    assert!(enter(&home.0, "Codex · ChatGPT:rapor").is_ok());
    let dir = home.0.clone();
    let asked = thread::spawn(move || call(&dir, KEY, wait));
    let file = Post::call(&home.0, &place(KEY));
    let since = Instant::now();
    while crate::post::answer(&file).is_none() {
        assert!(since.elapsed() < wait, "nobody called");
        thread::sleep(LOOK / 20)
    }
    assert_eq!(asked.join().unwrap(), Found::Came);
    assert_eq!(call(&home.0, KEY, LOOK / 4), Found::Deaf);
    assert!(!file.exists(), "the call does not stay");
    // It shows its chat, also when that was closed there.
    let mut a = app();
    let _ = a.alone_enter(own);
    assert_eq!(
        a.no_window(a.this_chat()),
        Some("Bu pencere zaten onun için açıldı")
    );
    let _ = a.update(Msg::Close(0));
    assert!(a.chat_named(KEY).tab.is_none());
    let _ = a.update(Act::Show.into());
    assert_eq!(a.current().title, "Kargo takibi");
    a.alone.own = None;
    assert_eq!(call(&home.0, KEY, wait), Found::None);
}

#[test]
fn a_chat_that_has_a_window_is_shown_there_and_not_here() {
    let home = Home::new("alone-shown");
    let there = || Some(home.0.clone());
    let mut a = app();
    let id = a.current().id;
    let _ = a.update(Msg::Close(id));
    assert!(a.shown_in(there(), 0).is_none());
    assert!(!home.0.exists(), "a look leaves nothing behind");
    let own = enter(&home.0, KEY).ok().unwrap();
    let file = Post::call(&home.0, &place(KEY));
    let hears = thread::spawn(move || {
        while crate::post::answer(&file).is_none() {
            thread::sleep(LOOK / 20)
        }
    });
    let _ = a.update(Move::Open(Level::Chats, String::new()).into());
    let shown = a.shown_in(there(), 0).unwrap();
    assert!(!a.palette_open());
    let said = toast(&a);
    assert!(
        said.contains("“Kargo takibi” kendi penceresinde açık"),
        "{said}"
    );
    let alone = |msg: &Msg| matches!(msg, Msg::Alone(_));
    run(&mut a, shown, alone);
    hears.join().unwrap();
    assert!(a.chat_named(KEY).tab.is_none());
    // The window itself opens its chat again.
    let mut b = app();
    let _ = b.alone_enter(own);
    assert!(b.shown_in(there(), 0).is_none());
    // One that is just being closed hears nothing. Then the chat opens here.
    let shown = a.shown_in(there(), 0).unwrap();
    let mut own = b.alone.own.take().unwrap();
    own.post.hush();
    let ends = thread::spawn(move || {
        thread::sleep(LOOK / 4);
        drop(own)
    });
    run(&mut a, shown, alone);
    ends.join().unwrap();
    assert!(a.current().title == "Kargo takibi" && a.toast.is_none());
}
#[test]
fn a_chat_on_its_way_to_a_window_does_not_open_here() {
    let mut a = app();
    let which = a.this_chat();
    let _ = a.update(Act::Open(which).into());
    let _ = a.update(Act::Called(KEY.into(), Found::None).into());
    let _ = a.update(Msg::Open(0));
    assert!(a.chat_named(KEY).tab.is_none());
    assert!(toast(&a).contains("“Kargo takibi” ayrı pencerede açılıyor."));
    // Words that were found in it are not looked for in another chat.
    let _ = a.update(crate::find::Ask::In(KEY.into(), "kargo".into()).into());
    assert!(a.chat_named(KEY).tab.is_none() && a.current().find.is_none());
}
