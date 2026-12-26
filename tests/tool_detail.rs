//! What the local window learns about each tool step, from the provider's lines
//! to the event. The programs are replaced by one that replays the lines below.
#![cfg(unix)]
use huddlemux_core::{
    chat::Chat,
    connection::{Connection, Profile},
    engine::Engine,
    hud::Hud,
    stream::{Answer, Ask, CommandInfo, Event, Sink, Tool},
};
use std::{
    fs,
    os::unix::fs::symlink,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Duration,
};

/// The steps are the same for every ACP agent. This one is started without asking
/// for its version first, which has a short time limit.
const ACP: Connection = Connection::LocalAcp(Profile::OpenCode);

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Fixture {
    fn new(lines: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "ortak-step-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        let home = home.canonicalize().unwrap();
        fs::create_dir(home.join("Türkçe proje")).unwrap();
        fs::create_dir(home.join("bin")).unwrap();
        fs::write(home.join("lines"), lines).unwrap();
        // Links to one file: macOS examines every new program before its first
        // start, one after the other, and with many copies that takes seconds.
        let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/replay_peer.py");
        for p in ["opencode", "codex", "claude"] {
            symlink(peer, home.join("bin").join(p)).unwrap()
        }
        Self(home)
    }
}

/// One turn as a window sees it.
struct Turn {
    hud: Hud,
    events: Vec<Event>,
    /// Answer, remarks and steps in the order they came.
    story: Vec<String>,
    asked: Vec<String>,
    /// How the turn ended.
    end: Result<(), String>,
    /// Cards that stay open until another request is refused.
    open: Option<Vec<u64>>,
}
impl Sink for Turn {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, text: &str) {
        self.tell("yanıt", text)
    }
    fn event(&mut self, e: Event) {
        match &e {
            // An empty one starts the next remark.
            Event::Remark(text) if text.is_empty() => self.story.push("not ".into()),
            Event::Remark(text) => self.tell("not", text),
            Event::Tool(t) => {
                let row = format!("adım {}", t.id);
                if !self.story.contains(&row) {
                    self.story.push(row)
                }
            }
            _ => {}
        }
        self.events.push(e)
    }
    fn approve(&mut self, _: &str, detail: &str) -> bool {
        self.asked.push(detail.into());
        true
    }
    fn request(&mut self, key: u64, ask: &Ask) -> Option<Answer> {
        self.approve(&ask.action, &ask.detail);
        let Some(open) = &mut self.open else {
            return Some(Answer::Allow);
        };
        open.push(key);
        None
    }
    fn decision(&mut self) -> Option<(u64, Answer)> {
        let refused = |e: &Event| matches!(e, Event::Tool(t) if !t.reason.is_empty());
        self.events.iter().any(refused).then_some(())?;
        Some((self.open.as_mut()?.pop()?, Answer::Allow))
    }
}
impl Turn {
    /// Adds to the last piece of the story, if it is of the same kind.
    fn tell(&mut self, kind: &str, text: &str) {
        match self.story.last_mut() {
            Some(last) if last.starts_with(kind) => last.push_str(text),
            _ => self.story.push(format!("{kind} {text}")),
        }
    }
    /// The answer as it is shown, copied and shared.
    fn answer(&self) -> String {
        let pieces = self.story.iter().filter_map(|s| s.strip_prefix("yanıt "));
        pieces.collect()
    }
    /// Runs the calling test again in a process that knows only the fixture. The
    /// outer one gets None. The programs and files of this computer stay untouched.
    fn replay(test: &str, connection: Connection, lines: &str) -> Option<Self> {
        let turn = Self::run(test, connection, lines, None)?;
        assert_eq!(turn.end, Ok(()));
        Some(turn)
    }
    fn run(
        test: &str,
        connection: Connection,
        lines: &str,
        open: Option<Vec<u64>>,
    ) -> Option<Self> {
        if std::env::var_os("ORTAK_REPLAY").is_none() {
            let f = Fixture::new(lines);
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test])
                .env_clear()
                .env("HOME", &f.0)
                .env("PATH", format!("{}/bin:/usr/bin:/bin", f.0.display()))
                .env("ORTAK_REPLAY", "1")
                .current_dir(f.0.join("Türkçe proje"))
                .status()
                .unwrap();
            assert!(status.success());
            return None;
        }
        let mut chat = Chat::at(connection, std::env::current_dir().unwrap(), None).unwrap();
        let mut turn = Self {
            hud: Hud::new(&chat, &Default::default()),
            events: vec![],
            story: vec![],
            asked: vec![],
            end: Ok(()),
            open,
        };
        let home = huddlemux_core::system::own().unwrap();
        let mut engine = Engine::default();
        turn.end = engine.send(&mut chat, &home, "dene", &mut turn);
        // The chat is closed when everything has come in, also what is said late.
        let replayed = PathBuf::from(std::env::var_os("HOME").unwrap()).join("replayed");
        for _ in 0..500 {
            if turn.end.is_err() || replayed.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(20))
        }
        thread::sleep(Duration::from_millis(100));
        drop(engine);
        Some(turn)
    }
    /// The steps with their parts put together, like the desktop does.
    fn steps(&self) -> Vec<Tool> {
        let mut all: Vec<Tool> = vec![];
        for e in &self.events {
            let Event::Tool(new) = e else { continue };
            let Some(t) = all.iter_mut().find(|t| t.id == new.id) else {
                all.push(new.clone());
                continue;
            };
            for (old, new) in [
                (&mut t.kind, &new.kind),
                (&mut t.patch, &new.patch),
                (&mut t.input, &new.input),
                (&mut t.output, &new.output),
                (&mut t.reason, &new.reason),
            ] {
                if !new.is_empty() {
                    old.clone_from(new)
                }
            }
            t.exit = new.exit.or(t.exit);
            t.status.clone_from(&new.status)
        }
        all
    }
    /// What the provider was told about its requests, in the order it asked.
    fn answers(&self) -> Vec<String> {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let wire = fs::read_to_string(home.join("wire")).unwrap();
        let own = [
            r#""method":"#,
            r#""type":"control_request""#,
            r#""type":"user""#,
        ];
        let answers = wire.lines().filter(|l| !own.iter().any(|w| l.contains(w)));
        answers.map(str::to_owned).collect()
    }
    fn commands(&self) -> Vec<Vec<CommandInfo>> {
        let lists = self.events.iter().filter_map(|e| match e {
            Event::Commands(list) => Some(list.clone()),
            _ => None,
        });
        lists.collect()
    }
}
fn command(name: &str, description: &str, hint: &str) -> CommandInfo {
    CommandInfo {
        name: name.into(),
        description: description.into(),
        hint: hint.into(),
    }
}

#[test]
fn claude_code_commands_come_with_the_handshake_and_change_later() {
    let Some(turn) = Turn::replay(
        "claude_code_commands_come_with_the_handshake_and_change_later",
        Connection::Claude,
        r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x","slash_commands":["review"]}
        {"type":"system","subtype":"commands_changed","commands":[{"name":"özet","description":"Kısalt","argumentHint":""}]}
        {"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#,
    ) else {
        return;
    };
    assert_eq!(
        turn.commands(),
        [
            vec![command("review", "Bir isteği incele", "[no]")],
            vec![command("özet", "Kısalt", "")]
        ]
    );
}

#[test]
fn acp_commands_come_with_an_update() {
    let Some(turn) = Turn::replay(
        "acp_commands_come_with_an_update",
        ACP,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"demo","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"plan","description":"Plan yap","input":{"hint":"konu"}},{"name":"web","description":"Ara"}]}}}"#,
    ) else {
        return;
    };
    assert_eq!(
        turn.commands(),
        [vec![
            command("plan", "Plan yap", "konu"),
            command("web", "Ara", "")
        ]]
    );
}

#[test]
fn a_codex_command_is_followed_from_start_to_end() {
    let Some(turn) = Turn::replay(
        "a_codex_command_is_followed_from_start_to_end",
        Connection::Codex,
        r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"/bin/zsh -lc 'cargo test && echo ı'","status":"inProgress"}}}
        {"method":"item/commandExecution/outputDelta","params":{"threadId":"demo","turnId":"t","itemId":"c","delta":"running 2"}}
        {"method":"item/commandExecution/outputDelta","params":{"threadId":"baska","turnId":"t","itemId":"c","delta":"ALT AJAN"}}
        {"method":"item/commandExecution/outputDelta","params":{"threadId":"demo","turnId":"t","itemId":"c","delta":" tests\n"}}
        {"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#,
    ) else {
        return;
    };
    let steps = turn.steps();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].input, "cargo test && echo ı");
    // The last pieces are not lost when the turn ends before the command.
    assert_eq!(steps[0].output, "running 2 tests");
    assert_eq!(steps[0].status, "Çalışıyor");
    assert_eq!(steps[0].detail, "");
    assert!(
        !turn
            .hud
            .progress
            .finished
            .iter()
            .any(|l| l.contains("cargo"))
    );
}

#[test]
fn the_last_output_of_a_codex_command_survives_a_turn_that_breaks_off() {
    let start = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"make","status":"inProgress"}}}
        {"method":"item/commandExecution/outputDelta","params":{"threadId":"demo","turnId":"t","itemId":"c","delta":"derleniyor\n"}}
        {"method":"item/commandExecution/outputDelta","params":{"threadId":"demo","turnId":"t","itemId":"c","delta":"hata: ı.c\n"}}
        !"#;
    let Some(turn) = Turn::run(
        "the_last_output_of_a_codex_command_survives_a_turn_that_breaks_off",
        Connection::Codex,
        start,
        None,
    ) else {
        return;
    };
    assert!(turn.end.as_ref().unwrap_err().contains("sonlandı"));
    // The second piece came too soon after the first one to be shown at once.
    assert_eq!(turn.steps()[0].output, "derleniyor\nhata: ı.c");
}

#[test]
fn claude_code_steps_show_commands_results_and_diffs_of_the_main_chat_only() {
    let Some(turn) = Turn::replay(
        "claude_code_steps_show_commands_results_and_diffs_of_the_main_chat_only",
        Connection::Claude,
        r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}
        {"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"b","name":"Bash","input":{"command":"cd alt && ls 'ı ş'"}}]}}
        {"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"a","name":"Task","input":{"description":"Ara","subagent_type":"Explore"}}]}}
        {"type":"assistant","session_id":"s","parent_tool_use_id":"a","message":{"content":[{"type":"tool_use","id":"n","name":"Bash","input":{"command":"ALT AJAN"}}]}}
        {"type":"user","session_id":"s","parent_tool_use_id":"a","message":{"content":[{"type":"tool_result","tool_use_id":"n","content":"ALT AJAN"}]},"tool_use_result":{"stdout":"ALT AJAN","stderr":""}}
        {"type":"user","session_id":"s","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"bir","is_error":false}]},"tool_use_result":{"stdout":"bir","stderr":"","interrupted":false,"isImage":false}}
        {"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"w","name":"Write","input":{"file_path":"yeni dosya.md","content":"Şu\n"}}]}}
        {"type":"user","session_id":"s","message":{"content":[{"type":"tool_result","tool_use_id":"w","content":"File created successfully"}]},"tool_use_result":{"type":"create","filePath":"yeni dosya.md","content":"Şu\n","structuredPatch":[],"originalFile":null}}
        {"type":"user","session_id":"s","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"ALT AJAN"}]},"tool_use_result":{"status":"completed"}}
        {"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#,
    ) else {
        return;
    };
    let steps = turn.steps();
    assert_eq!(steps.len(), 2, "{steps:?}");
    let (ls, new) = (&steps[0], &steps[1]);
    assert_eq!((ls.id.as_str(), ls.label()), ("b", "Bash"));
    assert_eq!(
        (ls.input.as_str(), ls.output.as_str()),
        ("cd alt && ls 'ı ş'", "bir")
    );
    assert_eq!(
        (new.label(), new.input.as_str()),
        ("Write", "yeni dosya.md")
    );
    assert_eq!(
        new.patch,
        "--- /dev/null\n+++ b/yeni dosya.md\n@@ -0,0 +1,1 @@\n+Şu"
    );
    assert!(steps.iter().all(|t| t.status == "Tamamlandı"));
    assert!(!format!("{:?}", turn.events).contains("ALT AJAN"));
    // Activity lines keep their whitelisted hints and gain nothing.
    let lines = turn.hud.progress.finished.iter();
    let names = lines.map(|l| l.split("  ").next().unwrap());
    assert_eq!(
        names.collect::<Vec<_>>(),
        ["✓ Bash", "✓ Write · yeni dosya.md"]
    );
}

#[test]
fn claude_code_text_after_a_step_is_a_paragraph_of_its_own() {
    let Some(turn) = Turn::replay(
        "claude_code_text_after_a_step_is_a_paragraph_of_its_own",
        Connection::Claude,
        r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}
        {"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}
        {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Dosyaya "}}}
        {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"bakıyorum."}}}
        {"type":"stream_event","parent_tool_use_id":"ajan","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}
        {"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"b","name":"Bash","input":{"command":"ls"}}]}}
        {"type":"user","session_id":"s","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"bir"}]},"tool_use_result":{"stdout":"bir","stderr":""}}
        {"type":"tool_use_summary","session_id":"s","summary":"Klasör okundu"}
        {"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}
        {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"\nBuldum."}}}
        {"type":"result","subtype":"success","session_id":"s","result":"Buldum."}"#,
    ) else {
        return;
    };
    assert_eq!(turn.answer(), "Dosyaya bakıyorum.\n\nBuldum.");
    assert_eq!(
        turn.story,
        [
            "yanıt Dosyaya bakıyorum.",
            "adım b",
            "not Klasör okundu",
            "yanıt \n\nBuldum."
        ]
    );
}

#[test]
fn acp_text_after_a_step_is_a_paragraph_of_its_own() {
    let rows = updates(&[
        r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Dosyaya "}}"#,
        r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"bakıyorum."}}"#,
        r#"{"sessionUpdate":"tool_call","toolCallId":"r","kind":"read","title":"Oku","status":"pending"}"#,
        r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Bul"}}"#,
        // News about a known step does not cut the sentence.
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"r","status":"completed"}"#,
        r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"dum."}}"#,
    ]);
    let test = "acp_text_after_a_step_is_a_paragraph_of_its_own";
    let Some(turn) = Turn::replay(test, ACP, &rows) else {
        return;
    };
    assert_eq!(turn.answer(), "Dosyaya bakıyorum.\n\nBuldum.");
}

#[test]
fn codex_messages_are_paragraphs_and_remarks_come_in_order() {
    let Some(turn) = Turn::replay(
        "codex_messages_are_paragraphs_and_remarks_come_in_order",
        Connection::Codex,
        r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"agentMessage","id":"n1","phase":"commentary","text":""}}}
        {"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"t","itemId":"n1","delta":"Önce "}}
        {"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"t","itemId":"n1","delta":"bakıyorum."}}
        {"method":"item/completed","params":{"threadId":"demo","turnId":"t","item":{"type":"agentMessage","id":"n1","phase":"commentary","text":"Önce bakıyorum."}}}
        {"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"ls","status":"inProgress"}}}
        {"method":"item/completed","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"ls","status":"completed","exitCode":0}}}
        {"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"agentMessage","id":"n2","phase":"commentary","text":""}}}
        {"method":"item/completed","params":{"threadId":"demo","turnId":"t","item":{"type":"agentMessage","id":"n2","phase":"commentary","text":"Şimdi yazıyorum."}}}
        {"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"agentMessage","id":"m1","text":""}}}
        {"method":"item/agentMessage/delta","params":{"threadId":"demo","turnId":"t","itemId":"m1","delta":"Bitti."}}
        {"method":"item/completed","params":{"threadId":"demo","turnId":"t","item":{"type":"agentMessage","id":"m1","text":"Bitti."}}}
        {"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"agentMessage","id":"m2","text":""}}}
        {"method":"item/completed","params":{"threadId":"demo","turnId":"t","item":{"type":"agentMessage","id":"m2","text":"Testler geçti."}}}
        {"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#,
    ) else {
        return;
    };
    assert_eq!(
        turn.story,
        [
            "not Önce bakıyorum.",
            "adım c",
            "not Şimdi yazıyorum.",
            "yanıt Bitti.\n\nTestler geçti.\n"
        ]
    );
}

#[test]
fn claude_code_tasks_become_the_plan_also_when_a_sub_agent_changes_them() {
    let Some(turn) = Turn::replay(
        "claude_code_tasks_become_the_plan_also_when_a_sub_agent_changes_them",
        Connection::Claude,
        r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}
        {"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"1","name":"TaskCreate","input":{"subject":"Şemayı oku","description":"-"}}]}}
        {"type":"user","session_id":"s","message":{"content":[{"type":"tool_result","tool_use_id":"1","content":"-"}]},"tool_use_result":{"task":{"id":"1","subject":"Şemayı oku"}}}
        {"type":"assistant","session_id":"s","parent_tool_use_id":"ajan","message":{"content":[{"type":"tool_use","id":"2","name":"TaskUpdate","input":{"taskId":"1","status":"in_progress"}}]}}
        {"type":"user","session_id":"s","parent_tool_use_id":"ajan","message":{"content":[{"type":"tool_result","tool_use_id":"2","content":"Updated task #1 status"}]}}
        {"type":"assistant","session_id":"s","parent_tool_use_id":"ajan","message":{"content":[{"type":"tool_use","id":"3","name":"TodoWrite","input":{"todos":[{"content":"Alt liste","status":"pending"}]}}]}}
        {"type":"user","session_id":"s","parent_tool_use_id":"ajan","message":{"content":[{"type":"tool_result","tool_use_id":"3","content":"-"}]}}
        {"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#,
    ) else {
        return;
    };
    let plans = turn.events.iter().filter_map(|e| match e {
        Event::Plan(rows) => Some(rows.join("|")),
        _ => None,
    });
    assert_eq!(
        plans.collect::<Vec<_>>(),
        ["Bekliyor · Şemayı oku", "Sürüyor · Şemayı oku"]
    );
    assert!(turn.steps().is_empty(), "{:?}", turn.steps());
    assert_eq!(turn.hud.progress.tools, 0);
}

/// Lines of one ACP session, given as the update objects.
fn updates(rows: &[&str]) -> String {
    let line = |u: &&str| {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"demo","update":{u}}}}}"#
        )
    };
    rows.iter().map(line).collect::<Vec<_>>().join("\n")
}

#[test]
fn acp_steps_show_what_was_asked_and_a_growing_output_at_a_calm_pace() {
    let mut rows = vec![
        r#"{"sessionUpdate":"tool_call","toolCallId":"r","kind":"execute","title":"Çalıştır","status":"pending","rawInput":{}}"#.to_owned(),
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"r","status":"in_progress","rawInput":{"command":"seq 3000"}}"#.into(),
    ];
    let mut text = String::new();
    for n in 1..=3000 {
        text.push_str(&format!("{n}\\n"));
        if n % 5 == 0 {
            rows.push(format!(
                r#"{{"sessionUpdate":"tool_call_update","toolCallId":"r","status":"in_progress","content":[{{"type":"content","content":{{"type":"text","text":"{text}"}}}}]}}"#
            ))
        }
    }
    rows.push(r#"{"sessionUpdate":"tool_call","toolCallId":"e","kind":"edit","title":"Düzenle","status":"completed","rawInput":{"filePath":"src/ı.rs"},"content":[{"type":"diff","path":"src/ı.rs","oldText":"a","newText":"b"}],"rawOutput":{"output":"Tamam"}}"#.into());
    rows.push(r#"{"sessionUpdate":"tool_call_update","toolCallId":"r","status":"failed","rawOutput":{"exitCode":1}}"#.into());
    let rows = rows.iter().map(String::as_str).collect::<Vec<_>>();
    let Some(turn) = Turn::replay(
        "acp_steps_show_what_was_asked_and_a_growing_output_at_a_calm_pace",
        ACP,
        &updates(&rows),
    ) else {
        return;
    };
    let steps = turn.steps();
    assert_eq!(steps.len(), 2);
    let (run, edit) = (&steps[0], &steps[1]);
    assert_eq!(
        (run.input.as_str(), run.status.as_str()),
        ("seq 3000", "Hata")
    );
    assert_eq!(run.exit, Some(1));
    assert!(run.output.starts_with("… Önceki çıktı kısaltıldı.\n"));
    assert!(run.output.ends_with("2999\n3000") && run.output.len() <= 8192);
    assert_eq!(
        (edit.input.as_str(), edit.output.as_str()),
        ("src/ı.rs", "Tamam")
    );
    assert_eq!(
        edit.patch,
        "--- a/src/ı.rs\n+++ b/src/ı.rs\n@@ -1,1 +1,1 @@\n-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file"
    );
    // 600 cumulative updates came in, but not 600 copies went out.
    let count = turn.events.iter().filter(|e| matches!(e, Event::Tool(_)));
    let count = count.count();
    // A handful on this path; the limit leaves room for a very slow machine.
    assert!(count < 300, "{count}");
}

#[test]
fn an_acp_title_is_kept_for_the_chat_list() {
    let Some(turn) = Turn::replay(
        "an_acp_title_is_kept_for_the_chat_list",
        ACP,
        &updates(&[
            r#"{"sessionUpdate":"session_info_update","title":"İlk ad"}"#,
            r#"{"sessionUpdate":"session_info_update","title":"Şema\n\u202e düzeni"}"#,
            r#"{"sessionUpdate":"session_info_update","updatedAt":"2026-12-20T10:00:00Z"}"#,
        ]),
    ) else {
        return;
    };
    let notice = |e: &Event| matches!(e, Event::Notice(_));
    assert!(!turn.events.iter().any(notice), "{:?}", turn.events);
    let home = huddlemux_core::system::own().unwrap();
    let all = huddlemux_core::registry::read(&home).unwrap();
    assert_eq!((all.len(), all[0].name.as_str()), (1, "Şema düzeni"));
    let mut index = huddlemux_core::index::Index::new().unwrap();
    index.refresh();
    let filter = huddlemux_core::index::Filter {
        all: true,
        ..Default::default()
    };
    let report = index.snapshot(&filter, 0, huddlemux_core::time::now());
    assert_eq!(report.sessions.len(), 1);
    assert_eq!(report.sessions[0].label, "Şema düzeni");
    assert_eq!(report.sessions[0].log.title, "Şema düzeni");
}

#[test]
fn an_acp_title_that_comes_after_the_answer_is_kept_when_the_chat_closes() {
    // More than the few lines that are read ahead.
    let mut late = vec![r#"{"sessionUpdate":"usage_update","used":5}"#; 20];
    late.push(r#"{"sessionUpdate":"session_info_update","title":"Şema düzeni"}"#);
    let late = updates(&late);
    let other = late.replace("demo", "başka").replace("Şema", "Yanlış");
    let Some(turn) = Turn::replay(
        "an_acp_title_that_comes_after_the_answer_is_kept_when_the_chat_closes",
        ACP,
        &format!("=\n{late}\n{other}"),
    ) else {
        return;
    };
    assert!(turn.events.iter().any(|e| matches!(e, Event::Stop(_))));
    let home = huddlemux_core::system::own().unwrap();
    let all = huddlemux_core::registry::read(&home).unwrap();
    assert_eq!((all.len(), all[0].name.as_str()), (1, "Şema düzeni"));
    // The time of the last use is not lost with it.
    assert!(all[0].updated > 0);
}

/// The status of a step, how its reason begins and the text that came back.
fn told(t: &Tool) -> (&str, &str, String, &str) {
    let words = t.reason.split(' ').take(3).collect::<Vec<_>>();
    (&t.id, &t.status, words.join(" "), &t.output)
}

#[test]
fn a_codex_request_without_a_card_says_why_on_its_step() {
    let long = "+x\\n".repeat(3000);
    let lines = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"fileChange","id":"f","status":"inProgress","changes":[{"path":"büyük.txt","kind":{"type":"update"},"diff":"LONG"}]}}}
        {"method":"item/fileChange/requestApproval","id":1,"params":{"threadId":"demo","turnId":"t","itemId":"f"}}
        ?
        {"method":"item/completed","params":{"threadId":"demo","turnId":"t","item":{"type":"fileChange","id":"f","status":"declined","changes":[]}}}
        {"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"ls","status":"inProgress"}}}
        {"method":"item/commandExecution/requestApproval","id":2,"params":{"threadId":"demo","turnId":"t","itemId":"c","command":"ls"}}
        ?
        {"method":"item/completed","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"ls","status":"completed","exitCode":0,"aggregatedOutput":"bir"}}}
        {"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"mcpToolCall","id":"m","server":"depo","tool":"sil","arguments":{},"status":"inProgress"}}}
        {"method":"mcpServer/elicitation/request","id":3,"params":{"threadId":"demo","turnId":"t","serverName":"depo","mode":"form","message":"Allow?","_meta":{"codex_approval_kind":"mcp_tool_call","tool_name":"sil"},"requestedSchema":{"type":"object","properties":{}}}}
        ?
        {"method":"item/completed","params":{"threadId":"demo","turnId":"t","item":{"type":"mcpToolCall","id":"m","server":"depo","tool":"sil","arguments":{},"status":"failed","error":{"message":"user rejected MCP tool call"}}}}
        {"method":"item/tool/requestUserInput","id":4,"params":{"threadId":"demo","turnId":"t","itemId":"q","questions":[{"id":"1","header":"Şema","question":"Hangisi?","options":null}]}}
        ?
        {"method":"item/tool/requestUserInput","id":5,"params":{"threadId":"alt ajan","turnId":"u","itemId":"n","questions":[{"id":"1","header":"-","question":"ALT AJAN"}]}}
        ?
        {"method":"item/commandExecution/requestApproval","id":6,"params":{"threadId":"demo","turnId":"t","itemId":"network#https#ornek.test#443","networkApprovalContext":{"host":"ornek.test"}}}
        ?
        {"method":"mcpServer/elicitation/request","id":7,"params":{"threadId":"alt ajan","turnId":null,"serverName":"depo","mode":"form","message":"ALT AJAN"}}
        ?
        {"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#;
    let Some(turn) = Turn::replay(
        "a_codex_request_without_a_card_says_why_on_its_step",
        Connection::Codex,
        &lines.replace("LONG", &long),
    ) else {
        return;
    };
    let steps = turn.steps();
    assert_eq!(
        steps.iter().map(told).collect::<Vec<_>>(),
        [
            (
                "f",
                "Reddedildi",
                "Değişikliğin tamamı gösterilemediği".into(),
                ""
            ),
            ("c", "Tamamlandı", String::new(), "bir"),
            (
                "m",
                "Hata",
                "Huddlemux bu MCP".into(),
                "user rejected MCP tool call"
            ),
            ("q", "Reddedildi", "Codex sana bir".into(), ""),
            (
                "network#https#ornek.test#443",
                "Reddedildi",
                "Codex ağ erişimi".into(),
                ""
            ),
        ]
    );
    assert_eq!(
        (steps[3].label(), steps[3].input.as_str()),
        ("Soru", "Hangisi?")
    );
    assert_eq!(steps[4].input, "ornek.test");
    // The user saw one card, and the answers are the ones Codex always got.
    assert_eq!(turn.asked.len(), 1);
    assert_eq!(
        turn.answers(),
        [
            r#"{"id":1,"result":{"decision":"decline"}}"#,
            r#"{"id":2,"result":{"decision":"accept"}}"#,
            r#"{"id":3,"result":{"action":"decline"}}"#,
            r#"{"id":4,"error":{"code":-32601,"message":"Unsupported client request"}}"#,
            r#"{"id":5,"error":{"code":-32601,"message":"Unsupported client request"}}"#,
            r#"{"id":6,"result":{"decision":"decline"}}"#,
            r#"{"id":7,"result":{"action":"decline"}}"#,
        ]
    );
}

#[test]
fn a_claude_code_request_without_a_card_says_why_on_its_step() {
    let lines = r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}
        {"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"b","name":"Bash","input":{"command":"LONG"}}]}}
        {"type":"control_request","request_id":"1","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"b","input":{"command":"LONG"}}}
        ?
        {"type":"user","session_id":"s","message":{"content":[{"type":"tool_result","tool_use_id":"b","is_error":true,"content":"Huddlemux izin vermedi."}]},"tool_use_result":"Error: Huddlemux izin vermedi."}
        {"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"q","name":"AskUserQuestion","input":{"questions":[{"question":"Hangisi?","header":"Şema","options":[]}]}}]}}
        {"type":"control_request","request_id":"2","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","tool_use_id":"q","input":{"questions":[{"question":"Hangisi?"}]}}}
        ?
        {"type":"control_request","request_id":"3","request":{"subtype":"can_use_tool","tool_name":"ExitPlanMode","tool_use_id":"n","agent_id":"alt ajan","input":{"plan":"ALT AJAN"}}}
        ?
        {"type":"assistant","session_id":"s","message":{"content":[{"type":"tool_use","id":"l","name":"Bash","input":{"command":"ls"}}]}}
        {"type":"control_request","request_id":"4","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"l","input":{"command":"ls"}}}
        ?
        {"type":"user","session_id":"s","message":{"content":[{"type":"tool_result","tool_use_id":"l","content":"bir"}]},"tool_use_result":{"stdout":"bir","stderr":""}}
        {"type":"result","subtype":"success","session_id":"s","result":"Bitti"}"#;
    let Some(turn) = Turn::replay(
        "a_claude_code_request_without_a_card_says_why_on_its_step",
        Connection::Claude,
        &lines.replace("LONG", &"x".repeat(9000)),
    ) else {
        return;
    };
    let steps = turn.steps();
    assert_eq!(
        steps.iter().map(told).collect::<Vec<_>>(),
        [
            (
                "b",
                "Hata",
                "İstek gösterilemeyecek kadar".into(),
                "Huddlemux izin vermedi."
            ),
            ("q", "Reddedildi", "Claude sana bir".into(), ""),
            ("l", "Tamamlandı", String::new(), "bir"),
        ]
    );
    assert_eq!(turn.asked, [r#"{"command":"ls"}"#]);
    let answer = |id: u8, body: &str| {
        format!(
            r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{id}","response":{body}}}}}"#
        )
    };
    let no = r#"{"behavior":"deny","message":"Huddlemux izin vermedi."}"#;
    let yes = r#"{"behavior":"allow","updatedInput":{"command":"ls"}}"#;
    assert_eq!(
        turn.answers(),
        [answer(1, no), answer(2, no), answer(3, no), answer(4, yes)]
    );
}

const ONCE: &str = r#"{"optionId":"evet","name":"Yes","kind":"allow_once"}"#;
const ALWAYS: &str = r#"{"optionId":"hep","name":"Always","kind":"allow_always"}"#;
/// An ACP agent asks for permission to use a tool.
fn permission(id: usize, call: &str, option: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"session/request_permission","params":{{"sessionId":"demo","toolCall":{call},"options":[{option}]}}}}"#
    )
}
fn cancelled(id: usize) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"outcome":{{"outcome":"cancelled"}}}}}}"#)
}
fn selected(id: usize) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"result":{{"outcome":{{"outcome":"selected","optionId":"evet"}}}}}}"#
    )
}

#[test]
fn an_acp_request_without_a_card_says_why_on_its_step() {
    let run =
        r#"{"toolCallId":"r","kind":"execute","title":"Çalıştır","rawInput":{"command":"ls"}}"#;
    let lines = [
        permission(1, run, ALWAYS),
        "?".into(),
        updates(&[
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"r","status":"failed","rawOutput":{"error":"rejected"}}"#,
        ]),
        permission(
            2,
            r#"{"toolCallId":"o","kind":"other","title":"Tarayıcı","rawInput":{"url":"a"}}"#,
            ONCE,
        ),
        "?".into(),
        permission(
            3,
            r#"{"toolCallId":"e","kind":"edit","title":"Düzenle","rawInput":{"path":"ı.rs"}}"#,
            ONCE,
        ),
        "?".into(),
        permission(4, &run.replace(r#""r""#, r#""l""#), ONCE),
        "?".into(),
    ];
    let Some(turn) = Turn::replay(
        "an_acp_request_without_a_card_says_why_on_its_step",
        ACP,
        &lines.join("\n"),
    ) else {
        return;
    };
    let steps = turn.steps();
    assert_eq!(
        steps.iter().map(told).collect::<Vec<_>>(),
        [
            ("r", "Hata", "Ajan tek seferlik".into(), "rejected"),
            ("o", "Reddedildi", "Huddlemux bu tür".into(), ""),
            ("e", "Reddedildi", "Ajan izin isterken".into(), ""),
            ("l", "İzin verildi", String::new(), ""),
        ]
    );
    assert_eq!(turn.asked.len(), 1);
    assert_eq!(
        turn.answers(),
        [cancelled(1), cancelled(2), cancelled(3), selected(4)]
    );
}

#[test]
fn an_acp_request_past_the_open_cards_is_explained_too() {
    let call = |n: usize| {
        format!(
            r#"{{"toolCallId":"{n}","kind":"execute","title":"Adım {n}","rawInput":{{"command":"ls {n}"}}}}"#
        )
    };
    let mut lines: Vec<_> = (1..=9).map(|n| permission(n, &call(n), ONCE)).collect();
    lines.extend(vec!["?".to_owned(); 9]);
    let Some(turn) = Turn::run(
        "an_acp_request_past_the_open_cards_is_explained_too",
        ACP,
        &lines.join("\n"),
        Some(vec![]),
    ) else {
        return;
    };
    assert_eq!((turn.asked.len(), &turn.end), (8, &Ok(())));
    let mut answers = turn.answers();
    assert_eq!(answers.remove(0), cancelled(9));
    assert_eq!(answers, (1..=8).rev().map(selected).collect::<Vec<_>>());
    let steps = turn.steps();
    let (last, others) = steps.split_last().unwrap();
    assert!(
        others
            .iter()
            .all(|t| t.reason.is_empty() && t.status == "İzin verildi")
    );
    assert_eq!((last.name.as_str(), last.label()), ("Adım 9", "Komut"));
    assert_eq!(last.input, "ls 9");
    assert_eq!(told(last), ("9", "Reddedildi", "Aynı anda çok".into(), ""));
}

#[test]
fn an_acp_turn_with_very_many_steps_still_follows_the_known_ones() {
    let edit = |text: &str| {
        format!(
            r#"{{"toolCallId":"0","kind":"edit","title":"Düzenle","content":[{{"type":"diff","path":"ı.rs","oldText":"","newText":"{text}"}}]}}"#
        )
    };
    let update = |call: &str| format!(r#"{{"sessionUpdate":"tool_call",{}"#, &call[1..]);
    let mut rows = vec![update(&edit("eski"))];
    rows.extend((1..140).map(|n| {
        format!(r#"{{"sessionUpdate":"tool_call","toolCallId":"{n}","kind":"read","title":"Oku"}}"#)
    }));
    let rows = rows.iter().map(String::as_str).collect::<Vec<_>>();
    let extra =
        r#"{"toolCallId":"139","kind":"execute","title":"Çalıştır","rawInput":{"command":"ls"}}"#;
    let lines = [
        updates(&rows),
        permission(1, &edit("yeni"), ONCE),
        "?".into(),
        permission(2, extra, ONCE),
        "?".into(),
        updates(&[r#"{"sessionUpdate":"tool_call_update","toolCallId":"1","status":"completed"}"#]),
    ];
    let Some(turn) = Turn::replay(
        "an_acp_turn_with_very_many_steps_still_follows_the_known_ones",
        ACP,
        &lines.join("\n"),
    ) else {
        return;
    };
    // The card shows the change of the request, not an older one.
    assert_eq!(turn.asked.len(), 1);
    assert!(turn.asked[0].contains("+yeni") && !turn.asked[0].contains("eski"));
    assert_eq!(turn.answers(), [selected(1), cancelled(2)]);
    let steps = turn.steps();
    let step = |id: &str| steps.iter().find(|t| t.id == id).unwrap();
    assert_eq!(step("1").status, "Tamamlandı");
    assert_eq!(
        told(step("139")),
        ("139", "Reddedildi", "Bu turda çok".into(), "")
    );
}
