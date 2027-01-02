use super::*;
use crate::{
    agents::Status, chat::Chat, connection::Connection, json, model::Provider,
    subscription::scripted,
};

const LIMIT: Duration = Duration::from_secs(30);
const SHORT: Limits = Limits {
    rest: Duration::from_millis(120),
    wakes: Duration::from_millis(120),
    heard: Duration::from_millis(120),
    silent: LIMIT,
};
const WORDS: &str = r#"{"type":"assistant","session_id":"d","message":{"content":[{"type":"text","text":"Bitti"}]}}"#;
const ENDS: &str = r#"{"type":"result","subtype":"success","session_id":"d"}"#;

fn agent(kind: &str, more: &str) -> String {
    format!(
        r#"{{"type":"system","subtype":"{kind}","session_id":"d","task_id":"a1","task_type":"local_agent"{more}}}"#
    )
}
fn says(line: &str) -> String {
    format!("echo '{line}'")
}
/// The answer is there, and a program that goes on as in the script. `works` when a
/// sub-agent does.
struct Stage {
    engine: Engine,
    hud: Hud,
    rest: Between,
}
impl Stage {
    fn new(limits: Limits, works: bool, script: &[String]) -> Self {
        let chat = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        let mut hud = Hud::new(&chat, &Default::default());
        if works {
            let line = agent("task_started", "");
            let v = json::parse(line.as_bytes()).unwrap();
            hud.progress.agents.claude(&v)
        }
        Self {
            engine: Engine::with(scripted(Provider::Claude, &script.join("; "))),
            hud,
            rest: Between::new(limits),
        }
    }
    fn look(&mut self) -> Beside {
        self.rest.look(&mut self.engine, &mut self.hud);
        self.rest.beside
    }
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        loop {
            self.look();
            if done(self) {
                return;
            }
            assert!(start.elapsed() < LIMIT, "{what}");
            std::thread::sleep(Duration::from_millis(5))
        }
    }
    fn agent(&self) -> Status {
        self.hud.progress.agents.rows[0].status
    }
}

#[test]
fn a_sub_agent_keeps_its_assistant_for_as_long_as_it_works() {
    let over = agent("task_notification", r#","status":"completed""#);
    let script = ["sleep 1".into(), says(&over), "exec sleep 60".into()];
    let mut stage = Stage::new(SHORT, true, &script);
    let start = Instant::now();
    // Far longer than a chat rests without it.
    while start.elapsed() < Duration::from_millis(600) {
        assert_eq!(stage.look(), Beside::Works);
        assert!(!stage.rest.over());
    }
    stage.until("agent", |stage| stage.agent() == Status::Complete);
    // The assistant may be about to speak of it.
    assert_eq!(stage.look(), Beside::Works);
    assert!(!stage.rest.over());
    stage.until("rest", |stage| stage.rest.beside == Beside::Nothing);
    stage.until("over", |stage| stage.rest.over());
}

/// This one is told apart from an agent that ends by itself: its assistant is gone as well.
#[test]
fn nobody_waits_for_words_about_what_the_user_has_stopped() {
    let limits = Limits {
        wakes: LIMIT,
        ..SHORT
    };
    let mut stage = Stage::new(limits, true, &["exec sleep 60".into()]);
    assert_eq!(stage.look(), Beside::Works);
    stage.rest.stop(&mut stage.engine, &mut stage.hud);
    assert_eq!(stage.agent(), Status::Stopped);
    assert_eq!(stage.look(), Beside::Nothing);
    stage.until("over", |stage| stage.rest.over());
}

#[test]
fn a_chat_in_which_nothing_works_only_rests() {
    let mut stage = Stage::new(SHORT, false, &["exec sleep 60".into()]);
    assert_eq!(stage.look(), Beside::Nothing);
    assert!(!stage.rest.over());
    stage.until("over", |stage| {
        assert_eq!(stage.rest.beside, Beside::Nothing);
        stage.rest.over()
    });
}

#[test]
fn what_the_assistant_says_by_itself_waits_for_a_listener_but_not_for_ever() {
    let script = [
        says(WORDS),
        "sleep 0.4".into(),
        says(ENDS),
        "exec sleep 60".into(),
    ];
    let mut stage = Stage::new(SHORT, false, &script);
    stage.until("words", |stage| stage.rest.beside == Beside::Speaks);
    assert!(stage.engine.speaks() && !stage.rest.over());
    // Nobody has come. It goes on, and its end is seen.
    stage.until("unheard", |stage| stage.rest.beside == Beside::Works);
    assert!(!stage.engine.speaks() && !stage.rest.over());
    let crew = Default::default();
    stage.until("end", |stage| !stage.engine.works(&crew));
    stage.until("over", |stage| stage.rest.over());

    // Whoever never listens is not waited for at all.
    let mut stage = Stage::new(SHORT.deaf(), false, &script);
    let crew = Default::default();
    stage.until("deaf", |stage| {
        assert_ne!(stage.rest.beside, Beside::Speaks);
        stage.engine.works(&crew)
    });
    stage.until("over", |stage| stage.rest.over());
}

#[test]
fn a_permission_that_a_sub_agent_asks_for_waits_for_a_listener() {
    let ask = r#"{"type":"control_request","request_id":"r","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"u","agent_id":"a1","input":{"command":"touch a"}}}"#;
    // The program says what it was answered as a name of its sub-agent.
    let told = agent("task_progress", r#","description":"cevap geldi""#);
    let script = [
        says(ask),
        "read -r answer".into(),
        says(&told),
        "exec sleep 60".into(),
    ];
    let mut stage = Stage::new(SHORT, true, &script);
    stage.until("card", |stage| stage.rest.beside == Beside::Speaks);
    assert!(stage.engine.speaks() && !stage.rest.over());

    // A window that cannot listen gets no card. The sub-agent gets a no and works on.
    let mut stage = Stage::new(SHORT.deaf(), true, &script);
    stage.until("no", |stage| {
        assert!(!stage.rest.over() && stage.rest.beside != Beside::Speaks);
        format!("{:?}", stage.hud.progress.agents.rows).contains("cevap geldi")
    });
    assert_eq!(stage.agent(), Status::Running);
}

#[test]
fn an_agent_that_gives_no_sign_of_life_is_given_up_in_the_end() {
    let limits = Limits {
        silent: Duration::from_millis(200),
        ..SHORT
    };
    let mut stage = Stage::new(limits, true, &["exec sleep 60".into()]);
    assert_eq!(stage.look(), Beside::Works);
    stage.until("silent", |stage| stage.agent() == Status::Lost);
    stage.until("over", |stage| stage.rest.over());
}

#[test]
fn agents_of_an_assistant_that_is_gone_are_lost() {
    let mut stage = Stage::new(SHORT, true, &["exit".into()]);
    stage.until("gone", |stage| stage.agent() == Status::Lost);
    stage.until("over", |stage| stage.rest.over());
}

#[test]
fn a_command_that_was_left_running_counts_as_well() {
    let lives = |tasks: &str| {
        says(&format!(
            r#"{{"type":"system","subtype":"background_tasks_changed","session_id":"d","tasks":[{tasks}]}}"#
        ))
    };
    let task = r#"{"task_id":"b1","task_type":"local_bash","description":"npm test"}"#;
    let script = [
        lives(task),
        "sleep 0.5".into(),
        lives(""),
        "exec sleep 60".into(),
    ];
    let mut stage = Stage::new(SHORT, false, &script);
    stage.until("begins", |stage| stage.rest.beside == Beside::Works);
    assert!(!stage.rest.unfinished(), "it may be a server");
    stage.until("ends", |stage| stage.engine.chores().is_empty());
    assert_eq!(stage.look(), Beside::Works);
    stage.until("over", |stage| stage.rest.over());
}

#[test]
fn a_wake_up_that_the_assistant_has_planned_keeps_it_until_then() {
    let _zone = crate::time::pin(|_| 0);
    let begins = std::time::SystemTime::now();
    let begins = begins.duration_since(std::time::UNIX_EPOCH).unwrap();
    let at = begins.as_millis() + 2000;
    let asks = r#"{"type":"assistant","session_id":"d","message":{"content":[{"type":"tool_use","id":"t1","name":"ScheduleWakeup","input":{"delaySeconds":60,"reason":"bak","prompt":"devam"}}]}}"#;
    let told = format!(
        r#"{{"type":"user","session_id":"d","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":"-"}}]}},"tool_use_result":{{"scheduledFor":{at}}}}}"#
    );
    let script = [
        says(asks),
        says(&told),
        says(ENDS),
        "sleep 3".into(),
        says(WORDS),
        "exec sleep 60".into(),
    ];
    let mut stage = Stage::new(SHORT, false, &script);
    stage.until("speaks", |stage| stage.rest.beside == Beside::Speaks);
    let mut chat = Chat::at(Connection::Claude, "/".into(), None).unwrap();
    let mut out = crate::engine::Probe::new(&chat);
    stage.engine.listen(&mut chat, &mut out).unwrap();
    assert_eq!(stage.engine.chores().len(), 1);
    // Far longer than a chat rests without a plan.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        assert_eq!(stage.look(), Beside::Works);
        assert!(!stage.rest.over());
    }
    stage.until("comes", |stage| stage.engine.chores().is_empty());
    stage.until("over", |stage| stage.rest.over());
}

#[test]
fn a_sub_agent_that_ends_while_the_assistant_speaks_is_still_to_be_spoken_of() {
    let limits = Limits {
        wakes: LIMIT,
        ..SHORT
    };
    let over = says(&agent("task_notification", r#","status":"completed""#));
    let (words, ends) = (says(WORDS), says(ENDS));
    let nap = "sleep 0.5".to_owned();
    let wait = "exec sleep 60".to_owned();
    let crew = Default::default();
    // It speaks of the only one, and nothing more comes.
    let script = [&over, &nap, &words, &nap, &ends, &wait].map(String::clone);
    let mut stage = Stage::new(limits.deaf(), true, &script);
    stage.until("talks", |stage| stage.engine.talks());
    assert!(stage.rest.later());
    stage.until("spoken", |stage| !stage.engine.unfinished(&crew));
    stage.until("ready", |stage| !stage.rest.later());
    // The last one ends in the middle of its words about another one.
    let script = [&words, &nap, &over, &nap, &ends, &wait].map(String::clone);
    let mut stage = Stage::new(limits.deaf(), true, &script);
    stage.until("talks", |stage| stage.engine.talks());
    stage.until("silent", |stage| {
        !stage.engine.unfinished(&stage.hud.progress.agents)
    });
    for _ in 0..3 {
        stage.look();
        assert!(stage.rest.later(), "it speaks of that one as well");
    }
}

#[test]
fn what_a_command_has_started_is_looked_after_but_says_nothing_more() {
    let mut stage = Stage::new(SHORT, false, &["exec sleep 60".into()]);
    let row = r#"{"number":1,"status":"Çalışıyor","outside":true,"ms":0,"history":[]}"#;
    let mut row = crate::agents::Agent::decode(&json::parse(row.as_bytes()).unwrap()).unwrap();
    row.named("r1");
    stage.hud.progress.agents.outside(&row, true);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(400) {
        assert_eq!(stage.look(), Beside::Nothing);
        assert!(!stage.rest.over(), "nobody else would tell of its end");
        std::thread::sleep(Duration::from_millis(5))
    }
    stage.hud.progress.agents.rows.clear();
    stage.until("rest", |stage| stage.rest.over());
}
