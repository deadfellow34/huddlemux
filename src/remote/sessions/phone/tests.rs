use super::*;
use crate::{remote::bridge::chats::tests::Place, stream::Tool};
use std::fs;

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
        r#"{"timestamp":"2026-12-20T10:00:01Z","type":"event_msg","payload":{"type":"user_message","message":"Bak","images":[],"local_images":["DIR/ekran.png"]}}"#,
        r#"{"timestamp":"2026-12-20T10:00:02Z","type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"t1","arguments":"{\"cmd\":\"cargo test --locked\"}"}}"#,
        r#"{"timestamp":"2026-12-20T10:00:03Z","type":"response_item","payload":{"type":"function_call_output","call_id":"t1","output":"geçti"}}"#,
        r#"{"timestamp":"2026-12-20T10:00:04Z","type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","call_id":"t2","input":"*** Begin Patch\n*** Update File: DIR/src/a.rs\n@@\n-GIZLI1\n+GIZLI2\n*** End Patch"}}"#,
    ];
    let agy = [
        r#"{"step_index":0,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":"<USER_REQUEST>\nBak\n</USER_REQUEST>"}"#,
        r#"{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"run_command","args":{"CommandLine":"cargo test --locked"}}]}"#,
        r#"{"step_index":2,"source":"MODEL","type":"GENERIC","status":"DONE","content":"Created At: x\nCompleted At: x\ngeçti"}"#,
        r#"{"step_index":3,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"edit_file","args":{"Path":"DIR/src/a.rs","Target":"GIZLI1","Replacement":"GIZLI2"}}]}"#,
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
        let picture = fs::File::options().write(true).open(&picture).unwrap();
        let sent = crate::time::parse("2026-12-20T10:00:00Z").unwrap() as u64;
        let sent = std::time::UNIX_EPOCH + std::time::Duration::from_secs(sent);
        picture.set_modified(sent).unwrap();
        let log = dir.join("log.jsonl");
        let rows = rows.join("\n").replace("DIR", &dir.to_string_lossy());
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
        assert_eq!(steps[1]["about"].text(), "src/a.rs", "{page}");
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
