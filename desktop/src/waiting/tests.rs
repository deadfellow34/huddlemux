use super::*;
use crate::{app::Popup, testing::Window, worker::Request};
use huddlemux_core::connection::Connection;
use iced::Size;

/// Three chats of this computer; the last one is open.
fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(Size::new(1200., 700.)));
    for (i, name) in ["Bir", "İki", "Üç"].into_iter().enumerate() {
        if i > 0 {
            let _ = a.update(Msg::New(Connection::Claude));
        }
        let t = a.tab();
        t.chat.cwd = "/projeler/notlar".into();
        t.title = name.into();
        t.add_doc(crate::app::Doc::new(true, "Soru".into()))
    }
    a
}
fn asks(a: &mut App, i: usize) {
    let input = r#"{"command":"ls"}"#;
    let ask = Request::new(a.tabs[i].id, 0, 1, "Bash".into(), input.into());
    a.tabs[i].pending.push(ask)
}
fn elsewhere(key: &str, title: &str, stand: Stand) -> Row {
    Row {
        key: key.into(),
        chat: key.strip_prefix("kept:").unwrap_or_default().into(),
        stand,
        want: None,
        state: String::new(),
        agents: 0,
        since: Some(time::now() - 200),
        title: title.into(),
        project: "kargo".into(),
        place: "mac".into(),
        provider: Provider::Codex,
    }
}

#[test]
fn the_rows_say_what_the_list_says_in_the_order_of_need() {
    let mut a = app();
    a.tabs[2].busy = true;
    a.tabs[0].fresh = true;
    asks(&mut a, 1);
    let rows = a.in_window();
    let words: Vec<_> = rows
        .iter()
        .map(|s| (&*s.row.title, s.row.standing(true, a.ink()).words))
        .collect();
    assert_eq!(words[0], ("İki", "İzin bekliyor".into()));
    assert_eq!(words[1], ("Bir", "Yanıt hazır".into()));
    assert!(words[2].0 == "Üç" && words[2].1.starts_with("Çalışıyor"));
    assert_eq!((rows[0].row.home(), a.calls()), ("notlar".into(), 2));
}
#[test]
fn the_bell_shows_the_chats_of_every_window_and_leads_there() {
    let mut a = app();
    let mut w = Window::of(Size::new(1200., 700.));
    let _ = a.update(Act::Bell.into());
    assert!(a.popup == Some(Popup::Bell));
    assert!(w.texts(&a).iter().any(|t| t == "Seni bekleyen sohbet yok."));
    asks(&mut a, 0);
    let there = [
        elsewhere("tab:4", "Fatura", Stand::Failed),
        elsewhere("far:x:Claude:s", "Rapor", Stand::Runs),
    ];
    a.waiting.windows.sample("waiting-1-ab", there.to_vec());
    let texts = w.texts(&a);
    let at = |words: &str| texts.iter().position(|t| t == words);
    assert!(
        at("Bir") < at("Fatura") && at("Fatura") < at("Çalışanlar"),
        "{texts:?}"
    );
    assert!(at("Çalışanlar") < at("Rapor") && at("Çalışıyor 3dk").is_some());
    assert!(at("kargo · mac").is_some());
    let pressed = w.clicked(&a, "Fatura");
    let [Msg::Waiting(Act::Go(window, key))] = &pressed[..] else {
        panic!("{pressed:?}")
    };
    assert_eq!((&**window, &**key), ("waiting-1-ab", "tab:4"));
    // One of this window opens at once, and the list is closed.
    for msg in w.clicked(&a, "Bir") {
        let _ = a.update(msg);
    }
    assert!(a.current().title == "Bir" && a.popup.is_none());
}
#[test]
fn a_chat_that_two_windows_know_stands_there_once() {
    let mut a = app();
    let chat = a.tabs[0].chat.clone();
    let key = "Claude:kapali".to_owned();
    a.library = std::sync::Arc::new(crate::data::Library {
        rows: vec![crate::data::Row {
            title: "Kapalı".into(),
            query: "kapalı".into(),
            key: key.clone(),
            chat,
            last: time::now() - 60,
        }],
        ..Default::default()
    });
    a.notes.mark(&key, true);
    a.filter();
    let mut same = elsewhere("kept:Claude:kapali", "Kapalı", Stand::Ready);
    same.place.clear();
    a.waiting.windows.sample("waiting-1-ab", vec![same.clone()]);
    let rows = a.all_waiting();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].0.is_empty() && rows[0].1.standing(true, a.ink()).words == "Okunmadı");
    // The window that has it open knows more of it, and it is the one to go to.
    let mut open = elsewhere("tab:7", "Kapalı", Stand::Waits);
    open.chat = key.clone();
    a.waiting.windows.sample("waiting-2-ab", vec![open]);
    let rows = a.all_waiting();
    assert!(rows.len() == 1 && rows[0].0 == "waiting-2-ab" && rows[0].1.key == "tab:7");
    // What nobody opened in a week is no news any more.
    a.library = std::sync::Arc::new(crate::data::Library {
        rows: vec![crate::data::Row {
            last: time::now() - NEWS - 60,
            ..a.library.rows[0].clone()
        }],
        ..Default::default()
    });
    a.filter();
    assert!(a.in_bell().is_empty());
}
#[test]
fn another_window_brings_a_chat_of_this_one_to_the_front() {
    let mut a = app();
    let id = a.tabs[0].id;
    let _ = a.update(Act::Called(format!("tab:{id}")).into());
    assert_eq!(a.current().id, id);
    // One that is gone, or a word that is none of ours, opens nothing.
    for odd in ["tab:999", "tab:x", "/etc/passwd", ""] {
        let _ = a.update(Act::Called(odd.into()).into());
        assert_eq!(a.current().id, id, "{odd}");
    }
}
#[test]
fn the_way_to_the_next_chat_leaves_the_window_when_nothing_waits_here() {
    let mut a = app();
    let rows = vec![
        elsewhere("tab:4", "Fatura", Stand::Ready),
        elsewhere("tab:5", "Rapor", Stand::Waits),
    ];
    a.waiting.windows.sample("waiting-1-ab", rows);
    let Some(Msg::Waiting(Act::Go(_, key))) = a.call_elsewhere() else {
        panic!()
    };
    assert!(key == "tab:5" && !a.no_call());
}
#[test]
fn an_answer_is_hidden_from_nobody_when_the_list_is() {
    let mut a = app();
    a.left = false;
    (a.tabs[0].fresh, a.tabs[1].fresh) = (true, true);
    let mut w = Window::of(Size::new(1200., 700.));
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == "2 yanıt hazır"), "{texts:?}");
    a.tabs[1].unread = true;
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == "1 hata, 1 yanıt"), "{texts:?}");
    a.left = true;
    assert!(!w.texts(&a).iter().any(|t| t == "1 hata, 1 yanıt"));
}
