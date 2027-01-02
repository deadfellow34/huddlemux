use super::*;
use crate::{
    testing::{WINDOW, Window},
    touched::Touched,
    worker::Output,
};
use huddlemux_core::{
    connection::Connection,
    git::snapshot::{FileChange, Kind},
    stream::Event,
};
use iced::widget::text_editor::Content;

/// A chat from the log. The third column is the place in it.
fn app(connection: Connection, rows: &[(bool, &str, &str)]) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    let t = a.tab();
    t.chat.connection = connection;
    t.chat.cwd = "/proje".into();
    t.chat.id = Some("old".into());
    t.chat.model = Some("model-x".into());
    t.title = "Kargo listesi".into();
    let message = |(user, text, mark): &(bool, &str, &str)| {
        Doc::from_message(Message {
            user: *user,
            text: (*text).into(),
            mark: (!mark.is_empty()).then(|| (*mark).to_owned()),
            ..Default::default()
        })
    };
    t.put_before(rows.iter().map(message).collect());
    a
}
const TALK: [(bool, &str, &str); 5] = [
    (true, "Önbellek ekle", "t1"),
    (false, "Ekledim.", "t1"),
    (true, "Havuz kullan", "t2"),
    (false, "Kullandım.", "t2"),
    (true, "Testleri çalıştır", "t3"),
];
const SAID: [(bool, &str, &str); 5] = [
    (true, "Önbellek ekle", "u1"),
    (false, "Ekledim.", "u2"),
    (true, "Havuz kullan", "u3"),
    (false, "Kullandım.", "u4"),
    (true, "Testleri çalıştır", "u5"),
];
fn act(a: &mut App, act: Act) {
    let _ = a.update(act.into());
}
/// What the program answers comes after the press.
fn begin(a: &mut App, i: usize, anew: bool, can: bool) {
    let point = Point {
        tab: a.current().id,
        key: a.current().docs[i].key,
        anew,
    };
    act(a, Act::From(i, anew));
    assert!(a.current().id == point.tab, "nobody was asked yet");
    act(a, Act::Checked(point, can))
}
fn texts(t: &Tab) -> Vec<&str> {
    t.docs.iter().map(|d| d.raw.as_str()).collect()
}
fn at(name: &str) -> Option<Fork> {
    Fork::new("old", Some(name))
}

#[test]
fn a_message_is_written_anew_in_a_chat_beside_the_old_one() {
    let mut a = app(Connection::Codex, &TALK);
    a.tab().draft = Content::with_text("yarım");
    begin(&mut a, 2, true, true);
    let t = a.current();
    assert_eq!(texts(t), ["Önbellek ekle", "Ekledim."]);
    assert_eq!((&t.chat.fork, &t.chat.id), (&at("t1"), &None));
    assert_eq!(t.draft.text().trim_end(), "Havuz kullan");
    assert_eq!((t.title.as_str(), t.named), ("Kargo listesi (2)", true));
    assert_eq!(t.chat.model.as_deref(), Some("model-x"));
    let seen = Window::new().texts(&a);
    assert!(seen.contains(&KNOWS.into()), "{seen:?}");
    assert!(
        seen.contains(&"Fotoğraf veya dosya ekle…".into()),
        "{seen:?}"
    );
    assert!(!seen.contains(&STAYS.into()));
    let old = &a.tabs[0];
    assert_eq!((old.docs.len(), old.draft.text().trim_end()), (5, "yarım"));
    // A copy can be copied before anything was sent in it.
    begin(&mut a, 0, false, true);
    assert_eq!(a.current().chat.fork, at("t1"));
    assert_eq!(a.current().title, "Kargo listesi (3)");
    assert!(
        !Window::new()
            .texts(&a)
            .contains(&"Fotoğraf veya dosya ekle…".into())
    );
}

#[test]
fn a_new_chat_goes_on_after_the_answer() {
    let mut a = app(Connection::Claude, &SAID);
    a.tab().agent_limit = std::num::NonZeroU8::new(3);
    a.tab().hands = Some(huddlemux_core::hands::By::Codex);
    a.tab().rights.plan = true;
    begin(&mut a, 2, false, true);
    let t = a.current();
    assert_eq!(t.agent_limit, std::num::NonZeroU8::new(3));
    assert_eq!(t.hands, Some(huddlemux_core::hands::By::Codex));
    assert!(t.rights.plan, "it was to change nothing yet");
    assert_eq!((t.docs.len(), &t.chat.fork), (4, &at("u4")));
    assert!(t.draft.text().trim().is_empty());
    // A question without an answer is no place where Claude Code can stop.
    let _ = a.update(Msg::Focus(a.tabs[0].id));
    begin(&mut a, 4, false, true);
    assert!(a.current().transfer.is_some());
}

#[test]
fn only_a_place_that_the_assistant_finds_for_certain_counts() {
    let point = |a: &App, i, anew| {
        let t = a.current();
        t.point(t.kept(i, anew))
    };
    // Two messages in one turn cannot be told apart.
    let mut rows = TALK;
    rows[2].2 = "t1";
    let a = app(Connection::Codex, &rows);
    assert_eq!(point(&a, 2, true), None);
    assert_eq!(point(&a, 0, false), at("t2"));
    // Claude Code cannot go back behind a summary.
    let mut rows = SAID;
    rows[4].1 = "This session is being continued from a previous conversation that ran out";
    let a = app(Connection::Claude, &rows);
    assert_eq!(point(&a, 2, true), None);
    rows[4].1 = "/compact kısa";
    let a = app(Connection::Claude, &rows);
    assert_eq!(point(&a, 0, false), None);
    // An older log and an agent without such places.
    let mut rows = TALK;
    rows[1].2 = "";
    assert_eq!(point(&app(Connection::Codex, &rows), 2, true), None);
    let agent = huddlemux_core::connection::Profile::OpenCode;
    let a = app(Connection::LocalAcp(agent), &TALK);
    assert_eq!(point(&a, 2, true), None);
}

#[test]
fn quotes_go_along_where_the_assistant_cannot_do_it() {
    let mut a = app(Connection::Claude, &SAID);
    a.tab().draft = Content::with_text("yarım");
    begin(&mut a, 2, true, false);
    let mut w = Window::new();
    let seen = w.texts(&a);
    let why = |t: &String| t.starts_with("Claude bu sohbeti tam bu noktadan sürdüremiyor.");
    assert!(seen.iter().any(why), "{seen:?}");
    assert!(
        seen.iter().any(|t| t.starts_with("2 / 2 seçili")),
        "{seen:?}"
    );
    w.settle_on(&mut a, "2 mesajla aç");
    let t = a.current();
    assert_eq!(texts(t), ["Önbellek ekle", "Ekledim."]);
    assert!(t.chat.fork.is_none() && t.carry.as_ref().unwrap().count == 2);
    assert_eq!(t.draft.text().trim_end(), "Havuz kullan");
    // The old one stays, although it has nothing open.
    let old = &a.tabs[0];
    assert_eq!((old.docs.len(), old.draft.text().trim_end()), (5, "yarım"));
    assert!(old.transfer.is_none() && a.tabs.len() == 2);
}

/// What stands in the box goes out, and the assistant cannot copy the old session.
fn refuse(a: &mut App) {
    let t = a.tab();
    let words = t.draft.text().trim_end().to_owned();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(words.into(), None);
    t.apply_output(Output::Notice(Event::Notice(fork::LOST.into())));
    let chat = Box::new(t.chat.clone());
    t.apply_output(Output::Done(chat, Err(fork::LOST.into())))
}

#[test]
fn a_copy_that_the_assistant_cannot_make_goes_on_with_quotes() {
    let mut a = app(Connection::Codex, &TALK);
    begin(&mut a, 2, true, true);
    refuse(&mut a);
    // An earlier place would end the same way. The message that did not go out stays then.
    act(&mut a, Act::From(0, false));
    assert!(a.tab().transfer.take().is_some_and(|c| !c.begins_instead()));
    let mut w = Window::new();
    let seen = w.texts(&a);
    assert!(seen.contains(&fork::LOST.into()), "{seen:?}");
    assert!(!seen.contains(&"Düzenle".into()), "{seen:?}");
    w.settle_on(&mut a, QUOTES);
    w.settle_on(&mut a, "2 mesajla aç");
    let t = a.current();
    assert_eq!(texts(t), ["Önbellek ekle", "Ekledim."]);
    assert!(t.chat.fork.is_none() && t.carry.as_ref().unwrap().count == 2);
    assert_eq!(t.draft.text().trim_end(), "Havuz kullan");
    // Nobody needs the failed one any more.
    assert_eq!((t.title.as_str(), a.tabs.len()), ("Kargo listesi (2)", 2));
    // Unless something was written in it since.
    let _ = a.update(Msg::Focus(a.tabs[0].id));
    begin(&mut a, 2, true, true);
    refuse(&mut a);
    a.tab().draft = Content::with_text("yarım");
    w.settle_on(&mut a, QUOTES);
    w.settle_on(&mut a, "2 mesajla aç");
    assert_eq!(a.tabs.len(), 4);
    assert_eq!(a.tabs[2].draft.text().trim_end(), "yarım");
}

#[test]
fn the_first_message_needs_nothing_from_the_old_chat() {
    let mut a = app(Connection::Codex, &TALK);
    a.tab().end = Some(9);
    act(&mut a, Act::From(0, true));
    assert_eq!(a.tabs.len(), 1);
    assert!(a.toast.is_some(), "older messages are not here yet");
    a.tab().end = None;
    act(&mut a, Act::From(0, true));
    let t = a.current();
    assert!(t.docs.is_empty() && t.chat.fork.is_none() && !t.named);
    assert_eq!(t.draft.text().trim_end(), "Önbellek ekle");
    // Fetching or configuring model choices also increments the worker counter.
    a.tab().turn = 3;
    let mut w = Window::new();
    let attach = "Fotoğraf veya dosya ekle…".to_owned();
    assert!(w.texts(&a).contains(&attach));
    a.tab().begin_attempt("Önbellek ekle".into(), None);
    assert!(!w.texts(&a).contains(&attach));
}

#[test]
fn a_running_turn_tells_where_it_can_be_cut() {
    let mut a = app(Connection::Codex, &TALK[..4]);
    let t = a.tab();
    (t.turn, t.busy) = (1, true);
    t.begin_attempt("Testleri çalıştır".into(), None);
    t.apply_output(Output::Notice(Event::Mark(at("t9"))));
    assert_eq!((&t.docs[4].mark, &t.docs[5].mark), (&at("t9"), &at("t9")));
    assert_eq!(a.no_branch(false), Some("Yanıt sürüyor"));
    act(&mut a, Act::From(4, false));
    assert!(a.toast.is_some() && a.tabs.len() == 1);
    // The message that runs can be written anew all the same.
    begin(&mut a, 4, true, true);
    assert_eq!(a.current().chat.fork, at("t2"));
    let t = &mut a.tabs[0];
    t.apply_output(Output::Notice(Event::Mark(None)));
    assert!(t.docs.iter().all(|d| d.mark.is_none()));
}

#[test]
fn files_stay_as_they_are_and_the_way_back_is_named() {
    let mut a = app(Connection::Codex, &TALK[..4]);
    let changed = |a: &mut App| {
        let t = a.tab();
        t.turn += 1;
        t.busy = true;
        t.begin_attempt("Testleri çalıştır".into(), None);
        let mut touched = Touched::default();
        touched.files.push(FileChange {
            path: "src/liste.rs".into(),
            from: None,
            kind: Kind::Modified,
            added: Some(2),
            removed: None,
        });
        t.learn(t.turn, touched);
        (t.busy, t.response) = (false, None)
    };
    changed(&mut a);
    let turn = a.current().docs.last().unwrap().key;
    begin(&mut a, 2, true, true);
    assert_eq!(a.changed_there(), Some((0, 5)));
    let mut w = Window::new();
    assert!(w.texts(&a).contains(&STAYS.into()));
    w.settle_on(&mut a, "Değişiklikleri göster");
    assert_eq!(a.current().docs.last().unwrap().key, turn);
    assert_eq!(a.active, 0);
    // With the old chat goes the way there.
    a.active = 1;
    a.tabs.remove(0);
    a.active = 0;
    assert!(!w.texts(&a).contains(&STAYS.into()));
}

#[test]
fn the_menu_of_an_own_message_offers_both() {
    let mut a = app(Connection::Codex, &TALK);
    let rows = |a: &mut App, i| {
        let _ = a.update(Msg::Popup(Some(crate::app::Popup::Message(i))));
        let _ = a.update(Msg::PopupAt(None));
        let seen = Window::new().texts(a);
        [EDIT, HERE].map(|words| seen.contains(&words.into()))
    };
    assert_eq!(rows(&mut a, 2), [true, true]);
    assert_eq!(rows(&mut a, 3), [false, false]);
    let (a, _) = App::new();
    assert_eq!(a.no_branch(true), Some("Henüz mesajın yok"));
}

#[test]
fn names_are_counted_on() {
    let taken = |name: &str| ["Kargo", "Kargo (2)", "Sürüm (yeni)"].contains(&name);
    assert_eq!(second("Kargo", taken), "Kargo (3)");
    assert_eq!(second("Kargo (2)", taken), "Kargo (3)");
    assert_eq!(second("Sürüm (yeni)", taken), "Sürüm (yeni) (2)");
}

#[test]
fn another_computer_copies_its_own_chat_when_it_knows_how() {
    let mut a = app(Connection::Codex, &TALK);
    a.far("Ofis", "/srv/proje".into());
    let t = a.tab();
    (t.busy, t.loading) = (false, false);
    t.docs.clear();
    t.chat.id = Some("old".into());
    let v = serde_json::json!({"mark":"t1"});
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("Önbellek ekle".into(), None);
    t.docs[1].append("Ekledim.");
    t.marked_there(&v);
    assert_eq!(t.docs[1].mark, at("t1"));
    (t.busy, t.response) = (false, None);
    // An older one is not asked.
    act(&mut a, Act::From(0, false));
    assert!(a.current().transfer.is_some());
    a.tab().transfer = None;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.features.push("fork".into());
    begin(&mut a, 0, false, true);
    let t = a.current();
    assert_eq!((&t.chat.fork, t.ssh.as_ref().unwrap().key), (&at("t1"), 0));
    let mut new = serde_json::json!({"op":"new"});
    t.names_origin(&mut new);
    assert_eq!(new, serde_json::json!({"op":"new","from":"old","at":"t1"}));
    // It is no empty chat, although nothing is written in it.
    let (copy, tabs) = (t.id, a.tabs.len());
    for _ in 0..2 {
        let _ = a.update(Msg::New(Connection::Codex));
        assert!(a.current().welcome() && a.current().chat.fork.is_none());
        assert_eq!(a.tabs.len(), tabs + 1);
        let _ = a.update(Msg::Focus(copy));
    }
    assert_eq!(a.no_copy_there(), None);
    // The computer may have an older Ortak by the time it is sent.
    a.ssh.links.get_mut(&space).unwrap().features.clear();
    assert!(a.no_copy_there().is_some());
}
