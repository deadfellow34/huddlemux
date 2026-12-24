use super::*;
use crate::{
    data::Library,
    probes::Probes,
    testing::{WINDOW, Window},
    worker::Handle,
};
use huddlemux_core::{
    allowance::{self, Card},
    connection::Profile,
    failure::{Failure, Kind},
    json,
};
use iced::widget::text_editor;
use std::sync::Arc;

const HOUR: i64 = 3600;

/// What Claude Code tells about the short quota.
fn reading(used: u32, reset: i64) -> Vec<Card> {
    let part = f64::from(used) / 100.;
    let text =
        format!(r#"{{"rateLimitType":"five_hour","utilization":{part},"resetsAt":{reset}}}"#);
    allowance::claude_event(&json::parse(text.as_bytes()).unwrap(), time::now())
}
fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.left = false;
    a.focused = true;
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.cwd = std::env::temp_dir();
    t.worker = Some(Handle::idle().0);
    t.turn = 1;
    a
}
/// What stands over the page after the next thing that happens.
fn said(a: &mut App) -> Option<String> {
    let _ = a.update(Msg::ToastTime);
    a.toast.as_ref()?;
    let texts = Window::new().texts(a);
    let words = texts.iter().find(|t| t.starts_with("Claude’un"));
    Some(words.expect("the words of the toast").clone())
}

#[test]
fn a_chat_says_once_that_its_quota_ends() {
    let mut a = app();
    let reset = time::now() + 3 * HOUR + 600;
    a.tab().limits = reading(80, reset);
    assert_eq!(said(&mut a), None);
    a.tab().limits = reading(92, reset);
    let words = "Claude’un 5 saatlik kotasında %8 kaldı. 3sa 10dk sonra yenilenir.";
    // The seconds that have passed can take one minute off.
    let later = words.replace("10dk", "9dk");
    let told = said(&mut a).expect("a word about it");
    assert!([words, &later].contains(&told.as_str()), "{told}");
    let usage = |m: &Msg| matches!(m, Msg::Page(Page::Usage));
    let mut w = Window::new();
    w.texts(&a);
    assert!(w.clicked(&a, "Kullanımı aç").iter().any(usage));
    // The same period, read again, and a little off.
    a.toast = None;
    a.tab().limits = reading(97, reset - 40);
    assert_eq!(said(&mut a), None);
    // The next one.
    a.tab().limits = reading(100, reset + 5 * HOUR);
    let told = said(&mut a).expect("a word about the next period");
    assert!(
        told.starts_with("Claude’un 5 saatlik kotası doldu."),
        "{told}"
    );
}

#[test]
fn whoever_only_looks_at_a_chat_is_not_warned() {
    let mut a = app();
    a.tab().limits = reading(95, time::now() + HOUR);
    a.tab().turn = 0;
    assert_eq!(said(&mut a), None);
    // A message was sent.
    a.tab().turn = 1;
    assert!(said(&mut a).is_some());
}

#[test]
fn it_waits_until_the_user_can_read_it() {
    let low = || reading(95, time::now() + HOUR);
    let mut a = app();
    a.tab().limits = low();
    a.focused = false;
    assert_eq!(said(&mut a), None);
    a.focused = true;
    // Something else can still be undone.
    let _ = a.toast(Toast::new("Sohbet arşivlendi.").action("Geri al", Msg::Seen));
    let _ = a.update(Msg::ToastTime);
    assert!(Window::new().spot(&a, "Geri al").is_some());
    a.toast = None;
    assert!(said(&mut a).is_some());
    // Switched off, for a chat without a quota, and on the page that shows it in red.
    let mut a = app();
    a.tab().limits = low();
    a.prefs.warn_low = false;
    assert_eq!(said(&mut a), None);
    a.prefs.warn_low = true;
    a.tab().chat.connection = Connection::Anthropic;
    assert_eq!(said(&mut a), None);
    a.tab().chat.connection = Connection::Claude;
    a.page = Page::Usage;
    assert_eq!(said(&mut a), None);
    a.page = Page::Chat;
    assert_eq!(said(&mut a), None, "it was seen there");
}

/// The last turn of the chat ended because nothing was left.
fn used_up(answer: &str) -> App {
    let mut a = app();
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = Probes::sample(&dir, time::now());
    let t = a.tab();
    t.add_doc(crate::app::Doc::new(true, "Önbelleği ekle".into()));
    t.add_doc(crate::app::Doc::new(false, "Ekledim.".into()));
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Testleri çalıştır".into(), None);
    t.docs.last_mut().unwrap().append(answer);
    let attempt = t.attempt().unwrap();
    attempt.finish(true, false, false);
    attempt.failure = Some(Failure::of(Kind::Quota));
    t.busy = false;
    a
}
fn press(a: &mut App, title: &str) {
    let mut w = Window::new();
    w.settle_on(a, title);
}

#[test]
fn another_assistant_takes_over_and_the_question_waits_in_its_box() {
    let mut a = used_up("");
    assert_eq!(a.stand_in(), Some(Connection::Codex));
    press(&mut a, "Codex ile sürdür");
    let plan = &a.current().transfer.as_ref().expect("the form").plan;
    let rows: Vec<_> = plan.excerpts.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(rows, ["Önbelleği ekle", "Ekledim."]);
    let id = a.current().id;
    let _ = a.update(Msg::Transfer(id, crate::transfer::Act::Go(true)));
    let t = a.current();
    assert_eq!(t.chat.connection, Connection::Codex);
    assert_eq!(t.draft.text().trim(), "Testleri çalıştır");
}

#[test]
fn what_was_answered_or_is_being_written_stays_where_it_is() {
    // A part of the answer: the question belongs to what was said.
    let mut a = used_up("İlk test geçti.");
    press(&mut a, "Codex ile sürdür");
    let t = a.current();
    assert_eq!(t.transfer.as_ref().unwrap().plan.excerpts.len(), 4);
    assert!(t.draft.text().trim().is_empty());
    // Other words are in the box.
    let mut a = used_up("");
    a.tab().draft = text_editor::Content::with_text("Sonra bak");
    press(&mut a, "Codex ile sürdür");
    let t = a.current();
    assert_eq!(t.draft.text().trim(), "Sonra bak");
    assert_eq!(t.transfer.as_ref().unwrap().plan.excerpts.len(), 3);
}

#[test]
fn nobody_takes_over_who_is_missing_or_used_up_too() {
    let sees = |a: &App, title: &str| Window::new().spot(a, title).is_some();
    let mut a = used_up("");
    let mut cards = reading(100, time::now() + HOUR);
    cards[0].provider = Connection::Codex.provider();
    let other = Some(Connection::LocalAcp(Profile::Antigravity));
    // Codex itself has just said so, before the logs were read again.
    let _ = a.update(Msg::Quota(Connection::Codex.provider(), Ok(cards.clone())));
    assert_eq!(a.stand_in(), other);
    a.asked = Default::default();
    assert_eq!(a.stand_in(), Some(Connection::Codex));
    a.library = Arc::new(Library {
        cards,
        ..Default::default()
    });
    assert_eq!(a.stand_in(), other);
    a.diagnostics = Probes::default();
    assert_eq!(a.stand_in(), None);
    assert!(sees(&a, "Kullanımı aç") && !sees(&a, "Codex ile sürdür"));
}
