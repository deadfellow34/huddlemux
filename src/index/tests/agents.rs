use super::*;

#[test]
fn a_sub_agent_that_goes_on_does_not_move_its_chat_in_the_list() {
    let id = cache::hash(SystemTime::now());
    let home = env::temp_dir().join(format!("ortak-place-{id}"));
    let project = home.join("claude/projects/-proje");
    fs::create_dir_all(project.join("a/subagents")).unwrap();
    let says = |hour: u32, more: &str| {
        format!(
            r#"{{"type":"assistant","sessionId":"a","cwd":"/proje",{more}"timestamp":"2026-12-20T{hour:02}:00:00.000Z","message":{{"id":"m{hour}","model":"claude-opus-4-6","usage":{{"input_tokens":5,"output_tokens":5}},"content":[{{"type":"text","text":"Tamam"}}]}}}}
"#
        )
    };
    fs::write(project.join("a.jsonl"), says(7, "")).unwrap();
    let agent = says(9, r#""isSidechain":true,"agentId":"b","#);
    fs::write(project.join("a/subagents/agent-b.jsonl"), agent).unwrap();
    let mut index = index(&home);
    scan(&mut index);
    let all = Filter {
        all: true,
        ..Default::default()
    };
    let report = index.snapshot(&all, 0, time::now());
    let chat = &report.sessions[0];
    assert_eq!((report.sessions.len(), chat.agents), (1, 1));
    assert_eq!(Some(chat.last), time::parse("2026-12-20T07:00:00Z"));
    // What it used counts all the same.
    assert_eq!(chat.usage.sub, 10);
    fs::remove_dir_all(&home).unwrap();
}
