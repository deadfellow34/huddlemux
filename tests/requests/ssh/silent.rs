//! A window that is gone without a word: its computer has another network now, or sleeps. The
//! pipes stay open, because `sshd` hears of it only after hours.
use super::beside::{ASKED, BEGUN, play, text, until};
use super::follow::{CHAT, Terminal};
use super::*;

/// The window lets hear of itself at least every two seconds.
const SPEAKS: &str = r#","features":["asks","own-turns-v1"],"alive":2"#;

/// An answer that never ends.
fn endless() -> Fixture {
    play(&[&[BEGUN, &until("never")]])
}
/// One that goes on for as long as there is no file `go`, and says at its end that it was
/// there.
fn long() -> Fixture {
    let end = r#"{"peek":"finished"}"#;
    let rest = text(" sonra");
    let first = [BEGUN, &text("Önce"), &until("go"), &rest, ASKED, end];
    play(&[&first, &[BEGUN, &text("İkinci"), ASKED]])
}
fn go(f: &Fixture) {
    fs::write(f.0.join("go"), "").unwrap()
}
impl Client {
    /// Whether the host has ended by itself before so many seconds were over.
    fn ends_within(&mut self, seconds: u64) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            if self.child.try_wait().unwrap().is_some() {
                return true;
            }
            thread::sleep(Duration::from_millis(50))
        }
        false
    }
    fn answers_still(&mut self) -> bool {
        self.poll(|v| v["reply"]["active"].yes())
    }
    fn said(&mut self) -> String {
        self.poll(|v| v["reply"]["delta"].text().to_owned())
    }
    fn hears(&mut self, words: &str) {
        let start = Instant::now();
        while self.said() != words {
            assert!(start.elapsed() < LIMIT, "{words}");
            thread::sleep(Duration::from_millis(20))
        }
    }
}

/// Nothing is lost with a request that only waits for the user.
#[test]
fn a_host_whose_window_is_gone_without_a_word_gives_its_chats_free() {
    let card = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"}}}"#;
    let f = play(&[&[BEGUN, card, &until("never")]]);
    let mut c = Client::open(&f, SPEAKS);
    c.ask("claude", "");
    c.permit();
    // For longer than it may be silent the window only says that it is there.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        c.call("alive", "", ok);
        assert!(c.answers_still());
        thread::sleep(Duration::from_millis(500))
    }
    assert!(c.input.is_some() && c.ends_within(15), "it holds the chat");
}

#[test]
fn an_answer_that_is_at_work_is_finished_for_a_silent_window() {
    let f = long();
    let mut c = Client::open(&f, SPEAKS);
    c.ask("claude", "");
    c.hears("Önce");
    assert!(!c.ends_within(7), "the answer is cut off");
    assert!(!f.0.join("finished").exists());
    go(&f);
    assert!(c.ends_within(15), "it holds the chat");
    assert!(f.0.join("finished").exists());
}

#[test]
fn a_window_that_speaks_again_goes_on_with_the_answer() {
    let f = long();
    let mut c = Client::open(&f, SPEAKS);
    c.ask("claude", "");
    c.hears("Önce");
    assert!(!c.ends_within(7));
    assert!(c.answers_still());
    assert_eq!(c.said(), "Önce");
    go(&f);
    assert_eq!(c.end(), "");
    assert_eq!(c.said(), "Önce sonra");
}

/// A workflow comes to its end. Nobody knows that of a command, and a server never does.
#[test]
fn of_what_an_answer_left_running_only_what_ends_by_itself_is_waited_for() {
    for (kind, waits) in [("local_bash", false), ("local_workflow", true)] {
        let task = format!(
            r#"{{"type":"system","subtype":"background_tasks_changed","session_id":"$session","tasks":[{{"task_id":"b1","task_type":"{kind}","description":"iş"}}]}}"#
        );
        let f = play(&[&[BEGUN, &task, &text("Başladı"), ASKED, &until("never")]]);
        let mut c = Client::open(&f, SPEAKS);
        c.ask("claude", "");
        assert_eq!(c.end(), "");
        assert_eq!(c.poll(|v| v["beside"].text().to_owned()), "works");
        assert_eq!(c.ends_within(if waits { 7 } else { 15 }), !waits, "{kind}");
    }
}

/// The computer of the window has another network, and connects anew while the answer goes on.
#[test]
fn the_next_connection_follows_the_answer_and_its_message_waits_for_the_end() {
    let f = long();
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    let mut gone = Client::open(&f, SPEAKS);
    gone.finds();
    gone.says(0, "uzun iş");
    gone.hears("Önce");
    // Claude Code writes that down itself.
    log.asks(CHAT, "uzun iş");
    log.says(CHAT, "tool_use", "Bakıyorum.");

    let mut c = Client::open(&f, SPEAKS);
    c.finds();
    assert_eq!(c.reads(r#","follow":true"#), (2, true));
    let told = vec![
        (true, "uzun iş".to_owned()),
        (false, "Bakıyorum.".to_owned()),
    ];
    assert_eq!(c.follows(""), (told, "runs".into(), None));
    c.says(0, "sonraki");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(7) {
        c.until(1, huddlemux_core::takeover::WAITS);
        assert!(!gone.ends_within(1), "the answer is cut off");
    }
    go(&f);
    c.hears("İkinci");
    assert_eq!(c.end(), "");
    assert!(gone.ends_within(15), "it stays without anything to do");
    let wire = fs::read_to_string(f.0.join("wire")).unwrap();
    let times = |text: &str| wire.matches(text).count();
    assert_eq!((times("uzun iş"), times("sonraki")), (1, 1), "{wire}");
}

#[test]
fn a_window_that_promised_nothing_may_be_silent() {
    let f = endless();
    let mut c = Client::open(&f, r#","features":["asks","own-turns-v1"]"#);
    c.ask("claude", "");
    assert!(!c.ends_within(5) && c.answers_still());
}

#[test]
fn a_persistent_answer_goes_on_when_its_window_is_gone_without_a_word() {
    let f = endless();
    let mut c = Client::open(&f, SPEAKS);
    let id = format!("{:032x}", 1);
    c.ask(
        "claude",
        &format!(r#","persistent":true,"delivery_id":"{id}""#),
    );
    assert!(c.answers_still());
    assert!(c.ends_within(15));
    let mut c = Client::open(&f, SPEAKS);
    let run = c.call("runs", "", |v| {
        let run = v["data"]["runs"].items().first();
        run.map(|r| {
            (
                r["delivery_id"].text().to_owned(),
                r["state"].text().to_owned(),
            )
        })
    });
    assert_eq!(run, Some((id.clone(), "running".into())));
    // Nothing of it stays behind after the test.
    let rest = format!(r#","delivery_id":"{id}""#);
    let row = |v: &Value<'_>| Some((v["data"]["key"].number()?, v["data"]["revision"].number()?));
    let (key, revision): (u64, u64) = c.call("attach", &rest, row).unwrap();
    c.key = key;
    c.call("cancel", &format!(r#","revision":{revision}"#), ok);
}
