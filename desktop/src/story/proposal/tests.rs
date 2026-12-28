use super::*;
use crate::{
    app::App,
    find::Ask as Seek,
    testing::{WINDOW, Window},
    worker::{Handle, Input, Output, Request, Wire},
};
use huddlemux_core::{
    connection::Connection,
    failure::Kind as Kinds,
    stream::{Answer, Ask, Event, Tool},
};
use iced::widget::text_editor;
use serde_json::json;
use std::sync::mpsc::Receiver;

const PLAN: &str = "# Takibe önbellek ekle\n\n1. `src/onbellek.rs` dosyasını yaz.\n2. Testleri çalıştır.\n\n```rust\nfn kur() {}\n```\n";

fn app(conn: Connection) -> (App, Receiver<Input>) {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    let (worker, asked) = Handle::idle();
    let t = a.tab();
    t.chat.connection = conn;
    t.chat.cwd = "/proje".into();
    t.worker = Some(worker);
    (a, asked)
}
fn say(a: &mut App, text: &str) {
    a.tab().draft = text_editor::Content::with_text(text);
    let _ = a.update(Msg::Send);
}
fn sent(asked: &Receiver<Input>) -> (Chat, String) {
    let input = asked.try_recv().expect("a message that was sent");
    let Command::Send(message) = input.cmd else {
        panic!("not a message")
    };
    (input.chat, message.text)
}
fn emit(a: &mut App, value: Output) {
    let _ = a.update(Msg::Wire(Wire {
        id: a.current().id,
        turn: a.current().turn,
        value,
        #[cfg(feature = "visual-test")]
        arrived: std::time::Instant::now(),
    }));
}
fn end(a: &mut App) {
    let chat = a.current().chat.clone();
    emit(a, Output::Done(Box::new(chat), Ok(())))
}
/// A chat whose last turn ended with a plan.
fn planned(conn: Connection) -> (App, Receiver<Input>) {
    let (mut a, asked) = app(conn);
    let _ = a.update(crate::composer::modes::Act::Plan.into());
    say(&mut a, "Önbellek nasıl eklenir?");
    assert!(sent(&asked).0.plan);
    emit(&mut a, Output::Notice(Event::Proposal(PLAN.into())));
    assert_eq!(a.current().proposed(), None, "the turn still runs");
    end(&mut a);
    assert_eq!(a.current().proposed(), Some(1));
    (a, asked)
}

#[test]
fn a_plan_waits_until_the_user_wants_it_carried_out() {
    for conn in [Connection::Codex, Connection::Claude] {
        let (mut a, asked) = planned(conn);
        let mut w = Window::new();
        let c = a.ink();
        assert_eq!(a.current().standing(c).unwrap().words, "Plan hazır");
        a.tab().draft = text_editor::Content::with_text("Sonra bunu da yap");
        w.settle_on(&mut a, "Planı uygula");
        let (chat, text) = sent(&asked);
        assert_eq!((text.as_str(), chat.plan), (GO, false));
        assert_eq!(a.current().draft.text().trim(), "Sonra bunu da yap");
        assert!(!a.current().rights.plan && a.current().proposed().is_none());
        // It is history now: only its title is left, and nothing to decide.
        let texts = w.texts(&a);
        assert!(texts.contains(&"Takibe önbellek ekle".into()), "{texts:?}");
        assert!(!texts.contains(&"Planı uygula".into()));
        end(&mut a);
        assert_eq!(a.current().proposed(), None);
        let _ = a.update(Act::Go(1).into());
        assert!(asked.try_recv().is_err());
    }
}
#[test]
fn planning_goes_on_when_the_yes_to_a_plan_was_not_sent() {
    let (mut a, asked) = planned(Connection::Codex);
    a.tab().chat.cwd = std::path::PathBuf::new();
    let _ = a.update(Act::Go(1).into());
    assert!(asked.try_recv().is_err() && !a.current().error.is_empty());
    assert!(a.current().rights.plan && a.current().proposed() == Some(1));
}
#[test]
fn a_message_instead_of_an_answer_asks_for_a_better_plan() {
    let (mut a, asked) = planned(Connection::Codex);
    say(&mut a, "İkinci adımı böl");
    let (chat, text) = sent(&asked);
    assert_eq!((text.as_str(), chat.plan), ("İkinci adımı böl", true));
    emit(&mut a, Output::Notice(Event::Proposal("# Yeni".into())));
    end(&mut a);
    assert_eq!(a.current().proposed(), Some(3));
    assert!(!Window::new().texts(&a).contains(&"Yeni".into()), "open");
}
#[test]
fn a_new_chat_gets_the_plan_and_no_more_than_edits() {
    for (mode, carried) in [
        (Mode::Provider, Mode::Provider),
        (Mode::Ask, Mode::Ask),
        (Mode::Edits, Mode::Edits),
        (Mode::Auto, Mode::Provider),
        (Mode::Full, Mode::Provider),
    ] {
        let (mut a, asked) = planned(Connection::Claude);
        a.tab().rights.mode = mode;
        a.tab().chat.effort = Some("high".into());
        let id = a.current().id;
        // The new chat has a worker of its own, which must not start here.
        a.tab().chat.cwd = std::path::PathBuf::new();
        let _ = a.update(Act::Anew(1).into());
        assert_eq!(a.tabs.len(), 2);
        let t = a.current();
        assert!(t.id != id && t.worker.is_none());
        assert_eq!(t.title, "Takibe önbellek ekle");
        assert_eq!((t.rights.mode, t.rights.plan), (carried, false));
        assert_eq!(t.chat.effort.as_deref(), Some("high"));
        assert!(asked.try_recv().is_err());
        // It is not offered twice.
        let old = a.tabs.iter().find(|t| t.id == id).unwrap();
        assert_eq!(old.proposed(), None);
    }
}
#[test]
fn the_request_that_goes_with_a_plan_is_answered_for_the_user() {
    let (mut a, _asked) = app(Connection::Claude);
    let (worker, answers) = Handle::asking(1);
    a.tab().worker = Some(worker);
    a.tab().turn = 4;
    a.tab().busy = true;
    a.tab().begin_attempt("Planla".into(), None);
    let id = a.current().id;
    let ask = |key| {
        let plan = Ask::with_plan("Plan", PLAN);
        Output::Ask(Request::of(id, 4, key, plan, None))
    };
    emit(&mut a, Output::Notice(Event::Proposal(PLAN.into())));
    emit(&mut a, ask(9));
    assert_eq!(answers.try_recv(), Ok((4, 9, Answer::Allow)));
    assert!(!a.current().waiting());
    // One that belongs to another turn or chat is nobody's to answer.
    for (id, turn) in [(id, 3), (id + 1, 4)] {
        let plan = Ask::with_plan("Plan", PLAN);
        let old = Request::of(id, turn, 9, plan, None);
        a.tab().apply_output(Output::Ask(old))
    }
    assert!(answers.try_recv().is_err() && !a.current().waiting());
    // Without room for the answer the user gets the card.
    for key in [10, 11] {
        emit(&mut a, ask(key))
    }
    assert_eq!(a.current().pending.len(), 1);
    assert_eq!(a.current().pending[0].key, 11);
}
/// A chat of another computer that makes a plan.
fn planning_there(conn: Connection) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.far("Ofis", "/srv/proje".into());
    a.ssh_offers(&["claude", "codex"]);
    let t = a.tab();
    t.chat.connection = conn;
    t.busy = true;
    t.ssh.as_mut().unwrap().key = 7;
    t.begin_attempt("Planla".into(), None);
    a
}
#[test]
fn a_plan_of_another_computer_waits_in_its_turn_like_one_of_this_computer() {
    // Claude Code asks with the plan, and Codex only ends its turn.
    let mut a = planning_there(Connection::Claude);
    let heard = a.far_hears();
    let plan = json!([{"token":"a".repeat(24),"action":"Plan","detail":PLAN.trim(),"plan":true}]);
    let told = a.far_tells_of(true, json!({ "permits": plan }));
    let _ = crate::testing::answers(told);
    assert!(!a.current().waiting(), "there is nothing to allow");
    let given = heard
        .lock()
        .unwrap()
        .iter()
        .filter(|v| v["op"] == "answer")
        .count();
    assert_eq!(given, 1);
    let _ = a.far_tells_of(false, json!({ "proposal": PLAN.trim() }));
    let pieces = &a.current().docs[1].pieces;
    let plans = pieces.iter().filter(|p| p.kind == Kind::Proposal);
    assert_eq!(plans.count(), 1, "it is told twice and stands there once");

    let mut b = planning_there(Connection::Codex);
    let _ = b.far_tells_of(false, json!({ "proposal": PLAN.trim() }));
    for a in [&a, &b] {
        assert_eq!(a.current().proposed(), Some(1));
        let plan = a.current().docs[1].proposal().unwrap();
        assert_eq!(plan.text, PLAN.trim(), "with all its lines");
        let texts = Window::new().texts(a);
        assert!(texts.contains(&"Planı uygula".into()), "{texts:?}");
    }
}
#[test]
fn a_plan_of_another_computer_is_carried_out_there() {
    let mut a = planning_there(Connection::Codex);
    let _ = a.far_tells_of(false, json!({ "proposal": PLAN.trim() }));
    a.tab().chat.effort = Some("high".into());
    let (id, space) = {
        let t = a.current();
        (t.id, t.ssh.as_ref().unwrap().space.clone())
    };
    let _ = a.update(Act::Anew(1).into());
    let t = a.current();
    assert!(t.id != id && t.busy, "{}", t.error);
    assert_eq!(t.ssh.as_ref().map(|s| &s.space), Some(&space));
    assert_eq!(t.chat.connection, Connection::Codex);
    assert_eq!(t.chat.effort.as_deref(), Some("high"));
    assert_eq!(t.title, "Takibe önbellek ekle");
}
#[test]
fn a_turn_that_brought_only_a_plan_was_not_for_nothing() {
    for (plan, kind) in [
        (Some(PLAN), Kinds::Interrupted),
        (Some(" "), Kinds::Unknown),
        (None, Kinds::Unknown),
    ] {
        let (mut a, asked) = app(Connection::Codex);
        say(&mut a, "Planla");
        let _ = sent(&asked);
        if let Some(plan) = plan {
            emit(&mut a, Output::Notice(Event::Proposal(plan.into())))
        }
        let chat = Box::new(a.current().chat.clone());
        emit(&mut a, Output::Done(chat, Err("koptu".into())));
        let turn = a.current().docs[1].attempt.as_ref().unwrap();
        assert_eq!(turn.failure.as_ref().unwrap().kind, kind, "{plan:?}");
        assert_eq!(a.current().proposed(), None);
    }
}
#[test]
fn only_the_latest_plan_of_a_finished_turn_can_be_carried_out() {
    let (mut a, asked) = app(Connection::Claude);
    say(&mut a, "Planla");
    let _ = sent(&asked);
    emit(&mut a, Output::Notice(Event::Proposal("# Bir".into())));
    emit(&mut a, Output::Delta("Bir düzeltme yapıyorum.".into()));
    emit(&mut a, Output::Notice(Event::Proposal("# İki".into())));
    let d = &a.current().docs[1];
    assert_eq!(d.proposal().unwrap().text, "# İki");
    let shown = d.pieces.iter().filter(|p| p.kind == Kind::Proposal);
    assert_eq!(shown.filter(|p| !p.text.is_empty()).count(), 1);
    a.tab().cancelled = true;
    end(&mut a);
    assert_eq!(a.current().proposed(), None, "the user stopped it");
    let _ = a.update(Act::Go(1).into());
    assert!(asked.try_recv().is_err());
}
#[test]
fn a_plan_is_copied_with_its_turn_and_found_when_it_is_folded() {
    let (mut a, _asked) = planned(Connection::Codex);
    assert_eq!(a.shown_text(1), PLAN.trim());
    let _ = a.update(Act::Copy(1).into());
    assert!(a.just_copied(Copied::Plan(a.current().id, 1)));
    let _ = a.update(Act::Fold(1).into());
    let folded = |a: &App| {
        Window::new()
            .texts(a)
            .contains(&"Takibe önbellek ekle".into())
    };
    assert!(folded(&a));
    let _ = a.update(Seek::Open.into());
    let _ = a.update(Seek::Text("testleri".into()).into());
    a.uncover(1, 0);
    assert!(!folded(&a));
    // The same once it was decided about, when it is folded by itself.
    a.tab().docs[1].attempt.as_mut().unwrap().spread = None;
    say(&mut a, "Başka bir şey");
    assert!(folded(&a));
    a.uncover(1, 0);
    assert!(!folded(&a));
}
#[test]
fn a_plan_stays_with_the_answer_when_the_work_is_folded() {
    let (mut a, asked) = app(Connection::Codex);
    say(&mut a, "Planla");
    let _ = sent(&asked);
    emit(&mut a, Output::Notice(Event::Remark("Bakıyorum.".into())));
    emit(&mut a, Output::Notice(Event::Proposal("# Plan".into())));
    let step = Tool {
        id: "1".into(),
        kind: "read".into(),
        detail: "a.rs".into(),
        status: "completed".into(),
        ..Default::default()
    };
    emit(&mut a, Output::Notice(Event::Tool(step)));
    emit(&mut a, Output::Delta("Hazır.".into()));
    end(&mut a);
    assert_eq!(a.shown_text(1), "# Plan\n\nHazır.");
}
#[test]
fn a_plan_is_named_after_its_heading() {
    for (plan, name, file) in [
        (PLAN, "Takibe önbellek ekle", "takibe-önbellek-ekle.md"),
        ("Önce **testler**\n\n## Sonra", "Sonra", "sonra.md"),
        (
            "\n  `a.rs` ve b/c: düzelt\nson",
            "a.rs ve b/c: düzelt",
            "a-rs-ve-b-c-düzelt.md",
        ),
        ("#\n***", "", "plan.md"),
        ("", "", "plan.md"),
    ] {
        assert_eq!(
            (title(plan).as_str(), file_name(plan, "plan").as_str()),
            (name, file)
        );
    }
    let long = "uzun ".repeat(60);
    assert!(title(&long).chars().count() <= TITLE + 1);
    assert!(
        file_name(&long, "plan").chars().count() <= NAME + 8
            && !file_name(&long, "plan").contains("--")
    );
}

/// The editor of a far chat looks for its files on the other computer.
#[test]
fn a_saved_plan_is_shown_on_this_computer() {
    let path = PathBuf::from("/masa/plan.md");
    let mut w = Window::new();
    let (mut a, _asked) = app(Connection::Codex);
    let _ = a.update(Act::Saved(Some(Ok(path.clone()))).into());
    let msgs = w.clicked(&a, "Aç");
    let opens =
        |m: &Msg| matches!(m, Msg::Editor(Open::File(file, None)) if file == "/masa/plan.md");
    assert!(msgs.iter().any(opens), "{msgs:?}");

    a.far("Ofis", "/srv/proje".into());
    let _ = a.update(Act::Saved(Some(Ok(path))).into());
    let msgs = w.clicked(&a, "Klasörü göster");
    let shows = |m: &Msg| match m {
        Msg::Act(crate::sidebar::act::Act::Folder(dir)) => dir.ends_with("masa"),
        _ => false,
    };
    assert!(msgs.iter().any(shows), "{msgs:?}");
}
