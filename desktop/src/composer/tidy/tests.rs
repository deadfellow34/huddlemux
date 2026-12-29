use super::*;
use crate::testing::Window;
use iced::widget::text_editor::Edit;

const HASTY: &str = "bi bak suna @src/app.rs acilmiyo galiba dun bozuldu";
const CLEAR: &str = "@src/app.rs açılmıyor, şuna bir bak. Galiba dün bozuldu.";

fn app(words: &str) -> App {
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    a.tab().draft = Content::with_text(words);
    a
}
/// Presses the button and lets the assistant bring this.
fn go(a: &mut App, brings: Result<&'static str, &'static str>) {
    BRINGS.set(Some(brings));
    let _ = a.update(Act::Go.into());
    let Some(Desk::Runs(wait)) = a.tidy_desk() else {
        panic!("it runs")
    };
    let told = brings.map(str::to_owned).map_err(str::to_owned);
    let (id, n, asked) = (a.current().id, wait.n, HASTY.to_owned());
    let _ = a.update(Act::Told(id, n, asked, told).into());
}
fn sees(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(words))
}

#[test]
fn the_button_comes_with_a_message_that_has_enough_words() {
    for (words, on) in [
        ("", false),
        ("Testleri çalıştır lütfen", false),
        ("/compact bir iki üç dört beş altı", false),
        (HASTY, true),
    ] {
        assert_eq!(app(words).tidies(), on, "{words}")
    }
    let mut a = app(HASTY);
    assert!(sees(&a, NAME));
    a.prefs.reading.tidy = false;
    assert!(!a.tidies());
}
#[test]
fn the_new_text_is_shown_beside_the_old_one_and_taken_only_with_a_click() {
    let mut a = app(HASTY);
    go(&mut a, Ok(CLEAR));
    assert!(sees(&a, CLEAR) && sees(&a, "Senin yazdığın"));
    assert_eq!(a.current().draft.text(), HASTY);
    let _ = a.update(Act::Take.into());
    assert_eq!(a.current().draft.text(), CLEAR);
    assert!(a.current().docs.is_empty() && !sees(&a, "Senin yazdığın"));
    // The same button brings the old text back.
    assert!(sees(&a, BACK));
    let _ = a.update(Act::Back.into());
    assert_eq!(a.current().draft.text(), HASTY);
    assert!(sees(&a, NAME));
}
#[test]
fn escape_and_kalsin_leave_the_text_as_it_was() {
    for leave in [Msg::Escape, Act::Leave.into()] {
        let mut a = app(HASTY);
        go(&mut a, Ok(CLEAR));
        let _ = a.update(leave);
        assert!(a.tidy_desk().is_none());
        assert_eq!(a.current().draft.text(), HASTY);
    }
}
#[test]
fn a_name_that_is_missing_is_told() {
    let mut a = app(HASTY);
    go(&mut a, Ok("Uygulama açılmıyor, şuna bir bak."));
    assert!(sees(&a, "Yeni metinde yok: @src/app.rs"));
}
#[test]
fn what_was_typed_meanwhile_is_not_lost() {
    let mut a = app(HASTY);
    BRINGS.set(Some(Ok(CLEAR)));
    let _ = a.update(Act::Go.into());
    let Some(Desk::Runs(wait)) = a.tidy_desk() else {
        panic!("it runs")
    };
    let n = wait.n;
    let _ = a.update(Msg::Edit(Action::Edit(Edit::Insert('!'))));
    let more = a.current().draft.text();
    let told = Act::Told(a.current().id, n, HASTY.into(), Ok(CLEAR.into()));
    let _ = a.update(told.into());
    let _ = a.update(Act::Take.into());
    let _ = a.update(Act::Back.into());
    assert_eq!(a.current().draft.text(), more);
}
#[test]
fn it_ends_with_a_stop_and_with_the_message() {
    let mut a = app(HASTY);
    for ends in ["stop", "sent"] {
        a.tab().draft = Content::with_text(HASTY);
        BRINGS.set(Some(Ok(CLEAR)));
        let _ = a.update(Act::Go.into());
        assert!(sees(&a, RUNS));
        let Some(Desk::Runs(wait)) = a.tidy_desk() else {
            panic!("it runs")
        };
        let (n, stop) = (wait.n, wait.stop.clone());
        match ends {
            "stop" => _ = a.update(Act::Stop.into()),
            _ => {
                a.tab().draft = Content::new();
                let _ = a.update(Msg::Tick);
            }
        }
        assert!(stop.load(Ordering::Relaxed), "{ends}");
        let told = Act::Told(a.current().id, n, HASTY.into(), Ok(CLEAR.into()));
        let _ = a.update(told.into());
        assert!(a.tidy_desk().is_none(), "{ends}");
    }
}
#[test]
fn a_failure_and_a_clear_message_are_told() {
    let mut a = app(HASTY);
    go(&mut a, Err("Claude kotan doldu."));
    assert!(sees(&a, "Claude kotan doldu.") && a.tidy_desk().is_none());
    let mut a = app(HASTY);
    go(&mut a, Ok(HASTY));
    assert!(sees(&a, "zaten açık") && a.tidy_desk().is_none());
}
#[test]
fn an_older_host_is_not_asked() {
    let mut a = app("");
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    a.tab().draft = Content::with_text(HASTY);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().write = true;
    let _ = a.update(Act::Go.into());
    assert!(a.tidy_desk().is_none() && sees(&a, "orada güncelle"));
}
