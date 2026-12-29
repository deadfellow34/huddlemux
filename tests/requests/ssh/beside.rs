//! What still works after an answer whose window is on another computer: sub-agents, and what
//! the assistant says by itself when one of them is done. Nothing of that may end only
//! because the next message comes or because nobody writes for a while.
use super::*;

mod asks;

mod shared;

const HELLO: &str = r#","features":["asks","own-turns-v1"]"#;
pub(super) const BEGUN: &str = r#"{"type":"command_lifecycle","command_uuid":"$message","state":"started","session_id":"$session"},{"init":{"model":"claude-x"}}"#;
pub(super) const ASKED: &str = r#"{"type":"result","subtype":"success","session_id":"$session","result":"-","usage":{},"user_message_uuids":["$message"]}"#;
/// It says that nobody asked for it, so it is no answer to a message that comes just now.
const OWN: &str = r#"{"type":"result","subtype":"success","session_id":"$session","result":"-","usage":{},"origin":{"kind":"task-notification"}}"#;
const INIT: &str = r#"{"init":{"model":"claude-x"}}"#;

pub(super) fn text(text: &str) -> String {
    format!(
        r#"{{"type":"stream_event","session_id":"$session","event":{{"delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
    )
}
fn agent(kind: &str, more: &str) -> String {
    format!(
        r#"{{"type":"system","subtype":"{kind}","session_id":"$session","task_id":"a1","task_type":"local_agent"{more}}}"#
    )
}
pub(super) fn until(file: &str) -> String {
    format!(r#"{{"until":"{file}"}}"#)
}
pub(super) fn play(scenes: &[&[&str]]) -> Fixture {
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
fn an_idle_assistant_ends_after_the_rest_that_the_window_asks_for() {
    // The first program waits for a file that never comes, unless it is ended.
    let answers = |words: &str| [BEGUN.to_owned(), text(words), ASKED.to_owned()];
    let (one, two) = (answers("Bir"), answers("İki"));
    let rows = |rows: &[String; 3]| rows.join(",");
    let f = Fixture::scenes(&format!(
        r#"{{"scenes":[[{}],[{}]]}}"#,
        rows(&one),
        rows(&two)
    ));
    let mut c = Client::open(&f, HELLO);
    c.begins(r#","rest":1"#);
    c.sees(1, |s| !s.active);
    assert_eq!(f.starts(), 1);
    // Its assistant is gone by now, and the next message starts another one.
    thread::sleep(Duration::from_millis(2500));
    c.tells(1, "devam", r#","rest":600"#);
    c.sees(2, |s| !s.active);
    assert_eq!(f.starts(), 2);
}

/// What an agent of the Agent Client Protocol knows of a chat can be all there is.
#[test]
fn an_agent_that_cannot_come_back_is_not_ended_by_a_rest() {
    let says = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"demo","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Tamam"}}}}"#;
    let rest = Duration::from_millis(2500);
    // It opens no chat a second time.
    let f = Fixture::new(&format!("can{{}}\n{says}"));
    let mut c = Client::open(&f, HELLO);
    c.ask("opencode", r#","rest":1"#);
    assert_eq!(c.sees(1, |s| !s.active).text, "Tamam");
    thread::sleep(rest);
    c.tells(1, "devam", r#","rest":1"#);
    assert_eq!(c.sees(2, |s| !s.active).text, "Tamam");
    assert_eq!(f.starts(), 1);

    // An answer that is to go on without the connection does not move the chat to a process
    // that could not open it.
    let f = Fixture::new(&format!("can{{}}\n{says}"));
    let mut c = Client::open(&f, HELLO);
    let alone = |n: u64| format!(r#","rest":1,"persistent":true,"delivery_id":"{n:032x}""#);
    c.ask("opencode", &alone(1));
    assert_eq!(c.sees(1, |s| !s.active).text, "Tamam");
    thread::sleep(rest);
    c.tells(1, "devam", &alone(2));
    assert_eq!(c.sees(2, |s| !s.active).text, "Tamam");
    assert_eq!(f.starts(), 1);

    // This one does, but how the user wants to be answered goes with the first message.
    let f = Fixture::new(&format!("can{{\"loadSession\":true}}\n{says}"));
    let mut c = Client::open(&f, HELLO);
    let new = r#","provider":"opencode""#;
    c.key = c.call("new", new, |v| v["data"]["key"].number().unwrap());
    let own = r#","rest":1,"persona":{"tone":"candid"}"#;
    c.call("load", &format!(r#","revision":0{own}"#), ok);
    c.sees(1, |s| !s.active);
    thread::sleep(rest);
    c.tells(1, "ilk", own);
    assert_eq!(c.sees(2, |s| !s.active).text, "Tamam");
    let wire = fs::read_to_string(f.0.join("wire")).unwrap();
    let prompt = wire.lines().find(|l| l.contains("session/prompt")).unwrap();
    assert!(prompt.contains("Be direct."), "{prompt}");
    assert_eq!(f.starts(), 1);
    // Now it can come back, and does not stay.
    thread::sleep(rest);
    c.tells(2, "devam", own);
    c.sees(3, |s| !s.active);
    assert_eq!(f.starts(), 2);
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

/// Its assistant has ended with it, so there is nobody left who could speak of it.
#[test]
fn what_the_user_has_stopped_does_not_count_as_work_any_more() {
    for more in ["", &number(1)] {
        let f = helper();
        let mut c = Client::open(&f, HELLO);
        c.begins(more);
        assert_eq!(c.sees(1, |s| !s.active).beside, "works");
        // The host has looked at it more than once by then.
        thread::sleep(Duration::from_millis(700));
        c.call("cancel", r#","revision":1"#, ok);
        let start = Instant::now();
        c.sees(1, |s| s.beside.is_empty());
        assert!(start.elapsed() < Duration::from_secs(30), "{more}");
        let restore = r#","action":"restore","item_id":"cp-1""#;
        let why = c.call("checkpoint", restore, |v| v["error"].text().to_owned());
        assert_ne!(why, huddlemux_core::checkpoint::AT_WORK, "{more}");
    }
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
    assert_eq!(f.starts(), 1);
    // Without its helpers a message may start a process of its own. A busy computer comes too
    // late for this one.
    c.tells(3, "üç", &id(3));
    assert_eq!(c.sees(4, |s| !s.active).text, "Üçüncü");
    c.call("receipt", &format!(r#","delivery_id":"{:032x}""#, 1), |v| {
        assert_eq!(v["data"]["state"].text(), "done", "{}", v.encode())
    });
}

/// Answers that outlive the connection would each wait for an assistant of their own.
#[test]
fn a_persistent_run_keeps_its_assistant_for_the_next_message_until_the_chat_is_closed() {
    let f = play(&[
        &[BEGUN, &text("Bir"), ASKED],
        &[BEGUN, &text("İki"), ASKED],
        &[BEGUN, &text("Üç"), ASKED],
    ]);
    let id = |n: u64| format!(r#"{},"rest":600"#, number(n));
    let mut c = Client::open(&f, HELLO);
    c.begins(&id(1));
    assert_eq!(c.sees(1, |s| !s.active).text, "Bir");
    c.tells(1, "iki", &id(2));
    assert_eq!(c.sees(2, |s| !s.active).text, "İki");
    assert_eq!(f.starts(), 1);
    // Its owner looks once more whether anything still works for the answer.
    let start = Instant::now();
    while !c.call("release", r#","revision":2"#, |v| v["data"].exists()) {
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    }
    c.tells(2, "üç", &id(3));
    assert_eq!(c.sees(3, |s| !s.active).text, "Üç");
    assert_eq!(f.starts(), 2);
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

/// A repository with one commit, and Git in it.
pub(super) fn repository(dir: &std::path::Path) -> impl Fn(&[&str]) -> String + use<> {
    let dir = dir.to_owned();
    let git = move |args: &[&str]| {
        let out = Command::new("git").current_dir(&dir).args(args).output();
        let out = out.unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Deniz"]);
    git(&["config", "user.email", "deniz@example.com"]);
    git(&["commit", "-q", "--allow-empty", "-m", "ilk"]);
    git
}
/// Another branch puts other files in the place of those that the assistant works on.
#[test]
fn no_branch_is_opened_or_taken_in_while_an_assistant_works_in_the_project() {
    let f = play(&[&[BEGUN, &text("Başladı"), &until("go"), ASKED]]);
    let dir = f.0.join("proje");
    let git = repository(&dir);
    git(&["branch", "yan"]);
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    c.sees(1, |s| s.text == "Başladı");
    let switch = r#","action":"switch","name":"yan""#;
    for ask in [switch, r#","action":"take","code":"K""#] {
        let why = c.call("branches", ask, |v| v["error"].text().to_owned());
        assert_eq!(why, huddlemux_core::remote::bridge::roads::AT_WORK);
    }
    assert_eq!(git(&["branch", "--show-current"]), "main");
    f.go("go");
    c.sees(1, |s| !s.active);
    c.call("branches", switch, ok);
    assert_eq!(git(&["branch", "--show-current"]), "yan");
}

#[test]
fn a_seventh_chat_at_once_is_told_why_it_has_to_wait() {
    let scene: &[&str] = &[BEGUN, &until("go"), ASKED];
    let f = play(&[scene; 6]);
    let mut c = Client::open(&f, HELLO);
    (0..6).for_each(|_| c.begins(""));
    let new = |v: &Value<'_>| v["data"]["key"].number().unwrap();
    c.key = c.call("new", r#","provider":"claude""#, new);
    let why = c.call("send", r#","revision":0,"text":"yedi""#, |v| {
        v["error"].text().to_owned()
    });
    assert!(why.contains("altı sohbet"), "{why}");
    f.go("go");
}

/// The window ends a connection on which no answer comes, so a slow hook must not hold it.
#[test]
fn a_commit_with_a_slow_hook_goes_on_beside_the_other_requests() {
    let f = play(&[&[]]);
    let dir = f.0.join("proje");
    let git = repository(&dir);
    fs::write(dir.join("a.txt"), "bir").unwrap();
    let hook = dir.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let wait = "n=0; while [ ! -e ../go ]; do sleep 0.1; n=$((n+1)); [ $n = 200 ] && exit 1; done";
    fs::write(&hook, format!("#!/bin/sh\n{wait}\n")).unwrap();
    fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut c = Client::open(&f, HELLO);
    let commit = r#","action":"commit","message":"İki","paths":["a.txt"],"background":true"#;
    let begin = |c: &mut Client| {
        c.call("branches", commit, |v| {
            ok(v);
            let key = v["data"]["check"].text().to_owned();
            assert!(!key.is_empty(), "{}", v.encode());
            format!(r#","check":"{key}""#)
        })
    };
    // Nothing of it stays when it is stopped.
    let check = begin(&mut c);
    c.call("verify_poll", &check, |v| {
        assert!(v["data"]["pending"].yes())
    });
    c.call("verify_stop", &check, ok);
    assert_eq!(git(&["log", "--format=%s"]), "ilk");
    let check = begin(&mut c);
    c.call("branches", r#","action":"list""#, |v| {
        assert_eq!(v["data"]["rows"].items().len(), 1)
    });
    f.go("go");
    let start = Instant::now();
    let words = loop {
        let told = c.call("verify_poll", &check, |v| {
            ok(v);
            let v = &v["data"];
            (!v["pending"].yes()).then(|| v["notice"].text().to_owned())
        });
        if let Some(words) = told {
            break words;
        }
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    };
    assert!(words.starts_with("Commit oluşturuldu"), "{words}");
    assert_eq!(git(&["log", "--format=%s"]), "İki\nilk");
}

/// `gh`, Docker or a database can take as long as they like. The chats of the connection go on.
#[test]
fn a_slow_request_to_github_holds_up_no_chat() {
    let f = play(&[&[BEGUN, &text("Başladı"), &until("never"), ASKED]]);
    let gh = f.0.join("bin/gh");
    let wait = "n=0; while [ ! -e ../go ]; do sleep 0.1; n=$((n+1)); [ $n = 100 ] && exit 1; done";
    let rows = r#"case "$1" in issue) echo '[{"number":7,"title":"Sepet","state":"OPEN","labels":[],"url":""}]';; *) echo '[]';; esac"#;
    fs::write(&gh, format!("#!/bin/sh\n{wait}\n{rows}\n")).unwrap();
    fs::set_permissions(&gh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    c.sees(1, |s| s.text == "Başladı");
    let begin = |c: &mut Client| {
        c.call("github", r#","action":"list","background":true"#, |v| {
            ok(v);
            format!(r#","check":"{}""#, v["data"]["check"].text())
        })
    };
    let (start, first) = (Instant::now(), begin(&mut c));
    // One that nobody waits for any more is no check.
    let other = begin(&mut c);
    c.call("verify_stop", &other, ok);
    c.call("verify_poll", &other, |v| assert!(v["error"].exists()));
    // It only looks, so a window that may not write gets it as well.
    c.call("verify_poll", &first, |v| {
        assert!(v["data"]["pending"].yes(), "{}", v.encode())
    });
    c.call("cancel", r#","revision":1"#, ok);
    c.sees(1, |s| !s.active);
    assert!(start.elapsed() < Duration::from_secs(8), "the stop waited");
    c.call("grant", r#","write":false"#, ok);
    f.go("go");
    let start = Instant::now();
    let title = loop {
        let told = c.call("verify_poll", &first, |v| {
            ok(v);
            let v = &v["data"];
            let title = || v["issues"].items()[0]["title"].text().to_owned();
            (!v["pending"].yes()).then(title)
        });
        if let Some(title) = told {
            break title;
        }
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    };
    assert_eq!(title, "Sepet");
    // An older window waits for the answer itself.
    c.call("github", r#","action":"list""#, |v| {
        assert_eq!(v["data"]["issues"].items().len(), 1, "{}", v.encode())
    });
}
