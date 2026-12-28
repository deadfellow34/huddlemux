use super::*;
use crate::{model::Provider, remote::bridge::delivery::Tracker, stream::Sink};
use std::io::BufRead;

/// The owner of a run, with its place in a folder that only this test has.
fn run() -> (Root, Door, PathBuf) {
    let base = std::env::temp_dir().join(crate::remote::random_code().unwrap());
    let ticket = Ticket {
        path: base.join("deliveries").join("project").join("a".repeat(32)),
        ..gone()
    };
    system::private(&ticket.path).unwrap();
    let root = Root {
        id: "project".into(),
        dir: base.clone(),
    };
    (root, Door::open(ticket).unwrap(), base)
}

#[test]
fn an_owner_waits_for_a_slow_request_and_sends_all_of_a_long_answer() {
    let (root, door, base) = run();
    let (mut slot, mut out) = crate::remote::bridge::worker::ready(Provider::Codex);
    let said = "Uzun bir yanıt. ".repeat(20_000);
    out.push(&said);
    let (path, id) = (socket(&door.ticket).unwrap(), door.ticket.id.clone());
    let window = thread::spawn(move || {
        let mut stream = UnixStream::connect(path).unwrap();
        // The computer has other work between the two.
        thread::sleep(Duration::from_millis(150));
        writeln!(
            stream,
            r#"{{"run":"{id}","request":{{"op":"poll","offset":0}}}}"#
        )
        .unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    });
    let stream = loop {
        match door.next().unwrap() {
            Some(stream) => break stream,
            None => thread::sleep(Duration::from_millis(1)),
        }
    };
    let done = handle(
        &root,
        &door.ticket,
        &mut slot,
        (&mut Readers::default(), &mut Former::default()),
        stream,
    );
    let line = window.join().unwrap();
    assert!(done.is_ok(), "{:?}", done.err());
    let reply = json::parse(line.trim_end().as_bytes()).expect("a whole answer");
    assert_eq!(reply["body"]["reply"]["delta"].text(), said);
    drop(door);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn the_page_of_a_helper_outlives_its_owner() {
    use crate::agents::Roster;
    let mut roster = Roster::default();
    let start = br#"{"threadId":"root","item":{"type":"subAgentActivity","kind":"started","agentThreadId":"child","task":"Bak"}} "#;
    roster.codex("root", &json::parse(start).unwrap());
    let mut slot = Slot::new(Chat::new(Provider::Claude, None).unwrap());
    slot.detached = Some(gone());
    let (mut client, mut owner) = UnixStream::pair().unwrap();
    let (chat, rows) = (wire(&slot.chat), crate::agents::encode(&roster.rows));
    let names = names(&roster.rows);
    writeln!(
        owner,
        r#"{{"body":{{"agents":[{rows}]}},"chat":{chat},"names":[{names}]}}"#
    )
    .unwrap();
    exchange(&mut slot, &mut client, "{}", &mut false).unwrap();
    assert_eq!(slot.progress.lock().unwrap().agents[0].id(), "child");
    let ask = |slot: &mut Slot, first: bool| {
        let v = format!(r#"{{"op":"aide","agent":1,"first":{first}}}"#);
        proxy(slot, &json::parse(v.as_bytes()).unwrap(), false).unwrap()
    };
    assert!(ask(&mut slot, true).contains(r#""none":true"#));
    assert_eq!(ask(&mut slot, false), r#"{"anew":true}"#);
}

#[test]
fn a_message_that_was_given_up_is_never_begun() {
    let (root, door, base) = run();
    let ticket = &door.ticket;
    let state = || {
        let raw = fs::read(ticket.path.join("status")).unwrap();
        let v = json::parse(&raw).unwrap();
        [&v["state"], &v["delivery"]].map(|v| v.text().to_owned())
    };
    let wait = |alive: bool| {
        let limit = Duration::from_millis(50);
        start::wait(ticket, &ticket.path.join("nowhere"), || alive, limit)
    };
    // Nobody has begun, whether the process hangs or has ended.
    for alive in [true, false] {
        ticket.record("starting", "received", None).unwrap();
        let why = wait(alive).unwrap_err();
        assert!(why.contains("Mesaj gönderilmedi"), "{why}");
        assert_eq!(state(), ["failed", "failed"]);
        // Its owner comes too late: another one has the mark.
        assert!(fs::File::create_new(ticket.path.join("started")).is_err());
        fs::remove_file(ticket.path.join("started")).unwrap();
    }
    // One that has begun and hangs has the message. One that has ended may have sent it.
    fs::write(ticket.path.join("started"), b"").unwrap();
    ticket.record("running", "received", None).unwrap();
    assert_eq!(wait(true), Ok(()));
    assert_eq!(wait(false), Err(LOST.into()));
    fs::write(ticket.path.join("aborted"), b"").unwrap();
    assert_eq!(wait(true), Err(LOST.into()));
    assert_eq!(state(), ["running", "received"]);
    // It said no before the message went anywhere.
    ticket.record("starting", "received", None).unwrap();
    assert!(wait(true).unwrap_err().contains("Mesaj gönderilmedi"));
    assert_eq!(state(), ["failed", "failed"]);
    let mut slot = Slot::new(Chat::new(Provider::Claude, None).unwrap());
    let order = json::parse(br#"{"form":2}"#).unwrap();
    assert_eq!(begin(&root, &mut slot, &order).err(), Some(STALE.into()));
    drop(door);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_window_that_has_the_answer_is_told_its_end_when_the_run_is_gone() {
    let (_, door, base) = run();
    let mut slot = Slot::new(Chat::new(Provider::Claude, None).unwrap());
    slot.revision = 1;
    slot.detached = Some(door.ticket.clone());
    let path = door.ticket.path.clone();
    drop(door);
    let poll = json::parse(br#"{"op":"poll","revision":1,"offset":7}"#).unwrap();
    let ask = |slot: &mut Slot| proxy(slot, &poll, false);
    // It may have been ended with its work.
    slot.over = true;
    assert_eq!(ask(&mut slot), Err(LOST.into()));
    fs::write(path.join("next"), "b".repeat(32)).unwrap();
    // The rest of the answer is not here, so it must not look whole.
    slot.over = false;
    assert_eq!(ask(&mut slot), Err(LOST.into()));
    slot.over = true;
    let told = ask(&mut slot).unwrap();
    let told = json::parse(told.as_bytes()).unwrap();
    let reply = &told["reply"];
    assert!(reply["active"].exists() && !reply["active"].yes());
    assert_eq!(reply["offset"].number(), Some(7u64));
    assert_eq!(reply["revision"].number(), Some(1u64));
    fs::remove_dir_all(base).unwrap();
}

/// The owner of an answer that is there, whose helpers still work, and a ticket for the next
/// message.
fn resting() -> (Root, Door, Tracker, Ticket, PathBuf) {
    let (root, door, base) = run();
    let receipt = Tracker::begin(door.ticket.clone()).unwrap();
    receipt.finish("done", "accepted", None);
    fs::write(door.ticket.path.join("active"), b"").unwrap();
    let id = "b".repeat(32);
    let next = Ticket {
        path: door.ticket.path.with_file_name(&id),
        id,
        revision: 2,
        ..door.ticket.clone()
    };
    system::private(&next.path).unwrap();
    next.record("starting", "received", None).unwrap();
    (root, door, receipt, next, base)
}

#[test]
fn a_message_that_a_resting_owner_refuses_leaves_the_window_at_its_answer() {
    let (root, door, receipt, next, base) = resting();
    let mut slot = Slot::new(Chat::new(Provider::Codex, None).unwrap());
    slot.revision = 1;
    slot.detached = Some(door.ticket.clone());
    slot.over = true;
    let path = next.path.clone();
    let owner = thread::spawn(move || {
        let stream = loop {
            match door.next().unwrap() {
                Some(stream) => break stream,
                None => thread::sleep(Duration::from_millis(1)),
            }
        };
        frame(&mut BufReader::new(&stream), MAX_FRAME).unwrap();
        fs::write(path.join("started"), b"").unwrap();
        fs::write(path.join("aborted"), b"").unwrap();
        writeln!(&stream, r#"{{"error":"Olmadı."}}"#).unwrap();
        door
    });
    let (able, rights) = (Able::default(), Rights::default());
    let action = Action::Send("dene".into(), Vec::new());
    let told = launch(&mut slot, &root, action, None, able, rights, next.clone());
    let door = owner.join().unwrap();
    assert_eq!(told, Err("Olmadı.".into()));
    // It can go on asking about the answer that it has.
    let run = slot.detached.as_ref().map(|t| t.id.clone());
    assert_eq!((slot.revision, run), (1, Some(door.ticket.id.clone())));
    assert!(slot.over && door.ticket.rests());
    let status = fs::read(next.path.join("status")).unwrap();
    let status = json::parse(&status).unwrap();
    assert_eq!(status["state"].text(), "failed");
    assert_eq!(status["delivery"].text(), "failed");
    drop((door, receipt));
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn an_owner_that_cannot_begin_with_a_message_stays_at_its_answer() {
    let (root, door, receipt, next, base) = resting();
    let mut slot = Slot::new(Chat::new(Provider::Codex, None).unwrap());
    slot.chat.id = Some("s1".into());
    // The assistant has gone on by itself, and the window that writes does not know it.
    slot.revision = 5;
    let order = r#"{"chat":{"session":"s2"},"mode":"auto","text":"dene"}"#;
    let order = json::parse(order.as_bytes()).unwrap();
    let held = next.lock().unwrap();
    assert!(start(&root, &mut slot, next, &order).is_err());
    assert_eq!((slot.revision, slot.chat.id.as_deref()), (5, Some("s1")));
    assert!(door.ticket.rests());
    drop((door, receipt, held));
    fs::remove_dir_all(base).unwrap();
}
