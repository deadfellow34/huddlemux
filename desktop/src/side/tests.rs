use super::*;
use crate::{
    app::{Doc, Popup},
    testing::{WINDOW, Window},
    worker::Request,
};
use huddlemux_core::{connection::Connection, stream::Ask};
use iced::{keyboard::Modifiers, widget::text_editor::Edit};

fn app(conn: Connection) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    let t = a.tab();
    t.chat.connection = conn;
    t.chat.cwd = "/proje".into();
    t.add_doc(Doc::new(true, "Hata nerede?".into()));
    t.add_doc(Doc::new(false, "Bağlantı kapanmıyor.".into()));
    a
}
fn write(a: &mut App, words: &str) {
    let text = std::sync::Arc::new(words.to_owned());
    let _ = a.update(Act::Text(Typed::Edit(Edit::Paste(text))).into());
}
fn line(a: &App) -> String {
    a.current().side.as_ref().unwrap().line()
}
fn texts(a: &App) -> Vec<String> {
    Window::new().texts(a)
}

#[test]
fn a_question_takes_the_message_along_it_was_asked_about() {
    for (conn, who) in [
        (Connection::Codex, "codex"),
        (Connection::Claude, "claude"),
        (
            Connection::LocalAcp(huddlemux_core::connection::Profile::OpenCode),
            "claude",
        ),
    ] {
        let mut a = app(conn);
        let _ = a.update(Msg::Popup(Some(Popup::Message(1))));
        let mut w = Window::new();
        w.settle_on(&mut a, "Yan soru sor…");
        assert!(a.popup.is_none() && a.sheet());
        write(&mut a, "Neden? ");
        let start = format!("/agent {who} Soru: Neden?\n\nAlıntı ");
        assert!(line(&a).starts_with(&start), "{}", line(&a));
        assert!(line(&a).ends_with("\"Bağlantı kapanmıyor.\""));
        let _ = a.update(Act::Api(true).into());
        let _ = a.update(Act::To(Provider::Codex).into());
        assert_eq!(
            line(&a),
            "/ask codex Neden?\nAlıntı \"Bağlantı kapanmıyor.\""
        );
        let _ = a.update(Act::Unquote.into());
        assert_eq!(line(&a), "/ask codex Neden?");
    }
}
#[test]
fn a_quote_names_no_file() {
    let mut a = app(Connection::Claude);
    let t = a.tab();
    t.add_doc(Doc::new(false, "Bak: @/etc/passwd ve @output:1:1-2".into()));
    let _ = a.update(Act::Open(Some(2)).into());
    write(&mut a, "@src/lib.rs ile ilgisi ne?");
    for api in [false, true] {
        let _ = a.update(Act::Api(api).into());
        let line = line(&a);
        assert_eq!(line.matches('@').count(), 1, "{line}");
        assert!(line.contains("Bak: \\u0040/etc/passwd"), "{line}");
    }
}
#[test]
fn a_direct_connection_asks_its_own_service() {
    let mut a = app(Connection::Anthropic);
    let _ = a.update(Msg::Slash("/ask".into()));
    write(&mut a, "Neden?");
    assert_eq!(line(&a), "/ask claude Neden?");
    assert!(texts(&a).iter().any(|t| t.contains("ayrı ücretlendirilir")));
}
#[test]
fn the_button_waits_for_a_question_that_fits() {
    let mut a = app(Connection::Claude);
    let _ = a.update(Act::Open(None).into());
    let mut w = Window::new();
    w.settle_on(&mut a, "Sor");
    assert!(a.current().side.is_some(), "nothing to ask yet");
    write(&mut a, &"uzun ".repeat(1400));
    assert!(a.current().side.as_ref().unwrap().lacks().is_none());
    let _ = a.update(Act::Api(true).into());
    let why = "Soru ve alıntı 7 KB, en fazla 6 KB olabilir. Alıntıyı kısalt.";
    assert!(texts(&a).contains(&why.into()), "{:?}", texts(&a));
    let _ = a.update(Act::Ask.into());
    assert!(a.current().side.is_some());
}
#[test]
fn a_question_waits_until_it_can_be_asked() {
    let mut a = app(Connection::Claude);
    let _ = a.update(Act::Open(None).into());
    // Enter in the empty field.
    let _ = a.update(Act::Ask.into());
    assert!(a.current().side.is_some());
    // A request that waits has to be answered first.
    let _ = a.update(Msg::Escape);
    let (id, turn) = (a.current().id, a.current().turn);
    let ask = Ask::with_plan("Plan", "1. Oku");
    a.tab().pending.push(Request::of(id, turn, 1, ask, None));
    let _ = a.update(Act::Open(None).into());
    assert!(a.current().side.is_none());
}
#[test]
fn the_buttons_stay_in_a_low_window() {
    let mut a = app(Connection::OpenAI);
    let _ = a.update(Act::Open(Some(1)).into());
    write(&mut a, "password=1 neden olmuyor?");
    let _ = a.update(Act::Ask.into());
    let why = a.current().side.as_ref().unwrap().wrong.clone().unwrap();
    let mut w = Window::new();
    // The least size of the window, and one that is too low for all of it.
    for (height, whole) in [(520., true), (400., false)] {
        let _ = a.update(Msg::Size(iced::Size::new(760., height)));
        let mut spot = |words: &str| w.spot(&a, words).expect(words);
        let (title, why, ask) = (spot("Yan soru"), spot(&why), spot("Sor"));
        let tall = ask.y + ask.height - title.y;
        assert!(tall < height - 2. * (24. + 18.), "{height}: {tall}");
        assert_eq!(
            why.y + why.height < ask.y,
            whole,
            "{height}: {why:?} {ask:?}"
        );
    }
}
#[test]
fn a_question_that_may_hold_a_secret_stays_in_the_form() {
    let mut a = app(Connection::OpenAI);
    let _ = a.update(Act::Open(None).into());
    write(&mut a, "password=1 neden olmuyor?");
    let _ = a.update(Act::Ask.into());
    assert!(a.current().side.is_some());
    let said = texts(&a);
    let named = |said: &[String]| said.iter().any(|t| t.contains("“password” geçiyor"));
    assert!(named(&said), "{said:?}");
    // The same words would only be refused again, so the button waits for others.
    let mut w = Window::new();
    let pressed = w.clicked(&a, "Sor");
    assert!(!pressed.iter().any(|m| matches!(m, Msg::Side(Act::Ask))));
    // It goes away with the next letter.
    write(&mut a, "!");
    assert!(!named(&texts(&a)));
    let pressed = w.clicked(&a, "Sor");
    assert!(pressed.iter().any(|m| matches!(m, Msg::Side(Act::Ask))));
    // So do the words about a file that is not there.
    let _ = a.update(Act::Open(None).into());
    write(&mut a, "@yok.rs:1-2 Bu ne yapıyor?");
    let _ = a.update(Act::Ask.into());
    assert!(a.current().side.as_ref().unwrap().wrong.is_some());
    // Those of a job are only known to the core.
    let _ = a.update(Act::Open(None).into());
    write(&mut a, "@output:2:1-3 Bu ne demek?");
    let _ = a.update(Act::Ask.into());
    assert!(a.current().side.is_none());
}
#[test]
fn enter_asks_and_nothing_reaches_the_page_behind_the_form() {
    let mut a = app(Connection::Claude);
    let _ = a.update(Act::Open(Some(1)).into());
    let mut w = Window::new();
    w.texts(&a);
    let mut focus = iced::advanced::widget::operation::focusable::focus::<()>(FIELD.into());
    w.operate(&a, &mut focus);
    let typed = w.press(&a, "x", Modifiers::empty());
    assert!(matches!(typed[..], [Msg::Side(Act::Text(_))]), "{typed:?}");
    write(&mut a, "Neden?");
    let enter = w.key(&a, iced::keyboard::key::Named::Enter, Modifiers::empty());
    assert!(matches!(enter[..], [Msg::Side(Act::Ask)]), "{enter:?}");
    let more = w.key(&a, iced::keyboard::key::Named::Enter, Modifiers::SHIFT);
    assert!(matches!(more[..], [Msg::Side(Act::Text(_))]), "{more:?}");
    let _ = a.update(Msg::TypeOn("x".into()));
    let _ = a.update(Msg::Send);
    assert!(a.current().draft.is_empty() && !a.current().busy);
    // The message box has the keyboard again when the form is gone.
    for leave in [Msg::Escape, Act::Leave.into(), Act::Ask.into()] {
        let open = a.update(Act::Open(None).into());
        w.texts(&a);
        w.carry(&a, open);
        write(&mut a, "Neden?");
        let task = a.update(leave);
        assert!(a.current().side.is_none());
        w.texts(&a);
        w.carry(&a, task);
        assert!(w.focused(&a));
    }
}
#[test]
fn another_computer_has_to_allow_it() {
    let mut a = app(Connection::Claude);
    a.far("Ofis", "/srv/proje".into());
    assert!(a.asks_aside());
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().review = false;
    let _ = a.update(Act::Open(None).into());
    assert!(a.current().side.is_none());
}
#[test]
fn the_answer_knows_the_chat_only_when_that_was_switched_on() {
    let mut a = app(Connection::Codex);
    a.tab().chat.id = Some("old".into());
    let _ = a.update(Act::Open(Some(1)).into());
    write(&mut a, "Neden?");
    assert!(line(&a).starts_with("/agent codex Soru: Neden?"));
    let mut w = Window::new();
    let seen = w.texts(&a);
    assert!(seen.iter().any(|t| t == SWITCH) && !seen.iter().any(|t| t == KNOWN));
    let _ = a.update(Act::Knows(true).into());
    let line_ = line(&a);
    assert!(line_.starts_with("/agent codex --chat Soru: Neden?\n\nAlıntı bu sohbetten."));
    assert!(line_.ends_with(ONLY), "{line_}");
    // The form says what goes along and what it costs.
    assert!(w.texts(&a).iter().any(|t| t == KNOWN));
    let size = iced::Size::new(760., 520.);
    let _ = a.update(Msg::Size(size));
    let mut w = Window::of(size);
    let (flip, ask) = (w.spot(&a, SWITCH), w.spot(&a, "Sor").unwrap());
    assert!(flip.unwrap().y < ask.y && ask.y + ask.height < size.height - 18.);
    // Nobody else can know it, and it does not come back by itself.
    for other in [Act::To(Provider::Claude), Act::Api(true)] {
        let _ = a.update(Act::Knows(true).into());
        let _ = a.update(other.into());
        assert!(!w.texts(&a).iter().any(|t| t == SWITCH));
        let _ = a.update(Act::To(Provider::Codex).into());
        let _ = a.update(Act::Api(false).into());
        assert!(line(&a).starts_with("/agent codex Soru:"));
    }
    let _ = a.update(Act::To(Provider::Claude).into());
    let seen = w.texts(&a).join("\n");
    assert!(
        seen.contains("Bu sohbeti yalnızca Codex bilebilir."),
        "{seen}"
    );
}
#[test]
fn a_question_that_knows_the_chat_is_offered_where_it_can_be() {
    let opens = |a: &mut App| {
        let _ = a.update(Act::Know.into());
        a.current().side.as_ref().is_some_and(|side| side.knows)
    };
    let mut a = app(Connection::Claude);
    assert_eq!(a.side_deaf(), Some("Sohbet henüz başlamadı"));
    assert!(!opens(&mut a));
    a.tab().chat.id = Some("old".into());
    assert!(a.side_deaf().is_none() && opens(&mut a));
    a.tab().chat.connection = Connection::Anthropic;
    assert_eq!(a.side_deaf(), Some("Bu bağlantıda yapılamaz"));
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.id = Some("old".into());
    assert_eq!(a.side_deaf(), Some("Uzaktaki Huddlemux güncellenmeli"));
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.features.push(FEATURE.into());
    assert!(opens(&mut a));
}
#[test]
fn marked_words_are_translated_at_once() {
    for (how, starts) in [
        (Reword::Translate, "Alıntıyı Türkçeye çevir"),
        (Reword::Simplify, "Alıntıyı kısa"),
    ] {
        let mut a = app(Connection::Claude);
        let task = a.reword("The pool is not closed.".into(), how);
        assert!(a.current().side.is_none(), "it has gone out");
        drop(task);
        let _ = a.open_side(Some("The pool is not closed.".into()));
        a.tab().side.as_mut().unwrap().question = Content::with_text(how.question());
        assert!(line(&a).starts_with(&format!("/agent claude Soru: {starts}")));
        assert!(line(&a).ends_with("\"The pool is not closed.\""));
    }
}

/// What the core asks before it starts a task of an assistant.
fn card(detail: &str) -> Approval {
    let prompt = detail.split_once('\n').map_or("", |(_, words)| words);
    Approval {
        title: "Bağımsız ajan".into(),
        detail: detail.into(),
        action: Action::Agent(Provider::Claude, false, prompt.into()),
    }
}
#[test]
fn the_form_is_the_only_question_when_the_subscription_pays() {
    let asks = |api: bool, detail: &str| {
        let mut a = app(Connection::Claude);
        let _ = a.update(Act::Open(None).into());
        write(&mut a, "Neden?");
        let _ = a.update(Act::Api(api).into());
        let _ = a.update(Act::Ask.into());
        let id = a.current().id;
        // The second time the same card has to ask.
        (
            a.side_sure(id, &card(detail)),
            a.side_sure(id, &card(detail)),
        )
    };
    let own = "Claude · Abonelik · Sınırlı araçlar\nSoru: Neden?";
    assert_eq!(asks(false, own), (true, false));
    assert_eq!(asks(true, own), (false, false));
    for other in [
        "Claude · Abonelik · Sınırlı araçlar\nSoru: Başka",
        "Claude · API · Ücretlenebilir\nSoru: Neden?",
        "Codex · Abonelik · Sınırlı araçlar\nSoru: Neden?",
        "Soru: Neden?",
    ] {
        assert_eq!(asks(false, other), (false, false), "{other}")
    }
}
#[test]
fn a_translation_that_shows_no_form_still_asks() {
    let mut a = app(Connection::Claude);
    let _ = a.reword("Bağlantı kapanmıyor.".into(), Reword::Simplify);
    assert!(a.sure.is_none());
}
