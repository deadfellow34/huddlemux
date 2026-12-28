//! One chat in two windows: the one that rests gives it away, the one that works does not.
use super::{
    follow::{CHAT, HELLO, Terminal},
    *,
};

const ASKS: &str = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"}}}
?
{"type":"result","subtype":"success","session_id":"terminal","result":"Bitti"}"#;

impl Client {
    fn at(&mut self, revision: u64) -> String {
        let rest = format!(r#","revision":{revision},"offset":0"#);
        self.call("poll", &rest, |v| v["data"].encode())
    }
    /// Polls until the answer is so.
    pub(super) fn until(&mut self, revision: u64, what: &str) -> String {
        let start = Instant::now();
        loop {
            let now = self.at(revision);
            if now.contains(what) {
                return now;
            }
            assert!(start.elapsed() < LIMIT, "{what} not in {now}");
            thread::sleep(Duration::from_millis(20))
        }
    }
    pub(super) fn says(&mut self, revision: u64, text: &str) {
        let rest = format!(r#","revision":{revision},"text":"{text}""#);
        self.call("send", &rest, ok)
    }
    fn allows(&mut self, revision: u64) {
        let state = self.until(revision, r#""token":""#);
        let v = json::parse(state.as_bytes()).unwrap();
        let token = v["permits"].items()[0]["token"].text().to_owned();
        let rest = format!(r#","revision":{revision},"token":"{token}","allow":true"#);
        self.call("answer", &rest, ok);
        let end = self.until(revision, r#""active":false"#);
        assert!(end.contains(r#""failure":"""#), "{end}")
    }
}

#[test]
fn a_chat_goes_to_the_window_that_has_a_message_for_it() {
    let f = Fixture::new(ASKS);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    let open = || {
        let mut c = Client::open(&f, HELLO);
        c.finds();
        c
    };
    let (mut desk, mut phone, mut third) = (open(), open(), open());
    desk.says(0, "masadan");
    desk.until(1, r#""token":""#);

    // The answer that runs is not cut off. Whoever does not want to wait goes.
    phone.says(0, "telefondan");
    phone.until(1, huddlemux_core::takeover::WAITS);
    third.says(0, "vazgeçilen");
    third.until(1, huddlemux_core::takeover::WAITS);
    third.call("cancel", r#","revision":1"#, ok);
    third.until(1, r#""active":false"#);

    desk.allows(1);
    phone.allows(1);
    // And back again, without anything being closed in between.
    desk.says(1, "yine masadan");
    desk.allows(2);

    let wire = fs::read_to_string(f.0.join("wire")).unwrap();
    let place = |text: &str| wire.find(text).unwrap_or_else(|| panic!("{text}: {wire}"));
    assert!(
        place("\"masadan") < place("telefondan") && place("telefondan") < place("yine masadan")
    );
    assert!(!wire.contains("vazgeçilen"));
    let asks = fs::read_dir(f.0.join(".huddlemux/asks")).unwrap().flatten();
    let left = asks.filter(|e| e.path().extension().is_some_and(|x| x == "ask"));
    assert_eq!(left.count(), 0, "nobody asks any more")
}

/// An older Ortak never looks for a request.
#[test]
fn a_window_that_does_not_let_go_is_named_after_a_while() {
    let f = Fixture::new(ASKS);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    let mut c = Client::open(&f, HELLO);
    c.finds();
    let connection = Connection::Claude;
    let key = huddlemux_core::takeover::key(connection, "terminal");
    let locks = f.0.join(".huddlemux/locks");
    fs::create_dir_all(&locks).unwrap();
    let _old =
        huddlemux_core::system::lock(&locks.join(format!("{key:016x}.lock")), false).unwrap();
    c.says(0, "dene");
    let end = c.until(1, r#""active":false"#);
    assert!(end.contains(r#""locked":true"#), "{end}");
    assert!(
        !f.0.join("wire").exists()
            || !fs::read_to_string(f.0.join("wire"))
                .unwrap()
                .contains("dene")
    );
}
