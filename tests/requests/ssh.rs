//! The host at the other end of an SSH connection, and clients of two ages.
use super::*;
use huddlemux_core::json::{self, Value, quote};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Stdio},
    sync::mpsc,
};

mod accounts;
mod beside;
mod copies;
mod follow;
mod left;
mod silent;
mod size;
mod snapshot;
mod takeover;
mod touched;

struct Client {
    child: Child,
    /// None once the line is lost.
    input: Option<ChildStdin>,
    lines: mpsc::Receiver<String>,
    seq: u64,
    server: String,
    project: String,
    key: u64,
    /// What the host offers for Claude Code.
    models: Vec<String>,
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Client {
    /// The line is lost. The host hears of it and ends in its own time.
    fn hangs_up(&mut self) {
        self.input = None;
        self.child.wait().unwrap();
    }
    /// Connects and starts a turn. `hello` is what this client says about itself.
    fn start(f: &Fixture, hello: &str) -> Self {
        let mut client = Self::open(f, hello);
        client.ask("codex", "");
        client
    }
    /// Starts a turn in a new chat. `more` goes with everything that is said for it.
    fn ask(&mut self, provider: &str, more: &str) {
        let new = |v: &Value<'_>| v["data"]["key"].number().unwrap();
        self.key = self.call("new", &format!(r#","provider":"{provider}"{more}"#), new);
        self.call("send", &format!(r#","revision":0,"text":"dene"{more}"#), ok);
    }
    /// Connects and gets the right to write.
    fn open(f: &Fixture, hello: &str) -> Self {
        Self::of(f, hello, env!("CARGO_BIN_EXE_huddlemux").as_ref())
    }
    /// The same with a host that was started from this place.
    fn of(f: &Fixture, hello: &str, ortak: &std::path::Path) -> Self {
        let allowed = f.command(ortak).args(["remote", "allow"]).output();
        assert!(allowed.unwrap().status.success());
        let mut child = f
            .command(ortak)
            .args(["remote", "stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (send, lines) = mpsc::channel();
        let output = BufReader::new(child.stdout.take().unwrap());
        thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            input: child.stdin.take(),
            child,
            lines,
            seq: 0,
            server: String::new(),
            project: String::new(),
            key: 0,
            models: Vec::new(),
        };
        (client.project, client.models) = client.call("hello", hello, |v| {
            let features = v["data"]["features"].items();
            assert!(features.iter().any(|f| f.text() == "asks"));
            let mut all = v["data"]["providers"].items().iter();
            let claude = all.find(|p| p["bin"].text() == "claude").unwrap();
            let names = claude["models"].items().iter().map(|m| m["name"].text());
            let project = v["data"]["projects"].items()[0]["id"].text().to_owned();
            (project, names.map(str::to_owned).collect())
        });
        client.call("select", "", ok);
        client.call("grant", r#","write":true"#, ok);
        client
    }
    fn call<T>(&mut self, op: &str, rest: &str, read: impl FnOnce(&Value<'_>) -> T) -> T {
        self.seq += 1;
        let line = format!(
            r#"{{"v":1,"id":{},"op":"{op}","server":{},"project":{},"key":{}{rest}}}"#,
            self.seq,
            quote(&self.server),
            quote(&self.project),
            self.key
        );
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
        let line = self.lines.recv_timeout(LIMIT).unwrap();
        let v = json::parse(line.as_bytes()).unwrap();
        assert_eq!(v["id"].number(), Some(self.seq), "{line}");
        self.server = v["server"].text().to_owned();
        read(&v)
    }
    fn poll<T>(&mut self, read: impl FnOnce(&Value<'_>) -> T) -> T {
        self.call("poll", r#","revision":1,"offset":0"#, |v| read(&v["data"]))
    }
    /// The next request that waits for the user, as it is on the wire.
    fn permit(&mut self) -> (String, String) {
        let start = Instant::now();
        loop {
            let first = |v: &Value<'_>| {
                let permit = v["permits"].items().first()?;
                Some((permit["token"].text().to_owned(), permit.encode()))
            };
            if let Some(permit) = self.poll(first) {
                return permit;
            }
            assert!(start.elapsed() < LIMIT);
            thread::sleep(Duration::from_millis(20))
        }
    }
    /// Whether the host took it.
    fn answer(&mut self, token: &str, answer: &str) -> bool {
        let rest = format!(r#","revision":1,"token":"{token}",{answer}"#);
        self.call("answer", &rest, |v| !v["error"].exists())
    }
    /// Waits for the end of the turn and gives the last notice.
    fn end(&mut self) -> String {
        let start = Instant::now();
        loop {
            let state = |v: &Value<'_>| {
                let reply = &v["reply"];
                (reply["active"].yes(), reply["notice"].text().to_owned())
            };
            let (active, notice) = self.poll(state);
            if !active {
                return notice;
            }
            assert!(start.elapsed() < LIMIT);
            thread::sleep(Duration::from_millis(20))
        }
    }
}
fn ok(v: &Value<'_>) {
    assert!(!v["error"].exists(), "{}", v.encode())
}

/// A command, a question, an MCP tool and a second command.
const LINES: &str = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"ls","status":"inProgress"}}}
{"method":"item/commandExecution/requestApproval","id":1,"params":{"threadId":"demo","turnId":"t","itemId":"c","command":"ls"}}
?
{"method":"item/tool/requestUserInput","id":2,"params":{"threadId":"demo","turnId":"t","itemId":"q","questions":[{"id":"a","header":"Kapsam","question":"Hangisi?","isOther":false,"options":[{"label":"Dar","description":"Yalnız bu"},{"label":"Geniş","description":""}]}]}}
?
{"method":"mcpServer/elicitation/request","id":3,"params":{"threadId":"demo","turnId":"t","serverName":"depo","mode":"form","message":"Allow?","_meta":{"codex_approval_kind":"mcp_tool_call","tool_name":"sil","tool_params":{"id":7}},"requestedSchema":{"type":"object","properties":{}}}}
?
{"method":"item/commandExecution/requestApproval","id":4,"params":{"threadId":"demo","turnId":"t","itemId":"c","command":"rm a"}}
?
{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#;

#[test]
fn a_client_that_can_show_everything_answers_everything() {
    let f = Fixture::new(LINES);
    let mut c = Client::start(&f, r#","features":["asks"]"#);

    let (first, permit) = c.permit();
    assert!(
        permit.contains(r#""session":"Bu sohbet kapanana kadar aynı klasörde"#),
        "{permit}"
    );
    for wrong in [
        r#""allow":"true""#,
        r#""allow":true,"decision":"always""#,
        r#""allow":false,"decision":"session""#,
        r#""decision":"session""#,
    ] {
        assert!(!c.answer(&first, wrong), "{wrong}");
    }
    assert!(!c.answer(&"0".repeat(24), r#""allow":true"#));
    assert!(c.answer(&first, r#""allow":true,"decision":"session""#));
    // The token is used up, also for the request that follows.
    assert!(!c.answer(&first, r#""allow":true"#));

    let (second, permit) = c.permit();
    assert_ne!(first, second);
    assert!(permit.contains(r#""questions":[{"id":"a","title":"Kapsam","text":"Hangisi?","many":false,"free":true,"secret":false,"options":[{"label":"Dar","detail":"Yalnız bu"},"#), "{permit}");
    assert!(!c.answer(
        &first,
        r#""allow":false,"decision":"choices","answers":[["Dar"]]"#
    ));
    assert!(c.answer(
        &second,
        r#""allow":false,"decision":"choices","answers":[["Dar"]]"#
    ));

    let (third, permit) = c.permit();
    assert!(permit.contains(r#"\"Girdi\":{\"id\":7}"#), "{permit}");
    assert!(c.answer(&third, r#""allow":true"#));
    let (fourth, _) = c.permit();
    assert!(c.answer(
        &fourth,
        r#""allow":false,"decision":"deny","note":"Önce sor.""#
    ));

    assert!(c.end().contains("notun iletilemedi"));
    assert_eq!(
        answers(&f.0),
        [
            r#"{"id":1,"result":{"decision":"acceptForSession"}}"#,
            r#"{"id":2,"result":{"answers":{"a":{"answers":["Dar"]}}}}"#,
            r#"{"id":3,"result":{"action":"accept","content":{}}}"#,
            r#"{"id":4,"result":{"decision":"decline"}}"#,
        ]
    );
}

#[test]
fn an_older_client_keeps_its_yes_and_no_and_its_refusals() {
    let f = Fixture::new(LINES);
    let mut c = Client::start(&f, "");
    let (first, permit) = c.permit();
    // Exactly the fields it has always got.
    assert_eq!(
        permit,
        format!(
            r#"{{"token":"{first}","action":"Komut","detail":"{{\"threadId\":\"demo\",\"turnId\":\"t\",\"itemId\":\"c\",\"command\":\"ls\"}}"}}"#
        )
    );
    assert!(c.answer(&first, r#""allow":true"#));
    // The question and the MCP tool never show up. They were refused before.
    let (last, permit) = c.permit();
    assert!(permit.contains("rm a"), "{permit}");
    assert!(c.answer(&last, r#""allow":false"#));
    assert_eq!(c.end(), "");
    assert_eq!(
        answers(&f.0),
        [
            r#"{"id":1,"result":{"decision":"accept"}}"#,
            r#"{"id":2,"error":{"code":-32601,"message":"Unsupported client request"}}"#,
            r#"{"id":3,"result":{"action":"decline"}}"#,
            r#"{"id":4,"result":{"decision":"decline"}}"#,
        ]
    );
}

/// The words of the providers themselves are never taken from the wire. A window that
/// picks no mode of Ortak gets the settings of this computer.
#[test]
fn a_client_cannot_hand_words_to_a_provider_that_make_it_freer() {
    let done = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}
{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#;
    let f = Fixture::new(done);
    let mut client = Client::open(&f, r#","asks":true"#);
    let more = r#","permissionMode":"bypassPermissions","approvalPolicy":"never","sandbox":"danger-full-access""#;
    for provider in ["codex", "claude"] {
        client.ask(provider, more);
        assert_eq!(client.end(), "");
    }
    let read = |file: &str| fs::read_to_string(f.0.join(file)).unwrap();
    let told = read("wire") + &read("argv").replace("--permission-prompt", "");
    assert_eq!(told.matches("turn/start").count(), 1);
    assert_eq!(told.matches(r#""type":"user""#).count(), 1);
    for word in [
        "approvalsReviewer",
        "sandbox",
        "never",
        "collaborationMode",
        "ermission",
        "bypass",
    ] {
        assert!(!told.contains(word), "{word} in {told}");
    }
}

/// The choices of the window go along with its message. An older window sends none, then
/// those of the host count.
#[test]
fn a_client_brings_along_how_its_user_wants_to_be_answered() {
    let done = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#;
    let f = Fixture::new(done);
    let mut client = Client::open(&f, "");
    let set = r#","set":{"tone":"quirky","evil":"x"}"#;
    client.call("persona", set, |v| {
        assert_eq!(v["data"].encode(), r#"{"tone":"quirky"}"#)
    });
    for more in [r#","persona":{"tone":"candid"}"#, ""] {
        client.ask("codex", more);
        assert_eq!(client.end(), "");
    }
    let wire = fs::read_to_string(f.0.join("wire")).unwrap();
    let starts: Vec<_> = wire
        .lines()
        .filter(|l| l.contains("thread/start"))
        .collect();
    assert_eq!(starts.len(), 2);
    assert!(starts[0].contains("Be direct.") && !starts[0].contains("playful"));
    assert!(starts[1].contains("playful") && !starts[1].contains("Be direct."))
}

#[test]
fn subagent_limits_reach_only_the_requested_provider() {
    use std::os::unix::fs::PermissionsExt;
    let done = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}
{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#;
    let f = Fixture::new(done);
    let bin = f.0.join("bin/claude");
    // Observe the child environment without changing the parent or the shared replay peer.
    fs::create_dir(f.0.join("peer")).unwrap();
    fs::rename(&bin, f.0.join("peer/claude")).unwrap();
    fs::write(
        &bin,
        r#"#!/bin/sh
echo "${CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS:-default}" >> "$HOME/limits"
exec "$HOME/peer/claude" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    let mut client = Client::open(&f, "");
    client.key = client.call("new", r#","provider":"codex""#, |v| {
        v["data"]["key"].number().unwrap()
    });
    for bad in ["0", "-1", "256", "1.5", r#""20""#] {
        let data = format!(r#","revision":0,"text":"dene","subagent_limit":{bad}"#);
        client.call("send", &data, |v| assert!(v["error"].exists()));
    }
    for (provider, extra) in [
        ("codex", r#","subagent_limit":20,"context_window":128000"#),
        ("claude", r#","subagent_limit":7"#),
        ("claude", ""),
        ("codex", ""),
    ] {
        client.ask(provider, extra);
        assert_eq!(client.end(), "");
    }
    let args = fs::read_to_string(f.0.join("argv")).unwrap();
    assert_eq!(args.matches("model_context_window=128000").count(), 1);
    assert_eq!(
        args.matches("agents.max_concurrent_threads_per_session=20")
            .count(),
        1,
        "{args}"
    );
    let limits = fs::read_to_string(f.0.join("limits")).unwrap();
    assert_eq!(limits.lines().filter(|s| *s == "7").count(), 1, "{limits}");
    assert!(limits.ends_with("default\n"));
}

/// The modes of Ortak are the user's pick in the window. Any other word starts nothing.
#[test]
fn a_mode_that_ortak_does_not_have_starts_no_turn() {
    let f = Fixture::new("");
    let mut client = Client::open(&f, "");
    let new = |v: &Value<'_>| v["data"]["key"].number().unwrap();
    client.key = client.call("new", r#","provider":"claude""#, new);
    for mode in ["bypassPermissions", "never", "danger-full-access", "FULL"] {
        let rest = format!(r#","revision":0,"text":"dene","mode":"{mode}""#);
        client.call("send", &rest, |v| assert!(v["error"].exists(), "{mode}"));
    }
    let rest = r#","revision":0,"text":"dene","mode":"ask""#;
    client.call("send", rest, ok);
}

impl Fixture {
    /// A chat that Claude Code has kept, in a folder of this home.
    fn chat(&self, folder: &str, id: &str, title: &str) {
        let dir = self.0.join(folder);
        let logs = self.0.join(".claude/projects").join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&logs).unwrap();
        let line = format!(
            r#"{{"type":"user","sessionId":"{id}","cwd":{},"timestamp":"2026-12-20T10:00:00Z","message":{{"role":"user","content":"{title}"}}}}"#,
            quote(&dir.to_string_lossy())
        );
        fs::write(logs.join(format!("{id}.jsonl")), line + "\n").unwrap()
    }
    /// What `ortak remote …` answers to a program, and its exit code.
    fn remote(&self, args: &[&str]) -> (String, Option<i32>) {
        let mut ortak = self.command(env!("CARGO_BIN_EXE_huddlemux"));
        let ortak = ortak.arg("remote").args(args).stdin(Stdio::null());
        let out = ortak.output().unwrap();
        (String::from_utf8(out.stdout).unwrap(), out.status.code())
    }
}
/// The way of a window to all chats of a computer: what is open is seen, what is not is
/// only named to a full SSH login, and is opened from there.
#[test]
fn all_open_folders_are_seen_and_another_one_is_opened_by_its_id() {
    let f = Fixture::new("");
    f.chat("proje", "a1", "Kargo takibi");
    f.chat("gizli", "g1", "Gizli iş");
    let mut c = Client::open(&f, "");
    let chats = |c: &mut Client| {
        c.call("chats", "", |v| {
            ok(v);
            v["data"].encode()
        })
    };
    let seen = chats(&mut c);
    assert!(
        seen.contains("Kargo takibi") && !seen.contains("izli"),
        "{seen}"
    );
    // The bridge has no word for the other folders.
    for op in ["folders", "allow"] {
        assert!(c.call(op, "", |v| v["error"].exists()));
    }

    let (line, code) = f.remote(&["folders"]);
    assert_eq!((line.lines().count(), code), (1, Some(0)));
    let v = json::parse(line.as_bytes()).unwrap();
    let row = |v: &Value<'_>| {
        let dir = PathBuf::from(v["dir"].text());
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        (name, v["chats"].number::<u64>(), v["open"].yes())
    };
    let mut rows: Vec<_> = v["folders"].items().iter().map(row).collect();
    rows.sort();
    let of = |name: &str, open| (name.to_owned(), Some(1), open);
    assert_eq!(rows, [of("gizli", false), of("proje", true)]);
    assert!(!chats(&mut c).contains("izli"), "to look opens nothing");

    let folders = v["folders"].items().iter();
    let closed = folders.into_iter().find(|v| !v["open"].yes()).unwrap();
    let (error, code) = f.remote(&["allow", "--id", "0000000000000000"]);
    assert!(error.contains(r#""error":"Klasör listesi"#) && code == Some(1));
    let (line, code) = f.remote(&["allow", "--id", closed["id"].text()]);
    assert!(
        !line.contains(r#""open":false"#) && code == Some(0),
        "{line}"
    );
    // It is there without a new connection.
    assert!(chats(&mut c).contains("Gizli iş"));
    // A key that is good for the bridge only gets this instead of any other command.
    assert_eq!(f.remote(&["stdio"]), (String::new(), Some(0)));
}
/// Pictures go to the agent as pictures, and it finds everything else by its path.
#[test]
fn files_of_the_client_reach_the_agent() {
    let done = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}
{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#;
    let f = Fixture::new(done);
    let mut c = Client::open(&f, "");
    let begin = |v: &Value<'_>| v["data"]["file"].text().to_owned();
    let refused = |v: &Value<'_>| v["error"].exists();
    let bring = |c: &mut Client, name: &str, pieces: &[&str]| {
        // Three bytes to a piece.
        let size = pieces.len() * 3;
        let id = c.call("file", &format!(r#","name":"{name}","size":{size}"#), begin);
        for (n, data) in pieces.iter().enumerate() {
            let rest = format!(r#","file":"{id}","at":{},"data":"{data}""#, n * 3);
            c.call("file", &rest, ok)
        }
        id
    };
    let picture = bring(&mut c, "ekran.png", &["iVBO", "Rw0K", "GgoA"]);
    let plan = bring(&mut c, "../../iş planı.md", &["UGxh", "bjEy"]);
    let mut other = Client::open(&f, "");
    for (n, provider) in ["codex", "claude"].into_iter().enumerate() {
        let new = |v: &Value<'_>| v["data"]["key"].number().unwrap();
        c.key = c.call("new", &format!(r#","provider":"{provider}""#), new);
        let send = format!(r#","revision":0,"text":"Bak","files":["{picture}","{plan}"]"#);
        // An id is worth nothing in another connection.
        other.key = other.call("new", &format!(r#","provider":"{provider}""#), new);
        assert!(other.call("send", &send, refused));
        c.call("send", &send, ok);
        assert_eq!(c.end(), "", "{n}");
    }
    other.call("grant", r#","write":false"#, ok);
    assert!(other.call("file", r#","name":"a","size":1"#, refused));
    let own = f.0.join(".huddlemux/ssh-files");
    let (picture, plan) = (own.join(picture), own.join(plan));
    let plan = plan.join("iş planı.md");
    assert_eq!(fs::read(&plan).unwrap(), b"Plan12");
    let wire = fs::read_to_string(f.0.join("wire")).unwrap();
    let turn = |with: &str| {
        let line = wire.lines().find(|l| l.contains(with)).unwrap();
        json::parse(line.as_bytes()).unwrap().encode()
    };
    let words = format!(r#"Bak\n\nEkteki dosya: @\"{}\""#, plan.display());
    let codex = turn("turn/start");
    let image = format!(r#""path":"{}/ekran.png""#, picture.display());
    assert!(codex.contains(&words) && codex.contains(&image), "{codex}");
    let claude = turn(r#""type":"user""#);
    let image = r#""media_type":"image/png","data":"iVBORw0KGgoA""#;
    assert!(
        claude.contains(&words) && claude.contains(image),
        "{claude}"
    );
}

/// The newest one of a family, or one model for good.
#[test]
fn a_client_picks_a_single_model_of_the_list() {
    let done = r#"{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#;
    let f = Fixture::new(done);
    let mut c = Client::open(&f, "");
    for id in ["opus", "claude-opus-5-6", "claude-opus-5-5"] {
        assert!(c.models.iter().any(|m| m == id), "{id} in {:?}", c.models);
    }
    let new = |v: &Value<'_>| v["data"]["key"].number().unwrap();
    c.key = c.call("new", r#","provider":"claude""#, new);
    let send = |model: &str| format!(r#","revision":0,"text":"dene","model":"{model}""#);
    let unknown = c.call("send", &send("claude-opus-1"), |v| v["error"].exists());
    assert!(unknown);
    c.call("send", &send("claude-opus-5-6"), ok);
    assert_eq!(c.end(), "");
    let argv = fs::read_to_string(f.0.join("argv")).unwrap();
    assert!(argv.contains("claude-opus-5-6"), "{argv}");
}

/// Once with the end of the answer, and only what the program itself has said.
#[test]
fn a_client_hears_what_the_assistant_offers() {
    let done = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}
{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#;
    let f = Fixture::new(done);
    let mut c = Client::open(&f, "");
    let offered = |c: &mut Client| c.poll(|v| v["commands"].encode());
    c.ask("claude", "");
    c.end();
    assert_eq!(
        offered(&mut c),
        r#"[{"name":"review","description":"Bir isteği incele","argumentHint":"[no]"}]"#
    );
    c.ask("codex", "");
    c.end();
    assert_eq!(offered(&mut c), "null");
}

/// Only from a chat of this project, and only when the assistant can do it.
#[test]
fn a_new_chat_begins_with_a_part_of_another_one() {
    let done = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}
{"type":"system","subtype":"init","session_id":"demo"}
{"type":"assistant","session_id":"demo","uuid":"m-1","message":{"content":[{"type":"text","text":"Bitti"}]}}
{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#;
    let f = Fixture::new(done);
    let mut c = Client::open(&f, r#","features":["asks"]"#);
    let mark = |v: &Value<'_>| (v["mark"].encode(), v["cut"].yes());
    let from = r#","provider":"claude","from":"demo","at":"m-1""#;
    let refused = |v: &Value<'_>| v["error"].exists();
    assert!(c.call("fork", from, refused), "nobody has seen that chat");
    c.ask("codex", "");
    c.end();
    assert_eq!(c.poll(mark), (r#""t""#.into(), false));
    // The name counts for the assistant that gave it.
    assert!(c.call("new", from, refused));
    let codex = from.replace("claude", "codex");
    let can = |v: &Value<'_>| v["data"]["can"].encode();
    assert_eq!(
        c.call("fork", &codex, can),
        "false",
        "it has no such request"
    );
    c.ask("claude", "");
    c.end();
    assert_eq!(c.poll(mark), (r#""m-1""#.into(), false));
    assert_eq!(c.call("fork", from, can), "true");
    for wrong in ["--resume", "", "a b"] {
        let wrong = from.replace("m-1", wrong);
        assert!(c.call("fork", &wrong, refused) && c.call("new", &wrong, refused));
    }
    let new = |v: &Value<'_>| v["data"]["key"].number().unwrap();
    c.key = c.call("new", from, new);
    c.call("send", r#","revision":0,"text":"dene""#, ok);
    c.end();
    let argv = fs::read_to_string(f.0.join("argv")).unwrap();
    let last = argv.lines().last().unwrap();
    let flags = r#""--resume", "demo", "--fork-session", "--resume-session-at", "m-1""#;
    assert!(last.contains(flags), "{last}");
    // The old session is gone by now, and the client hears that this was the reason.
    let gone = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"session_id":"new"}"#;
    fs::write(f.0.join("lines"), gone).unwrap();
    c.key = c.call("new", from, new);
    c.call("send", r#","revision":0,"text":"dene""#, ok);
    assert!(huddlemux_core::fork::stuck(&c.end()));
    let told = c.poll(|v| (v["refused"].yes(), v["failure"].text().to_owned()));
    assert_eq!(told, (true, "request_failed".into()));
    c.call("grant", r#","write":false"#, ok);
    assert!(c.call("fork", from, refused));
}

#[test]
fn delivery_ids_prevent_replay_across_ssh_processes() {
    let f = Fixture::new(
        r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#,
    );
    let id = r#","delivery_id":"0123456789abcdef0123456789abcdef""#;
    let mut first = Client::open(&f, "");
    first.ask("codex", id);
    assert_eq!(first.end(), "");
    drop(first);
    let mut second = Client::open(&f, "");
    second.call("receipt", id, |v| {
        assert_eq!(v["data"]["delivery"].text(), "accepted", "{}", v.encode());
        assert_eq!(v["data"]["state"].text(), "done");
    });
    second.key = second.call("new", r#","provider":"codex""#, |v| {
        v["data"]["key"].number().unwrap()
    });
    second.call(
        "send",
        &format!(r#","revision":0,"text":"dene"{id}"#),
        |v| assert!(v["error"].exists()),
    );
    second.call("receipt", r#","delivery_id":"../../../../file""#, |v| {
        assert!(v["error"].exists())
    });
    assert_eq!(
        fs::read_to_string(f.0.join("wire"))
            .unwrap()
            .matches("turn/start")
            .count(),
        1
    );
}

#[test]
fn persistent_run_survives_a_disconnected_ssh_client_and_retains_pending_approval() {
    let f = Fixture::new(LINES);
    let id = r#","delivery_id":"abcdef0123456789abcdef0123456789""#;
    let mut first = Client::open(&f, r#","features":["asks"]"#);
    first.ask("codex", &format!(r#"{id},"persistent":true"#));
    let (token, _) = first.permit();
    drop(first);
    let mut second = Client::open(&f, r#","features":["asks"]"#);
    second.call("runs", "", |v| {
        assert_eq!(v["data"]["runs"].items().len(), 1, "{}", v.encode())
    });
    second.call("grant", r#","write":false"#, ok);
    second.call("runs", r#","history":true"#, |v| {
        assert_eq!(v["data"]["runs"].items()[0]["state"].text(), "running");
    });
    second.call("attach", id, |v| assert!(v["error"].exists()));
    second.call("grant", r#","write":true"#, ok);
    second.key = second.call("attach", id, |v| {
        ok(v);
        assert_eq!(v["data"]["revision"].number(), Some(1u64));
        v["data"]["key"].number().unwrap()
    });
    assert_eq!(token, second.permit().0);
    // One that only found the answer does not stop it by closing writing for itself.
    let mut third = Client::open(&f, r#","features":["asks"]"#);
    third.key = third.call("attach", &format!(r#"{id},"found":true"#), |v| {
        ok(v);
        v["data"]["key"].number().unwrap()
    });
    third.call("grant", r#","write":false"#, ok);
    third.poll(|v| assert!(v["reply"]["active"].yes()));
    third.call("cancel", r#","revision":1"#, |v| {
        assert!(v["error"].exists())
    });
    drop(third);
    assert_eq!(token, second.permit().0);
    second.call("cancel", r#","revision":1"#, ok);
    second.end();
    second.call("receipt", id, |v| {
        assert_eq!(v["data"]["state"].text(), "cancelled", "{}", v.encode())
    });
    second.call("runs", r#","history":true"#, |v| {
        let row = &v["data"]["runs"].items()[0];
        assert_eq!(row["state"].text(), "cancelled");
        assert!(row["at"].number::<i64>().is_some());
    });
}

#[test]
fn a_persistent_agents_log_is_read_independently_by_two_ssh_clients() {
    let f = Fixture::new(
        r#"{"type":"system","subtype":"init","session_id":"terminal","model":"claude-x"}
{"type":"system","subtype":"task_started","session_id":"terminal","task_id":"a1","task_type":"local_agent","description":"Kargo paketi"}
{"type":"control_request","request_id":"1","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"u1","input":{"command":"ls"}}}
?
{"type":"result","subtype":"success","session_id":"terminal","result":"Bitti"}"#,
    );
    let id = r#","delivery_id":"abcdef0123456789abcdef0123456789""#;
    let log = follow::Terminal::new(&f);
    let mut first = Client::open(&f, follow::HELLO);
    first.ask("claude", &format!(r#"{id},"persistent":true"#));
    let (token, _) = first.permit();
    log.asks(follow::CHAT, "dene");
    let path = "terminal/subagents/agent-a1.jsonl";
    log.asks(path, "Kargoya bak");
    let read = |c: &mut Client, first: bool| {
        let rest = format!(r#","revision":1,"agent":1,"first":{first}"#);
        c.call("aide", &rest, |v| {
            ok(v);
            let data = &v["data"];
            assert_eq!(data["agent"]["title"].text(), "Kargo paketi");
            data["entries"]
                .items()
                .iter()
                .map(|e| e["text"].text().to_owned())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(read(&mut first, true), ["Kargoya bak"]);
    for invalid in [
        r#","revision":0,"agent":1"#,
        r#","revision":1,"agent":7"#,
        r#","revision":1,"agent":1,"there":true"#,
    ] {
        first.call("aide", invalid, |v| assert!(v["error"].exists()));
    }
    first.poll(|v| assert_eq!(v["session"].text(), "terminal"));
    let add =
        r#","revision":1,"session":"terminal","change":"add","turn":4,"text":"keep after attach""#;
    let version = first.call("queue", add, |v| {
        ok(v);
        v["data"]["version"].text().to_owned()
    });
    let mut second = Client::open(&f, follow::HELLO);
    second.key = second.call("attach", id, |v| {
        ok(v);
        let queue = &v["data"]["queue"];
        assert_eq!(queue["version"].text(), version);
        assert_eq!(queue["rows"].items()[0]["text"].text(), "keep after attach");
        v["data"]["key"].number().unwrap()
    });
    second.call("aide", r#","revision":1,"first":false,"agent":7"#, |v| {
        assert!(v["error"].exists());
    });
    second.call("aide", r#","revision":1,"first":false,"agent":1"#, |v| {
        ok(v);
        assert!(v["data"]["anew"].yes());
    });
    assert_eq!(read(&mut second, true), ["Kargoya bak"]);
    log.says(path, "end_turn", "Kargo tamam");
    for c in [&mut first, &mut second] {
        assert_eq!(read(c, false), ["Kargo tamam"]);
        assert!(read(c, false).is_empty());
    }
    assert!(second.answer(&token, r#""allow":false"#));
    second.end();
}

#[test]
fn the_time_of_old_chats_is_only_changed_with_write_access() {
    let f = Fixture::new("");
    let mut c = Client::open(&f, "");
    let set = r#","action":"set","change":{"archive":true},"sure":true,"keep":[]"#;
    c.call("grant", r#","write":false"#, ok);
    c.call("storage-v1", r#","action":"state","keep":[]"#, ok);
    c.call("storage-v1", set, |v| {
        assert!(
            v["error"].text().starts_with("Salt okunur"),
            "{}",
            v["error"].text()
        )
    });
    c.call("grant", r#","write":true"#, ok);
    c.call("storage-v1", set, ok);
}
#[test]
fn a_request_number_is_never_used_as_a_decision_id() {
    let f = Fixture::new("");
    let mut c = Client::open(&f, "");
    let id = c.call(
        "decisions",
        r#","action":"add","text":"decide on a unique item""#,
        |v| {
            let raw = v["data"].encode();
            let parsed = json::parse(raw.as_bytes()).unwrap();
            huddlemux_core::profile::DecisionLog::decode(&parsed).items[0].id
        },
    );
    c.call("decisions", r#","action":"remove""#, |v| {
        assert!(v["error"].exists())
    });
    c.call(
        "decisions",
        &format!(r#","action":"remove","item_id":{id}"#),
        ok,
    );
}

#[test]
fn profile_approvals_match_the_reviewed_contents_and_require_write_access() {
    let f = Fixture::new("");
    let dir = f.0.join("proje");
    let path = dir.join("huddlemux.toml");
    fs::write(
        &path,
        "allow = [\"cargo check\"]\n[hooks]\non_checkpoint = \"echo safe\"\n",
    )
    .unwrap();
    let p = huddlemux_core::profile::ProjectProfile::load(&dir);
    let grant = format!(r#","expected":{},"approve":true"#, quote(&p.encode()));
    let mut c = Client::open(&f, "");
    c.call(
        "history-v1",
        r#","action":"configure","enabled":true,"days":1,"limit":250,"confirmed":true"#,
        |v| assert!(v["error"].exists()),
    );
    c.call(
        "history-v1",
        r#","action":"recording","enabled":true"#,
        |v| {
            assert!(v["data"]["enabled"].yes());
            assert_eq!(v["data"]["days"].number::<u16>(), Some(14));
            assert_eq!(v["data"]["limit"].number::<u64>(), Some(1024));
        },
    );
    c.call("profile-rules", &grant, ok);
    fs::write(&path, "[hooks]\non_checkpoint = \"echo changed\"\n").unwrap();
    c.call("profile-rules", &grant, |v| assert!(v["error"].exists()));
    c.call(
        "profile-hook",
        &format!(r#"{grant},"command":"echo safe""#),
        |v| assert!(v["error"].exists()),
    );
    c.call("grant", r#","write":false"#, ok);
    c.call(
        "history-v1",
        r#","action":"configure","enabled":true,"days":14,"limit":1024"#,
        |v| assert!(v["error"].exists()),
    );
    c.call("profile-rules", r#","approve":false"#, |v| {
        assert!(v["error"].exists())
    });
}

/// The window has shown the failure, and the message stands in its chat from now on.
#[test]
fn a_queued_message_that_failed_before_an_answer_leaves_the_queue_when_the_window_says_so() {
    let f = Fixture::new("!");
    let log = follow::Terminal::new(&f);
    log.asks(follow::CHAT, "prior");
    log.says(follow::CHAT, "end_turn", "prior response");
    let mut client = Client::open(&f, follow::HELLO);
    client.finds();
    let mut version = String::new();
    for text in ["first", "second"] {
        let add = format!(
            r#","revision":0,"session":"terminal","change":"add","turn":4,"text":"{text}","version":"{version}""#
        );
        version = client.call("queue", &add, |v| {
            ok(v);
            v["data"]["version"].text().to_owned()
        });
    }
    let run = format!(
        r#","revision":0,"session":"terminal","entry":1,"text":"first","version":"{version}","delivery_id":"0123456789abcdef0123456789abcdef""#
    );
    let claimed = client.call("send", &run, |v| {
        ok(v);
        v["data"]["queue"]["version"].text().to_owned()
    });
    let start = Instant::now();
    while client.poll(|v| v["reply"]["active"].yes()) {
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    }
    assert!(!client.poll(|v| v["failure"].text().is_empty()));
    // With the version of the send, as nothing has been read since.
    let done = format!(
        r#","revision":1,"session":"terminal","version":"{claimed}","change":"processed","entry":1,"turn":5,"text":"""#
    );
    client.call("queue", &done, |v| {
        ok(v);
        let queue = &v["data"];
        assert!(queue["paused"].yes() && queue["uncertain"].number() == Some(0u64));
        let rows = queue["rows"].items();
        assert_eq!((rows.len(), rows[0]["text"].text()), (1, "second"));
    });
}
#[test]
fn a_claim_survives_ssh_loss_until_the_agent_accepts_it() {
    let text = r#"{"type":"stream_event","session_id":"terminal","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"partial"}}}"#;
    // With a long chat it can think for a minute before it says a word.
    let thought = r#"{"type":"stream_event","session_id":"terminal","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}}"#;
    for (accepted, reply) in [(false, ""), (true, text), (true, thought)] {
        let f = Fixture::new(&format!(
            r#"{reply}
{{"type":"control_request","request_id":"1","request":{{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"u1","input":{{"command":"ls"}}}}}}
?"#
        ));
        let log = follow::Terminal::new(&f);
        log.asks(follow::CHAT, "prior");
        log.says(follow::CHAT, "end_turn", "prior response");
        let mut first = Client::open(&f, follow::HELLO);
        first.finds();
        let add =
            r#","revision":0,"session":"terminal","change":"add","turn":4,"text":"keep this""#;
        let version = first.call("queue", add, |v| {
            ok(v);
            v["data"]["version"].text().to_owned()
        });
        let request = |version: &str| {
            format!(
                r#","revision":0,"session":"terminal","entry":1,"text":"keep this","version":"{version}""#
            )
        };
        let run = format!(
            r#"{},"delivery_id":"0123456789abcdef0123456789abcdef""#,
            request(&version)
        );
        let next = first.call("send", &run, |v| {
            ok(v);
            let queue = &v["data"]["queue"];
            assert!(queue["rows"].items().is_empty());
            queue["version"].text().to_owned()
        });
        first.permit();
        drop(first);
        let mut second = Client::open(&f, follow::HELLO);
        second.finds();
        let read = r#","revision":0,"before":"""#;
        second.call("read", read, |v| {
            ok(v);
            let queue = &v["data"]["queue"];
            assert_eq!(queue["version"].text(), next);
            if accepted {
                assert!(queue["rows"].items().is_empty(), "{}", queue.encode());
                assert_eq!(queue["accepted"].items()[0].number(), Some(1u64));
                assert_eq!(
                    queue["accepted_deliveries"]["1"].text(),
                    "0123456789abcdef0123456789abcdef"
                );
            } else {
                assert!(queue["paused"].yes(), "{}", queue.encode());
                assert_eq!(queue["uncertain"].number(), Some(1u64));
                assert_eq!(queue["rows"].items()[0]["text"].text(), "keep this");
            }
        });
        // Neither an old CAS version nor a fresh delivery ID can replay it.
        for version in [&version, &next] {
            second.call("send", &request(version), |v| assert!(v["error"].exists()));
        }
        if !accepted {
            for (change, entry) in [("resume", 0), ("remove", 1), ("edit", 1), ("retry", 2)] {
                second.call("queue", &format!(
                    r#","revision":0,"session":"terminal","version":"{next}","change":"{change}","entry":{entry}"#
                ), |v| assert!(v["error"].exists()));
            }
            second.call(
                "queue",
                &format!(
                    r#","revision":0,"session":"terminal","version":"{next}","change":"retry","entry":1"#
                ),
                |v| {
                    ok(v);
                    assert!(!v["data"]["paused"].yes());
                    assert_eq!(v["data"]["rows"].items().len(), 1);
                },
            );
        }
        assert_eq!(
            fs::read_to_string(f.0.join("wire"))
                .unwrap()
                .matches("keep this")
                .count(),
            1
        );
    }
}

#[test]
fn a_second_window_cannot_send_a_queued_message_without_its_files() {
    let f = Fixture::new("");
    let log = follow::Terminal::new(&f);
    log.asks(follow::CHAT, "prior");
    log.says(follow::CHAT, "end_turn", "prior response");
    let mut a = Client::open(&f, follow::HELLO);
    a.finds();
    let version = a.call("queue", r#","revision":0,"session":"terminal","change":"add","turn":4,"text":"look","expected_files":1"#, |v| {
        ok(v);
        v["data"]["version"].text().to_owned()
    });
    drop(a);
    let mut b = Client::open(&f, follow::HELLO);
    b.finds();
    b.call("queue", r#","revision":0,"change":"snapshot""#, |v| {
        ok(v);
        assert_eq!(
            v["data"]["rows"].items()[0]["expected_files"].number::<u64>(),
            Some(1)
        );
    });
    let row = format!(
        r#","revision":0,"session":"terminal","entry":1,"version":"{version}","text":"look""#
    );
    b.call("send", &row, |v| assert!(v["error"].exists()));
    b.call("queue", &format!(r#"{row},"change":"edit""#), |v| {
        assert!(v["error"].exists())
    });
    let edited = b.call(
        "queue",
        &format!(r#"{row},"change":"edit","expected_files":1,"file_revision":123"#),
        |v| {
            ok(v);
            assert_eq!(
                v["data"]["rows"].items()[0]["file_revision"].number::<u64>(),
                Some(123)
            );
            v["data"]["version"].text().to_owned()
        },
    );
    assert_ne!(version, edited);
    let row = row.replace(&version, &edited);
    b.call(
        "queue",
        &format!(r#"{row},"change":"edit","expected_files":0"#),
        |v| {
            ok(v);
            assert_eq!(
                v["data"]["rows"].items()[0]["expected_files"].number::<u64>(),
                Some(0)
            );
        },
    );
}

#[test]
fn an_edited_message_leaves_the_queue_running_or_paused_as_it_was() {
    let f = Fixture::new("");
    let log = follow::Terminal::new(&f);
    log.asks(follow::CHAT, "prior");
    log.says(follow::CHAT, "end_turn", "prior response");
    let mut c = Client::open(&f, follow::HELLO);
    c.finds();
    let mut change = |version: &str, fields: &str, paused: bool| {
        let request =
            format!(r#","revision":0,"session":"terminal","version":"{version}",{fields}"#);
        c.call("queue", &request, |v| {
            ok(v);
            assert_eq!(v["data"]["paused"].yes(), paused, "{fields}");
            v["data"]["version"].text().to_owned()
        })
    };
    let edit = r#""change":"edit","entry":1,"text":"better""#;
    let version = change("", r#""change":"add","turn":4,"text":"draft""#, false);
    let version = change(&version, edit, false);
    let version = change(&version, r#""change":"pause""#, true);
    change(&version, edit, true);
}

#[test]
fn a_queued_direction_is_claimed_before_delivery_and_reconciles_without_a_client_remove() {
    let f = Fixture::new("");
    let program = f.0.join("bin/claude");
    fs::remove_file(&program).unwrap();
    symlink(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mode_peer.py"),
        program,
    )
    .unwrap();
    fs::write(f.0.join("play"),r#"{"scenes":[[
        {"type":"command_lifecycle","command_uuid":"$message","state":"started","session_id":"$session"},
        {"init":{"model":"claude-x"}},
        {"wait":"user"},
        {"type":"command_lifecycle","command_uuid":"$steer","state":"started","session_id":"$session"},
        {"type":"result","subtype":"success","session_id":"$session","result":"done","user_message_uuids":["$message","$steer"]}
    ]]}"#).unwrap();
    let log = follow::Terminal::new(&f);
    log.asks(follow::CHAT, "prior");
    log.says(follow::CHAT, "end_turn", "prior response");
    let mut first = Client::open(&f, follow::HELLO);
    first.finds();
    let add = r#","revision":0,"session":"terminal","change":"add","turn":4"#;
    let old = first.call("queue", &format!(r#"{add},"text":"later""#), |v| {
        ok(v);
        v["data"]["version"].text().to_owned()
    });
    let current = first.call(
        "queue",
        &format!(r#"{add},"version":"{old}","text":"steer me""#),
        |v| {
            ok(v);
            v["data"]["version"].text().to_owned()
        },
    );
    first.call("send",r#","revision":0,"text":"start","delivery_id":"abcdabcdabcdabcdabcdabcdabcdabcd","persistent":true"#,ok);
    let start = Instant::now();
    while !first.poll(|v| v["steering"].text() == "ready") {
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(20));
    }
    let steer = |version: &str, turn: u64, id: char| {
        format!(
            r#","revision":1,"session":"terminal","turn":{turn},"entry":2,"serial":0,"delivery_id":"{}","version":"{version}","text":"steer me""#,
            id.to_string().repeat(32)
        )
    };
    for request in [steer(&old, 4, 'a'), steer(&current, 3, 'b')] {
        first.call("queue-steer-v1", &request, |v| assert!(v["error"].exists()));
    }
    let next = first.call("queue-steer-v1", &steer(&current, 4, 'c'), |v| {
        ok(v);
        assert_eq!(v["data"]["queue_from"].text(), current);
        v["data"]["queue_version"].text().to_owned()
    });
    drop(first);
    let mut second = Client::open(&f, follow::HELLO);
    second.finds();
    let start = Instant::now();
    loop {
        let pending = second.call("queue", r#","revision":0,"change":"snapshot""#, |v| {
            ok(v);
            let q = &v["data"];
            assert_eq!(q["version"].text(), next);
            if !q["claimed"].text().is_empty() {
                assert!(q["paused"].yes());
                return true;
            }
            assert_eq!(q["rows"].items().len(), 1, "{}", q.encode());
            assert_eq!(q["rows"].items()[0]["text"].text(), "later");
            assert_eq!(q["accepted_deliveries"]["2"].text(), "c".repeat(32));
            false
        });
        if !pending {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        fs::read_to_string(f.0.join("wire"))
            .unwrap()
            .matches("steer me")
            .count(),
        1
    );
}

/// What a window sees that wants a message in the answer before anybody has read the one that
/// began it. It waits and asks again, so this is a promise.
#[test]
fn a_direction_is_refused_until_the_message_that_began_the_turn_was_read() {
    let f = Fixture::new("");
    let program = f.0.join("bin/claude");
    fs::remove_file(&program).unwrap();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mode_peer.py");
    symlink(peer, program).unwrap();
    let play = r#"{"scenes":[[
        {"type":"command_lifecycle","command_uuid":"$message","state":"started","session_id":"$session"},
        {"init":{"model":"claude-x"}},
        {"until":"go"},
        {"type":"stream_event","session_id":"$session","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}},
        {"wait":"user"},
        {"type":"command_lifecycle","command_uuid":"$steer","state":"started","session_id":"$session"},
        {"type":"result","subtype":"success","session_id":"$session","result":"done","user_message_uuids":["$message","$steer"]}
    ]]}"#;
    fs::write(f.0.join("play"), play).unwrap();
    let log = follow::Terminal::new(&f);
    log.asks(follow::CHAT, "prior");
    log.says(follow::CHAT, "end_turn", "prior response");
    let mut c = Client::open(&f, follow::HELLO);
    c.finds();
    let mut version = String::new();
    for text in ["first", "second"] {
        let add = format!(
            r#","revision":0,"session":"terminal","change":"add","turn":4,"text":"{text}","version":"{version}""#
        );
        version = c.call("queue", &add, |v| {
            ok(v);
            v["data"]["version"].text().to_owned()
        });
    }
    let run = format!(
        r#","revision":0,"session":"terminal","entry":1,"text":"first","version":"{version}","persistent":true,"delivery_id":"{}""#,
        "a".repeat(32)
    );
    let version = c.call("send", &run, |v| {
        ok(v);
        v["data"]["queue"]["version"].text().to_owned()
    });
    let start = Instant::now();
    while !c.poll(|v| v["steering"].text() == "ready") {
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20));
    }
    // The first message is reserved, and the queue behind it can be paused and go on.
    let mut version = version;
    for (change, goes) in [("pause", false), ("resume", true)] {
        let ask = format!(
            r#","revision":1,"session":"terminal","entry":0,"version":"{version}","change":"{change}""#
        );
        version = c.call("queue", &ask, |v| {
            ok(v);
            let q = &v["data"];
            assert_eq!((q["resume"].yes(), q["paused"].yes()), (goes, !goes));
            assert_eq!(q["claimed"].text(), "a".repeat(32));
            q["version"].text().to_owned()
        });
    }
    let steer = |id: char| {
        format!(
            r#","revision":1,"session":"terminal","turn":4,"entry":2,"serial":0,"delivery_id":"{}","version":"{version}","text":"second""#,
            id.to_string().repeat(32)
        )
    };
    c.call("queue-steer-v1", &steer('b'), |v| {
        assert!(
            v["error"].text().starts_with("Uzak sıra değişti"),
            "{}",
            v.encode()
        )
    });
    let look = r#","revision":1,"change":"snapshot""#;
    c.call("queue", look, |v| {
        ok(v);
        let q = &v["data"];
        // The version is still the one that was sent, so only the claim is in the way.
        assert_eq!(q["version"].text(), version);
        assert_eq!(q["claimed"].text(), "a".repeat(32));
        assert!(q["resume"].yes() && !q["steering"].yes());
        let rows: Vec<_> = q["rows"].items().iter().map(|r| r["text"].text()).collect();
        assert_eq!(rows, ["first", "second"]);
    });
    fs::write(f.0.join("go"), "").unwrap();
    let start = Instant::now();
    while c.call("queue", look, |v| !v["data"]["claimed"].text().is_empty()) {
        assert!(
            start.elapsed() < LIMIT,
            "a thought is a sign that it was read"
        );
        thread::sleep(Duration::from_millis(20));
    }
    // The same version still counts: nothing was changed by somebody else.
    c.call("queue-steer-v1", &steer('c'), |v| {
        ok(v);
        assert_eq!(v["data"]["queue_from"].text(), version);
    });
}

#[test]
fn snapshot_range_survives_ssh_restart_and_requires_write_access() {
    let lines = r#"{"method":"item/started","params":{"threadId":"demo","turnId":"t","item":{"type":"commandExecution","id":"c","command":"ls","status":"inProgress"}}}
{"method":"item/commandExecution/requestApproval","id":1,"params":{"threadId":"demo","turnId":"t","itemId":"c","command":"ls"}}
?
{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#;
    let f = Fixture::new(lines);
    assert!(
        f.command("git")
            .args(["init", "--quiet", "--template="])
            .status()
            .unwrap()
            .success()
    );
    let path = f.0.join("proje/example.txt");
    for text in ["before\n", "after\n"] {
        let mut c = Client::open(&f, r#","features":["asks"]"#);
        c.call("history-v1", r#","action":"recording","enabled":true"#, ok);
        c.ask("codex", "");
        let (token, _) = c.permit();
        fs::write(&path, text).unwrap();
        assert!(c.answer(&token, r#""allow":true"#));
        c.end();
    }
    fs::write(&path, "unsaved\n").unwrap();
    let mut c = Client::open(&f, "");
    let args = c.call("history-v1", r#","action":"status""#, |v| {
        ok(v);
        let points = v["data"]["points"].items();
        assert_eq!(points.len(), 2, "{}", v.encode());
        format!(
            r#","action":"compare","item_id":{},"other":{},"name":"example.txt""#,
            quote(points[0]["id"].text()),
            quote(points[1]["id"].text())
        )
    });
    c.call("history-v1", &args, |v| {
        ok(v);
        let review = &v["data"]["review"];
        assert_eq!(review["total"].number::<usize>(), Some(1));
        let diff = review["patch"].text();
        assert!(
            diff.contains("-before") && diff.contains("+after") && !diff.contains("unsaved"),
            "{diff}"
        );
    });
    assert_eq!(fs::read_to_string(path).unwrap(), "unsaved\n");
    c.call("grant", r#","write":false"#, ok);
    c.call("history-v1", &args, |v| assert!(v["error"].exists()));
}
