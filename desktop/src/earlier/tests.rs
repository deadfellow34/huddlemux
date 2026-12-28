use super::*;
use crate::{
    app::{App, Doc, Page},
    data::{Library, Row},
    testing::Window,
};
use huddlemux_core::{chat::Chat, connection::Connection};
use serde_json::{Value, json};
use std::sync::Arc;

const ASKED: &str = "Pencere neden donuyor?";
/// What the earlier assistant and the user said, and the message that it could not answer.
fn told(rows: &[(bool, &str)], older: &str) -> Value {
    let rows = rows
        .iter()
        .enumerate()
        .map(|(i, (user, text))| json!({"user":user,"text":text,"at":100 + i}));
    json!({"v":1,"writable":true,"sessions":[],"messages":rows.collect::<Vec<_>>(),"older":older,
        "revision":4,"active":false,"delta":"","offset":0,"notice":""})
}
/// The same from another time on.
fn since(mut page: Value, at: i64) -> Value {
    for (i, row) in page["messages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        row["at"] = json!(at + i as i64)
    }
    page
}
/// A chat of Claude on another computer, after a restart: its log begins with two quotes
/// and the first message, and the notes know the Codex chat that it goes on with.
fn far(
    says: impl Fn(&Value) -> Value + Send + 'static,
) -> (App, Arc<std::sync::Mutex<Vec<Value>>>) {
    let mut a = App::new().0;
    a.far("Ofis", std::env::temp_dir());
    a.page = Page::Chat;
    let heard = a.far_tells_back(says);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().rows = vec![
        json!({"key":7,"revision":0,"provider":"claude","session":"now","title":"Yeni"}),
        json!({"key":3,"revision":4,"provider":"codex","session":"then","title":"Eski"}),
    ];
    let key = |conn, id| crate::ssh::list::note_key(&space, conn, id).unwrap();
    a.notes.link(
        &key(Connection::Claude, "now"),
        &key(Connection::Codex, "then"),
    );
    let t = a.tab();
    t.chat = Chat::at(Connection::Claude, t.chat.cwd.clone(), None).unwrap();
    t.chat.id = Some("now".into());
    t.ssh.as_mut().unwrap().key = 7;
    read(t);
    (a, heard)
}
fn read(t: &mut crate::app::Tab) {
    t.add_doc(Doc::quote(true, "Merhaba".into()));
    t.add_doc(Doc::quote(false, "Son yanıt".into()));
    let mut own = Doc::new(true, ASKED.into());
    (own.at, own.continued) = (Some(200), true);
    t.add_doc(own);
    let mut answer = Doc::new(false, "Kilit yüzünden.".into());
    answer.at = Some(201);
    t.add_doc(answer);
}
fn texts(a: &App) -> Vec<&str> {
    a.current().docs.iter().map(|d| &*d.raw).collect()
}
/// Goes on until nothing is left to be read.
fn settle(a: &mut App, task: iced::Task<crate::app::Msg>) {
    for msg in crate::testing::answers(task) {
        let task = a.update(msg);
        settle(a, task)
    }
}
const OWN: [&str; 2] = [ASKED, "Kilit yüzünden."];

#[test]
fn the_messages_with_the_assistant_before_stand_over_those_of_this_one() {
    let (mut a, heard) = far(|v| match v["before"].as_str() {
        Some("") => told(
            &[(true, "İkinci"), (false, "Son yanıt"), (true, ASKED)],
            "90.0",
        ),
        Some("90.0") => told(&[(true, "Merhaba"), (false, "Buyur")], ""),
        _ => json!({}),
    });
    let task = a.looks_back();
    settle(&mut a, task);
    // The quotes gave way to the messages, and the question that went on stands once.
    assert_eq!(texts(&a), [&["İkinci", "Son yanıt"][..], &OWN].concat());
    let asked: Vec<_> = std::mem::take(&mut *heard.lock().unwrap());
    let asked: Vec<_> = asked.iter().filter(|v| v["op"] == "read").collect();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (&asked[0]["key"], &asked[0]["revision"]),
        (&json!(3), &json!(4))
    );
    assert_eq!(asked[0]["follow"], false);
    let mut w = Window::new();
    assert!(w.texts(&a).iter().any(|t| t == "Önceki mesajları yükle"));
    let task = a.update(crate::app::Msg::History);
    settle(&mut a, task);
    let all = [&["Merhaba", "Buyur", "İkinci", "Son yanıt"][..], &OWN].concat();
    assert_eq!(texts(&a), all);
    let t = a.current();
    assert!(!t.has_older() && t.docs[4].continued && t.error.is_empty());
    // Nothing of the other session is taken for this one.
    assert_eq!(t.chat.id.as_deref(), Some("now"));
    assert_eq!(t.ssh.as_ref().unwrap().key, 7);
    assert!(
        t.docs[..4]
            .iter()
            .all(|d| d.mark.is_none() && d.input.is_none())
    );
    let seen = Window::new().texts(&a);
    assert!(
        seen.iter().any(|t| t == "Önceki sohbetten devam"),
        "{seen:?}"
    );
    assert!(!seen.iter().any(|t| t == "Önceki sohbeti aç"), "{seen:?}");
}

#[test]
fn a_question_that_met_a_used_up_quota_stands_there_once() {
    let full = "You've hit your weekly limit · resets 12am (Europe/Istanbul)";
    let (mut a, _) = far(move |_| {
        told(
            &[
                (true, "İkinci"),
                (false, "Son yanıt"),
                (true, ASKED),
                (false, full),
            ],
            "",
        )
    });
    let task = a.looks_back();
    settle(&mut a, task);
    assert_eq!(texts(&a), [&["İkinci", "Son yanıt"][..], &OWN].concat());
}

#[test]
fn an_earlier_chat_is_asked_for_again_when_only_too_much_was_asked() {
    let (mut a, _) = far(|_| told(&[(true, "Eski")], ""));
    let _ = a.looks_back();
    let (id, serial) = (a.current().id, a.serial);
    let _ = a.earlier_came(id, serial, Err(crate::ssh::FULL.into()));
    assert!(a.current().has_older() && !a.current().reads_older());
    assert!(
        crate::testing::answers(a.looks_back()).is_empty(),
        "not by itself"
    );
    let task = a.load_earlier();
    settle(&mut a, task);
    assert_eq!(texts(&a)[0], "Eski");
}

#[test]
fn an_earlier_chat_that_cannot_be_read_can_still_be_opened() {
    let (mut a, heard) = far(|_| json!({"v":"?"}));
    let task = a.looks_back();
    settle(&mut a, task);
    assert_eq!(texts(&a), [&["Merhaba", "Son yanıt"][..], &OWN].concat());
    assert!(!a.current().has_older());
    let seen = Window::new().texts(&a);
    assert!(seen.iter().any(|t| t == "Önceki sohbeti aç"), "{seen:?}");
    let asked = heard.lock().unwrap().len();
    let task = a.looks_back();
    settle(&mut a, task);
    assert_eq!(
        heard.lock().unwrap().len(),
        asked,
        "it is not tried over and over"
    );
}

#[test]
fn a_page_that_comes_after_the_chat_was_read_again_is_dropped() {
    let (mut a, _) = far(|_| told(&[(true, "Eski")], ""));
    let task = a.looks_back();
    let answers = crate::testing::answers(task);
    let t = a.tab();
    t.earlier = Earlier::Unknown;
    t.busy = true;
    for msg in answers {
        let _ = a.update(msg);
    }
    assert_eq!(a.current().docs.len(), 4);
}

#[test]
fn a_chat_that_changed_hands_twice_is_read_to_its_beginning() {
    let (mut a, _) = far(|v| match v["key"].as_u64() {
        // The Codex chat began with a quote of its own.
        Some(3) => {
            let first = "Önce Gemini vardı";
            let mut v = told(&[(true, first), (false, "Tamam")], "");
            let quote = huddlemux_core::handoff::Transfer::preview(
                Connection::Codex,
                String::new(),
                None,
                0,
                1,
                |_| (true, "Alıntı"),
            );
            v["messages"][0]["text"] = json!(format!("{}{first}", quote.prefix));
            v
        }
        Some(5) => since(told(&[(true, "En baş"), (false, "Selam")], ""), 50),
        _ => json!({}),
    });
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let key = |conn, id| crate::ssh::list::note_key(&space, conn, id).unwrap();
    let agy = Connection::ALL
        .iter()
        .copied()
        .find(|c| c.provider().bin() == "agy")
        .unwrap();
    a.notes
        .link(&key(Connection::Codex, "then"), &key(agy, "first"));
    let rows = &mut a.ssh.links.get_mut(&space).unwrap().rows;
    rows.push(json!({"key":5,"revision":4,"provider":"agy","session":"first","title":"İlk"}));
    let task = a.looks_back();
    settle(&mut a, task);
    assert_eq!(
        texts(&a),
        [&["Alıntı", "Önce Gemini vardı", "Tamam"][..], &OWN].concat()
    );
    let task = a.update(crate::app::Msg::History);
    settle(&mut a, task);
    let all = ["En baş", "Selam", "Önce Gemini vardı", "Tamam"];
    assert_eq!(texts(&a), [&all[..], &OWN].concat());
    assert!(!a.current().has_older());
}

#[test]
fn a_chat_here_shows_what_was_said_before_it_too() {
    let dir = std::env::temp_dir().join(format!("hmux-earlier-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("then.jsonl");
    let row = |kind: &str, content: Value| {
        json!({"type":kind,"uuid":kind,"sessionId":"then","cwd":dir,"timestamp":"1970-01-01T00:01:40.000Z",
            "message":{"role":kind,"content":content}})
        .to_string()
    };
    let words = json!([{"type":"text","text":"Eski yanıt"}]);
    let lines = [row("user", json!("Eski soru")), row("assistant", words)];
    std::fs::write(&log, lines.join("\n") + "\n").unwrap();
    let mut a = App::new().0;
    a.page = Page::Chat;
    let mut then = Chat::at(Connection::Claude, dir.clone(), None).unwrap();
    (then.id, then.source) = (Some("then".into()), Some(log));
    let mut now = Chat::at(Connection::Codex, dir.clone(), None).unwrap();
    now.id = Some("now".into());
    let key = crate::notes::key(&then).unwrap();
    a.notes.link(&crate::notes::key(&now).unwrap(), &key);
    let title = String::from("Eski");
    a.library = Arc::new(Library {
        rows: vec![Row {
            query: title.clone(),
            title,
            key,
            chat: then,
            last: 1,
        }],
        ..Default::default()
    });
    a.tab().chat = now;
    read(a.tab());
    let task = a.looks_back();
    settle(&mut a, task);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        texts(&a),
        [&["Eski soru", "Eski yanıt"][..], &OWN].concat(),
        "{}",
        a.current().error
    );
    assert!(
        a.current().docs[..2]
            .iter()
            .all(|d| d.attempt.is_none() && d.mark.is_none())
    );
    assert_eq!(a.current().chat.id.as_deref(), Some("now"));
}

#[test]
fn what_was_not_loaded_before_the_change_can_be_loaded_after_it() {
    let (mut a, heard) = far(|v| match v["before"].as_str() {
        Some("40.0") => told(&[(true, "Daha eski")], ""),
        _ => json!({}),
    });
    let t = a.tab();
    t.docs.iter_mut().for_each(|d| d.quote = false);
    t.end = Some(0);
    t.ssh.as_mut().unwrap().before = "40.0".into();
    a.ssh_offers(&["claude", "codex"]);
    let _ = a.continue_with(Connection::Codex);
    assert!(a.current().end.is_none() && a.current().has_older());
    heard.lock().unwrap().clear();
    let task = a.update(crate::app::Msg::History);
    settle(&mut a, task);
    let asked = heard.lock().unwrap();
    let asked = asked.iter().find(|v| v["op"] == "read").unwrap();
    assert_eq!(
        (&asked["key"], &asked["before"]),
        (&json!(7), &json!("40.0"))
    );
    // These are the pages of a chat whose end is here already.
    assert_eq!(texts(&a)[..3], ["Daha eski", "Merhaba", "Son yanıt"]);
}

#[test]
fn the_route_stays_after_a_change_that_was_taken_back() {
    let (mut a, _) = far(|_| json!({}));
    a.ssh_offers(&["claude", "codex"]);
    let key = a.chat_key(a.current()).unwrap();
    let _ = a.continue_with(Connection::Codex);
    let _ = a.continue_with(Connection::Claude);
    let t = a.current();
    assert_eq!(t.chat.id.as_deref(), Some("now"));
    let route = a.handoff_label(Some(t), Some(&key), Connection::Claude);
    assert_eq!(route.as_deref(), Some("Codex → Claude"));
    assert!(t.has_older(), "the messages of Codex can still be read");
}

/// Claude, then Codex, then the same session of Claude again.
fn to_and_fro(says: impl Fn(&Value) -> Value + Send + 'static) -> App {
    let (mut a, _) = far(says);
    let t = a.tab();
    t.docs.clear();
    t.heights.clear();
    let said = [("a1", 80), ("a1 yanıt", 81), ("a2", 300), ("a2 yanıt", 301)];
    for (i, (text, at)) in said.into_iter().enumerate() {
        let mut doc = Doc::new(i % 2 == 0, text.into());
        doc.at = Some(at);
        t.add_doc(doc)
    }
    a
}
/// What Codex was asked in between. Its log begins with a quote of the first question.
fn between(older: &str) -> Value {
    let mut v = told(&[(true, "b1"), (false, "b1 yanıt")], older);
    let quote = huddlemux_core::handoff::Transfer::preview(
        Connection::Codex,
        String::new(),
        None,
        0,
        1,
        |_| (true, "a1"),
    );
    if older.is_empty() {
        v["messages"][0]["text"] = json!(format!("{}b1", quote.prefix))
    }
    v
}

#[test]
fn a_chat_that_came_back_to_its_assistant_stands_in_the_order_it_was_said() {
    let mut a = to_and_fro(|_| between(""));
    let task = a.looks_back();
    settle(&mut a, task);
    let all = ["a1", "a1 yanıt", "b1", "b1 yanıt", "a2", "a2 yanıt"];
    assert_eq!(texts(&a), all, "nothing twice, and the quote is gone");
    assert!(!a.current().has_older() && !a.current().lacks_earlier());
    assert!(a.current().docs[4].continued);
}

/// The same as its log tells it: the second question had the answer of Codex before it.
fn came_back() -> App {
    let mut a = to_and_fro(|_| between(""));
    let meanwhile = [(true, "b1"), (false, "b1 yanıt")];
    let plan = |i: usize| meanwhile[i];
    let plan = huddlemux_core::handoff::Transfer::preview(
        Connection::Claude,
        String::new(),
        None,
        0,
        2,
        plan,
    );
    let row = |user, text: &str, at| huddlemux_core::chat::Message {
        user,
        text: text.into(),
        at: Some(at),
        ..Default::default()
    };
    let t = a.tab();
    t.docs.clear();
    t.heights.clear();
    for doc in past::messages(vec![
        row(true, "a1", 80),
        row(false, "a1 yanıt", 81),
        row(true, &format!("{}a2", plan.prefix), 300),
        row(false, "a2 yanıt", 301),
    ]) {
        t.add_doc(doc)
    }
    a
}

#[test]
fn the_messages_of_the_other_assistant_take_the_place_of_their_quotes() {
    let all = ["a1", "a1 yanıt", "b1", "b1 yanıt", "a2", "a2 yanıt"];
    let mut a = came_back();
    // The other log may never come. Then the quotes tell what happened.
    assert_eq!(texts(&a), all);
    let task = a.looks_back();
    settle(&mut a, task);
    assert_eq!(texts(&a), all, "nothing twice");
    let t = a.current();
    assert!(t.docs.iter().all(|d| !d.quote));
    assert!(t.docs[2].lent && t.docs[2].at == Some(100));
    assert!(!t.has_older() && !t.lacks_earlier());
}

#[test]
fn a_third_assistant_hears_what_the_second_said_after_the_chat_was_opened_again() {
    let agy = Connection::ALL.iter().copied();
    let agy = agy.clone().find(|c| c.provider().bin() == "agy").unwrap();
    let all = ["a1", "a1 yanıt", "b1", "b1 yanıt", "a2", "a2 yanıt"];
    for read in [false, true] {
        let mut a = came_back();
        a.ssh_offers(&["claude", "codex", "agy"]);
        if read {
            let task = a.looks_back();
            settle(&mut a, task);
        }
        let _ = a.continue_with(agy);
        let carry = a.current().carry.as_ref().unwrap();
        let told: Vec<_> = carry.excerpts.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(told, all, "{read}");
    }
}

#[test]
fn a_long_summary_is_one_message_after_the_chat_was_opened_again() {
    let begin = "This session is being continued from a previous conversation";
    let recap = format!("{begin}.\n{}", "satır\n".repeat(3000));
    let name = |n| (n % 2 == 0, format!("Eski {n:02}."));
    let mut rows: Vec<_> = (0..14).map(name).collect();
    rows.push((true, recap));
    rows.extend((14..32).map(name));
    let row = |i: usize| (rows[i].0, rows[i].1.as_str());
    let quotes = huddlemux_core::handoff::Transfer::preview(
        Connection::Claude,
        String::new(),
        None,
        0,
        rows.len(),
        row,
    );
    let page = told(&(0..rows.len()).map(row).collect::<Vec<_>>(), "");
    let (mut a, _) = far(move |_| page.clone());
    let t = a.tab();
    t.docs.clear();
    t.heights.clear();
    for quote in &quotes.excerpts {
        t.add_doc(Doc::quote(quote.user, quote.text.clone()))
    }
    let mut own = Doc::new(true, ASKED.into());
    own.at = Some(200);
    t.add_doc(own);
    let task = a.looks_back();
    settle(&mut a, task);
    assert_eq!(
        a.current().docs.len(),
        33 + 1,
        "the messages, not their quotes"
    );
    a.ssh_offers(&["claude", "codex", "agy"]);
    let agy = Connection::ALL.iter().copied();
    let agy = agy.clone().find(|c| c.provider().bin() == "agy").unwrap();
    let _ = a.continue_with(agy);
    let carry = a.current().carry.as_ref().unwrap();
    let prefix = &carry.prefix;
    let there = rows.iter().filter(|(_, text)| prefix.contains(&**text));
    let missing = rows.len() - 1 - there.count();
    assert!(prefix.contains("[Konuşma özeti 2/") && prefix.contains(ASKED));
    let note = format!("değil, {missing} mesaj burada yok.]");
    assert!(prefix.contains(&note), "{note} {}", carry.missed);
}

#[test]
fn a_hole_in_the_middle_is_filled_without_being_asked() {
    let mut a = to_and_fro(|v| match v["before"].as_str() {
        Some("") => since(told(&[(true, "b2"), (false, "b2 yanıt")], "90.0"), 200),
        Some("90.0") => between(""),
        _ => json!({}),
    });
    let task = a.looks_back();
    settle(&mut a, task);
    let all = [
        "a1",
        "a1 yanıt",
        "b1",
        "b1 yanıt",
        "b2",
        "b2 yanıt",
        "a2",
        "a2 yanıt",
    ];
    assert_eq!(texts(&a), all);
}

#[test]
fn what_has_no_place_yet_waits_for_the_messages_before_it() {
    let mut a = to_and_fro(|_| {
        let mut v = between("");
        let more = since(told(&[(true, "b2"), (false, "b2 yanıt")], ""), 200);
        let rows = v["messages"].as_array_mut().unwrap();
        rows.extend(more["messages"].as_array().unwrap().iter().cloned());
        v
    });
    // Only the end of this log is here, and it begins after the first message of Codex.
    let t = a.tab();
    t.docs[0].at = Some(150);
    t.docs[1].at = Some(151);
    t.end = Some(0);
    let task = a.looks_back();
    settle(&mut a, task);
    let first = ["a1", "a1 yanıt", "b2", "b2 yanıt", "a2", "a2 yanıt"];
    assert_eq!(texts(&a), first);
    let t = a.tab();
    let mut older = Doc::new(true, "a0".into());
    older.at = Some(20);
    t.end = None;
    t.put_before(vec![older]);
    let task = a.looks_back();
    settle(&mut a, task);
    assert_eq!(texts(&a), [&["a0", "b1", "b1 yanıt"][..], &first].concat());
    assert!(!a.current().has_older());
}

#[test]
fn a_message_that_was_kept_back_is_not_offered_after_the_chat_was_opened_again() {
    let secret = "Bunu gönderme";
    let (mut a, _) = far(move |_| {
        told(
            &[(true, "Merhaba"), (true, secret), (false, "Son yanıt")],
            "",
        )
    });
    a.ssh_offers(&["claude", "codex", "agy"]);
    let task = a.looks_back();
    settle(&mut a, task);
    assert!(texts(&a).contains(&secret), "it is shown");
    let agy = Connection::ALL
        .iter()
        .copied()
        .find(|c| c.provider().bin() == "agy")
        .unwrap();
    let _ = a.switch_provider(agy);
    let plan = &a.current().transfer.as_ref().unwrap().plan;
    let mut told: Vec<_> = plan.excerpts.iter().map(|e| e.text.as_str()).collect();
    told.sort();
    // What this assistant was told goes on, and what was said with it.
    let mut all = [&["Merhaba", "Son yanıt"][..], &OWN].concat();
    all.sort();
    assert_eq!(told, all);
}

#[test]
fn a_menu_over_a_message_keeps_the_list_still() {
    let (mut a, _) = far(|_| told(&[(true, "İkinci"), (false, "Buyur")], ""));
    let task = a.looks_back();
    let answers = crate::testing::answers(task);
    a.popup = Some(Popup::Message(2));
    for msg in answers {
        let _ = a.update(msg);
    }
    assert_eq!(a.current().docs[2].raw, ASKED);
    a.popup = None;
    let _ = a.looks_back();
    assert_eq!(texts(&a), [&["İkinci", "Buyur"][..], &OWN].concat());
}

#[test]
fn messages_that_come_in_move_the_place_of_every_session() {
    let (mut a, _) = far(|_| told(&[(true, "İkinci"), (false, "Buyur"), (true, "Üç")], "9.0"));
    a.ssh_offers(&["claude", "codex"]);
    let _ = a.continue_with(Connection::Codex);
    let mut said = Doc::new(true, "Codex'e".into());
    said.at = Some(400);
    a.tab().add_doc(said);
    let task = a.update(crate::app::Msg::History);
    settle(&mut a, task);
    // Back at Claude, only what was said with Codex will be new to it.
    let places: Vec<_> = a
        .current()
        .continuation
        .as_ref()
        .unwrap()
        .places()
        .collect();
    let new = texts(&a).iter().position(|t| *t == "Codex'e").unwrap();
    assert!(places.iter().all(|p| *p == new), "{places:?} {new}");
}

#[test]
fn the_search_goes_on_in_the_earlier_chat_and_ends() {
    use crate::find::Ask;
    let (mut a, _) = far(|v| match v["before"].as_str() {
        Some("") => told(&[(true, "Başka"), (false, "Bir şey")], "90.0"),
        Some("90.0") => since(told(&[(true, "Kelebek"), (false, "Güzel")], ""), 50),
        _ => json!({}),
    });
    for word in ["kelebek", "yokboylebirsey"] {
        let task = a.update(Ask::Open.into());
        settle(&mut a, task);
        let task = a.update(Ask::Text(word.into()).into());
        settle(&mut a, task);
        let task = a.update(Ask::Step(true).into());
        settle(&mut a, task);
        let find = a.current().find.as_ref().unwrap();
        assert!(!find.waits(), "{word}: the search is over");
        assert_eq!(texts(&a)[0], "Kelebek");
    }
}

#[test]
fn a_part_of_the_chat_is_not_exported_as_the_whole() {
    let (mut a, _) = far(|_| told(&[(true, "İkinci"), (false, "Buyur")], "90.0"));
    let task = a.looks_back();
    settle(&mut a, task);
    assert!(a.current().end.is_none() && a.current().lacks_earlier());
    assert!(a.exports_a_part());
}

#[test]
fn a_lost_connection_leaves_the_list_alone_until_it_is_back() {
    let mut a = to_and_fro(|v| match v["before"].as_str() {
        Some("") => since(told(&[(true, "b2"), (false, "b2 yanıt")], "90.0"), 200),
        _ => between(""),
    });
    let first = crate::testing::answers(a.looks_back());
    a.tab().ssh.as_mut().unwrap().lost = true;
    for msg in first {
        let _ = a.update(msg);
    }
    for _ in 0..3 {
        assert!(crate::testing::answers(a.looks_back()).is_empty());
    }
    assert_eq!(a.current().docs.len(), 4);
    a.tab().ssh.as_mut().unwrap().lost = false;
    let task = a.looks_back();
    settle(&mut a, task);
    let all = [
        "a1",
        "a1 yanıt",
        "b1",
        "b1 yanıt",
        "b2",
        "b2 yanıt",
        "a2",
        "a2 yanıt",
    ];
    assert_eq!(texts(&a), all);
}
