//! A script of Claude Code starts Codex, from the stream of the answer to the list.
use super::{codex_stop::tests::conn, window};
use crate::{
    accounts::tests::Place, agents::Status, archive::crew::Outside, chat::Chat,
    connection::Connection, model::Provider, stream::Sink, time,
};
use std::{fs, io::Write, path::PathBuf};

const CALL: &str = r#"{"type":"assistant","session_id":"d","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"bash baslat.sh harita"}}]}}"#;
const RESULT: &str = r#"{"type":"user","session_id":"d","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"0"}]}}"#;

fn now() -> String {
    let at = time::now();
    let (day, rest) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    let (y, m, d) = time::civil(day);
    let (hour, minute, second) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[test]
fn a_run_that_an_answer_starts_is_listed_while_the_answer_goes_on() {
    let place = Place::new("stream");
    let (y, m, d) = time::civil(time::day(time::now()));
    let folder = format!("codex/sessions/{y:04}/{m:02}/{d:02}");
    let folder: PathBuf = place.dir.join(folder);
    fs::create_dir_all(&folder).unwrap();
    let log = folder.join("rollout-r1.jsonl");
    let (at, turn) = (now(), r#"{"type":"task_started","turn_id":"t"}"#);
    let head = format!(
        r#"{{"timestamp":"{at}","type":"session_meta","payload":{{"id":"r1","timestamp":"{at}","cwd":"/ajanlar/harita","originator":"codex_exec","source":"exec"}}}}"#
    );
    let begun = format!(r#"{{"timestamp":"{at}","type":"event_msg","payload":{turn}}}"#);
    fs::write(&log, format!("{head}\n{begun}\n")).unwrap();

    let done = window::DONE;
    let script = format!(
        "read ask; printf '%s\\n' '{CALL}'; sleep 1.5; printf '%s\\n' '{RESULT}' '{done}'; read end"
    );
    let mut claude = conn(&script);
    claude.provider = Provider::Claude;
    let chat = Chat::at(Connection::Claude, "/proje".into(), None).unwrap();
    claude.outside = Outside::default().goes_on(&chat);
    let mut window = window::Window::new();
    claude
        .claude_turn("dene", r#""dene""#, &mut window)
        .unwrap();
    let rows = window.state().progress.agents.rows.clone();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].title.as_str(), rows[0].status),
        ("harita", Status::Running)
    );
    assert!(rows[0].outside && window.events.iter().any(|e| e.starts_with("Agents")));

    // It ends long after the answer, and the chat hears of that, too.
    let over = r#"{"type":"task_complete","turn_id":"t"}"#;
    let over = format!(
        r#"{{"timestamp":"{}","type":"event_msg","payload":{over}}}"#,
        now()
    );
    let mut file = fs::OpenOptions::new().append(true).open(&log).unwrap();
    writeln!(file, "{over}").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let roster = &mut window.state().progress.agents;
    assert!(claude.outside.look(roster));
    assert_eq!(roster.rows[0].status, Status::Complete);
}
