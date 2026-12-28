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
struct Steers(Sees, Option<&'static str>);
impl Sink for Steers {
    fn state(&mut self) -> &mut crate::hud::Hud {
        self.0.state()
    }
    fn push(&mut self, _: &str) {}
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
#[test]
fn a_command_ends_with_the_prompt_that_an_instruction_replaces() {
    let rows = [
        ASKS,
        &begins(2, "npm test"),
        &begins(3, "npm run dev"),
        RESTS,
    ];
    let script = format!(
        "read a\n{}\nread cancel\necho '{}'\nread b\n{}\nsleep 2\n{}\nread c",
        log(&rows),
        r#"{"jsonrpc":"2.0","id":1,"result":{"stopReason":"cancelled"}}"#,
        log(&[RESTS]),
        DONE.replace(r#""id":1"#, r#""id":2"#)
    );
    let (dir, mut agent) = client("background-steer", &script);
    let mut out = Steers(Sees::new(&dir), Some("başka"));
    agent.send("dene", &[], &mut out).unwrap();
    // The log says nothing of its end, and nobody waits for it any more.
    assert_eq!(out.0.chores, ["npm test|npm run dev", "npm run dev"]);
    let waits = out.0.phases.iter().filter(|p| *p == WAITS).count();
    assert_eq!(waits, 1, "only before the instruction: {:?}", out.0.phases);
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
