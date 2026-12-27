use super::*;
use crate::{
    app::{Doc, Menu, Page},
    data::{Library, Row},
    shortcuts::Do,
    testing::{WINDOW, Window},
};
use huddlemux_core::{chat::Chat, connection::Connection};
use iced::{
    Event, Point,
    keyboard::Modifiers,
    mouse::{self, Cursor},
};
use std::sync::Arc;

const NOW_MINUS: i64 = 3600;
const WEB: &str = if cfg!(windows) {
    "C:/proje/web"
} else {
    "/proje/web"
};
const API: &str = if cfg!(windows) {
    "C:/proje/api"
} else {
    "/proje/api"
};

fn row(conn: Connection, title: &str, dir: &str, id: &str, hours: i64) -> Row {
    let mut chat = Chat::at(conn, dir.into(), None).unwrap();
    chat.id = Some(id.into());
    Row {
        title: title.into(),
        query: String::new(),
        key: format!("{conn}:{id}"),
        chat,
        last: time::now() - hours * NOW_MINUS,
    }
}
/// An app with some chats in two projects and an empty one in front.
fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.tab().chat.cwd = WEB.into();
    a.scanning = false;
    a.library = Arc::new(Library {
        rows: vec![
            row(Connection::Codex, "Kargo rapor takip", WEB, "c1", 5),
            row(Connection::Claude, "Ödeme ekranı", WEB, "c2", 2),
            row(Connection::Claude, "Kargo takip hatası", API, "c3", 30),
        ],
        ..Default::default()
    });
    a.arrange();
    a
}
fn open(a: &mut App, level: Level, typed: &str) {
    let _ = a.update(Move::Open(level, typed.into()).into());
}
fn typed(a: &mut App, words: &str) {
    let _ = a.update(Move::Typed(words.into()).into());
}
fn titles<'a>(a: &'a App, head: &str) -> Vec<&'a str> {
    let items = a.palette.items.iter();
    items
        .filter(|i| i.head == head)
        .map(|i| i.title.as_str())
        .collect()
}
fn chosen(a: &App) -> &Item {
    &a.palette.items[a.palette.at]
}

#[test]
fn it_opens_with_suggestions_and_the_last_chats() {
    let mut a = app();
    open(&mut a, Level::All, "");
    assert_eq!(chosen(&a).title, "Yeni sohbet");
    assert!(titles(&a, "Öneriler").contains(&"Ayarlar"));
    assert_eq!(
        titles(&a, "Son sohbetler"),
        ["Ödeme ekranı", "Kargo rapor takip", "Kargo takip hatası"],
        "last used first"
    );
}

#[test]
fn the_kind_that_fits_best_stands_on_top() {
    let mut a = app();
    open(&mut a, Level::All, "");
    typed(&mut a, "kargo takip");
    assert_eq!(chosen(&a).title, "Kargo takip hatası");
    assert_eq!(titles(&a, "Sohbetler").len(), 2);
    typed(&mut a, "ayar");
    assert_eq!(chosen(&a).title, "Ayarlar");
    // The words of a chat can be spread over its title and its project.
    typed(&mut a, "kargo api");
    assert_eq!(titles(&a, "Sohbetler"), ["Kargo takip hatası"]);
    typed(&mut a, "claude odeme");
    assert_eq!(titles(&a, "Sohbetler"), ["Ödeme ekranı"]);
    typed(&mut a, "c3");
    assert_eq!(chosen(&a).title, "Kargo takip hatası");
}

#[test]
fn the_open_chat_is_found_but_never_the_first_choice() {
    let mut a = app();
    let this = a.current().id;
    let row = a.library.rows[2].clone();
    (a.tab().chat, a.tab().title) = (row.chat, row.title);
    a.tab().add_doc(Doc::new(true, "Kargo nerede?".into()));
    open(&mut a, Level::All, "");
    let last = titles(&a, "Son sohbetler");
    assert_eq!(last, ["Ödeme ekranı", "Kargo rapor takip"]);
    typed(&mut a, "kargo takip");
    let found = titles(&a, "Sohbetler");
    assert_eq!(found, ["Kargo takip hatası", "Kargo rapor takip"]);
    assert_eq!(chosen(&a).title, "Kargo rapor takip");
    let here = a.palette.items.iter().find(|i| i.end == End::Here);
    let go = here.map(|i| &i.go);
    assert!(matches!(go, Some(Go::Say(msg)) if matches!(**msg, Msg::Focus(id) if id == this)));
    // Alone it can be chosen, and the page comes back.
    typed(&mut a, "kargo takip hatası");
    assert_eq!(chosen(&a).end, End::Here);
}
#[test]
fn a_slip_helps_only_when_nothing_else_fits() {
    let mut a = app();
    open(&mut a, Level::All, "ayralar");
    assert_eq!(chosen(&a).title, "Ayarlar");
    typed(&mut a, "qwxyz");
    assert!(a.palette.items.is_empty());
    let mut w = Window::new();
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == "Eşleşme yok."), "{texts:?}");
    let _ = a.update(Move::Enter.into());
    assert!(a.palette_open(), "nothing to run");
}

#[test]
fn a_sign_in_front_leaves_only_commands() {
    let mut a = app();
    open(&mut a, Level::All, "");
    typed(&mut a, ">");
    let items = &a.palette.items;
    assert!(items.len() > 30 && items.iter().all(|i| i.head == "Komutlar"));
    typed(&mut a, "> kargo");
    assert!(a.palette.items.is_empty());
    typed(&mut a, ">tema");
    assert_eq!(chosen(&a).title, "Tema değiştir…");
}

#[test]
fn a_command_opens_a_list_and_the_way_leads_back() {
    let mut a = app();
    open(&mut a, Level::All, "");
    typed(&mut a, "tema deg");
    let _ = a.update(Move::Enter.into());
    assert_eq!(
        (a.palette.level, a.palette.typed.as_str()),
        (Level::Themes, "")
    );
    assert_eq!(chosen(&a).title, "Sistem", "the theme in use");
    // Backspace in the empty field.
    typed(&mut a, "");
    assert_eq!(
        (a.palette.level, a.palette.typed.as_str()),
        (Level::All, "tema deg")
    );
    assert_eq!(chosen(&a).title, "Tema değiştir…");
    let _ = a.update(Move::Enter.into());
    let _ = a.update(Msg::Escape);
    assert_eq!(a.palette.level, Level::All);
    let _ = a.update(Msg::Escape);
    assert!(!a.palette_open());
}

#[test]
fn a_list_that_was_opened_alone_leads_back_to_everything() {
    let mut a = app();
    open(&mut a, Level::Chats, "");
    let _ = a.update(Move::Back.into());
    assert!(a.palette_open() && a.palette.level == Level::All);
    let _ = a.update(Move::Back.into());
    assert!(a.palette_open(), "the first list stays");
    open(&mut a, Level::Chats, "");
    let _ = a.update(Msg::Escape);
    assert!(!a.palette_open(), "Escape leaves");
}

#[test]
fn two_letters_do_not_bring_the_lists_behind_commands() {
    let mut a = app();
    open(&mut a, Level::All, "te");
    let theme = |i: &Item| i.title.starts_with("Tema: ");
    assert_eq!(chosen(&a).title, "Tema değiştir…");
    assert!(!a.palette.items.iter().any(theme));
    typed(&mut a, "tema");
    assert!(a.palette.items.iter().any(theme));
}

#[test]
fn what_is_run_closes_the_palette() {
    let mut a = app();
    open(&mut a, Level::All, "koyu");
    assert_eq!(chosen(&a).title, "Tema: Koyu");
    let _ = a.update(Move::Enter.into());
    assert!(!a.palette_open() && a.prefs.theme == 1);
    open(&mut a, Level::Chats, "odeme");
    let _ = a.update(Move::Enter.into());
    assert!(!a.palette_open());
    assert_eq!(a.current().title, "Ödeme ekranı");
    open(&mut a, Level::Projects, "api");
    let _ = a.update(Move::Enter.into());
    assert_eq!(a.current().chat.cwd, std::path::Path::new(API));
    assert!(a.current().welcome());
}

#[test]
fn a_command_that_would_do_nothing_says_why() {
    let mut a = app();
    open(&mut a, Level::All, "");
    typed(&mut a, ">yaniti durdur");
    assert!(matches!(chosen(&a).go, Go::Not("Çalışan yanıt yok")));
    let _ = a.update(Move::Enter.into());
    assert!(a.palette_open(), "it stays open");
    // What can be done stands before what cannot.
    typed(&mut a, ">sohbet");
    let can: Vec<_> = a.palette.items.iter().map(Item::can).collect();
    let first_off = can.iter().position(|c| !c).unwrap();
    assert!(first_off > 0 && can[first_off..].iter().all(|c| !c));
    let _ = a.update(Msg::Escape);
    a.tab().add_doc(Doc::new(false, "Yanıt".into()));
    open(&mut a, Level::All, ">son yanit");
    assert!(chosen(&a).can());
}

#[test]
fn modes_are_offered_where_an_assistant_has_them() {
    let agy = Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity);
    let none = Some("Bu asistanda yok");
    let bare = Some("Bu sohbette araç yok");
    for (conn, mode, plan) in [
        (Connection::Codex, None, None),
        (Connection::Claude, None, None),
        // This one tells its modes itself, and has a plan mode of its own.
        (agy, None, none),
        (Connection::OpenAI, bare, none),
    ] {
        let mut a = app();
        a.tab().chat.connection = conn;
        for (words, why) in [("çalışma modu", mode), ("plan modunu", plan)] {
            open(&mut a, Level::All, words);
            let not = match chosen(&a).go {
                Go::Not(why) => Some(why),
                _ => None,
            };
            assert_eq!(not, why, "{conn:?} {words}");
        }
    }
    let mut a = app();
    let _ = a.update(Msg::Slash("/plan".into()));
    assert!(a.current().rights.plan);
}
#[test]
fn the_same_keys_close_it_and_others_change_the_list() {
    let mut a = app();
    let press = |a: &mut App, what| {
        let _ = a.update(Msg::Shortcut(Box::new(Msg::Do(what))));
    };
    press(&mut a, Do::Palette);
    assert!(a.palette_open() && a.palette.level == Level::All);
    press(&mut a, Do::Search);
    assert!(a.palette_open() && a.palette.level == Level::Chats);
    press(&mut a, Do::Search);
    assert!(!a.palette_open());
    press(&mut a, Do::Palette);
    press(&mut a, Do::NewChat);
    assert!(a.palette_open(), "the page behind it stays as it is");
    press(&mut a, Do::Palette);
    press(&mut a, Do::Model);
    assert_eq!(a.menu, Some(Menu::Model));
    press(&mut a, Do::Palette);
    assert!(a.palette_open() && a.menu.is_none());
}

#[test]
fn keys_walk_round_and_the_list_follows() {
    let mut a = app();
    open(&mut a, Level::All, ">");
    let last = a.palette.items.len() - 1;
    let _ = a.update(Move::Step(false).into());
    assert_eq!(a.palette.at, last);
    assert!(a.palette.offset > 0., "the last row is in view");
    let _ = a.update(Move::Step(true).into());
    assert_eq!((a.palette.at, a.palette.offset), (0, 0.));
    let _ = a.update(Move::Leap(false).into());
    assert_eq!(a.palette.at, 0, "a leap stops at the end");
    let _ = a.update(Msg::NextFocus(false));
    assert_eq!(a.palette.at, 1, "Tab walks too");
}

#[test]
fn chats_that_were_put_away_are_found_but_not_offered() {
    let mut a = app();
    let key = a.library.rows[1].key.clone();
    a.notes.put_away(&key, Some(time::now()));
    open(&mut a, Level::All, "");
    assert!(!titles(&a, "Son sohbetler").contains(&"Ödeme ekranı"));
    typed(&mut a, "odeme");
    assert_eq!(chosen(&a).end, End::Text("Arşivde".into()));
}

#[test]
fn a_new_scan_keeps_the_highlighted_row() {
    let mut a = app();
    open(&mut a, Level::Chats, "");
    let _ = a.update(Move::Step(true).into());
    let title = chosen(&a).title.clone();
    let mut library = (*a.library).clone();
    library
        .rows
        .insert(0, row(Connection::Codex, "Yeni gelen", WEB, "c9", 0));
    a.library = Arc::new(library);
    a.filter();
    assert_eq!(a.palette.items[0].title, "Yeni gelen");
    assert_eq!(chosen(&a).title, title);
    let _ = a.update(Move::Enter.into());
    assert_eq!(a.current().title, title, "and it opens that chat");
}

#[test]
fn only_a_moving_pointer_takes_the_highlight() {
    let mut a = app();
    open(&mut a, Level::All, "");
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    let at = w.spot(&a, "Ödeme ekranı").unwrap().center();
    let moved = Event::Mouse(mouse::Event::CursorMoved { position: at });
    let over = w.send(&a, &moved, Cursor::Available(at));
    let [Msg::Palette(Move::Over(i))] = over.as_slice() else {
        panic!("{over:?}")
    };
    let i = *i;
    let _ = a.update(Move::Over(i).into());
    assert_eq!(chosen(&a).title, "Ödeme ekranı");
    // The row knows that it is highlighted.
    assert!(w.send(&a, &moved, Cursor::Available(at)).is_empty());
    let _ = a.update(Move::Step(true).into());
    let turn = mouse::ScrollDelta::Pixels { x: 0., y: 0. };
    let still = Event::Mouse(mouse::Event::WheelScrolled { delta: turn });
    let told = w.send(&a, &still, Cursor::Available(at));
    let over = |m: &Msg| matches!(m, Msg::Palette(Move::Over(_)));
    assert!(!told.iter().any(over), "a resting pointer says nothing");
    let away = Point::new(4., 4.);
    let moved = Event::Mouse(mouse::Event::CursorMoved { position: away });
    assert!(w.send(&a, &moved, Cursor::Available(away)).is_empty());
}

#[test]
fn the_field_has_the_keyboard_and_a_click_runs_a_row() {
    let mut a = app();
    let mut w = Window::new();
    w.focus(&a);
    open(&mut a, Level::All, "");
    let mut look = iced::advanced::widget::operation::focusable::focus::<()>(FIELD.into());
    w.operate(&a, &mut look);
    let told = w.press(&a, "k", Modifiers::default());
    let typed = |m: &Msg| matches!(m, Msg::Palette(Move::Typed(s)) if s == "k");
    assert!(told.iter().any(typed), "{told:?}");
    w.click(&mut a, "Kargo rapor takip");
    assert!(!a.palette_open());
    assert_eq!(a.current().title, "Kargo rapor takip");
}

#[test]
fn pages_of_the_settings_are_found_by_what_is_on_them() {
    let mut a = app();
    open(&mut a, Level::All, "telefon");
    assert_eq!(chosen(&a).title, "Uzak erişim");
    let _ = a.update(Move::Enter.into());
    assert!(a.page == Page::Remote);
}

#[test]
fn folder_and_colour_find_both_open_and_closed_chats() {
    let mut a = app();
    let row = a.library.rows[0].clone();
    a.tab().chat = row.chat;
    a.tab().title = row.title;
    for row in &a.library.rows[..2] {
        a.notes.file(&row.key, "Denizcilik", 5);
    }
    for query in ["Mavi", "Denizcilik"] {
        open(&mut a, Level::Chats, query);
        assert_eq!(a.palette.items.len(), 2);
    }
}

#[test]
fn filtering_a_project_beyond_the_short_list_does_not_add_a_tab() {
    let mut a = app();
    a.prefs.recent = (0..16)
        .map(|i| std::path::Path::new(WEB).join(format!("extra-{i}")))
        .collect();
    let tabs = a.tabs.len();
    open(&mut a, Level::Filter, "extra-15");
    let _ = a.update(Move::Enter.into());
    assert!(a.prefs.scope.as_ref().unwrap().ends_with("extra-15"));
    assert_eq!(a.tabs.len(), tabs);
}
