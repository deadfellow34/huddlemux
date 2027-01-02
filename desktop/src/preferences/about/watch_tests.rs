use super::*;
use crate::preferences::About;
use std::time::{Duration, Instant};

fn ready() -> App {
    let mut a = App::new().0;
    a.about.renewal.sample = true;
    a.prefs.auto_update = true;
    a.toast = None;
    a.waiting_toasts.clear();
    a
}
fn hears(a: &mut App, major: u64) {
    let _ = a.update(News::ToldSilent(Ok(Version::sample(major))).into());
}
fn long_ago(a: &mut App) {
    a.about.tried = a.about.tried.map(|at| at - EVERY);
}
fn words(a: &App) -> Option<String> {
    a.toast.as_ref().map(|t| t.words())
}

#[test]
fn it_asks_again_after_two_hours_and_not_before() {
    let mut a = ready();
    hears(&mut a, 0);
    let _ = a.update(Msg::Minute);
    assert!(!a.about.asking);
    long_ago(&mut a);
    let _ = a.update(Msg::Minute);
    assert!(a.about.asking);
}
#[test]
fn a_clock_that_was_set_back_does_not_stop_the_looking() {
    let mut a = ready();
    hears(&mut a, 0);
    a.about.tried = a.about.tried.map(|at| at + 10 * EVERY);
    let _ = a.update(Msg::Minute);
    assert!(a.about.asking);
}
#[test]
fn it_does_not_ask_when_the_setting_is_off() {
    let mut a = ready();
    a.prefs.auto_update = false;
    let _ = a.update(Msg::Minute);
    assert!(!a.about.asking);
}
#[test]
fn a_newer_version_is_said_once_and_stays_until_it_is_closed() {
    let mut a = ready();
    hears(&mut a, 1);
    assert_eq!(words(&a).as_deref(), Some("Huddlemux 1.0.0 hazır."));
    a.expire_toast(Instant::now() + Duration::from_secs(3600));
    assert!(words(&a).is_some());
    a.dismiss_toast();
    hears(&mut a, 1);
    assert_eq!(words(&a), None);
    hears(&mut a, 2);
    assert_eq!(words(&a).as_deref(), Some("Huddlemux 2.0.0 hazır."));
}
#[test]
fn a_still_newer_version_takes_the_place_of_the_older_word() {
    let mut a = ready();
    hears(&mut a, 1);
    hears(&mut a, 2);
    assert_eq!(words(&a).as_deref(), Some("Huddlemux 2.0.0 hazır."));
    assert!(a.waiting_toasts.is_empty());
}
#[test]
fn nothing_that_runs_is_touched_by_the_news() {
    let mut a = ready();
    a.tab().busy = true;
    let page = a.page;
    hears(&mut a, 1);
    assert!(a.tab().busy && a.page == page && !a.asks_stop());
    assert!(!a.renewal_wanted());
}
#[test]
fn a_look_that_fails_keeps_what_was_known() {
    let mut a = ready();
    hears(&mut a, 1);
    a.about.checked = Some(7);
    let _ = a.update(News::ToldSilent(Err("yok".into())).into());
    assert_eq!(a.about.latest, Some(Ok(Version::sample(1))));
    assert_eq!(a.about.checked, Some(7));
}
#[test]
fn a_download_takes_the_word_away_and_is_left_alone() {
    let mut a = ready();
    let _ = a.update(About::sample());
    a.about.latest = None;
    hears(&mut a, 1);
    let _ = a.update(renew::Act::Load.into());
    assert_eq!(words(&a), None);
    long_ago(&mut a);
    let _ = a.update(Msg::Minute);
    assert!(!a.about.asking);
    // An answer that was already on its way changes nothing.
    hears(&mut a, 2);
    assert_eq!(a.about.latest, Some(Ok(Version::sample(1))));
    assert_eq!(words(&a), None);
}
