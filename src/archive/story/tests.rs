use super::*;
use crate::connection::Connection;

pub(in crate::archive) fn chat(connection: Connection) -> Chat {
    Chat::at(connection, "/proje".into(), None).unwrap()
}
/// All of a log in one pass, as if it were a single page.
pub(super) fn whole(connection: Connection, log: &str) -> Vec<Entry> {
    let chat = chat(connection);
    let mut reader = Reader::new(&chat);
    let first = reader.border();
    reader.read(log.as_bytes());
    let page = first..reader.border();
    reader.finish(page)
}
/// A story in one line per entry.
pub(in crate::archive) fn told(entries: &[Entry]) -> Vec<String> {
    let line = |e: &Entry| match &e.part {
        Part::Text(text) if e.user => format!("soru {text}"),
        Part::Text(text) => format!("yanıt {text}"),
        Part::Stopped => "durduruldu".into(),
        Part::Remark(text) => format!("not {text}"),
        Part::Thought(text) => format!("düşünce {text}"),
        Part::Plan(rows) => format!("plan {}", rows.join(", ")),
        Part::Step(t) => {
            let exit = t.exit.map_or(String::new(), |n| format!(" {n}"));
            let (input, output) = (t.input.replace('\n', " / "), t.output.replace('\n', " / "));
            format!("{} {}{exit}: {input} → {output}", t.label(), t.status)
        }
    };
    entries.iter().map(line).collect()
}
pub(super) fn steps(entries: Vec<Entry>) -> Vec<Tool> {
    let step = |e: Entry| match e.part {
        Part::Step(tool) => Some(*tool),
        _ => None,
    };
    entries.into_iter().filter_map(step).collect()
}

/// A log on the disk for the time of one test.
pub(in crate::archive) struct Log(pub std::path::PathBuf);
impl Drop for Log {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
impl Log {
    pub(in crate::archive) fn new(text: &str) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let (id, n) = (std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let log = Self(std::env::temp_dir().join(format!("ortak-story-{id}-{n}")));
        std::fs::write(&log.0, text).unwrap();
        log
    }
    /// One page, checked against what the terminal and SSH show of it.
    fn page(&self, chat: &Chat, end: Option<u64>) -> Story {
        let story = story(&self.0, chat, end).unwrap();
        let (messages, older) = Archive::page(&self.0, chat, "", end).unwrap();
        assert_eq!(spoken(&story.entries), messages, "{end:?}");
        assert_eq!(story.older, older, "{end:?}");
        story
    }
    /// All pages from the last to the first, joined in the order of the log.
    pub(super) fn pages(&self, chat: &Chat) -> Vec<Vec<Entry>> {
        let mut pages = vec![];
        let mut end = None;
        loop {
            let page = self.page(chat, end);
            pages.insert(0, page.entries);
            assert!(pages.len() < 100);
            end = Some(match page.older {
                Some(older) => older,
                None => return pages,
            })
        }
    }
}
fn spoken(entries: &[Entry]) -> Vec<chat::Message> {
    let message = |e: &Entry| match &e.part {
        Part::Text(text) => Some(chat::Message {
            user: e.user,
            text: text.clone(),
            at: e.at,
            pictures: e.pictures,
            mark: e.mark.clone(),
        }),
        _ => None,
    };
    entries.iter().filter_map(message).collect()
}

/// Records of one kind of log, for tests that need many of them.
struct Script {
    connection: Connection,
    /// Codex: raw calls with events, or finished items alone.
    items: bool,
    log: String,
    n: usize,
}
impl Script {
    fn new(connection: Connection, items: bool) -> Self {
        Self {
            connection,
            items,
            log: String::new(),
            n: 0,
        }
    }
    fn row(&mut self, kind: &str, rest: &str) {
        self.n += 1;
        let (minute, second) = (self.n / 60 % 60, self.n % 60);
        self.log.push_str(&format!(
            "{{\"timestamp\":\"2026-12-20T07:{minute:02}:{second:02}.000Z\",\"type\":\"{kind}\",{rest}}}\n"
        ))
    }
    fn event(&mut self, payload: &str) {
        self.row("event_msg", &format!(r#""payload":{{{payload}}}"#))
    }
    fn record(&mut self, payload: &str) {
        self.row("response_item", &format!(r#""payload":{{{payload}}}"#))
    }
    fn item(&mut self, item: &str) {
        self.event(&format!(r#""type":"item_completed","item":{{{item}}}"#))
    }
    /// A block of an answer in a log of Claude Code.
    fn block(&mut self, block: &str) {
        let message = format!(r#""message":{{"model":"claude-opus-4-6","content":[{{{block}}}]}}"#);
        self.row("assistant", &message)
    }
    fn claude(&self) -> bool {
        self.connection == Connection::Claude
    }
    fn asks(&mut self, text: &str) {
        if self.claude() {
            self.row("user", &format!(r#""message":{{"content":"{text}"}}"#))
        } else {
            self.event(&format!(r#""type":"user_message","message":"{text}""#))
        }
    }
    fn says(&mut self, text: &str) {
        if self.claude() {
            self.block(&format!(r#""type":"text","text":"{text}""#))
        } else if self.items {
            self.item(&format!(
                r#""type":"AgentMessage","phase":"final_answer","content":[{{"text":"{text}"}}]"#
            ))
        } else {
            self.event(&format!(r#""type":"agent_message","message":"{text}""#))
        }
    }
    fn thinks(&mut self, text: &str) {
        if self.claude() {
            return self.block(&format!(r#""type":"thinking","thinking":"{text}""#));
        }
        if self.items {
            self.item(&format!(r#""type":"Reasoning","summary_text":["{text}"]"#))
        } else {
            self.event(&format!(r#""type":"agent_reasoning","text":"{text}""#))
        }
        self.record(&format!(
            r#""type":"reasoning","summary":[{{"text":"{text}"}}]"#
        ))
    }
    fn calls(&mut self, id: usize) {
        if self.claude() {
            self.block(&format!(
                r#""type":"tool_use","id":"t{id}","name":"Bash","input":{{"command":"komut {id}"}}"#
            ))
        } else if !self.items {
            self.record(&format!(r#""type":"function_call","name":"exec_command","call_id":"t{id}","arguments":"{{\"cmd\":\"komut {id}\"}}""#))
        }
    }
    fn ends(&mut self, id: usize, output: &str) {
        let command = format!(
            r#""id":"t{id}","call_id":"t{id}","command":["bash","-lc","komut {id}"],"aggregated_output":"{output}","exit_code":0"#
        );
        if self.claude() {
            self.row("user", &format!(r#""toolUseResult":{{"stdout":"{output}"}},"message":{{"content":[{{"type":"tool_result","tool_use_id":"t{id}","content":"x"}}]}}"#))
        } else if self.items {
            self.item(&format!(r#""type":"CommandExecution",{command}"#))
        } else {
            self.event(&format!(r#""type":"exec_command_end",{command}"#));
            self.record(&format!(r#""type":"function_call_output","call_id":"t{id}","output":"Exit code: 0\nOutput:\n-""#))
        }
    }
}
const LOGS: [(Connection, bool); 3] = [
    (Connection::Claude, false),
    (Connection::Codex, false),
    (Connection::Codex, true),
];

#[test]
fn aborted_questions_are_distinct_on_both_plain_and_detailed_pages() {
    let mut script = Script::new(Connection::Codex, true);
    for question in [
        r#""type":"user_message","message":"devam""#,
        r#""type":"item_completed","item":{"type":"UserMessage","content":[{"type":"local_image","path":"/missing.png"}]}"#,
    ] {
        script.event(question);
        script.event(r#""type":"turn_aborted","reason":"interrupted""#);
        script.event(question);
    }
    let read = Log::new(&script.log)
        .pages(&chat(Connection::Codex))
        .concat();
    assert_eq!(
        told(&read),
        [
            "soru devam",
            "durduruldu",
            "soru devam",
            "soru [Görsel]",
            "durduruldu",
            "soru [Görsel]"
        ]
    );
}

#[test]
fn pictures_stand_with_the_message_they_went_with() {
    // `Log::page` compares every message with what `Archive::page` says.
    let image =
        r#"{"type":"image","source":{"type":"base64","media_type":"image/png","data":"aa"}}"#;
    let text = r#"{"type":"text","text":"Bu ne?"}"#;
    let claude =
        |parts: &str| format!("{{\"type\":\"user\",\"message\":{{\"content\":[{parts}]}}}}\n");
    let log = claude(&format!("{image},{image},{text}")) + &claude(image);
    let local = r#"{"type":"local_image","path":"/a.png"}"#;
    let codex = |parts: &str| {
        let item = format!("{{\"type\":\"UserMessage\",\"content\":[{parts}]}}");
        let event = format!("{{\"type\":\"item_completed\",\"item\":{item}}}");
        format!("{{\"type\":\"event_msg\",\"payload\":{event}}}\n")
    };
    let items = codex(&format!("{local},{local},{text}")) + &codex(local);
    for (connection, log) in [(Connection::Claude, log), (Connection::Codex, items)] {
        let pages = Log::new(&log).pages(&chat(connection));
        let read = pages.concat();
        assert_eq!(
            told(&read),
            ["soru Bu ne?", "soru [Görsel]"],
            "{connection:?}"
        );
        assert_eq!(
            (read[0].pictures, read[1].pictures),
            (2, 0),
            "{connection:?}"
        );
    }
}

#[test]
fn the_pictures_of_a_message_come_from_the_log_or_from_their_place() {
    let bytes = |name: &str| [b"\x89PNG\r\n\x1a\n", name.as_bytes()].concat();
    let encoded = |name: &str| {
        let mut data = String::new();
        crate::picture::encode(&bytes(name), &mut data);
        data
    };
    let held = |name: &str| Sent::Data(bytes(name).into());
    let sent = |connection, log: &str| {
        let pages = Log::new(log).pages(&chat(connection));
        let read = pages.concat().into_iter();
        read.map(|e| (e.pictures, e.sent)).collect::<Vec<_>>()
    };
    let claude = |sources: &[String]| {
        let parts = sources
            .iter()
            .map(|s| format!(r#"{{"type":"image","source":{s}}},"#));
        let parts = parts.collect::<String>() + r#"{"type":"text","text":"Bu ne?"}"#;
        format!("{{\"type\":\"user\",\"message\":{{\"content\":[{parts}]}}}}\n")
    };
    let inside = format!(
        r#"{{"type":"base64","media_type":"image/png","data":"{}"}}"#,
        encoded("a")
    );
    let web = r#"{"type":"url","url":"https://ornek.dev/a.png"}"#.to_owned();
    assert_eq!(
        sent(Connection::Claude, &claude(&[inside, web])),
        [(2, vec![held("a")])]
    );

    // Codex names the files, and its model got them as they were then.
    let file = std::env::temp_dir().join(format!("ortak-story-{}.png", std::process::id()));
    std::fs::write(&file, bytes("changed")).unwrap();
    let copies = |names: &[&str]| {
        let parts = names.iter().map(|name| {
            let data = encoded(name);
            format!(r#"{{"type":"input_image","image_url":"data:image/png;base64,{data}"}}"#)
        });
        let parts = parts.collect::<Vec<_>>().join(",");
        format!(
            "{{\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":[{parts}]}}}}\n"
        )
    };
    let asks = |text: &str, files: &[&Path]| {
        let files = files
            .iter()
            .map(|f| crate::json::quote(f.to_str().unwrap()));
        let files = files.collect::<Vec<_>>().join(",");
        format!(
            "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"user_message\",\"message\":\"{text}\",\"images\":[],\"local_images\":[{files}]}}}}\n"
        )
    };
    let gone = Path::new("/yok/ortak/c.png");
    let log = copies(&["b", "c"])
        + &asks("İki", &[&file, gone])
        + &asks("Yalnız yolu", &[&file, gone])
        + &asks("Hiç", &[]);
    let read = sent(Connection::Codex, &log);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(
        read,
        [
            (2, vec![held("b"), held("c")]),
            (2, vec![Sent::File(file)]),
            (0, vec![])
        ]
    );
}

#[test]
fn a_page_does_not_unpack_the_pictures_of_the_page_before_it() {
    let row = r#"{"type":"user","message":{"content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}},{"type":"text","text":"Bak"}]}}"#;
    let chat = chat(Connection::Claude);
    let log = Log::new(&format!("{row}\n{row}\n"));
    let mut archive = Archive::new(&log.0, &chat, "").unwrap();
    let mut reader = Reader::new(&chat);
    reader
        .prepare(&mut archive, Some(row.len() as u64 + 1))
        .unwrap();
    let first = reader.border();
    reader.read(row.as_bytes());
    let sent = reader.draft.entries.iter();
    let sent: Vec<_> = sent.map(|e| (e.pictures, e.sent.len())).collect();
    assert_eq!((first, sent), (1, vec![(1, 0), (1, 1)]));
}

#[test]
fn the_messages_are_those_of_a_page_wherever_it_ends() {
    for (connection, items) in LOGS {
        let mut s = Script::new(connection, items);
        for text in ["Soru", "Soru", " \\n", "Devam et"] {
            s.asks(text);
            s.thinks("Düşünüyorum");
            s.calls(s.n);
            s.says("Yanıt");
            s.says("Yanıt");
            s.ends(s.n - 3, "çıktı");
            s.says("\\nYanıt\\n")
        }
        // A log can end in the middle of a record.
        s.log.push_str("{\"type\":\"user\",\"mes");
        let (log, chat) = (Log::new(&s.log), chat(connection));
        // Around every end of a record, and in the middle of some.
        let records = s
            .log
            .match_indices('\n')
            .flat_map(|(n, _)| [n, n + 1, n + 2]);
        for end in records.chain((0..s.log.len()).step_by(97)) {
            log.page(&chat, Some(end as u64));
        }
        let story = log.page(&chat, None);
        assert_eq!(story.entries, whole(connection, &s.log));
        assert!(story.entries.len() > 12);
    }
}

#[test]
fn equal_messages_on_both_sides_of_a_page_are_both_shown() {
    // In one window the second is a repeated event. A page cannot see that.
    for (connection, items) in LOGS {
        let mut s = Script::new(connection, items);
        s.asks("Soru");
        s.says("Aynı");
        s.calls(1);
        s.ends(1, &"x".repeat(WINDOW as usize - 200));
        s.says("Aynı");
        let (log, chat) = (Log::new(&s.log), chat(connection));
        let pages = log.pages(&chat);
        assert_eq!(pages.len(), 2);
        assert_eq!(told(&pages[0])[1], "yanıt Aynı");
        assert_eq!(told(&pages[1]).last().unwrap(), "yanıt Aynı");
        assert_eq!(whole(connection, &s.log).len(), 3);
    }
}

#[test]
fn an_api_chat_has_only_its_messages() {
    let rows = [
        r#"{"at":1798000000,"user":"Soru","assistant":"Yanıt"}"#,
        r#"{"at":1798000100,"user":"Yanıt","assistant":"","type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Bash","input":{}}]}}"#,
    ];
    for connection in [Connection::OpenAI, Connection::Anthropic] {
        let log = Log::new(&rows.join("\n"));
        let story = log.page(&chat(connection), None);
        assert_eq!(
            told(&story.entries),
            ["soru Soru", "yanıt Yanıt", "soru Yanıt"]
        );
        assert_eq!(story.entries[1].at, Some(1_798_000_000));
    }
}

#[test]
fn windows_without_a_message_give_their_steps() {
    // Three windows of output between the question and the end of the log.
    for (connection, items) in LOGS {
        let mut s = Script::new(connection, items);
        s.asks("Soru");
        for id in 0..7 {
            s.calls(id);
            s.ends(id, &"x".repeat(WINDOW as usize / 2 - 4096))
        }
        let story = Log::new(&s.log).page(&chat(connection), None);
        let lines = told(&story.entries);
        assert_eq!(lines[0], "soru Soru");
        let ids = lines[1..].iter().map(|l| l.split(" → ").next().unwrap());
        let all = (0..7).map(|id| {
            format!(
                "{} Tamamlandı{}: komut {id}",
                if s.claude() { "Bash" } else { "Komut" },
                if s.claude() { "" } else { " 0" }
            )
        });
        assert_eq!(ids.collect::<Vec<_>>(), all.collect::<Vec<_>>());
        assert_eq!(story.older, None);
    }
}

#[test]
fn the_search_for_a_message_ends_after_eight_windows() {
    let mut s = Script::new(Connection::Codex, true);
    s.asks("Soru");
    for id in 0..24 {
        s.ends(id, &"x".repeat(WINDOW as usize / 2 - 4096))
    }
    let (log, chat) = (Log::new(&s.log), chat(Connection::Codex));
    let last = log.page(&chat, None);
    assert_eq!(steps(last.entries).len(), 16);
    let first = log.page(&chat, last.older);
    assert_eq!((first.entries.len(), first.older), (9, None));
    assert!(first.entries[0].user);
}

#[test]
fn pages_share_no_step_and_lose_none() {
    for (connection, items) in LOGS {
        let mut s = Script::new(connection, items);
        for id in 0..600 {
            if id % 30 == 0 {
                s.asks(&format!("Soru {id}"))
            }
            if id % 7 == 0 {
                s.thinks(&format!("Düşünce {id}"))
            }
            // Three calls run side by side, and long ones end much later.
            s.calls(id);
            let size = if id % 100 == 0 {
                300_000
            } else {
                100 + id * 977 % 9000
            };
            if id >= 3 {
                s.ends(id - 3, &format!("{} {}", "x".repeat(size), id - 3))
            }
            if id % 30 == 29 {
                s.says(&format!("Yanıt {id}"))
            }
        }
        let (log, chat) = (Log::new(&s.log), chat(connection));
        let pages = log.pages(&chat);
        assert!(pages.len() >= 4, "{}", pages.len());
        assert_eq!(pages.concat(), whole(connection, &s.log));
        let steps = steps(pages.concat());
        let done = steps.iter().filter(|t| t.status == "Tamamlandı").count();
        // The last three calls have no result in the log.
        assert_eq!((done, steps.len()), (597, if items { 597 } else { 600 }));
    }
}

#[test]
fn a_result_is_found_far_behind_the_page_of_its_call() {
    // One message in each window, so every page is one window.
    let long = |connection, windows: usize| {
        let mut s = Script::new(connection, false);
        s.asks("Soru");
        s.calls(0);
        for id in 1..=windows {
            s.says(&format!("Ara {id}"));
            s.calls(id);
            let size = if id == 2 {
                3 * WINDOW / 2
            } else {
                WINDOW - 4096
            };
            s.ends(id, &"x".repeat(size as usize))
        }
        if s.claude() {
            s.ends(0, "geç")
        } else {
            s.record(r#""type":"function_call_output","call_id":"t0","output":"Exit code: 0\nOutput:\ngeç""#)
        }
        s.says("Bitti");
        let pages = Log::new(&s.log).pages(&chat(connection));
        assert!(pages.len() >= windows, "{}", pages.len());
        // The late result alone is no second step.
        let mut steps = steps(pages.concat());
        assert_eq!(steps.len(), windows + 1);
        let first = steps.remove(0);
        assert!(steps.iter().all(|t| t.status == "Tamamlandı"));
        (first.status, first.output)
    };
    for connection in [Connection::Claude, Connection::Codex] {
        assert_eq!(long(connection, 5), ("Tamamlandı".into(), "geç".into()));
        // Further away it is not worth the time.
        assert_eq!(long(connection, 11), ("Durduruldu".into(), "".into()));
    }
}

#[test]
fn the_windows_ahead_join_without_a_gap() {
    let line = |n: u64| "x".repeat(n as usize) + "\n";
    let sizes = [10, WINDOW - 20, 40, 3 * WINDOW, 5, 5];
    let text = sizes.map(line).concat() + "son";
    let (file, chat) = (Log::new(&text), chat(Connection::Codex));
    let mut log = Archive::new(&file.0, &chat, "").unwrap();
    let (mut from, mut all) = (0, vec![]);
    while from < text.len() as u64 {
        let (bytes, next) = after(&mut log, from).unwrap();
        assert!(next > from && (next == text.len() as u64 || bytes.ends_with(b"\n")));
        all.extend(bytes);
        from = next
    }
    assert!(all == text.as_bytes());
    assert_eq!(after(&mut log, from).unwrap(), (vec![], from));
    // A record beyond the limit is passed over, as everywhere in the archive.
    let file = Log::new(&(line(10) + &line(RECORD_LIMIT + 9) + "son"));
    let mut log = Archive::new(&file.0, &chat, "").unwrap();
    assert_eq!(after(&mut log, 11).unwrap(), (vec![], 11 + RECORD_LIMIT));
}

#[test]
fn the_head_of_a_log_says_whether_it_keeps_items() {
    // A fork begins with the raw records of its parent, without their items.
    let copied = |mode: &str| {
        let mut s = Script::new(Connection::Codex, false);
        s.row("session_meta", &format!(r#""payload":{{"id":"a"{mode}}}"#));
        s.asks("Soru");
        for id in 0..3 {
            s.record(&format!(
                r#""type":"custom_tool_call","name":"exec","call_id":"{id}","input":"betik""#
            ));
            let output = "x".repeat(WINDOW as usize / 2);
            s.record(&format!(
                r#""type":"custom_tool_call_output","call_id":"{id}","output":"{output}""#
            ))
        }
        s.record(r#""type":"reasoning","summary":[{"text":"Düşünce"}]"#);
        s.says("Yanıt");
        let page = Log::new(&s.log).page(&chat(Connection::Codex), None);
        // Beside the answer there can be a call and a thought.
        page.entries.len() - 1
    };
    assert_eq!(copied(r#","history_mode":"paginated""#), 0);
    // An older log has no other trace of them.
    assert_eq!(copied(r#","history_mode":"legacy""#), 2);
    assert_eq!(copied(""), 2);
}

#[test]
fn a_page_with_nothing_but_a_summary_goes_on_to_a_question() {
    let mut s = Script::new(Connection::Claude, false);
    s.asks("Soru");
    s.calls(1);
    s.ends(1, &"x".repeat(WINDOW as usize));
    s.row(
        "user",
        r#""isCompactSummary":true,"message":{"content":"Özet"}"#,
    );
    let (log, chat) = (Log::new(&s.log), chat(Connection::Claude));
    // The page counts the summary as a message, so it ends there.
    assert_eq!(Archive::page(&log.0, &chat, "", None).unwrap().0.len(), 1);
    let story = story(&log.0, &chat, None).unwrap();
    assert_eq!(told(&story.entries)[0], "soru Soru");
    assert_eq!((story.entries.len(), story.older), (2, None));
}

#[test]
fn no_entry_grows_without_a_limit() {
    let long = "ş".repeat(300_000);
    let mut s = Script::new(Connection::Codex, true);
    s.asks(&long);
    s.thinks(&long);
    s.item(&format!(
        r#""type":"AgentMessage","phase":"commentary","content":[{{"text":"{long}"}}]"#
    ));
    s.item(&format!(
        r#""type":"CommandExecution","id":"c","command":["{long}"],"aggregated_output":"{long}son""#
    ));
    s.item(&format!(r#""type":"FileChange","id":"f","changes":{{"/proje/{long}":{{"type":"add","content":"{long}"}}}}"#));
    s.record(&format!(r#""type":"function_call","name":"update_plan","call_id":"p","arguments":"{{\"plan\":[{{\"step\":\"{long}\"}}]}}""#));
    let story = Log::new(&s.log).page(&chat(Connection::Codex), None);
    let mut joined = [String::new(), String::new(), String::new()];
    for entry in &story.entries {
        match &entry.part {
            Part::Text(t) | Part::Remark(t) | Part::Thought(t) => {
                assert!(t.len() <= 96 * 1024);
                let kind = match &entry.part {
                    Part::Text(_) => 0,
                    Part::Remark(_) => 1,
                    _ => 2,
                };
                joined[kind].push_str(t)
            }
            Part::Plan(rows) => assert!(rows[0].len() <= 1280),
            Part::Stopped => panic!("no aborted turn in this log"),
            Part::Step(t) => {
                assert!(t.input.len() <= 4096 && t.input.ends_with("kısaltıldı."));
                assert!(t.output.len() <= 8192 && t.patch.len() <= 256 * 1024);
                assert!(t.output.is_empty() || t.output.ends_with("son"));
                assert_eq!(t.patch.is_empty(), t.kind != "fileChange")
            }
        }
    }
    // What is split stays complete.
    assert!(joined.iter().all(|t| *t == long));
}

#[test]
fn a_file_that_cannot_be_read_is_an_error() {
    let missing = std::env::temp_dir().join("ortak-story-yok");
    assert!(story(&missing, &chat(Connection::Codex), None).is_err());
    let empty = Log::new("").page(&chat(Connection::Claude), None);
    assert_eq!(empty, Story::default());
}
