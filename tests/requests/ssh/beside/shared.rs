//! A chat whose answers run in a process of their own, with more than one connection to it,
//! and what becomes of a message when that process does not start as it should.
use super::*;
use follow::{CHAT, Terminal};
use std::path::Path;

/// The chat of the log, open in one more window that has joined its run.
fn joins(f: &Fixture, run: u64) -> Client {
    let mut c = Client::open(f, HELLO);
    c.key = c.call("attach", &number(run), |v| {
        ok(v);
        v["data"]["key"].number().unwrap()
    });
    c
}
fn known(f: &Fixture) -> Terminal {
    let log = Terminal::new(f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    log
}
/// Asks for what came after an answer. True when the chat has to be read again for that.
fn behind(c: &mut Client, revision: u64) -> bool {
    let rest = format!(r#","revision":{revision},"behind":true"#);
    c.call("follow", &rest, |v| {
        ok(v);
        v["data"]["anew"].yes()
    })
}
/// Reads the chat again, as a window does then.
fn reads(c: &mut Client, revision: u64) -> Vec<String> {
    let rest = format!(r#","revision":{revision},"before":"","follow":true"#);
    c.call("read", &rest, |v| {
        ok(v);
        assert!(v["data"]["follow"].yes() && v["data"]["page"].yes());
        let rows = v["data"]["messages"].items().iter();
        rows.map(|m| m["text"].text().to_owned()).collect()
    })
}
/// What the other window sees of the first answer once the chat went on without it.
fn over() -> Seen {
    seen("", "Başladı", "Son durum bilinemiyor")
}

#[test]
fn another_window_follows_the_chat_into_the_run_of_the_next_message() {
    let f = play(&[
        &[BEGUN, &agent("task_started", ""), &text("Başladı"), ASKED],
        &[BEGUN, &text("İkinci"), ASKED],
        &[BEGUN, &text("Üçüncü"), ASKED],
    ]);
    let log = known(&f);
    let mut one = Client::open(&f, HELLO);
    one.finds();
    one.tells(0, "bir", &number(1));
    one.sees(1, |s| !s.active && s.agents == ["Çalışıyor"]);
    let mut two = joins(&f, 1);
    assert_eq!(two.look(1), seen("works", "Başladı", "Çalışıyor"));

    one.tells(1, "iki", &number(2));
    log.asks(CHAT, "iki");
    log.says(CHAT, "end_turn", "İkinci");
    assert_eq!(
        one.sees(2, |s| !s.active),
        seen("works", "İkinci", "Çalışıyor")
    );
    // The end of its answer may come only now. No error, however often it asks.
    for _ in 0..6 {
        assert_eq!(two.look(1), over());
    }
    // It reads the chat again and finds the message of the first window there.
    assert!(behind(&mut two, 1));
    assert_eq!(reads(&mut two, 1), ["Eski", "Eski yanıt", "iki", "İkinci"]);
    assert!(!behind(&mut two, 1), "only once");
    assert!(!behind(&mut one, 2), "it has sent that message itself");
    // Its own message reaches the assistant that still works.
    two.tells(1, "üç", &number(3));
    assert_eq!(two.sees(2, |s| !s.active).text, "Üçüncü");
    assert_eq!(one.look(2).beside, "");
    assert_eq!(f.starts(), 1);
}

/// The assistant speaks by itself, and only one of two windows can be the first to listen.
#[test]
fn a_window_that_did_not_listen_first_hears_no_error() {
    let done = agent("task_notification", r#","status":"completed""#);
    let f = play(&[&[
        BEGUN,
        &agent("task_started", ""),
        &text("Başladı"),
        ASKED,
        &until("go"),
        &done,
        INIT,
        &text("Ajan "),
        &until("on"),
        &text("bitti"),
        OWN,
    ]]);
    known(&f);
    let mut one = Client::open(&f, HELLO);
    one.finds();
    one.tells(0, "bir", &number(1));
    one.sees(1, |s| !s.active && s.agents == ["Çalışıyor"]);
    let mut two = joins(&f, 1);
    two.look(1);
    f.go("go");
    one.sees(1, |s| s.beside == "speaks");
    assert_eq!(one.listen(1), Some(2));
    assert_eq!(two.listen(1), None);
    // It has the whole of its answer, and what is told now is shorter.
    let rest = format!(r#","revision":1,"offset":{}"#, "Başladı".len());
    for _ in 0..6 {
        two.call("poll", &rest, |v| {
            ok(v);
            assert!(!v["data"]["reply"]["active"].yes());
            assert!(!v["data"]["beside"].exists(), "{}", v.encode());
        });
    }
    f.go("on");
    assert_eq!(one.sees(2, |s| !s.active).text, "Ajan bitti");
}

#[test]
fn another_window_reads_what_was_said_by_itself_while_something_still_works() {
    let other = |row: String| row.replace("a1", "a2");
    let done = agent("task_notification", r#","status":"completed""#);
    let f = play(&[&[
        BEGUN,
        &agent("task_started", ""),
        &other(agent("task_started", "")),
        &text("Başladı"),
        ASKED,
        &until("go"),
        &done,
        INIT,
        &text("Ajan bitti"),
        OWN,
    ]]);
    let log = known(&f);
    let mut one = Client::open(&f, HELLO);
    one.finds();
    one.tells(0, "bir", &number(1));
    one.sees(1, |s| !s.active && s.agents.len() == 2);
    log.asks(CHAT, "bir");
    log.says(CHAT, "end_turn", "Başladı");
    let mut two = joins(&f, 1);
    two.look(1);
    assert!(!behind(&mut two, 1), "nothing has come yet");
    f.go("go");
    one.sees(1, |s| s.beside == "speaks");
    assert_eq!(one.listen(1), Some(2));
    let last = one.sees(2, |s| !s.active);
    assert_eq!((&*last.text, &*last.beside), ("Ajan bitti", "works"));
    log.says(CHAT, "end_turn", "Ajan bitti");

    assert_eq!(two.look(1).beside, "");
    assert!(behind(&mut two, 1));
    let rows = ["Eski", "Eski yanıt", "bir", "Başladı", "Ajan bitti"];
    assert_eq!(reads(&mut two, 1), rows);
    // Each of the next ones is told once, and the first window has them from the run.
    let news = |c: &mut Client| {
        c.call("follow", r#","revision":1"#, |v| {
            ok(v);
            v.encode().matches("Sonra").count()
        })
    };
    assert_eq!(news(&mut two), 0);
    log.says(CHAT, "end_turn", "Sonra");
    assert_eq!((news(&mut two), news(&mut two)), (1, 0));
    assert!(!behind(&mut two, 1));
    one.call("follow", r#","revision":2,"behind":true"#, |v| {
        ok(v);
        assert!(v["data"]["pending"].yes(), "{}", v.encode());
    });
    assert_eq!(one.look(2), last);
    assert_eq!(f.starts(), 1);
}

#[test]
fn a_change_of_the_queue_waits_for_the_one_before_it() {
    let f = play(&[&[]]);
    known(&f);
    let mut c = Client::open(&f, HELLO);
    c.finds();
    let add = r#","revision":0,"session":"terminal","change":"add","turn":4,"text":"ilk""#;
    let version = c.call("queue", add, |v| {
        ok(v);
        v["data"]["version"].text().to_owned()
    });
    let locks = fs::read_dir(f.0.join(".huddlemux/ssh-queues")).unwrap();
    let mut locks = locks.map(|e| e.unwrap().path());
    let lock = locks.find(|p| p.extension().is_some_and(|e| e == "lock"));
    let lock = fs::File::open(lock.unwrap()).unwrap();
    lock.lock().unwrap();
    let other = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        drop(lock)
    });
    let next = add.replace("ilk", "ikinci") + &format!(r#","version":"{version}""#);
    c.call("queue", &next, |v| {
        ok(v);
        assert_eq!(v["data"]["rows"].items().len(), 2)
    });
    other.join().unwrap();
}

/// A host of its own place, so that a test can put something else there.
fn placed(f: &Fixture) -> PathBuf {
    let place = f.0.join("huddlemux");
    fs::copy(env!("CARGO_BIN_EXE_huddlemux"), &place).unwrap();
    place
}
/// An update puts another program in the place of the one that runs.
fn update(place: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let new = place.with_extension("new");
    fs::write(&new, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&new, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(new, place).unwrap();
}
fn answers() -> Fixture {
    play(&[&[BEGUN, &text("Tamam"), ASKED]])
}
fn messages(f: &Fixture) -> usize {
    let wire = fs::read_to_string(f.0.join("wire")).unwrap_or_default();
    wire.matches(r#""type":"user""#).count()
}

#[test]
fn an_owner_that_starts_slowly_gets_the_message_once() {
    let f = answers();
    let place = placed(&f);
    let mut c = Client::of(&f, HELLO, &place);
    let real = env!("CARGO_BIN_EXE_huddlemux");
    update(&place, &format!("sleep 11\nexec '{real}' \"$@\""));
    c.begins(&number(1));
    assert_eq!(c.sees(1, |s| !s.active).text, "Tamam");
    assert_eq!(messages(&f), 1);
}

#[test]
fn a_message_after_an_update_works_or_the_window_hears_what_to_do() {
    let real = env!("CARGO_BIN_EXE_huddlemux");
    // The next version, and one that has no such command.
    for (script, works) in [
        (format!("exec '{real}' \"$@\""), true),
        ("exit 1".to_owned(), false),
    ] {
        let f = answers();
        let place = placed(&f);
        let mut c = Client::of(&f, HELLO, &place);
        update(&place, &script);
        let new = |v: &Value<'_>| v["data"]["key"].number().unwrap();
        c.key = c.call("new", r#","provider":"claude""#, new);
        let send = |n: u64| format!(r#","revision":0,"text":"dene"{}"#, number(n));
        let why = c.call("send", &send(1), |v| v["error"].text().to_owned());
        // Linux may keep launching the original binary via /proc/self/exe
        // after a rename. In that case it still owes exactly one answer.
        if works || cfg!(target_os = "linux") && why.is_empty() {
            assert_eq!(why, "");
            assert_eq!(c.sees(1, |s| !s.active).text, "Tamam");
            assert_eq!(messages(&f), 1);
            continue;
        }
        assert!(
            why.contains("güncellendi") && why.contains("yeniden aç"),
            "{why}"
        );
        // Nothing is in doubt, so the window gives the message back at once.
        let id = format!(r#","delivery_id":"{:032x}""#, 1);
        c.call("receipt", &id, |v| {
            assert_eq!(v["data"]["delivery"].text(), "failed", "{}", v.encode());
            assert_eq!(v["data"]["state"].text(), "failed");
        });
        drop(c);
        let mut c = Client::open(&f, HELLO);
        c.key = c.call("new", r#","provider":"claude""#, new);
        c.call("send", &send(2), ok);
        assert_eq!(c.sees(1, |s| !s.active).text, "Tamam");
        assert_eq!(messages(&f), 1);
    }
}
