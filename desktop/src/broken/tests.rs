use super::*;
use crate::{app::App, testing::Window, turn::Attempt, worker::Handle};
use huddlemux_core::{connection::Connection, failure::Failure, stream::Tool};
use iced::widget::text_editor::Content;

/// A chat whose only turn ended like this, after a step or before one.
fn broke(kind: Kind, begun: bool) -> App {
    let (mut a, _) = App::new();
    a.left = false;
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.cwd = std::env::temp_dir();
    t.worker = Some(Handle::idle().0);
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Testleri çalıştır".into(), None);
    let attempt = t.attempt().unwrap();
    if begun {
        attempt.step(&Tool {
            id: "1".into(),
            name: "Komut".into(),
            input: "make".into(),
            ..Default::default()
        })
    }
    attempt.finish(true, false, kind == Kind::Cancelled);
    attempt.failure = Some(Failure::of(kind));
    t.busy = false;
    a
}
fn last(a: &App) -> &Attempt {
    let d = a.current().docs.last().unwrap();
    d.attempt.as_deref().unwrap()
}
fn sees(a: &App, what: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t == what)
}

#[test]
fn an_answer_that_broke_off_goes_on_and_keeps_the_box() {
    for kind in [Kind::Silent, Kind::Closed, Kind::Interrupted, Kind::Busy] {
        let mut a = broke(kind, true);
        assert!(sees(&a, TITLE) && sees(&a, ANEW), "{kind:?}");
        assert!(!sees(&a, "Yeniden dene") && !sees(&a, "Bağlantıları aç"));
        a.tab().draft = Content::with_text("sonra bak");
        let mut w = Window::new();
        w.texts(&a);
        let msgs = w.clicked(&a, TITLE);
        let id = last(&a).id;
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Msg::Broken(Act::GoOn(_, n)) if *n == id))
        );
        for m in msgs {
            let _ = a.update(m);
        }
        let t = a.current();
        let sent: Vec<_> = t.docs.iter().filter(|d| d.user).map(|d| &*d.raw).collect();
        assert_eq!(sent, ["Testleri çalıştır", "Devam et"], "{kind:?}");
        assert_eq!(t.draft.text().trim(), "sonra bak");
    }
}
#[test]
fn a_turn_without_work_is_only_tried_again() {
    let mut a = broke(Kind::Closed, false);
    assert!(sees(&a, "Yeniden dene") && !sees(&a, TITLE) && !sees(&a, ANEW));
    let (tab, id) = (a.current().id, last(&a).id);
    let _ = a.update(Act::GoOn(tab, id).into());
    assert_eq!(a.current().docs.len(), 2);
}
#[test]
fn what_was_refused_does_not_go_on() {
    for kind in [Kind::Refused, Kind::Length] {
        assert!(!sees(&broke(kind, true), TITLE), "{kind:?}")
    }
    // The way to the login stays where it helps.
    let a = broke(Kind::Login, true);
    assert!(sees(&a, "Bağlantıları aç") && sees(&a, TITLE));
}
