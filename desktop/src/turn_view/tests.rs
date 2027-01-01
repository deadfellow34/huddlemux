use crate::{
    app::{App, Menu, Msg, Page},
    testing::Window,
    worker::Handle,
};
use huddlemux_core::{
    connection::Connection,
    failure::{Failure, Kind},
    subscription::UNSUMMED,
};

/// A chat whose only turn ended like this.
fn failed(kind: Kind) -> App {
    let (mut a, _) = App::new();
    a.left = false;
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.worker = Some(Handle::idle().0);
    turn(&mut a, kind);
    a
}
fn turn(a: &mut App, kind: Kind) {
    let t = a.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Testleri çalıştır".into(), None);
    let attempt = t.attempt().unwrap();
    attempt.finish(true, false, kind == Kind::Cancelled);
    attempt.failure = Some(Failure::of(kind));
    t.busy = false
}
fn last(a: &mut App) -> &mut crate::turn::Attempt {
    a.tab().docs.last_mut().unwrap().attempt.as_mut().unwrap()
}
fn texts(a: &App) -> Vec<String> {
    Window::new().texts(a)
}
fn sees(a: &App, what: &str) -> bool {
    texts(a).iter().any(|t| t == what)
}
/// What a press on a button says.
fn press(a: &App, title: &str) -> Vec<Msg> {
    let mut w = Window::new();
    w.texts(a);
    w.clicked(a, title)
}

#[test]
fn every_failure_offers_the_step_that_helps() {
    let connections = |m: &Msg| matches!(m, Msg::Page(Page::Connections));
    let a = failed(Kind::Login);
    assert!(press(&a, "Bağlantıları aç").iter().any(connections));
    assert!(sees(&a, "Yeniden dene"));
    let a = failed(Kind::Missing);
    assert!(press(&a, "Bağlantıları aç").iter().any(connections));
    let a = failed(Kind::Quota);
    let usage = |m: &Msg| matches!(m, Msg::Page(Page::Usage));
    assert!(press(&a, "Kullanımı aç").iter().any(usage));
    let a = failed(Kind::Refused);
    let edit = |m: &Msg| matches!(m, Msg::EditAgain(_));
    assert!(press(&a, "Düzenle").iter().any(edit));
    assert!(
        !sees(&a, "Yeniden dene"),
        "the same words are refused again"
    );
    let mut a = failed(Kind::Length);
    assert!(!sees(&a, "Yeniden dene") && !sees(&a, "Sohbeti özetle"));
    let says = |a: &App, what: &str| texts(a).iter().any(|t| t.contains(what));
    assert!(says(&a, "Sohbeti özetlemek yer açar") && !says(&a, "çaba"));
    // The direct API has nothing to summarise: the answer itself was too long.
    a.tab().chat.connection = Connection::Anthropic;
    assert!(says(&a, "Daha düşük bir çaba seç") && !says(&a, "özetlemek"));
    let again = |m: &Msg| matches!(m, Msg::Retry(..));
    for kind in [Kind::Unknown, Kind::Busy, Kind::Offline] {
        let a = failed(kind);
        assert!(press(&a, "Yeniden dene").iter().any(again), "{kind:?}");
        let blank = "Asistan bir neden bildirmedi.";
        assert_eq!(sees(&a, blank), kind == Kind::Unknown);
    }
}

#[test]
fn a_reason_that_nobody_knows_is_shown_in_the_words_of_the_assistant() {
    let mut a = failed(Kind::Unknown);
    assert!(sees(&a, "Asistan bir neden bildirmedi."));
    let words = "The model needs a newer version of Codex.";
    last(&mut a).reason = words.into();
    // The diagnosis is open too, and holds none of them.
    last(&mut a).details = true;
    assert!(sees(&a, &format!("Asistanın açıklaması: {words}")));
    assert!(!sees(&a, "Asistan bir neden bildirmedi."));
    let telling = |t: &&String| t.contains("newer");
    assert_eq!(texts(&a).iter().filter(telling).count(), 1);
}

#[test]
fn a_turn_that_the_review_ended_offers_to_decide_oneself() {
    let mut a = failed(Kind::Refused);
    last(&mut a).failure = Some(Failure::from_code("review_ended"));
    assert!(texts(&a).iter().any(|t| t.starts_with("Otomatik denetim")));
    assert!(texts(&a).iter().any(|t| t.contains("“Önce sor” iznini")));
    assert!(!texts(&a).iter().any(|t| t.contains("Amacını ve yetkini")));
}

#[test]
fn a_refusal_of_the_safety_check_says_what_it_took_the_message_for() {
    let mut a = failed(Kind::Refused);
    let plain = "Mesajını değiştirip yeniden gönderebilirsin.";
    assert!(sees(&a, "Asistan isteği reddetti.") && sees(&a, plain));
    last(&mut a).failure = Some(Failure::refused("cyber"));
    let why = "Güvenlik denetimi isteği siber güvenlik konusu sayıp durdurdu.";
    assert!(sees(&a, why) && !sees(&a, "Asistan isteği reddetti.") && !sees(&a, plain));
    assert!(texts(&a).iter().any(|t| t.contains("Amacını ve yetkini")));
    let edit = |m: &Msg| matches!(m, Msg::EditAgain(_));
    assert!(press(&a, "Düzenle").iter().any(edit));
}

#[test]
fn a_chat_that_was_not_summarised_says_so_and_nothing_about_a_message() {
    let mut a = failed(Kind::Unknown);
    last(&mut a).refusal = Some(UNSUMMED.into());
    let again = |m: &Msg| matches!(m, Msg::Retry(..));
    assert!(sees(&a, UNSUMMED) && press(&a, "Yeniden dene").iter().any(again));
    assert!(!sees(&a, "Mesajın gönderilmedi.") && !sees(&a, "Düzenle"));
}

#[test]
fn a_refused_model_has_to_be_changed_before_another_try() {
    let mut a = failed(Kind::Model);
    last(&mut a).model = "opus".into();
    a.tab().state.model = "opus".into();
    let menu = |m: &Msg| matches!(m, Msg::Menu(Menu::Model));
    assert!(press(&a, "Model değiştir").iter().any(menu));
    assert!(!sees(&a, "Yeniden dene"));
    a.tab().state.model = "sonnet".into();
    assert!(sees(&a, "Yeniden dene") && !sees(&a, "Model değiştir"));
}

#[test]
fn a_limit_tells_how_long_to_wait() {
    let mut a = failed(Kind::Limit);
    let limit = Failure {
        retry_after: Some(45),
        ..Failure::of(Kind::Limit)
    };
    last(&mut a).failure = Some(limit);
    let waits = |a: &App| texts(a).iter().any(|t| t.contains("sn sonra yeniden"));
    assert!(waits(&a) && !sees(&a, "Yeniden dene"));
    last(&mut a).failure = Some(Failure::of(Kind::Limit));
    assert!(!waits(&a) && sees(&a, "Yeniden dene"));
}

#[test]
fn an_older_failure_only_says_what_it_was() {
    let mut a = failed(Kind::Login);
    turn(&mut a, Kind::Cancelled);
    let all = texts(&a);
    let count = |what: &str| all.iter().filter(|t| *t == what).count();
    let words = Failure::of(Kind::Login).message();
    assert_eq!((count(words), count("Bağlantıları aç")), (1, 0));
    assert!(!all.iter().any(|t| t.contains("Bağlantılar’da")));
    // A turn the user stopped is no failure, but it can be sent again.
    assert_eq!(
        (count("Yanıt gelmeden durduruldu."), count("Yeniden dene")),
        (1, 1)
    );
}

#[test]
fn the_trace_holds_nothing_but_codes() {
    let mut a = failed(Kind::Unknown);
    assert!(!sees(&a, "Kayıt"));
    let id = a
        .current()
        .docs
        .last()
        .unwrap()
        .attempt
        .as_ref()
        .unwrap()
        .id;
    let _ = a.update(Msg::Details(id));
    for what in ["Kayıt", "Kod", "request_failed", "Claude Code"] {
        assert!(sees(&a, what), "{what}")
    }
}

#[test]
fn a_broken_answer_tells_why_and_where_it_stood() {
    use huddlemux_core::stream::Tool;
    let mut a = failed(Kind::Silent);
    let at = last(&mut a);
    at.step(&Tool {
        id: "1".into(),
        name: "Komut".into(),
        input: "py tara.py\nikinci satır".into(),
        ..Default::default()
    });
    at.steps[0].status = "Sona erdi".into();
    let says = |a: &App, what: &str| texts(a).iter().any(|t| t.contains(what));
    assert!(says(&a, "uzun süre ses çıkmadı") && says(&a, "Yapılanlar yerinde"));
    assert!(says(
        &a,
        "1 adım yapıldı. Son adım (bitmeden kesildi): py tara.py"
    ));
    assert!(!says(&a, "ikinci satır"));
    // A reason that says it all needs no scene.
    last(&mut a).failure = Some(Failure::of(Kind::Quota));
    assert!(!says(&a, "Son adım"));
    let number = Failure {
        number: Some(-32603),
        ..Failure::of(Kind::Unknown)
    };
    last(&mut a).failure = Some(number);
    assert!(says(&a, "-32603 kodlu"));
}
