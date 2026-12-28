use super::*;
use crate::{
    preferences::Set,
    shortcuts::{hits, spelled},
    testing::Window,
};
use iced::keyboard::Modifiers;

/// Says no word to the next test on this thread.
struct Quiet;
impl Drop for Quiet {
    fn drop(&mut self) {
        crate::shortcuts::say(&Own::default())
    }
}
fn page() -> (App, Window, Quiet) {
    let (mut a, _) = App::new();
    let size = iced::Size::new(1200., 1400.);
    let _ = a.update(Msg::Size(size));
    let _ = a.update(Msg::Preferences(SettingsTab::Keys));
    (a, Window::of(size), Quiet)
}
/// Presses it as the window does.
fn press(a: &mut App, key: Key, held: Modifiers) {
    let press = Press {
        typed: key.clone(),
        key,
        held,
    };
    let heard = Heard {
        press,
        text: None,
        taken: false,
    };
    let waits = a.awaiting().is_some();
    if let Some(msg) = meant(&a.prefs.keys, waits, heard) {
        let _ = a.update(msg);
    }
}
fn letter(a: &mut App, key: &str, held: Modifiers) {
    press(a, Key::Character(key.into()), held)
}
const WAITS: &str = "Yeni tuşlara bas";
fn sees(w: &mut Window, a: &App, words: &str) -> bool {
    w.texts(a).iter().any(|text| text == words)
}

#[test]
fn a_row_waits_for_new_keys_and_they_work_at_once() {
    let (mut a, mut w, _quiet) = page();
    let ask = Msg::from(Change::Ask(Do::Rename));
    let there = |msg: &Msg| format!("{msg:?}") == format!("{ask:?}");
    assert!(w.stops(&a).iter().any(there), "the keyboard gets there");
    w.click(&mut a, "F2");
    assert!(sees(&mut w, &a, WAITS));
    // The keys that something is held for are not all of it.
    press(&mut a, Key::Named(Named::Control), Modifiers::COMMAND);
    assert!(sees(&mut w, &a, WAITS));
    letter(&mut a, "f", Modifiers::COMMAND);
    let why = format!(
        "{} zaten “Bu sohbette ara” için kullanılıyor.",
        spelled("Mod F")
    );
    assert!(sees(&mut w, &a, &why) && sees(&mut w, &a, WAITS));
    letter(&mut a, "m", Modifiers::COMMAND);
    assert!(!sees(&mut w, &a, WAITS) && !sees(&mut w, &a, "F2"));
    // Everything that names them, and the keyboard.
    assert_eq!(Do::Rename.combo(), "Mod M");
    assert_eq!(
        Do::Rename.hint("Ad ver"),
        format!("Ad ver ({})", spelled("Mod M"))
    );
    let _ = a.update(Change::Ask(Do::Settings).into());
    letter(&mut a, "ö", Modifiers::COMMAND);
    let _ = a.update(Msg::SettingsDone);
    let act = |a: &App, key: Key, held| pressed(&a.prefs.keys, &key, &key, held);
    let m = act(&a, Key::Character("m".into()), Modifiers::COMMAND);
    assert!(matches!(m, Some(Msg::Do(Do::Rename))));
    assert!(act(&a, Key::Named(Named::F2), Modifiers::default()).is_none());
    let palette = crate::palette::Move::Open(crate::palette::Level::All, "ayarlar".into());
    let _ = a.update(palette.into());
    assert!(sees(&mut w, &a, &spelled("Mod Ö")));
}
#[test]
fn escape_gives_up_and_leaves_the_settings_open() {
    let (mut a, mut w, _quiet) = page();
    w.click(&mut a, "F2");
    press(&mut a, Key::Named(Named::Escape), Modifiers::default());
    assert!(a.settings_open() && a.awaiting().is_none());
    assert_eq!(a.prefs.keys, Own::default());
    // On another page nobody waits any more, and coming back does not ask again.
    w.click(&mut a, "F2");
    let _ = a.update(Msg::Preferences(SettingsTab::Look));
    letter(&mut a, "m", Modifiers::COMMAND);
    let _ = a.update(Msg::Preferences(SettingsTab::Keys));
    assert!(a.awaiting().is_none() && a.prefs.keys == Own::default());
    w.click(&mut a, "F2");
    let _ = a.update(Msg::SettingsDone);
    assert!(a.awaiting().is_none());
}
#[test]
fn a_row_and_the_whole_page_go_back_to_the_usual_keys() {
    let (mut a, mut w, _quiet) = page();
    let all = "Tüm kısayollarda varsayılana dön";
    assert!(!sees(&mut w, &a, all));
    for (what, key) in [(Do::Rename, "m"), (Do::Find, "ş")] {
        let _ = a.update(Change::Ask(what).into());
        letter(&mut a, key, Modifiers::COMMAND)
    }
    let _ = a.update(Change::Back(Do::Rename).into());
    assert!(!a.prefs.keys.changed(Do::Rename) && a.prefs.keys.changed(Do::Find));
    let _ = a.update(Change::Ask(Do::Rename).into());
    letter(&mut a, "f", Modifiers::COMMAND);
    // The usual keys of one are those of the other now.
    let _ = a.update(Change::Back(Do::Find).into());
    let no = a.awaiting().and_then(|row| row.no.clone()).unwrap();
    assert!(no.contains("“Yeniden adlandır”"), "{no}");
    let before = a.prefs.keys.clone();
    assert!(sees(&mut w, &a, all));
    let _ = a.update(Msg::Defaults(SettingsTab::Keys));
    assert!(a.prefs.keys == Own::default() && a.awaiting().is_none());
    let _ = a.update(Set::Keys(before.clone()).into());
    assert_eq!(a.prefs.keys, before);
}
#[test]
fn fixed_rows_offer_nothing() {
    let (a, mut w, _quiet) = page();
    let asked = w.stops(&a).into_iter().filter_map(|msg| match msg {
        Msg::Keys(Change::Ask(what)) => Some(what),
        _ => None,
    });
    let every = crate::shortcuts::all().filter_map(|one| one.what);
    assert_eq!(asked.collect::<Vec<_>>(), every.collect::<Vec<_>>());
}
#[test]
fn a_letter_types_only_while_nothing_waits() {
    let heard = || Heard {
        press: Press {
            key: Key::Character("a".into()),
            typed: Key::Character("a".into()),
            held: Modifiers::default(),
        },
        text: Some("a".into()),
        taken: false,
    };
    let own = Own::default();
    assert!(matches!(meant(&own, false, heard()), Some(Msg::TypeOn(text)) if text == "a"));
    assert!(matches!(
        meant(&own, true, heard()),
        Some(Msg::Keys(Change::Pressed(_)))
    ));
    let turkish = Key::Character("ğ".into());
    assert!(hits("Mod Ğ", &turkish, &turkish, Modifiers::COMMAND));
}
#[test]
fn the_keys_go_through_the_file_of_the_settings() {
    let (mut a, _w, _quiet) = page();
    let _ = a.update(Change::Ask(Do::Tasks).into());
    letter(&mut a, "u", Modifiers::COMMAND);
    let text = a.prefs.encode();
    assert!(text.contains(r#""keys":[["Tasks","Mod U"]]"#), "{text}");
    let read = crate::platform::Prefs::parse(text.as_bytes());
    assert_eq!(read.keys, a.prefs.keys);
    let old = crate::platform::Prefs::parse(br#"{"theme":2}"#);
    assert_eq!(old.keys, Own::default());
}

#[test]
fn escape_closes_what_a_field_stands_in_but_not_after_a_picker() {
    let escape = |repeat| {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::Escape),
            modified_key: Key::Named(Named::Escape),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Escape),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::empty(),
            text: None,
            repeat,
        })
    };
    let hears = |repeat| hear(escape(repeat), Status::Captured, iced::window::Id::unique());
    let heard = || hears(false).is_some();
    crate::layer::took_escape();
    assert!(heard(), "a field with the caret has taken it");
    crate::layer::take_escape();
    assert!(!heard() && heard());
    // A key that is held down belongs to the same picker.
    crate::layer::take_escape();
    assert!(hears(true).is_none() && heard());
    let own = Own::default();
    let said = meant(&own, false, hears(false).unwrap());
    assert!(matches!(said, Some(Msg::Mild(_))));
}
