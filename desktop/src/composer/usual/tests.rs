use super::*;
use crate::{
    platform::Prefs,
    probes::Probes,
    worker::{Handle, Output, Wire},
};
use huddlemux_core::{connection::Profile, failure::Failure, stream::Event};
use iced::widget::text_editor::Content;

const COPILOT: Connection = Connection::LocalAcp(Profile::Copilot);

fn app(connection: Connection) -> App {
    let (mut a, _) = App::new();
    a.prefs.dir = "/proje".into();
    let t = a.tab();
    t.chat.connection = connection;
    t.chat.cwd = "/proje".into();
    a
}
fn pick(a: &mut App, key: &str, value: &str) {
    let _ = a.update(Msg::Pick(key.into(), value.into()));
    assert_eq!(a.current().error, "");
}
/// Model and effort of the chat in view, as it was made and as it is shown.
fn chosen(a: &App, connection: Connection) -> (Option<&str>, Option<&str>) {
    let t = a.current();
    assert_eq!(t.chat.connection, connection);
    let (model, effort) = (t.chat.model.as_deref(), t.chat.effort.as_deref());
    assert!(model.is_none_or(|m| m == t.state.model));
    assert!(effort.is_none_or(|e| e == t.state.effort));
    (model, effort)
}
fn new(a: &mut App, connection: Connection) -> (Option<&str>, Option<&str>) {
    let _ = a.update(Msg::New(connection));
    chosen(a, connection)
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
fn read(text: &str) -> Usual {
    Usual::read(&json::parse(text.as_bytes()).unwrap())
}

#[test]
fn a_new_chat_starts_with_the_last_choice_for_its_assistant() {
    let mut a = app(Connection::Claude);
    pick(&mut a, "model", "opus");
    pick(&mut a, "effort", "high");
    assert_eq!(
        new(&mut a, Connection::Claude),
        (Some("opus"), Some("high"))
    );
    // Another assistant has models of its own.
    assert_eq!(new(&mut a, Connection::Codex), (None, None));
    // The same from the start page, in another project and after the last chat.
    let _ = a.update(Msg::Switch(Connection::Claude));
    let last = (Some("opus"), Some("high"));
    assert_eq!(chosen(&a, Connection::Claude), last);
    a.tab().draft = Content::with_text("Bunu sonra gönderirim");
    a.tab().chat.id = Some("0198".into());
    let _ = a.update(Msg::Project(Some("/baska".into())));
    assert_eq!(a.current().chat.cwd, PathBuf::from("/baska"));
    assert_eq!(chosen(&a, Connection::Claude), last);
    let ids: Vec<u64> = a.tabs.iter().map(|t| t.id).collect();
    for id in ids {
        let _ = a.update(Msg::Close(id));
    }
    assert!(a.tabs.len() == 1 && a.current().chat.id.is_none());
    assert_eq!(chosen(&a, Connection::Claude), last);
    // Another model starts with its own effort, and "auto" is a choice too.
    pick(&mut a, "model", "sonnet");
    assert_eq!(new(&mut a, Connection::Claude), (Some("sonnet"), None));
    pick(&mut a, "model", "auto");
    assert_eq!(new(&mut a, Connection::Claude), (None, None));
}
#[test]
fn the_costly_levels_stay_in_the_chat_they_were_picked_in() {
    let mut a = app(Connection::Claude);
    pick(&mut a, "model", "opus");
    pick(&mut a, "effort", "high");
    for rare in ["max", "ultracode", "max+ultracode", "high+ultracode"] {
        pick(&mut a, "effort", rare);
        assert_eq!(chosen(&a, Connection::Claude).1, Some(rare));
        assert_eq!(
            new(&mut a, Connection::Claude),
            (Some("opus"), Some("high"))
        );
    }
    // Ultracode itself is not kept, the level beside it is.
    pick(&mut a, "effort", "low+ultracode");
    assert_eq!(new(&mut a, Connection::Claude), (Some("opus"), Some("low")));
    // The level before it belonged to another model.
    pick(&mut a, "model", "sonnet");
    pick(&mut a, "effort", "max");
    assert_eq!(new(&mut a, Connection::Claude), (Some("sonnet"), None));
}
#[test]
fn only_what_is_picked_for_this_computer_is_kept() {
    let mut a = app(Connection::Codex);
    a.far("Ofis", "/uzak/proje".into());
    a.tab().chat.connection = Connection::Claude;
    pick(&mut a, "model", "opus");
    assert_eq!(a.current().chat.model.as_deref(), Some("opus"));
    assert_eq!(a.prefs.usual.rows, []);
    // The way back leads to the last project and the last assistant here.
    a.prefs.usual.partner = Some(Connection::Claude);
    a.tabs.retain(|t| t.ssh.is_some());
    a.active = 0;
    let _ = a.update(crate::ssh::message(crate::ssh::Ui::Local));
    assert_eq!(chosen(&a, Connection::Claude), (None, None));
    assert_eq!(a.current().chat.cwd, PathBuf::from("/proje"));
}
#[test]
fn a_choice_outlives_the_window_and_a_file_is_not_trusted() {
    let mut a = app(Connection::Claude);
    pick(&mut a, "model", "opus");
    pick(&mut a, "effort", "high");
    let _ = new(&mut a, Connection::OpenAI);
    pick(&mut a, "model", "gpt-6-luna");
    let kept = Prefs::parse(a.prefs.encode().as_bytes()).usual;
    assert_eq!(
        (kept.partner, kept.rows.len()),
        (Some(Connection::OpenAI), 2)
    );
    assert_eq!(kept, a.prefs.usual);
    // A settings file of an older Ortak has none of it.
    assert_eq!(Prefs::parse(b"{}").usual, Usual::default());
    let odd = read(
        r#"{"partner":"/sub kimse","rows":[["/sub claude","--dangerously","high"],
        ["/sub codex","a\nb",""],["/acp agy","x","y"],["/sub codex","","-x"],[],"x",7]}"#,
    );
    assert_eq!(odd, Usual::default());
}
#[test]
fn the_first_chat_starts_with_the_assistant_of_the_last_run() {
    let usual = r#"{"partner":"/api codex","rows":[["/api codex","gpt-6.3-astra","none"]]}"#;
    let mut prefs = Prefs::default();
    (prefs.dir, prefs.usual) = ("/proje".into(), read(usual));
    let (mut a, _) = App::new();
    a.tab().draft = Content::with_text("Erken yazdım");
    let _ = a.update(Msg::Init(Box::new((prefs.clone(), Default::default()))));
    let t = a.current();
    assert_eq!(t.chat.cwd, prefs.dir);
    assert_eq!(t.draft.text().trim_end(), "Erken yazdım");
    // Which levels the model has is known when the models are read.
    assert_eq!(t.chat.effort.as_deref(), Some("none"));
    a.library = Default::default();
    a.settle_levels();
    let astra = Some("gpt-6.3-astra");
    assert_eq!(chosen(&a, Connection::OpenAI), (astra, None));
    assert_eq!(new(&mut a, Connection::OpenAI), (astra, None));

    // An assistant that is gone makes room, unless it was chosen by hand.
    prefs.usual.partner = Some(COPILOT);
    for chosen in [false, true] {
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Init(Box::new((prefs.clone(), Default::default()))));
        assert_eq!(a.current().chat.connection, COPILOT);
        a.meet_partner();
        // Nobody has looked for the programs yet.
        assert_eq!(a.current().chat.connection, COPILOT);
        a.diagnostics = Probes::sample(&prefs.dir, 0);
        if chosen {
            let _ = a.update(Msg::Switch(Connection::Claude));
            let _ = a.update(Msg::Switch(COPILOT));
        }
        a.meet_partner();
        let now = a.current().chat.connection;
        assert_eq!(now == COPILOT, chosen);
        assert!(chosen || a.diagnostics.installed(now));
        assert_eq!(a.current().chat.cwd, prefs.dir);
    }
}
#[test]
fn a_model_the_account_may_not_use_is_not_taken_again() {
    let mut a = app(Connection::Claude);
    pick(&mut a, "model", "fable");
    for kind in [Kind::Limit, Kind::Model] {
        let (worker, _asked) = Handle::idle();
        a.tab().worker = Some(worker);
        a.tab().draft = Content::with_text("Merhaba");
        let _ = a.update(Msg::Send);
        let chat = Box::new(a.current().chat.clone());
        emit(&mut a, Output::Notice(Event::Failure(Failure::of(kind))));
        emit(&mut a, Output::Done(chat, Err("hata".into())));
        let model = new(&mut a, Connection::Claude).0;
        assert_eq!(model, (kind == Kind::Limit).then_some("fable"));
    }
}
#[test]
fn a_model_picked_during_an_answer_is_saved_at_once_and_a_later_choice_stays() {
    use std::cell::Cell;
    let mut a = app(Connection::Claude);
    let (worker, _asked) = Handle::idle();
    a.tab().worker = Some(worker);
    a.tab().draft = Content::with_text("Merhaba");
    let _ = a.update(Msg::Send);
    let (first, turn) = (a.current().id, a.current().turn);
    let chat = Box::new(a.current().chat.clone());
    assert!(a.current().busy);
    let task = a.update(Msg::Pick("model".into(), "opus".into()));
    let saved = Cell::new(false);
    crate::testing::run(&mut a, task, |m| {
        saved.set(saved.get() || matches!(m, Msg::Saved(Ok(()))));
        false
    });
    assert!(saved.get(), "nothing writes the choice");
    // The answer still runs and keeps its own model.
    assert_eq!(a.current().chat.model, None);
    assert_eq!(new(&mut a, Connection::Claude), (Some("opus"), None));
    pick(&mut a, "model", "sonnet");
    let _ = a.update(Msg::Wire(Wire {
        id: first,
        turn,
        value: Output::Done(chat, Ok(())),
        #[cfg(feature = "visual-test")]
        arrived: std::time::Instant::now(),
    }));
    let t = a.tabs.iter().find(|t| t.id == first).unwrap();
    assert_eq!(t.chat.model.as_deref(), Some("opus"));
    assert_eq!(new(&mut a, Connection::Claude), (Some("sonnet"), None));
}
