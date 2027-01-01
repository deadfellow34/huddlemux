use super::*;
use crate::{
    app::Tab,
    worker::{Output, Request},
};
use huddlemux_core::{chat::Chat, model::Provider, stream::Ask};
use std::sync::mpsc::{Receiver, channel};

/// Two chats: 1 is open, 2 runs behind it. What the task bar hears comes out.
fn app() -> (App, Receiver<Order>) {
    let (mut a, _) = App::new();
    let (tx, orders) = channel();
    a.shell.line = Some(Box::new(move |order| drop(tx.send(order))));
    let chat = Chat::new(Provider::Claude, None).unwrap();
    let mut t = Tab::new(2, chat, "Kargo takibi".into());
    t.turn = 4;
    t.busy = true;
    t.begin_attempt("Başla".into(), None);
    a.tabs.push(t);
    look(&mut a);
    (a, orders)
}
fn look(a: &mut App) {
    let _ = a.update(Msg::Release);
}
/// Read the same request number that the Windows thread would answer.
pub(super) fn icon_request(orders: &Receiver<Order>) -> u64 {
    let request = |order| match order {
        Order::Icon {
            icon: Some(_),
            reply,
        } => reply,
        _ => None,
    };
    orders
        .try_iter()
        .find_map(request)
        .expect("an icon request")
}
fn fail(a: &mut App, i: usize) {
    let t = &mut a.tabs[i];
    let chat = Box::new(t.chat.clone());
    t.apply_output(Output::Done(chat, Err("Olmadı".into())));
    look(a)
}
fn bars(orders: &Receiver<Order>) -> Vec<Bar> {
    let bar = |order| match order {
        Order::Bar(bar) => Some(bar),
        _ => None,
    };
    orders.try_iter().filter_map(bar).collect()
}

#[test]
fn the_icon_says_what_runs_waits_and_failed() {
    let (mut a, orders) = app();
    assert_eq!(bars(&orders), [Bar::Runs]);
    let ask = Ask::new("Komut", r#"{"command":"ls"}"#);
    a.tabs[1].pending.push(Request::of(2, 4, 7, ask, None));
    look(&mut a);
    look(&mut a);
    assert_eq!(bars(&orders), [Bar::Waits]);
    a.tabs[1].pending.clear();
    fail(&mut a, 1);
    assert_eq!(bars(&orders), [Bar::Failed]);
    // It stays red until the user has seen that chat.
    let _ = a.update(Msg::Window(false));
    let _ = a.update(Msg::Window(true));
    assert_eq!(bars(&orders), []);
    let _ = a.update(Msg::Focus(2));
    assert_eq!(bars(&orders), [Bar::Rests]);
}
#[test]
fn a_failure_of_the_open_chat_is_red_until_the_user_comes_back() {
    let (mut a, orders) = app();
    let _ = a.update(Msg::Focus(2));
    let _ = a.update(Msg::Window(false));
    fail(&mut a, 1);
    assert_eq!(bars(&orders), [Bar::Runs, Bar::Failed]);
    let _ = a.update(Msg::Window(true));
    assert_eq!(bars(&orders), [Bar::Rests]);
}
#[test]
fn the_menu_has_the_last_projects() {
    let (mut a, orders) = app();
    let menus = || -> Vec<_> {
        let menu = |order| match order {
            Order::Projects(dirs) => Some(dirs),
            _ => None,
        };
        orders.try_iter().filter_map(menu).collect()
    };
    // Not before the settings were read.
    assert!(menus().is_empty());
    a.ready = true;
    look(&mut a);
    look(&mut a);
    assert_eq!(menus(), [Vec::<PathBuf>::new()]);
    a.prefs.recent = vec!["/projeler/kargo".into()];
    look(&mut a);
    assert_eq!(menus(), [["/projeler/kargo"].map(PathBuf::from)]);
}
