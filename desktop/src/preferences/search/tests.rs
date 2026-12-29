use super::*;
use crate::{
    app::{Page, SettingsTab},
    seek::plain,
    testing::Window,
};
use iced::keyboard::Modifiers;

fn app() -> App {
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(iced::Size::new(1366., 728.)));
    let _ = a.update(Msg::Preferences(SettingsTab::General));
    a
}
fn window() -> Window {
    Window::of(iced::Size::new(1366., 728.))
}
/// The titles that this finds, the best first.
fn found(a: &mut App, text: &str) -> Vec<String> {
    let _ = a.update(Act::Typed(text.into()).into());
    let own = &a.extra.sought;
    own.hits
        .iter()
        .map(|at| own.all[*at].title.clone())
        .collect()
}
fn finds(a: &mut App, text: &str, title: &str) {
    let hits = found(a, text);
    let near = hits.iter().take(5).any(|hit| hit == title);
    assert!(near, "{text} does not find {title}: {hits:?}")
}

/// Whether the field has the keyboard.
fn writes(a: &App, w: &mut Window) -> bool {
    let typed = w.press(a, "k", Modifiers::empty());
    matches!(&typed[..], [Msg::Extra(extra::Act::Sought(Act::Typed(t)))] if t == "k")
}
#[test]
fn every_row_and_every_page_is_the_first_one_for_its_name() {
    let mut a = app();
    let all = a.sought_entries();
    assert!(all.len() > PAGES.len() + 40);
    for entry in &all {
        let hits = found(&mut a, &plain(&entry.title));
        // “Kısayollar” is a page and part of other names.
        assert!(hits[..hits.len().min(2)].contains(&entry.title), "{hits:?}");
    }
    let whole = |entry: &&Entry| entry.whole();
    assert_eq!(all.iter().filter(whole).count(), PAGES.len());
}
#[test]
fn a_setting_is_found_by_what_people_call_it() {
    let mut a = app();
    for (text, title) in [
        ("karanlık", "Renk modu"),
        ("KARANLIK", "Renk modu"),
        ("dark", "Renk modu"),
        ("font", "Kod yazı tipi"),
        ("punto", "Mesaj yazısı"),
        ("zoom", "Arayüz boyutu"),
        ("butce", "Bir gün için"),
        ("quota", "Kota uyarı eşiği"),
        ("sleep", "Çalışırken bilgisayar uyumasın"),
        ("tray", "Pencere kapanınca tepside çalışmaya devam et"),
        ("ingilizce", "Uygulama dili"),
        ("language", "Uygulama dili"),
        ("animasyon", "Geçişler"),
        ("webhook", "Telegram ve Discord"),
        ("send", "Enter"),
        ("worktree", "Çalışma kopyaları"),
        ("mcp", "Talimatlar ve bakım"),
        ("senkron", "Ayarları eşit tut"),
        ("checkpoint", "Geri dönüş noktaları"),
        ("izin hatırla", "Tam yetkiyi hatırla"),
        // What it does, without the Turkish letters, and in the other language.
        ("gun ayraclari", "Saatleri göster"),
        ("notification sound", "Bildirim sesi"),
        ("scroll bars", "Belirgin kaydırma çubukları"),
        // A slip of the finger.
        ("animasyno", "Geçişler"),
    ] {
        finds(&mut a, text, title)
    }
    assert!(found(&mut a, "qxzv").is_empty());
    assert!(window().texts(&a).iter().any(|t| t == "Böyle bir ayar yok"));
}
#[test]
fn the_other_words_are_plain_and_belong_to_rows_that_exist() {
    let (names, words) = words::all();
    for words in words {
        assert_eq!(words, plain(words))
    }
    let rows = app().setting_rows();
    for name in names {
        assert!(
            rows.iter().any(|row| row.title == name),
            "there is no {name}"
        )
    }
}
#[test]
fn a_press_opens_the_page_and_shows_the_row() {
    let mut a = app();
    let mut w = window();
    let _ = found(&mut a, "geçişler");
    let shown = w.texts(&a);
    assert!(shown.iter().any(|t| t == "Geçişler") && shown.iter().any(|t| t == "Görünüm"));
    // The rows of the page do not stand behind it.
    assert!(!shown.iter().any(|t| t == "Kota yenileme"));
    let task = a.update(Act::Enter.into());
    w.carry(&a, task);
    assert_eq!((a.page, a.preferences), (Page::Settings, SettingsTab::Look));
    assert!(!a.extra.sought.on());
    assert!(w.texts(&a).iter().any(|t| t == "Geçişler"));
    // A page without rows opens as a whole.
    let _ = found(&mut a, "tailscale");
    let _ = a.update(Act::Go(0).into());
    assert_eq!(a.page, Page::Remote);
}
#[test]
fn typing_and_the_keys_for_a_search_lead_into_the_field() {
    let mut a = app();
    let mut w = window();
    w.texts(&a);
    let task = a.update(Msg::Shortcut(Box::new(Msg::Do(crate::shortcuts::Do::Find))));
    w.carry(&a, task);
    assert!(writes(&a, &mut w));
    // Nothing has the keyboard: the letters go there all the same.
    for letter in ["k", "o", "t"] {
        let _ = a.update(Msg::TypeOn(letter.into()));
    }
    assert_eq!(a.extra.sought.text, "kot");
    // The first Escape leaves the search, the next one the settings.
    let _ = a.update(Msg::Escape);
    assert!(!a.extra.sought.on() && a.settings_open());
    let _ = a.update(Msg::Escape);
    assert!(!a.settings_open());
    // In a chat they are for its message.
    let _ = a.update(Msg::TypeOn("k".into()));
    assert!(!a.extra.sought.on());
}
#[test]
fn a_page_that_waits_for_keys_gets_them() {
    let mut a = app();
    let _ = a.update(Msg::Preferences(SettingsTab::Keys));
    let ask = crate::shortcuts::Change::Ask(crate::shortcuts::Do::Rename);
    let _ = a.update(ask.into());
    let _ = a.update(Msg::TypeOn("k".into()));
    assert!(!a.extra.sought.on());
}
#[test]
fn the_arrows_choose_and_stay_in_the_list() {
    let mut a = app();
    let hits = found(&mut a, "kota");
    assert!(hits.len() > 2);
    let _ = a.update(Act::Step(false).into());
    assert_eq!(a.extra.sought.at, 0);
    for _ in 0..50 {
        let _ = a.update(Act::Step(true).into());
    }
    assert_eq!(a.extra.sought.at, hits.len() - 1);
    // Another page ends the search.
    let _ = a.update(Msg::Page(Page::Usage));
    assert!(!a.extra.sought.on());
}
#[test]
fn a_narrow_window_lists_them_in_place_of_the_pages() {
    let mut a = app();
    let small = iced::Size::new(700., 560.);
    let _ = a.update(Msg::Size(small));
    let _ = a.update(Msg::Preferences(SettingsTab::Look));
    let mut w = Window::of(small);
    let task = a.update(Act::Open.into());
    w.carry(&a, task);
    assert!(a.settings_index && writes(&a, &mut w));
    let _ = found(&mut a, "geçişler");
    let shown = w.texts(&a);
    assert!(shown.iter().any(|t| t == "Geçişler") && !shown.iter().any(|t| t == "Kısayollar"));
    let _ = a.update(Act::Enter.into());
    assert!(!a.settings_index && a.preferences == SettingsTab::Look);
}
