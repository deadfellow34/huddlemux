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
    stage.until("ends", |stage| stage.engine.chores().is_empty());
    assert_eq!(stage.look(), Beside::Works);
    stage.until("over", |stage| stage.rest.over());
}
