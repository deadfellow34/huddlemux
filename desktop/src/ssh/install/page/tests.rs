//! The offer, used the way a person uses it. Nothing is ever sent: a task that an update
//! asks for is thrown away.
use super::*;
use crate::testing::Window;

fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|t| t.contains(words))
}
fn send(a: &mut App, event: Event) {
    let _ = a.update(message(Ui::Install(event)));
}
fn app() -> App {
    let mut a = App::new().0;
    a.ssh_saved();
    a.install_stock();
    a
}
/// The third computer answered that there is no Ortak.
fn missing(a: &mut App) {
    let _ = a.update(page(Access::Connect));
    a.ssh_trying();
    a.ssh_failed(Trouble::Missing);
}
#[test]
fn a_press_installs_what_is_missing_and_connects_again() {
    let mut a = app();
    let mut w = Window::new();
    missing(&mut a);
    let address = a.ssh.form.address();
    let texts = w.texts(&a);
    assert!(has(&texts, "Huddlemux orada kurulu değil") && has(&texts, &address));
    assert!(!has(&texts, "bulunamadı"), "{texts:?}");
    assert!(has(&texts, "Yedekleme makinesi") && !has(&texts, "Bilgisayarı düzenle"));
    // The way by hand is there, but nobody has to read it.
    assert!(!has(&texts, "İndirme sayfası"));
    w.click(&mut a, "Elle kurmak istersen");
    assert!(has(&w.texts(&a), "İndirme sayfası"));
    assert!(!a.ssh.install.runs(), "not before the press");
    w.click(&mut a, "Kur");
    assert!(a.ssh.install.runs());
    assert!(has(&w.texts(&a), "Uzak bilgisayara bakılıyor…"));
    a.install_at(42);
    assert!(has(&w.texts(&a), "Huddlemux kopyalanıyor · %42"));
    a.install_at(100);
    assert!(has(&w.texts(&a), "denetleniyor"));
    assert!(w.clicked(&a, "Kur").is_empty());
    let _ = a.install_ends(Ok(""));
    assert!(a.ssh.testing && !a.ssh.install.runs());
    let texts = w.texts(&a);
    assert!(has(&texts, "Huddlemux orada hazır") && has(&texts, "bağlanıyor…"));
    // The computer is the same one, and it is not saved a second time.
    assert_eq!((a.ssh.form.address(), a.ssh.profiles.len()), (address, 3));
}
#[test]
fn a_program_that_is_not_found_after_it_was_installed_is_not_installed_for_ever() {
    for trouble in [Trouble::Missing, Trouble::Outdated] {
        let mut a = app();
        let mut w = Window::new();
        missing(&mut a);
        w.click(&mut a, "Kur");
        let _ = a.install_ends(Ok(""));
        assert!(a.ssh.testing);
        a.ssh_failed(trouble);
        let texts = w.texts(&a);
        assert!(has(&texts, "bağlantı onu başlatamadı"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "Kur" || t == "Güncelle"));
        // Whoever connects again may be offered it again.
        a.ssh_trying();
        a.ssh_failed(trouble);
        assert!(a.ssh.install.need.is_some() && a.ssh.error.is_empty());
    }
}
#[test]
fn a_try_can_be_given_up_or_fail_and_begin_again() {
    let mut a = app();
    let mut w = Window::new();
    missing(&mut a);
    w.click(&mut a, "Kur");
    let stop = a.ssh.install.run.as_ref().unwrap().stop.clone();
    let turn = a.ssh.install.turn;
    w.click(&mut a, "İptal");
    assert!(stop.load(Ordering::Acquire) && !a.ssh.install.runs());
    // Its answer comes too late.
    send(&mut a, Event::Told(turn, Ok(Done::default())));
    assert!(!a.ssh.testing && has(&w.texts(&a), "Huddlemux orada kurulu değil"));
    w.click(&mut a, "Kur");
    let _ = a.install_ends(Err("Oraya yazılamadı."));
    let texts = w.texts(&a);
    assert!(has(&texts, "Oraya yazılamadı.") && !a.ssh.testing);
    w.click(&mut a, "Kur");
    assert!(a.ssh.install.runs() && !has(&w.texts(&a), "Oraya yazılamadı."));
    // An older one that comes first cannot be replaced from here.
    let _ = a.install_ends(Ok("/usr/local/bin/huddlemux"));
    let texts = w.texts(&a);
    assert!(has(&texts, "önce /usr/local/bin/huddlemux bulunuyor") && !a.ssh.testing);
    // Whoever goes back to the address gives it up as well.
    missing(&mut a);
    w.click(&mut a, "Geri");
    assert!(has(&w.texts(&a), "Hangi bilgisayara bağlanacaksın?") || a.ssh.edit.is_some());
    assert_eq!(a.ssh.install.need, None);
}
#[test]
fn without_programs_in_the_window_it_is_told_as_before() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.ssh.install.stock = &[];
    missing(&mut a);
    let texts = Window::new().texts(&a);
    assert!(has(&texts, "Huddlemux CLI bulunamadı") && !has(&texts, "Kur"));
    send(&mut a, Event::Go);
    assert!(!a.ssh.install.runs());
}
#[test]
fn an_older_ortak_is_updated_from_its_projects() {
    let mut a = app();
    let mut w = Window::of(iced::Size::new(1000., 1400.));
    let _ = a.update(page(Access::Connect));
    a.ssh_trying();
    a.ssh_hello();
    a.ssh.testing = false;
    a.ssh.access = Access::Ssh;
    let texts = w.texts(&a);
    assert!(has(&texts, "Orada Huddlemux 0.9.3 var, bu pencere"));
    // Nobody is sent to the other computer for this.
    assert!(!has(&texts, "remote allow"), "{texts:?}");
    w.click(&mut a, "Güncelle");
    assert!(a.ssh.install.runs() && w.clicked(&a, "kargo-takip").is_empty());
    let _ = a.install_ends(Ok(""));
    assert!(a.ssh.testing && !a.ssh.direct);
    // One that is as new, or newer, gets no offer.
    for version in [ours(), "99.0.0", "?"] {
        a.ssh_hello();
        a.ssh.testing = false;
        a.ssh.hello["version"] = json!(version);
        a.ssh.hello["features"] = json!(features());
        let texts = w.texts(&a);
        assert!(has(&texts, "Hangi projede"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "Güncelle"), "{version}");
    }
    // A build from before this one can have the same number.
    let rest: Vec<_> = features().into_iter().skip(1).collect();
    a.ssh.hello["version"] = json!(ours());
    a.ssh.hello["features"] = json!(rest);
    let texts = w.texts(&a);
    assert!(has(&texts, "daha eski bir derlemesi var"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Güncelle"));
    // A computer with another system does not know everything, and is none.
    let rest: Vec<_> = features()
        .into_iter()
        .filter(|f| *f != PERSISTENT)
        .collect();
    a.ssh.hello["features"] = json!(rest);
    assert!(!w.texts(&a).iter().any(|t| t == "Güncelle"));
    // One that cannot talk to this window at all.
    a.ssh.abort();
    a.ssh_trying();
    a.ssh_failed(Trouble::Outdated);
    assert!(has(
        &w.texts(&a),
        "Oradaki Huddlemux bu pencereyle konuşamıyor"
    ));
    assert_eq!(w.clicked(&a, "Güncelle").len(), 1);
}
#[test]
fn one_press_beside_the_chats_renews_the_computer_and_connects_again() {
    let mut a = app();
    a.left = true;
    a.far_from("Ofis", "/srv/proje".into(), true);
    a.far_tells(json!({"version":"0.9.3"}), None);
    let mut w = Window::of(iced::Size::new(1300., 900.));
    assert!(!has(&w.texts(&a), "orada Huddlemux’u güncelleyip"));
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let open = |a: &App| !a.ssh.links[&space].pipe.closed();
    // Not while an answer runs there: it would end with the connection.
    a.tab().busy = true;
    w.settle_on(&mut a, "Huddlemux’u güncelle");
    assert!(!a.ssh.install.runs() && a.toast.take().unwrap().words().contains("iş sürüyor"));
    a.tab().busy = false;
    w.settle_on(&mut a, "Huddlemux’u güncelle");
    // The chat stays in view and the line tells how it goes.
    assert!(a.ssh.install.runs() && a.page == Page::Chat && !a.ssh.testing && open(&a));
    a.install_at(42);
    assert!(has(&w.texts(&a), "Huddlemux kopyalanıyor · %42"));
    let _ = a.install_ends(Err("Oraya yazılamadı."));
    let told = a.toast.take().unwrap().words();
    assert!(told.contains("Ofis: Oraya yazılamadı.") && a.ssh.error.is_empty() && open(&a));
    // An answer has begun meanwhile: the old program goes on until it is over.
    w.settle_on(&mut a, "Huddlemux’u güncelle");
    a.tab().busy = true;
    let _ = a.install_ends(Ok(""));
    assert!(open(&a) && a.toast.take().unwrap().words().contains("Süren iş bitip"));
    a.tab().busy = false;
    w.settle_on(&mut a, "Huddlemux’u güncelle");
    let _ = a.install_ends(Ok(""));
    assert!(
        !open(&a) && a.page == Page::Chat,
        "it connects again by itself"
    );
}
#[test]
fn a_message_about_an_older_program_there_has_the_button() {
    const WORDS: &str = "Sıradan canlı iletmek için uzak bilgisayardaki Huddlemux’u güncelle.";
    let mut a = app();
    a.far_from("Ofis", "/srv/proje".into(), true);
    a.far_tells(json!({"version":"0.9.3"}), None);
    a.tab().error = WORDS.into();
    let mut w = Window::of(iced::Size::new(1300., 900.));
    w.click(&mut a, "Güncelle");
    assert!(a.ssh.install.runs());
    // Not twice, not for other words, and not when there is nothing newer in this window.
    assert!(a.renews_for(WORDS).is_none());
    let _ = a.install_ends(Err("Oraya yazılamadı."));
    assert!(a.renews_for(WORDS).is_some());
    assert!(a.renews_for("Uzak bilgisayar yanıt vermedi.").is_none());
    let _ = a.toast(Toast::error(WORDS));
    assert!(!a.toast.as_ref().unwrap().passing(), "it has a button");
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.version = "99.0.0".into();
    assert!(a.renews_for(WORDS).is_none());
}
