use super::*;
use crate::testing::Window;
use huddlemux_core::digest::sha256;

fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|t| t.contains(words))
}
/// A window that was installed by the setup, and has heard of a newer version.
fn told() -> App {
    let mut a = App::new().0;
    a.about.renewal.sample = true;
    let _ = a.update(About::sample());
    let _ = a.update(Msg::Preferences(SettingsTab::About));
    a
}
fn arrives(a: &mut App) -> Setup {
    let bytes = b"MZ";
    let setup = setup::keep(Version::sample(1), bytes, sha256(bytes)).unwrap();
    let run = a.about.renewal.run;
    let _ = a.update(Act::Loaded(run, Ok(setup.clone())).into());
    setup
}
fn stands(a: &App) -> &'static str {
    match a.about.renewal.step {
        Step::Rests => "rests",
        Step::Loads { .. } => "loads",
        Step::Ready(_) => "ready",
        Step::Failed(_) => "failed",
    }
}

#[test]
fn nothing_is_loaded_before_the_press_and_a_stop_ends_it() {
    let mut a = told();
    let mut w = Window::new();
    assert_eq!(stands(&a), "rests");
    w.click(&mut a, "İndir ve kur");
    assert_eq!(stands(&a), "loads");
    let run = a.about.renewal.run;
    let _ = a.update(Act::Got(run, 17 * MB, 41 * MB).into());
    assert!(has(&w.texts(&a), "1.0.0 iniyor, 17 / 41 MB"));
    let Step::Loads { stop, .. } = &a.about.renewal.step else {
        panic!()
    };
    let stop = stop.clone();
    w.click(&mut a, "Vazgeç");
    assert!(stop.load(Relaxed) && stands(&a) == "rests");
    // What still comes of it is thrown away.
    let bytes = b"MZ";
    let late = setup::keep(Version::sample(1), bytes, sha256(bytes)).unwrap();
    let _ = a.update(Act::Loaded(run, Ok(late.clone())).into());
    assert_eq!(stands(&a), "rests");
    assert_eq!(late, late.clone());
    let _ = a.update(Act::Got(run, 1, 2).into());
    assert_eq!(stands(&a), "rests");
}
#[test]
fn an_old_or_equal_version_cannot_be_loaded() {
    let mut a = told();
    let _ = a.update(News::Told(Ok(Version::sample(0))).into());
    let _ = a.update(Act::Load.into());
    assert_eq!(stands(&a), "rests");
}
#[test]
fn whoever_works_elsewhere_is_only_told() {
    let mut a = told();
    let _ = a.update(Act::Load.into());
    let _ = a.update(Msg::SettingsDone);
    let setup = arrives(&mut a);
    assert_eq!(stands(&a), "ready");
    let words = a.toast.as_ref().unwrap().words();
    assert_eq!(words, "Huddlemux 1.0.0 indirildi, kurulmaya hazır.");
    assert!(!a.about.renewal.wanted && !a.asks_stop());
    setup.forget();
}
#[test]
fn a_running_answer_is_asked_about_first() {
    let mut a = told();
    a.tab().busy = true;
    let _ = a.update(Act::Load.into());
    let setup = arrives(&mut a);
    // The page is in view, but something runs: nothing happens by itself.
    assert!(stands(&a) == "ready" && !a.asks_stop());
    let mut w = Window::new();
    w.click(&mut a, "Kur ve yeniden başlat");
    assert!(a.asks_stop() && has(&w.texts(&a), "Güncelleme kurulacak"));
    a.ask_answer(false);
    assert!(!a.about.renewal.wanted && stands(&a) == "ready");
    // An end that has nothing to do with it starts no setup.
    a.tab().busy = false;
    assert!(a.renewal_starts().is_none());
    setup.forget();
}
#[test]
fn words_that_would_be_lost_are_asked_about_too() {
    let mut a = told();
    a.prefs.resume = false;
    a.tab().draft = iced::widget::text_editor::Content::with_text("yarım söz");
    let _ = a.update(Act::Load.into());
    let setup = arrives(&mut a);
    assert!(stands(&a) == "ready" && !a.asks_stop());
    let _ = a.update(Act::Install.into());
    assert!(a.asks_stop());
    let mut w = Window::new();
    assert!(has(&w.texts(&a), "göndermediğin yazılar silinir"));
    setup.forget();
}
#[test]
fn it_goes_on_here_when_the_setup_does_not_start() {
    let mut a = told();
    let _ = a.update(Act::Load.into());
    let setup = arrives(&mut a);
    // In a test no program starts, which is the same as one that Windows has refused.
    assert_eq!(stands(&a), "failed");
    assert!(!a.about.renewal.wanted && !a.asks_stop());
    let mut w = Window::new();
    let texts = w.texts(&a);
    assert!(has(&texts, "Kurulum başlatılamadı.") && has(&texts, "Yeniden dene"));
    setup.forget();
}
#[test]
fn another_copy_of_the_program_leads_to_the_page() {
    let mut a = told();
    a.about.renewal.sample = false;
    let mut w = Window::new();
    let page = w.clicked(&a, "İndir");
    assert!(matches!(&page[..], [Msg::OpenLink(page)] if page.ends_with("/releases/tag/v1.0.0")));
}
