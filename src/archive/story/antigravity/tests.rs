use super::super::{Part, story};
use crate::{
    chat::Chat,
    connection::{Connection, Profile},
};
use std::path::PathBuf;

#[test]
fn reads_antigravity_user_thinking_tools_and_reply() {
    let dir = std::env::temp_dir().join(format!("huddlemux-agy-story-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("transcript.jsonl");
    let log = concat!(
        "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-24T20:56:01Z\",\"content\":\"<USER_REQUEST>\\nmerhaba\\n</USER_REQUEST>\\n<ADDITIONAL_METADATA>x</ADDITIONAL_METADATA>\"}\n",
        "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-24T20:56:02Z\",\"thinking\":\"Checking repo\",\"tool_calls\":[{\"name\":\"read_file\",\"args\":{\"Path\":\"\\\"/tmp/demo.rs\\\"\"}}]}\n",
        "{\"step_index\":2,\"type\":\"GENERIC\",\"created_at\":\"2026-12-24T20:56:03Z\",\"content\":\"file contents\"}\n",
        "{\"step_index\":3,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-24T20:56:04Z\",\"content\":\"Hazır!\"}\n"
    );
    std::fs::write(&file, log).unwrap();
    let mut chat = Chat::at(
        Connection::LocalAcp(Profile::Antigravity),
        PathBuf::from("/tmp"),
        None,
    )
    .unwrap();
    chat.source = Some(file.clone());
    let found = story(&file, &chat, None).unwrap();
    assert_eq!(found.entries.len(), 4);
    assert!(found.entries[0].user);
    assert_eq!(found.entries[0].part, Part::Text("merhaba".into()));
    assert_eq!(found.entries[1].part, Part::Thought("Checking repo".into()));
    assert!(matches!(&found.entries[2].part, Part::Step(t) if t.detail == "demo.rs"));
    assert!(!found.entries[3].user);
    assert_eq!(found.entries[3].part, Part::Text("Hazır!".into()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn antigravity_ledger_deeds_and_calls_read_transcript_jsonl() {
    let dir = std::env::temp_dir().join(format!("huddlemux-agy-ledger-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("transcript.jsonl");
    let log = concat!(
        "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-24T20:56:01Z\",\"content\":\"<USER_REQUEST>\\nfix bug\\n</USER_REQUEST>\"}\n",
        "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-24T20:56:06Z\",\"model\":\"gemini-4-neon-high\",\"input_tokens\":1000,\"cache_read_tokens\":500,\"output_tokens\":200,\"tool_calls\":[{\"name\":\"edit_file\",\"args\":{\"Path\":\"\\\"/tmp/a.rs\\\"\"}},{\"name\":\"run_command\",\"args\":{\"CommandLine\":\"\\\"cargo test\\\"\"}}]}\n",
        "{\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-24T20:56:10Z\",\"model\":\"gemini-4-neon-high\",\"input_tokens\":1200,\"cache_read_tokens\":800,\"output_tokens\":150,\"content\":\"Done!\"}\n"
    );
    std::fs::write(&file, log).unwrap();
    let (calls, model, last) = crate::parse::antigravity_calls(&file).unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(model, "gemini-4-neon-high");
    assert!(last > 0);
    assert_eq!(calls[0].tokens.input, 1500);
    assert_eq!(calls[0].tokens.read, 500);
    assert_eq!(calls[0].tokens.output, 200);

    let mut chat = Chat::at(
        Connection::LocalAcp(Profile::Antigravity),
        PathBuf::from("/tmp"),
        None,
    )
    .unwrap();
    chat.id = Some("a123".into());
    chat.remote = Some("remote-agy-1".into());
    chat.source = Some(file.clone());

    let mut ledgers = crate::archive::ledger::Ledgers::default();
    let ledger = ledgers
        .look(&chat, std::time::Duration::from_secs(5))
        .expect("antigravity ledger");
    assert_eq!(ledger.stats.tokens.input, 3500);
    assert_eq!(ledger.stats.tokens.output, 350);
    assert_eq!(ledger.stats.tokens.total, 3850);
    assert_eq!(ledger.calls(), 2);
    assert_eq!(ledger.turns.len(), 1);
    assert_eq!(ledger.turns[0].tools, 2);

    let mut deeds = crate::archive::deeds::Deeds::default();
    let acts = deeds.read(&file, &chat).unwrap();
    assert_eq!(acts.len(), 2);
    assert_eq!(acts[0].files, vec!["/tmp/a.rs"]);
    assert_eq!(acts[1].words, "cargo test");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn calls_after_a_step_back_are_counted_as_well() {
    let folder = std::env::temp_dir().join(format!("hm-agy-counted-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("transcript.jsonl");
    // The numbers begin anew. A row that stands there twice is still one call.
    let row = |minute: u8| {
        format!(
            r#"{{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-12-28T10:0{minute}:00Z","model":"m","input_tokens":1000,"output_tokens":100,"content":"Oldu."}}"#
        )
    };
    let rows = [row(1), row(2), row(2)].join("\n") + "\n";
    std::fs::write(&file, rows).unwrap();
    let agy = Connection::LocalAcp(Profile::Antigravity);
    let mut chat = Chat::at(agy, PathBuf::from("/tmp"), None).unwrap();
    (chat.remote, chat.source) = (Some("counted-1".into()), Some(file));
    let mut ledgers = crate::archive::ledger::Ledgers::default();
    let ledger = ledgers.look(&chat, std::time::Duration::from_secs(5));
    std::fs::remove_dir_all(folder).unwrap();
    assert_eq!(ledger.expect("a ledger").stats.tokens.total, 2200);
}

/// What a chat with these rows shows, a line for each entry.
fn shown(name: &str, rows: &[&str]) -> Vec<String> {
    beside(name, rows, &[])
}
/// The same with the rows of the log beside it that has everything.
fn beside(name: &str, rows: &[&str], full: &[&str]) -> Vec<String> {
    pages(name, rows, full).swap_remove(0)
}
/// All pages, the last one first.
fn pages(name: &str, rows: &[&str], full: &[&str]) -> Vec<Vec<String>> {
    let folder = std::env::temp_dir().join(format!("hm-agy-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("transcript.jsonl");
    std::fs::write(&file, rows.join("\n") + "\n").unwrap();
    if !full.is_empty() {
        let full = full.join("\n") + "\n";
        std::fs::write(folder.join("transcript_full.jsonl"), full).unwrap()
    }
    let agy = Connection::LocalAcp(Profile::Antigravity);
    let chat = Chat::at(agy, PathBuf::from("/p"), None).unwrap();
    let mut found = vec![story(&file, &chat, None).unwrap()];
    while let Some(end) = found.last().and_then(|page| page.older) {
        found.push(story(&file, &chat, Some(end)).unwrap())
    }
    std::fs::remove_dir_all(folder).unwrap();
    let line = |e: super::super::Entry| match e.part {
        Part::Text(text) => text,
        Part::Step(t) => {
            let exit = t.exit.map(|n| n.to_string()).unwrap_or_default();
            format!("{} {} {exit}|{}|{}", t.input, t.status, t.output, t.patch)
        }
        Part::Plan(rows) => rows.join(", "),
        other => format!("{other:?}"),
    };
    let pages = found.into_iter();
    pages
        .map(|page| page.entries.into_iter().map(line).collect())
        .collect()
}
const DONE: &str =
    r#"{"step_index":3,"type":"PLANNER_RESPONSE","status":"DONE","content":"Oldu."}"#;
const ASKS: &str = r#"{"step_index":0,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":"<USER_REQUEST>\ndene\n</USER_REQUEST>"}"#;

#[test]
fn a_command_in_the_history_says_how_it_ended_and_stands_behind_its_words() {
    // Real rows of agy 1.6.4, once as in the short log and once as in the full one.
    for args in [
        r#"{"CommandLine":"\"echo merhaba; exit 3\"","WaitMsBeforeAsync":"5000"}"#,
        r#"{"CommandLine":"echo merhaba; exit 3","WaitMsBeforeAsync":5000}"#,
    ] {
        let asks = format!(
            r#"{{"step_index":3,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","content":"Starting","tool_calls":[{{"name":"run_command","args":{args}}}]}}"#
        );
        let entries = shown(
            "command",
            &[
                ASKS,
                &asks,
                r#"{"step_index":4,"source":"MODEL","type":"GENERIC","status":"DONE","exit_code":3,"content":"Created At: 2026-12-28T14:59:15+03:00\nCompleted At: 2026-12-28T14:59:16+03:00\nCommand exited with code 3.\n\nCommand output:\nmerhaba\r\nhata\r\n"}"#,
                r#"{"step_index":5,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","content":"Finished"}"#,
            ],
        );
        assert_eq!(
            entries,
            [
                "dene",
                "Starting",
                "echo merhaba; exit 3 Tamamlandı 3|Command exited with code 3.\n\nCommand output:\nmerhaba\nhata|",
                "Finished"
            ]
        );
    }
}
#[test]
fn failed_and_stopped_steps_are_not_told_as_done() {
    let entries = shown(
        "ends",
        &[
            ASKS,
            r#"{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"read_file","args":{"Path":"/p/a"}},{"name":"run_command","args":{"CommandLine":"make"}},{"name":"run_command","args":{"CommandLine":"ls"}}]}"#,
            r#"{"step_index":3,"source":"MODEL","type":"GENERIC","status":"CANCELED","content":"Created At: x\nCompleted At: x\nStep was canceled"}"#,
            r#"{"step_index":2,"source":"MODEL","type":"GENERIC","status":"ERROR","error":"no such file","content":"Created At: x\nCompleted At: x\nno such file"}"#,
        ],
    );
    assert_eq!(
        entries,
        [
            "dene",
            "/p/a Hata |no such file|",
            "make Durduruldu |Step was canceled|",
            // Nothing tells of it, and nothing came behind it.
            "ls Durduruldu ||",
        ]
    );
}
#[test]
fn changed_files_and_the_plan_stand_in_the_history() {
    let single =
        r#"{"name":"edit_file","args":{"Path":"/p/a.txt","Replacement":"2","Target":"two"}}"#;
    let short = r#"{"name":"edit_file","args":{"Path":"\"/p/b.txt\"","Edits":"[{\"Replacement\":\"x\",\"Target\":\"y\"}]"}}"#;
    let new =
        r#"{"name":"write_file","args":{"Path":"/p/c.txt","Content":"one\n","Overwrite":true}}"#;
    let plan = r#"{"name":"update_steps","args":{"steps":[{"status":"done","title":"Oku"},{"status":"in_progress","title":"Yaz"}]}}"#;
    // Real shape of a long argument in the short log: its JSON ends after 2 KB.
    let cut = r#"{"name":"edit_file","args":{"Path":"\"/p/d.txt\"","Replacement":"\"a\\n  b\n<truncated 900 bytes>","Target":"\"c\""}}"#;
    let asks = format!(
        r#"{{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{single},{short},{new},{plan},{cut}],"truncated_fields":["tool_calls"]}}"#
    );
    let done = |step: u64, says: &str| {
        format!(
            r#"{{"step_index":{step},"source":"MODEL","type":"GENERIC","status":"DONE","content":"Created At: x\nCompleted At: x\n{says}"}}"#
        )
    };
    let entries = shown(
        "files",
        &[
            ASKS,
            &asks,
            &done(
                2,
                "Made 1 replacement in /p/a.txt starting at line 7 (+1/-1 lines).",
            ),
            &done(
                3,
                "Made 1 replacement in /p/b.txt starting at line 1 (+1/-1 lines).",
            ),
            &done(4, "Created file."),
            &done(5, "ok"),
            &done(6, "Edited."),
        ],
    );
    let patch = |n: usize| entries[n].split_once("||").unwrap().1;
    assert!(
        patch(1).contains("+++ b/a.txt\n@@ -7,1 +7,1 @@\n-two"),
        "{entries:#?}"
    );
    assert!(patch(2).contains("+++ b/b.txt") && patch(2).contains("\n-y"));
    assert!(patch(3).contains("/dev/null") && patch(3).contains("\n+one"));
    // A passage ends within its file.
    assert!((1..3).all(|n| !patch(n).contains("No newline")));
    assert_eq!(entries[4], "Tamamlandı · Oku, Sürüyor · Yaz");
    // Half of a text is no change of a file.
    let part = "Değişiklik uzun, kayıtta yalnızca bir kısmı var.";
    assert_eq!(entries[5], format!("/p/d.txt Tamamlandı |{part}\nEdited.|"));
}
/// The row of these calls in both logs, as agy 1.6.4 writes them: the short one has each
/// argument as JSON in a text and ends a long one after 2 KB.
fn both(calls: &[(&str, &[(&str, &str)])]) -> [String; 2] {
    both_at("2026-12-28T10:00:00Z", calls)
}
fn both_at(at: &str, calls: &[(&str, &[(&str, &str)])]) -> [String; 2] {
    use crate::json::quote;
    let packed = |text: &str| {
        let text = quote(text);
        let end = (0..=2048.min(text.len())).rev();
        let end = end.into_iter().find(|&n| text.is_char_boundary(n)).unwrap();
        match text.len() - end {
            0 => quote(&text),
            n => quote(&format!("{}\n<truncated {n} bytes>", &text[..end])),
        }
    };
    let row = |value: &dyn Fn(&str) -> String, more: &str| {
        let calls = calls.iter().map(|(name, args)| {
            let args = args
                .iter()
                .map(|(n, text)| format!(r#""{n}":{}"#, value(text)));
            let args = args.collect::<Vec<_>>().join(",");
            format!(r#"{{"name":"{name}","args":{{{args}}}}}"#)
        });
        let calls = calls.collect::<Vec<_>>().join(",");
        format!(
            r#"{{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"{at}","tool_calls":[{calls}]{more}}}"#
        )
    };
    [
        row(&packed, r#","truncated_fields":["tool_calls"]"#),
        row(&|text| quote(text), r#","response_id":"r""#),
    ]
}
#[test]
fn a_long_change_keeps_its_indentation_and_its_quotes() {
    let more = "        # devam\n".repeat(200);
    let old = format!("        return 1\n{more}");
    let new = format!("        return 2\n{more}");
    let command = r#""C:\x y\a.exe" "arg""#;
    let [short, full] = both(&[
        (
            "edit_file",
            &[("Path", "/p/a.py"), ("Replacement", &new), ("Target", &old)],
        ),
        (
            "edit_file",
            &[
                ("Path", "/p/b.py"),
                ("Replacement", "        x = 1\n"),
                ("Target", "    x = 1\n"),
            ],
        ),
        // Only the quotes go away.
        (
            "edit_file",
            &[
                ("Path", "/p/c.json"),
                ("Replacement", "ad"),
                ("Target", "\"ad\""),
            ],
        ),
        ("run_command", &[("CommandLine", command)]),
    ]);
    assert!(short.contains("<truncated ") && !full.contains("<truncated "));
    let entries = beside("indentation", &[ASKS, &short], &[ASKS, &full]);
    let patch = |n: usize| entries[n].split_once("||").unwrap().1;
    let first = "@@ -1,4 +1,4 @@\n-        return 1\n+        return 2\n         # devam";
    assert!(patch(1).contains(first), "{}", patch(1));
    assert!(!patch(1).contains("No newline"));
    let second = "@@ -1,1 +1,1 @@\n-    x = 1\n+        x = 1";
    assert!(patch(2).ends_with(second), "{}", patch(2));
    assert!(patch(3).ends_with("\n-\"ad\"\n+ad"), "{}", patch(3));
    assert!(entries[4].starts_with(command), "{}", entries[4]);
    // Without the other log the change of a file is not guessed from a part of it.
    let entries = shown("indentation-short", &[ASKS, &short]);
    let part = "Değişiklik uzun, kayıtta yalnızca bir kısmı var.";
    assert_eq!(entries[1], format!("/p/a.py Durduruldu |{part}|"));
    assert!(entries[2].ends_with(second), "{}", entries[2]);
    assert!(entries[4].starts_with(command));
}
/// A long change of this file, in both logs.
fn changes(at: &str, path: &str) -> [String; 2] {
    let new = format!("{path}\n{}", "x = 1\n".repeat(500));
    both_at(
        at,
        &[(
            "edit_file",
            &[("Path", path), ("Replacement", &new), ("Target", "a\n")],
        )],
    )
}
#[test]
fn a_change_before_a_step_back_is_not_shown_as_the_one_after_it() {
    // Steps are counted anew when the user goes back, and these have no words.
    let [first, first_full] = changes("2026-12-28T10:00:00Z", "/p/first.rs");
    let [second, second_full] = changes("2026-12-28T10:05:00Z", "/p/second.rs");
    let read = format!(
        r#"{{"step_index":2,"type":"GENERIC","status":"DONE","content":"{}"}}"#,
        "çıktı ".repeat(500)
    );
    let shows = |entry: &str, path: &str, line: &str| {
        let (input, patch) = entry.split_once(" Tamamlandı ||").expect(entry);
        assert_eq!(input, path);
        assert!(patch.contains(line), "{patch}");
    };
    let again = ASKS.replace("dene", "yine dene");
    // On one page, and then on two.
    for between in [0, 600] {
        let rows = |first, second| {
            let between = std::iter::repeat_n(&*read, between);
            let rows = [ASKS, first].into_iter().chain(between);
            rows.chain([&*again, second, DONE]).collect::<Vec<_>>()
        };
        let (short, full) = (rows(&first, &second), rows(&first_full, &second_full));
        let pages = pages("back", &short, &full);
        assert_eq!(pages.len(), if between == 0 { 1 } else { 2 });
        let entries: Vec<_> = pages.into_iter().rev().flatten().collect();
        assert_eq!(entries.len(), 5, "{entries:#?}");
        shows(&entries[1], "/p/first.rs", "\n+/p/first.rs\n+x = 1");
        shows(&entries[3], "/p/second.rs", "\n+/p/second.rs\n+x = 1");
    }
}
#[test]
fn a_change_that_cannot_be_told_from_another_stays_cut_and_says_so() {
    let part = "Değişiklik uzun, kayıtta yalnızca bir kısmı var.";
    let one = "2026-12-28T10:00:00Z";
    let again = ASKS.replace("dene", "yine dene");
    for at in [one, ""] {
        let [first, first_full] = changes(at, "/p/first.rs");
        let [second, second_full] = changes(at, "/p/second.rs");
        let entries = beside(
            "alike",
            &[ASKS, &first, &again, &second, DONE],
            &[ASKS, &first_full, &again, &second_full, DONE],
        );
        assert_eq!(entries[1], format!("/p/first.rs Tamamlandı |{part}|"));
        assert_eq!(entries[3], format!("/p/second.rs Tamamlandı |{part}|"));
    }
    // Their words can tell them apart, also when one text begins like the other.
    let says = |row: &str, words: &str| {
        row.replace(r#""status""#, &format!(r#""content":"{words}","status""#))
    };
    let [first, first_full] = changes(one, "/p/first.rs").map(|row| says(&row, "Bitti"));
    let [second, second_full] = changes(one, "/p/second.rs").map(|row| says(&row, "Bitti."));
    let entries = beside(
        "words",
        &[ASKS, &first, &again, &second, DONE],
        &[ASKS, &first_full, &again, &second_full, DONE],
    );
    assert!(entries[2].contains("+/p/first.rs"), "{}", entries[2]);
    assert!(entries[5].contains("+/p/second.rs"), "{}", entries[5]);
    // The same row twice is no riddle.
    let [short, full] = changes(one, "/p/a.rs");
    let entries = beside("same", &[ASKS, &short, DONE], &[ASKS, &full, &full, DONE]);
    assert!(entries[1].contains("+x = 1"), "{}", entries[1]);
}
#[test]
fn an_empty_line_that_a_change_adds_or_takes_away_is_shown() {
    let edit = |old: &str, new: &str| {
        let (old, new) = (crate::json::quote(old), crate::json::quote(new));
        let args = format!(r#"{{"Path":"/p/a.txt","Replacement":{new},"Target":{old}}}"#);
        let row = format!(
            r#"{{"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{{"name":"edit_file","args":{args}}}]}}"#
        );
        let entries = shown("ends-of-lines", &[ASKS, &row]);
        entries[1]
            .split_once(" @@")
            .map(|(_, rows)| rows.to_owned())
    };
    let rows = |old, new| edit(old, new).unwrap_or_default();
    assert_eq!(rows("bir", ""), "\n-bir");
    assert_eq!(rows("bir", "bir\niki"), "\n bir\n+iki");
    assert!(rows("bir", "bir\n").contains("\n-bir"));
    assert!(rows("bir\n", "bir").contains("\n+bir"));
}
#[test]
fn a_long_command_whose_end_is_not_known_says_so() {
    let command = format!("cat > a.txt <<'E'\n{}\"son\"\nE", "ığdır\t1\n".repeat(400));
    let [short, _] = both(&[("run_command", &[("CommandLine", &command)])]);
    let entries = shown("command-cut", &[ASKS, &short]);
    let said = entries[1].strip_suffix("\n… Devamı kısaltıldı. Durduruldu ||");
    let said = said.expect(&entries[1]);
    assert!(command.starts_with(said) && said.len() > 1500, "{said}");
}
#[test]
fn a_command_in_the_background_gets_its_end_from_the_message_about_it() {
    let begins = r#"{"step_index":2,"source":"MODEL","type":"GENERIC","status":"RUNNING","content":"Created At: x\nTool is running as a background task with task id: s/task-2\nTask Description: npm test\nTask logs are available at: file:///x"}"#;
    let ends = r#"{"step_index":4,"source":"SYSTEM","type":"SYSTEM_MESSAGE","status":"DONE","content":"The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE>\n[Message] timestamp=x sender=s/task-2 priority=MESSAGE_PRIORITY_HIGH content=Task id \"s/task-2\" finished with result:\nDuration: 14s\nCommand exited with code 1.\n\nCommand output:\nbitti\r\n\nLog: file:///x\n</SYSTEM_MESSAGE>"}"#;
    let rows = [
        ASKS,
        r#"{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"run_command","args":{"CommandLine":"npm test"}}]}"#,
        begins,
        r#"{"step_index":3,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","content":"Bekliyorum."}"#,
        ends,
        r#"{"step_index":5,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","content":"Ready"}"#,
    ];
    let step = "npm test Tamamlandı 1|Duration: 14s\nCommand exited with code 1.\n\nCommand output:\nbitti|";
    assert_eq!(shown("task", &rows), ["dene", step, "Bekliyorum.", "Ready"]);
    let still = "npm test Tamamlandı ||";
    assert_eq!(shown("task-on", &rows[..4]), ["dene", still, "Bekliyorum."]);
}
#[test]
fn a_question_that_agy_has_asked_stands_in_the_history() {
    // Real rows of agy 1.6.4, which ends its turn with the question.
    let asks = r#"{"step_index":4,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"ask_question","args":{"questions":"[{\"is_multi_select\":false,\"options\":[\"Kırmızı\",\"Mavi\"],\"question\":\"Hangi renk?\"}]"}}]}"#;
    let ends = r#"{"step_index":5,"source":"MODEL","type":"GENERIC","status":"CANCELED","content":"Created At: x\nCompleted At: x\nStep was canceled"}"#;
    let question = "Hangi renk?\n- [1] Kırmızı\n- [2] Mavi";
    assert_eq!(shown("question", &[ASKS, asks, ends]), ["dene", question]);
}

#[test]
fn a_picture_that_went_to_agy_is_found_again_in_the_history() {
    let folder = std::env::temp_dir().join(format!("hm-agy-picture-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let picture = folder.join("uploaded_media_1.png");
    std::fs::write(&picture, b"\x89PNG\r\n\x1a\n").unwrap();
    // Real rows of agy 1.6.4, the second one without words of the user.
    let row = |words: &str| {
        let uri = crate::json::quote(picture.to_str().unwrap());
        format!(
            r#"{{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","content":"<USER_REQUEST>\n{words}\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe user has uploaded 1 image(s):\n</ADDITIONAL_METADATA>","media":[{{"mime_type":"image/png","uri":{uri}}},{{"mime_type":"audio/wav","uri":"/x.wav"}}]}}"#
        )
    };
    let file = folder.join("transcript.jsonl");
    std::fs::write(&file, format!("{}\n{}\n", row("Bu ne?"), row(""))).unwrap();
    let agy = Connection::LocalAcp(Profile::Antigravity);
    let chat = Chat::at(agy, PathBuf::from("/p"), None).unwrap();
    let found = story(&file, &chat, None).unwrap().entries;
    std::fs::remove_dir_all(folder).unwrap();
    let sent = vec![crate::picture::Sent::File(picture)];
    let read = found.into_iter().map(|e| (e.part, e.pictures, e.sent));
    assert_eq!(
        read.collect::<Vec<_>>(),
        [
            (Part::Text("Bu ne?".into()), 1, sent.clone()),
            (Part::Text("[Görsel]".into()), 0, sent),
        ]
    );
}

#[test]
fn the_preferences_that_go_with_a_message_are_not_shown_as_words_of_the_user() {
    let framed = crate::persona::framed("Kısa yaz.").replace('\n', "\\n");
    let framed = framed.replace('"', "\\\"");
    let row = |words: &str| {
        format!(
            r#"{{"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\n{words}\n</USER_REQUEST>"}}"#
        )
    };
    let rows = [
        row(&format!("dene\\n{framed}")),
        row(&format!("{framed} ne demek?")),
    ];
    let entries = shown("persona", &[&rows[0], &rows[1]]);
    assert_eq!(entries[0], "dene");
    // What the user quotes stays.
    assert!(entries[1].ends_with("ne demek?") && entries[1].contains("Kısa yaz."));
}
