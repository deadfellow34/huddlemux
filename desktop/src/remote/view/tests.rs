//! The page of a computer that is opened with a code.
use super::*;
use crate::{ssh::Access, testing::Window};

fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|t| t.contains(words))
}
fn app() -> App {
    let mut a = App::new().0;
    let _ = a.update(crate::ssh::page(Access::Code));
    a
}

#[test]
fn the_form_tells_what_went_wrong_and_waits_once() {
    let mut a = app();
    let mut w = Window::new();
    a.remote.error = "Kod geçersiz.".into();
    let texts = w.texts(&a);
    assert!(has(&texts, "Kod geçersiz.") && has(&texts, "Terminalde paylaşılan"));
    assert!(matches!(
        w.clicked(&a, "Bağlan").as_slice(),
        [Msg::Peer(Ui::Connect)]
    ));
    a.remote.waiting = true;
    assert!(w.clicked(&a, "Bağlanıyor…").is_empty());
}
/// What is wrong stands under its field, and typing there takes it away.
#[test]
fn a_wrong_field_of_the_form_is_named() {
    let mut a = app();
    let mut w = Window::new();
    let under = |w: &mut Window, a: &App, words: &str| {
        let texts = w.texts(a);
        assert_eq!(texts.iter().filter(|t| t.contains(words)).count(), 1);
    };
    w.settle_on(&mut a, "Bağlan");
    under(&mut w, &a, "https:// ile başlar");
    assert_eq!(a.remote.flaw, Some(super::ADDRESS));
    let _ = a.update(peer(Ui::Address(
        " https://pc.test-lab.ts.net:8743/ ".into(),
    )));
    assert!(a.remote.error.is_empty() && !has(&w.texts(&a), "https:// ile başlar"));
    let _ = a.update(peer(Ui::Code("482 913".into())));
    w.settle_on(&mut a, "Bağlan");
    under(&mut w, &a, "24 haneli");
    // The other computer let nobody in: it is the code or the account.
    a.remote.unmark();
    (a.remote.seq, a.remote.waiting) = (7, true);
    let refused = Err(huddlemux_core::remote::DENIED.to_owned());
    let list = huddlemux_core::remote::Request::List(String::new());
    let _ = a.update(peer(Ui::Arrived(7, list, refused)));
    under(&mut w, &a, "Kod veya Tailscale hesabı kabul edilmedi.");
    assert_eq!(a.remote.flaw, Some(super::CODE));
}
#[test]
fn an_open_chat_has_one_head_and_the_way_back() {
    let mut a = app();
    let mut w = Window::new();
    a.remote.fixture(false);
    assert!(has(&w.texts(&a), "Kodla bağlan") && has(&w.texts(&a), "Uzak erişim"));
    a.remote.fixture(true);
    let texts = w.texts(&a);
    for words in ["Kodla bağlan", "Bu bilgisayarı paylaş"] {
        assert!(!has(&texts, words), "{words}: {texts:?}")
    }
    assert!(has(&texts, "Konuşma 1"));
}
#[test]
fn a_chat_opens_from_the_list_and_only_a_writable_one_has_a_box() {
    let mut a = app();
    let mut w = Window::new();
    a.remote.fixture(false);
    let texts = w.texts(&a);
    assert!(has(&texts, "pc.test-lab.ts.net") && has(&texts, "Salt okunur"));
    assert!(has(&texts, "Konuşma 1") && !has(&texts, "/home/test/proje"));
    assert!(matches!(
        w.clicked(&a, "Konuşma 2").as_slice(),
        [Msg::Peer(Ui::Open(2))]
    ));
    a.remote.fixture(true);
    let texts = w.texts(&a);
    assert!(has(&texts, "Claude Code, /home/test/proje"));
    assert!(has(&texts, PRICE) && !has(&texts, "Salt okunur"));
    a.remote.writable = false;
    let texts = w.texts(&a);
    assert!(!has(&texts, PRICE) && has(&texts, "Salt okunur"));
}
#[test]
fn an_empty_list_says_so() {
    let mut a = app();
    let mut w = Window::new();
    a.remote.fixture(false);
    a.remote.sessions.clear();
    assert!(has(&w.texts(&a), "Sohbet bulunamadı"));
    a.remote.waiting = true;
    assert!(has(&w.texts(&a), "Yükleniyor…"));
}
#[test]
fn a_program_is_known_by_the_name_the_host_sends() {
    for conn in Connection::ALL {
        let s = Session {
            connection: conn.label().into(),
            ..Default::default()
        };
        assert_eq!(conn_of(&s), Some(*conn));
    }
    let other = Session {
        connection: "Yeni bir program".into(),
        ..Default::default()
    };
    assert_eq!(conn_of(&other), None);
}
