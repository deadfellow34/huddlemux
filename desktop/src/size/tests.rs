use super::*;
use crate::{
    app::Doc,
    testing::{WINDOW, Window, answers},
    worker::{Handle, Input, Output, Wire},
};
use huddlemux_core::{connection::Profile, remote::bridge::SUBAGENT_LIMIT};
use iced::widget::text_editor::Content;
use std::{path::PathBuf, sync::Arc, sync::mpsc::Receiver};

const CODEX: Connection = Connection::Codex;
const CLAUDE: Connection = Connection::Claude;
const AGY: Connection = Connection::LocalAcp(Profile::Antigravity);
const MODELS: &str = r#"{"models":[{"slug":"gpt-6.3-astra","visibility":"list","context_window":272000,"max_context_window":872000,"effective_context_window_percent":95,"supported_reasoning_levels":[{"effort":"low"}]}]}"#;

struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Home {
    fn new(name: &str) -> Self {
        let dir = format!("huddlemux-size-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("models_cache.json"), MODELS).unwrap();
        Self(dir)
    }
    /// The window as it starts on this computer, with one chat.
    fn app(&self, conn: Connection, id: Option<&str>) -> App {
        let mut a = App::new().0;
        let _ = a.update(Msg::Size(WINDOW));
        a.sizes = Shelf::at(&self.0);
        let models = Catalog::from_homes(&self.0, &self.0.join("claude"));
        Arc::make_mut(&mut a.library).catalog = Arc::new(models);
        a.tab().chat.connection = conn;
        a.tab().chat.cwd = "/proje".into();
        a.tab().chat.id = id.map(str::to_owned);
        a.tab().chat.model = (conn == CODEX).then(|| "gpt-6.3-astra".into());
        if id.is_some() {
            a.tab().add_doc(Doc::new(true, "Soru".into()));
            a.tab().add_doc(Doc::new(false, "Yanıt".into()));
        }
        let _ = a.update(Msg::Release);
        a
    }
}
fn hears(a: &mut App) -> Receiver<Input> {
    let (worker, asked) = Handle::idle();
    a.tab().worker = Some(worker);
    asked
}
fn type_in(a: &mut App, line: &str) {
    a.tab().draft = Content::with_text(line);
    let _ = answers(a.update(Msg::Send));
}
/// Sends a message, and tells which size its program was given.
fn window_of(a: &mut App, asked: &Receiver<Input>) -> Option<u64> {
    type_in(a, "Devam et");
    asked
        .try_recv()
        .expect("nothing was sent")
        .chat
        .requested_window
}
fn done(a: &mut App, id: &str) {
    let mut chat = a.current().chat.clone();
    chat.id = Some(id.into());
    let _ = a.update(Msg::Wire(Wire {
        id: a.current().id,
        turn: a.current().turn,
        value: Output::Done(Box::new(chat), Ok(())),
        #[cfg(feature = "visual-test")]
        arrived: std::time::Instant::now(),
    }));
}
fn act(a: &mut App, act: Act) {
    let id = a.current().id;
    let _ = a.update(Msg::ContextSize(id, act));
}
fn has(a: &App, words: &str) -> bool {
    let all = Window::new().texts(a);
    all.iter().any(|text| text.contains(words))
}

#[test]
fn the_card_offers_what_this_model_can_and_the_next_message_takes_it_along() {
    let home = Home::new("card");
    let mut a = home.app(CODEX, Some("bir"));
    let asked = hears(&mut a);
    assert_eq!(
        window_of(&mut a, &asked),
        None,
        "nobody has picked anything"
    );
    done(&mut a, "bir");
    type_in(&mut a, "/context");
    let mut w = Window::new();
    let texts = w.texts(&a);
    for words in [
        "Bağlam boyutu",
        "Otomatik · 258K",
        "400K",
        "En büyük · 828K",
    ] {
        assert!(texts.iter().any(|t| t == words), "{words}: {texts:?}");
    }
    assert!(!texts.iter().any(|t| t.contains("1000K") || t == "1M"));
    w.settle_on(&mut a, "En büyük · 828K");
    assert!(has(
        &a,
        "Bağlam boyutu: En büyük · 828K. Sıradaki mesajla geçerli olur."
    ));
    assert!(has(&a, sizes::PRICE) && has(&a, sizes::CREW));
    a.extra.card = None;
    assert_eq!(window_of(&mut a, &asked), Some(872_000));
    done(&mut a, "bir");

    // The same chat after the app was closed, and another one.
    let mut a = home.app(CODEX, Some("bir"));
    assert_eq!(a.size_now(a.current()), Size::Largest);
    let asked = hears(&mut a);
    assert_eq!(window_of(&mut a, &asked), Some(872_000));
    done(&mut a, "bir");
    type_in(&mut a, "/context otomatik");
    assert_eq!(window_of(&mut a, &asked), None);
    let a = home.app(CODEX, Some("iki"));
    assert_eq!(a.size_now(a.current()), Size::Auto);
}
#[test]
fn a_typed_size_is_set_at_once_and_ends_at_the_largest_of_the_model() {
    let home = Home::new("typed");
    let mut a = home.app(CODEX, Some("bir"));
    let asked = hears(&mut a);
    for (line, told, tokens) in [
        ("/context 800k", "Bağlam boyutu: 800K.", 842_106),
        ("/context 400.000", "Bağlam boyutu: 400K.", 421_053),
        (
            "/context 1m",
            "Bu modelin en büyüğü 828K, o seçildi.",
            872_000,
        ),
        ("/context 5k", "En küçüğü 32K, o seçildi.", 33_685),
        ("/context en büyük", "En büyük · 828K", 872_000),
        ("/context MAX", "En büyük · 828K", 872_000),
    ] {
        type_in(&mut a, line);
        assert!(
            a.extra.card.is_none() && a.current().draft.is_empty(),
            "{line}"
        );
        let said = a.toast.as_ref().unwrap().words();
        assert!(said.contains(told), "{line}: {said}");
        assert_eq!(window_of(&mut a, &asked), Some(tokens), "{line}");
        done(&mut a, "bir");
    }
    type_in(&mut a, "/context çok");
    assert_eq!(a.current().error, sizes::UNREAD);
    assert_eq!(a.current().draft.text().trim(), "/context çok");
    assert_eq!(a.size_now(a.current()), Size::Largest);
}
#[test]
fn claude_code_gets_its_own_sizes_and_agy_says_that_it_has_none() {
    let home = Home::new("others");
    let mut a = home.app(CLAUDE, Some("bir"));
    a.tab().chat.model = Some("opus".into());
    let asked = hears(&mut a);
    type_in(&mut a, "/context");
    assert!(has(&a, "Otomatik · 400K") && has(&a, "En büyük · 1M"));
    a.extra.card = None;
    type_in(&mut a, "/context 50k");
    assert_eq!(window_of(&mut a, &asked), Some(100_000));

    let mut a = home.app(AGY, Some("bir"));
    a.tab().state.context = Some(80_000);
    a.tab().state.capacity = Some(1_000_000);
    let asked = hears(&mut a);
    type_in(&mut a, "/context");
    let why = "Antigravity bağlam boyutunu kendisi belirler. Huddlemux bunu değiştiremez.";
    assert!(has(&a, why) && has(&a, "80K / 1M") && !has(&a, "Uygula"));
    a.extra.card = None;
    type_in(&mut a, "/context 800k");
    assert_eq!(a.current().error, why);
    a.tab().draft = Content::new();
    assert_eq!(window_of(&mut a, &asked), None);
}
#[test]
fn a_size_that_is_picked_during_an_answer_waits_for_the_next_message() {
    let home = Home::new("busy");
    let mut a = home.app(CODEX, Some("bir"));
    let asked = hears(&mut a);
    assert_eq!(window_of(&mut a, &asked), None);
    assert!(a.current().busy);
    type_in(&mut a, "/context 600k");
    assert!(asked.try_recv().is_err(), "the answer goes on undisturbed");
    let said = a.toast.as_ref().unwrap().words();
    assert!(said.ends_with(AFTER), "{said}");
    done(&mut a, "bir");
    assert_eq!(window_of(&mut a, &asked), Some(631_579));
}
#[test]
fn a_size_below_what_the_chat_holds_is_asked_first() {
    let home = Home::new("smaller");
    let mut a = home.app(CODEX, Some("bir"));
    a.tab().state.context = Some(186_000);
    a.tab().state.capacity = Some(258_400);
    type_in(&mut a, "/context 128k");
    let words = sizes::shrinks(186_000, 128_000);
    assert!(has(&a, &words));
    assert_eq!(a.size_now(a.current()), Size::Auto);
    let mut w = Window::new();
    w.settle_on(&mut a, "Vazgeç");
    assert!(!has(&a, &words));
    assert_eq!(a.size_now(a.current()), Size::Auto);
    act(&mut a, Act::Type("128 k".into()));
    act(&mut a, Act::Enter);
    assert!(has(&a, &words));
    w.settle_on(&mut a, "Yine de seç");
    assert_eq!(a.size_now(a.current()), Size::Tokens(128_000));
    assert!(!has(&a, &words));
    // Back to more needs no question, and neither does the answer given before.
    type_in(&mut a, "/context 400k");
    type_in(&mut a, "/context 128k evet");
    assert_eq!(a.size_now(a.current()), Size::Tokens(128_000));
}
#[test]
fn a_number_of_ones_own_is_checked_in_the_card() {
    let home = Home::new("own");
    let mut a = home.app(CODEX, Some("bir"));
    type_in(&mut a, "/context");
    act(&mut a, Act::Type("elma".into()));
    act(&mut a, Act::Enter);
    assert!(has(&a, NUMBER));
    act(&mut a, Act::Type("750k".into()));
    act(&mut a, Act::Enter);
    assert!(!has(&a, NUMBER) && has(&a, "750K"));
    assert_eq!(a.size_now(a.current()), Size::Tokens(750_000));
    // It has a button now, between the others.
    let can = a.can_size(a.current());
    let titles = can.choices(Size::Tokens(750_000)).into_iter();
    let titles: Vec<_> = titles.map(|size| can.title(size)).collect();
    assert_eq!(
        titles,
        [
            "Otomatik · 258K",
            "200K",
            "400K",
            "600K",
            "750K",
            "En büyük · 828K"
        ]
    );
    act(&mut a, Act::Type("9".repeat(500)));
    assert_eq!(a.current().size.typed.len(), TYPED);
    // Of another chat.
    let id = a.current().id + 1;
    let _ = a.update(Msg::ContextSize(id, Act::Pick(Size::Auto)));
    assert_eq!(a.size_now(a.current()), Size::Tokens(750_000));
}
#[test]
fn new_chats_begin_with_the_default_and_old_ones_stay_as_they_are() {
    let home = Home::new("usual");
    let mut a = home.app(CODEX, Some("bir"));
    type_in(&mut a, "/context 600k");
    type_in(&mut a, "/context");
    assert!(has(&a, "Yeni sohbetlerde de kullan"));
    act(&mut a, Act::Usual(true));
    assert_eq!(a.prefs.context_sizes.get(CODEX), Size::Tokens(600_000));
    assert_eq!(a.prefs.context_sizes.get(CLAUDE), Size::Auto);
    a.extra.card = None;
    type_in(&mut a, "/context 400k");
    type_in(&mut a, "/context kaydet");
    assert_eq!(
        a.toast.as_ref().unwrap().words(),
        "Yeni Codex sohbetleri: 400K"
    );
    assert_eq!(a.prefs.context_sizes.get(CODEX), Size::Tokens(400_000));
    type_in(&mut a, "/context 600k");
    type_in(&mut a, "/context kaydet");
    let prefs = a.prefs.clone();

    let mut a = home.app(CODEX, Some("eski"));
    a.prefs = prefs.clone();
    let asked = hears(&mut a);
    assert_eq!(
        window_of(&mut a, &asked),
        None,
        "it would cut an old chat short"
    );

    let mut a = home.app(CODEX, None);
    a.prefs = prefs;
    let asked = hears(&mut a);
    assert_eq!(window_of(&mut a, &asked), Some(631_579));
    done(&mut a, "yeni");
    // The default may change, the chat does not.
    let _ = a.update(Set::ContextSize(CODEX, Size::Auto).into());
    assert_eq!(window_of(&mut a, &asked), Some(631_579));
    let a = home.app(CODEX, Some("yeni"));
    assert_eq!(a.size_now(a.current()), Size::Tokens(600_000));
}
#[test]
fn a_chat_that_has_not_begun_keeps_its_size_in_another_folder_and_loses_it_with_the_assistant() {
    let home = Home::new("moves");
    let mut a = home.app(CODEX, None);
    type_in(&mut a, "/context 400k");
    a.settle_in(0, std::env::temp_dir());
    let _ = a.update(Msg::Release);
    assert_eq!(a.size_now(a.current()), Size::Tokens(400_000));
    a.tab().chat.connection = CLAUDE;
    let _ = a.update(Msg::Release);
    assert_eq!(a.size_now(a.current()), Size::Auto);
}
#[test]
fn what_the_assistant_reports_is_shown_with_the_reason() {
    let home = Home::new("reports");
    let mut a = home.app(CODEX, Some("bir"));
    let asked = hears(&mut a);
    type_in(&mut a, "/context 800k");
    window_of(&mut a, &asked);
    let report = |a: &mut App, capacity: u64, at: i64| {
        a.tab().state.context = Some(40_000);
        a.tab().state.capacity = Some(capacity);
        a.tab().state.measured = Some(at);
    };
    // What stands there from before the message says nothing.
    a.tab().state.capacity = Some(258_400);
    done(&mut a, "bir");
    type_in(&mut a, "/context");
    assert!(!has(&a, "bildirdi"));
    report(&mut a, 258_400, 5);
    assert!(has(&a, "40K / 258K"));
    assert!(has(&a, "800K istendi, Codex 258K bildirdi."));
    report(&mut a, 800_000, 6);
    assert!(!has(&a, "bildirdi"));

    // Claude Code always tells the whole model, also when it works with less.
    let mut a = home.app(CLAUDE, Some("bir"));
    report(&mut a, 1_000_000, 5);
    type_in(&mut a, "/context");
    let why = "Doluluk modelin tamamına göre gösterilir (1M). Bu sohbet 400K ile çalışır.";
    assert!(has(&a, why));
    act(&mut a, Act::Pick(Size::Largest));
    assert!(!has(&a, "modelin tamamına"));
}
#[test]
fn sizes_are_suggested_behind_the_command() {
    let home = Home::new("suggest");
    let mut a = home.app(CODEX, Some("bir"));
    let titles = |a: &mut App, line: &str| -> Vec<String> {
        a.tab().draft = Content::with_text(line);
        let rows = a.picker().unwrap_or_default();
        rows.into_iter().map(|row| row.title).collect()
    };
    let all = ["Otomatik · 258K", "200K", "400K", "600K", "En büyük · 828K"];
    assert_eq!(titles(&mut a, "/context "), all);
    assert_eq!(titles(&mut a, "/context en"), ["En büyük · 828K"]);
    assert_eq!(titles(&mut a, "/context 6"), ["600K"]);
    let _ = answers(a.update(Msg::Send));
    assert_eq!(a.size_now(a.current()), Size::Tokens(600_000));
    // A whole number is taken as it stands.
    type_in(&mut a, "/context 410k");
    assert_eq!(a.size_now(a.current()), Size::Tokens(410_000));
    let mut a = home.app(AGY, Some("bir"));
    assert!(titles(&mut a, "/context ").is_empty());
}

/// The chat runs on another computer, whose program knows these features.
fn far_app(conn: Connection, features: &[&str]) -> (App, Arc<std::sync::Mutex<Vec<Value>>>) {
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(WINDOW));
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    let heard = a.far_hears();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.features.retain(|f| f == SUBAGENT_LIMIT);
    link.features.extend(features.iter().map(|f| f.to_string()));
    link.version = "0.9.9".into();
    link.providers = json!([
        {"bin":"codex","installed":true,"size":[32000,258400,828400,95],
         "models":[{"name":"gpt-6.3-mini","size":[32000,258400,258400,95]}]},
        {"bin":"claude","installed":true,"size":[100000,400000,1000000,100],"models":[]}
    ]);
    a.tab().chat.connection = conn;
    let _ = a.update(Msg::Release);
    (a, heard)
}
fn last_sent(heard: &Arc<std::sync::Mutex<Vec<Value>>>) -> Value {
    let heard = heard.lock().unwrap();
    let last = heard.iter().rfind(|v| v["op"] == "send");
    last.expect("nothing was sent").clone()
}
#[test]
fn a_chat_on_another_computer_sends_the_exact_size_once() {
    let (mut a, heard) = far_app(CLAUDE, &[wire::FEATURE, CONTEXT_WINDOW]);
    type_in(&mut a, "/context");
    assert!(has(&a, "Otomatik · 400K") && has(&a, "En büyük · 1M"));
    a.extra.card = None;
    type_in(&mut a, "/context 612k");
    type_in(&mut a, "Derle");
    assert_eq!(last_sent(&heard)[wire::FIELD], "612000");
    assert_eq!(last_sent(&heard)[CONTEXT_WINDOW], Value::Null);
    // Nobody has answered yet, so it is not known there for sure.
    assert_eq!(a.current().size.own.waiting(), Some(Size::Tokens(612_000)));
    let shelf = Shelf::default();
    a.tab().size.arrived("", &shelf);
    assert_eq!(a.current().size.own.waiting(), None);
    assert_eq!(a.size_now(a.current()), Size::Tokens(612_000));
    // Somebody picked another one for the chat on a third computer.
    a.tab()
        .size_told(&json!({"context_size":"largest"}), &shelf);
    assert_eq!(a.size_now(a.current()), Size::Largest);
    // What is wrong or missing changes nothing.
    for told in [
        json!({"context_size":"12"}),
        json!({"context_size":7}),
        json!({}),
    ] {
        a.tab().size_told(&told, &shelf);
        assert_eq!(a.size_now(a.current()), Size::Largest);
    }
    // One that was picked here in the meantime counts more.
    let _ = a.tab().size.own.pick(Size::Auto, None, "", &shelf);
    a.tab()
        .size_told(&json!({"context_size":"largest"}), &shelf);
    assert_eq!(a.size_now(a.current()), Size::Auto);
}
#[test]
fn a_pick_during_the_way_to_the_other_computer_is_not_lost() {
    let (mut a, _heard) = far_app(CODEX, &[wire::FEATURE]);
    type_in(&mut a, "/context 400k");
    type_in(&mut a, "Derle");
    let shelf = Shelf::default();
    let _ = a
        .tab()
        .size
        .own
        .pick(Size::Tokens(600_000), None, "", &shelf);
    a.tab().size.arrived("", &shelf);
    assert_eq!(a.current().size.own.waiting(), Some(Size::Tokens(600_000)));
}
#[test]
fn the_models_of_the_other_computer_count() {
    let (mut a, _) = far_app(CODEX, &[wire::FEATURE]);
    let most = |a: &App| a.can_size(a.current()).tokens(Size::Largest);
    assert_eq!(most(&a), Some(828_400));
    a.tab().chat.model = Some("gpt-6.3-mini".into());
    assert_eq!(most(&a), Some(258_400));
    // Not in the list there: nothing is made up.
    a.tab().chat.model = Some("gpt-7".into());
    assert_eq!(most(&a), None);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    for bad in [json!([1, 2]), json!("x"), json!([32000, 1, 2, 400])] {
        link.providers[0]["size"] = bad;
        let chat = Chat::at(CODEX, "/".into(), None).unwrap();
        assert_eq!(far(link, &chat), Can::Any(Limits::unknown(None)));
    }
}
#[test]
fn an_older_program_gets_the_nearest_size_and_the_user_hears_it() {
    let (mut a, heard) = far_app(CODEX, &[CONTEXT_WINDOW]);
    type_in(&mut a, "/context");
    assert!(has(&a, "512K") && has(&a, FEW) && !has(&a, "En büyük"));
    a.extra.card = None;
    type_in(&mut a, "/context 800k");
    let said = a.toast.as_ref().unwrap().words();
    assert!(said.contains("1M") && said.contains(FEW), "{said}");
    type_in(&mut a, "Derle");
    assert_eq!(last_sent(&heard)[CONTEXT_WINDOW], 1_000_000);
    assert_eq!(last_sent(&heard)[wire::FIELD], Value::Null);
}
#[test]
fn a_message_goes_out_also_where_the_size_cannot_be_changed() {
    for (conn, features) in [(CLAUDE, &[CONTEXT_WINDOW][..]), (CODEX, &[])] {
        let (mut a, heard) = far_app(conn, features);
        type_in(&mut a, "/context 600k");
        assert!(a.current().error.contains(LACKS), "{}", a.current().error);
        a.tab().draft = Content::new();
        a.prefs.context_sizes.set(conn, Size::Tokens(600_000));
        type_in(&mut a, "Derle");
        let sent = last_sent(&heard);
        assert_eq!(sent[wire::FIELD], Value::Null);
        assert_eq!(sent[CONTEXT_WINDOW], Value::Null);
        let said = a.toast.as_ref().unwrap().words();
        assert!(said.contains(LACKS), "{said}");
        assert!(a.current().size.warned);
        type_in(&mut a, "/context");
        assert!(has(&a, LACKS) && !has(&a, "Uygula"));
    }
}
#[test]
fn nothing_goes_to_another_computer_when_nobody_picked_a_size() {
    let (mut a, heard) = far_app(CODEX, &[wire::FEATURE, CONTEXT_WINDOW]);
    type_in(&mut a, "Derle");
    let sent = last_sent(&heard);
    assert_eq!(sent[wire::FIELD], Value::Null);
    assert_eq!(sent[CONTEXT_WINDOW], Value::Null);
    assert!(a.toast.is_none());
}
#[test]
fn the_settings_have_a_row_for_each_assistant_that_takes_a_size() {
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(WINDOW));
    a.prefs.context_sizes.set(CODEX, Size::Tokens(750_000));
    let page = a.size_settings(a.ink());
    let texts = Window::new().read(page);
    assert!(texts.iter().any(|t| t == "Yeni sohbetlerde bağlam boyutu"));
    let why = "Antigravity bağlam boyutunu kendisi belirler. Huddlemux bunu değiştiremez.";
    assert!(texts.iter().any(|t| t == why), "{texts:?}");
    let _ = a.update(Set::ContextSize(CODEX, Size::Largest).into());
    let _ = a.update(Set::ContextSize(AGY, Size::Largest).into());
    assert_eq!(a.prefs.context_sizes.get(CODEX), Size::Largest);
    assert_eq!(a.prefs.context_sizes.get(AGY), Size::Auto);
}
#[test]
fn the_card_speaks_english_in_every_state() {
    use crate::lang::Language;
    let english = |a: &mut App| {
        let _ = a.update(Set::Language(Language::English).into());
    };
    let turkish = |a: &App| -> Vec<String> {
        let texts = Window::new().texts(a).into_iter();
        let own = ["Türkçe", "Yanıt"];
        texts
            .filter(|t| t.contains(|c| "çğışöüÇĞİŞÖÜ".contains(c)) && !own.contains(&&**t))
            .collect()
    };
    let home = Home::new("english");
    let mut a = home.app(CODEX, Some("bir"));
    english(&mut a);
    a.tab().state.context = Some(186_000);
    a.tab().state.capacity = Some(258_400);
    a.tab().state.measured = Some(5);
    type_in(&mut a, "/context");
    assert_eq!(turkish(&a), Vec::<String>::new());
    for step in [
        Act::Pick(Size::Largest),
        Act::Pick(Size::Tokens(1_000_000)),
        Act::Pick(Size::Tokens(1_000)),
        Act::Type("elma".into()),
        Act::Enter,
        Act::Pick(Size::Tokens(400_000)),
        Act::Usual(true),
        Act::Pick(Size::Tokens(600_000)),
    ] {
        act(&mut a, step.clone());
        assert_eq!(turkish(&a), Vec::<String>::new(), "{step:?}");
    }
    for (tokens, conn) in [(800_000, CODEX), (200_000, CLAUDE)] {
        a.tab().chat.connection = conn;
        a.tab().size.went = Some(Went {
            conn,
            tokens,
            before: None,
        });
        assert!(has(&a, "258K"));
        assert_eq!(turkish(&a), Vec::<String>::new());
    }
    for (conn, features) in [
        (AGY, &[][..]),
        (CLAUDE, &[]),
        (CODEX, &[CONTEXT_WINDOW]),
        (CODEX, &[wire::FEATURE]),
    ] {
        let (mut a, _) = far_app(conn, features);
        english(&mut a);
        type_in(&mut a, "/context");
        assert_eq!(turkish(&a), Vec::<String>::new(), "{conn} {features:?}");
        a.extra.card = None;
        type_in(&mut a, "/context 700k");
        assert_eq!(turkish(&a), Vec::<String>::new(), "{conn} {features:?}");
    }
    let _ = a.update(Set::Language(Language::Turkish).into());
}
