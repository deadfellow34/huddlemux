//! Commands that Antigravity goes on running while it waits for them without a word.
use super::*;
use crate::acp::left::WAITS;
use std::io::Write;

const ASKS: &str = r#"{"step_index":1,"type":"PLANNER_RESPONSE","tool_calls":[{"name":"run_command","args":{}},{"name":"run_command","args":{"IsDaemon":"true"}}]}"#;
const RESTS: &str = r#"{"step_index":4,"type":"PLANNER_RESPONSE","input_tokens":9}"#;

fn begins(step: u64, command: &str) -> String {
    format!(
        r#"{{"step_index":{step},"type":"GENERIC","status":"RUNNING","content":"Created At: x\nTool is running as a background task with task id: s/task-{step}\nTask Description: {command}\nTask logs are available at: file:///x"}}"#
    )
}
fn ends(step: u64) -> String {
    let id = format!("s/task-{step}");
    format!(
        r#"{{"type":"SYSTEM_MESSAGE","content":"[Message] timestamp=x sender={id} priority=high content=Task id \"{id}\" finished with result: ok"}}"#
    )
}
/// Writes the rows to the log that the client reads.
fn log(rows: &[&str]) -> String {
    let file = "cat >> transcript.jsonl";
    format!("{file} <<'ROWS'\n{}\nROWS", rows.join("\n"))
}
/// A window that notes what runs on, and lets the agent go on when it has seen that.
struct Sees {
    window: crate::subscription::window::Window,
    dir: PathBuf,
    chores: Vec<String>,
    phases: Vec<String>,
}
impl Sees {
    fn new(dir: &Path) -> Self {
        Self {
            window: crate::subscription::window::Window::new(),
            dir: dir.into(),
            chores: Vec::new(),
            phases: Vec::new(),
        }
    }
}
impl Sink for Sees {
    fn state(&mut self) -> &mut crate::hud::Hud {
        self.window.state()
    }
    fn push(&mut self, _: &str) {}
    fn refresh(&mut self) {
        let phase = self.state().progress.phase.clone();
        if phase == WAITS {
            let _ = fs::write(self.dir.join("go"), "");
        }
        if self.phases.last() != Some(&phase) {
            self.phases.push(phase)
        }
    }
    fn event(&mut self, event: Event) {
        if let Event::Chores(rows) = event {
            let titles: Vec<_> = rows.into_iter().map(|c| c.title).collect();
            self.chores.push(titles.join("|"))
        }
    }
    fn cancelled(&self) -> bool {
        false
    }
}
const UNTIL: &str = "while [ ! -f go ]; do sleep 0.05; done; sleep 1.5";

#[test]
fn a_command_in_the_background_is_told_while_the_agent_waits_for_it() {
    let rows = [
        ASKS,
        &begins(2, "npm test"),
        &begins(3, "npm run dev"),
        RESTS,
    ];
    let script = format!(
        "read a\n{}\n{UNTIL}\n{}\n{DONE}\nread b",
        log(&rows),
        log(&[&ends(2)])
    );
    let (dir, mut agent) = client("background", &script);
    fs::write(dir.join("transcript.jsonl"), begins(2, "eski") + "\n").unwrap();
    let mut out = Sees::new(&dir);
    // Its silence is explained by the command.
    let limits = (Duration::from_secs(1), Duration::from_secs(20));
    crate::patience::SHORT.set(Some(limits));
    let result = agent.send("dene", &[], &mut out);
    crate::patience::SHORT.set(None);
    assert_eq!(result, Ok(()));
    assert_eq!(out.chores, ["npm test|npm run dev", "npm run dev"]);
    assert!(out.phases.iter().any(|p| p == WAITS), "{:?}", out.phases);
    // The server goes on after the turn, until the log says that it is over.
    let titles = |agent: &Client| -> Vec<String> {
        let rows = agent.left().iter();
        rows.map(|c| c.title.clone()).collect()
    };
    assert_eq!(titles(&agent), ["npm run dev"]);
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(dir.join("transcript.jsonl"))
        .unwrap();
    writeln!(file, "{}", ends(3)).unwrap();
    agent.look();
    assert_eq!(titles(&agent).len(), 1, "it is read once in a second");
    agent.last_peek = None;
    agent.look();
    assert!(titles(&agent).is_empty());
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
/// As agy 1.6.4 does it: the step of a command in the background is over when the command is.
#[test]
fn the_agent_waits_and_does_not_write_while_the_step_of_its_command_is_open() {
    let step = told(
        r#"{"sessionUpdate":"tool_call","toolCallId":"t","title":"./bekle.sh 26","kind":"execute","status":"in_progress"}"#,
    );
    let says = told(
        r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"BAŞLADI"}}"#,
    );
    let over =
        told(r#"{"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed"}"#);
    let script = format!(
        "read a\n{step}\n{}\n{says}\n{}\n{UNTIL}\n{}\n{over}\n{DONE}\nread b",
        log(&[ASKS, &begins(2, "./bekle.sh 26")]),
        log(&[RESTS]),
        log(&[&ends(2)]),
    );
    let (dir, mut agent) = client("background-open", &script);
    let mut out = Sees::new(&dir);
    let limits = (Duration::from_secs(5), Duration::from_secs(5));
    crate::patience::SHORT.set(Some(limits));
    let result = agent.send("dene", &[], &mut out);
    crate::patience::SHORT.set(None);
    assert_eq!(
        out.phases.iter().filter(|p| *p == WAITS).count(),
        1,
        "{:?}",
        out.phases
    );
    assert_eq!(result, Ok(()));
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn nothing_runs_on_without_its_program() {
    let rows = [ASKS, &begins(3, "npm run dev"), RESTS];
    let script = format!("read a\n{}\n{DONE}", log(&rows));
    let (dir, mut agent) = client("background-gone", &script);
    let mut out = Sees::new(&dir);
    agent.send("dene", &[], &mut out).unwrap();
    assert_eq!(out.chores, ["npm run dev"]);
    let start = Instant::now();
    while !agent.left().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(15));
        agent.last_peek = None;
        agent.look();
        thread::sleep(Duration::from_millis(20))
    }
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn a_server_does_not_explain_the_silence_of_the_agent() {
    let rows = [ASKS, &begins(3, "npm run dev"), RESTS];
    let script = format!("read a\n{}\nread b", log(&rows));
    let (dir, mut agent) = client("background-server", &script);
    let mut out = Sees::new(&dir);
    let limits = (Duration::from_secs(3), Duration::from_secs(40));
    crate::patience::SHORT.set(Some(limits));
    let start = Instant::now();
    let result = agent.send("dene", &[], &mut out);
    crate::patience::SHORT.set(None);
    assert_eq!(result, Err(crate::patience::SILENT.into()));
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(out.chores, ["npm run dev"]);
    assert!(out.phases.iter().all(|p| p != WAITS), "{:?}", out.phases);
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
/// Gives one instruction as soon as it has heard of a command.
struct Steers(Sees, Option<&'static str>, Vec<String>);
impl Sink for Steers {
    fn state(&mut self) -> &mut crate::hud::Hud {
        self.0.state()
    }
    fn push(&mut self, text: &str) {
        self.2.push(text.into())
    }
    fn steering(&mut self, status: Steering) {
        self.2.push(format!("{status:?}"))
    }
    fn refresh(&mut self) {
        self.0.refresh()
    }
    fn event(&mut self, event: Event) {
        self.0.event(event)
    }
    fn cancelled(&self) -> bool {
        false
    }
    fn take_direction(&mut self) -> Option<String> {
        self.1
            .take_if(|_| !self.0.chores.is_empty())
            .map(str::to_owned)
    }
}
/// As recorded with agy 1.6.4: another prompt ends the one before at once, and the command
/// that it waited for runs on. A cancel would stop that command.
#[test]
fn an_instruction_reaches_an_agent_that_waits_and_leaves_its_command_alone() {
    let step = |state: &str, status: &str| {
        told(&format!(
            r#"{{"sessionUpdate":"{state}","toolCallId":"t","title":"npm test","kind":"execute","status":"{status}"}}"#
        ))
    };
    let says = |text: &str| {
        told(&format!(
            r#"{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{text}"}}}}"#
        ))
    };
    let hears = r#"{"step_index":5,"type":"USER_INPUT"}"#;
    let script = [
        "read a",
        &step("tool_call", "in_progress"),
        &says("Sürüyor"),
        &log(&[ASKS, &begins(2, "npm test"), RESTS]),
        "read b\necho \"$b\" > heard",
        DONE,
        &log(&[hears]),
        &says("muz"),
        &log(&[&RESTS.replace(":4", ":6")]),
        "sleep 2.5",
        &log(&[&ends(2)]),
        &step("tool_call_update", "completed"),
        &says(r"\\n\\nbitti"),
        &DONE.replace(r#""id":1"#, r#""id":2"#),
        "read c",
    ];
    let (dir, mut agent) = client("background-steer", &script.join("\n"));
    let mut out = Steers(Sees::new(&dir), Some("başka"), Vec::new());
    // The command explains the silence behind the instruction too.
    let limits = (Duration::from_millis(1500), Duration::from_secs(20));
    crate::patience::SHORT.set(Some(limits));
    let result = agent.send("dene", &[], &mut out);
    crate::patience::SHORT.set(None);
    assert_eq!(result, Ok(()));
    let heard = fs::read_to_string(dir.join("heard")).unwrap();
    assert!(
        heard.contains("session/prompt") && heard.contains("başka"),
        "{heard}"
    );
    assert_eq!(out.2, ["Ready", "Sürüyor", "Accepted", "muz", "\n\nbitti"]);
    assert_eq!(out.0.chores, ["npm test", ""], "it ends by itself");
    let waits = out.0.phases.iter().filter(|p| *p == WAITS).count();
    assert_eq!(waits, 2, "also behind the instruction: {:?}", out.0.phases);
    assert!(out.state().progress.active.is_empty());
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
/// While it still works, an instruction would only reach it with a cancel.
#[test]
fn an_instruction_waits_until_the_agent_has_nothing_to_do_but_wait() {
    let begun = log(&[ASKS, &begins(2, "npm test")]);
    let script = format!(
        "read a\n{begun}\nsleep 2\n{}\nread b\necho \"$b\" > heard\n{DONE}\n{}\nread c",
        log(&[RESTS]),
        DONE.replace(r#""id":1"#, r#""id":2"#)
    );
    let (dir, mut agent) = client("background-works", &script);
    let mut out = Steers(Sees::new(&dir), Some("başka"), Vec::new());
    let start = Instant::now();
    agent.send("dene", &[], &mut out).unwrap();
    assert!(start.elapsed() >= Duration::from_secs(2));
    let heard = fs::read_to_string(dir.join("heard")).unwrap();
    assert!(heard.contains("session/prompt"), "{heard}");
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
