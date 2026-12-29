//! A window of the app with the computer in the middle on its line, and the page.
use super::*;
use crate::{
    app::{App, Msg, Page, SettingsTab},
    testing::{Window, answers},
};
use iced::Task;
use std::sync::{Arc, Mutex};

fn after(a: &mut App, task: Task<Msg>) {
    for msg in answers(task) {
        let task = a.update(msg);
        after(a, task)
    }
}
fn act(a: &mut App, act: Act) {
    let task = a.update(act.into());
    after(a, task)
}
type Shared = Arc<Mutex<Middle>>;
/// A window on the files of `pc`, without a connection.
fn window(pc: &Pc) -> App {
    let mut a = App::new().0;
    a.ssh_saved();
    a.extra.alike.home = Some(pc.home.0.clone());
    a.prefs = pc.prefs();
    a.ready = true;
    a
}
fn office(a: &App) -> String {
    let link = a.ssh.links.values().next().expect("a connection");
    link.computer()
}
fn connect(a: &mut App, m: &Shared) {
    a.far("Ofis", "/srv/proje".into());
    for link in a.ssh.links.values_mut() {
        link.features.push(alike::FEATURE.into())
    }
    let m = m.clone();
    a.far_tells_back(move |v| m.lock().unwrap().answer(v.clone()).unwrap());
}
fn page(a: &mut App) -> Vec<String> {
    a.page = Page::Settings;
    a.preferences = SettingsTab::Sync;
    a.settings_index = false;
    Window::new().texts(a)
}
fn has(texts: &[String], word: &str) -> bool {
    texts.iter().any(|t| t.contains(word))
}
/// A fresh computer that has not switched anything on.
fn plain() -> Pc {
    let pc = Pc::new(0);
    State::change(&pc.home.0, |s| *s = State::default()).unwrap();
    pc
}
fn toast(a: &App, words: &str) -> bool {
    a.toast.is_some() && has(&Window::new().texts(a), words)
}

#[test]
fn it_is_off_until_somebody_switches_it_on() {
    let (m, pc) = (Arc::new(Mutex::new(Middle::new())), plain());
    let mut a = window(&pc);
    connect(&mut a, &m);
    act(&mut a, Act::Look);
    let _ = a.alike_minute();
    assert!(a.alike_pulse().is_none(), "nothing to do");
    assert!(!m.lock().unwrap().path().exists());
    let shown = page(&mut a);
    assert!(has(&shown, "Ayarları eşit tut") && !has(&shown, "Şimdi eşitle"));
    // The connected computer is the one that is offered.
    act(&mut a, Act::Turn(true));
    assert!(m.lock().unwrap().path().exists());
    let state = pc.state();
    assert!(state.on && state.place == office(&a) && state.last > 0);
    assert!(has(&page(&mut a), "Son eşitleme"));
    // Off again: the file over there stays for the others.
    act(&mut a, Act::Turn(false));
    a.extra.alike.note();
    assert!(a.alike_pulse().is_none());
    assert!(!pc.state().on && m.lock().unwrap().path().exists());
}
#[test]
fn without_a_computer_there_is_nothing_to_switch_on() {
    let pc = plain();
    let mut a = App::new().0;
    a.extra.alike.home = Some(pc.home.0.clone());
    act(&mut a, Act::Look);
    assert!(has(&page(&mut a), "Bilgisayar ekle"));
    act(&mut a, Act::Turn(true));
    assert!(!pc.state().on);
}
#[test]
fn a_change_from_the_other_computer_shows_at_once_with_one_line() {
    let m = Arc::new(Mutex::new(Middle::new()));
    let (one, two) = (plain(), Pc::new(0));
    let mut a = window(&one);
    connect(&mut a, &m);
    act(&mut a, Act::Turn(true));
    two.round(&m.lock().unwrap());
    let change = |does: fn(&mut Prefs)| {
        let m = m.lock().unwrap();
        m.wait(60);
        two.change(&m, does);
        two.round(&m);
    };
    change(|p| p.theme = 3);
    let task = a.alike_minute();
    after(&mut a, task);
    assert_eq!((a.prefs.theme, one.prefs().theme), (3, 3));
    assert!(toast(&a, "“Tema ve renkler” öbür bilgisayardan geldi."));
    assert!(has(&page(&mut a), "Son gelenler: Tema ve renkler"));
    change(|p| (p.theme, p.clock, p.motion) = (5, false, false));
    let task = a.alike_minute();
    after(&mut a, task);
    assert_eq!((a.prefs.theme, a.prefs.clock), (5, false));
    assert!(toast(&a, "Öbür bilgisayardan 3 ayar geldi."));
    // What a new chat starts with comes without a word.
    a.toast = None;
    let usual = |p: &mut Prefs| {
        let v = core::parse(br#"{"partner":"/sub codex","rows":[]}"#).unwrap();
        p.usual = crate::composer::usual::Usual::read(&v)
    };
    change(usual);
    let task = a.alike_minute();
    after(&mut a, task);
    assert_eq!(a.prefs.usual, two.prefs().usual);
    assert!(a.toast.is_none());
}
#[test]
fn nothing_comes_into_what_somebody_is_changing() {
    let m = Arc::new(Mutex::new(Middle::new()));
    let (one, two) = (plain(), Pc::new(0));
    let mut a = window(&one);
    connect(&mut a, &m);
    act(&mut a, Act::Turn(true));
    {
        let m = m.lock().unwrap();
        two.round(&m);
        m.wait(60);
        two.change(&m, |p| (p.theme, p.clock) = (3, false));
        two.personal(&m, |p| p.name = "Deniz".into());
        two.round(&m);
    }
    a.extra.picker = Some((true, crate::preferences::Part::Accent));
    let _ = a.update(PersonaAct::Work("yazar".into()).into());
    let task = a.alike_minute();
    after(&mut a, task);
    assert_eq!((a.prefs.theme, a.prefs.clock), (0, false));
    assert_eq!(one.person().name, "");
    a.extra.picker = None;
    let _ = a.update(PersonaAct::Undo.into());
    let task = a.alike_minute();
    after(&mut a, task);
    assert_eq!(a.prefs.theme, 3);
    assert_eq!(a.extra.persona.kept.name, "Deniz");
}
#[test]
fn the_page_asks_which_side_counts_and_brings_the_old_ones_back() {
    let m = Arc::new(Mutex::new(Middle::new()));
    let (one, two) = (plain(), Pc::new(0));
    {
        let m = m.lock().unwrap();
        two.change(&m, |p| p.theme = 3);
        two.round(&m);
        one.change(&m, |p| p.theme = 5);
    }
    let mut a = window(&one);
    connect(&mut a, &m);
    act(&mut a, Act::Turn(true));
    // Somewhere else in the window one line says so.
    assert!(toast(&a, "Ayarların öbür bilgisayardakilerden farklı."));
    let shown = page(&mut a);
    assert!(has(&shown, "İki tarafta farklı olanlar: Tema ve renkler."));
    assert!(has(&shown, "Öbür bilgisayarın ayarları"));
    assert_eq!(a.prefs.theme, 5);
    act(&mut a, Act::Side(false));
    assert_eq!(a.prefs.theme, 3);
    let shown = page(&mut a);
    assert!(!has(&shown, "İki tarafta farklı") && has(&shown, "Geri getir"));
    act(&mut a, Act::Back);
    assert_eq!((a.prefs.theme, one.prefs().theme), (5, 5));
    assert!(a.alike_pulse().is_some(), "the other computer gets them");
}
#[test]
fn an_older_program_over_there_is_named() {
    let (m, pc) = (Arc::new(Mutex::new(Middle::new())), plain());
    let mut a = window(&pc);
    connect(&mut a, &m);
    for link in a.ssh.links.values_mut() {
        link.features.clear()
    }
    act(&mut a, Act::Turn(true));
    let shown = page(&mut a);
    let old = "Uzak bilgisayardaki Huddlemux";
    assert!(has(&shown, old) && has(&shown, "ayarları eşitleyemiyor"));
    assert!(!m.lock().unwrap().path().exists());
}
#[test]
fn without_a_connection_the_page_says_so_and_the_change_waits() {
    let m = Arc::new(Mutex::new(Middle::new()));
    let pc = plain();
    let mut a = window(&pc);
    act(&mut a, Act::Turn(true));
    assert!(pc.state().on);
    assert!(has(&page(&mut a), "Şu an bağlı değil"));
    assert!(a.alike_pulse().is_none());
    pc.change(&m.lock().unwrap(), |p| p.theme = 3);
    let task = a.alike_minute();
    after(&mut a, task);
    connect(&mut a, &m);
    // The connection is there, so it does not take another minute.
    assert!(a.alike_pulse().is_some());
    act(&mut a, Act::Pulse);
    assert!(a.alike_pulse().is_none());
    assert_eq!(m.lock().unwrap().says("desktop/colors")["theme"], 3);
}
#[test]
fn a_failure_is_shown_and_tried_again() {
    let m = Arc::new(Mutex::new(Middle::new()));
    let pc = plain();
    let mut a = window(&pc);
    connect(&mut a, &m);
    act(&mut a, Act::Turn(true));
    fs::write(pc.home.0.join("persona.json"), "{").unwrap();
    act(&mut a, Act::Now);
    assert!(has(&page(&mut a), "persona.json okunamadı"));
    fs::remove_file(pc.home.0.join("persona.json")).unwrap();
    let task = a.alike_minute();
    after(&mut a, task);
    assert!(!has(&page(&mut a), "okunamadı"));
}
