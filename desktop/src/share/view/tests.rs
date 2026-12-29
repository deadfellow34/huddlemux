//! The page that shares this computer, used the way a person uses it. The
//! chats, requests and devices are real ones; only the network is missing.
use super::*;
use crate::{ssh::Access, testing::Window};
use huddlemux_core::chat::Chat;

/// Two chats of this computer and one of another.
fn app() -> App {
    let mut a = App::new().0;
    for title in ["Kargo takibi", "Sürüm notları"] {
        let _ = a.update(Msg::New(Connection::Claude));
        let dir = std::env::temp_dir().join("magaza");
        a.tab().chat = Chat::at(Connection::Claude, dir, None).unwrap();
        a.tab().title = title.into();
        // A chat that was used is not taken for the next one.
        a.tab()
            .add_doc(crate::app::Doc::new(true, "Merhaba".into()));
    }
    a.tabs.retain(|t| !t.chat.cwd.as_os_str().is_empty());
    a.active = 0;
    a.far("Ofis", "/srv/proje".into());
    a.tab().title = "Uzaktaki sohbet".into();
    a.active = 0;
    a
}
fn does(a: &mut App, v: Control) {
    let _ = a.update(msg(v));
}
fn open(a: &mut App) {
    let _ = a.update(crate::ssh::page(Access::Share));
}
fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|t| t.contains(words))
}
fn told(a: &App) -> String {
    a.toast
        .as_ref()
        .map(|t| format!("{t:?}"))
        .unwrap_or_default()
}

#[test]
fn only_chats_that_were_chosen_are_shared() {
    let mut a = app();
    let mut w = Window::new();
    open(&mut a);
    assert!(has(&w.texts(&a), "Paylaşımı hazırla"));
    a.share_offer();
    let texts = w.texts(&a);
    assert!(has(&texts, "Kargo takibi") && has(&texts, "Sürüm notları"));
    assert!(!has(&texts, "Uzaktaki sohbet"));
    assert!(has(&texts, "Henüz sohbet seçilmedi"));
    assert!(w.clicked(&a, "Paylaşımı başlat").is_empty());
    w.click(&mut a, "Sürüm notları");
    assert!(has(&w.texts(&a), "1 sohbet seçili"));
    assert_eq!(a.remote.live.selected, [a.tabs[1].id]);
    assert_eq!(w.clicked(&a, "Paylaşımı başlat").len(), 1);
    w.click(&mut a, "Sürüm notları");
    assert!(a.remote.live.selected.is_empty());
    // Whoever gives up starts from the beginning.
    w.click(&mut a, "Vazgeç");
    assert!(has(&w.texts(&a), "Paylaşımı hazırla"));
}
#[test]
fn a_request_is_told_once_and_only_where_it_is_not_seen() {
    let mut a = app();
    let mut w = Window::new();
    a.tabs.pop();
    a.share_open();
    let _ = a.update(Msg::Tick);
    assert_eq!(told(&a), "");
    assert!(has(&w.texts(&a), "Paylaşım açık"));
    a.share_ask("bir", "482913", 5);
    let _ = a.update(Msg::Tick);
    assert!(told(&a).contains("Bir cihaz sohbetlerini görmek istiyor."));
    assert!(told(&a).contains("Göster"));
    let texts = w.texts(&a);
    assert!(has(&texts, "Eşleşme isteği") && !has(&texts, "Paylaşım açık"));
    a.toast = None;
    let _ = a.update(Msg::Tick);
    assert_eq!(told(&a), "", "it was told already");
    // The next one comes while the page is in view.
    open(&mut a);
    a.share_ask("iki", "100200", 1);
    let _ = a.update(Msg::Tick);
    assert_eq!(told(&a), "");
    let texts = w.texts(&a);
    for words in ["482 913", "100 200", "iPhone", "Eşleştir"] {
        assert!(has(&texts, words), "{words}: {texts:?}")
    }
    let _ = a.update(Msg::SettingsDone);
    let _ = a.update(Msg::Tick);
    assert_eq!(told(&a), "", "it was seen already");
    for id in ["bir", "iki"] {
        does(&mut a, Decide(id.into(), false))
    }
    assert!(has(&w.texts(&a), "Paylaşım açık"));
}
#[test]
fn a_request_that_is_over_is_not_asked_about() {
    let mut a = app();
    a.tabs.pop();
    a.share_open();
    a.share_ask("bir", "482913", PAIR.as_secs() + 1);
    // Also in the moment before the next tick clears it away.
    assert!(!a.remote.live.asked());
    open(&mut a);
    assert!(!has(&Window::new().texts(&a), "482 913"));
    // A late yes lets nobody in.
    does(&mut a, Decide("bir".into(), true));
    let _ = a.update(Msg::SettingsDone);
    let _ = a.update(Msg::Tick);
    assert_eq!(told(&a), "");
    let hub = a.remote.live.hub.clone().unwrap();
    assert!(hub.0.lock().unwrap().pending.is_empty());
}
#[test]
fn a_device_gets_what_the_switches_say_and_the_next_one_nothing() {
    let mut a = app();
    a.tabs.pop();
    a.share_open();
    a.share_ask("bir", "482913", 5);
    a.share_ask("iki", "100200", 5);
    does(&mut a, Grant("bir".into(), Right::Cancel));
    does(&mut a, Decide("iki".into(), true));
    does(&mut a, Decide("bir".into(), true));
    let hub = a.remote.live.hub.clone().unwrap();
    let s = hub.0.lock().unwrap();
    let given = |id: &str| says(s.pending[id].approved.unwrap());
    assert_eq!(given("bir"), "İzler ve yanıtı durdurur");
    assert_eq!(given("iki"), "Yalnızca izler");
}
#[test]
fn the_rights_of_a_device_change_after_pairing() {
    let mut a = app();
    let mut w = Window::new();
    a.tabs.pop();
    a.share_open();
    a.share_device("a1b2c3d4", Rights::default(), 3);
    a.share_device("9f8e7d6c", Rights::default(), 700);
    open(&mut a);
    let texts = w.texts(&a);
    let same = texts.iter().filter(|t| *t == "Mac veya iPad").count();
    assert!(same == 2 && has(&texts, "Son görülme 11dk önce"));
    // Its code stands nowhere on the phone, so it tells nothing.
    assert!(!has(&texts, "a1b2c3") && has(&texts, "Eşleşme "));
    assert!(!has(&texts, "Yanıtı durdursun"));
    does(&mut a, Device("a1b2c3d4".into()));
    assert!(has(&w.texts(&a), "Yanıtı durdursun"));
    does(&mut a, Allow("a1b2c3d4".into(), Right::Cancel));
    let rights = |a: &App, id: &str| {
        let hub = a.remote.live.hub.as_ref().unwrap();
        hub.0.lock().unwrap().devices[id].rights
    };
    assert_eq!(says(rights(&a, "a1b2c3d4")), "İzler ve yanıtı durdurur");
    assert_eq!(says(rights(&a, "9f8e7d6c")), "Yalnızca izler");
    does(&mut a, Allow("a1b2c3d4".into(), Right::Cancel));
    assert_eq!(says(rights(&a, "a1b2c3d4")), "Yalnızca izler");
    // Pressed again it is put away.
    does(&mut a, Device("a1b2c3d4".into()));
    assert!(!has(&w.texts(&a), "Yanıtı durdursun"));
    does(&mut a, Remove("a1b2c3d4".into()));
    let left = w.texts(&a);
    assert_eq!(left.iter().filter(|t| *t == "Erişimi kes").count(), 1);
}
#[test]
fn closing_while_shared_asks_every_time() {
    let mut a = app();
    let mut w = Window::new();
    a.tabs.pop();
    a.share_open();
    // The share is there as long as this waits.
    a.share_ask("bir", "482913", 5);
    let asked = "Huddlemux kapatılsın mı?";
    let quit = |a: &mut App, w: &mut Window| {
        let _ = a.update(Msg::Quit);
        assert!(a.remote.live.asked(), "it closed without a question");
        let texts = w.texts(a);
        for words in [asked, "Paylaşım", "Bağlı cihaz yok", "erişimi kesilir"] {
            assert!(has(&texts, words), "{words}: {texts:?}");
        }
    };
    let page = a.page;
    quit(&mut a, &mut w);
    // No, said in each way there is. The page behind it stays.
    let _ = a.update(Msg::Shortcut(Box::new(Msg::Escape)));
    assert!(a.page == page && !has(&w.texts(&a), asked));
    a.share_device("a1b2c3d4", Rights::default(), 3);
    let _ = a.update(Msg::Quit);
    assert!(has(&w.texts(&a), "1 cihaz bağlı"));
    a.ask_answer(false);
    assert!(!has(&w.texts(&a), asked) && a.remote.hosted());
    let _ = a.update(Msg::Quit);
    assert!(a.asks_stop(), "it asks again");
    a.ask_answer(true);
    assert!(!a.remote.hosted(), "the share ends with Ortak");
}
#[test]
fn the_chats_of_a_share_change_while_the_devices_stay() {
    let mut a = app();
    let mut w = Window::new();
    a.tabs.pop();
    a.share_open();
    a.share_device("a1b2c3d4", Rights::default(), 3);
    open(&mut a);
    let shared = |a: &App| -> Vec<u64> {
        let hub = a.remote.live.hub.as_ref().unwrap();
        hub.0.lock().unwrap().shared().collect()
    };
    let both = [a.tabs[0].id, a.tabs[1].id];
    assert_eq!(shared(&a), both);
    // One that was opened later is only there when it is asked for.
    let _ = a.update(Msg::New(Connection::OpenAI));
    let new = a.current().id;
    a.tab().chat.cwd = std::env::temp_dir().join("magaza");
    a.tab().title = "Yeni soru".into();
    open(&mut a);
    assert!(!has(&w.texts(&a), "Yeni soru"));
    does(&mut a, Change);
    assert!(has(&w.texts(&a), "Yeni soru") && has(&w.texts(&a), "Bitti"));
    does(&mut a, Share(new));
    assert_eq!(shared(&a), [both[0], both[1], new]);
    does(&mut a, Share(both[0]));
    does(&mut a, Share(both[1]));
    assert_eq!(shared(&a), [new]);
    // The last one stays, and the page tells how to end it.
    assert!(has(&w.texts(&a), "paylaşımı durdur"));
    does(&mut a, Share(new));
    assert_eq!(shared(&a), [new]);
    let hub = a.remote.live.hub.clone().unwrap();
    assert_eq!(hub.0.lock().unwrap().devices.len(), 1);
    does(&mut a, Change);
    assert!(!has(&w.texts(&a), "Kargo takibi"));
}
#[test]
fn a_chat_that_shows_nothing_is_not_offered() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(Msg::New(Connection::Claude));
    a.tab().chat.cwd = std::env::temp_dir().join("magaza");
    a.tab().title = "Boş sohbet".into();
    a.share_offer();
    open(&mut a);
    let texts = w.texts(&a);
    assert!(has(&texts, "Kargo takibi") && !has(&texts, "Boş sohbet"));
    assert!(Hub::new(&a.tabs, &[a.current().id], &a.prefs).is_err());
}
#[test]
fn the_end_of_a_share_is_told_before_and_after() {
    let mut a = app();
    let mut w = Window::new();
    a.tabs.pop();
    a.share_open();
    open(&mut a);
    assert!(has(&w.texts(&a), "7sa 40dk sonra kendiliğinden kapanır"));
    a.remote.live.sample.as_mut().unwrap().left = 20;
    assert!(has(&w.texts(&a), "1dk sonra kendiliğinden kapanır"));
    // Somebody who is elsewhere hears of it too.
    let _ = a.update(Msg::SettingsDone);
    let _ = a.share_over();
    assert!(told(&a).contains("Tailscale bağlantısı kesilince paylaşım kapandı."));
    does(&mut a, Stopped(true));
    assert!(
        a.remote
            .notice
            .starts_with("Tailscale bağlantısı kesilince")
    );
    // The next one is ended by the user.
    does(&mut a, Stopped(true));
    assert!(a.remote.notice.starts_with("Paylaşım durdu."));
}
#[test]
fn rights_and_codes_are_written_for_people() {
    let all = |write, cancel, decide| {
        says(Rights {
            write,
            cancel,
            decide,
            approve: false,
        })
    };
    let approves = Rights {
        decide: true,
        approve: true,
        ..Default::default()
    };
    assert_eq!(says(approves), "İzler ve izinleri onaylar");
    assert_eq!(all(false, false, false), "Yalnızca izler");
    assert_eq!(all(true, false, false), "İzler ve mesaj gönderir");
    assert_eq!(
        all(true, true, false),
        "İzler, mesaj gönderir ve yanıtı durdurur"
    );
    assert_eq!(
        all(true, true, true),
        "İzler, mesaj gönderir, yanıtı durdurur ve belge izni verir"
    );
    assert_eq!(halves("482913"), "482 913");
    assert_eq!(halves("çş"), "çş");
    for (agent, name) in [
        (
            "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X)",
            "iPhone",
        ),
        ("Mozilla/5.0 (Linux; Android 16; Pixel 10)", "Android"),
        (
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)",
            "Mac veya iPad",
        ),
        ("Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Windows"),
        ("Mozilla/5.0 (X11; Linux x86_64)", "Linux"),
        ("<script>", "Tarayıcı"),
        ("", "Tarayıcı"),
    ] {
        assert_eq!(kind(agent), name)
    }
}

#[test]
fn expiring_a_request_discards_its_proposed_rights() {
    let mut a = app();
    a.tabs.pop();
    a.share_open();
    a.share_ask("old", "123456", 1);
    does(&mut a, Grant("old".into(), Right::Write));
    let hub = a.remote.live.hub.clone().unwrap();
    hub.0.lock().unwrap().pending.get_mut("old").unwrap().at -= PAIR;
    a.share_ask("new", "123456", 1);
    does(&mut a, Decide("new".into(), true));
    let state = hub.0.lock().unwrap();
    assert!(!state.pending.contains_key("old"));
    assert_eq!(state.pending["new"].approved, Some(Rights::default()));
}
