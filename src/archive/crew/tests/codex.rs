use super::*;

const ROOT: &str = "sessions/2026/01/01/rollout-root.jsonl";
const CHILD: &str = "sessions/2026/01/01/rollout-child.jsonl";
const START: &str =
    "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\",\"turn_id\":\"active\"}}\n";
const END: &str = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n";

fn header(id: &str, parent: &str) -> String {
    format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"session_id\":\"root\",\"source\":{{\"subagent\":{{\"thread_spawn\":{{\"parent_thread_id\":\"{parent}\",\"agent_role\":\"reviewer\",\"agent_nickname\":\"{id}\"}}}}}}}}}}\n"
    )
}

impl Disk {
    fn codex(&self, id: &str) -> Follow {
        let mut chat = chat(Connection::Codex);
        chat.id = Some(id.to_owned());
        Follow::open(&self.0.join(ROOT), &chat).unwrap()
    }
    fn root(&self) {
        self.add(
            ROOT,
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"root\",\"source\":\"cli\"}}\n",
        );
        self.add(ROOT, START);
    }
}

#[test]
fn only_a_chain_of_codex_spawn_records_reaches_the_open_thread() {
    let disk = Disk::new();
    disk.root();
    let mut follow = disk.codex("root");
    assert_eq!(seen(&mut follow), None);
    let add = |id, parent| {
        let file = format!("sessions/2026/01/01/rollout-{id}.jsonl");
        disk.add(&file, &(header(id, parent) + START))
    };
    add("other", "unrelated");
    add("orphan", "");
    add("nested", "child");
    add("cycle", "cycle");
    assert_eq!(seen(&mut follow), None);
    assert!(follow.member(1).is_none());

    // A log can appear before its header has fully arrived.
    let head = header("child", "root");
    disk.add(CHILD, &head[..30]);
    assert_eq!(seen(&mut follow), None);
    disk.add(CHILD, &head[30..]);
    disk.add(CHILD, START);
    let rows = follow.crew().unwrap();
    assert_eq!(rows.len(), 2);
    let child = rows.iter().find(|a| a.id() == "child").unwrap();
    let nested = rows.iter().find(|a| a.id() == "nested").unwrap();
    assert_eq!(child.parent, None);
    assert_eq!(nested.parent, Some(child.number));
    assert_eq!(child.role, "reviewer");
    assert_eq!(child.status, Running);
    assert_eq!(follow.member(nested.number).unwrap().id(), "nested");
    assert_eq!(seen(&mut follow), None);
    assert_eq!(seen(&mut disk.codex("unrelated")), None);
}

#[test]
fn codex_progress_ignores_copied_history_and_private_instructions() {
    let disk = Disk::new();
    disk.root();
    let head = header("child", "root").replace(
        "\"session_id\"",
        "\"subagent_history_start_ordinal\":4,\"session_id\"",
    );
    disk.add(CHILD, &head);
    let add = |ordinal, kind: &str, payload: &str| {
        disk.add(
            CHILD,
            &format!("{{\"ordinal\":{ordinal},\"type\":\"{kind}\",\"payload\":{payload}}}\n"),
        )
    };
    add(1, "turn_context", r#"{"model":"inherited"}"#);
    add(
        2,
        "response_item",
        r#"{"type":"function_call","call_id":"x","name":"apply_patch"}"#,
    );
    add(3, "event_msg", r#"{"type":"task_complete"}"#);
    add(4, "event_msg", r#"{"type":"turn_started","turn_id":"t"}"#);
    add(
        5,
        "response_item",
        r#"{"type":"agent_message","content":[{"type":"input_text","text":"hidden assignment"}]}"#,
    );
    add(
        6,
        "event_msg",
        r#"{"type":"user_message","message":"hidden prompt"}"#,
    );
    add(
        7,
        "response_item",
        r#"{"type":"function_call","call_id":"c","name":"exec_command","arguments":"hidden arguments"}"#,
    );
    add(
        8,
        "event_msg",
        r#"{"type":"item_completed","item":{"type":"CommandExecution","id":"c","command":["hidden command"]}}"#,
    );
    add(
        9,
        "event_msg",
        r#"{"type":"token_count","info":{"total_token_usage":{"total_tokens":90}}}"#,
    );
    let mut follow = disk.codex("root");
    follow.read().unwrap();
    let rows = follow.crew().unwrap();
    let agent = &rows[0];
    assert_eq!(agent.model, "");
    assert_eq!(agent.status, Running);
    assert_eq!(agent.tools, Some(1));
    assert_eq!(agent.history, ["Komut"]);
    assert_eq!(agent.tokens, Some(90));
    assert!(!agent.encode().contains("hidden"));
    assert_eq!(agent.assignment(), None);
    assert!(follow.crew().is_none());

    disk.add(ROOT, END);
    add(10, "turn_context", r#"{"model":"tiny","effort":"high"}"#);
    add(
        11,
        "event_msg",
        r#"{"type":"turn_aborted","turn_id":"old"}"#,
    );
    for n in [12, 13] {
        add(
            n,
            "token_usage_record",
            r#"{"thread_id":"child","response_id":"r","usage":{"input_tokens":20,"output_tokens":4}}"#,
        )
    }
    add(
        14,
        "token_usage_record",
        r#"{"thread_id":"other","response_id":"z","usage":{"total_tokens":888}}"#,
    );
    follow.read().unwrap();
    assert!(!follow.runs());
    let rows = follow.crew().unwrap();
    let agent = &rows[0];
    assert_eq!(agent.status, Running);
    assert_eq!(agent.model, "tiny");
    assert_eq!(agent.effort, "high");
    assert_eq!(agent.tokens, Some(24));

    add(15, "event_msg", r#"{"type":"turn_aborted","turn_id":"t"}"#);
    assert_eq!(seen(&mut follow).unwrap(), [row("child", Stopped)]);
    add(
        16,
        "event_msg",
        r#"{"type":"task_started","turn_id":"next"}"#,
    );
    assert_eq!(seen(&mut follow).unwrap(), [row("child", Running)]);
    for n in [17, 18] {
        add(
            n,
            "token_usage_record",
            r#"{"thread_id":"child","turn_id":"t","response_id":"later","model":"old","usage":{"input_tokens":9,"output_tokens":1}}"#,
        );
    }
    follow.read().unwrap();
    let rows = follow.crew().unwrap();
    assert_eq!(rows[0].tokens, Some(34));
    assert_eq!(rows[0].model, "tiny");
    assert_eq!(rows[0].status, Running);
    add(
        19,
        "event_msg",
        r#"{"type":"task_complete","turn_id":"next"}"#,
    );
    assert_eq!(seen(&mut follow).unwrap(), [row("child", Complete)]);
}

#[test]
fn a_resumed_codex_chat_finds_children_in_todays_folder() {
    let disk = Disk::new();
    disk.root();
    let mut follow = disk.codex("root");
    assert_eq!(seen(&mut follow), None);
    let (year, month, day) = time::civil(time::day(time::now()));
    let path = format!("sessions/{year}/{month:02}/{day:02}/rollout-child.jsonl");
    disk.add(&path, &(header("child", "root") + START));
    assert_eq!(seen(&mut follow).unwrap(), [row("child", Running)]);
}
