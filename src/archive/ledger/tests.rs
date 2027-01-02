use super::*;
use std::{
    fs,
    io::Write,
    sync::atomic::{AtomicU64, Ordering},
};

/// 2026-12-20, 07:40:00.
const AT: i64 = 1_797_752_400;
const LONG: Duration = Duration::from_secs(60);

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
            "ortak-ledger-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn log(&self) -> PathBuf {
        self.0.join("a1.jsonl")
    }
    fn add(&self, path: &Path, rows: &[String]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut options = fs::OpenOptions::new();
        let mut file = options.create(true).append(true).open(path).unwrap();
        file.write_all((rows.join("\n") + "\n").as_bytes()).unwrap();
    }
}
fn chat(provider: Provider) -> Chat {
    Chat::new(provider, None).unwrap()
}
fn at(seconds: i64) -> String {
    let (m, s) = (40 + seconds / 60, seconds % 60);
    let (h, m) = (7 + m / 60, m % 60);
    format!(r#""timestamp":"2026-12-20T{h:02}:{m:02}:{s:02}.250Z""#)
}
fn asks(seconds: i64, text: &str) -> String {
    format!(
        r#"{{"type":"user","message":{{"role":"user","content":"{text}"}},{},"sessionId":"a1"}}"#,
        at(seconds)
    )
}
fn result(seconds: i64) -> String {
    format!(
        r#"{{"type":"user","message":{{"content":[{{"tool_use_id":"t","type":"tool_result","content":"tamam"}}]}},{},"sessionId":"a1"}}"#,
        at(seconds)
    )
}
/// A record of an answer: the id of the call to the model, its output, and a tool.
fn says(seconds: i64, id: &str, output: u64, tool: &str) -> String {
    let part = match tool {
        "" => r#"{"type":"text","text":"Oldu."}"#.into(),
        _ => format!(r#"{{"type":"tool_use","id":"{id}-{tool}","name":"{tool}","input":{{}}}}"#),
    };
    format!(
        r#"{{"type":"assistant","message":{{"id":"{id}","model":"claude-opus-5-6","content":[{part}],"usage":{{"input_tokens":10,"cache_read_input_tokens":1000,"cache_creation_input_tokens":100,"output_tokens":{output}}}}},{},"sessionId":"a1"}}"#,
        at(seconds)
    )
}

#[test]
fn a_chat_of_claude_is_added_up_with_its_sub_agents() {
    let logs = Logs::new();
    let log = logs.log();
    logs.add(
        &log,
        &[
            asks(0, "İlk soru"),
            // One call stands there once for each part of its answer.
            says(4, "m1", 1, "Bash"),
            says(5, "m1", 50, "mcp__depo__ara"),
            result(15),
            says(20, "m2", 30, ""),
            // Nobody works between two questions.
            asks(1000, "İkinci soru"),
            says(1005, "m3", 20, "Bash"),
            // Nor while the user is asked.
            says(1006, "m4", 5, "AskUserQuestion"),
            result(1500),
            says(1502, "m5", 5, ""),
        ],
    );
    let sub = log.with_extension("").join("subagents/agent-x.jsonl");
    // It began with a copy of the chat, whose calls and tools count once.
    logs.add(&sub, &[says(4, "m1", 1, "Bash"), says(10, "s1", 7, "Read")]);
    // The journal of a workflow is no sub-agent.
    let journal = log
        .with_extension("")
        .join("subagents/workflows/w/journal.jsonl");
    logs.add(&journal, &[r#"{"type":"started"}"#.into()]);
    let mut ledgers = Ledgers::default();
    let told = ledgers.read(&log, &chat(Provider::Claude), LONG).unwrap();
    assert!(told.whole);
    let (t, calls) = (told.stats.tokens, 6);
    assert_eq!(
        (t.input, t.read, t.write, t.output),
        (1110 * calls, 1000 * calls, 100 * calls, 117)
    );
    assert_eq!((told.stats.sub, told.agents), (1117, 1));
    assert!(told.stats.usd > 0. && !told.stats.unpriced);
    let tools: Vec<_> = told.tools.iter().map(|(n, c)| (n.as_str(), *c)).collect();
    let all = [("Bash", 2), ("AskUserQuestion", 1), ("Read", 1), ("ara", 1)];
    assert_eq!((tools, told.calls()), (all.to_vec(), 5));
    assert_eq!(told.seconds, 20 + 6 + 2);
    let turns: Vec<_> = told
        .turns
        .iter()
        .map(|t| (t.at - AT, t.stats.tokens.output, t.tools))
        .collect();
    // What the sub-agent did belongs to the turn that it ran in.
    assert_eq!(turns, [(0, 87, 3), (1000, 30, 2)]);
    // The heaviest one stands first, with what was asked in it.
    let words = [(AT, "İlk soru".into()), (AT + 1000, "İkinci soru".into())];
    assert_eq!(told.words, words);
    // The next look reads only what is new.
    logs.add(&log, &[asks(2000, "Üç"), says(2003, "m6", 9, "")]);
    let told = ledgers.read(&log, &chat(Provider::Claude), LONG).unwrap();
    assert_eq!(told.stats.tokens.output, 126);
    assert_eq!((told.turns.len(), told.seconds), (3, 31));
}

#[test]
fn the_heaviest_turns_leave_out_empty_ones_and_keep_the_order_of_equals() {
    let turns = [0, 3, 3, 1, 9, 5, 0, 5, 3, 8].map(|n| {
        let mut turn = Turn::default();
        turn.stats.tokens.total = n;
        turn
    });
    assert_eq!(heaviest(&turns, 5), [4, 9, 5, 7, 1]);
    assert_eq!(heaviest(&turns[..3], 5), [1, 2]);
    assert!(heaviest(&turns[..1], 5).is_empty() && heaviest(&turns, 0).is_empty());
}

#[test]
fn a_turn_is_named_by_what_the_user_wrote_and_not_by_what_was_handed_over() {
    use crate::{connection::Connection, handoff::Transfer};
    let rows = [(true, "Eski soru"), (false, "Eski yanıt")];
    let sent = Transfer::preview(Connection::Codex, String::new(), None, 0, 2, |i| rows[i]);
    let text = format!("{}\n  Şimdi sen sürdür\nve bitir", sent.prefix);
    assert_eq!(opening(&text), "Şimdi sen sürdür\nve bitir");
    let talk = crate::handoff::headed("Eski", "Codex");
    assert_eq!(opening(&format!("Buna bak\n{talk}\nalıntı")), "Buna bak");
    assert_eq!(opening(&"ş".repeat(400)).chars().count(), 400);
}

#[test]
fn a_look_that_is_too_short_goes_on_later() {
    let logs = Logs::new();
    let log = logs.log();
    logs.add(&log, &[asks(0, "Soru"), says(4, "m1", 50, "Bash")]);
    let mut ledgers = Ledgers::default();
    let chat = chat(Provider::Claude);
    let told = ledgers.read(&log, &chat, Duration::ZERO).unwrap();
    assert!(!told.whole && told.stats.count == 0);
    let told = ledgers.read(&log, &chat, LONG).unwrap();
    assert!(told.whole && told.stats.count == 1);
    // A chat without an id has used nothing.
    assert!(ledgers.look(&chat, LONG).is_none());
}

#[test]
fn a_chat_of_codex_is_added_up() {
    let logs = Logs::new();
    let log = logs.log();
    let row = |seconds, kind: &str, payload: &str| {
        format!(r#"{{{},"type":"{kind}","payload":{payload}}}"#, at(seconds))
    };
    let used = |seconds, output| {
        row(
            seconds,
            "event_msg",
            &format!(
                r#"{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":100,"cached_input_tokens":60,"output_tokens":{output},"total_tokens":{}}}}}}}"#,
                100 + output
            ),
        )
    };
    let asks = |seconds, text| {
        let text = format!(r#"{{"type":"user_message","message":"{text}"}}"#);
        row(seconds, "event_msg", &text)
    };
    logs.add(
        &log,
        &[
            row(0, "session_meta", r#"{"id":"a1","cwd":"/tmp"}"#),
            row(1, "turn_context", r#"{"model":"gpt-6.2-sol"}"#),
            asks(1, "Bir"),
            row(
                2,
                "event_msg",
                r#"{"type":"item_completed","item":{"type":"UserMessage","content":[{"text":"Bir"}]}}"#,
            ),
            row(
                5,
                "response_item",
                r#"{"type":"function_call","name":"exec_command","call_id":"c"}"#,
            ),
            row(9, "response_item", r#"{"type":"function_call_output"}"#),
            used(10, 40),
            row(500, "turn_context", r#"{"model":"gpt-6.2-sol"}"#),
            asks(500, "İki"),
            used(504, 70),
        ],
    );
    let mut ledgers = Ledgers::default();
    let told = ledgers.read(&log, &chat(Provider::Codex), LONG).unwrap();
    assert_eq!(
        (told.stats.tokens.total, told.stats.tokens.output),
        (170, 70)
    );
    assert_eq!(told.tools, [("exec_command".to_owned(), 1)]);
    let turns: Vec<_> = told.turns.iter().map(|t| (t.at - AT, t.tools)).collect();
    assert_eq!(turns, [(1, 1), (500, 0)]);
    assert_eq!(told.turns[1].stats.tokens.output, 30);
    assert_eq!(told.seconds, 8 + 4 + 1);
}

#[test]
fn a_question_with_large_pictures_begins_its_own_turn() {
    let logs = Logs::new();
    let log = logs.log();
    let picture = asks(1000, &"x".repeat(RECORD));
    let result = result(1010).replace(
        "\"content\":",
        &format!("\"data\":\"{}\",\"content\":", "y".repeat(RECORD)),
    );
    assert!(result.len() > RECORD);
    logs.add(
        &log,
        &[
            asks(0, "Bir"),
            says(5, "m1", 10, ""),
            picture,
            says(1007, "m2", 20, "Bash"),
            result,
        ],
    );
    let told = Ledgers::default()
        .read(&log, &chat(Provider::Claude), LONG)
        .unwrap();
    let turns: Vec<_> = told
        .turns
        .iter()
        .map(|t| (t.at - AT, t.stats.tokens.output))
        .collect();
    assert_eq!(turns, [(0, 10), (1000, 20)]);
    assert_eq!(told.seconds, 5 + 7 + 3);
}

#[test]
fn a_question_is_told_with_all_of_its_lines_also_beside_large_pictures() {
    let logs = Logs::new();
    let log = logs.log();
    let asked = "Bunu \"düzelt\":\n\n  1. ilk iş\n  2. son iş \\";
    let data = "y".repeat(RECORD);
    let parts = format!(
        r#"[{{"type":"image","source":{{"type":"base64","data":"{data}"}}}},{{"type":"text","text":{}}}]"#,
        crate::json::quote(asked)
    );
    let plain = asks(0, "yer tutucu");
    let quoted = crate::json::quote("yer tutucu");
    assert!(plain.contains(&quoted), "{plain}");
    let pictured = asks(1000, "yer tutucu").replace(&quoted, &parts);
    assert!(pictured.len() > RECORD);
    logs.add(
        &log,
        &[
            plain.replace(&quoted, &crate::json::quote(asked)),
            says(5, "m1", 10, ""),
            pictured,
            says(1007, "m2", 20, ""),
        ],
    );
    let told = Ledgers::default()
        .read(&log, &chat(Provider::Claude), LONG)
        .unwrap();
    let words: Vec<_> = told
        .words
        .iter()
        .map(|(at, words)| (at - AT, &**words))
        .collect();
    assert_eq!(words, [(1000, asked), (0, asked)]);
    let long = asked_words(&"a".repeat(WORDS + 5));
    assert!(long.ends_with("a…") && long.chars().count() == WORDS + 1);
    // Codex has the pictures behind the words.
    let codex = format!(
        r#"{{"type":"user_message","message":{},"images":["{}"]}}"#,
        crate::json::quote(asked),
        "z".repeat(9)
    );
    assert_eq!(
        beside_pictures(&codex, Provider::Codex).as_deref(),
        Some(asked)
    );
}

/// What an older Codex wrote counts still, and a copy of another chat never.
#[test]
fn codex_counts_older_rows_and_no_copied_ones() {
    let row = |seconds, kind: &str, payload: &str| {
        format!(r#"{{{},"type":"{kind}","payload":{payload}}}"#, at(seconds))
    };
    let used = |n: u64| format!(r#"{{"input_tokens":{n},"output_tokens":0,"total_tokens":{n}}}"#);
    let count = |seconds, all: u64, last: u64| {
        let info = format!(
            r#"{{"total_token_usage":{},"last_token_usage":{}}}"#,
            used(all),
            used(last)
        );
        row(
            seconds,
            "event_msg",
            &format!(r#"{{"type":"token_count","info":{info}}}"#),
        )
    };
    let record = |seconds, owner: &str, id: &str, n| {
        let body = format!(
            r#"{{"thread_id":"{owner}","response_id":"{id}","usage":{}}}"#,
            used(n)
        );
        row(seconds, "token_usage_record", &body)
    };
    let total = |rows: &[String]| {
        let logs = Logs::new();
        let log = logs.log();
        logs.add(&log, rows);
        let told = Ledgers::default().read(&log, &chat(Provider::Codex), LONG);
        told.unwrap().stats.tokens.total
    };
    let meta = row(0, "session_meta", r#"{"id":"a1","cwd":"/tmp"}"#);
    let rows = [
        meta,
        count(5, 100, 100),
        count(9, 150, 50),
        // From here on it is another Codex, which writes both.
        record(100, "a1", "r1", 7),
        count(101, 157, 7),
        record(110, "a1", "r2", 8),
        count(111, 165, 8),
    ];
    assert_eq!(total(&rows), 150 + 7 + 8);

    let fork = row(
        0,
        "session_meta",
        r#"{"id":"b1","forked_from_id":"a1","cwd":"/tmp"}"#,
    );
    let copies = [fork, count(0, 100, 100), count(1, 150, 50)];
    // Its counter goes on from that of the other chat, or it starts afresh.
    for first in [count(30, 170, 20), count(30, 20, 20)] {
        assert_eq!(total(&[&copies[..], &[first]].concat()), 20);
    }
    let both = [count(30, 170, 20), count(40, 200, 30)];
    assert_eq!(total(&[&copies[..], &both].concat()), 50);
    // A newer one copies records of the other chat, and its own ones count.
    let new = [
        record(1, "a1", "r1", 7),
        count(20, 157, 7),
        record(30, "b1", "r3", 9),
        count(31, 166, 9),
    ];
    assert_eq!(total(&[&copies[..], &new].concat()), 9);
}

/// `ORTAK_TRY_LOG` names a real log, which is only read.
#[test]
#[ignore = "needs a real log"]
fn a_real_log_is_added_up_in_time() {
    let log = PathBuf::from(std::env::var_os("ORTAK_TRY_LOG").unwrap());
    let mut ledgers = Ledgers::default();
    for _ in 0..2 {
        let since = Instant::now();
        let told = ledgers.read(&log, &chat(Provider::Claude), LONG).unwrap();
        let tools = &told.tools[..told.tools.len().min(12)];
        println!(
            "{:?} whole {} {:?} agents {} seconds {} turns {} {tools:?}",
            since.elapsed(),
            told.whole,
            told.stats,
            told.agents,
            told.seconds,
            told.turns.len(),
        );
    }
}

#[test]
fn resumed_codex_chat_counts_child_only_once_without_its_inherited_history() {
    let logs = Logs::new();
    let main = logs.0.join("sessions/2026/09/01/rollout-root.jsonl");
    let (y, m, d) = crate::time::civil(crate::time::day(AT));
    let folder = logs.0.join(format!("sessions/{y}/{m:02}/{d:02}"));
    let child = folder.join("rollout-child.jsonl");
    let mut chat = chat(Provider::Codex);
    chat.id = Some("root".into());
    logs.add(&main, &[
        r#"{"type":"session_meta","payload":{"id":"root"}}"#.into(),
        format!(r#"{{{},"type":"event_msg","payload":{{"type":"user_message","message":"hi"}}}}"#, at(0)),
        format!(r#"{{{},"type":"token_usage_record","payload":{{"thread_id":"root","response_id":"parent-call","usage":{{"input_tokens":100}}}}}}"#, at(1)),
    ]);
    let mut books = Ledgers::default();
    let first = books.read(&main, &chat, LONG).unwrap();
    assert_eq!(first.stats.tokens.total, 100);
    let header = r#"{"type":"session_meta","payload":{"id":"child","session_id":"root","thread_source":"subagent","subagent_history_start_ordinal":3}}"#;
    let rows = [
        header.to_owned(),
        format!(
            r#"{{{},"ordinal":1,"type":"response_item","payload":{{"type":"function_call","name":"inherited"}}}}"#,
            at(1)
        ),
        format!(
            r#"{{{},"ordinal":2,"type":"token_usage_record","payload":{{"response_id":"old","usage":{{"input_tokens":900}}}}}}"#,
            at(1)
        ),
        format!(
            r#"{{{},"ordinal":3,"type":"token_usage_record","payload":{{"response_id":"parent-call","usage":{{"input_tokens":100}}}}}}"#,
            at(2)
        ),
        format!(
            r#"{{{},"ordinal":4,"type":"token_usage_record","payload":{{"thread_id":"child","response_id":"child-call","usage":{{"input_tokens":40}}}}}}"#,
            at(3)
        ),
        format!(
            r#"{{{},"ordinal":5,"type":"response_item","payload":{{"type":"function_call","name":"test"}}}}"#,
            at(4)
        ),
    ];
    logs.add(&child, &rows);
    logs.add(&folder.join("rollout-copy.jsonl"), &rows);
    logs.add(&folder.join("rollout-other.jsonl"),&[
        header.replace("child","other").replace("root","unrelated"),
        format!(r#"{{{},"ordinal":8,"type":"token_usage_record","payload":{{"usage":{{"input_tokens":700}}}}}}"#, at(9)),
    ]);
    for mut books in [books, Ledgers::default()] {
        let told = books.read(&main, &chat, LONG).unwrap();
        assert!(told.whole);
        assert_eq!(told.stats.tokens.total, 140);
        assert_eq!(told.stats.sub, 40);
        assert_eq!(told.agents, 1);
        assert_eq!(told.tools, [("test".to_owned(), 1)]);
        assert_eq!(told.turns[0].stats, told.stats);
    }
}

#[test]
fn reopening_a_historical_codex_turn_finds_children_across_midnight_and_later_activity() {
    let _clock = crate::time::pin(|_| 0);
    let logs = Logs::new();
    let main = logs.0.join("sessions/2021/12/31/rollout-root.jsonl");
    let mut chat = chat(Provider::Codex);
    chat.id = Some("root".into());
    logs.add(&main, &[
        r#"{"type":"session_meta","payload":{"id":"root"}}"#.into(),
        r#"{"timestamp":"2021-12-31T23:55:00Z","type":"event_msg","payload":{"type":"user_message","message":"work"}}"#.into(),
        r#"{"timestamp":"2022-01-03T23:59:00Z","type":"response_item","payload":{"type":"function_call","name":"spawn_agent"}}"#.into(),
    ]);
    for day in ["01", "03", "04"] {
        let path = logs
            .0
            .join(format!("sessions/2022/01/{day}/rollout-child-{day}.jsonl"));
        logs.add(&path, &[
            format!(r#"{{"type":"session_meta","payload":{{"id":"child-{day}","session_id":"root","thread_source":"subagent"}}}}"#),
            format!(r#"{{"timestamp":"2022-01-{day}T00:01:00Z","type":"token_usage_record","payload":{{"thread_id":"child-{day}","response_id":"usage-{day}","usage":{{"input_tokens":10}}}}}}"#),
        ]);
    }
    let mut books = Ledgers::default();
    for _ in 0..2 {
        let ledger = books.read(&main, &chat, LONG).unwrap();
        assert!(ledger.whole);
        assert_eq!(ledger.agents, 3);
        assert_eq!(ledger.stats.sub, 30);
        assert_eq!(ledger.turns[0].stats, ledger.stats);
    }
}
