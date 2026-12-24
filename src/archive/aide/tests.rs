use super::*;
use crate::{
    archive::{
        follow::tests::{answers, asks, text},
        story::tests::{chat, told},
    },
    connection::Connection,
};
use std::{fmt::Write as _, io::Write as _};

/// A folder that goes with the test.
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ortak-aide-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn add(path: &Path, text: &str) {
    let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(text.as_bytes()).unwrap()
}
fn news(aide: &mut Aide) -> Vec<String> {
    match aide.read().unwrap() {
        Look::News(news) => told(&news),
        Look::Same => vec!["aynı".into()],
        Look::Anew => vec!["yeni baştan".into()],
    }
}

#[test]
fn the_log_of_claude_code_tells_the_task_the_steps_and_the_answer() {
    let dir = Dir::new("claude");
    let call = r#"{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}"#;
    let row = |rows: String| rows.replacen("{\"type\"", "{\"isSidechain\":true,\"type\"", 1);
    let log = row(asks(9, "Ödemeyi incele")) + &row(answers(8, "tool_use", call));
    let path = dir.write("agent-a1.jsonl", &log);
    let mut aide = Aide::open(&path, &chat(Connection::Claude)).unwrap();
    let first = news(&mut aide);
    assert_eq!(first[0], "soru Ödemeyi incele");
    assert!(first[1].contains("ls"), "{first:?}");
    assert_eq!(news(&mut aide), ["aynı"]);
    add(&path, &row(answers(1, "end_turn", &text("Bitti."))));
    assert_eq!(news(&mut aide), ["yanıt Bitti."]);
    assert!(!aide.cut() && !aide.sealed());
    fs::write(&path, "").unwrap();
    assert_eq!(news(&mut aide), ["yeni baştan"]);
}
#[test]
fn a_log_is_found_only_beside_its_chat() {
    let dir = Dir::new("beside");
    let log = dir.write("s1.jsonl", "");
    let own = dir.write("s1/subagents/agent-a1.jsonl", "");
    let run = dir.write("s1/subagents/workflows/wf_1/agent-b2.jsonl", "");
    dir.write("agent-c3.jsonl", "");
    assert_eq!(beside(&log, "a1"), Some(own));
    assert_eq!(beside(&log, "b2"), Some(run));
    for id in ["c3", "../../agent-c3", "a1.jsonl", "", "/etc/passwd"] {
        assert_eq!(beside(&log, id), None, "{id}")
    }
}
fn codex(ordinal: u64, kind: &str, payload: &str) -> String {
    format!(
        "{{\"timestamp\":\"2026-12-01T10:00:00.000Z\",\"ordinal\":{ordinal},\"type\":\"{kind}\",\"payload\":{payload}}}\n"
    )
}
fn said(phase: &str, text: &str) -> String {
    format!(
        r#"{{"type":"item_completed","item":{{"type":"AgentMessage","id":"{text}","phase":"{phase}","content":[{{"type":"Text","text":"{text}"}}]}}}}"#
    )
}
#[test]
fn a_thread_of_codex_leaves_out_what_the_chat_had_said_before() {
    let dir = Dir::new("codex");
    let head = r#"{"id":"0199-b","history_mode":"paginated","subagent_history_start_ordinal":3,"source":{"subagent":{"thread_spawn":{"parent_thread_id":"0199-a"}}}}"#;
    let task = r#"{"type":"agent_message","content":[{"type":"input_text","text":"x"},{"type":"encrypted_content","encrypted_content":"AAAA"}]}"#;
    let asked = r#"{"type":"item_completed","item":{"type":"UserMessage","id":"u","content":[{"type":"text","text":"Sorum"}]}}"#;
    let log = codex(0, "session_meta", head)
        + &codex(1, "event_msg", asked)
        + &codex(2, "event_msg", &said("final_answer", "Eski yanıt"))
        + &codex(3, "event_msg", r#"{"type":"task_started"}"#)
        + &codex(4, "response_item", task)
        + &codex(5, "event_msg", &said("commentary", "Bakıyorum"))
        + &codex(6, "event_msg", &said("final_answer", "Bitti"));
    let name = "sessions/2026/12/01/rollout-2026-12-01T10-00-00-0199-b.jsonl";
    let path = dir.write(name, &log);
    assert_eq!(
        thread(&dir.0.join("sessions"), "0199-b", 0),
        Some(path.clone())
    );
    assert_eq!(thread(&dir.0.join("sessions"), "0199-c", 0), None);
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    assert_eq!(news(&mut aide), ["not Bakıyorum", "yanıt Bitti"]);
    assert!(aide.sealed(), "the task cannot be read");
    // A chat of the user is none of a sub-agent.
    let own = log.replace(r#""source":{"subagent""#, r#""source":{"other""#);
    dir.write(name, &own);
    assert_eq!(thread(&dir.0.join("sessions"), "0199-b", 0), None);
}
#[test]
fn of_a_very_long_log_the_task_and_the_end_are_read() {
    let dir = Dir::new("long");
    let mut log = asks(9, "Görev");
    let block = text(&"x".repeat(60_000));
    for _ in 0..(WHOLE / 60_000 + 8) {
        let _ = write!(log, "{}", answers(8, "tool_use", &block));
    }
    log += &answers(1, "end_turn", &text("Son söz."));
    let path = dir.write("agent-a1.jsonl", &log);
    let mut aide = Aide::open(&path, &chat(Connection::Claude)).unwrap();
    let all = news(&mut aide);
    assert_eq!(all.first().unwrap(), "soru Görev");
    assert_eq!(all.last().unwrap(), "yanıt Son söz.");
    assert!(aide.cut());
    assert!(all.iter().map(String::len).sum::<usize>() < 2 * END as usize);
}
