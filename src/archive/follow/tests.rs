use super::*;
use crate::{
    archive::{
        Archive,
        story::{
            Part,
            tests::{Log, chat, told},
        },
    },
    connection::Connection,
    json::quote,
};
use std::io::Write;

/// The time of a row that was written so many seconds ago.
pub(in crate::archive) fn ago(seconds: i64) -> String {
    let at = time::now() - seconds;
    let (day, rest) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    let (year, month, day) = civil(day);
    let (h, m, s) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.000Z")
}
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, doy - (153 * mp + 2) / 5 + 1)
}
fn event(seconds: i64, payload: &str) -> String {
    let at = ago(seconds);
    format!("{{\"timestamp\":\"{at}\",\"type\":\"event_msg\",\"payload\":{payload}}}\n")
}
fn item(seconds: i64, item: &str) -> String {
    event(
        seconds,
        &format!(r#"{{"type":"item_completed","item":{item}}}"#),
    )
}
fn record(payload: &str) -> String {
    let at = ago(0);
    format!("{{\"timestamp\":\"{at}\",\"type\":\"response_item\",\"payload\":{payload}}}\n")
}
pub(in crate::archive) fn asks(seconds: i64, text: &str) -> String {
    let content = quote(text);
    let user = format!(r#"{{"type":"user","message":{{"content":{content}}}"#);
    format!("{user},\"timestamp\":\"{}\"}}\n", ago(seconds))
}
pub(in crate::archive) fn answers(seconds: i64, stop: &str, block: &str) -> String {
    let message =
        format!(r#"{{"model":"claude-opus-4-6","stop_reason":"{stop}","content":[{block}]}}"#);
    let at = ago(seconds);
    format!("{{\"type\":\"assistant\",\"timestamp\":\"{at}\",\"message\":{message}}}\n")
}
pub(in crate::archive) fn text(text: &str) -> String {
    format!(r#"{{"type":"text","text":{}}}"#, quote(text))
}
const LOOKS: &str =
    r#"{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test"}}"#;
fn result() -> String {
    let content = r#"[{"type":"tool_result","tool_use_id":"t1","content":"12 passed"}]"#;
    let at = ago(0);
    format!("{{\"type\":\"user\",\"timestamp\":\"{at}\",\"message\":{{\"content\":{content}}}}}\n")
}
const STARTED: &str = r#"{"type":"task_started"}"#;
const COMPLETE: &str = r#"{"type":"task_complete"}"#;

impl Log {
    fn add(&self, text: &str) {
        let file = fs::OpenOptions::new().append(true).open(&self.0);
        file.unwrap().write_all(text.as_bytes()).unwrap()
    }
    fn follow(&self, connection: Connection) -> Follow {
        Follow::open(&self.0, &chat(connection)).unwrap()
    }
}
/// The state and the entries of the next look. None when nothing is new.
fn next(follow: &mut Follow) -> Option<(State, Vec<String>)> {
    match follow.read().unwrap() {
        Look::News(news) => Some((news.state, told(&news.fresh))),
        Look::Same => None,
        Look::Anew => panic!("the log was not written anew"),
    }
}

#[test]
fn a_growing_log_of_claude_gives_only_what_is_new() {
    let log = Log::new(&(asks(90, "Eski") + &answers(80, "end_turn", &text("Bitti"))));
    let mut follow = log.follow(Connection::Claude);
    assert!(!follow.runs());
    assert_eq!(next(&mut follow), None);

    log.add(&asks(3, "Testleri çalıştır"));
    let asked = vec!["soru Testleri çalıştır".to_owned()];
    assert_eq!(next(&mut follow), Some((State::Runs, asked)));
    assert_eq!(next(&mut follow), None);

    // Both rows of an answer come together.
    log.add(&(answers(2, "tool_use", &text("Bakıyorum.")) + &answers(2, "tool_use", LOOKS)));
    let (state, fresh) = next(&mut follow).unwrap();
    assert_eq!((state, fresh.len()), (State::Runs, 2));
    assert!(fresh[0] == "yanıt Bakıyorum." && fresh[1].contains("Çalışıyor"));

    log.add(&result());
    let (state, fresh) = next(&mut follow).unwrap();
    assert_eq!((state, fresh.len()), (State::Runs, 1));
    assert!(fresh[0].contains("Tamamlandı") && fresh[0].contains("12 passed"));

    // The thinking of the last answer says already how it ends.
    let thinks = r#"{"type":"thinking","thinking":"Hepsi geçti."}"#;
    log.add(&answers(0, "end_turn", thinks));
    assert_eq!(next(&mut follow).unwrap().0, State::Runs);
    log.add(&answers(0, "end_turn", &text("Testler geçti.")));
    let over = vec!["yanıt Testler geçti.".to_owned()];
    assert_eq!(next(&mut follow), Some((State::Done, over)));
}

#[test]
fn a_growing_log_of_codex_shows_steps_and_hides_raw_calls() {
    let head = "{\"type\":\"session_meta\",\"payload\":{\"history_mode\":\"paginated\"}}\n";
    let log = Log::new(head);
    let mut follow = log.follow(Connection::Codex);
    log.add(&event(2, STARTED));
    assert_eq!(next(&mut follow), Some((State::Runs, vec![])));
    log.add(&event(2, r#"{"type":"user_message","message":"Bak"}"#));
    assert_eq!(next(&mut follow).unwrap().1, ["soru Bak"]);

    // Only its item says that a call of an unknown tool was a step.
    log.add(&record(
        r#"{"type":"function_call","name":"gizli","call_id":"call_1","arguments":"{}"}"#,
    ));
    assert!(next(&mut follow).is_none_or(|(_, fresh)| fresh.is_empty()));
    let remark = r#"{"type":"AgentMessage","id":"m1","phase":"commentary","content":[{"text":"Önce okuyorum."}]}"#;
    log.add(&item(1, remark));
    assert_eq!(next(&mut follow).unwrap().1, ["not Önce okuyorum."]);
    // The call itself comes first, and its item takes its place.
    log.add(&record(
        r#"{"type":"function_call","name":"exec_command","call_id":"call_2","arguments":"{\"cmd\":\"ls\"}"}"#,
    ));
    assert!(next(&mut follow).unwrap().1[0].contains("Çalışıyor"));
    let command = r#"{"type":"CommandExecution","id":"call_2","command":["ls"],"status":"completed","aggregated_output":"a.rs","exit_code":0}"#;
    log.add(&item(1, command));
    let fresh = next(&mut follow).unwrap().1;
    assert!(
        fresh.len() == 1 && fresh[0].contains("Tamamlandı"),
        "{fresh:?}"
    );

    let last =
        r#"{"type":"AgentMessage","id":"m2","phase":"final_answer","content":[{"text":"Tamam."}]}"#;
    log.add(&(item(0, last) + &event(0, COMPLETE)));
    let over = vec!["yanıt Tamam.".to_owned()];
    assert_eq!(next(&mut follow), Some((State::Done, over)));
}

#[test]
fn a_fast_codex_abort_is_delivered_once_even_if_the_next_turn_has_started() {
    let log = Log::new("");
    let mut follow = log.follow(Connection::Codex);
    let question = event(2, STARTED) + &event(2, r#"{"type":"user_message","message":"Devam"}"#);
    let abort = event(1, r#"{"type":"turn_aborted","reason":"interrupted"}"#);

    log.add(&format!("{question}{abort}"));
    let (state, fresh) = next(&mut follow).unwrap();
    assert_eq!(state, State::Stopped);
    assert_eq!(fresh, ["soru Devam", "durduruldu"]);
    log.add(&abort);
    assert_eq!(next(&mut follow), None);

    log.add(&format!("{question}{abort}{question}"));
    let (state, fresh) = next(&mut follow).unwrap();
    assert_eq!(state, State::Runs);
    assert_eq!(fresh, ["soru Devam", "durduruldu", "soru Devam"]);
    log.add(&abort);
    let (state, fresh) = next(&mut follow).unwrap();
    assert_eq!(state, State::Stopped);
    assert_eq!(fresh, ["durduruldu"]);
    assert_eq!(next(&mut follow), None);
}

#[test]
fn a_late_stop_cannot_end_the_next_codex_turn() {
    let log = Log::new("");
    let mut follow = log.follow(Connection::Codex);
    log.add(
        &(event(2, r#"{"type":"task_started","turn_id":"new"}"#)
            + &event(2, r#"{"type":"user_message","message":"Devam"}"#)),
    );
    assert_eq!(next(&mut follow).unwrap().0, State::Runs);
    log.add(&event(1, r#"{"type":"turn_aborted","turn_id":"old"}"#));
    assert_eq!(next(&mut follow), None);
    log.add(&event(0, r#"{"type":"task_complete","turn_id":"new"}"#));
    assert_eq!(next(&mut follow).unwrap().0, State::Done);
}

#[test]
fn a_line_waits_until_it_is_whole() {
    let log = Log::new(&asks(5, "Bir"));
    let mut follow = log.follow(Connection::Claude);
    assert_eq!(next(&mut follow).unwrap().1, ["soru Bir"]);
    let line = answers(1, "end_turn", &text("Çok güzel"));
    // In the middle of a letter.
    let cut = line.find('Ç').unwrap() + 1;
    let file = fs::OpenOptions::new().append(true).open(&log.0);
    file.unwrap().write_all(&line.as_bytes()[..cut]).unwrap();
    assert_eq!(next(&mut follow), None);
    let file = fs::OpenOptions::new().append(true).open(&log.0);
    file.unwrap().write_all(&line.as_bytes()[cut..]).unwrap();
    assert_eq!(next(&mut follow).unwrap().1, ["yanıt Çok güzel"]);

    fs::write(&log.0, asks(0, "Yeni")).unwrap();
    assert_eq!(follow.read().unwrap(), Look::Anew);
}

#[test]
fn a_chat_opened_in_the_middle_shows_nothing_twice() {
    let old = asks(300, "Eski") + &answers(290, "end_turn", &text("Eski yanıt"));
    let now = asks(60, "Yeni") + &answers(50, "tool_use", &text("Bakıyorum."));
    // The running turn began in an earlier window.
    let big = format!(
        "{{\"type\":\"progress\",\"data\":\"{}\"}}\n",
        "x".repeat(700_000)
    );
    let log = Log::new(&[old, now, big.repeat(2), answers(2, "tool_use", LOOKS)].concat());
    let chat = chat(Connection::Claude);
    let mut follow = Follow::open(&log.0, &chat).unwrap();
    assert!(follow.runs());
    let (page, _) = Archive::page(&log.0, &chat, "", Some(follow.at())).unwrap();
    let page = page.iter().map(|m| m.text.as_str()).collect::<Vec<_>>();
    assert_eq!(page, ["Eski", "Eski yanıt"]);
    let (state, fresh) = next(&mut follow).unwrap();
    assert_eq!((state, fresh.len()), (State::Runs, 3));
    assert_eq!(fresh[..2], ["soru Yeni", "yanıt Bakıyorum."]);
}

#[test]
fn the_last_record_counts_without_the_end_of_its_line() {
    let whole = asks(9, "Soru") + &answers(8, "end_turn", &text("Yanıt"));
    let log = Log::new(whole.trim_end());
    let follow = log.follow(Connection::Claude);
    assert_eq!(follow.at(), whole.len() as u64 - 1);
}

#[test]
fn a_turn_that_is_silent_for_half_an_hour_does_not_run() {
    let old = asks(2000, "Kapandı") + &answers(1990, "tool_use", LOOKS);
    let log = Log::new(&old);
    let mut follow = log.follow(Connection::Claude);
    assert!(!follow.runs());
    assert_eq!(follow.at(), old.len() as u64);
    // A later row says that it goes on.
    log.add(&result());
    assert_eq!(next(&mut follow).unwrap().0, State::Runs);

    // Ten minutes happen in turns that run.
    let log = Log::new(&asks(700, "Uzun iş"));
    let mut follow = log.follow(Connection::Claude);
    assert_eq!(next(&mut follow).unwrap().0, State::Runs);
    follow.last = Some(time::now() - 1900);
    assert_eq!(next(&mut follow), Some((State::Lost, vec![])));
    assert_eq!(next(&mut follow), None);
}

#[test]
fn a_new_turn_lets_go_of_the_one_before() {
    let log = Log::new("");
    let mut follow = log.follow(Connection::Claude);
    let turn = asks(1, "Soru") + &answers(1, "end_turn", &text("Yanıt"));
    for _ in 0..3 {
        log.add(&turn);
        assert_eq!(next(&mut follow).unwrap().1, ["soru Soru", "yanıt Yanıt"]);
    }
    // Everything of three turns in one look, and nothing of them is lost.
    log.add(&turn.repeat(3));
    let Look::News(news) = follow.read().unwrap() else {
        panic!()
    };
    let user = |e: &&Entry| e.user && matches!(e.part, Part::Text(_));
    assert_eq!(
        (news.fresh.len(), news.fresh.iter().filter(user).count()),
        (6, 3)
    );
}

#[test]
fn what_ortak_has_shown_itself_is_not_told_again() {
    let log = Log::new(&(asks(5, "Ortak’tan") + &answers(4, "tool_use", LOOKS)));
    let mut follow = Follow::behind(&log.0, &chat(Connection::Claude)).unwrap();
    assert!(!follow.runs());
    assert_eq!(next(&mut follow), None);
    log.add(&(result() + &answers(1, "end_turn", &text("Bitti"))));
    assert_eq!(next(&mut follow), None);
    log.add(&asks(0, "Terminalden"));
    let asked = vec!["soru Terminalden".to_owned()];
    assert_eq!(next(&mut follow), Some((State::Runs, asked)));
}

#[test]
fn a_command_in_the_terminal_ends_the_turn_of_ortak_as_well() {
    let log = Log::new(&(asks(5, "Ortak’tan") + &answers(4, "end_turn", &text("Bitti"))));
    let mut follow = Follow::behind(&log.0, &chat(Connection::Claude)).unwrap();
    let typed = "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>src</command-args>";
    log.add(&asks(1, typed));
    let asked = vec!["soru /review src".to_owned()];
    // Nobody can tell yet whether it runs the assistant.
    assert_eq!(next(&mut follow), Some((State::Done, asked)));
    log.add(&answers(0, "tool_use", LOOKS));
    assert_eq!(next(&mut follow).unwrap().0, State::Runs);
    log.add(&(result() + &answers(0, "end_turn", &text("Temiz."))));
    assert_eq!(next(&mut follow).unwrap().0, State::Done);
}

#[test]
fn a_very_long_turn_of_codex_still_runs() {
    let big = item(
        2,
        &format!(
            r#"{{"type":"CommandExecution","output":"{}"}}"#,
            "x".repeat(900_000)
        ),
    );
    let mut rows = event(600, STARTED) + &big.repeat(11);
    let follow = |rows: &str| Log::new(rows).follow(Connection::Codex);
    let long = follow(&rows);
    // It goes on from a place near its end, for its beginning is too far away. What runs now
    // has begun behind that.
    let left = rows.len() as u64 - long.at();
    assert!(long.runs() && (1..=WINDOW).contains(&left), "{left}");
    rows += &event(1, COMPLETE);
    assert!(!follow(&rows).runs());
    // An old version of Codex wrote no signs, so nothing says that it runs.
    assert!(!follow(&big.repeat(11)).runs());
}

#[test]
fn rows_tell_the_state_of_a_turn() {
    let says = |provider, line: &str| sign(&json::parse(line.trim().as_bytes()).unwrap(), provider);
    let (done, stopped) = (Sign::Ends(State::Done), Sign::Ends(State::Stopped));
    for (payload, sign) in [
        (STARTED, Some(Sign::Begins)),
        (COMPLETE, Some(done)),
        (r#"{"type":"turn_aborted"}"#, Some(stopped)),
        (r#"{"type":"user_message","message":"Bak"}"#, None),
        (r#"{"type":"token_count"}"#, None),
    ] {
        assert_eq!(says(Provider::Codex, &event(0, payload)), sign, "{payload}");
    }
    let duration = r#"{"type":"system","subtype":"turn_duration"}"#.to_owned();
    let note =
        r#"{"type":"user","origin":{"kind":"task-notification"},"message":{"content":"Bitti"}}"#;
    let apart = r#"{"type":"user","isSidechain":true,"message":{"content":"Alt görev"}}"#;
    let meta = r#"{"type":"user","isMeta":true,"message":{"content":"Not"}}"#;
    for (row, sign) in [
        (asks(0, "Soru"), Some(Sign::Begins)),
        (result(), Some(Sign::Goes)),
        (answers(0, "tool_use", &text("Bak")), Some(Sign::Goes)),
        (answers(0, "end_turn", &text("Bitti")), Some(done)),
        (answers(0, "stop_sequence", &text("Hata")), Some(done)),
        (duration, Some(done)),
        (asks(0, "[Request interrupted by user]"), Some(stopped)),
        (
            asks(0, "<command-name>/cost</command-name>"),
            Some(Sign::Command),
        ),
        (asks(0, "<command-name>/model</command-name>"), None),
        (
            asks(0, "<local-command-stdout>1</local-command-stdout>"),
            None,
        ),
        (asks(0, "<bash-input>ls</bash-input>"), None),
        (note.into(), None),
        (apart.into(), None),
        (meta.into(), None),
    ] {
        assert_eq!(says(Provider::Claude, &row), sign, "{row}");
    }
}

/// What the user sends into a running answer. Claude Code logs it as an attachment.
fn along(seconds: i64, text: &str) -> String {
    let (at, text) = (ago(seconds), quote(text));
    format!(
        "{{\"type\":\"attachment\",\"timestamp\":\"{at}\",\"attachment\":{{\"type\":\"queued_command\",\"prompt\":{text},\"commandMode\":\"prompt\",\"origin\":{{\"kind\":\"human\"}}}}}}\n"
    )
}
#[test]
fn a_message_sent_into_a_running_answer_is_told_at_once() {
    let log = Log::new(&(asks(60, "Soru") + &answers(50, "tool_use", LOOKS)));
    let mut follow = Follow::open(&log.0, &chat(Connection::Claude)).unwrap();
    let news = |follow: &mut Follow| match follow.read().unwrap() {
        Look::News(news) => (told(&news.fresh), news.state),
        look => panic!("{look:?}"),
    };
    news(&mut follow);
    log.add(&along(30, "Bir de bunu yap"));
    let (fresh, state) = news(&mut follow);
    assert_eq!(
        (fresh, state),
        (vec!["soru Bir de bunu yap".into()], State::Runs)
    );
    log.add(&result());
    let (fresh, state) = news(&mut follow);
    assert_eq!(fresh, ["Bash Tamamlandı: cargo test → 12 passed"]);
    assert_eq!(state, State::Runs);
    // Whoever comes later gets the answer from its question on.
    let mut late = Follow::open(&log.0, &chat(Connection::Claude)).unwrap();
    let (fresh, _) = news(&mut late);
    assert_eq!(fresh.len(), 3, "{fresh:?}");
    let end = End::of(&log.0, Provider::Claude, None).unwrap();
    assert!(end.runs);
}

/// Not a check: what a window gets of a real log when it opens it, read-only.
/// `ORTAK_LOG=… cargo test --lib opened -- --ignored --nocapture`
#[test]
#[ignore]
fn what_is_told_of_a_log_that_is_opened() {
    let log = std::path::PathBuf::from(std::env::var_os("ORTAK_LOG").expect("a path"));
    let chat = chat(Connection::Claude);
    let mut follow = Follow::open(&log, &chat).unwrap();
    let short = |lines: Vec<String>| {
        for line in lines {
            println!("  {}", line.chars().take(110).collect::<String>())
        }
    };
    let page = crate::archive::story::story(&log, &chat, Some(follow.at())).unwrap();
    println!("page {} older {:?}", page.entries.len(), page.older);
    short(told(&page.entries));
    let started = std::time::Instant::now();
    if let Look::News(news) = follow.read().unwrap() {
        println!(
            "news {} {:?} {:?}",
            news.fresh.len(),
            news.state,
            started.elapsed()
        );
        let with = news
            .fresh
            .iter()
            .filter(|e| matches!(&e.part, Part::Step(t) if !t.patch.is_empty()));
        println!("with a change: {}", with.count());
        short(told(&news.fresh))
    }
}

#[test]
fn a_turn_of_agy_that_was_stopped_during_a_command_is_over() {
    // The end of a real log of agy 1.6.4.
    let rows = concat!(
        r#"{"step_index":6,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","content":"<USER_REQUEST>\ndene\n</USER_REQUEST>"}"#,
        "\n",
        r#"{"step_index":7,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","content":"Before","tool_calls":[{"name":"run_command","args":{"CommandLine":"sleep 25"}}]}"#,
        "\n",
        r#"{"step_index":8,"source":"MODEL","type":"GENERIC","status":"CANCELED","content":"Created At: x\nCompleted At: x\nStep was canceled"}"#,
        "\n",
    );
    let half = r#"{"step_index":9,"source":"MODEL","type":"PLANNER_RESPONSE","status":"CANCELED","content":"one\ntwo"}"#;
    let path = std::env::temp_dir().join(format!("hm-agy-stopped-{}", std::process::id()));
    let agy = Provider::Acp(crate::connection::Profile::Antigravity);
    let connection =
        crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity);
    let chat = Chat::at(connection, std::env::temp_dir(), None).unwrap();
    fs::write(&path, rows).unwrap();
    let end = End::of(&path, agy, None).unwrap();
    assert!(!end.runs && end.answered.is_none());
    assert_eq!(Follow::open(&path, &chat).unwrap().state, State::Stopped);
    // What was written until the stop is shown to somebody who follows it.
    let mut follow = Follow::open(&path, &chat).unwrap();
    let begun = rows.lines().next().unwrap();
    fs::write(&path, format!("{rows}{begun}\n{half}\n")).unwrap();
    let Look::News(news) = follow.read().unwrap() else {
        panic!("news")
    };
    fs::remove_file(&path).unwrap();
    assert_eq!(news.state, State::Stopped);
    let texts = news.fresh.iter().map(|e| e.part.clone());
    let texts: Vec<_> = texts.collect();
    assert!(texts.contains(&Part::Text("one\ntwo".into())), "{texts:?}");
}
