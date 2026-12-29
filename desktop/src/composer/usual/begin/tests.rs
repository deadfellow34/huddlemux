use super::*;
use crate::{
    composer::modes::Act as Choose,
    probes::Probes,
    testing::Window,
    worker::{Command, Handle, Input},
};
use huddlemux_core::connection::Profile;
use iced::widget::text_editor::Content;
use serde_json::{Value, json};
use std::sync::mpsc::Receiver;

const AGY: Connection = Connection::LocalAcp(Profile::Antigravity);

fn app() -> App {
    let (mut a, _) = App::new();
    a.prefs = Prefs::default();
    a.prefs.dir = "/proje".into();
    a.diagnostics = Probes::sample("/proje".as_ref(), 0);
    a.tab().chat.cwd = "/proje".into();
    a
}
fn far() -> App {
    let mut a = app();
    a.far("Ofis", "/srv/proje".into());
    let offers = json!([
        {"bin":"claude","installed":true,"default":"opus","models":[
            {"name":"opus","levels":"low medium high max"},
            {"name":"sonnet","levels":"low medium"}]},
        {"bin":"codex","installed":true,"default":"gpt-6-luna","models":[
            {"name":"gpt-6-luna","levels":"low high"}]},
    ]);
    a.ssh_has(offers);
    a
}
fn fixed(a: &App, conn: Connection, model: Option<&str>, effort: Option<&str>) -> Begin {
    let own = |word: Option<&str>| word.map(String::from);
    let begin = a.prefs.fix(true);
    begin.with_choice(conn, own(model), own(effort))
}
fn set(a: &mut App, begin: Begin) {
    let _ = a.update(begin.into());
}
fn mode(a: &mut App, mode: Mode) {
    let begin = a.prefs.begin.clone().with_mode(mode);
    set(a, begin)
}
/// Sends a message in the chat in view, whose assistant is somebody else here.
fn say(a: &mut App, words: &str) -> Receiver<Input> {
    let (worker, asked) = Handle::idle();
    a.tab().worker = Some(worker);
    a.tab().draft = Content::with_text(words);
    let _ = a.update(Msg::Send);
    asked
}
fn heard(asked: &Receiver<Input>) -> Chat {
    let input = asked.try_recv().expect("nothing was sent");
    assert!(matches!(input.cmd, Command::Send(_)));
    input.chat
}
/// The request that brings a message to the other computer.
fn sent(a: &mut App, words: &str) -> Value {
    let heard = a.far_tells_back(|_| json!({"run": 1, "key": 1}));
    a.tab().draft = Content::with_text(words);
    let task = a.update(Msg::Send);
    crate::testing::run(a, task, |_| false);
    let heard = heard.lock().unwrap();
    let send = heard.iter().find(|v| v["text"] == words);
    send.cloned().unwrap_or_default()
}
fn picks(a: &App) -> (Option<&str>, Option<&str>) {
    let chat = &a.current().chat;
    (chat.model.as_deref(), chat.effort.as_deref())
}

#[test]
fn a_new_chat_here_goes_out_with_what_was_fixed() {
    let mut a = app();
    let begin = fixed(&a, Connection::Claude, Some("opus"), Some("max"));
    let begin = begin.with_partner(Connection::Claude).with_mode(Mode::Auto);
    set(&mut a, begin);
    // What is used in another chat changes nothing about it.
    let _ = a.update(Msg::New(Connection::Codex));
    let _ = a.update(Msg::Slash("/new".into()));
    assert_eq!(a.current().chat.connection, Connection::Claude);
    assert_eq!(picks(&a), (Some("opus"), Some("max")));
    let _ = a.update(Msg::Pick("model".into(), "sonnet".into()));
    a.tab().draft = Content::with_text("Taslak");
    let _ = a.update(Msg::Slash("/new".into()));
    assert_eq!(picks(&a), (Some("opus"), Some("max")));
    assert_eq!(a.current().rights.mode, Mode::Auto);
    let asked = say(&mut a, "Merhaba");
    let chat = heard(&asked);
    assert_eq!(
        (chat.connection, chat.mode),
        (Connection::Claude, Mode::Auto)
    );
    assert_eq!(
        (chat.model, chat.effort),
        (Some("opus".into()), Some("max".into()))
    );
}
#[test]
fn a_new_chat_over_ssh_goes_out_with_what_was_fixed() {
    let mut a = far();
    let begin = fixed(&a, Connection::Codex, Some("gpt-6-luna"), Some("high"));
    set(
        &mut a,
        begin.with_partner(Connection::Codex).with_mode(Mode::Edits),
    );
    let _ = a.update(Msg::Slash("/new".into()));
    let t = a.current();
    assert!(t.ssh.is_some());
    assert_eq!(t.chat.connection, Connection::Codex);
    let ask = sent(&mut a, "Merhaba");
    assert_eq!(ask["model"], "gpt-6-luna");
    assert_eq!(
        (&ask["effort"], &ask["mode"]),
        (&json!("high"), &json!("edits"))
    );
}
#[test]
fn what_was_used_last_goes_on_counting_until_something_is_fixed() {
    let mut a = app();
    let _ = a.update(Msg::New(Connection::Claude));
    let _ = a.update(Msg::Pick("model".into(), "opus".into()));
    let _ = a.update(Msg::Pick("effort".into(), "high".into()));
    // Fixing it for the first time takes over what counts today.
    let begin = a.prefs.fix(true);
    assert_eq!(begin.partner(), Some(Connection::Claude));
    assert_eq!(
        begin.choice(Connection::Claude),
        (Some("opus"), Some("high"))
    );
    set(&mut a, begin);
    let _ = a.update(Msg::Pick("model".into(), "sonnet".into()));
    assert_eq!(
        a.prefs.begin.choice(Connection::Claude),
        (Some("opus"), Some("high"))
    );
    let last = a.prefs.fix(false);
    set(&mut a, last);
    a.tab().draft = Content::with_text("Taslak");
    let _ = a.update(Msg::New(Connection::Claude));
    assert_eq!(picks(&a), (Some("sonnet"), None));
    // An API has no row of its own there, so its last choice stays.
    let begin = a.prefs.fix(true).with_partner(Connection::Claude);
    set(&mut a, begin);
    a.prefs.usual =
        Usual::read(&json::parse(br#"{"rows":[["/api codex","gpt-6-luna","low"]]}"#).unwrap());
    let _ = a.update(Msg::New(Connection::OpenAI));
    assert_eq!(picks(&a), (Some("gpt-6-luna"), Some("low")));
}
#[test]
fn a_chat_that_exists_keeps_its_own() {
    let mut a = app();
    let _ = a.update(Msg::New(Connection::Claude));
    a.tab().chat.id = Some("0198".into());
    let _ = a.update(Choose::Pick(Mode::Ask).into());
    // Not begun, but the user has picked something in it.
    a.tab().draft = Content::with_text("Taslak");
    let _ = a.update(Msg::New(Connection::Claude));
    let _ = a.update(Choose::Pick(Mode::Provider).into());
    let _ = a.update(Msg::Pick("model".into(), "sonnet".into()));
    a.tab().draft = Content::with_text("Taslak");
    let _ = a.update(Msg::New(Connection::Claude));
    let begin = fixed(&a, Connection::Claude, Some("opus"), None);
    set(&mut a, begin.with_mode(Mode::Auto));
    let of = |i: usize| {
        let t = &a.tabs[i];
        (t.rights.mode, t.chat.model.as_deref())
    };
    let last = a.tabs.len() - 1;
    assert_eq!(of(last - 2), (Mode::Ask, None));
    assert_eq!(of(last - 1), (Mode::Provider, Some("sonnet")));
    // Nobody has touched this one.
    assert_eq!(of(last), (Mode::Auto, Some("opus")));
}
#[test]
fn full_access_is_asked_about_once_in_a_run() {
    let mut a = app();
    let _ = a.update(Msg::New(Connection::Claude));
    mode(&mut a, Mode::Full);
    assert_eq!(a.current().rights.mode, Mode::Full);
    assert!(!a.asks_full(), "nothing was sent yet");
    let asked = say(&mut a, "Merhaba");
    assert!(a.asks_full() && asked.try_recv().is_err());
    // No: the message stays, and the assistant asks as it does by itself.
    let _ = a.update(Choose::Full(false).into());
    assert_eq!(a.current().draft.text().trim_end(), "Merhaba");
    assert_eq!(a.current().rights.mode, Mode::Provider);
    let _ = a.update(Msg::Send);
    assert_eq!(heard(&asked).mode, Mode::Provider);
    // The next one asks again. After a yes the message goes, and so does every later one.
    let _ = a.update(Msg::New(Connection::Claude));
    let asked = say(&mut a, "Merhaba");
    assert!(a.asks_full());
    let _ = a.update(Choose::Full(true).into());
    assert_eq!(heard(&asked).mode, Mode::Full);
    let _ = a.update(Msg::New(Connection::Codex));
    let asked = say(&mut a, "Merhaba");
    assert_eq!(heard(&asked).mode, Mode::Full);
    // Another computer is another question.
    a.far("Ofis", "/srv/proje".into());
    let ask = sent(&mut a, "Merhaba");
    assert!(a.asks_full() && ask.is_null());
    // Whoever picks another mode is asked again.
    let _ = a.update(Msg::New(Connection::Claude));
    a.active = 0;
    let _ = a.update(Choose::Pick(Mode::Ask).into());
    assert!(!a.extra.begin_full.contains(""));
}
#[test]
fn a_message_that_nobody_watches_never_has_unconfirmed_full_access() {
    let mut a = app();
    let _ = a.update(Msg::New(Connection::Claude));
    mode(&mut a, Mode::Full);
    let (worker, asked) = Handle::idle();
    a.tab().worker = Some(worker);
    let _ = a.dispatch(Command::Send("Merhaba".into()), None);
    assert_eq!(heard(&asked).mode, Mode::Provider);
    assert_eq!(a.current().rights.mode, Mode::Provider);
    // Picking it in the menu asks its own question too.
    let mut a = app();
    let _ = a.update(Msg::New(Connection::Claude));
    mode(&mut a, Mode::Full);
    let _ = a.update(Choose::Pick(Mode::Full).into());
    assert!(a.asks_full() && a.current().awaits_yes());
}
#[test]
fn the_narrower_mode_counts_where_the_choice_is_not_known() {
    let mut a = app();
    let _ = a.update(Msg::New(AGY));
    mode(&mut a, Mode::Ask);
    assert_eq!(a.current().rights.mode, Mode::Provider);
    let line = a.mode_refused().unwrap();
    assert!(line.contains("“Önce sor” seçeneğini bilmiyor"), "{line}");
    let mut w = Window::new();
    assert!(w.texts(&a).contains(&line), "the user is told");
    // An older Huddlemux at the other end decides by itself.
    a.far_from("Eski", "/srv/proje".into(), true);
    let line = a.mode_refused().unwrap();
    assert!(
        line.contains("uzak bilgisayardaki Huddlemux’u güncelle"),
        "{line}"
    );
    assert!(sent(&mut a, "Merhaba")["mode"].is_null());
}
#[test]
fn a_model_or_level_that_the_other_computer_lacks_is_left_out_and_said() {
    for (model, effort, had, words) in [
        (
            "fable",
            Some("high"),
            (None, None),
            "“Fable” uzak bilgisayarda yok",
        ),
        (
            "sonnet",
            Some("max"),
            (Some("sonnet"), None),
            "“En yüksek” çabası uzak",
        ),
    ] {
        let mut a = far();
        let begin = fixed(&a, Connection::Claude, Some(model), effort);
        set(&mut a, begin);
        a.tab().draft = Content::with_text("Taslak");
        let _ = a.update(Msg::New(Connection::Claude));
        assert_eq!(picks(&a), had);
        let line = a.mode_refused().unwrap();
        assert!(line.starts_with(words), "{line}");
        // A pick in the chat makes that old news.
        let _ = a.update(Msg::Pick("model".into(), "opus".into()));
        assert_eq!(a.mode_refused(), None);
    }
    // Without a model of its own the level has to fit the one that is used there.
    let mut a = far();
    let begin = fixed(&a, Connection::Claude, None, Some("high"));
    set(&mut a, begin);
    assert_eq!(picks(&a), (None, Some("high")));
}
#[test]
fn another_folder_or_assistant_never_makes_a_chat_freer_than_it_was_picked() {
    for (settings, picked, after) in [
        (Mode::Auto, None, Mode::Auto),
        (Mode::Auto, Some(Mode::Ask), Mode::Ask),
        (Mode::Auto, Some(Mode::Provider), Mode::Provider),
        (Mode::Edits, Some(Mode::Auto), Mode::Edits),
        (Mode::Provider, Some(Mode::Auto), Mode::Provider),
    ] {
        for switch in [
            Msg::Project(Some("/baska".into())),
            Msg::Switch(Connection::Claude),
        ] {
            let mut a = app();
            mode(&mut a, settings);
            let _ = a.update(Msg::New(Connection::Codex));
            if let Some(mode) = picked {
                let _ = a.update(Choose::Pick(mode).into());
            }
            let _ = a.update(switch.clone());
            let now = a.current().rights.mode;
            assert_eq!(now, after, "{settings:?} {picked:?} {switch:?}");
        }
    }
}
#[test]
fn it_outlives_the_window_and_a_file_is_not_trusted() {
    let mut a = app();
    let begin = fixed(&a, Connection::Claude, Some("opus"), Some("high"));
    let begin = begin.with_partner(AGY).with_mode(Mode::Auto);
    set(&mut a, begin.clone());
    let kept = Prefs::parse(a.prefs.encode().as_bytes()).begin;
    assert_eq!(kept, begin);
    assert_eq!(Prefs::parse(b"{}").begin, Begin::default());
    let odd = Prefs::parse(
        br#"{"begin":{"fixed":1,"mode":"bypassPermissions","with":{"partner":"/api codex",
        "rows":[["/sub claude","--dangerously","high"],["/api codex","gpt-6-luna",""]]}}}"#,
    );
    assert_eq!(odd.begin, Begin::default());
}
#[test]
fn the_window_starts_with_it_and_says_when_somebody_else_makes_it_freer() {
    let mut prefs = app().prefs;
    prefs.begin = prefs.fix(true).with_partner(Connection::Claude);
    prefs.begin.mode = Mode::Auto;
    prefs.usual.partner = Some(Connection::Codex);
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Init(Box::new((prefs, Default::default()))));
    let t = a.current();
    assert_eq!(
        (t.chat.connection, t.rights.mode),
        (Connection::Claude, Mode::Auto)
    );
    let mut before = a.prefs.clone();
    before.begin.mode = Mode::Ask;
    let _ = a.begin_told(&before);
    let mut w = Window::new();
    let words = "Yeni sohbetler artık “Otomatik” izniyle başlar.";
    assert!(w.texts(&a).iter().any(|t| t == words));
    // Ones own settings may allow more than being asked first.
    a.prefs.begin.mode = Mode::Provider;
    let _ = a.begin_told(&before);
    let words = "Yeni sohbetler artık “Kendi ayarların” izniyle başlar.";
    assert!(w.texts(&a).iter().any(|t| t == words));
    // The same or a stricter one needs no word.
    let mut quiet = app();
    quiet.prefs.begin.mode = Mode::Ask;
    let before = Prefs::default();
    let _ = quiet.begin_told(&before);
    assert!(
        !Window::new()
            .texts(&quiet)
            .iter()
            .any(|t| t.contains("izniyle"))
    );
}
#[test]
fn a_pick_survives_an_assistant_that_does_not_know_it() {
    for (picked, there) in [
        (Mode::Ask, "Önce sor"),
        (Mode::Edits, "Düzenlemeler serbest"),
    ] {
        let mut a = app();
        mode(&mut a, Mode::Auto);
        let _ = a.update(Msg::New(Connection::Claude));
        let _ = a.update(Choose::Pick(picked).into());
        let _ = a.update(Msg::Switch(AGY));
        assert_eq!(a.current().rights.mode, Mode::Provider);
        let line = a.mode_refused().expect("a word about it");
        assert!(line.contains(there), "{line}");
        let _ = a.update(Msg::Project(Some("/baska".into())));
        let _ = a.update(Msg::Switch(Connection::Claude));
        assert_eq!(a.current().rights.mode, picked);
        assert_eq!(a.mode_refused(), None);
    }
    // The own settings were picked, and the ones for new chats are freer.
    let mut a = app();
    mode(&mut a, Mode::Auto);
    let _ = a.update(Msg::New(Connection::Claude));
    let _ = a.update(Choose::Pick(Mode::Provider).into());
    for dir in ["/bir", "/iki", "/uc"] {
        let _ = a.update(Msg::Project(Some(dir.into())));
        assert_eq!(a.current().rights.mode, Mode::Provider, "{dir}");
    }
}
#[test]
fn a_remembered_yes_ends_with_another_choice_for_new_chats() {
    let mut a = app();
    a.prefs.bypass_policy = 1;
    let _ = a.update(Msg::New(Connection::Claude));
    let _ = a.update(Choose::Pick(Mode::Full).into());
    let _ = a.update(Choose::Full(true).into());
    a.tab().draft = Content::with_text("Taslak");
    let _ = a.update(Msg::Slash("/new".into()));
    assert_eq!(a.current().rights.mode, Mode::Full, "it is remembered");
    mode(&mut a, Mode::Ask);
    a.tab().draft = Content::with_text("Taslak");
    let _ = a.update(Msg::Slash("/new".into()));
    assert_eq!(a.current().rights.mode, Mode::Ask);
}
#[test]
fn a_window_that_was_picked_stays_when_the_settings_change() {
    let mut a = app();
    let _ = a.update(Msg::New(Connection::Codex));
    a.tab().chat.requested_window = Some(128_000);
    mode(&mut a, Mode::Edits);
    assert_eq!(a.current().chat.requested_window, Some(128_000));
}
#[test]
fn another_assistant_over_ssh_gets_its_fixed_model() {
    let mut a = far();
    let begin = fixed(&a, Connection::Codex, Some("gpt-6-luna"), Some("high"));
    set(&mut a, begin);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let _ = a.update(Msg::Switch(Connection::Codex));
    assert_eq!(a.current().chat.connection, Connection::Codex);
    assert_eq!(picks(&a), (Some("gpt-6-luna"), Some("high")));
}
#[test]
fn a_question_for_two_waits_for_the_yes_and_is_not_halved() {
    let mut a = app();
    mode(&mut a, Mode::Full);
    let _ = a.update(Msg::New(Connection::Claude));
    a.tab().draft = Content::with_text("Hangisi daha iyi?");
    let _ = a.update(crate::pair::Act::Ask.into());
    assert!(a.current().rights.asks);
    let _ = a.update(Choose::Full(true).into());
    let t = a.current();
    assert!(t.docs.is_empty() && !t.busy);
    assert_eq!(t.draft.text().trim(), "Hangisi daha iyi?");
}
