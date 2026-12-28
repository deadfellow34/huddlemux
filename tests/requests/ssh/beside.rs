//! What still works after an answer whose window is on another computer: sub-agents, and what
//! the assistant says by itself when one of them is done. Nothing of that may end only
//! because the next message comes or because nobody writes for a while.
use super::*;

const HELLO: &str = r#","features":["asks","own-turns-v1"]"#;
const BEGUN: &str = r#"{"type":"command_lifecycle","command_uuid":"$message","state":"started","session_id":"$session"},{"init":{"model":"claude-x"}}"#;
const ASKED: &str = r#"{"type":"result","subtype":"success","session_id":"$session","result":"-","usage":{},"user_message_uuids":["$message"]}"#;
/// It says that nobody asked for it, so it is no answer to a message that comes just now.
const OWN: &str = r#"{"type":"result","subtype":"success","session_id":"$session","result":"-","usage":{},"origin":{"kind":"task-notification"}}"#;
const INIT: &str = r#"{"init":{"model":"claude-x"}}"#;

fn text(text: &str) -> String {
    format!(
        r#"{{"type":"stream_event","session_id":"$session","event":{{"delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
    )
}
fn agent(kind: &str, more: &str) -> String {
    format!(
        r#"{{"type":"system","subtype":"{kind}","session_id":"$session","task_id":"a1","task_type":"local_agent"{more}}}"#
    )
}
fn until(file: &str) -> String {
    format!(r#"{{"until":"{file}"}}"#)
}
fn play(scenes: &[&[&str]]) -> Fixture {
    let scenes: Vec<_> = scenes.iter().map(|rows| rows.join(",")).collect();
    Fixture::scenes(&format!(r#"{{"scenes":[[{}]]}}"#, scenes.join("],[")))
}
/// What a window knows after one poll.
#[derive(Debug, PartialEq)]
struct Seen {
    active: bool,
    beside: String,
    text: String,
    agents: Vec<String>,
}
impl Fixture {
    fn go(&self, file: &str) {
        fs::write(self.0.join(file), "").unwrap()
    }
    /// How often the assistant was started.
    fn starts(&self) -> usize {
        let argv = fs::read_to_string(self.0.join("argv")).unwrap();
        argv.lines().count()
    }
}
impl Client {
    fn tells(&mut self, revision: u64, text: &str, more: &str) {
        let rest = format!(r#","revision":{revision},"text":"{text}"{more}"#);
        self.call("send", &rest, |v| {
            ok(v);
            assert_eq!(v["data"]["revision"].number(), Some(revision + 1));
        })
    }
    fn look(&mut self, revision: u64) -> Seen {
        let rest = format!(r#","revision":{revision},"offset":0"#);
        self.call("poll", &rest, |v| {
            ok(v);
            let v = &v["data"];
            let agents = v["agents"].items().iter();
            Seen {
                active: v["reply"]["active"].yes(),
                beside: v["beside"].text().to_owned(),
                text: v["reply"]["delta"].text().to_owned(),
                agents: agents.map(|a| a["status"].text().to_owned()).collect(),
            }
        })
    }
    fn sees(&mut self, revision: u64, done: impl Fn(&Seen) -> bool) -> Seen {
        let start = Instant::now();
        loop {
            let seen = self.look(revision);
            if done(&seen) {
                return seen;
            }
            assert!(start.elapsed() < LIMIT, "{seen:?}");
            thread::sleep(Duration::from_millis(20))
        }
    }
    fn listen(&mut self, revision: u64) -> Option<u64> {
        self.call("listen", &format!(r#","revision":{revision}"#), |v| {
            v["data"]["revision"].number()
        })
    }
    /// A new chat of Claude Code, and the first message in it.
    fn begins(&mut self, more: &str) {
        self.ask("claude", more);
    }
}
fn seen(beside: &str, text: &str, agent: &str) -> Seen {
    Seen {
        active: false,
        beside: beside.into(),
        text: text.into(),
        agents: vec![agent.into()],
    }
}

/// Two messages, an agent that the first one starts and the second one does not end, and what
/// the assistant says of it.
fn helper() -> Fixture {
    play(&[
        &[
            BEGUN,
            &agent("task_started", ""),
            &text("Başladı"),
            ASKED,
            &until("never"),
        ],
        &[],
    ])
}

#[test]
fn a_sub_agent_goes_on_beside_the_next_message_and_its_assistant_is_heard() {
    let done = agent("task_notification", r#","status":"completed""#);
    let f = play(&[
        &[BEGUN, &agent("task_started", ""), &text("Başladı"), ASKED],
        &[
            BEGUN,
            &text("İkinci"),
            ASKED,
            &until("go"),
            &done,
            INIT,
            &text("Ajan "),
            &until("on"),
            &text("bitti"),
            OWN,
        ],
        &[BEGUN, &text("Üçüncü"), ASKED],
    ]);
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    let first = c.sees(1, |s| !s.active);
    assert_eq!(first, seen("works", "Başladı", "Çalışıyor"));
    // The log would tell the same a second time.
    c.call("follow", r#","revision":1,"behind":true"#, |v| {
        ok(v);
        assert_eq!(v["data"]["beside"].text(), "works", "{}", v.encode());
        // It asks for what comes after its own turn, and that is not over.
        assert!(v["data"]["pending"].yes(), "{}", v.encode());
    });
    assert_eq!(c.listen(1), None, "nothing to hear yet");

    c.tells(1, "iki", "");
    let second = c.sees(2, |s| !s.active);
    assert_eq!(second, seen("works", "İkinci", "Çalışıyor"));
    f.go("go");
    let speaks = c.sees(2, |s| s.beside == "speaks");
    assert_eq!(speaks, seen("speaks", "İkinci", "Tamamlandı"));
    assert_eq!(c.listen(1), None, "an older revision");
    assert_eq!(c.listen(2), Some(3));
    let half = c.sees(3, |s| s.text == "Ajan ");
    assert!(half.active && half.beside.is_empty());
    f.go("on");
    let own = c.sees(3, |s| !s.active);
    assert_eq!((&*own.text, &*own.agents[0]), ("Ajan bitti", "Tamamlandı"));

    c.tells(3, "üç", "");
    let third = c.sees(4, |s| !s.active);
    assert_eq!((&*third.text, third.agents.len()), ("Üçüncü", 0));
    assert_eq!(f.starts(), 1);
}

#[test]
fn an_older_window_does_not_keep_the_assistant_waiting() {
    let asks = r#"{"type":"control_request","request_id":"9","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"u1","input":{"command":"ls"}}}"#;
    let f = play(&[
        &[
            BEGUN,
            &agent("task_started", ""),
            ASKED,
            &until("go"),
            &agent("task_notification", r#","status":"completed""#),
            INIT,
            &text("Kendi kendine"),
            // Nobody is there to say yes.
            asks,
            r#"{"wait":"control_response"}"#,
            OWN,
        ],
        &[BEGUN, &text("Yeni"), ASKED],
    ]);
    let mut c = Client::open(&f, r#","features":["asks"]"#);
    c.begins("");
    assert_eq!(c.sees(1, |s| !s.active).agents, ["Çalışıyor"]);
    f.go("go");
    let start = Instant::now();
    while !f.0.join("played").exists() {
        assert!(start.elapsed() < LIMIT, "nobody has read it");
        assert_ne!(c.look(1).beside, "speaks");
        thread::sleep(Duration::from_millis(20))
    }
    c.tells(1, "iki", "");
    assert_eq!(c.sees(2, |s| !s.active).text, "Yeni");
    assert_eq!(f.starts(), 1);
}

#[test]
fn the_user_can_end_what_works_beside_the_chat() {
    let f = helper();
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    assert_eq!(c.sees(1, |s| !s.active).beside, "works");
    c.call("cancel", r#","revision":1"#, ok);
    let ended = c.sees(1, |s| s.beside.is_empty());
    assert_eq!(ended.agents, ["Durduruldu"]);
}

#[test]
fn one_agent_is_ended_and_the_others_go_on() {
    let second = agent("task_started", "").replace("a1", "a2");
    let stopped = agent("task_notification", r#","status":"stopped""#);
    let f = play(&[&[
        BEGUN,
        &agent("task_started", ""),
        &second,
        ASKED,
        r#"{"wait":"stop_task"}"#,
        &stopped,
        &until("never"),
    ]]);
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    assert_eq!(c.sees(1, |s| !s.active).beside, "works");
    c.call("end-agent", r#","revision":1,"agent":9"#, |v| {
        assert!(v["error"].exists())
    });
    c.call("end-agent", r#","revision":1,"agent":1"#, ok);
    let ended = c.sees(1, |s| s.agents[0] != "Çalışıyor");
    assert_eq!(ended.agents, ["Durduruldu", "Çalışıyor"]);
    assert_eq!(ended.beside, "works");
    let wire = fs::read_to_string(f.0.join("wire")).unwrap();
    let stop = wire.lines().find(|l| l.contains("stop_task")).unwrap();
    assert!(stop.contains(r#""a1""#), "{stop}");
}

#[test]
fn a_setting_never_ends_an_agent_over_ssh() {
    let f = helper();
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    assert_eq!(c.sees(1, |s| !s.active).beside, "works");
    c.tells(1, "iki", r#","subagent_limit":7"#);
    let start = Instant::now();
    loop {
        let (active, notice, refused, agent) = c.call("poll", r#","revision":2,"offset":0"#, |v| {
            let v = &v["data"];
            (
                v["reply"]["active"].yes(),
                v["reply"]["notice"].text().to_owned(),
                v["refused"].yes(),
                // The next turn may not have been told of it yet.
                v["agents"]
                    .items()
                    .first()
                    .map(|a| a["status"].text().to_owned()),
            )
        });
        if !active {
            assert!(refused && notice.contains("alt ajan"), "{notice}");
            assert_eq!((agent.as_deref(), f.starts()), (Some("Çalışıyor"), 1));
            break;
        }
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    }
}

#[test]
fn a_persistent_run_takes_the_next_message_while_its_agent_works() {
    let done = agent("task_notification", r#","status":"completed""#);
    let f = play(&[
        &[BEGUN, &agent("task_started", ""), &text("Başladı"), ASKED],
        &[
            BEGUN,
            &text("İkinci"),
            ASKED,
            &until("go"),
            &done,
            INIT,
            &text("Ajan bitti"),
            OWN,
        ],
        &[BEGUN, &text("Üçüncü"), ASKED],
    ]);
    let id = |n: u64| format!(r#","persistent":true,"delivery_id":"{n:032x}""#);
    let mut c = Client::open(&f, HELLO);
    c.begins(&id(1));
    let first = c.sees(1, |s| !s.active && s.agents == ["Çalışıyor"]);
    assert_eq!(first, seen("works", "Başladı", "Çalışıyor"));
    c.tells(1, "iki", &id(2));
    let second = c.sees(2, |s| !s.active);
    assert_eq!(second, seen("works", "İkinci", "Çalışıyor"));
    f.go("go");
    c.sees(2, |s| s.beside == "speaks");
    assert_eq!(c.listen(2), Some(3));
    let own = c.sees(3, |s| !s.active);
    assert_eq!((&*own.text, &*own.agents[0]), ("Ajan bitti", "Tamamlandı"));
    // Without its helpers a message may start a process of its own, but this one still rests.
    c.tells(3, "üç", &id(3));
    assert_eq!(c.sees(4, |s| !s.active).text, "Üçüncü");
    assert_eq!(f.starts(), 1);
    c.call("receipt", &format!(r#","delivery_id":"{:032x}""#, 1), |v| {
        assert_eq!(v["data"]["state"].text(), "done", "{}", v.encode())
    });
}

fn number(n: u64) -> String {
    format!(r#","persistent":true,"delivery_id":"{n:032x}""#)
}
/// The run of another connection writes its answer. A message would wait there for all that
/// goes on beside it.
#[test]
fn an_answer_for_another_connection_takes_no_message_and_holds_a_restore_up() {
    use follow::{CHAT, Terminal};
    let f = play(&[
        &[
            BEGUN,
            &text("Başladı"),
            &until("go"),
            ASKED,
            &until("never"),
        ],
        &[BEGUN, &text("İkinci"), ASKED, &until("never")],
    ]);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    let mut c = Client::open(&f, HELLO);
    c.finds();
    c.tells(0, "bir", &number(1));
    c.sees(1, |s| s.text == "Başladı");
    drop(c);
    let mut c = Client::open(&f, HELLO);
    c.finds();
    let rest = format!(r#","revision":0,"text":"iki"{}"#, number(2));
    let why = c.call("send", &rest, |v| v["error"].text().to_owned());
    assert_eq!(why, "Oturum kullanımda.");
    // A folder in it is a project of its own, but has the same files.
    let inner = f.0.join("proje/a");
    fs::create_dir_all(&inner).unwrap();
    let ortak = env!("CARGO_BIN_EXE_huddlemux");
    let allow = f
        .command(ortak)
        .current_dir(&inner)
        .args(["remote", "allow"])
        .output();
    assert!(allow.unwrap().status.success());
    let whole = std::mem::take(&mut c.project);
    drop(c);
    // The one that was opened last comes first.
    let mut c = Client::open(&f, HELLO);
    assert_ne!(c.project, whole);
    let restore = r#","action":"restore","item_id":"cp-1""#;
    let why = c.call("checkpoint", restore, |v| v["error"].text().to_owned());
    assert_eq!(why, huddlemux_core::checkpoint::AT_WORK);
    f.go("go");
}

#[test]
fn after_a_reconnect_the_next_message_reaches_the_run_that_still_works() {
    use follow::{CHAT, Terminal};
    let f = play(&[
        &[BEGUN, &agent("task_started", ""), &text("Başladı"), ASKED],
        &[BEGUN, &text("İkinci"), ASKED, &until("never")],
    ]);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    let mut c = Client::open(&f, HELLO);
    c.finds();
    c.tells(0, "bir", &number(1));
    c.sees(1, |s| !s.active && s.agents == ["Çalışıyor"]);
    drop(c);
    // The connection was lost, and the new one knows nothing of that run.
    let mut c = Client::open(&f, HELLO);
    c.finds();
    c.call(
        "checkpoint",
        r#","action":"restore","item_id":"cp-1""#,
        |v| {
            let why = v["error"].text();
            assert_eq!(why, huddlemux_core::checkpoint::AT_WORK);
        },
    );
    c.tells(0, "iki", &number(2));
    let second = c.sees(1, |s| !s.active);
    assert_eq!(second, seen("works", "İkinci", "Çalışıyor"));
    assert_eq!(f.starts(), 1);
}
