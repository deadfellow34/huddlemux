//! The accounts of the other computer: a window sees them, begins chats with one, and lets
//! a chat go on with another. What counts is the folder that each start of Claude Code gets.
use super::*;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

const WORK: &str = "00000000000000ab";
const CHAT: &str = "11111111-2222-4333-8444-555555555555";
const HELLO: &str = r#","features":["asks","accounts-v1"]"#;
/// Notes for whom it is started, and goes on as the stand-in of the other tests.
const NOTES: &str = "#!/bin/sh\necho \"${CLAUDE_CONFIG_DIR:-usual} $*\" >> \"$HOME/starts\"\nexec \"$HOME/real/claude\" \"$@\"\n";
const LINES: &str = r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}
{"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#;

/// One chat in the ordinary folder, and an account beside it.
fn two() -> Fixture {
    let f = Fixture::new(LINES);
    f.chat("proje", CHAT, "Kargo takibi");
    let (claude, real) = (f.0.join("bin/claude"), f.0.join("real"));
    fs::create_dir(&real).unwrap();
    fs::rename(&claude, real.join("claude")).unwrap();
    fs::write(&claude, NOTES).unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    let mut private = fs::DirBuilder::new();
    let private = private.recursive(true).mode(0o700);
    private.create(home(&f)).unwrap();
    let card = r#"{"v":1,"name":"İş","made":1}"#;
    fs::write(home(&f).with_file_name("account.json"), card).unwrap();
    f
}
fn home(f: &Fixture) -> PathBuf {
    let own = f.0.join(".huddlemux/accounts");
    own.join(format!("claude-{WORK}")).join("home")
}
/// For whom Claude Code was started to answer, the newest last.
fn starts(f: &Fixture) -> Vec<String> {
    let all = fs::read_to_string(f.0.join("starts")).unwrap_or_default();
    let turns = all.lines().filter(|line| line.contains("stream-json"));
    turns.map(str::to_owned).collect()
}
fn row(v: &Value<'_>) -> (Option<u64>, String) {
    let rows = v["sessions"].items();
    let row = rows.iter().find(|r| r["session"].text() == CHAT).unwrap();
    (row["key"].number(), row["account"].text().to_owned())
}

#[test]
fn a_chat_goes_on_with_the_other_account_of_that_computer() {
    let f = two();
    let mut c = Client::open(&f, HELLO);
    let (key, account) = c.call("list", "", |v| {
        let v = &v["data"];
        let known = &v["accounts"].items()[0];
        assert_eq!((known["id"].text(), known["name"].text()), (WORK, "İş"));
        row(v)
    });
    assert_eq!(account, "", "nothing is said of the ordinary one");
    c.key = key.unwrap();
    let ask = format!(r#","revision":0,"account":"{WORK}""#);
    let moved = c.call("accounts-v1", &ask, |v| {
        ok(v);
        assert!(v["data"]["whole"].yes());
        row(&v["data"]["list"])
    });
    assert_eq!(moved, (key, WORK.to_owned()), "the same chat");
    let log = format!("projects/proje/{CHAT}.jsonl");
    let [old, new] = [f.0.join(".claude"), home(&f)].map(|d| fs::read(d.join(&log)).unwrap());
    assert_eq!(old, new);
    c.call("send", r#","revision":0,"text":"dene""#, ok);
    c.end();
    let last = starts(&f).pop().unwrap();
    assert!(last.starts_with(home(&f).to_str().unwrap()), "{last}");
    assert!(last.contains(CHAT), "{last}");
    assert!(last.contains("--allow-account-switch"), "{last}");
}

#[test]
fn a_new_chat_there_begins_with_the_account_that_the_window_names() {
    let f = two();
    let mut c = Client::open(&f, HELLO);
    let mut begins = |more: &str, send: &str| {
        let new = format!(r#","provider":"claude"{more}"#);
        c.key = c.call("new", &new, |v| v["data"]["key"].number()).unwrap();
        c.call("send", &format!(r#","revision":0,"text":"dene"{send}"#), ok);
        c.end();
        starts(&f).pop().unwrap()
    };
    let named = format!(r#","account":"{WORK}""#);
    let own = home(&f).to_str().unwrap().to_owned();
    assert!(begins("", "").starts_with("usual "));
    assert!(begins(&named, "").starts_with(&own));
    // An answer that outlives the connection runs in a process of its own.
    let id = r#","persistent":true,"delivery_id":"abcdef0123456789abcdef0123456789""#;
    assert!(begins(&named, id).starts_with(&own));
}

#[test]
fn an_account_that_is_not_there_starts_nothing() {
    let f = two();
    let mut c = Client::open(&f, HELLO);
    let refused = |v: &Value<'_>| v["error"].exists();
    for id in ["00000000000000ac", "../../x", "ab"] {
        let new = format!(r#","provider":"claude","account":"{id}""#);
        assert!(c.call("new", &new, refused), "{id}");
        let key = c.call("list", "", |v| row(&v["data"]).0);
        c.key = key.unwrap();
        let ask = format!(r#","revision":0,"account":"{id}""#);
        assert!(c.call("accounts-v1", &ask, refused), "{id}");
    }
    // Whoever may only read changes nothing.
    c.call("grant", r#","write":false"#, ok);
    let ask = format!(r#","revision":0,"account":"{WORK}""#);
    assert!(c.call("accounts-v1", &ask, refused));
    assert!(starts(&f).is_empty() && !home(&f).join("projects").exists());
}

/// A review and a question beside the chat are paid by the account of the chat.
#[test]
fn a_side_question_uses_the_account_of_its_chat() {
    let f = two();
    let mut c = Client::open(&f, HELLO);
    let key = c.call("list", "", |v| row(&v["data"]).0);
    c.key = key.unwrap();
    let ask = format!(r#","revision":0,"account":"{WORK}""#);
    c.call("accounts-v1", &ask, ok);
    let ask = r#","provider":"claude","action":"ask","to":"claude","prompt":"neden","knows":false"#;
    let job = c.call("rounds", ask, |v| {
        ok(v);
        v["data"]["job"].number::<u64>().unwrap()
    });
    let ask = format!(r#","provider":"claude","action":"end","job":{job}"#);
    let start = Instant::now();
    while !c.call("rounds", &ask, |v| v["data"]["done"].yes()) {
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    }
    let all = fs::read_to_string(f.0.join("starts")).unwrap();
    let last = all
        .lines()
        .rfind(|line| !line.ends_with("--version"))
        .unwrap();
    assert!(last.starts_with(home(&f).to_str().unwrap()), "{last}");
}
