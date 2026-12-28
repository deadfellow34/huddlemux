//! An opt-in turn lives in a detached CLI process on the SSH host. Only that
//! process owns the engine/session lock. A dropped SSH connection drops a proxy,
//! not the owner. The private local socket never listens on a network interface.
use super::{
    Action, BAD, Chat, END_AGENT, IO, MAX_FRAME, MAX_REQUEST, Mode, Persona, QUEUE_STEER,
    READ_ONLY, Root, STALE, STEER_IMAGES, Slot, Value, aide, ask, connection,
    delivery::Ticket,
    frame, fs, json, quote, roots, seen, system,
    worker::{Able, MODES, Rights},
};
use crate::{agents::Agent, between::Beside, git::opinion::Proof, picture::Picture};
use std::{
    collections::VecDeque,
    io::{BufReader, Write},
    os::unix::{
        fs::MetadataExt,
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const LOST: &str = "Kalıcı göreve erişilemiyor. Teslim kaydını denetle. Mesaj tekrar gönderilmedi.";
const LIMIT: Duration = Duration::from_secs(3);
/// So long the owner stays after everything is done.
const LINGER: Duration = Duration::from_secs(30);
/// A command that was left running keeps the owner for so long without any window.
const ALONE: Duration = Duration::from_secs(12 * 60 * 60);

fn socket(t: &Ticket) -> Result<PathBuf, String> {
    // Unix socket names have a small fixed limit, particularly on Darwin.
    let dir = t.path.parent().and_then(|p| p.parent()).ok_or(BAD)?;
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: geteuid takes no arguments and has no memory requirements.
    let user = unsafe { geteuid() };
    let name = format!("{:016x}.sock", crate::cache::hash(&t.path));
    let mut dir = dir.to_owned();
    if dir.join(&name).as_os_str().len() >= 104 {
        dir = PathBuf::from(format!("/tmp/huddlemux-turns-{user}"));
        system::private(&dir).map_err(|_| IO)?;
    }
    if !dir
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.uid() == user && m.mode() & 0o077 == 0)
    {
        return Err(IO.into());
    }
    Ok(dir.join(name))
}

fn optional(v: &Value<'_>) -> Option<String> {
    (!v.text().is_empty()).then(|| v.text().to_owned())
}

fn wire(chat: &Chat) -> String {
    let opt = |v: &Option<String>| quote(v.as_deref().unwrap_or_default());
    let fork = chat.fork.as_ref().map_or("null".into(), |f| {
        format!(r#"{{"id":{},"at":{}}}"#, quote(&f.id), opt(&f.at))
    });
    format!(
        r#"{{"session":{},"model":{},"effort":{},"remote":{},"native":{},"subagent_limit":{},"context_window":{},"source":{},"acp_model":{},"acp_effort":{},"acp_mode":{},"fork":{fork}}}"#,
        opt(&chat.id),
        opt(&chat.model),
        opt(&chat.effort),
        opt(&chat.remote),
        opt(&chat.native),
        chat.subagent_limit
            .map_or_else(|| "null".into(), |n| n.to_string()),
        chat.requested_window
            .map_or_else(|| "null".into(), |n| n.to_string()),
        quote(
            chat.source
                .as_ref()
                .and_then(|p| p.to_str())
                .unwrap_or_default()
        ),
        opt(&chat.acp_choice.model),
        opt(&chat.acp_choice.effort),
        opt(&chat.acp_choice.mode)
    )
}
fn restore(chat: &mut Chat, v: &Value<'_>) -> Result<(), String> {
    chat.id = optional(&v["session"]);
    chat.model = optional(&v["model"]);
    chat.effort = optional(&v["effort"]);
    chat.remote = optional(&v["remote"]);
    chat.native = optional(&v["native"]);
    chat.subagent_limit = super::subagent_limit(v)?;
    chat.requested_window = super::requested_window(v, chat.connection)?;
    chat.source = optional(&v["source"]).map(PathBuf::from);
    chat.acp_choice.model = optional(&v["acp_model"]);
    chat.acp_choice.effort = optional(&v["acp_effort"]);
    chat.acp_choice.mode = optional(&v["acp_mode"]);
    let f = &v["fork"];
    chat.fork = if f.exists() {
        Some(crate::fork::Fork::new(f["id"].text(), optional(&f["at"]).as_deref()).ok_or(BAD)?)
    } else {
        None
    };
    Ok(())
}

#[test]
fn window_survives_the_persistent_handoff() {
    let mut chat = Chat::new(crate::model::Provider::Codex, None).unwrap();
    chat.requested_window = Some(128000);
    let raw = wire(&chat);
    chat.requested_window = None;
    restore(&mut chat, &json::parse(raw.as_bytes()).unwrap()).unwrap();
    assert_eq!(chat.requested_window, Some(128000));
}
#[test]
fn subagent_limit_survives_the_persistent_handoff() {
    let mut chat = Chat::new(crate::model::Provider::Claude, None).unwrap();
    for limit in [std::num::NonZeroU8::new(20), None] {
        chat.subagent_limit = limit;
        let data = wire(&chat);
        chat.subagent_limit = std::num::NonZeroU8::new(3);
        restore(&mut chat, &json::parse(data.as_bytes()).unwrap()).unwrap();
        assert_eq!(chat.subagent_limit, limit);
    }
}

fn encode_paths<'a>(paths: impl Iterator<Item = &'a PathBuf>) -> Result<String, String> {
    Ok(paths
        .map(|p| p.to_str().map(quote).ok_or(BAD))
        .collect::<Result<Vec<_>, _>>()?
        .join(","))
}

pub(super) fn launch(
    slot: &mut Slot,
    root: &Root,
    action: Action,
    capacity: Option<u64>,
    able: Able,
    rights: Rights,
    ticket: Ticket,
) -> Result<String, String> {
    let Action::Send(text, files) = action else {
        return Err(BAD.into());
    };
    let paths = encode_paths(files.iter())?;
    let persona = slot
        .chat
        .persona
        .as_ref()
        .map_or("null".into(), |p| p.encode());
    let input = format!(
        r#"{{"project":{},"provider":{},"delivery_id":{},"chat":{},"text":{},"files":[{paths}],"capacity":{},"asks":{},"hears":{},"mode":{},"plan":{},"persona":{persona},"english":{}}}"#,
        quote(&root.id),
        quote(&ticket.provider),
        quote(&ticket.id),
        wire(&slot.chat),
        quote(&text),
        capacity.unwrap_or_default(),
        able.asks,
        able.hears,
        quote(rights.0.name()),
        rights.1,
        crate::lang::english()
    );
    if input.len() >= MAX_FRAME {
        return Err(BAD.into());
    }
    let begun = format!(r#"{{"revision":{},"active":true}}"#, ticket.revision);
    if let Some(owner) = slot.detached.as_ref().filter(|t| t.rests()) {
        // What still works there would end with another owner.
        let taken = hand_on(owner, &input);
        if taken.is_ok() || ticket.path.join("started").exists() {
            slot.revision = ticket.revision;
            slot.detached = Some(ticket);
            return taken.map(|()| begun);
        }
    }
    let path = socket(&ticket)?;
    let program = std::env::current_exe().map_err(|_| IO)?;
    let mut cmd = Command::new(program);
    cmd.args(["remote", "turn-owner"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe extern "C" {
        fn setsid() -> i32;
    }
    // SAFETY: setsid is async-signal-safe and does not allocate.
    unsafe {
        cmd.pre_exec(|| match setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    // A warm engine may still hold this session's writer lock.
    slot.release();
    let mut child = cmd.spawn().map_err(|_| IO)?;
    let mut pipe = child.stdin.take().ok_or(IO)?;
    thread::spawn(move || child.wait());
    writeln!(pipe, "{input}").map_err(|_| IO)?;
    drop(pipe);
    let start = Instant::now();
    while !path.exists() || !ticket.path.join("active").exists() {
        if start.elapsed() > LIMIT || ticket.path.join("aborted").exists() {
            return Err(LOST.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    slot.revision = ticket.revision;
    slot.detached = Some(ticket);
    Ok(begun)
}
/// Gives the next message to the owner of the last one, whose helpers still work.
fn hand_on(owner: &Ticket, order: &str) -> Result<(), String> {
    let mut stream = UnixStream::connect(socket(owner)?).map_err(|_| LOST)?;
    settings(&stream)?;
    let run = quote(&owner.id);
    writeln!(
        stream,
        r#"{{"run":{run},"request":{{"op":"send","order":{order}}}}}"#
    )
    .map_err(|_| IO)?;
    let data = frame(&mut BufReader::new(stream), MAX_REQUEST)?.ok_or(LOST)?;
    let reply = json::parse(&data).ok_or(BAD)?;
    if reply["error"].exists() {
        return Err(reply["error"].text().to_owned());
    }
    Ok(())
}

fn settings(stream: &UnixStream) -> Result<(), String> {
    stream.set_read_timeout(Some(LIMIT)).map_err(|_| IO)?;
    stream.set_write_timeout(Some(LIMIT)).map_err(|_| IO)?;
    Ok(())
}

pub(super) fn proxy(slot: &mut Slot, v: &Value<'_>, write: bool) -> Result<String, String> {
    if !write && !matches!(v["op"].text(), "poll" | aide::FEATURE) {
        return Err(READ_ONLY.into());
    }
    let body = match forward(slot, &v.encode(), &mut false) {
        // It ended with its last helper. Their logs are still there.
        Err(_) if v["op"].text() == aide::FEATURE && !slot.active() => return left(slot, v),
        body => body?,
    };
    if v["op"].text() == "listen" {
        // The owner counts the turns that its assistant begins by itself as well.
        let told = json::parse(body.as_bytes()).ok_or(BAD)?;
        slot.revision = told["revision"].number().ok_or(BAD)?;
    }
    Ok(body)
}

/// What the logs of the helpers are called. A window is never told.
fn names(rows: &[Agent]) -> String {
    let rows: Vec<_> = rows.iter().map(|a| quote(a.id())).collect();
    rows.join(",")
}
/// The page of a helper whose owner is gone, from the row that the last poll has told.
fn left(slot: &mut Slot, v: &Value<'_>) -> Result<String, String> {
    if slot.aide.is_none() && matches!(v["first"], Value::Bool(false)) {
        // The window has what the owner has told. Another reader begins at the start.
        return Ok(r#"{"anew":true}"#.into());
    }
    slot.tell_aide(v)
}

/// Rebuild this request from the resolved uploads. Keep the versioned operation
/// so an older owner cannot accept only the text.
pub(super) fn steer(
    slot: &mut Slot,
    v: &Value<'_>,
    pictures: &[Picture],
    forwarded: &mut bool,
) -> Result<String, String> {
    forward(slot, &steering_wire(v, pictures)?, forwarded)
}

fn steering_wire(v: &Value<'_>, pictures: &[Picture]) -> Result<String, String> {
    let paths = encode_paths(pictures.iter().map(|pic| &pic.path))?;
    let queue = if v["op"].text() == QUEUE_STEER {
        ["project", "revision", "session", "entry", "turn", "version"]
            .iter()
            .map(|key| format!(r#","{key}":{}"#, v[*key].encode()))
            .collect::<String>()
    } else {
        String::new()
    };
    Ok(format!(
        r#"{{"op":{},"text":{},"serial":{},"files":[{paths}],"delivery_id":{},"persistent":{}{queue}}}"#,
        v["op"].encode(),
        v["text"].encode(),
        v["serial"].encode(),
        v["delivery_id"].encode(),
        v["persistent"].yes()
    ))
}

#[test]
fn steering_handoff_replaces_client_files_and_keeps_the_version_and_receipt() {
    let request = json::parse(br#"{"op":"steer-images-v1","text":"Bak","serial":4,"delivery_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","files":["upload-id"],"paths":["/untrusted"]}"#).unwrap();
    let pic = Picture::kept(PathBuf::from("/uploads/shot.png"));
    let wire = steering_wire(&request, &[pic]).unwrap();
    let owner = json::parse(wire.as_bytes()).unwrap();
    assert!(!wire.contains("untrusted") && !wire.contains("upload-id"));
    assert_eq!(owner["op"].text(), STEER_IMAGES);
    assert_eq!(owner["files"].items()[0].text(), "/uploads/shot.png");
    assert_eq!(owner["delivery_id"].text(), "a".repeat(32));
    assert_eq!(owner["serial"].number(), Some(4));
    assert_eq!(owner["text"].text(), "Bak");
}

#[test]
fn owner_checks_each_uploaded_image_again_before_steering() {
    use crate::{model::Provider, stream::Sink};
    let root = Root {
        id: super::random_code().unwrap(),
        dir: std::env::temp_dir(),
    };
    let path = root.dir.join(&root.id);
    fs::write(&path, b"GIF89a").unwrap();
    let picture = Picture::open(&path).unwrap();
    let request = json::parse(br#"{"op":"steer-images-v1","text":"Bak","serial":0}"#).unwrap();
    let wire = steering_wire(&request, std::slice::from_ref(&picture)).unwrap();
    let owner = json::parse(wire.as_bytes()).unwrap();
    let (mut slot, mut out) = super::worker::ready(Provider::Codex);
    let mut steer = || command(&root, &mut slot, &mut Readers::default(), &owner);
    fs::write(&path, b"gone").unwrap();
    assert!(steer().is_err());
    fs::write(&path, b"GIF89a").unwrap();
    steer().unwrap();
    assert_eq!(
        out.take_direction_with_pictures(),
        // The owner reopens the restored image with its current file metadata.
        Some(("Bak".into(), vec![Picture::open(&path).unwrap()]))
    );
    fs::remove_file(path).unwrap();
}

fn forward(slot: &mut Slot, request: &str, forwarded: &mut bool) -> Result<String, String> {
    let t = slot.detached.as_ref().ok_or(STALE)?;
    let mut stream = UnixStream::connect(socket(t)?).map_err(|_| LOST)?;
    settings(&stream)?;
    exchange(slot, &mut stream, request, forwarded)
}

fn exchange(
    slot: &mut Slot,
    stream: &mut UnixStream,
    request: &str,
    forwarded: &mut bool,
) -> Result<String, String> {
    let t = slot.detached.as_ref().ok_or(STALE)?;
    // Once writing begins, a lost reply cannot prove the owner did not
    // receive the images. Only a definite refusal releases them.
    *forwarded = true;
    writeln!(stream, r#"{{"run":{},"request":{request}}}"#, quote(&t.id)).map_err(|_| IO)?;
    let data = frame(&mut BufReader::new(stream), MAX_FRAME + MAX_REQUEST)?.ok_or(LOST)?;
    let reply = json::parse(&data).ok_or(BAD)?;
    if reply["error"].exists() {
        *forwarded = false;
        return Err(reply["error"].text().to_string());
    }
    if reply["chat"].exists() {
        restore(&mut slot.chat, &reply["chat"])?;
        slot.chat.last_diff = Proof::read(&reply["proof"]).map(Arc::new);
        let rows = reply["body"]["agents"].items().iter();
        let mut rows: Vec<_> = rows.filter_map(Agent::decode).collect();
        for (row, name) in rows.iter_mut().zip(reply["names"].items()) {
            row.call(name.text())
        }
        if let Ok(mut state) = slot.progress.lock() {
            state.agents = rows
        }
    }
    Ok(reply["body"].encode())
}

#[test]
fn the_page_of_a_helper_outlives_its_owner() {
    use crate::{agents::Roster, model::Provider};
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

#[cfg(test)]
fn gone() -> Ticket {
    let path = std::env::temp_dir().join(super::random_code().unwrap());
    fs::create_dir(&path).unwrap();
    Ticket {
        id: "a".repeat(32),
        path,
        persistent: true,
        provider: "codex".into(),
        revision: 1,
        session: "s1".into(),
        own: false,
    }
}

#[test]
fn the_changes_of_a_turn_come_back_from_its_owner() {
    let (mut slot, _) = super::worker::ready(crate::model::Provider::Codex);
    slot.detached = Some(gone());
    let proof =
        r#"{"root":"/p","scope":"--all","branch":"","patch":"x","lines":[["a.rs","+",3,"bir"]]}"#;
    for (proof, files) in [(proof, 1), ("null", 0)] {
        let (mut client, mut owner) = UnixStream::pair().unwrap();
        let chat = wire(&slot.chat);
        writeln!(owner, r#"{{"body":{{}},"chat":{chat},"proof":{proof}}}"#).unwrap();
        exchange(&mut slot, &mut client, "{}", &mut false).unwrap();
        assert_eq!(slot.chat.last_diff.as_ref().map_or(0, |p| p.count()), files);
    }
}

#[test]
fn an_owner_refusal_releases_images_but_a_lost_reply_does_not() {
    let (mut slot, _) = super::worker::ready(crate::model::Provider::Codex);
    slot.detached = Some(gone());
    for (response, retained) in [(r#"{"error":"stale"}"#, false), ("", true)] {
        let (mut client, mut owner) = UnixStream::pair().unwrap();
        if !response.is_empty() {
            writeln!(owner, "{response}").unwrap();
        }
        owner.shutdown(std::net::Shutdown::Write).unwrap();
        let mut forwarded = false;
        assert!(exchange(&mut slot, &mut client, "{}", &mut forwarded).is_err());
        assert_eq!(forwarded, retained);
    }
}

pub(super) fn revoke(t: &Ticket) {
    if let Ok(mut stream) =
        socket(t).and_then(|p| UnixStream::connect(p).map_err(|_| IO.to_owned()))
    {
        let _ = settings(&stream);
        let _ = writeln!(
            stream,
            r#"{{"run":{},"request":{{"op":"cancel"}}}}"#,
            quote(&t.id)
        );
    }
}

/// Each SSH bridge has its own server nonce. A reader holds unconsumed log
/// entries and must never advance the cursor of a different window.
#[derive(Default)]
struct Readers(VecDeque<((String, u64), Instant, aide::Opened)>);

impl Readers {
    fn read(&mut self, slot: &mut Slot, v: &Value<'_>) -> Result<String, String> {
        let server = v["server"].text();
        if server.len() != 24 || v["there"].yes() {
            return Err(BAD.into());
        }
        let number = v["agent"].number::<u64>().ok_or(BAD)?;
        let index = self
            .0
            .iter()
            .position(|((key, n), _, _)| key == server && *n == number);
        slot.aide = index
            .and_then(|i| self.0.remove(i))
            .map(|(_, _, reader)| reader);
        if slot.aide.is_none() && matches!(v["first"], Value::Bool(false)) {
            // The old cursor expired. Have the window replace its copy on
            // the next read instead of appending the same rows twice.
            let state = slot.progress.lock().map_err(|_| STALE)?;
            if !state.agents.iter().any(|a| a.number == number) {
                return Err(STALE.into());
            }
            return Ok(r#"{"anew":true}"#.into());
        }
        let result = slot.tell_aide(v);
        if let Some(reader) = slot.aide.take() {
            self.0
                .push_front(((server.into(), number), Instant::now(), reader));
            self.0.truncate(4);
        }
        result
    }
    fn expire(&mut self) {
        self.0
            .retain(|(_, at, _)| at.elapsed() < Duration::from_secs(30));
    }
}

fn command(
    root: &Root,
    slot: &mut Slot,
    readers: &mut Readers,
    v: &Value<'_>,
) -> Result<String, String> {
    match v["op"].text() {
        "poll" => slot.poll(v["offset"].number().ok_or(BAD)?, seen(v)),
        aide::FEATURE => {
            if v["project"].text() != root.id || v["revision"].number() != Some(slot.revision) {
                return Err(STALE.into());
            }
            readers.read(slot, v)
        }
        "answer" => slot.answer(v["token"].text(), ask::answer(v).ok_or(BAD)?),
        "steer" | STEER_IMAGES | QUEUE_STEER => {
            slot.steer_request(root, v, &mut false, |paths, _| {
                Ok(paths
                    .items()
                    .iter()
                    .map(|p| PathBuf::from(p.text()))
                    .collect())
            })
        }
        MODES => slot.pick(v["mode"].text()),
        "listen" => slot.listen(root),
        END_AGENT => slot.end(v["agent"].number().ok_or(BAD)?),
        "cancel" => {
            slot.stop();
            Ok("{}".into())
        }
        _ => Err(BAD.into()),
    }
}

/// Answers one request. Gives the place at which the next message is asked about when that
/// has come to this owner.
fn handle(
    root: &Root,
    ticket: &Ticket,
    slot: &mut Slot,
    readers: &mut Readers,
    mut stream: UnixStream,
) -> Result<Option<Door>, String> {
    settings(&stream)?;
    let input = frame(&mut BufReader::new(&stream), MAX_REQUEST * 2)?.ok_or(BAD)?;
    let request = json::parse(&input).ok_or(BAD)?;
    if request["run"].text() != ticket.id {
        return Err(STALE.into());
    }
    let v = &request["request"];
    let mut door = None;
    let body = match v["op"].text() {
        "send" => begin(root, slot, &v["order"]).map(|new| {
            door = Some(new);
            "{}".to_owned()
        }),
        _ => command(root, slot, readers, v),
    };
    let response = match body {
        Ok(body) => {
            let polls = v["op"].text() == "poll";
            let chat = polls.then(|| wire(&slot.chat));
            let chat = chat.as_deref().unwrap_or("null");
            // What the turn has changed, for a second opinion once this process is gone.
            let proof = slot
                .chat
                .last_diff
                .as_ref()
                .filter(|_| polls && !slot.active());
            let proof = proof.map_or_else(|| "null".into(), |p| p.wire());
            let names = slot.progress.lock().map(|s| names(&s.agents));
            let names = names.ok().filter(|_| polls).unwrap_or_default();
            format!(r#"{{"body":{body},"chat":{chat},"proof":{proof},"names":[{names}]}}"#)
        }
        Err(error) => format!(r#"{{"error":{}}}"#, quote(&error)),
    };
    // Whoever asked may be gone by now. The message is here all the same.
    let told = writeln!(stream, "{response}").map_err(|_| IO.to_owned());
    if door.is_none() {
        told?
    }
    Ok(door)
}

struct Bound(PathBuf, PathBuf);
impl Drop for Bound {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(&self.1);
    }
}
/// The place at which a window asks about one message.
struct Door {
    ticket: Ticket,
    listener: UnixListener,
    _bound: Bound,
}
impl Door {
    fn open(ticket: Ticket) -> Result<Self, String> {
        let path = socket(&ticket)?;
        let listener = UnixListener::bind(&path).map_err(|_| IO)?;
        let bound = Bound(path, ticket.path.join("active"));
        listener.set_nonblocking(true).map_err(|_| IO)?;
        Ok(Self {
            ticket,
            listener,
            _bound: bound,
        })
    }
}

/// Starts the message of an order. A second process cannot do that again.
fn begin(root: &Root, slot: &mut Slot, v: &Value<'_>) -> Result<Door, String> {
    let (ticket, status) = Ticket::read(root, v["delivery_id"].text())?;
    if !ticket.persistent || !status.contains(r#""state":"starting""#) {
        return Err(STALE.into());
    }
    fs::File::create_new(ticket.path.join("started")).map_err(|_| STALE)?;
    let path = ticket.path.clone();
    let door = start(root, slot, ticket, v);
    if door.is_err() {
        let _ = fs::File::create_new(path.join("aborted"));
    }
    door
}
fn start(root: &Root, slot: &mut Slot, ticket: Ticket, v: &Value<'_>) -> Result<Door, String> {
    let door = Door::open(ticket)?;
    let ticket = &door.ticket;
    let mut chat = Chat::at(connection(&ticket.provider)?, root.dir.clone(), None)?;
    restore(&mut chat, &v["chat"])?;
    if v["persona"].exists() {
        chat.persona = Some(Persona::parse(&v["persona"]).into())
    }
    let rights = (Mode::picked(v["mode"].text()).ok_or(BAD)?, v["plan"].yes());
    let paths = v["files"].items().iter();
    let paths = paths.map(|p| PathBuf::from(p.text())).collect();
    let action = Action::Send(v["text"].text().into(), paths);
    let window = v["capacity"].number::<u64>().filter(|&n| n > 0);
    let able = Able {
        asks: v["asks"].yes(),
        hears: v["hears"].yes(),
    };
    slot.chat = chat;
    slot.revision = ticket.revision.checked_sub(1).ok_or(BAD)?;
    slot.launch(action, root, window, able, rights, Some(ticket.clone()))?;
    system::atomic(&ticket.path.join("active"), b"").map_err(|_| IO)?;
    Ok(door)
}
/// Nothing works any more for this owner. A command that was left running alone does not
/// keep it for ever once nobody comes by.
fn over(slot: &Slot, last_client: Instant) -> bool {
    let crew = |s: &super::worker::State| s.agents.iter().any(|a| a.status.live());
    !slot.active()
        && !slot.progress.lock().is_ok_and(|s| crew(&s))
        && (slot.beside() == Beside::Nothing || last_client.elapsed() > ALONE)
}

fn owner(root: Root, v: &Value<'_>) -> Result<(), String> {
    crate::lang::choose(v["english"].yes());
    let connection = connection(v["provider"].text())?;
    let mut slot = Slot::new(Chat::at(connection, root.dir.clone(), None)?);
    let mut door = begin(&root, &mut slot, v)?;
    let mut checked = Instant::now();
    let mut last_client = Instant::now();
    let mut finished = None;
    let mut readers = Readers::default();
    loop {
        if checked.elapsed() >= Duration::from_secs(1) {
            if !root.valid()
                || !roots()?
                    .iter()
                    .any(|r| r.id == root.id && r.dir == root.dir)
            {
                slot.stop();
                return Err(super::DENIED.into());
            }
            readers.expire();
            checked = Instant::now();
        }
        if !over(&slot, last_client) {
            finished = None
        } else if finished.get_or_insert_with(Instant::now).elapsed() > LINGER {
            break;
        }
        match door.listener.accept() {
            Ok((stream, _)) => {
                let next = handle(&root, &door.ticket, &mut slot, &mut readers, stream);
                if let Ok(Some(next)) = next {
                    door = next
                }
                last_client = Instant::now();
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                let delay = if last_client.elapsed() < Duration::from_secs(4) {
                    10
                } else {
                    120
                };
                thread::sleep(Duration::from_millis(delay))
            }
            Err(_) => return Err(IO.into()),
        }
    }
    Ok(())
}

/// Internal worker entry point. No provider input appears on the command line.
pub fn serve() -> Result<(), String> {
    let input = frame(&mut std::io::stdin().lock(), MAX_FRAME)?.ok_or(BAD)?;
    let v = json::parse(&input).ok_or(BAD)?;
    let root = roots()?
        .into_iter()
        .find(|r| r.id == v["project"].text() && r.valid())
        .ok_or(super::DENIED)?;
    owner(root, &v)
}
