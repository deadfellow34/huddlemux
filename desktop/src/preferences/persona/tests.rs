use super::*;
use crate::{
    app::SettingsTab,
    testing::{Window, answers},
};
use std::sync::Arc;

fn run(a: &mut App, act: Act) {
    let task = a.update(act.into());
    for msg in answers(task) {
        let _ = a.update(msg);
    }
}
fn write_in(a: &mut App, act: fn(Action) -> Act, words: &str) {
    let paste = iced::widget::text_editor::Edit::Paste(Arc::new(words.into()));
    run(a, act(Action::Edit(paste)))
}
fn open(a: &mut App) -> Vec<String> {
    let _ = a.update(Msg::Preferences(SettingsTab::Persona));
    Window::new().texts(a)
}
fn has(texts: &[String], word: &str) -> bool {
    texts.iter().any(|t| t == word)
}

#[test]
fn a_choice_counts_at_once_and_texts_when_they_are_saved() {
    let mut a = App::new().0;
    assert_eq!(a.extra.persona.sent(), None);
    run(&mut a, Act::Pick(0, "candid"));
    run(&mut a, Act::Memory(Memory::Claude, Some(false)));
    let kept = &a.extra.persona.kept;
    assert_eq!((kept.pick(0), kept.claude), ("candid", Some(false)));
    assert!(!has(&open(&mut a), "Kaydet"));

    run(&mut a, Act::Name("Ada ".into()));
    write_in(&mut a, Act::Rules, "Önce sonucu söyle.");
    assert!(has(&open(&mut a), "Kaydet"));
    assert_eq!(a.extra.persona.kept.name, "");
    // Another choice meanwhile loses nothing of what is typed.
    run(&mut a, Act::Pick(6, "tr"));
    assert_eq!(a.extra.persona.name, "Ada ");
    run(&mut a, Act::Save);
    let kept = &a.extra.persona.kept;
    assert_eq!((&*kept.name, &*kept.rules), ("Ada", "Önce sonucu söyle."));
    assert_eq!((kept.pick(0), kept.pick(6)), ("candid", "tr"));
    assert!(!has(&open(&mut a), "Kaydet"));

    run(&mut a, Act::Work("x".into()));
    run(&mut a, Act::Undo);
    assert_eq!(a.extra.persona.work, "");
    let sent = a.extra.persona.sent().unwrap();
    assert_eq!(sent["tone"], "candid");
}
#[test]
fn a_persona_refresh_preserves_local_edits_and_imports_changes_to_other_fields() {
    let mut a = App::new().0;
    run(&mut a, Act::Name("Ada".into()));
    let newer = Persona::read(r#"{"work":"Designer"}"#);
    run(&mut a, Act::Looked(newer));
    run(&mut a, Act::Save);
    assert_eq!(a.extra.persona.kept.name, "Ada");
    assert_eq!(a.extra.persona.kept.work, "Designer");
}
#[test]
fn a_persona_save_from_enter_cannot_bypass_the_length_warning() {
    let mut a = App::new().0;
    run(&mut a, Act::Name("Ada".into()));
    write_in(&mut a, Act::Rules, &"x".repeat(RULES + 1));
    run(&mut a, Act::Save);
    assert_eq!(a.extra.persona.kept, Persona::default());
    assert!(a.extra.persona.changed());
}
#[test]
fn too_long_a_text_is_not_saved_in_part() {
    let mut a = App::new().0;
    write_in(&mut a, Act::Rules, &"x".repeat(RULES + 1));
    assert!(a.extra.persona.long());
    let texts = open(&mut a);
    assert!(has(&texts, &format!("{} / {RULES}", RULES + 1)));
}
#[test]
fn a_note_is_taken_on_the_page_and_in_the_message_box() {
    let mut a = App::new().0;
    run(&mut a, Act::Note("Projeler /srv altında".into()));
    run(&mut a, Act::Add);
    let task = a.slash("/remember Testleri çalıştır");
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    let notes = ["Projeler /srv altında", "Testleri çalıştır"];
    assert_eq!(a.extra.persona.kept.notes, notes);
    let texts = open(&mut a);
    assert!(notes.iter().all(|note| has(&texts, note)));
    run(&mut a, Act::Drop(notes[0].into()));
    assert_eq!(a.extra.persona.kept.notes, notes[1..]);
    let _ = a.slash("/remember");
    assert!(!a.current().error.is_empty());
}
#[test]
fn what_is_told_can_be_read() {
    let mut a = App::new().0;
    assert!(!has(&open(&mut a), "Asistana giden metin"));
    run(&mut a, Act::Pick(6, "tr"));
    run(&mut a, Act::Words);
    let texts = open(&mut a);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Always answer in Turkish."))
    );
}
#[test]
fn another_computer_can_keep_the_same_and_give_its_own() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    let mut there = Persona::default();
    there.choose(0, "plain");
    let encoded: Value = serde_json::from_str(&there.encode()).unwrap();
    let heard = a.far_tells_back(move |v| match v.get("set") {
        Some(set) => set.clone(),
        None => encoded.clone(),
    });
    let task = a.persona_look();
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    let texts = open(&mut a);
    assert!(has(&texts, "Oradakini al") && has(&texts, "Orada da sakla"));
    run(&mut a, Act::Take);
    assert_eq!(a.extra.persona.kept, there);
    assert!(has(&open(&mut a), "Orada da aynı"));
    run(&mut a, Act::Pick(0, "candid"));
    run(&mut a, Act::Share);
    assert!(has(&open(&mut a), "Orada da aynı"));
    let heard = heard.lock().unwrap();
    assert_eq!(
        heard.last(),
        Some(&json!({"op":"persona","set":{"tone":"candid"}}))
    );
}
#[test]
fn an_older_host_is_named_and_asked_nothing() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far_from("Ofis", "/srv/proje".into(), true);
    assert_eq!(a.persona_place(), None);
    let texts = open(&mut a);
    assert!(has(&texts, "Bağlı bilgisayar") && !has(&texts, "Orada da sakla"));
}
/// `/chrome` as it is typed, with all that follows from it.
fn chrome(a: &mut App) -> Option<bool> {
    let task = a.slash("/chrome");
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    a.extra.persona.kept.chrome
}
#[test]
fn claude_code_gets_the_browser_on_the_page_and_in_the_message_box() {
    let mut a = App::new().0;
    a.tab().chat.connection = Connection::Claude;
    let _ = a.update(Msg::Preferences(SettingsTab::Chat));
    assert!(has(&Window::new().texts(&a), "Claude in Chrome"));
    run(&mut a, Act::Chrome(Some(true)));
    assert_eq!(a.extra.persona.sent().unwrap(), json!({"chrome":"on"}));
    assert_eq!(chrome(&mut a), Some(false));
    assert_eq!(chrome(&mut a), Some(true));
    // Nobody else has it, and there nothing changes.
    a.tab().chat.connection = Connection::Codex;
    assert_eq!(chrome(&mut a), Some(true));
    assert_eq!(a.current().error, persona::CHROME_WHERE);
}
#[test]
fn an_older_host_is_named_before_the_browser_is_turned_on() {
    for (old, now) in [(true, None), (false, Some(true))] {
        let mut a = App::new().0;
        a.ssh_saved();
        a.far_from("Ofis", "/srv/proje".into(), old);
        a.tab().chat.connection = Connection::Claude;
        assert_eq!(chrome(&mut a), now, "{old}");
        assert_eq!(a.current().error.is_empty(), !old);
    }
}
#[test]
fn the_browser_neither_comes_from_another_computer_nor_goes_there() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    let heard = a.far_tells_back(|_| json!({"tone":"plain","chrome":"on"}));
    let task = a.persona_look();
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    run(&mut a, Act::Take);
    let kept = &a.extra.persona.kept;
    assert_eq!((kept.pick(0), kept.chrome), ("plain", None));
    run(&mut a, Act::Chrome(Some(false)));
    assert!(has(&open(&mut a), "Orada da aynı"));
    run(&mut a, Act::Take);
    assert_eq!(a.extra.persona.kept.chrome, Some(false));
    run(&mut a, Act::Share);
    let heard = heard.lock().unwrap();
    assert_eq!(
        heard.last(),
        Some(&json!({"op":"persona","set":{"tone":"plain"}}))
    );
}
