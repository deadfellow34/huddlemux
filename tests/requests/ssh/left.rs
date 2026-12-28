//! Commands that an assistant goes on running in the background, for a window on another
//! computer: each of the three tells of them in its own way, and the window hears of them
//! while the answer is written and after it.
use super::*;
use std::os::unix::fs::PermissionsExt;

const HELLO: &str = r#","features":["asks","own-turns-v1"]"#;
const FEATURE: &str = "chores-v1";

/// What a window is told of one command: its name there, its title, whether it can be ended.
type Row = (String, String, bool);

impl Client {
    fn left(&mut self, revision: u64, more: &str) -> (bool, Vec<Row>) {
        let rest = format!(r#","revision":{revision},"offset":0{more}"#);
        self.call("poll", &rest, |v| {
            ok(v);
            let v = &v["data"];
            let row = |c: &Value<'_>| {
                assert!(c["age"].number::<u64>().is_some(), "{}", c.encode());
                (
                    c["id"].text().to_owned(),
                    c["title"].text().to_owned(),
                    c["ends"].yes(),
                )
            };
            let rows = v["chores"].items().iter().map(row).collect();
            (v["reply"]["active"].yes(), rows)
        })
    }
    fn waits(&mut self, active: bool, count: usize) -> Vec<Row> {
        let start = Instant::now();
        loop {
            let (now, rows) = self.left(1, SHORT);
            if now == active && rows.len() == count {
                return rows;
            }
            assert!(start.elapsed() < LIMIT, "{now} {rows:?}");
            thread::sleep(Duration::from_millis(20))
        }
    }
    fn stops(&mut self, name: &str) -> bool {
        let rest = format!(r#","revision":1,"chore":{}"#, quote(name));
        self.call("end-agent", &rest, |v| !v["error"].exists())
    }
}
const SHORT: &str = r#","steps":"short","seen":0"#;

fn titles(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|(_, title, _)| title.as_str()).collect()
}
fn go(f: &Fixture, file: &str) {
    fs::write(f.0.join(file), "").unwrap()
}
fn wire(f: &Fixture) -> String {
    fs::read_to_string(f.0.join("wire")).unwrap()
}

#[test]
fn a_command_of_claude_code_is_told_during_the_answer_and_after_it() {
    let told = |tasks: &str| {
        format!(
            r#"{{"type":"system","subtype":"background_tasks_changed","session_id":"$session","tasks":[{tasks}]}}"#
        )
    };
    let server =
        r#"{"task_id":"b1","task_type":"local_bash","description":"TOKEN=abc npm run dev"}"#;
    let watch = r#"{"task_id":"b2","task_type":"local_bash","description":"cargo watch"}"#;
    let rows = [
        r#"{"type":"command_lifecycle","command_uuid":"$message","state":"started","session_id":"$session"},{"init":{"model":"claude-x"}}"#,
        &told(&format!("{server},{watch}")),
        r#"{"until":"go"}"#,
        r#"{"type":"result","subtype":"success","session_id":"$session","result":"-","usage":{},"user_message_uuids":["$message"]}"#,
        r#"{"wait":"stop_task"}"#,
        &told(watch),
        r#"{"until":"never"}"#,
    ];
    let f = Fixture::scenes(&format!(r#"{{"scenes":[[{}]]}}"#, rows.join(",")));
    let mut c = Client::open(&f, HELLO);
    c.ask("claude", "");
    let during = c.waits(true, 2);
    assert_eq!(titles(&during), ["TOKEN=abc npm run dev", "cargo watch"]);
    // A window that does not ask for what is in the steps hears only that there are some.
    for more in [r#","steps":"names","seen":0"#, ""] {
        let (_, rows) = c.left(1, more);
        assert_eq!(titles(&rows), ["", ""], "{more}");
    }
    go(&f, "go");
    let after = c.waits(false, 2);
    assert_eq!(after, during);
    assert_ne!(after[0].0, "b1", "its own name stays there");
    assert!(!c.stops("b1") && !c.stops("") && !c.stops(&"0".repeat(16)));
    assert!(c.stops(&after[0].0));
    assert_eq!(titles(&c.waits(false, 1)), ["cargo watch"]);
    let wire = wire(&f);
    let stop = wire.lines().find(|l| l.contains("stop_task")).unwrap();
    assert!(stop.contains(r#""b1""#), "{stop}");
}

#[test]
fn a_command_of_codex_is_told_after_its_answer() {
    let begun = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"$turn","item":{"type":"commandExecution","id":"c1","processId":"77","command":"npm run dev"}}}"#;
    let over = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"$turn","status":"completed"}}}"#;
    let gone = r#"{"method":"item/completed","params":{"threadId":"demo","turnId":"$turn","item":{"type":"commandExecution","id":"c1","command":"npm run dev","status":"completed"}}}"#;
    let rows = [
        begun,
        over,
        r#"{"wait":"thread/backgroundTerminals/terminate"}"#,
        gone,
        r#"{"until":"never"}"#,
    ];
    let f = Fixture::scenes(&format!(r#"{{"scenes":[[{}]]}}"#, rows.join(",")));
    let mut c = Client::open(&f, HELLO);
    c.ask("codex", "");
    let rows = c.waits(false, 1);
    assert_eq!(titles(&rows), ["npm run dev"]);
    assert!(rows[0].2 && c.stops(&rows[0].0));
    assert!(c.waits(false, 0).is_empty());
    assert!(wire(&f).contains(r#""processId":"77""#));
}

/// Antigravity, as far as a chat needs it: its command goes on in the background, and it
/// waits for that without a word.
const AGY: &str = r#"#!/usr/bin/env python3
import json, os, sys, time
from pathlib import Path
home = Path(os.environ["HOME"])
if sys.argv[1:] == ["--version"]:
    print("1.6.4"); sys.exit()
if "--help" in sys.argv:
    print("agy acp"); sys.exit()
with (home / "started").open("a") as f:
    f.write(str(os.getpid()) + "\n")
log = home / ".gemini/antigravity-cli/brain/chat-1/.system_generated/logs/transcript.jsonl"
def row(**v):
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open("a") as f:
        f.write(json.dumps(v) + "\n")
def send(**v):
    print(json.dumps(dict(jsonrpc="2.0", **v)), flush=True)
def update(what, **v):
    send(method="session/update", params=dict(sessionId="chat-1", update=dict(sessionUpdate=what, **v)))
def until(name):
    while not (home / name).exists():
        # The test is over. It does not hear that nobody writes to it any more.
        if not home.exists():
            sys.exit()
        time.sleep(.01)
for line in sys.stdin:
    q = json.loads(line)
    m = q.get("method")
    if m == "initialize":
        send(id=q["id"], result=dict(protocolVersion=1, agentCapabilities=dict(loadSession=True)))
    elif m == "session/new":
        send(id=q["id"], result=dict(sessionId="chat-1"))
    elif m == "session/load":
        send(id=q["id"], result=dict())
    elif m == "session/prompt" and (home / "server").exists():
        # Its answer is there at once, and the server that it has started runs on.
        (home / "server").unlink()
        row(step_index=1, type="PLANNER_RESPONSE", tool_calls=[dict(name="run_command", args=dict(IsDaemon="true"))])
        row(step_index=2, type="GENERIC", status="RUNNING", content="Created At: x\nTool is running as a background task with task id: chat-1/task-2\nTask Description: npm run dev\nTask logs are available at: file:///x")
        row(step_index=3, type="PLANNER_RESPONSE")
        send(id=q["id"], result=dict(stopReason="end_turn"))
    elif m == "session/prompt" and (home / "short").exists():
        send(id=q["id"], result=dict(stopReason="end_turn"))
    elif m == "session/prompt":
        step = dict(toolCallId="t1", kind="execute", title="make", rawInput=dict(CommandLine="make $ALL"))
        update("tool_call", status="in_progress", **step)
        until("back")
        update("tool_call_update", toolCallId="t1", status="completed")
        row(step_index=1, type="PLANNER_RESPONSE", tool_calls=[dict(name="run_command", args={})])
        row(step_index=2, type="GENERIC", status="RUNNING", content="Created At: x\nTool is running as a background task with task id: chat-1/task-2\nTask Description: make $ALL\nTask logs are available at: file:///x")
        row(step_index=3, type="PLANNER_RESPONSE")
        update("agent_message_chunk", content=dict(type="text", text="Bekliyorum."))
        until("go")
        row(type="SYSTEM_MESSAGE", content="[Message] sender=chat-1/task-2 priority=high content=Task id \"chat-1/task-2\" finished with result: ok")
        until("on")
        send(id=q["id"], result=dict(stopReason="end_turn"))
"#;

fn antigravity() -> Fixture {
    let f = Fixture::new("");
    let agy = f.0.join("bin/agy");
    fs::write(&agy, AGY).unwrap();
    fs::set_permissions(&agy, fs::Permissions::from_mode(0o700)).unwrap();
    f
}

#[test]
fn a_command_that_antigravity_waits_for_is_told() {
    let f = antigravity();
    let mut c = Client::open(&f, HELLO);
    c.ask("agy", "");
    // While it is still a step, the step says which command it is.
    let start = Instant::now();
    loop {
        let rest = format!(r#","revision":1,"offset":0{SHORT}"#);
        let step = c.call("poll", &rest, |v| {
            ok(v);
            let step = v["data"]["entries"].items().first();
            step.map(|e| {
                let step = &e["step"];
                [&step["input"], &step["status"]].map(|v| v.text().to_owned())
            })
        });
        if let Some(step) = step {
            assert_eq!(step, ["make $ALL", "Çalışıyor"]);
            break;
        }
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    }
    assert!(c.waits(true, 0).is_empty());
    go(&f, "back");
    let rows = c.waits(true, 1);
    assert_eq!(titles(&rows), ["make $ALL"]);
    assert!(!rows[0].2 && !c.stops(&rows[0].0), "nobody can end only it");
    go(&f, "go");
    assert!(c.waits(true, 0).is_empty());
    go(&f, "on");
    assert!(c.waits(false, 0).is_empty());
}

#[test]
fn a_server_of_antigravity_goes_on_after_the_answer_until_the_user_ends_it() {
    let own = format!(r#","persistent":true,"delivery_id":"{:032x}""#, 7);
    for more in ["", &own] {
        let f = antigravity();
        go(&f, "server");
        go(&f, "short");
        let started = || {
            let all = fs::read_to_string(f.0.join("started")).unwrap();
            all.lines().map(str::to_owned).collect::<Vec<_>>()
        };
        let runs = |pid: &str| {
            let ps = std::process::Command::new("ps").args(["-p", pid]).output();
            ps.unwrap().status.success()
        };
        let mut c = Client::open(&f, HELLO);
        c.ask("agy", more);
        assert_eq!(titles(&c.waits(false, 1)), ["npm run dev"], "{more}");
        let beside = |v: &Value<'_>| v["data"]["beside"].text().to_owned();
        let rest = r#","revision":1,"offset":0"#;
        assert_eq!(c.call("poll", rest, beside), "works", "{more}");
        // Nobody takes its assistant away because the chat rests.
        c.call("release-idle-v1", "", |v| {
            assert_eq!(
                v["data"]["released"].number::<u64>(),
                Some(0),
                "{}",
                v.encode()
            )
        });
        let first = started();
        assert!(first.len() == 1 && runs(&first[0]), "{first:?}");
        c.call("cancel", r#","revision":1"#, ok);
        assert!(c.waits(false, 0).is_empty());
        assert_eq!(c.call("poll", rest, beside), "", "{more}");
        let start = Instant::now();
        while runs(&first[0]) {
            assert!(start.elapsed() < LIMIT, "{more}");
            thread::sleep(Duration::from_millis(20))
        }
        // The chat goes on with another process.
        let more = more.replace("07", "08");
        c.call("send", &format!(r#","revision":1,"text":"iki"{more}"#), ok);
        let start = Instant::now();
        while started().len() < 2 {
            assert!(start.elapsed() < LIMIT, "{more}");
            thread::sleep(Duration::from_millis(20))
        }
    }
}

/// It hangs in its command and hears neither the stop nor that nobody writes to it any more.
#[test]
fn an_agent_that_hangs_does_not_stay_behind_when_the_connection_is_lost() {
    let f = antigravity();
    let mut c = Client::open(&f, HELLO);
    c.ask("agy", "");
    let start = Instant::now();
    while !c.call(
        "poll",
        r#","revision":1,"offset":0,"steps":"short","seen":0"#,
        |v| !v["data"]["entries"].items().is_empty(),
    ) {
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    }
    let pid = fs::read_to_string(f.0.join("started")).unwrap();
    let runs = || {
        let ps = std::process::Command::new("ps")
            .args(["-p", pid.trim()])
            .output();
        ps.unwrap().status.success()
    };
    assert!(runs());
    c.hangs_up();
    let start = Instant::now();
    while runs() {
        if start.elapsed() > Duration::from_secs(20) {
            // It would wait for ever.
            fs::write(f.0.join("back"), "").unwrap();
            fs::write(f.0.join("go"), "").unwrap();
            fs::write(f.0.join("on"), "").unwrap();
            thread::sleep(Duration::from_millis(500));
            panic!("it still runs")
        }
        thread::sleep(Duration::from_millis(50))
    }
}

#[test]
fn a_run_of_its_own_tells_of_its_commands_as_well() {
    let rows = [
        r#"{"type":"command_lifecycle","command_uuid":"$message","state":"started","session_id":"$session"},{"init":{"model":"claude-x"}}"#,
        r#"{"type":"system","subtype":"background_tasks_changed","session_id":"$session","tasks":[{"task_id":"b1","task_type":"local_bash","description":"npm run dev"}]}"#,
        r#"{"type":"result","subtype":"success","session_id":"$session","result":"-","usage":{},"user_message_uuids":["$message"]}"#,
        r#"{"wait":"stop_task"}"#,
        r#"{"type":"system","subtype":"background_tasks_changed","session_id":"$session","tasks":[]}"#,
        r#"{"until":"never"}"#,
    ];
    let f = Fixture::scenes(&format!(r#"{{"scenes":[[{}]]}}"#, rows.join(",")));
    let mut c = Client::open(&f, HELLO);
    let id = format!(r#","persistent":true,"delivery_id":"{:032x}""#, 1);
    c.ask("claude", &id);
    let rows = c.waits(false, 1);
    assert_eq!(titles(&rows), ["npm run dev"]);
    assert!(c.stops(&rows[0].0));
    assert!(c.waits(false, 0).is_empty());
}

#[test]
fn a_host_says_that_it_tells_of_them() {
    assert!(huddlemux_core::remote::bridge::features().contains(&FEATURE));
}
