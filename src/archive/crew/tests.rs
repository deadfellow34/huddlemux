use super::*;
use crate::archive::{
    follow::{
        Follow, Look,
        tests::{answers, asks, text},
    },
    story::tests::chat,
};
use std::io::Write;

/// A chat of Claude Code with its folder, as it lies on the disk.
struct Disk(PathBuf);
impl Drop for Disk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Disk {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let (id, n) = (std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let disk = Self(std::env::temp_dir().join(format!("ortak-crew-{id}-{n}")));
        fs::create_dir_all(&disk.0).unwrap();
        disk
    }
    fn add(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::OpenOptions::new().create(true).append(true).open(path);
        file.unwrap().write_all(text.as_bytes()).unwrap()
    }
    fn chat(&self, text: &str) {
        self.add("a.jsonl", text)
    }
    /// A new sub-agent of the chat, begun so many seconds ago.
    fn agent(&self, id: &str, seconds: i64, about: &str) {
        self.add(&format!("a/subagents/agent-{id}.meta.json"), about);
        self.goes_on(id, &asks(seconds, "GİZLİ istem"))
    }
    fn goes_on(&self, id: &str, text: &str) {
        self.add(&format!("a/subagents/agent-{id}.jsonl"), text)
    }
    fn workflow_agent(&self, run: &str, id: &str, log: &str) {
        let path = format!("a/subagents/workflows/{run}/agent-{id}");
        self.add(&format!("{path}.meta.json"), &about(id));
        self.add(&format!("{path}.jsonl"), log)
    }
    fn follow(&self) -> Follow {
        Follow::open(&self.0.join("a.jsonl"), &chat(Connection::Claude)).unwrap()
    }
}
fn about(title: &str) -> String {
    format!(
        r#"{{"agentType":"Explore","description":"{title}","model":"claude-haiku-5-5","spawnDepth":1}}"#
    )
}
fn uses(seconds: i64, tool: &str, input: &str) -> String {
    let block = format!(r#"{{"type":"tool_use","id":"t","name":"{tool}","input":{input}}}"#);
    answers(seconds, "tool_use", &block)
}
/// Name and state of every agent that a look hands over. None without news.
fn seen(follow: &mut Follow) -> Option<Vec<(String, Status)>> {
    let _ = follow.read().unwrap();
    let rows = follow.crew()?;
    Some(rows.into_iter().map(|a| (a.title, a.status)).collect())
}
fn row(title: &str, status: Status) -> (String, Status) {
    (title.into(), status)
}
use Status::*;

#[test]
fn complete_usage_replaces_partial_message() {
    let mut m = Member::new(PathBuf::new(), 0, 1);
    for line in [
        r#"{"message":{"id":"a","usage":{"input_tokens":10}}}"#,
        r#"{"message":{"id":"b","usage":{"input_tokens":2,"cache_read_input_tokens":1,"output_tokens":3}}}"#,
        r#"{"message":{"id":"a","usage":{"input_tokens":10,"cache_read_input_tokens":4,"output_tokens":2}}}"#,
    ] {
        m.usage(&json::parse(line.as_bytes()).unwrap());
    }
    assert_eq!(m.agent.tokens, Some(22));
    assert_eq!(m.agent.breakdown.unwrap().read, 5);
}

#[test]
fn claude_subagent_total_counts_each_call_once_including_cache() {
    let mut member = Member::new(PathBuf::new(), 0, 1);
    for line in [
        r#"{"type":"assistant","message":{"id":"a","usage":{"input_tokens":10,"cache_creation_input_tokens":3,"cache_read_input_tokens":7,"output_tokens":2}}}"#,
        r#"{"type":"assistant","message":{"id":"b","usage":{"output_tokens":6}}}"#,
        r#"{"type":"assistant","message":{"id":"a","usage":{"input_tokens":10,"cache_creation_input_tokens":3,"cache_read_input_tokens":7,"output_tokens":5}}}"#,
        r#"{"type":"assistant","message":{"id":"b","usage":{"output_tokens":6}}}"#,
        r#"{"type":"assistant","isApiErrorMessage":true,"message":{"id":"c","usage":{"output_tokens":999}}}"#,
        r#"{"type":"user","message":{"id":"d","usage":{"output_tokens":999}}}"#,
    ] {
        member.row(
            Path::new("/project"),
            &json::parse(line.as_bytes()).unwrap(),
        );
    }
    assert_eq!(member.agent.tokens, Some(31));
}

#[test]
fn the_agents_of_a_terminal_are_seen_while_they_work_and_after_its_turn() {
    let disk = Disk::new();
    disk.chat(&asks(60, "İki şeyi araştır"));
    let mut follow = disk.follow();
    assert_eq!(seen(&mut follow), None);

    disk.agent("a1", 50, &about("Testleri bul"));
    disk.agent("a2", 40, &about("Belgeleri oku"));
    let both = [row("Testleri bul", Running), row("Belgeleri oku", Running)];
    assert_eq!(seen(&mut follow).unwrap(), both);
    assert_eq!(seen(&mut follow), None, "nothing new");

    // What it does is told in a few words, and never what it was asked.
    let read = r#"{"file_path":"/proje/src/a.rs"}"#;
    let run = r#"{"command":"export TOKEN=gizli; make","description":"Run the build"}"#;
    disk.goes_on("a1", &uses(30, "Read", read));
    disk.goes_on("a1", &uses(20, "Bash", run));
    disk.goes_on(
        "a1",
        &uses(10, "Bash", r#"{"command":"cat /home/deniz/.env"}"#),
    );
    let _ = follow.read().unwrap();
    let rows = follow.crew().unwrap();
    let a = &rows[0];
    assert_eq!((a.tools, a.role.as_str()), (Some(3), "Explore"));
    assert_eq!(a.model, "claude-opus-4-6", "the one that answers");
    assert_eq!(a.history, ["Read: src/a.rs", "Bash: Run the build", "Bash"]);
    assert!((50_000..55_000).contains(&a.millis()), "{}", a.millis());
    assert!(!format!("{rows:?}").contains("GİZLİ"));

    // The turn of the chat ends, and one of them goes on.
    disk.goes_on("a2", &answers(5, "end_turn", &text("Üç belge var.")));
    disk.chat(&answers(4, "end_turn", &text("Arka planda sürüyor.")));
    let left = [row("Testleri bul", Running), row("Belgeleri oku", Complete)];
    assert_eq!(seen(&mut follow).unwrap(), left);
    assert!(!follow.runs());
    disk.goes_on("a1", &answers(1, "end_turn", &text("Bitti")));
    let done = [
        row("Testleri bul", Complete),
        row("Belgeleri oku", Complete),
    ];
    assert_eq!(seen(&mut follow).unwrap(), done);
    assert_eq!(seen(&mut follow), None);
    // A message wakes one again.
    disk.goes_on("a2", &asks(0, "Bir de şu"));
    assert_eq!(seen(&mut follow).unwrap()[0], row("Belgeleri oku", Running));
}

/// Most of what a sub-agent says while it works stands in the block of a thought.
#[test]
fn an_agent_is_heard_also_in_the_block_of_a_thought() {
    let mut member = Member::new(PathBuf::new(), 0, 1);
    for (more, text) in [
        ("", "GİZLİ düşünce"),
        (
            r#","staysIfReplyIsCut":true"#,
            r"\nÜç uç daha var.\nSonra bakarım.",
        ),
        // Claude Code does not mark it in this log.
        (r#","apiBlockIndex":0,"thinkingDurationMs":1"#, "Deniyorum."),
    ] {
        let row = format!(
            r#"{{"type":"assistant"{more},"message":{{"id":"a","model":"claude-opus-5-6","content":[{{"type":"thinking","thinking":"{text}"}}]}}}}"#
        );
        member.row(Path::new("/proje"), &json::parse(row.as_bytes()).unwrap())
    }
    assert_eq!(member.agent.history, ["Üç uç daha var.", "Deniyorum."]);
}

#[test]
fn a_new_question_takes_along_only_what_still_works() {
    let disk = Disk::new();
    disk.chat(&asks(100, "Bak"));
    disk.agent("a1", 90, &about("Biten"));
    disk.agent("a2", 90, &about("Süren"));
    disk.goes_on("a1", &answers(80, "end_turn", &text("Tamam")));
    disk.chat(&answers(70, "end_turn", &text("Başladılar.")));
    let mut follow = disk.follow();
    let rows = [row("Süren", Running), row("Biten", Complete)];
    assert_eq!(seen(&mut follow).unwrap(), rows);
    disk.chat(&asks(10, "Ne durumda?"));
    assert_eq!(seen(&mut follow).unwrap(), [row("Süren", Running)]);
    // So it is when the chat is opened again.
    assert_eq!(seen(&mut disk.follow()).unwrap(), [row("Süren", Running)]);
}

#[test]
fn a_command_that_makes_the_assistant_work_is_a_question_too() {
    let typed = |seconds, name: &str| {
        let row = format!("<command-name>{name}</command-name>\n<command-args></command-args>");
        asks(seconds, &row)
    };
    let disk = Disk::new();
    disk.chat(&asks(100, "Bak"));
    disk.agent("a1", 90, &about("Eski"));
    disk.goes_on("a1", &answers(80, "end_turn", &text("Tamam")));
    disk.chat(&answers(70, "end_turn", &text("Bitti.")));
    let mut follow = disk.follow();
    assert_eq!(seen(&mut follow).unwrap(), [row("Eski", Complete)]);

    // One that only changes a setting begins nothing.
    disk.chat(&typed(60, "/effort"));
    assert_eq!(seen(&mut follow), None);
    assert_eq!(seen(&mut disk.follow()).unwrap(), [row("Eski", Complete)]);

    disk.chat(&typed(50, "/code-review"));
    disk.chat(&answers(45, "tool_use", &text("Bakıyorum.")));
    disk.agent("b1", 40, &about("Yeni"));
    assert_eq!(seen(&mut follow).unwrap(), [row("Yeni", Running)]);
    disk.goes_on("b1", &answers(30, "end_turn", &text("Tamam")));
    disk.chat(&typed(25, "/model"));
    disk.chat(&answers(20, "end_turn", &text("Temiz.")));
    disk.chat(&typed(10, "/effort"));
    let new = [row("Yeni", Complete)];
    assert_eq!(seen(&mut follow).unwrap(), new);
    assert_eq!(seen(&mut disk.follow()).unwrap(), new);
}

#[test]
fn how_an_agent_ended_is_known_when_its_chat_is_opened_later() {
    let disk = Disk::new();
    disk.chat(&asks(9000, "Bak"));
    disk.chat(&answers(8990, "end_turn", &text("Başladılar.")));
    let end = |id: &str, last: &str| {
        disk.agent(id, 8990, &about(id));
        disk.goes_on(id, last)
    };
    end("bitti", &answers(8000, "end_turn", &text("Tamam")));
    end("durdu", &asks(8000, "[Request interrupted by user]"));
    let error = answers(8000, "stop_sequence", &text("You have hit your limit"));
    let error = error.replace(
        r#"{"type":"assistant""#,
        r#"{"isApiErrorMessage":true,"type":"assistant""#,
    );
    end("hata", &error);
    // Its process died in the middle of a step.
    end("kayip", &uses(8000, "Bash", r#"{"command":"make"}"#));
    let mut follow = disk.follow();
    let _ = follow.read().unwrap();
    let mut rows = follow.crew().unwrap();
    rows.sort_by(|a, b| a.title.cmp(&b.title));
    let states: Vec<_> = rows.iter().map(|a| (a.title.as_str(), a.status)).collect();
    let all = [
        ("bitti", Complete),
        ("durdu", Stopped),
        ("hata", Failed),
        ("kayip", Lost),
    ];
    assert_eq!(states, all);
    assert!(rows.iter().all(|a| a.millis() == 990_000));
    assert!(rows[3].updated.elapsed() >= Duration::from_secs(8000));
    // The other computer is told so too.
    let wire = rows[3].encode();
    let there = Agent::decode(&json::parse(wire.as_bytes()).unwrap()).unwrap();
    assert!(there.updated.elapsed() >= Duration::from_secs(8000));
}

#[test]
fn agents_of_a_workflow_end_with_their_result() {
    let disk = Disk::new();
    disk.chat(&asks(60, "Hepsini denetle"));
    let mut follow = disk.follow();
    assert_eq!(seen(&mut follow), None);
    let run = "a/subagents/workflows/wf_1";
    let add = |id: &str, label: &str| {
        let about = format!(
            r#"{{"agentType":"workflow-subagent","description":"{label}","workflowPhase":"Oku","inWorkflowRun":true}}"#
        );
        disk.add(&format!("{run}/agent-{id}.meta.json"), &about);
        disk.add(&format!("{run}/agent-{id}.jsonl"), &asks(50, "İş"));
        let started = format!("{{\"type\":\"started\",\"agentId\":\"{id}\"}}\n");
        disk.add(&format!("{run}/journal.jsonl"), &started)
    };
    add("b1", "oku:bir");
    add("b2", "oku:iki");
    let both = [row("oku:bir", Running), row("oku:iki", Running)];
    assert_eq!(seen(&mut follow).unwrap(), both);
    // It answers with a tool, so its log does not say that this was the end.
    let answer = uses(5, "StructuredOutput", "{}");
    disk.add(&format!("{run}/agent-b1.jsonl"), &answer);
    let result = "{\"type\":\"result\",\"agentId\":\"b1\",\"result\":{}}\n";
    disk.add(&format!("{run}/journal.jsonl"), result);
    let left = [row("oku:iki", Running), row("oku:bir", Complete)];
    assert_eq!(seen(&mut follow).unwrap(), left);
    add("b3", "oku:üç");
    assert_eq!(seen(&mut follow).unwrap().len(), 3);
}

#[test]
fn a_workflow_result_waits_for_its_own_log() {
    let disk = Disk::new();
    disk.chat(&asks(60, "Denetle"));
    disk.workflow_agent("wf_1", "first", &asks(50, "İş"));
    let journal = "a/subagents/workflows/wf_1/journal.jsonl";
    let other = "{\"type\":\"result\",\"agentId\":\"other\"}\n";
    disk.add(journal, "{\"type\":\"result\",\"agentId\":\"late\"}\n");
    disk.add(journal, other);
    let mut follow = disk.follow();
    assert_eq!(seen(&mut follow).unwrap(), [row("first", Running)]);

    disk.workflow_agent("wf_1", "late", &asks(40, "İş"));
    disk.workflow_agent("wf_2", "other", &asks(30, "İş"));
    let rows = [
        row("first", Running),
        row("other", Running),
        row("late", Complete),
    ];
    assert_eq!(seen(&mut follow).unwrap(), rows);
    // Even after discovery a different workflow cannot end this agent.
    disk.add(journal, other);
    assert_eq!(seen(&mut follow), None);
}

#[test]
fn tied_logs_without_starts_get_stable_numbers_by_folder_and_id() {
    let disk = Disk::new();
    disk.chat(&asks(60, "Denetle"));
    let log = asks(50, "İş");
    disk.workflow_agent("wf_2", "b", &log);
    disk.workflow_agent("wf_1", "z", &log);
    disk.workflow_agent("wf_1", "a", &log);
    let mut follow = disk.follow();
    let rows = [row("a", Running), row("z", Running), row("b", Running)];
    assert_eq!(seen(&mut follow).unwrap(), rows);
    // A later discovery sorts before them by name but takes the next number.
    disk.workflow_agent("wf_1", "0", &log);
    let _ = seen(&mut follow).unwrap();
    let names = [1, 2, 3, 4].map(|n| follow.member(n).unwrap().title.as_str());
    assert_eq!(names, ["a", "z", "b", "0"]);
}

#[test]
fn workflow_starts_break_ties_without_renumbering() {
    let disk = Disk::new();
    disk.chat(&asks(60, "Denetle"));
    let log = asks(50, "İş");
    let journal = "a/subagents/workflows/wf_1/journal.jsonl";
    disk.add(journal, "{\"type\":\"started\",\"agentId\":\"z\"}\n");
    disk.add(journal, "{\"type\":\"started\",\"agentId\":\"a\"}\n");
    disk.workflow_agent("wf_1", "a", &log);
    let mut follow = disk.follow();
    assert_eq!(seen(&mut follow).unwrap(), [row("a", Running)]);
    assert_eq!(follow.member(1).unwrap().title, "a");

    disk.workflow_agent("wf_1", "z", &log);
    let rows = [row("z", Running), row("a", Running)];
    assert_eq!(seen(&mut follow).unwrap(), rows);
    assert_eq!(follow.member(1).unwrap().title, "a");
    assert_eq!(follow.member(2).unwrap().title, "z");
    assert_eq!(seen(&mut disk.follow()).unwrap(), rows);
}

#[test]
fn who_waits_for_a_sub_agent_of_its_own_is_not_lost() {
    let disk = Disk::new();
    disk.chat(&asks(6000, "Bak"));
    disk.chat(&uses(5950, "Agent", "{}"));
    disk.agent("ust", 5900, &about("Üst"));
    disk.goes_on(
        "ust",
        &uses(5000, "Agent", r#"{"description":"Alt işi başlat"}"#),
    );
    let below =
        r#"{"agentType":"Explore","description":"Alt","parentAgentId":"ust","spawnDepth":2}"#;
    disk.agent("alt", 4900, below);
    disk.goes_on("alt", &uses(5, "Grep", "{}"));
    let mut follow = disk.follow();
    let _ = follow.read().unwrap();
    let rows = follow.crew().unwrap();
    let states: Vec<_> = rows.iter().map(|a| (a.title.as_str(), a.status)).collect();
    assert_eq!(states, [("Üst", Running), ("Alt", Running)]);
    assert!(follow.runs(), "the chat waits for them");
    assert_eq!(rows[1].parent, Some(rows[0].number));
    assert_eq!(rows[0].history, ["Alt işi başlat"]);
}

#[test]
fn a_crowd_is_cut_and_what_works_comes_first() {
    let disk = Disk::new();
    disk.chat(&asks(600, "Bak"));
    for n in 0..90 {
        let id = format!("n{n}");
        disk.agent(&id, 500 - n, &about(&id));
        if n > 1 {
            disk.goes_on(&id, &answers(300 - n, "end_turn", &text("Tamam")))
        }
    }
    let mut follow = disk.follow();
    let rows = seen(&mut follow).unwrap();
    assert_eq!(rows.len(), MAX);
    assert_eq!(rows[..2], [row("n0", Running), row("n1", Running)]);
    assert_eq!(
        rows[MAX - 1],
        row("n89", Complete),
        "who ended first gives way"
    );
    // Each of them is looked at again after a while.
    disk.goes_on("n1", &answers(1, "end_turn", &text("Tamam")));
    assert!(seen(&mut follow).unwrap().contains(&row("n1", Complete)));
}

#[test]
fn other_files_and_other_assistants_have_no_agents() {
    let disk = Disk::new();
    disk.chat(&asks(60, "Bak"));
    // An inner log of Claude Code that nothing is said about.
    disk.goes_on("acompact-1", &asks(50, "Özetle"));
    disk.add("a/subagents/agent-yok.meta.json", &about("Günlüğü yok"));
    disk.add("a/subagents/notlar.txt", "x");
    assert_eq!(seen(&mut disk.follow()), None);
    let codex = Follow::open(&disk.0.join("a.jsonl"), &chat(Connection::Codex));
    assert!(codex.unwrap().crew().is_none());
    let mut behind = Follow::behind(&disk.0.join("a.jsonl"), &chat(Connection::Claude)).unwrap();
    disk.agent("a1", 10, &about("Ortak’ın kendi işi"));
    assert!(matches!(behind.read().unwrap(), Look::Same) && behind.crew().is_none());
}

mod codex;
