use super::*;
use crate::worker::Handle;

fn app(cap: Cap) -> App {
    let mut a = App::new().0;
    a.prefs.cap = cap;
    let t = a.tab();
    t.busy = true;
    t.title = "Kargo".into();
    t.worker = Some(Handle::idle().0);
    a
}
fn today(a: &mut App, usd: f64) {
    let library = std::sync::Arc::make_mut(&mut a.library);
    (library.today, library.day) = (usd, time::day(time::now()))
}

/// The words of the toast, which is gone after that.
fn said(a: &mut App) -> String {
    let words = a.toast.as_ref().unwrap().words();
    a.toast = None;
    words
}

#[test]
fn a_limit_is_said_once_and_stops_only_who_wants_that() {
    let cap = Cap {
        chat: 5,
        day: 20,
        stop: false,
    };
    let mut a = app(cap);
    a.tab().state.stats.usd = 4.99;
    let _ = a.watch_cap();
    assert!(a.toast.is_none());
    a.tab().state.stats.usd = 5.;
    let _ = a.watch_cap();
    let words = said(&mut a);
    assert!(words.contains("Kargo") && words.contains("5 $"), "{words}");
    assert!(!a.current().cancelled && !a.spent_out(a.current().id));
    let _ = a.watch_cap();
    assert!(a.toast.is_none(), "once");
    // The day, with the wish to stop.
    a.prefs.cap.stop = true;
    today(&mut a, 20.);
    let _ = a.watch_cap();
    let words = said(&mut a);
    assert!(
        words.contains("Bugünkü") && words.contains("durduruldu"),
        "{words}"
    );
    assert!(a.current().cancelled && a.spent_out(a.current().id));
    a.tab().cancelled = false;
    let _ = a.watch_cap();
    assert!(!a.current().cancelled, "a new message goes on");
}
#[test]
fn what_was_spent_yesterday_does_not_stop_the_work_of_today() {
    let mut a = app(Cap {
        day: 20,
        stop: true,
        ..Cap::default()
    });
    today(&mut a, 25.);
    std::sync::Arc::make_mut(&mut a.library).day -= 1;
    let _ = a.watch_cap();
    assert_eq!(a.spent_today(), 0.);
    assert!(a.toast.is_none() && !a.current().cancelled);
}
#[test]
fn without_a_limit_nothing_is_said() {
    let mut a = app(Cap::default());
    a.tab().state.stats.usd = 9_999.;
    today(&mut a, 9_999.);
    let _ = a.watch_cap();
    assert!(a.toast.is_none() && !a.spent_out(a.current().id));
}
#[test]
fn a_limit_survives_a_restart_and_a_strange_one_is_none() {
    let cap = Cap {
        chat: 50,
        day: 250,
        stop: true,
    };
    let read = |text: &str| Cap::read(&huddlemux_core::json::parse(text.as_bytes()).unwrap());
    assert_eq!(read(&cap.write()), cap);
    assert_eq!(read("[7,-3,false]"), Cap::default());
    assert_eq!(read("null"), Cap::default());
}
#[test]
fn what_was_spent_over_ssh_counts_for_the_day_and_is_stopped_there() {
    let mut a = App::new().0;
    a.far("Ofis", std::env::temp_dir());
    a.prefs.cap = Cap {
        day: 5,
        stop: true,
        ..Cap::default()
    };
    let today = time::day(time::now());
    let _ = a.watch_cap();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let _ = a.update(Act::Told(space.clone(), today - 1, Some(9.)).into());
    assert_eq!(a.spent_today(), 0.);
    a.tab().busy = true;
    let _ = a.update(Act::Told(space, today, Some(6.)).into());
    assert_eq!(a.spent_today(), 6.);
    let words = a.toast.as_ref().unwrap().words();
    assert!(
        words.contains("5 $") && words.contains("durduruldu"),
        "{words}"
    );
    assert!(a.current().cancelled);
}

#[test]
fn an_answer_over_ssh_is_stopped_from_any_page() {
    let mut a = App::new().0;
    a.far("Ofis", std::env::temp_dir());
    a.prefs.cap = Cap {
        day: 5,
        stop: true,
        ..Cap::default()
    };
    a.tab().busy = true;
    let far = a.active;
    // The user looks at the settings of another chat meanwhile.
    let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
    let _ = a.update(Msg::Page(Page::Settings));
    let view = a.current().id;
    today(&mut a, 6.);
    let _ = a.watch_cap();
    assert!(a.tabs[far].cancelled);
    assert!(a.toast.as_ref().unwrap().words().contains("durduruldu"));
    assert_eq!((a.current().id, a.page), (view, Page::Settings));
}
