use super::*;
use crate::testing::Window as Screen;
use crate::worker::Handle;

fn listens(t: &mut Tab) {
    let (worker, orders) = Handle::idle();
    // Nobody answers, but the messages have somewhere to go.
    std::mem::forget(orders);
    t.worker = Some(worker)
}
/// Two chats with a question each. The first one is open.
fn app() -> (App, u64, u64) {
    let mut a = App::new().0;
    a.width = 1500.;
    let t = a.tab();
    t.chat.cwd = std::env::temp_dir();
    t.chat.connection = Connection::Claude;
    t.add_doc(Doc::new(true, "Birinci soru".into()));
    listens(t);
    let first = t.id;
    let mut chat = a.current().chat.clone();
    chat.connection = Connection::Codex;
    a.serial += 1;
    let second = a.serial;
    let mut other = Tab::new(second, chat, "Öteki".into());
    other.add_doc(Doc::new(true, "İkinci soru".into()));
    other.add_doc(Doc::new(false, "İkinci **yanıt**".into()));
    listens(&mut other);
    a.tabs.push(other);
    (a, first, second)
}
fn sees(a: &App, words: &str) -> bool {
    Screen::new().texts(a).iter().any(|t| t.contains(words))
}
fn beside(tab: u64) -> Msg {
    let which = Which {
        tab: Some(tab),
        row: None,
    };
    Act::Open(which).into()
}

#[test]
fn a_chat_is_read_beside_the_open_one_and_they_change_places() {
    let (mut a, first, second) = app();
    let _ = a.update(beside(second));
    assert_eq!(a.current().id, first);
    assert!(a.panel_shows(panel::Tab::Pair));
    assert!(sees(&a, "Birinci soru") && sees(&a, "İkinci soru"));
    let _ = a.update(Act::Swap.into());
    assert_eq!((a.current().id, a.pair.other), (second, Some(first)));
    assert!(sees(&a, "Birinci soru") && sees(&a, "İkinci soru"));
    // From the list it is the same.
    let _ = a.update(Msg::Focus(first));
    assert_eq!(a.pair.other, Some(second));
    let _ = a.update(Msg::Close(second));
    assert!(a.pair.other.is_none() && !a.panel_shows(panel::Tab::Pair));
}
#[test]
fn a_message_goes_to_the_chat_in_the_panel_and_leaves_both_drafts() {
    let (mut a, first, second) = app();
    let _ = a.update(beside(second));
    a.tab().draft = Content::with_text("yarım");
    a.tabs[1].draft = Content::with_text("onun yarısı");
    let _ = a.update(Act::Text("Devam et".into()).into());
    let _ = a.update(Act::Send.into());
    let other = &a.tabs[1];
    assert!(other.busy && other.docs.iter().any(|d| d.user && d.raw == "Devam et"));
    assert_eq!(other.draft.text().trim(), "onun yarısı");
    assert_eq!((a.current().id, a.current().busy), (first, false));
    assert_eq!(a.current().draft.text().trim(), "yarım");
    assert!(a.pair.words.is_empty() && a.pair.other == Some(second));
    // The next one waits for the answer.
    let _ = a.update(Act::Text("Sonra bunu".into()).into());
    let _ = a.update(Act::Send.into());
    assert_eq!(a.tabs[1].followups.queue.rows().len(), 1);
    assert!(a.pair.words.is_empty());
}
#[test]
fn a_request_in_the_panel_is_answered_in_its_chat() {
    let (mut a, _, second) = app();
    let _ = a.update(beside(second));
    let ask =
        crate::worker::Request::new(second, 0, 1, "Bash".into(), r#"{"command":"ls"}"#.into());
    a.tabs[1].pending.push(ask);
    assert!(sees(&a, "Senden yanıt bekliyor"));
}
#[test]
fn a_question_needs_words_and_a_folder_before_it_goes_to_another_one() {
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    let tabs = a.tabs.len();
    let _ = a.update(Act::Ask.into());
    assert_eq!(a.tabs.len(), tabs);
    assert_eq!(a.toast.as_ref().unwrap().words(), "Önce sorunu yaz.");
    assert_eq!(a.rival_title(), "Aynı soruyu Claude’a da sor");
}
#[test]
fn the_other_assistant_gets_the_last_question_and_asks_before_it_writes() {
    let (mut a, ..) = app();
    let (words, _, new) = a.for_both();
    assert_eq!((words.as_str(), new), ("Birinci soru", false));
    let chat = a.rival_chat(a.rival());
    assert_eq!((chat.connection, chat.mode), (Connection::Codex, Mode::Ask));
    assert_eq!(chat.cwd, a.current().chat.cwd);
    a.tab().draft = Content::with_text("Yeni soru");
    let (words, _, new) = a.for_both();
    assert_eq!((words.as_str(), new), ("Yeni soru", true));
}
#[test]
fn over_ssh_the_question_goes_to_another_assistant_there() {
    let mut a = App::new().0;
    a.far("Ofis", std::env::temp_dir());
    a.tab().add_doc(Doc::new(true, "Uzak soru".into()));
    assert!(a.no_rival().unwrap().contains("kurulu değil"));
    a.ssh_offers(&["claude", "codex"]);
    let first = a.current().id;
    let _ = a.update(Act::Ask.into());
    assert_eq!(a.current().id, first);
    let new = a.tabs.last().unwrap();
    assert_eq!(new.chat.connection, Connection::Codex);
    assert!(new.ssh.is_some() && new.busy && a.pair.other == Some(new.id));
    assert_eq!(new.docs[0].raw, "Uzak soru");
    let id = new.id;
    // The other computer has not named the new chat yet, so nothing can wait there.
    let _ = a.update(Act::Text("Sonra bunu".into()).into());
    let _ = a.update(Act::Send.into());
    assert!(!a.tabs.last().unwrap().error.is_empty());
    assert_eq!(a.pair.words, "Sonra bunu");
    let t = a.tabs.last_mut().unwrap();
    t.chat.id = Some("a1".into());
    let s = t.ssh.as_mut().unwrap();
    (s.starting, s.key) = (false, 5);
    let _ = a.update(Act::Send.into());
    assert!(a.pair.words.is_empty());
    assert!(a.tabs.last().unwrap().followups.pending.is_some());
    assert_eq!((a.current().id, a.pair.other), (first, Some(id)));
}

#[test]
fn file_links_use_the_project_of_the_pane_that_was_clicked() {
    let (mut a, first, second) = app();
    let _ = a.update(beside(second));
    let link = |s: &str| Act::Link(Open::Link(s.into())).into();
    let _ = a.update(link("https://example.org/report.html"));
    assert_eq!(a.current().id, first);
    let _ = a.update(link("file:///tmp/report.html"));
    assert_eq!(a.current().id, second);
}
