use super::*;
use crate::{
    arrive, keep,
    shared::tests::Home,
    testing::Window,
    worker::{Output, Request},
};
use huddlemux_core::{chat::Chat, model::Provider, stream::Ask};
use std::sync::mpsc::{Receiver, channel};

/// A window that others find, and what Windows hears of it.
fn app(home: &Home, stays: bool) -> (App, Receiver<Order>) {
    let (mut a, _) = App::new();
    let (tx, orders) = channel();
    a.shell.line = Some(Box::new(move |order| drop(tx.send(order))));
    a.ready = true;
    a.prefs.outside.stays = stays;
    let _ = a.settle_place(arrive::tests::first(home));
    look(&mut a);
    (a, orders)
}
fn look(a: &mut App) {
    let _ = a.update(Msg::Release);
}
fn icons(orders: &Receiver<Order>) -> Vec<Option<Icon>> {
    let icon = |order| match order {
        Order::Icon(icon) => Some(icon),
        _ => None,
    };
    orders.try_iter().filter_map(icon).collect()
}
fn cross(a: &mut App) {
    let _ = a.update(keep::Event::Cross.into());
}
fn tell(a: &mut App, event: Event) {
    let _ = a.update(event.into());
}
/// A chat behind the open one, at work.
fn work(a: &mut App) {
    let chat = Chat::new(Provider::Claude, None).unwrap();
    let mut t = crate::app::Tab::new(9, chat, "Kargo takibi".into());
    t.turn = 4;
    t.busy = true;
    t.begin_attempt("Başla".into(), None);
    a.tabs.push(t);
    look(a)
}
fn ends(a: &App) -> bool {
    a.shell.line.is_none()
}
fn sees(a: &App, words: &str) -> bool {
    let texts = Window::new().texts(a);
    texts.iter().any(|t| t.contains(words))
}

#[test]
fn the_cross_closes_as_long_as_nobody_asks_for_more() {
    let home = Home::new("tray-off");
    let (mut a, orders) = app(&home, false);
    assert!(icons(&orders).is_empty());
    cross(&mut a);
    assert!(ends(&a) && !a.away());
}
#[test]
fn the_window_goes_beside_the_clock_and_comes_back() {
    let home = Home::new("tray-on");
    let (mut a, orders) = app(&home, true);
    // The icon is there before anything is closed.
    assert_eq!(icons(&orders).len(), 1);
    cross(&mut a);
    // Not before Windows has it.
    assert!(!a.away() && icons(&orders).iter().all(Option::is_some));
    tell(&mut a, Event::Icon(true));
    assert!(a.away() && !a.focused && !ends(&a));
    let said = |order| matches!(order, Order::Say(..));
    assert!(orders.try_iter().any(said));
    assert!(a.prefs.outside.told);
    // Somebody starts Ortak again: that gets this window, and no second one.
    assert!(!arrive::tests::room_for_another(&home));
    tell(&mut a, Event::Open);
    assert!(!a.away() && arrive::tests::room_for_another(&home));
    // It is only told once where the window goes.
    cross(&mut a);
    tell(&mut a, Event::Icon(true));
    assert!(a.away() && !orders.try_iter().any(said));
    tell(&mut a, Event::New);
    assert!(!a.away() && a.current().welcome());
    tell(&mut a, Event::Quit);
    assert!(ends(&a));
}
#[test]
fn without_an_icon_no_window_is_lost() {
    let home = Home::new("tray-none");
    let (mut a, orders) = app(&home, true);
    cross(&mut a);
    tell(&mut a, Event::Icon(false));
    assert!(ends(&a) && !a.away());
    drop((a, orders));
    // With something at work it asks, as it always did.
    let (mut a, orders) = app(&home, true);
    work(&mut a);
    cross(&mut a);
    tell(&mut a, Event::Icon(false));
    assert!(a.asks_stop() && !ends(&a));
    drop((a, orders));
    // Windows does not answer at all: the second cross is the usual one.
    let (mut a, orders) = app(&home, true);
    cross(&mut a);
    cross(&mut a);
    assert!(ends(&a));
    drop((a, orders));
    // The icon is gone for good.
    let (mut a, _orders) = app(&home, true);
    cross(&mut a);
    tell(&mut a, Event::Icon(true));
    tell(&mut a, Event::Lost);
    assert!(!a.away() && !ends(&a));
}
#[test]
fn the_question_offers_it_for_once() {
    let home = Home::new("tray-ask");
    let (mut a, orders) = app(&home, false);
    work(&mut a);
    cross(&mut a);
    assert!(a.asks_stop() && sees(&a, "Tepside sürdür"));
    let mut w = crate::testing::Window::new();
    let words = w.texts(&a);
    assert!(
        words
            .iter()
            .any(|t| t.starts_with("Tepside sürdürürsen yanıtlar sürer."))
    );
    // It stands at the end, where the main button of a question is.
    let place = |name: &str| words.iter().rposition(|t| t == name).unwrap();
    assert!(place("Tepside sürdür") > place("Vazgeç"));
    // Nobody has read the question yet.
    a.stay_immediately();
    assert!(a.asks_stop());
    a.stay_answer();
    assert!(!a.asks_stop());
    tell(&mut a, Event::Icon(true));
    assert!(a.away() && a.tabs.iter().any(|t| t.busy));
    assert_eq!(icons(&orders).len(), 1);
    // The setting is as it was, so the icon goes when the window is back.
    tell(&mut a, Event::Open);
    assert!(!a.prefs.outside.stays);
    assert_eq!(icons(&orders), [None]);
    // To close a chat is something else.
    let _ = a.update(Msg::Close(9));
    assert!(a.asks_stop() && !sees(&a, "Tepside sürdür"));
}
#[test]
fn the_cross_on_the_question_only_puts_the_window_away() {
    let home = Home::new("tray-cross");
    let (mut a, _orders) = app(&home, true);
    work(&mut a);
    let asked = |a: &mut App| {
        tell(a, Event::Quit);
        assert!(a.asks_stop());
        a.look_long();
    };
    asked(&mut a);
    cross(&mut a);
    tell(&mut a, Event::Icon(true));
    assert!(a.away() && !a.asks_stop() && !ends(&a));
    assert!(a.tabs.iter().any(|t| t.busy));
    // Without an icon it asks again, and nothing has stopped.
    tell(&mut a, Event::Open);
    asked(&mut a);
    cross(&mut a);
    tell(&mut a, Event::Icon(false));
    assert!(a.asks_stop() && !a.away() && !ends(&a));
    // The key puts the question away as well: when the chat is done nobody wants to quit.
    a.look_long();
    tell(&mut a, Event::Summoned(true));
    tell(&mut a, Event::Icon(true));
    a.tabs.retain(|t| !t.busy);
    look(&mut a);
    assert!(a.away() && !ends(&a));
}
#[test]
fn to_leave_from_the_icon_asks_in_the_window() {
    let home = Home::new("tray-quit");
    let (mut a, _orders) = app(&home, true);
    work(&mut a);
    cross(&mut a);
    tell(&mut a, Event::Icon(true));
    tell(&mut a, Event::Quit);
    assert!(a.asks_stop() && !a.away() && !ends(&a));
}
#[test]
fn a_window_that_comes_back_shows_the_state_anew() {
    let home = Home::new("tray-shown");
    let (mut a, orders) = app(&home, true);
    let shown = || {
        orders
            .try_iter()
            .filter(|o| matches!(o, Order::Shown))
            .count()
    };
    work(&mut a);
    tell(&mut a, Event::Open);
    assert_eq!(shown(), 0, "it was there");
    cross(&mut a);
    tell(&mut a, Event::Icon(true));
    tell(&mut a, Event::Open);
    assert_eq!(shown(), 1);
}
#[test]
fn the_icon_counts_the_chats() {
    let home = Home::new("tray-count");
    let (mut a, orders) = app(&home, true);
    let last = || icons(&orders).pop().flatten().unwrap();
    let rests = last();
    assert_eq!((rests.hint.as_str(), rests.waits), ("Huddlemux", false));
    work(&mut a);
    assert_eq!(last().hint, "Huddlemux\n1 sohbet çalışıyor");
    let ask = Ask::new("Komut", r#"{"command":"ls"}"#);
    a.tabs[1].pending.push(Request::of(9, 4, 7, ask, None));
    look(&mut a);
    let icon = last();
    assert!(icon.waits);
    assert_eq!(icon.hint, "Huddlemux\n1 sohbet seni bekliyor");
    let t = &mut a.tabs[1];
    t.pending.clear();
    let chat = Box::new(t.chat.clone());
    t.apply_output(Output::Delta("Bitti.".into()));
    t.apply_output(Output::Done(chat, Ok(())));
    look(&mut a);
    assert_eq!(last().hint, "Huddlemux\n1 yanıt hazır");
}
#[test]
fn a_session_can_begin_with_ortak_out_of_sight() {
    for (stays, away) in [(true, true), (false, false)] {
        let home = Home::new(if stays { "tray-start" } else { "tray-plain" });
        let (mut a, orders) = app(&home, stays);
        a.place = arrive::tests::with_the_session(std::mem::take(&mut a.place));
        let _ = a.first_look(true);
        look(&mut a);
        assert_eq!((a.away(), a.focused), (away, !away));
        assert_eq!(!icons(&orders).is_empty(), away);
        // Windows tells the size of a window that nobody has seen.
        assert!(a.unopened() || !away);
        tell(&mut a, Event::Open);
        let _ = a.update(crate::veil::Event::Opened(true).into());
        assert!(!a.unopened());
    }
}
#[test]
fn the_settings_have_both_switches() {
    let home = Home::new("tray-set");
    let (mut a, _orders) = app(&home, false);
    let _ = a.update(Msg::Preferences(crate::app::SettingsTab::General));
    assert!(sees(&a, "Pencere kapanınca tepside çalışmaya devam et"));
    assert!(sees(&a, "Oturum açılınca Huddlemux penceresi açılır."));
    let on = super::super::Outside {
        stays: true,
        ..Default::default()
    };
    let _ = a.update(Set::Outside(on).into());
    assert!(sees(&a, "pencere açmadan tepside bekler"));
    tell(&mut a, Event::Starts(Err("Windows bunu kaydetmedi".into())));
    assert!(sees(&a, "Windows bunu kaydetmedi"));
    // What was said once is not a choice, and coming back to the first values keeps it.
    a.prefs.outside.told = true;
    let _ = a.defaults(crate::app::SettingsTab::General);
    assert!(!a.prefs.outside.stays && a.prefs.outside.told);
    let read = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(read.outside, a.prefs.outside);
}
