//! How much a chat keeps in mind, as a window elsewhere picks it.
use super::*;
use std::os::unix::fs::PermissionsExt;

const DONE: &str = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}
{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#;
/// What Codex has written about its models on the computer with the assistants.
const MODELS: &str = r#"{"models":[{"slug":"gpt-6.3-astra","visibility":"list","context_window":272000,"max_context_window":872000,"effective_context_window_percent":95,"supported_reasoning_levels":[{"effort":"low"}]}]}"#;

/// Both assistants write down the size that they are started with.
fn host() -> Fixture {
    let f = Fixture::new(DONE);
    fs::create_dir(f.0.join(".codex")).unwrap();
    fs::write(f.0.join(".codex/models_cache.json"), MODELS).unwrap();
    fs::write(
        f.0.join(".codex/config.toml"),
        "model = \"gpt-6.3-astra\"\n",
    )
    .unwrap();
    let bin = f.0.join("bin/claude");
    fs::create_dir(f.0.join("peer")).unwrap();
    fs::rename(&bin, f.0.join("peer/claude")).unwrap();
    let script = r#"#!/bin/sh
echo "${CLAUDE_CODE_AUTO_COMPACT_WINDOW:-none}" >> "$HOME/windows"
exec "$HOME/peer/claude" "$@"
"#;
    fs::write(&bin, script).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    f
}
fn lines(f: &Fixture, name: &str) -> Vec<String> {
    let text = fs::read_to_string(f.0.join(name)).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

#[test]
fn a_window_learns_what_the_models_of_the_other_computer_can() {
    let f = host();
    let program = env!("CARGO_BIN_EXE_huddlemux");
    let allowed = f.command(program).args(["remote", "allow"]).output();
    assert!(allowed.unwrap().status.success());
    let mut host = f.command(program);
    let host = host.args(["remote", "stdio"]);
    let mut host = host
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let hello = r#"{"v":1,"id":1,"op":"hello","server":"","project":"","key":0}"#;
    // Without more to read it ends by itself.
    writeln!(host.stdin.take().unwrap(), "{hello}").unwrap();
    let out = host.wait_with_output().unwrap().stdout;
    let line = out.split(|b| *b == b'\n').next().unwrap();
    let v = json::parse(line).unwrap();
    let data = &v["data"];
    let features = data["features"].items();
    for word in ["context-size-v1", "context_window"] {
        assert!(features.iter().any(|f| f.text() == word), "{word}");
    }
    let of = |bin: &str| {
        let mut all = data["providers"].items().iter();
        all.find(|p| p["bin"].text() == bin).unwrap()
    };
    assert_eq!(of("codex")["size"].encode(), "[32000,258400,828400,95]");
    let model = &of("codex")["models"].items()[0];
    assert_eq!(model["size"].encode(), "[32000,258400,828400,95]");
    assert_eq!(of("claude")["size"].encode(), "[100000,400000,1000000,100]");
    assert!(!of("agy")["size"].exists());
}

#[test]
fn an_exact_size_reaches_the_assistant_and_stays_with_the_chat() {
    let f = host();
    let mut client = Client::open(&f, "");
    for bad in [r#""800k""#, r#""12""#, r#""-1""#, "true"] {
        client.key = client.call("new", r#","provider":"codex""#, |v| {
            v["data"]["key"].number().unwrap()
        });
        let data = format!(r#","revision":0,"text":"dene","context_size":{bad}"#);
        client.call("send", &data, |v| assert!(v["error"].exists(), "{bad}"));
    }
    client.ask("codex", r#","context_size":"800000""#);
    assert_eq!(client.end(), "");
    let argv = lines(&f, "argv").join("\n");
    assert_eq!(
        argv.matches("model_context_window=842106").count(),
        1,
        "{argv}"
    );
    // More than the model has is cut down to what it has.
    client.ask("codex", r#","context_size":"5000000""#);
    assert_eq!(client.end(), "");
    let argv = lines(&f, "argv").join("\n");
    assert_eq!(
        argv.matches("model_context_window=872000").count(),
        1,
        "{argv}"
    );
    client.ask("claude", r#","context_size":"600000""#);
    assert_eq!(client.end(), "");
    // A second message of a window that says nothing about it.
    client.call("send", r#","revision":1,"text":"devam""#, ok);
    client.call("read", r#","revision":2,"before":"""#, |v| {
        assert_eq!(v["data"]["context_size"].text(), "600000")
    });
    let start = Instant::now();
    let done = r#","revision":2,"offset":0"#;
    while client.call("poll", done, |v| v["data"]["reply"]["active"].yes()) {
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    }
    assert!(lines(&f, "windows").iter().all(|w| w == "600000"));
    // By itself again, and that is kept as well.
    client.call(
        "send",
        r#","revision":2,"text":"yine","context_size":"auto""#,
        ok,
    );
    let start = Instant::now();
    while lines(&f, "windows").last().is_none_or(|w| w != "none") {
        assert!(start.elapsed() < LIMIT, "{:?}", lines(&f, "windows"));
        thread::sleep(Duration::from_millis(20))
    }
    client.call("read", r#","revision":3,"before":"""#, |v| {
        assert_eq!(v["data"]["context_size"].text(), "auto")
    });
}

#[test]
fn an_older_window_goes_on_with_its_six_sizes() {
    let f = host();
    let mut client = Client::open(&f, "");
    client.ask("codex", r#","context_window":512000"#);
    assert_eq!(client.end(), "");
    client.ask("claude", "");
    assert_eq!(client.end(), "");
    let argv = lines(&f, "argv").join("\n");
    assert_eq!(
        argv.matches("model_context_window=512000").count(),
        1,
        "{argv}"
    );
    assert_eq!(argv.matches("model_context_window").count(), 1, "{argv}");
    assert_eq!(lines(&f, "windows"), ["none"]);
}
