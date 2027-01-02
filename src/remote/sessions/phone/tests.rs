use super::*;
use crate::{remote::bridge::chats::tests::Place, stream::Tool};
use std::fs;

const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";

#[test]
fn an_accepted_photo_survives_a_later_cancellation_or_error() {
    let place = Place::new("phone-photo-accepted", &["project"]);
    let dir = place.0.join("project");
    let chat = Chat::at(Connection::Codex, dir.clone(), None).unwrap();
    for accepted in [false, true] {
        for (completed, cancelled) in [(false, false), (true, true), (true, false)] {
            let upload = Upload::decode_in(&place.0, &[PNG]).unwrap();
            let path = upload.pictures()[0].path.clone();
            let mut task = Task::Send("photo".into(), Some(upload));
            let turn = turn(false);
            let mut sink = RemoteSink {
                turn: &turn,
                dir: dir.clone(),
                stop: &AtomicBool::new(false),
                hud: Hud::new(&chat, &Default::default()),
            };
            sink.event(Event::Session("chat".into()));
            if accepted {
                sink.event(Event::Mark(crate::fork::Fork::new("chat", Some("turn"))));
            }
            sink.event(Event::Mark(None));
            turn.cancel.store(cancelled, Ordering::Release);
            // An interrupted send can return Ok without delivering the message.
            sink.finish_upload(&mut task, completed);
            assert_eq!(path.is_file(), accepted || (completed && !cancelled));
        }
    }
}

#[test]
fn images_require_write_permission_a_current_turn_and_an_array_of_strings() {
    let (_left, watch) = board("phone-watch-images", false);
    let (_right, write) = board("phone-write-images", true);
    let send = |board: &Board, revision: u64, images: &str| {
        ask(
            board,
            &format!(
                "{{'page':true,'op':'send','key':1,'revision':{revision},'text':'test','images':{images}}}"
            ),
        )
    };
    let valid = format!("['{PNG}']");
    assert_eq!(send(&watch, 0, &valid).unwrap_err(), WATCH);
    assert_eq!(
        ask(&watch, "{'page':true,'op':'send','images':null}").unwrap_err(),
        WATCH
    );
    assert_eq!(send(&write, 7, &valid).unwrap_err(), STALE);
    for invalid in [
        "null",
        "0",
        "{}",
        "'a'",
        "[]",
        "[null]",
        "['']",
        "[{}]",
        "['a','b','c','d','e']",
        "['x'],'images':['y']",
    ] {
        assert_eq!(send(&write, 0, invalid).unwrap_err(), BAD, "{invalid}");
    }
    let state = write.state.lock().unwrap();
    assert_eq!(state.slots[&1].revision, 0);
    assert!(state.slots[&1].worker.is_none());
}

#[cfg(unix)]
#[test]
fn photos_reach_a_new_worker_and_its_next_turn() {
    use std::os::unix::fs::PermissionsExt;
    // The worker reads process-wide paths. Only the child sees the fake CLI and its own HOME.
    let Ok(home) = std::env::var("HUDDLEMUX_TEST_PHONE_PHOTOS") else {
        let place = Place::new("phone-photos", &["bin", "project"]);
        let fake = place.0.join("bin/claude");
        fs::write(&fake, r#"#!/bin/sh
while IFS= read -r line; do
 case "$line" in
 *'"control_request"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux","response":{"account":{"apiProvider":"firstParty","subscriptionType":"pro"}}}}';;
 *'"user"'*) printf '%s\n' "$line" >> "$HOME/wire"
 echo '{"type":"system","subtype":"init","session_id":"stay","model":"claude-sonnet-5-5"}'
 echo '{"type":"result","subtype":"success","session_id":"stay","is_error":false,"result":"ok","usage":{}}';;
 esac
done
"#).unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", thread::current().name().unwrap()])
            .env_clear()
            .env("PATH", place.0.join("bin"))
            .env("HOME", &place.0)
            .env("HUDDLEMUX_HOME", place.0.join("data"))
            .env("HUDDLEMUX_TEST_PHONE_PHOTOS", &place.0)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let home = Path::new(&home);
    let dir = home.join("project");
    let board = Board::new(dir.clone(), false, true, None).unwrap();
    assert_eq!(
        crate::discovery::resolve(crate::model::Provider::Claude, &dir)
            .unwrap()
            .exe,
        home.join("bin/claude")
    );
    board.holds(1, Chat::at(Connection::Claude, dir, None).unwrap());
    active_photo_turn_can_be_reopened_and_cancelled(&board);
    send_photos(&board);
    board.close();
    let wire = fs::read_to_string(home.join("wire")).unwrap();
    let rows: Vec<_> = wire.lines().map(read).collect();
    assert_eq!(rows.len(), 2);
    for (i, message) in rows.iter().enumerate() {
        let parts = message["message"]["content"].items();
        assert_eq!(parts.len(), i + 2);
        for part in &parts[..=i] {
            assert_eq!(part["type"].text(), "image");
            assert_eq!(part["source"]["data"].text(), PNG);
        }
        let text = [crate::remote::attachments::caption(1), "again"][i];
        assert!(parts[i + 1]["text"].text().contains(text));
    }
}

#[cfg(unix)]
fn active_photo_turn_can_be_reopened_and_cancelled(board: &Board) {
    let chat = board.snapshot(1).unwrap();
    board.holds(2, chat.clone());
    // Hold the job in the worker channel until the page has rejoined and cancelled.
    let (tx, rx) = line::line();
    let (resume, paused) = std::sync::mpsc::channel();
    let stop = board.stop.clone();
    let handle = thread::spawn(move || {
        if paused.recv().is_ok() {
            worker(
                chat,
                system::own().unwrap(),
                rx.next().unwrap(),
                rx,
                stop,
                || assistant(None),
            );
        }
    });
    {
        let mut state = board.state.lock().unwrap();
        state.slots.get_mut(&2).unwrap().worker = Some((tx, handle));
    }
    let upload = Upload::decode(&[PNG, PNG]).unwrap();
    let paths: Vec<_> = upload.pictures().iter().map(|p| p.path.clone()).collect();
    let task = Task::Send("photos".into(), Some(upload));
    board
        .launch(2, 0, task, None, true, &mut Reply::default())
        .unwrap();
    let page = ask(board, "{'page':true,'op':'read','key':2}").unwrap();
    let v = read(&page);
    assert!(v["active"].yes());
    assert_eq!(v["turn"]["pictures"].number::<usize>(), Some(2));
    assert_eq!(v["turn"]["text"].text(), "photos");
    assert!(!page.contains(PNG));
    assert!(paths.iter().all(|path| path.is_file()));
    board.run(Request::Cancel(2, 1)).unwrap();
    let (tx, handle) = {
        let mut state = board.state.lock().unwrap();
        state.slots.get_mut(&2).unwrap().worker.take().unwrap()
    };
    drop(tx);
    resume.send(()).unwrap();
    handle.join().unwrap();
    assert!(paths.iter().all(|path| !path.exists()));
}

#[cfg(unix)]
fn send_photos(board: &Board) {
    // A second device could have advanced the conversation during the upload.
    let upload = Upload::decode(&[PNG]).unwrap();
    let path = upload.pictures()[0].path.clone();
    assert!(path.is_file());
    let task = Task::Send("late".into(), Some(upload));
    assert_eq!(
        board
            .launch(1, 7, task, None, true, &mut Reply::default())
            .unwrap_err(),
        STALE
    );
    assert!(!path.exists());
    let send = |revision, text: &str, images: &str| {
        ask(
            board,
            &format!(
                "{{'page':true,'op':'send','key':1,'revision':{revision},'text':'{text}','images':[{images}]}}"
            ),
        )
    };
    assert!(send(0, "test", "'data:image/png;base64,no'").is_err());
    assert!(send(0, "test", "'bm90IGFuIGltYWdl'").is_err());
    let mut first = None;
    for (rev, text) in [(0, ""), (1, "again")] {
        let images = vec![format!("'{PNG}'"); rev + 1].join(",");
        let message = send(rev, text, &images).unwrap();
        assert_eq!(read(&message)["revision"].number(), Some(rev + 1));
        let id = board.state.lock().unwrap().slots[&1]
            .worker
            .as_ref()
            .unwrap()
            .1
            .thread()
            .id();
        assert_eq!(*first.get_or_insert(id), id);
        let start = Instant::now();
        loop {
            let reply = board.run(Request::Poll(1, (rev + 1) as u64, 0)).unwrap();
            if !reply.active {
                assert_eq!(reply.notice, "Tamamlandı");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Whatever is called GIZLI here stays on this computer.
fn tool() -> Tool {
    Tool {
        id: "t1".into(),
        name: "GIZLI-AD".into(),
        kind: "Bash".into(),
        detail: "Komut · cargo".into(),
        status: "Hata".into(),
        input: "make test DB=https://ada:GIZLI4271kx@db/a".into(),
        output: "101 test geçti".into(),
        reason: "GIZLI neden".into(),
        patch: "--- a/GIZLI.rs\n+++ b/GIZLI.rs\n@@ -1,1 +1,1 @@\n-a\n+b".into(),
        duration: Some(5200),
        exit: Some(101),
    }
}
fn entry(part: Part) -> Entry {
    Entry {
        user: false,
        part,
        at: Some(7),
        pictures: 0,
        sent: Vec::new(),
        mark: None,
    }
}
fn ask(board: &Board, question: &str) -> Result<String, String> {
    board.answer(question.replace('\'', "\"").as_bytes())
}
fn read(answer: &str) -> Value<'_> {
    json::parse(answer.as_bytes()).unwrap()
}
/// A board with one chat of Claude Code, whose log has a question, a step and an answer.
fn board(name: &str, write: bool) -> (Place, Board) {
    let place = Place::new(name, &["proje"]);
    let dir = place.0.join("proje");
    let log = dir.join("log.jsonl");
    let rows = [
        r#"{"type":"user","timestamp":"2026-12-20T10:00:00Z","sessionId":"a1","uuid":"u1","message":{"role":"user","content":"Testleri çalıştır"}}"#,
        r#"{"type":"assistant","timestamp":"2026-12-20T10:00:02Z","sessionId":"a1","uuid":"u2","message":{"id":"m1","role":"assistant","model":"claude-opus-5-6","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"make test DB=https://ada:GIZLI4271kx@db/a"}}]}}"#,
        r#"{"type":"user","timestamp":"2026-12-20T10:00:05Z","sessionId":"a1","uuid":"u3","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"101 test geçti"}]}}"#,
        r#"{"type":"assistant","timestamp":"2026-12-20T10:00:06Z","sessionId":"a1","uuid":"u4","message":{"id":"m2","role":"assistant","model":"claude-opus-5-6","content":[{"type":"text","text":"Hepsi geçti."}]}}"#,
    ];
    fs::write(&log, rows.join("\n") + "\n").unwrap();
    let board = Board::new(dir.clone(), false, write, None).unwrap();
    let mut chat = Chat::at(Connection::Claude, dir, None).unwrap();
    (chat.id, chat.source) = (Some("a1".into()), Some(log));
    chat.model = Some("claude-opus-5-6".into());
    board.state.lock().unwrap().slots.insert(1, Slot::new(chat));
    (place, board)
}
fn turn(done: bool) -> Turn {
    let turn = Turn {
        cancel: AtomicBool::new(false),
        output: Mutex::default(),
        at: 1_797_752_400,
        since: Instant::now(),
        question: Some("Testleri çalıştır".into()),
        pictures: 0,
        title: String::new(),
        asks: false,
    };
    let mut output = turn.output.lock().unwrap();
    let p = &mut *output;
    p.done = done;
    p.text = "Önce bakıyorum. ".into();
    p.steps.said(p.text.len());
    p.steps.step(&shown(&tool()));
    p.text.push_str("Bitti.");
    p.steps.said(p.text.len());
    drop(output);
    turn
}

#[test]
fn a_phone_link_identifies_its_share_even_when_chat_numbers_repeat() {
    let (_home, first) = board("one-phone-list", false);
    let (_other, second) = board("two-phone-list", false);
    let scope = |board: &Board| {
        let answer = ask(board, "{'page':true,'op':'list','query':''}").unwrap();
        read(&answer)["share"].text().to_owned()
    };
    let one = scope(&first);
    assert!(!one.is_empty());
    assert_eq!(one, scope(&first));
    assert_ne!(one, scope(&second));
}

#[test]
fn a_phone_gets_the_command_of_a_step_and_what_it_printed_without_the_secrets() {
    let row = entry(Part::Step(Box::new(tool())));
    let row = told(&row, Path::new("/proje"), "9.0").unwrap();
    assert!(!row.contains("GIZLI"), "{row}");
    let step = read(&row);
    let step = &step["step"];
    assert_eq!(
        (step["kind"].text(), step["status"].text()),
        ("Bash", "Hata")
    );
    assert_eq!(
        step["about"].text(),
        "make test DB=https://ada:[REDACTED]@db/a"
    );
    assert_eq!(step["output"].text(), "101 test geçti");

    let (_place, board) = board("phone-names", false);
    let page = ask(&board, "{'page':true,'op':'read','key':1,'before':''}").unwrap();
    assert!(!page.contains("GIZLI"), "{page}");
    let v = read(&page);
    let rows = v["entries"].items();
    assert_eq!(rows.len(), 3, "{page}");
    assert!(rows[0]["user"].yes() && rows[0]["text"].text() == "Testleri çalıştır");
    let step = &rows[1]["step"];
    assert_eq!(step["kind"].text(), "Bash");
    assert_eq!(
        step["about"].text(),
        "make test DB=https://ada:[REDACTED]@db/a"
    );
    assert_eq!(step["output"].text(), "101 test geçti");
    assert_eq!(rows[2]["text"].text(), "Hepsi geçti.");
    assert!(!v["turn"].exists() && !v["writable"].yes());
}

#[test]
fn a_thought_loses_the_lines_that_may_hold_a_secret() {
    let dir = Path::new("/proje");
    let part = |text: &str| told(&entry(Part::Thought(text.into())), dir, "9.0");
    let row = part("Önce listeye bakıyorum\napi_key=abc").unwrap();
    assert!(row.contains("listeye") && !row.contains("abc"), "{row}");
    assert_eq!(part("password=abc"), None);
    let rows = ["Bekliyor · Testleri yaz", "Bekliyor · password=abc"];
    let plan = entry(Part::Plan(rows.map(String::from).to_vec()));
    let plan = told(&plan, dir, "9.0").unwrap();
    assert!(
        plan.contains("Testleri yaz") && !plan.contains("abc"),
        "{plan}"
    );
}

#[test]
fn a_running_answer_comes_with_its_steps_and_is_joined_in_the_middle() {
    let (_place, board) = board("phone-turn", true);
    let set = |turn: Turn| {
        let mut state = board.state.lock().unwrap();
        let slot = state.slots.get_mut(&1).unwrap();
        (slot.turn, slot.revision) = (Some(Arc::new(turn)), 3)
    };
    set(turn(false));
    let page = ask(&board, "{'page':true,'op':'read','key':1,'before':''}").unwrap();
    let v = read(&page);
    assert!(v["active"].yes());
    assert_eq!(v["turn"]["text"].text(), "Testleri çalıştır");
    assert_eq!(v["turn"]["pictures"].number::<usize>(), Some(0));
    assert_eq!(v["turn"]["at"].number(), Some(1_797_752_400));

    let poll = |offset: usize, revision: u64| {
        let ask = format!(
            "{{'page':true,'op':'poll','key':1,'revision':{revision},'offset':{offset},'seen':0}}"
        );
        super::tests::ask(&board, &ask)
    };
    let page = poll(0, 3).unwrap();
    assert!(!page.contains("GIZLI"), "{page}");
    let v = read(&page);
    assert_eq!(v["delta"].text(), "Önce bakıyorum. Bitti.");
    assert_eq!(v["entries"].items().len(), 1, "{page}");
    let step = &v["entries"].items()[0]["step"];
    assert_eq!(
        step["about"].text(),
        "make test DB=https://ada:[REDACTED]@db/a"
    );
    assert!(v["now"]["seconds"].number::<u64>().is_some());
    assert!(poll(9_999, 3).is_err() && poll(0, 2).is_err());
    // When it has ended the page reads it from the log, without the question.
    set(turn(true));
    let page = ask(&board, "{'page':true,'op':'read','key':1,'before':''}").unwrap();
    assert!(!read(&page)["turn"].exists());
}

#[test]
fn the_facts_of_a_chat_name_its_model_and_what_it_used() {
    let (_place, board) = board("phone-facts", false);
    let answer = ask(&board, "{'page':true,'op':'facts','key':1}").unwrap();
    let v = read(&answer);
    let facts = &v["facts"];
    assert_eq!(facts["connection"].text(), "Claude Code");
    assert_eq!(facts["model"].text(), "claude-opus-5-6");
    // Whoever may only watch does not make a program ask for its quota.
    assert!(!facts["asks"].yes());
    assert!(facts["context"].exists() && facts["book"]["whole"].exists());
    assert!(board.asked.lock().unwrap().is_empty());
    assert!(ask(&board, "{'page':true,'op':'facts','key':9}").is_err());
}

#[test]
fn an_ended_turn_does_not_tell_how_full_a_chat_is_that_went_on_elsewhere() {
    let of = |used, capacity| Context {
        used,
        capacity,
        ..Default::default()
    };
    let turn = Some(of(Some(90), Some(200)));
    let both = |c: Context| (c.used, c.capacity);
    // While it runs the turn knows best, and the log may not know the size.
    assert_eq!(
        both(filled(turn, true, of(Some(20), None))),
        (Some(90), Some(200))
    );
    assert_eq!(
        both(filled(turn, false, of(Some(20), None))),
        (Some(20), Some(200))
    );
    assert_eq!(
        both(filled(turn, false, of(None, None))),
        (Some(90), Some(200))
    );
    assert_eq!(
        both(filled(None, false, of(Some(20), Some(100)))),
        (Some(20), Some(100))
    );
}

#[test]
fn only_a_share_that_may_write_begins_and_changes_chats() {
    let new =
        |name: &str, more: &str| format!("{{'page':true,'op':'new','connection':'{name}'{more}}}");
    let (_place, watch) = board("phone-watch", false);
    for question in [
        new("Claude Code", ""),
        "{'page':true,'op':'send','key':1,'revision':0,'text':'a'}".into(),
        "{'page':true,'op':'configure','key':1,'revision':0,'kind':'model','value':'x'}".into(),
    ] {
        assert_eq!(ask(&watch, &question).unwrap_err(), WATCH, "{question}");
    }
    let (_place, board) = board("phone-new", true);
    // Neither one that costs extra nor one that nobody knows.
    for name in ["Anthropic API", "OpenAI API", "Başka", ""] {
        assert_eq!(ask(&board, &new(name, "")).unwrap_err(), BAD, "{name}");
    }
    // A folder that a device names is not looked at.
    assert!(ask(&board, &new("Claude Code", ",'key':77,'dir':'/'")).is_err());
    let all = ask(&board, "{'page':true,'op':'assistants'}").unwrap();
    assert!(all.contains("Claude Code") && !all.contains("API"), "{all}");
    // How freely an assistant works is not picked over there.
    for kind in ["mode", "permissionMode", "plan", ""] {
        let question = format!(
            "{{'page':true,'op':'configure','key':1,'revision':0,'kind':'{kind}','value':'full'}}"
        );
        assert_eq!(ask(&board, &question).unwrap_err(), BAD, "{kind}");
    }
}

#[test]
fn only_a_model_and_an_effort_that_exist_are_picked() {
    let (_place, board) = board("phone-pick", true);
    let pick = |model: &str, effort: &str| board.picked(1, model, effort);
    assert_eq!(pick("haiku", "auto").unwrap().0.as_deref(), Some("haiku"));
    assert!(pick("haiku; rm -rf /", "auto").is_err());
    assert!(pick("haiku", "sınırsız").is_err());
    // The same model again is no change, so that what is known of its context stays.
    assert_eq!(pick("claude-opus-5-6", "auto").unwrap().0, None);
    assert_eq!(pick("auto", "auto").unwrap().0.as_deref(), Some("auto"));
}

#[test]
fn a_chat_is_lifted_and_put_away_from_the_phone() {
    let _home = crate::marks::tests::Home::here("phone");
    let (_place, board) = board("mark", true);
    let now = || crate::marks::Marks::read().of(Connection::Claude, "a1");
    ask(
        &board,
        "{'v':1,'page':true,'op':'mark','key':1,'what':'pin','on':true}",
    )
    .unwrap();
    assert!(now().pin && now().away == 0);
    ask(
        &board,
        "{'v':1,'page':true,'op':'mark','key':1,'what':'away','on':true}",
    )
    .unwrap();
    assert!(now().pin && now().away > 0);
    for on in [
        "{'v':1,'page':true,'op':'mark','key':1,'what':'pin','on':false}",
        "{'v':1,'page':true,'op':'mark','key':1,'what':'away','on':false}",
    ] {
        ask(&board, on).unwrap();
    }
    assert_eq!(now(), Default::default());
    for bad in [
        "{'v':1,'page':true,'op':'mark','key':1,'what':'delete','on':true}",
        "{'v':1,'page':true,'op':'mark','key':9,'what':'pin','on':true}",
    ] {
        assert!(ask(&board, bad).is_err());
    }
    // One that may only look changes nothing.
    let (_other, board) = self::board("mark-look", false);
    let answer = ask(
        &board,
        "{'v':1,'page':true,'op':'mark','key':1,'what':'pin','on':true}",
    );
    assert_eq!(answer.unwrap_err(), WATCH);
    assert_eq!(now(), Default::default())
}

#[test]
fn the_logs_of_codex_and_antigravity_tell_the_same_of_a_command_and_a_file() {
    use crate::connection::Profile;
    let codex = [
        r#"{"timestamp":"2026-12-20T10:00:00Z","type":"session_meta","payload":{"id":"a1","cwd":"DIR","cli_version":"0.90.0"}}"#,
        r#"{"timestamp":"2026-12-20T10:00:01Z","type":"event_msg","payload":{"type":"user_message","message":"Bak","images":[],"local_images":["PICTURE"]}}"#,
        r#"{"timestamp":"2026-12-20T10:00:02Z","type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"t1","arguments":"{\"cmd\":\"cargo test --locked\"}"}}"#,
        r#"{"timestamp":"2026-12-20T10:00:03Z","type":"response_item","payload":{"type":"function_call_output","call_id":"t1","output":"geçti"}}"#,
        r#"{"timestamp":"2026-12-20T10:00:04Z","type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","call_id":"t2","input":"PATCH"}}"#,
    ];
    let agy = [
        r#"{"step_index":0,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":"<USER_REQUEST>\nBak\n</USER_REQUEST>"}"#,
        r#"{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"run_command","args":{"CommandLine":"cargo test --locked"}}]}"#,
        r#"{"step_index":2,"source":"MODEL","type":"GENERIC","status":"DONE","content":"Created At: x\nCompleted At: x\ngeçti"}"#,
        r#"{"step_index":3,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"edit_file","args":{"Path":"SOURCE","Target":"GIZLI1","Replacement":"GIZLI2"}}]}"#,
    ];
    let local = Connection::LocalAcp(Profile::Antigravity);
    for (connection, rows) in [(Connection::Codex, &codex[..]), (local, &agy[..])] {
        let place = Place::new("phone-others", &["proje"]);
        let dir = place.0.join("proje");
        let picture = dir.join("ekran.png");
        fs::write(
            &picture,
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03",
        )
        .unwrap();
        // As old as the message.
        let image = fs::File::options().write(true).open(&picture).unwrap();
        let sent = crate::time::parse("2026-12-20T10:00:00Z").unwrap() as u64;
        let sent = std::time::UNIX_EPOCH + std::time::Duration::from_secs(sent);
        image.set_modified(sent).unwrap();
        drop(image);
        let log = dir.join("log.jsonl");
        let relative = Path::new("src").join("a.rs");
        let source = dir.join(&relative);
        let patch = format!(
            "*** Begin Patch\n*** Update File: {}\n@@\n-GIZLI1\n+GIZLI2\n*** End Patch",
            source.display()
        );
        let rows = rows
            .join("\n")
            .replace(r#""DIR""#, &quote(&dir.to_string_lossy()))
            .replace(r#""PICTURE""#, &quote(&picture.to_string_lossy()))
            .replace(r#""PATCH""#, &quote(&patch))
            .replace(r#""SOURCE""#, &quote(&source.to_string_lossy()));
        fs::write(&log, rows + "\n").unwrap();
        let board = Board::new(dir.clone(), true, false, None).unwrap();
        let mut chat = Chat::at(connection, dir, None).unwrap();
        (chat.id, chat.source) = (Some("a1".into()), Some(log));
        board.holds(1, chat);
        let page = ask(&board, "{'page':true,'op':'read','key':1,'before':''}").unwrap();
        assert!(!page.contains("GIZLI"), "{page}");
        let v = read(&page);
        let steps = v["entries"].items().iter().map(|entry| &entry["step"]);
        let steps: Vec<_> = steps.filter(|step| step.exists()).collect();
        assert_eq!(steps.len(), 2, "{page}");
        assert_eq!(steps[0]["about"].text(), "cargo test --locked", "{page}");
        assert!(steps[0]["output"].text().contains("geçti"), "{page}");
        assert_eq!(
            steps[1]["about"].text(),
            relative.to_string_lossy(),
            "{page}"
        );
        if connection == local {
            continue;
        }
        let asked = &v["entries"].items()[0];
        assert_eq!(asked["files"].items()[0]["name"].text(), "ekran.png");
        let question = format!(
            r#"{{"page":true,"key":1,"place":"{}","index":0}}"#,
            asked["place"].text()
        );
        assert_eq!(board.picture(question.as_bytes()).unwrap().0, "image/png");
    }
}

#[test]
fn a_page_is_told_that_the_last_answer_is_still_to_come() {
    let (_place, board) = board("phone-later", true);
    let running = Arc::new(turn(true));
    let poll =
        "{'page':true,'op':'poll','key':1,'revision':2,'offset':0,'who':'aaaaaaaaaaaaaaaaaaaa'}";
    let page = "{'page':true,'op':'read','key':1,'before':''}";
    {
        let mut state = board.state.lock().unwrap();
        let slot = state.slots.get_mut(&1).unwrap();
        (slot.revision, slot.turn) = (2, Some(running.clone()));
    }
    let told = || [poll, page].map(|q| read(&ask(&board, q).unwrap())["later"].yes());
    assert_eq!(told(), [false, false]);
    running.output.lock().unwrap().later = true;
    assert_eq!(told(), [true, true]);
    // While it is written itself, nothing else is waited for.
    running.output.lock().unwrap().done = false;
    assert!(!read(&ask(&board, page).unwrap())["later"].yes());
}

#[test]
fn the_facts_tell_how_the_agents_stand_after_the_answer() {
    let (_place, board) = board("phone-agents", false);
    let facts = || ask(&board, "{'page':true,'op':'facts','key':1}").unwrap();
    // Nobody here knows of any, which is not the same as none.
    assert!(!read(&facts())["facts"]["agents"].exists());
    let ended = Arc::new(turn(true));
    let mut agent = crate::agents::Agent::new(1);
    (agent.outside, agent.status) = (true, crate::agents::Status::Running);
    ended.output.lock().unwrap().agents = vec![agent];
    board.state.lock().unwrap().slots.get_mut(&1).unwrap().turn = Some(ended.clone());
    let stands = || {
        let facts = facts();
        let told = read(&facts);
        let row = &told["facts"]["agents"].items()[0];
        (row["outside"].yes(), row["status"].text().to_owned())
    };
    assert_eq!(stands(), (true, "Çalışıyor".into()));
    ended.output.lock().unwrap().agents[0].status = crate::agents::Status::Complete;
    assert_eq!(stands(), (true, "Tamamlandı".into()));
}

#[test]
fn the_facts_tell_whether_the_computer_has_a_log_of_an_acp_chat() {
    use crate::connection::Profile;
    let (_place, board) = board("phone-log", false);
    let log = || {
        let facts = ask(&board, "{'page':true,'op':'facts','key':1}").unwrap();
        read(&facts)["facts"]["log"].yes()
    };
    assert!(log());
    let change = |profile, kept: bool| {
        let mut state = board.state.lock().unwrap();
        let chat = &mut state.slots.get_mut(&1).unwrap().chat;
        chat.connection = Connection::LocalAcp(profile);
        chat.remote = Some("phone-log-of-nobody".into());
        chat.source = chat.source.take().filter(|_| kept);
    };
    change(Profile::Antigravity, true);
    assert!(log());
    change(Profile::OpenCode, false);
    assert!(!log());
}
