use super::*;
use crate::{
    connection::Connection,
    digest::{hex, sha256},
    hud::Hud,
    json,
    remote::bridge::chats::tests::Place as Folder,
    stream::Question,
};

const PHONE: &str = "aaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbb";
/// A chat that works, whose turn was begun by a page or by another client.
struct Desk {
    _place: Folder,
    board: Board,
    turn: Arc<Turn>,
    dir: PathBuf,
}
impl Desk {
    fn new(name: &str, approve: bool, page: bool) -> Self {
        let place = Folder::new(name, &["proje"]);
        let dir = place.0.join("proje").canonicalize().unwrap();
        let board = Board::new(dir.clone(), false, true, None).unwrap();
        let board = board.approving(approve);
        let turn = Arc::new(Turn {
            cancel: AtomicBool::new(false),
            output: Mutex::default(),
            at: 0,
            since: Instant::now(),
            question: Some("Testleri çalıştır".into()),
            pictures: 0,
            title: "Testler".into(),
            asks: board.approve && page,
        });
        let chat = Chat::at(Connection::Claude, dir.clone(), None).unwrap();
        let mut slot = Slot::new(chat);
        (slot.revision, slot.turn) = (4, Some(turn.clone()));
        board.state.lock().unwrap().slots.insert(1, slot);
        Self {
            _place: place,
            board,
            turn,
            dir,
        }
    }
    fn sink(&self) -> RemoteSink<'_> {
        let chat = Chat::at(Connection::Claude, self.dir.clone(), None).unwrap();
        RemoteSink {
            turn: &self.turn,
            dir: self.dir.clone(),
            stop: &self.board.stop,
            hud: Hud::new(&chat, &Default::default()),
        }
    }
    fn op(&self, who: &str, op: &str, more: &str) -> Result<String, String> {
        let data = format!(
            r#"{{"page":true,"op":"{op}","key":1,"revision":4,"offset":0,"who":"{who}"{more}}}"#
        );
        self.board.answer(data.as_bytes())
    }
    /// The name of the request for this page, and the text that it draws.
    fn shown(&self, who: &str) -> Option<(String, String)> {
        let page = self.op(who, "poll", "").unwrap();
        let v = json::parse(page.as_bytes()).unwrap();
        let permit = &v["permit"];
        let found = permit.exists() && !permit["id"].text().is_empty();
        found.then(|| {
            (
                permit["id"].text().to_owned(),
                permit["body"].text().to_owned(),
            )
        })
    }
    fn decide(&self, who: &str, (id, body): &(String, String), more: &str) -> Result<(), String> {
        let digest = hex(&sha256(body.as_bytes()));
        let more = format!(r#","permit":"{id}","digest":"{digest}",{more}"#);
        self.op(who, "decide", &more).map(|_| ())
    }
}
fn command(line: &str) -> Ask {
    let detail = format!(r#"{{"command":{}}}"#, quote(line));
    Ask {
        session: Some("Aynı komut sorulmaz.".into()),
        ..Ask::new("Bash", &detail)
    }
}
const YES: &str = r#""allow":true"#;

#[test]
fn without_the_flag_and_for_other_clients_a_request_is_refused_as_before() {
    for (n, (approve, page)) in [(false, true), (true, false)].into_iter().enumerate() {
        let desk = Desk::new(&format!("permits-off-{n}"), approve, page);
        let mut sink = desk.sink();
        assert!(!sink.questions());
        assert_eq!(sink.request(6, &command("ls")), Some(Answer::Deny));
        assert_eq!(sink.ask(&command("ls"), &mut || true), Answer::Deny);
        let reply = desk.op(PHONE, "poll", "").unwrap();
        assert!(reply.contains(DENIED.trim()) && !reply.contains("\"permit\""));
        let made_up = ("0".repeat(32), "{}".to_owned());
        assert!(desk.decide(PHONE, &made_up, YES).is_err());
        assert!(desk.board.told.lock().unwrap().is_empty());
    }
    // Somebody who may only read cannot allow anything, whatever was asked for.
    let place = Folder::new("permits-read", &["proje"]);
    let board = Board::new(place.0.join("proje"), false, false, None).unwrap();
    assert!(!board.approving(true).approve);
}

#[test]
fn an_answer_counts_once_and_is_told_in_the_chat_and_at_the_terminal() {
    let desk = Desk::new("permits-once", true, true);
    let mut sink = desk.sink();
    assert!(sink.questions());
    assert_eq!(sink.request(6, &command("npm test")), None);
    assert_eq!(sink.decision(), None, "it waits");
    let shown = desk.shown(PHONE).unwrap();
    let body = json::parse(shown.1.as_bytes()).unwrap();
    assert!(body["detail"].text().contains("npm test") && !body["session"].exists());
    assert_eq!(body["chat"].text(), "Testler");
    // The text goes over the line once.
    let known = format!(r#","shown":"{}""#, shown.0);
    let again = desk.op(PHONE, "poll", &known).unwrap();
    assert!(again.contains(&shown.0) && !again.contains("npm test"));
    desk.decide(PHONE, &shown, YES).unwrap();
    assert!(desk.decide(PHONE, &shown, YES).is_err(), "sent again");
    assert_eq!(sink.decision(), Some((6, Answer::Allow)));
    assert_eq!(sink.decision(), None);
    let page = desk.op(PHONE, "poll", "").unwrap();
    assert!(page.contains("Telefondan izin verildi: npm test"), "{page}");
    let told = desk.board.told.lock().unwrap().clone();
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("npm test") && told[0].contains("Testler"));
    // The same command again is another request.
    assert_eq!(sink.request(7, &command("npm test")), None);
    assert!(desk.decide(PHONE, &shown, YES).is_err());
    assert_eq!(sink.decision(), None);
}

#[test]
fn forged_and_late_answers_and_those_of_another_page_are_refused() {
    let desk = Desk::new("permits-forged", true, true);
    let mut sink = desk.sink();
    assert_eq!(sink.request(6, &command("rm -rf build")), None);
    let shown = desk.shown(PHONE).unwrap();
    let other = desk.shown(OTHER).unwrap();
    assert_ne!(shown.0, other.0);
    let read = r#""allow":true,"read":true"#;
    assert!(desk.decide(OTHER, &shown, read).is_err(), "another page");
    assert!(desk.decide("kisa", &shown, read).is_err(), "no name");
    let lied = (shown.0.clone(), shown.1.replace("rm -rf build", "ls"));
    assert!(desk.decide(PHONE, &lied, read).is_err(), "another text");
    assert!(desk.decide(PHONE, &shown, YES).is_err(), "not read");
    let always = r#""decision":"session","read":true"#;
    assert!(desk.decide(PHONE, &shown, always).is_err());
    let stale = r#""allow":true,"read":true,"revision":3"#;
    let digest = hex(&sha256(shown.1.as_bytes()));
    let old = format!(
        r#"{{"page":true,"op":"decide","key":1,"who":"{PHONE}","permit":"{}","digest":"{digest}",{stale}}}"#,
        shown.0
    );
    assert!(desk.board.answer(old.as_bytes()).is_err(), "another turn");
    assert_eq!(sink.decision(), None);
    // It was shown long ago: the page gets it under a new name.
    {
        let mut p = desk.turn.output.lock().unwrap();
        p.permits[0].offer.age(crate::remote::permit::GOOD)
    }
    assert!(desk.decide(PHONE, &shown, read).is_err(), "too late");
    let fresh = desk.shown(PHONE).unwrap();
    assert!(fresh.0 != shown.0 && fresh.1 == shown.1);
    desk.turn.cancel.store(true, Ordering::Release);
    assert!(desk.decide(PHONE, &fresh, read).is_err(), "stopped");
    desk.turn.cancel.store(false, Ordering::Release);
    desk.decide(PHONE, &fresh, read).unwrap();
    assert_eq!(sink.decision(), Some((6, Answer::Allow)));
}

#[test]
fn a_request_that_nobody_answers_ends_as_a_no() {
    let desk = Desk::new("permits-end", true, true);
    let mut sink = desk.sink();
    assert_eq!(sink.request(6, &command("npm test")), None);
    let shown = desk.shown(PHONE).unwrap();
    desk.turn.output.lock().unwrap().permits[0].until = Instant::now();
    assert!(desk.shown(PHONE).is_none());
    assert!(desk.decide(PHONE, &shown, YES).is_err());
    assert_eq!(sink.decision(), Some((6, Answer::Deny)));
    // The assistant does not wait for it any more.
    assert_eq!(sink.request(7, &command("npm test")), None);
    let shown = desk.shown(PHONE).unwrap();
    sink.withdraw(7);
    assert!(desk.decide(PHONE, &shown, YES).is_err());
    assert_eq!(sink.decision(), None);
}

#[test]
fn a_question_gets_own_words_and_the_notes_tell_only_its_kind() {
    let desk = Desk::new("permits-ask", true, true);
    let question = Question {
        free: true,
        ..Question::new("a", "", "GİZLİ mi olsun?")
    };
    let mut sink = desk.sink();
    let ask = Ask::with_questions("Soru", vec![question]);
    assert_eq!(sink.request(6, &ask), None);
    let stands = desk.op(PHONE, "stands", "").unwrap();
    assert!(
        stands.contains(r#""stands":[[1,"4.6","Sana soruyor"]]"#),
        "{stands}"
    );
    assert!(!stands.contains("GİZLİ"));
    let shown = desk.shown(PHONE).unwrap();
    desk.decide(PHONE, &shown, r#""answers":[["Evet, gizli olsun"]]"#)
        .unwrap();
    let row = vec![vec!["Evet, gizli olsun".to_owned()]];
    assert_eq!(sink.decision(), Some((6, Answer::Choices(row))));
    desk.turn.output.lock().unwrap().done = true;
    let stands = desk.op(PHONE, "stands", "").unwrap();
    assert!(stands.contains(r#"[1,"4.end","Yanıt hazır"]"#), "{stands}");
}

#[test]
fn the_note_says_that_there_was_more_and_hides_a_password() {
    let note = |line: &str| about(&command(line));
    assert_eq!(note("npm test"), "npm test");
    assert_eq!(note("# testler\nrm -rf x"), "# testler …");
    assert_eq!(note("  \n npm test\n"), "npm test");
    let key = format!("ghp_{}", "a1B2".repeat(9));
    assert!(!note(&format!("export T={key}")).contains(&key));
    assert!(note(&"a".repeat(900)).ends_with(" …"));
    // An assistant of ACP packs the command once more.
    let packed = Ask::new(
        "execute",
        r#"{"title":"x","rawInput":{"command":"make all"}}"#,
    );
    assert_eq!(about(&packed), "make all");
}

#[test]
fn a_failure_is_told_without_the_keys_in_its_words() {
    let desk = Desk::new("faults", true, true);
    let key = format!("sk-ant-api03-{}", "a1B2".repeat(9));
    let mut p = desk.turn.output.lock().unwrap();
    p.fails(&format!(
        "401 invalid x-api-key: {key}\nhttps://u:{key}@a.example/v1?k={key}"
    ));
    assert!(
        p.failed && p.notice.starts_with("401 invalid"),
        "{}",
        p.notice
    );
    assert!(!p.notice.contains("a1B2") && p.notice.contains("a.example"));
}

#[test]
fn a_place_outside_of_the_project_is_told() {
    let project = std::env::temp_dir().join("proje");
    let at = |key: &str, place: &Path| {
        let detail = format!(r#"{{"{key}":{}}}"#, quote(&place.to_string_lossy()));
        outside(&Ask::new("Bash", &detail), &project)
    };
    assert_eq!(at("cwd", &project), Some(false));
    assert_eq!(at("file_path", &project.join("src/a.rs")), Some(false));
    assert_eq!(at("path", Path::new("src/a.rs")), Some(false));
    for out in [
        std::env::temp_dir().join("proje-2"),
        project.join("../baska"),
        "../baska".into(),
    ] {
        assert_eq!(at("cwd", &out), Some(true), "{out:?}");
    }
    assert_eq!(at("command", &project), None);
}

/// How the chat was told to stand while this went on beside its answer, and for how long.
#[cfg(unix)]
fn stood(name: &str, helper: bool, script: &[&str]) -> Vec<(String, Duration)> {
    let desk = Desk::new(name, true, true);
    let mut sink = desk.sink();
    if helper {
        let line = r#"{"type":"system","subtype":"task_started","session_id":"d","task_id":"a1","task_type":"local_agent"}"#;
        let v = json::parse(line.as_bytes()).unwrap();
        sink.hud.progress.agents.claude(&v)
    }
    let start = Instant::now();
    let script = crate::subscription::scripted(crate::model::Provider::Claude, &script.join("; "));
    let mut engine = Engine::with(script);
    let (_next, rx) = crate::remote::bridge::line::line();
    thread::scope(|scope| {
        let looks = scope.spawn(|| {
            // The answer ends with the first look, as `worker` tells it.
            let mut seen: Vec<(String, Duration)> = Vec::new();
            while start.elapsed() < Duration::from_secs(4) {
                let now = desk.op(PHONE, "stands", "").unwrap_or_else(|e| e);
                let kind = if now.contains("Yanıt hazır") {
                    "ready"
                } else {
                    ""
                };
                if seen.last().is_none_or(|(last, _)| last != kind) {
                    seen.push((kind.into(), start.elapsed()))
                }
                thread::sleep(Duration::from_millis(20))
            }
            desk.board.stop.store(true, Ordering::Release);
            seen
        });
        desk.turn.ends(&engine, &sink.hud);
        assert!(between(&rx, &mut engine, &mut sink).is_none());
        looks.join().unwrap()
    })
}

#[cfg(unix)]
#[test]
fn an_answer_is_ready_when_its_helpers_are_done_and_the_assistant_has_spoken_of_them() {
    let over = r#"echo '{"type":"system","subtype":"task_notification","session_id":"d","task_id":"a1","task_type":"local_agent","status":"completed"}'"#;
    let words = r#"echo '{"type":"assistant","session_id":"d","message":{"content":[{"type":"text","text":"Hepsi geçti"}]}}'"#;
    let ends = r#"echo '{"type":"result","subtype":"success","session_id":"d"}'"#;
    let pause = "sleep 0.5";
    let script = [pause, over, pause, words, pause, ends, "exec sleep 60"];
    let seen = stood("permits-helper", true, &script);
    let kinds: Vec<_> = seen.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(kinds, ["", "ready"], "{seen:?}");
    assert!(seen[1].1 >= Duration::from_millis(1500), "{seen:?}");
}

#[cfg(unix)]
#[test]
fn a_command_that_was_left_running_does_not_hold_the_answer_back() {
    let lives = r#"echo '{"type":"system","subtype":"background_tasks_changed","session_id":"d","tasks":[{"task_id":"b1","task_type":"local_bash","description":"npm run dev"}]}'"#;
    let seen = stood("permits-server", false, &[lives, "exec sleep 60"]);
    let last = seen.last().map(|(kind, _)| kind.as_str());
    assert!(last == Some("ready") && seen.len() <= 2, "{seen:?}");
    assert!(seen.last().unwrap().1 < Duration::from_secs(1), "{seen:?}");
}

/// A phone chat rests and its assistant ends, which takes half a second. A message that comes
/// in that moment was taken, so it has to be answered.
#[cfg(unix)]
#[test]
fn a_message_that_comes_while_the_assistant_ends_is_not_lost() {
    let desk = Desk::new("permits-late", true, true);
    let marker = desk.dir.join("ends");
    let script = format!("cat > /dev/null; : > '{}'; exec sleep 60", marker.display());
    let create = move || {
        let claude = crate::model::Provider::Claude;
        Engine::with(crate::subscription::scripted(claude, &script))
    };
    let job = |turn: &Arc<Turn>| Job {
        turn: turn.clone(),
        task: Task::Send("Devam et".into(), None),
        picked: None,
        capacity: None,
        window: None,
    };
    let late = Desk::new("permits-late-next", true, true);
    let (first, second) = (desk.turn.clone(), late.turn.clone());
    // Every answer and every rest is over at once.
    let stop = Arc::new(AtomicBool::new(true));
    let chat = Chat::at(Connection::Claude, desk.dir.clone(), None).unwrap();
    let (tx, rx) = crate::remote::bridge::line::line();
    let (begun, base) = (job(&first), desk.dir.clone());
    let handle = thread::spawn(move || worker(chat, base, begun, rx, stop, create));
    let since = Instant::now();
    while !marker.exists() && since.elapsed() < Duration::from_secs(10) {
        thread::sleep(Duration::from_millis(5))
    }
    assert!(!first.running() && !handle.is_finished());
    assert!(tx.hand(job(&second)).is_ok());
    handle.join().unwrap();
    // A job that nobody takes says "Yanıt yarıda kaldı".
    let notice = second.output.lock().unwrap().notice.clone();
    assert!(notice.starts_with("Durduruldu"), "never begun: {notice}");
    assert!(tx.hand(job(&second)).is_err(), "nobody reads any more");
}
