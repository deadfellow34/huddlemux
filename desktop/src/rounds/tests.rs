use super::*;
use crate::app::Doc;
use crate::worker::Handle;
use huddlemux_core::jobs::Brief;

fn app() -> App {
    let mut a = App::new().0;
    let t = a.tab();
    t.chat.cwd = std::env::temp_dir();
    t.chat.connection = Connection::Codex;
    let (worker, orders) = Handle::idle();
    // Nobody answers, but the messages have somewhere to go.
    std::mem::forget(orders);
    t.worker = Some(worker);
    t.add_doc(Doc::new(true, "Testleri düzelt".into()));
    a
}
fn end(state: State, output: &str) -> Outcome {
    let brief = Brief {
        id: 7,
        who: "Yerel".into(),
        title: "cargo test".into(),
        line: "cargo test".into(),
        state,
        told: "Hata 101".into(),
        seconds: 3,
        dir: String::new(),
    };
    Outcome {
        brief,
        output: output.into(),
    }
}
/// The command is on its way for the first time.
fn begun(a: &mut App, most: u8) -> (u64, u64) {
    let _ = a.update(Act::Open.into());
    let _ = a.update(Act::Command("cargo test".into()).into());
    let _ = a.update(Act::Most(most).into());
    let _ = a.update(Act::Start.into());
    let t = a.current();
    let r = t.rounds.as_ref().unwrap();
    assert_eq!(r.stage, Stage::Begins);
    (t.id, r.serial)
}
fn read(a: &mut App, (id, serial): (u64, u64), end: Outcome) {
    let _ = a.update(Act::Begun(id, serial, Ok(Round::Begun(7, 0))).into());
    let _ = a.update(Act::Read(id, serial, Ok(Some(end))).into());
}
fn answered(a: &mut App, fine: bool) {
    let t = a.tab();
    (t.busy, t.followups.ready, t.response) = (false, fine, None);
    let _ = a.rounds_follow();
}

#[test]
fn a_failed_command_becomes_the_next_message_until_it_succeeds() {
    let mut a = app();
    let who = begun(&mut a, 5);
    a.tab().draft = iced::widget::text_editor::Content::with_text("yarım");
    read(&mut a, who, end(State::Failed, "test kargo ... FAILED"));
    let t = a.current();
    assert!(t.busy);
    let sent = &t.docs.iter().rfind(|d| d.user).unwrap().raw;
    assert!(
        sent.contains("kargo ... FAILED") && sent.contains("düzelt"),
        "{sent}"
    );
    assert_eq!(t.draft.text().trim(), "yarım");
    assert_eq!(t.rounds.as_ref().unwrap().round, 1);
    answered(&mut a, true);
    assert_eq!(a.current().rounds.as_ref().unwrap().stage, Stage::Begins);
    read(&mut a, who, end(State::Done, "ok"));
    assert!(a.current().rounds.is_none() && !a.current().busy);
    assert!(a.toast.as_ref().unwrap().words().contains("geçti"));
}
#[test]
fn it_ends_after_the_last_round_and_when_an_answer_breaks_off() {
    let mut a = app();
    let who = begun(&mut a, 1);
    read(&mut a, who, end(State::Failed, "hata"));
    answered(&mut a, true);
    read(&mut a, who, end(State::Failed, "hata"));
    assert!(a.current().rounds.is_none());
    assert!(
        a.toast
            .as_ref()
            .unwrap()
            .words()
            .contains("1 turda bitmedi")
    );

    let mut a = app();
    let who = begun(&mut a, 3);
    read(&mut a, who, end(State::Failed, "hata"));
    answered(&mut a, false);
    assert!(a.current().rounds.is_none());
    // What comes later belongs to nobody.
    read(&mut a, who, end(State::Failed, "hata"));
    assert!(!a.current().busy);
}
#[test]
fn a_review_ends_when_nothing_was_changed_any_more() {
    let mut a = app();
    let _ = a.update(Act::Open.into());
    let _ = a.update(Act::Kind(Kind::Review(Connection::Claude)).into());
    let _ = a.update(Act::Start.into());
    let t = a.current();
    let who = (t.id, t.rounds.as_ref().unwrap().serial);
    read(&mut a, who, end(State::Done, "src/a.rs: sınır yanlış"));
    assert!(a.current().busy);
    answered(&mut a, true);
    let _ = a.update(Act::Begun(who.0, who.1, Ok(Round::Same)).into());
    assert!(a.current().rounds.is_none());
    assert!(a.toast.as_ref().unwrap().words().contains("kalmadı"));
}
#[test]
fn it_is_offered_only_where_it_can_work() {
    let a = app();
    assert_eq!(a.no_rounds(), None);
    let mut a = App::new().0;
    assert!(a.no_rounds().is_some());
    let _ = a.update(Act::Open.into());
    assert!(a.rounds.is_none());
}
/// Carries out what is asked of the other computer until nothing is left to do.
#[cfg(unix)]
fn until_quiet(a: &mut App, task: Task<Msg>) {
    let mut left = crate::testing::answers(task);
    while let Some(msg) = left.pop() {
        let next = a.update(msg);
        left.extend(crate::testing::answers(next))
    }
}
#[cfg(unix)]
fn far(command: &str) -> App {
    let mut a = App::new().0;
    a.far("Ofis", std::env::temp_dir());
    a.tab().add_doc(Doc::new(true, "Testleri düzelt".into()));
    assert_eq!(a.no_rounds(), None);
    let _ = a.update(Act::Open.into());
    let _ = a.update(Act::Command(command.into()).into());
    let task = a.update(Act::Start.into());
    until_quiet(&mut a, task);
    a
}
#[cfg(unix)]
#[test]
fn over_ssh_the_command_runs_there_and_its_failure_is_the_next_message() {
    let a = far("true");
    assert!(a.current().rounds.is_none());
    assert!(a.toast.as_ref().unwrap().words().contains("geçti"));

    let a = far("ls /yok/boyle/klasor");
    let t = a.current();
    let sent = &t.docs.iter().rfind(|d| d.user).unwrap().raw;
    assert!(
        sent.contains("/yok/boyle/klasor") && sent.contains("düzelt"),
        "{sent}"
    );
}
#[test]
fn an_older_ortak_there_is_named_as_the_reason() {
    let mut a = App::new().0;
    a.far_from("Ofis", std::env::temp_dir(), true);
    a.tab().add_doc(Doc::new(true, "Testleri düzelt".into()));
    assert!(a.no_rounds().unwrap().contains("güncelle"));
}
