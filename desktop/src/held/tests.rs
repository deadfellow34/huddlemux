use super::*;
use crate::{
    elsewhere::tests::{Terminal, look},
    testing::Window,
    worker::{Handle, Input},
};
use iced::widget::text_editor::Content;
use std::sync::mpsc::Receiver;

fn write(a: &mut App, text: &str) {
    a.tab().draft = Content::with_text(text);
    let _ = a.update(Msg::Send);
}
/// A chat that a terminal answers in, and what an assistant of this window would get.
fn app(log: &Terminal) -> (App, Receiver<Input>) {
    log.asks("Uzun iş");
    let mut a = log.open();
    look(&mut a);
    let (worker, asked) = Handle::idle();
    a.tab().worker = Some(worker);
    a.page = crate::app::Page::Chat;
    (a, asked)
}
fn sent(input: Input) -> String {
    match input.cmd {
        Command::Send(message) => message.text,
        _ => String::new(),
    }
}
fn has(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(words))
}

#[test]
fn a_message_goes_out_when_the_terminal_is_done() {
    let log = Terminal::new();
    let (mut a, asked) = app(&log);
    write(&mut a, "Bir de şu");
    write(&mut a, "ve bu");
    assert!(asked.try_recv().is_err() && a.current().draft.text().trim().is_empty());
    a.tab().draft = Content::with_text("Sonraki");
    assert!(has(&a, "Terminaldeki yanıt bitince gönderilecek") && has(&a, "Bir de şu"));
    // The answer goes on, and then it is complete.
    log.says("tool_use", "Bakıyorum.");
    look(&mut a);
    assert!(asked.try_recv().is_err());
    log.says("end_turn", "Bitti.");
    look(&mut a);
    assert_eq!(sent(asked.try_recv().unwrap()), "Bir de şu\n\nve bu");
    assert!(a.current().held.is_none() && a.current().busy);
    assert_eq!(a.current().draft.text().trim_end(), "Sonraki");
    assert!(!has(&a, "gönderilecek"));
}
#[test]
fn after_an_answer_that_was_stopped_the_user_is_asked() {
    let log = Terminal::new();
    let (mut a, asked) = app(&log);
    write(&mut a, "Bir de şu");
    log.asks("[Request interrupted by user]");
    look(&mut a);
    let _ = a.let_go();
    assert!(asked.try_recv().is_err());
    assert!(has(&a, "Henüz gönderilmedi"));
    let id = a.current().id;
    a.tab().draft = Content::with_text("Yarım kalan");
    let _ = a.update(Act::Now(id).into());
    assert_eq!(sent(asked.try_recv().unwrap()), "Bir de şu");
    assert_eq!(a.current().draft.text().trim_end(), "Yarım kalan");
}
#[test]
fn a_terminal_that_goes_on_after_a_stop_is_waited_for() {
    let log = Terminal::new();
    let (mut a, asked) = app(&log);
    write(&mut a, "Bir de şu");
    log.asks("[Request interrupted by user]");
    look(&mut a);
    log.asks("Şöyle yap");
    look(&mut a);
    assert!(has(&a, "Terminaldeki yanıt bitince gönderilecek"));
    log.says("end_turn", "Bitti.");
    look(&mut a);
    assert_eq!(sent(asked.try_recv().unwrap()), "Bir de şu");
}
#[test]
fn a_message_that_goes_along_with_a_copy_does_not_go_out_here() {
    let log = Terminal::new();
    let (mut a, asked) = app(&log);
    write(&mut a, "Bir de şu");
    a.tab().hold_at(Stage::Copied(Instant::now()));
    log.says("end_turn", "Bitti.");
    look(&mut a);
    let _ = a.let_go();
    assert!(asked.try_recv().is_err());
    // No copy has come of it.
    let long = Instant::now().checked_sub(COPYING * 2).unwrap();
    a.tab().hold_at(Stage::Copied(long));
    let _ = a.let_go();
    assert_eq!(sent(asked.try_recv().unwrap()), "Bir de şu");
}
#[test]
fn it_can_come_back_and_nothing_goes_out() {
    let log = Terminal::new();
    let (mut a, asked) = app(&log);
    write(&mut a, "Bir de şu");
    a.tab().draft = Content::with_text("yeni");
    let id = a.current().id;
    let _ = a.update(Act::Back(id).into());
    assert_eq!(a.current().draft.text().trim_end(), "Bir de şu\n\nyeni");
    log.says("end_turn", "Bitti.");
    look(&mut a);
    assert!(asked.try_recv().is_err() && a.current().held.is_none());
}
#[test]
fn a_chat_in_the_background_sends_too_and_the_page_stays() {
    let log = Terminal::new();
    let (mut a, asked) = app(&log);
    write(&mut a, "Bir de şu");
    let id = a.current().id;
    let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
    let front = a.current().id;
    assert_ne!(front, id);
    log.says("end_turn", "Bitti.");
    let t = a.tabs.iter_mut().find(|t| t.id == id).unwrap();
    t.leave_terminal();
    let _ = a.let_go();
    // Leaving counts as an answer without an end, so the user is asked.
    assert!(asked.try_recv().is_err());
    let t = a.tabs.iter_mut().find(|t| t.id == id).unwrap();
    t.hold_at(Stage::Waits);
    let _ = a.let_go();
    assert_eq!(sent(asked.try_recv().unwrap()), "Bir de şu");
    assert_eq!(a.current().id, front);
}
#[test]
fn a_copy_takes_the_message_along_and_the_chat_stays_as_it_is() {
    let log = Terminal::new();
    log.write(r#"{"type":"user","uuid":"u1","message":{"content":"Eski"}}"#);
    log.write(r#"{"type":"assistant","uuid":"u2","message":{"stop_reason":"end_turn","content":[{"type":"text","text":"Eski yanıt"}]}}"#);
    let (mut a, asked) = app(&log);
    write(&mut a, "Bir de şu");
    let id = a.current().id;
    assert!(has(&a, COPY));
    let _ = a.update(Act::Copy(id).into());
    assert!(a.current().id == id, "its assistant is asked first");
    let i = a.current().docs.iter().rposition(|d| d.asked()).unwrap();
    let yes = branch::Act::sure(&a, i);
    let task = a.update(yes);
    let copy = a.current().id;
    assert_ne!(copy, id);
    assert_eq!(a.current().draft.text().trim_end(), "Bir de şu");
    let words: Vec<_> = a.current().docs.iter().map(|d| d.raw.clone()).collect();
    assert_eq!(words[..2], ["Eski", "Eski yanıt"]);
    assert!(!words.iter().any(|w| w == "Uzun iş"));
    let t = a.tabs.iter().find(|t| t.id == id).unwrap();
    assert!(t.held.is_none() && t.runs_there());
    // The message goes out there, and nobody has written to the chat itself.
    let (worker, there) = Handle::idle();
    a.tab().worker = Some(worker);
    crate::testing::run(&mut a, task, |msg| matches!(msg, Msg::After(_)));
    let input = there.try_recv().unwrap();
    assert!(input.chat.fork.is_some() && input.chat.id.is_none());
    assert_eq!(sent(input), "Bir de şu");
    assert!(asked.try_recv().is_err());
}
#[test]
fn a_message_that_has_not_gone_out_is_kept_when_ortak_is_closed() {
    let log = Terminal::new();
    let (mut a, _asked) = app(&log);
    write(&mut a, "Bir de şu");
    a.tab().draft = Content::with_text("yeni");
    assert_eq!(crate::keep::written(a.current()), "Bir de şu\n\nyeni");
}
