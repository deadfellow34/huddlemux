use super::*;
use std::{
    io::Write,
    sync::atomic::{AtomicU64, Ordering},
};

/// 2026-12-20, 07:40:00.
const AT: i64 = 1_797_752_400;

struct Logs(PathBuf);
impl Drop for Logs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Logs {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ortak-deeds-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn log(&self) -> PathBuf {
        self.0.join("a1.jsonl")
    }
    fn add(&self, path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut options = fs::OpenOptions::new();
        let mut file = options.create(true).append(true).open(path).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }
}
impl Deeds {
    fn all(&mut self, log: &Path, provider: Provider) -> io::Result<Vec<Act>> {
        self.read(log, &chat(provider))
    }
}
fn chat(provider: Provider) -> Chat {
    Chat::new(provider, None).unwrap()
}
fn at(seconds: i64) -> String {
    format!(r#""timestamp":"2026-12-20T07:40:{seconds:02}.250Z""#)
}
fn call(id: &str, seconds: i64, name: &str, input: &str) -> String {
    let at = at(seconds);
    format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"{name}","input":{input}}}]}},{at}}}"#
    ) + "\n"
}
fn result(id: &str, seconds: i64, text: &str) -> String {
    let (at, text) = (at(seconds), json::quote(text));
    format!(
        r#"{{"type":"user","message":{{"content":[{{"tool_use_id":"{id}","type":"tool_result","content":{text}}}]}},{at},"toolUseResult":{{"timestamp":"2001-01-01T00:00:00Z"}}}}"#
    ) + "\n"
}

#[test]
fn commands_and_files_of_claude_are_read_with_their_times() {
    let logs = Logs::new();
    let log = logs.log();
    let commit = r#"{"command":"git commit -m 'bir'"}"#;
    logs.add(&log, &call("t1", 0, "Bash", commit));
    logs.add(
        &log,
        &result(
            "t1",
            4,
            "[main 6fde5feb1] bir\n 2 files, \"timestamp\":\"x\"",
        ),
    );
    logs.add(&log, &call("t2", 9, "Edit", r#"{"file_path":"/p/a.rs"}"#));
    logs.add(&log, &call("t3", 9, "Read", r#"{"file_path":"/p/b.rs"}"#));
    logs.add(&log, &result("t2", 10, "tamam"));
    let mut deeds = Deeds::default();
    let acts = deeds.all(&log, Provider::Claude).unwrap();
    assert_eq!(acts.len(), 2);
    assert_eq!((acts[0].from, acts[0].to), (AT, Some(AT + 4)));
    assert_eq!(acts[0].words, "git commit -m 'bir'");
    assert_eq!(acts[0].ids, ["6fde5feb1"]);
    assert_eq!(acts[1].files, ["/p/a.rs"]);
    assert_eq!(acts[1].to, Some(AT + 10));

    // The next look goes on there. A record that is still being written waits.
    let next = call("t4", 20, "Bash", r#"{"command":"ls"}"#);
    let (half, rest) = next.split_at(40);
    logs.add(&log, half);
    assert_eq!(deeds.all(&log, Provider::Claude).unwrap().len(), 2);
    logs.add(&log, rest);
    let acts = deeds.all(&log, Provider::Claude).unwrap();
    assert_eq!((acts.len(), acts[2].to), (3, None));
    logs.add(&log, &result("t4", 21, "a.rs"));
    let acts = deeds.all(&log, Provider::Claude).unwrap();
    assert_eq!((acts.len(), acts[2].to), (3, Some(AT + 21)));

    // Sub-agents work for the chat, also those of a workflow.
    let folder = logs.0.join("a1/subagents");
    logs.add(
        &folder.join("agent-x.jsonl"),
        &call("t1", 30, "Bash", r#"{"command":"make"}"#),
    );
    logs.add(
        &folder.join("workflows/wf_1/agent-y.jsonl"),
        &call("t1", 31, "Write", r#"{"file_path":"/p/c.rs"}"#),
    );
    let acts = deeds.all(&log, Provider::Claude).unwrap();
    assert_eq!(acts.len(), 5);
    // Written anew, and another chat.
    fs::write(&log, "\n").unwrap();
    assert_eq!(deeds.all(&log, Provider::Claude).unwrap().len(), 2);
    let other = logs.0.join("b2.jsonl");
    assert!(deeds.all(&other, Provider::Claude).is_err());
    logs.add(&other, "yarım");
    assert!(deeds.all(&other, Provider::Claude).unwrap().is_empty());
}

#[test]
fn a_long_answer_ends_its_command_all_the_same() {
    let logs = Logs::new();
    let log = logs.log();
    logs.add(&log, &call("t1", 0, "Bash", r#"{"command":"git commit"}"#));
    logs.add(&log, &result("t1", 7, &"x".repeat(RECORD)));
    let acts = Deeds::default().all(&log, Provider::Claude).unwrap();
    assert_eq!(acts[0].to, Some(AT + 7));
    assert!(acts[0].ids.is_empty());
}

#[test]
fn commands_and_patches_of_codex_are_read() {
    let logs = Logs::new();
    let log = logs.log();
    let row = |seconds: i64, payload: &str| {
        let at = at(seconds);
        format!(r#"{{{at},"type":"response_item","payload":{payload}}}"#) + "\n"
    };
    let call = |id: &str, name: &str, arguments: &str| {
        let arguments = json::quote(arguments);
        format!(
            r#"{{"type":"function_call","name":"{name}","arguments":{arguments},"call_id":"{id}"}}"#
        )
    };
    logs.add(
        &log,
        &row(
            0,
            &call("c1", "exec_command", r#"{"cmd":"git commit -m iki"}"#),
        ),
    );
    let told = r#"{"type":"function_call_output","call_id":"c1","output":"[iş abcdef12] iki"}"#;
    logs.add(&log, &row(2, told));
    let shell = r#"{"command":["bash","-lc","make"]}"#;
    logs.add(&log, &row(3, &call("c2", "shell", shell)));
    let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-git commit\n*** Move to: src/b.rs\n*** Add File: c.rs\n+x\n*** End Patch";
    let free = json::quote(patch);
    let custom = format!(
        r#"{{"type":"custom_tool_call","name":"apply_patch","input":{free},"call_id":"c3"}}"#
    );
    logs.add(&log, &row(4, &custom));
    let acts = Deeds::default().all(&log, Provider::Codex).unwrap();
    assert_eq!(acts.len(), 3);
    assert_eq!(acts[0].words.trim(), "git commit -m iki");
    assert_eq!(
        (acts[0].to, &*acts[0].ids),
        (Some(AT + 2), &["abcdef12".to_owned()][..])
    );
    assert_eq!(acts[1].words.trim(), "bash -lc make");
    assert_eq!(acts[2].files, ["src/a.rs", "src/b.rs", "c.rs"]);
    assert!(acts[2].words.is_empty());
}

#[test]
fn a_file_that_could_not_be_written_is_none_of_its_deeds() {
    let logs = Logs::new();
    let log = logs.log();
    for (id, name) in [("t1", "a.rs"), ("t2", "b.rs")] {
        let input = format!(r#"{{"file_path":"/p/{name}","old_string":"x","new_string":"y"}}"#);
        logs.add(&log, &call(id, 1, "Edit", &input));
    }
    let refused = result("t1", 2, "Kullanıcı izin vermedi");
    let refused = refused.replace(
        r#""type":"tool_result""#,
        r#""type":"tool_result","is_error":true"#,
    );
    logs.add(&log, &(refused + &result("t2", 2, "is_error")));
    let mut deeds = Deeds::default();
    let acts = deeds.all(&log, Provider::Claude).unwrap();
    let files: Vec<_> = acts.iter().map(|act| act.files.len()).collect();
    assert_eq!(files, [0, 1]);
    // Codex says it in the words of the answer.
    let patch = json::quote("*** Begin Patch\n*** Update File: src/a.rs\n*** End Patch");
    let row = |body: &str| {
        let at = at(3);
        format!(r#"{{{at},"type":"response_item","payload":{body}}}"#) + "\n"
    };
    for (n, (answer, count)) in [
        (r#"{"output":"Success","metadata":{"exit_code":0}}"#, 1),
        (r#"{"output":"yok","metadata":{"exit_code":1}}"#, 0),
        ("Exit code: 0\nOutput:\nSuccess", 1),
        ("Exit code: 1\nOutput:\n", 0),
        ("apply_patch verification failed: no such file", 0),
    ]
    .into_iter()
    .enumerate()
    {
        let log = logs.0.join(format!("codex{n}.jsonl"));
        let id = r#""call_id":"c1""#;
        logs.add(
            &log,
            &row(&format!(
                r#"{{"type":"custom_tool_call","name":"apply_patch","input":{patch},{id}}}"#
            )),
        );
        let answer = json::quote(answer);
        logs.add(
            &log,
            &row(&format!(
                r#"{{"type":"custom_tool_call_output",{id},"output":{answer}}}"#
            )),
        );
        let acts = deeds.all(&log, Provider::Codex).unwrap();
        assert_eq!(acts[0].files.len(), count, "{answer}");
    }
}

#[test]
fn files_that_a_command_changed_are_its_deeds() {
    let logs = Logs::new();
    let log = logs.log();
    let changed = r#""toolUseResult":{"stdout":"","bashEditDiff":{"files":[],"changedFiles":["/p/a.rs","/p/b.rs"]},"#;
    let answer = result("t1", 2, "").replace(r#""toolUseResult":{"#, changed);
    logs.add(
        &log,
        &(call("t1", 1, "Bash", r#"{"command":"python3 duzelt.py"}"#) + &answer),
    );
    let acts = Deeds::default().all(&log, Provider::Claude).unwrap();
    assert_eq!(acts[0].files, ["/p/a.rs", "/p/b.rs"]);
    assert_eq!(acts[0].words, "python3 duzelt.py");
}

#[test]
fn several_chats_are_remembered_and_a_long_log_goes_on_later() {
    let logs = Logs::new();
    let mut deeds = Deeds::default();
    let name = |n: usize| logs.0.join(format!("sohbet{n}.jsonl"));
    for n in 0..=CHATS {
        logs.add(&name(n), &call("t1", 1, "Bash", r#"{"command":"make"}"#));
        deeds.all(&name(n), Provider::Claude).unwrap();
    }
    let known: Vec<_> = deeds.0.iter().map(|known| known.log.clone()).collect();
    assert_eq!(known, (1..=CHATS).map(name).collect::<Vec<_>>());
    // It is not read again from its start: what is written there now is not seen.
    let len = fs::metadata(name(1)).unwrap().len() as usize;
    fs::write(name(1), " ".repeat(len)).unwrap();
    logs.add(&name(1), &call("t2", 2, "Bash", r#"{"command":"ls"}"#));
    let acts = deeds.all(&name(1), Provider::Claude).unwrap();
    assert_eq!(acts.len(), 2);
    assert_eq!(deeds.0.last().unwrap().log, name(1));
    // Without any time left nothing is told, and nothing is lost.
    let new = logs.log();
    logs.add(&new, &call("t1", 1, "Bash", r#"{"command":"make"}"#));
    let late = deeds.until(&new, &chat(Provider::Claude), Instant::now());
    assert_eq!(late.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert_eq!(deeds.all(&new, Provider::Claude).unwrap().len(), 1);
}

/// Not a check: how long the largest log of this computer takes, and what comes of it.
/// `ORTAK_LOG=… ORTAK_DIR=… cargo test --release --lib measure -- --ignored --nocapture`
#[test]
#[ignore]
fn measure() {
    let var = |name: &str| PathBuf::from(std::env::var_os(name).expect("a path"));
    let (log, dir) = (var("ORTAK_LOG"), var("ORTAK_DIR"));
    let mut deeds = Deeds::default();
    for _ in 0..2 {
        let start = std::time::Instant::now();
        let acts = deeds.all(&log, Provider::Claude).unwrap();
        let read = start.elapsed();
        let status = crate::git::status::status(&dir).unwrap();
        let start = std::time::Instant::now();
        let mine = crate::git::mine::mine(&dir, &status, &acts).unwrap();
        let (commits, files) = (mine.commits.len(), mine.files.len());
        println!(
            "{} acts {read:?}, {commits} commits {files} files {:?}",
            acts.len(),
            start.elapsed()
        );
        for commit in mine.commits.iter().take(12) {
            println!("  {} {}", &commit.id[..9], commit.subject)
        }
    }
}

#[test]
fn only_a_command_that_ran_is_said_to_have_run() {
    let logs = Logs::new();
    let log = logs.log();
    let git = r#"{"command":"git -C ana status"}"#;
    for (id, answer) in [("ja", result("ja", 2, "temiz")), ("wartet", String::new())] {
        logs.add(&log, &call(id, 1, "Bash", git));
        logs.add(&log, &answer);
    }
    logs.add(&log, &call("nein", 3, "Bash", git));
    let refused = result("nein", 4, "The user doesn't want to proceed");
    let refused = refused.replace(
        "\"type\":\"tool_result\"",
        "\"type\":\"tool_result\",\"is_error\":true",
    );
    logs.add(&log, &refused);
    let acts = Deeds::default().all(&log, Provider::Claude).unwrap();
    let ran: Vec<_> = acts.iter().map(|act| act.ran).collect();
    assert_eq!(ran, [true, false, false]);

    let log = logs.0.join("b1.jsonl");
    let args = json::quote(r#"{"cmd":"git status","workdir":"/p/ana"}"#);
    for (i, (answer, _)) in CODEX.iter().enumerate() {
        let (from, to) = (at(1), at(2));
        logs.add(&log, &format!("{{{from},\"type\":\"response_item\",\"payload\":{{\"type\":\"function_call\",\"call_id\":\"c{i}\",\"name\":\"exec_command\",\"arguments\":{args}}}}}\n"));
        logs.add(&log, &format!("{{{to},\"type\":\"response_item\",\"payload\":{{\"type\":\"function_call_output\",\"call_id\":\"c{i}\",\"output\":{}}}}}\n", json::quote(answer)));
    }
    let acts = Deeds::default().all(&log, Provider::Codex).unwrap();
    assert_eq!(acts.len(), CODEX.len());
    for (act, (answer, ran)) in acts.iter().zip(CODEX) {
        assert_eq!((act.ran, &*act.dir), (ran, "/p/ana"), "{answer}");
    }
}
const CODEX: [(&str, bool); 7] = [
    (
        "Chunk ID: 1\nProcess exited with code 0\nOutput:\ntemiz",
        true,
    ),
    ("Exit code: 0\nOutput:\ntemiz", true),
    (r#"{"output":"temiz","metadata":{"exit_code":0}}"#, true),
    ("Process exited with code 128\nOutput:\nfatal", false),
    ("exec command rejected by user", false),
    ("patch rejected by user", false),
    ("aborted by user after 3.1s", false),
];
