use super::{
    super::{Event, tests::icon_request},
    *,
};
use crate::{app::SettingsTab, arrive, shared::tests::Home, testing::Window};
use iced::widget::text_editor::Content;
use std::sync::mpsc::{Receiver, channel};

fn app(home: &Home) -> (App, Receiver<Order>) {
    let (mut a, _) = App::new();
    let (tx, orders) = channel();
    a.shell.line = Some(Box::new(move |order| drop(tx.send(order))));
    a.ready = true;
    a.tab().chat.cwd = home.0.clone();
    let _ = a.settle_place(arrive::tests::first(home));
    (a, orders)
}
fn choose(a: &mut App, key: Key) {
    let new = super::super::Outside {
        key,
        ..a.prefs.outside.clone()
    };
    let _ = a.update(Set::Outside(new).into());
}
fn keys(orders: &Receiver<Order>) -> Vec<Key> {
    let key = |order| match order {
        Order::Key(key) => Some(key),
        _ => None,
    };
    orders.try_iter().filter_map(key).collect()
}
fn press(a: &mut App, front: bool) {
    let _ = a.update(Event::Summoned(front).into());
}
fn sees(a: &App, words: &str) -> bool {
    let texts = Window::new().texts(a);
    texts.iter().any(|t| t.contains(words))
}

#[test]
fn no_key_is_taken_before_the_user_chooses_one() {
    let home = Home::new("key-choose");
    let (mut a, orders) = app(&home);
    let _ = a.update(Msg::Preferences(SettingsTab::General));
    assert!(keys(&orders).is_empty() && sees(&a, "Her yerden çağır"));
    choose(&mut a, Key::WinO);
    assert_eq!(keys(&orders), [Key::WinO]);
    let _ = a.update(Event::Key(Key::WinO, Some(Refused::Taken)).into());
    assert!(sees(&a, "Win+Shift+O başka bir programda kullanılıyor."));
    choose(&mut a, Key::F8);
    assert!(!sees(&a, "kullanılıyor"));
    // The answer of the first choice comes late.
    let _ = a.update(Event::Key(Key::WinO, Some(Refused::Taken)).into());
    assert!(!sees(&a, "kullanılıyor"));
    choose(&mut a, Key::Off);
    assert_eq!(keys(&orders), [Key::F8, Key::Off]);
    for key in Key::ALL {
        assert_eq!(Key::read(key.name()), key);
        choose(&mut a, key);
        let read = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
        assert_eq!(read.outside.key, key);
    }
}
#[test]
fn a_window_that_nobody_finds_leaves_the_key_to_the_first() {
    let home = Home::new("key-second");
    let (mut a, orders) = app(&home);
    a.place = Default::default();
    choose(&mut a, Key::WinO);
    assert!(keys(&orders).is_empty());
    let _ = a.update(Msg::Preferences(SettingsTab::General));
    assert!(sees(&a, "ilk açtığın Huddlemux penceresini çağırır"));
    choose(&mut a, Key::Off);
    assert!(!sees(&a, "ilk açtığın Huddlemux penceresini çağırır"));
}
#[test]
fn the_key_brings_an_empty_message_and_sends_it_back() {
    let home = Home::new("key-press");
    let (mut a, _orders) = app(&home);
    a.tab().chat.id = Some("eski".into());
    let _ = a.update(Msg::Window(false));
    press(&mut a, false);
    assert_eq!(a.tabs.len(), 2);
    assert!(a.current().welcome() && a.current().chat.cwd == home.0);
    // What is written there waits for the next time, also behind another page.
    a.tab().draft = Content::with_text("Yarım");
    let _ = a.update(Msg::Preferences(SettingsTab::General));
    press(&mut a, true);
    let _ = a.update(Msg::Window(false));
    press(&mut a, false);
    assert_eq!((a.tabs.len(), a.page), (2, crate::app::Page::Chat));
    assert_eq!(a.current().draft.text().trim_end(), "Yarım");
}
#[test]
fn it_goes_back_beside_the_clock_when_the_cross_does_that() {
    let home = Home::new("key-tray");
    let (mut a, orders) = app(&home);
    a.prefs.outside.stays = true;
    press(&mut a, true);
    let _ = a.update(Event::Icon(icon_request(&orders), true).into());
    assert!(a.away());
    press(&mut a, false);
    assert!(!a.away() && a.current().welcome());
    // Windows has no icon for it: the window stays, and Ortak goes on.
    press(&mut a, true);
    let _ = a.update(Event::Icon(icon_request(&orders), false).into());
    assert!(!a.away() && a.shell.line.is_some());
    assert!(sees(&a, "bu yüzden pencere açık kaldı"));
}
