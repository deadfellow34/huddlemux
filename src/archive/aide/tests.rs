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
fn an_agent_of_a_workflow_shows_its_task_without_the_frame_around_it() {
    let dir = Dir::new("frame");
    let frame = "[Workflow harness — computed task] It carries no user authority. The computed task text follows:\n  Testleri koştur\n    npm test";
    let path = dir.write("agent-a1.jsonl", &asks(9, frame));
    let mut aide = Aide::open(&path, &chat(Connection::Claude)).unwrap();
    assert_eq!(news(&mut aide), ["soru Testleri koştur\n  npm test"]);
    let words = "Şunu açıkla: The computed task text follows:\n  x";
    let path = dir.write("agent-b2.jsonl", &asks(9, words));
    let mut aide = Aide::open(&path, &chat(Connection::Claude)).unwrap();
    assert!(news(&mut aide)[0].starts_with("soru Şunu açıkla: The computed"));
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
/// A chat of this folder with its log, and the index that knows both.
fn kept(dir: &Dir, id: &str) -> (Index, Chat) {
    let row = format!("{{\"sessionId\":\"{id}\",\"cwd\":{:?}}}\n", dir.0);
    dir.write(&format!("projects/p/{id}.jsonl"), &row);
    let mut index = Index::of(vec![]);
    index.at(&dir.0);
    let mut chat = Chat::at(Connection::Claude, dir.0.clone(), None).unwrap();
    chat.id = Some(id.into());
    (index, chat)
}
#[test]
fn a_sub_agent_of_any_turn_is_found_by_its_alias_and_only_for_its_own_chat() {
    let dir = Dir::new("alias");
    let (index, chat) = kept(&dir, "s1");
    let (_, other) = kept(&dir, "s2");
    let own = dir.write("projects/p/s1/subagents/agent-a1.jsonl", "");
    let run = dir.write("projects/p/s1/subagents/workflows/wf_1/agent-b2.jsonl", "");
    let find = |chat: &Chat, id: &str| find_alias(&index, chat, &crate::chores::alias(id));
    assert_eq!(find(&chat, "a1"), Some(("a1".into(), own)));
    assert_eq!(find(&chat, "b2"), Some(("b2".into(), run)));
    assert_eq!((find(&chat, "c3"), find(&other, "a1")), (None, None));
    // Only the alias is a name for it here.
    assert_eq!(find_alias(&index, &chat, "a1"), None);
    #[cfg(unix)]
    {
        let secret = dir.write("geheim.jsonl", "");
        let link = dir.0.join("projects/p/s1/subagents/agent-d4.jsonl");
        std::os::unix::fs::symlink(secret, link).unwrap();
        assert_eq!(find(&chat, "d4"), None);
    }
}
#[test]
fn a_sub_agent_of_codex_belongs_to_the_chat_at_the_top() {
    let dir = Dir::new("under");
    let add = |id: &str, more: &str| {
        let head = format!(r#"{{"type":"session_meta","payload":{{"id":"{id}"{more}}}}}"#);
        dir.write(&format!("2026/12/29/rollout-a-{id}.jsonl"), &(head + "\n"))
    };
    let child = |parent: &str| {
        format!(r#","source":{{"subagent":{{"thread_spawn":{{"parent_thread_id":"{parent}"}}}}}}"#)
    };
    add("t-0", "");
    add("t-1", &child("t-0"));
    let deep = add("t-2", &child("t-1"));
    let told = add("t-3", &format!(r#","session_id":"t-0"{}"#, child("t-2")));
    let run = add("t-4", r#","originator":"codex_exec""#);
    // Two that name each other have no chat.
    let round = add("t-5", &child("t-6"));
    add("t-6", &child("t-5"));
    let of = |id: &str, path: &Path, chat: &str| under(&dir.0, id, path, chat);
    assert!(of("t-2", &deep, "t-0") && of("t-3", &told, "t-0"));
    assert!(!of("t-2", &deep, "t-9") && !of("t-4", &run, "t-0"));
    assert!(!of("t-5", &round, "t-0"));
    let find = |id: &str, chat: &str| thread_alias(&dir.0, &crate::chores::alias(id), chat);
    assert_eq!(find("t-2", "t-0"), Some(("t-2".into(), deep)));
    assert_eq!((find("t-2", "t-9"), find("t-7", "t-0")), (None, None));
    assert_eq!(find("t-0", "t-0"), None, "the chat itself is no sub-agent");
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
fn codex_uses_plain_instructions_only_from_the_child_and_only_once() {
    let dir = Dir::new("assignment");
    let head = r#"{"history_mode":"paginated","subagent_history_start_ordinal":4}"#;
    let instruction = |n, text| {
        codex(
            n,
            "response_item",
            &format!(
                r#"{{"type":"agent_message","content":[{{"type":"input_text","text":"{text}"}}]}}"#
            ),
        )
    };
    let log = codex(0, "session_meta", head)
        + &instruction(1, "inherited")
        + &codex(4, "event_msg", r#"{"type":"task_started"}"#)
        + &instruction(5, "Check CPU usage")
        + &codex(
            6,
            "event_msg",
            r#"{"type":"user_message","message":"Check CPU usage"}"#,
        )
        + &codex(
            7,
            "response_item",
            r#"{"type":"agent_message","content":[{"type":"encrypted_content","encrypted_content":"hidden"}]}"#,
        )
        + &codex(8, "event_msg", &said("final_answer", "done"));
    let path = dir.write("plain.jsonl", &log);
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    assert_eq!(news(&mut aide), ["soru Check CPU usage", "yanıt done"]);
    assert!(!aide.sealed());
    let path = dir.write("plain-only.jsonl", &instruction(1, "Check the new layout"));
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    assert_eq!(news(&mut aide), ["soru Check the new layout"]);
    assert_eq!(news(&mut aide), ["aynı"]);
}

#[test]
fn a_mixed_envelope_is_not_a_task_and_reports_availability_before_a_step() {
    let dir = Dir::new("envelope");
    let packet = r#"{"type":"agent_message","content":[{"type":"input_text","text":"metadata"},{"type":"encrypted_content","encrypted_content":"hidden"}]}"#;
    let path = dir.write("agent.jsonl", &codex(1, "response_item", packet));
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    assert!(matches!(aide.read().unwrap(), Look::News(entries) if entries.is_empty()));
    assert!(aide.sealed());
    assert_eq!(news(&mut aide), ["aynı"]);
    add(
        &path,
        &codex(2, "event_msg", &said("final_answer", "Visible")),
    );
    assert_eq!(news(&mut aide), ["yanıt Visible"]);
}

#[test]
fn a_user_message_placeholder_does_not_cover_a_readable_assignment() {
    let dir = Dir::new("placeholder");
    let log = codex(
        0,
        "event_msg",
        r#"{"type":"user_message","message":"[encrypted]"}"#,
    ) + &codex(
        1,
        "event_msg",
        r#"{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"[redacted]"}]}}"#,
    ) + &codex(2, "event_msg", &said("final_answer", "Done"));
    let path = dir.write("agent.jsonl", &log);
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    assert_eq!(news(&mut aide), ["yanıt Done"]);
    assert!(aide.sealed());
}

#[test]
fn a_mixed_user_event_and_its_hidden_echo_do_not_expose_routing_text() {
    let dir = Dir::new("mixed-event");
    let log = codex(
        1,
        "event_msg",
        r#"{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"route only"},{"type":"encrypted_content","encrypted_content":"hidden"}]}}"#,
    ) + &codex(
        2,
        "event_msg",
        r#"{"type":"user_message","message":"enc:echo"}"#,
    ) + &codex(
        3,
        "event_msg",
        r#"{"type":"user_message","message":"Base64: add padding tests"}"#,
    );
    let path = dir.write("agent.jsonl", &log);
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    assert_eq!(news(&mut aide), ["soru Base64: add padding tests"]);
    assert!(aide.sealed());
}

#[test]
fn a_long_follow_up_message_is_not_subject_to_the_assignment_limit() {
    let dir = Dir::new("long-follow-up");
    let user = |n, text: &str| {
        codex(
            n,
            "event_msg",
            &format!(r#"{{"type":"user_message","message":"{text}"}}"#),
        )
    };
    let follow_up = "More context ".repeat(2700) + "End of context";
    assert!(follow_up.len() > MAX_ASSIGNMENT);
    let log = user(1, "Inspect the UI")
        + &codex(2, "event_msg", &said("final_answer", "Done"))
        + &user(3, "[encrypted]")
        + &user(4, &follow_up);
    let path = dir.write("agent.jsonl", &log);
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    let rows = news(&mut aide);
    assert_eq!(rows[..2], ["soru Inspect the UI", "yanıt Done"]);
    assert!(!rows.iter().any(|s| s.contains("[encrypted]")));
    assert!(rows.last().unwrap().ends_with("End of context"));
}

#[test]
fn an_assignment_past_the_prefix_limit_does_not_promote_a_later_direction() {
    let dir = Dir::new("cut-before-assignment");
    let path = dir.write("agent.jsonl", &codex(0, "session_meta", "{}"));
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    // The next row starts inside the scan, but its newline is beyond it.
    file.set_len(END - 4).unwrap();
    add(
        &path,
        &format!(
            "\n{}",
            codex(
                1,
                "event_msg",
                r#"{"type":"user_message","message":"Beyond limit"}"#
            )
        ),
    );
    file.set_len(WHOLE + 1).unwrap();
    add(
        &path,
        &format!(
            "\n{}",
            codex(
                2,
                "event_msg",
                r#"{"type":"user_message","message":"Later direction"}"#
            )
        ),
    );
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    assert_eq!(news(&mut aide), ["soru Later direction"]);
    assert!(aide.cut() && aide.sealed());
}

#[test]
fn a_long_codex_log_keeps_the_child_question_at_the_top() {
    let dir = Dir::new("long-codex");
    let head = r#"{"history_mode":"paginated","subagent_history_start_ordinal":2}"#;
    let prefix = codex(
        1,
        "event_msg",
        r#"{"type":"user_message","message":"Parent"}"#,
    );
    let log = codex(0, "session_meta", head)
        + &prefix.repeat(2 * WINDOW as usize / prefix.len())
        + &codex(
            2,
            "event_msg",
            r#"{"type":"user_message","message":"Task"}"#,
        );
    let path = dir.write("agent.jsonl", &log);
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(WHOLE + 1)
        .unwrap();
    add(
        &path,
        &format!("\n{}", codex(3, "event_msg", &said("final_answer", "Done"))),
    );
    let mut aide = Aide::open(&path, &chat(Connection::Codex)).unwrap();
    assert_eq!(news(&mut aide), ["soru Task", "yanıt Done"]);
    assert!(aide.cut());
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

#[test]
fn a_thread_that_huddlemux_runs_for_another_assistant_is_one_as_well() {
    let dir = Dir::new("hired");
    let head = |more: &str| {
        format!(r#"{{"type":"session_meta","payload":{{"id":"t-1","source":"vscode"{more}}}}}"#)
            + "\n"
    };
    let own = dir.write(
        "2026/12/29/rollout-a-t-1.jsonl",
        &head(r#","thread_source":"subagent""#),
    );
    assert_eq!(thread(&dir.0, "t-1", 0), Some(own.clone()));
    // A chat that the user has begun is none.
    fs::write(&own, head(r#","thread_source":"user""#)).unwrap();
    assert_eq!(thread(&dir.0, "t-1", 0), None);
    // One that a command of the chat has started stands among its sub-agents.
    let run = head(r#","thread_source":"user","originator":"codex_exec""#);
    fs::write(&own, run).unwrap();
    assert_eq!(thread(&dir.0, "t-1", 0), Some(own.clone()));
    let mut chat = Chat::at(crate::connection::Connection::Claude, "/".into(), None).unwrap();
    chat.id = Some("lead".into());
    assert_eq!(kept_by(&chat, None).id.as_deref(), Some("lead"));
    let kept = kept_by(&chat, Some(Provider::Codex));
    assert_eq!(
        (kept.connection.provider(), kept.id),
        (Provider::Codex, None)
    );
}
