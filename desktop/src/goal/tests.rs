use super::*;
use crate::{app::Doc, app::Page, testing::Window, transfer::Act};
use huddlemux_core::{
    chat::Chat,
    connection::Connection,
    handoff::{Topic, Transfer, unpack},
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, sync::Mutex};

const GOAL: &str = "Kargo paneli yap, şifre: hunter2";
const TOLD: &str = "Kargo paneli yap, şifre: [REDACTED]";

/// Goes on until nothing is left to be read.
fn settle(a: &mut App, task: Task<Msg>) {
    for msg in crate::testing::answers(task) {
        let task = a.update(msg);
        settle(a, task)
    }
}
struct Log(PathBuf);
impl Log {
    fn new(name: &str, said: &[(bool, String)]) -> Self {
        let name = format!("hmux-first-{name}-{}.jsonl", std::process::id());
        let path = std::env::temp_dir().join(name);
        let line = |(user, text): &(bool, String)| {
            let kind = if *user {
                "user_message"
            } else {
                "agent_message"
            };
            json!({"type":"event_msg","payload":{"type":kind,"message":text}}).to_string()
        };
        let lines: Vec<_> = said.iter().map(line).collect();
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        Self(path)
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
fn long() -> Vec<(bool, String)> {
    let mut said = vec![(true, GOAL.to_owned()), (false, "Başladım.".into())];
    let step = |i| (i % 2 == 0, format!("Adım {i}: {}", "iş ".repeat(500)));
    said.extend((0..1200).map(step));
    said
}
/// Opens a log as a click in the list does.
fn open(log: &Log) -> App {
    let mut a = App::new().0;
    a.page = Page::Chat;
    let mut chat = Chat::at(Connection::Codex, std::env::temp_dir(), None).unwrap();
    (chat.id, chat.source) = (Some("uzun".into()), Some(log.0.clone()));
    a.tab().chat = chat;
    let task = App::load_history(a.tab(), true);
    settle(&mut a, task);
    a
}
fn goes_to(a: &mut App, to: Connection) {
    let id = a.current().id;
    let task = a.update(Msg::Transfer(id, Act::Continue(to)));
    drop(task)
}

#[test]
fn the_first_request_of_a_long_chat_goes_along() {
    let log = Log::new("long", &long());
    let mut a = open(&log);
    let t = a.current();
    assert!(t.end.is_some() && !t.docs[0].raw.contains("Kargo"));
    assert_eq!(t.began(), Some(GOAL));
    let (here, rows) = (t.docs.len(), t.docs.len() + 1);
    goes_to(&mut a, Connection::Claude);
    let carry = a.current().carry.as_ref().unwrap();
    let first = &carry.excerpts[0];
    assert_eq!((first.text.as_str(), first.topic), (TOLD, Topic::Goal));
    assert_eq!((first.source, first.selected), (None, true));
    let goals = carry.excerpts.iter().filter(|e| e.topic == Topic::Goal);
    assert_eq!(goals.count(), 1);
    // It is no message of the list, and the others are counted as before.
    assert_eq!(a.current().docs.len(), here);
    assert_eq!(carry.missed, rows - carry.excerpts.len());
    assert!(carry.older && carry.masked() == 1);
    let said = unpack(&format!("{}Devam", carry.prefix)).unwrap().0;
    assert_eq!(said[0], (true, TOLD.to_owned()));
    let id = a.current().id;
    let _ = a.update(Msg::Transfer(id, Act::Review));
    assert!(Window::new().texts(&a).iter().any(|t| t.contains("Kargo")));
}

#[test]
fn a_chat_that_is_open_as_a_whole_is_not_looked_at_again() {
    let log = Log::new("short", &long()[..6]);
    let mut a = open(&log);
    assert!(a.current().end.is_none());
    assert!(matches!(a.current().goal.known, Known::No));
    assert_eq!(a.current().began(), None);
    goes_to(&mut a, Connection::Claude);
    let carry = a.current().carry.as_ref().unwrap();
    assert_eq!(carry.excerpts.len(), 6);
    // The pages before the open one hold nothing that was said: it is not told twice.
    let mut a = open(&log);
    a.tab().end = Some(9);
    let task = a.looks_for_goal();
    settle(&mut a, task);
    assert!(matches!(&a.current().goal.known, Known::Is(Some(goal)) if goal == GOAL));
    assert_eq!(a.current().began(), None);
}

#[test]
fn an_assistant_that_knows_the_chat_is_not_told_its_goal() {
    let log = Log::new("back", &long());
    let mut a = open(&log);
    goes_to(&mut a, Connection::Claude);
    let t = a.tab();
    let sent: Transfer = t.carry.take().unwrap();
    t.quotes_told(sent);
    t.chat.id = Some("yeni".into());
    t.add_doc(Doc::new(true, "Yeni soru".into()));
    t.add_doc(Doc::new(false, "Yeni yanıt".into()));
    let tells = |a: &App| {
        let carry = a.current().carry.as_ref().unwrap();
        let texts = carry.excerpts.iter().map(|e| e.text.clone());
        texts.filter(|text| text.contains("Kargo")).count()
    };
    // The next one is told what this one was told.
    goes_to(
        &mut a,
        Connection::LocalAcp(huddlemux_core::connection::Profile::OpenCode),
    );
    assert_eq!(tells(&a), 1);
    goes_to(&mut a, Connection::Codex);
    assert_eq!(a.current().chat.id.as_deref(), Some("uzun"));
    assert_eq!(tells(&a), 0);
}

type Heard = Arc<Mutex<Vec<Value>>>;
/// The end of a long chat on another computer.
fn far(says: impl Fn(&Value) -> Value + Send + 'static) -> (App, Heard) {
    let mut a = App::new().0;
    a.far("Ofis", std::env::temp_dir());
    a.page = Page::Chat;
    let heard = a.far_tells_back(says);
    let t = a.tab();
    t.chat = Chat::at(Connection::Codex, t.chat.cwd.clone(), None).unwrap();
    t.chat.id = Some("uzak".into());
    let s = t.ssh.as_mut().unwrap();
    (s.key, s.revision, s.before) = (7, 4, "900000.0".into());
    t.end = Some(0);
    t.add_doc(Doc::new(true, "Son istek".into()));
    t.add_doc(Doc::new(false, "Son yanıt".into()));
    (a, heard)
}
fn page(rows: &[&str], older: &str) -> Value {
    let rows: Vec<_> = rows
        .iter()
        .map(|text| json!({"user":true,"text":text,"at":100}))
        .collect();
    json!({"v":1,"writable":true,"sessions":[],"messages":rows,"older":older,
        "revision":4,"active":false,"delta":"","offset":0,"notice":""})
}
fn asked(heard: &Heard) -> Vec<Value> {
    let all = std::mem::take(&mut *heard.lock().unwrap());
    all.into_iter().filter(|v| v["op"] == "read").collect()
}

#[test]
fn a_host_is_asked_for_the_beginning_of_the_log() {
    let (mut a, heard) = far(|v| match v["before"].as_str() {
        Some("65536.0") => page(&["İkinci"], "65536.1"),
        Some("65536.1") => page(&[GOAL], ""),
        _ => json!({}),
    });
    let task = a.looks_for_goal();
    // Nobody waits for it.
    assert!(!a.current().loading);
    settle(&mut a, task);
    assert_eq!(a.current().began(), Some(GOAL));
    let reads = asked(&heard);
    assert_eq!(reads.len(), 2);
    for v in &reads {
        let (key, rev, follow) = (&v["key"], &v["revision"], &v["follow"]);
        assert_eq!((key, rev, follow), (&json!(7), &json!(4), &json!(false)));
        assert!(v["steps"].is_null());
    }
    let task = a.looks_for_goal();
    settle(&mut a, task);
    assert!(asked(&heard).is_empty());
    // The page that is open and the messages in it stay as they are.
    let t = a.current();
    assert_eq!((t.docs.len(), t.end, t.error.as_str()), (2, Some(0), ""));
    assert_eq!(t.ssh.as_ref().unwrap().before, "900000.0");
    // Another chat has another goal.
    a.tab().chat.id = Some("diger".into());
    assert_eq!(a.current().began(), None);
}

#[test]
fn a_host_that_fails_is_asked_again_later_and_nobody_is_bothered() {
    let (mut a, heard) = far(|_| json!({}));
    let task = a.looks_for_goal();
    settle(&mut a, task);
    let t = a.current();
    assert!(matches!(t.goal.known, Known::Missed(_)) && t.error.is_empty() && a.toast.is_none());
    asked(&heard);
    let task = a.looks_for_goal();
    settle(&mut a, task);
    assert!(asked(&heard).is_empty());
    let long_ago = Instant::now().checked_sub(AGAIN).unwrap();
    a.tab().goal.known = Known::Missed(long_ago);
    let task = a.looks_for_goal();
    settle(&mut a, task);
    assert_eq!(asked(&heard).len(), 1);
    // The change goes on without it, and says that something is missing.
    goes_to(&mut a, Connection::Claude);
    let carry = a.current().carry.as_ref().unwrap();
    assert_eq!((carry.excerpts.len(), carry.older), (2, true));
}
