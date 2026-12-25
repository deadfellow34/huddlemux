use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

/// A program that writes down every question.
fn program(name: &str, answers: &str) -> (PathBuf, crate::discovery::LaunchSpec) {
    let dir = std::env::temp_dir().join(format!("ortak-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let exe = dir.join("agy");
    write(&exe, answers);
    let spec = crate::discovery::LaunchSpec::given(&exe);
    (dir, spec)
}
fn write(exe: &Path, answers: &str) {
    let text = format!("#!/bin/sh\necho \"$1\" >> asked\n{answers}\n");
    fs::write(exe, text).unwrap();
    fs::set_permissions(exe, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn a_program_is_asked_once_for_what_only_changes_with_it() {
    let (dir, spec) = program("once", "echo 1.5.22");
    let ask = |arg| remembered(&spec, &dir, &[arg]).unwrap();
    assert_eq!((ask("a").trim(), ask("a").trim()), ("1.5.22", "1.5.22"));
    ask("b");
    write(&spec.exe, "echo 1.10.0");
    assert_eq!((ask("a").trim(), ask("a").trim()), ("1.10.0", "1.10.0"));
    write(&spec.exe, "echo kötü; exit 3");
    assert!(remembered(&spec, &dir, &["a"]).is_err());
    assert!(remembered(&spec, &dir, &["a"]).is_err());
    let asked = fs::read_to_string(dir.join("asked")).unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(asked, "a\nb\na\na\na\n")
}
#[test]
fn an_answer_counts_although_another_process_holds_its_pipe() {
    let (dir, spec) = program("held", "echo tam; echo uyarı >&2; sleep 3 & exit 0");
    let start = Instant::now();
    let all = run_probe(&spec, &dir, &["x"], false).unwrap();
    let only = run_probe(&spec, &dir, &["x"], true).unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert_eq!((all.trim(), only.trim()), ("tam uyarı", "tam"));
    assert!(start.elapsed() < Duration::from_secs(3))
}

fn client(dir: &Path, spec: &crate::discovery::LaunchSpec) -> Client {
    let mut cmd = std::process::Command::new(&spec.exe);
    cmd.current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    Client {
        pipe: Pipe::from_child(cmd.spawn().unwrap()).unwrap(),
        profile: Profile::Antigravity,
        dir: dir.to_owned(),
        base: dir.to_owned(),
        remote: "s".into(),
        title: String::new(),
        guard: None,
        caps: Capabilities::default(),
        settings: Settings::default(),
        version: String::new(),
        next: 0,
        tools: HashMap::new(),
        live: Default::default(),
        pending: HashMap::new(),
        seen: HashSet::new(),
        pieces: Default::default(),
        usage: None,
        base_stats: None,
        turn_log_offset: 0,
        last_peek: None,
        steered: None,
        closed: false,
        free: false,
        picked: None,
        words: None,
    }
}
const DONE: &str = r#"echo '{"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}'"#;
/// How a turn ends with an agent that does this after it got the message.
fn turn(name: &str, does: &str) -> Result<()> {
    let (dir, spec) = program(name, "");
    write(&spec.exe, &format!("read a\n{does}\n{DONE}\nread b"));
    let mut c = client(&dir, &spec);
    let limits = (Duration::from_secs(1), Duration::from_secs(4));
    crate::patience::SHORT.set(Some(limits));
    let end = c.rpc(
        "session/prompt",
        "{}",
        &mut crate::subscription::window::Window::new(),
    );
    crate::patience::SHORT.set(None);
    drop(c);
    fs::remove_dir_all(dir).unwrap();
    end.map(|_| ())
}
fn told(update: &str) -> String {
    format!(
        r#"echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{update}}}}}'"#
    )
}
#[test]
fn only_the_silence_of_an_agent_ends_its_turn() {
    let word =
        told(r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"a"}}"#);
    let talks = format!("for i in 1 2 3 4 5 6; do {word}; sleep 0.3; done");
    assert_eq!(turn("talks", &talks), Ok(()));
    let step = r#"{"sessionUpdate":"tool_call","toolCallId":"t","title":"py","kind":"execute","status":"in_progress"}"#;
    assert_eq!(turn("works", &format!("{}\nsleep 2", told(step))), Ok(()));
    let silent = Err(crate::patience::SILENT.into());
    assert_eq!(turn("silent", "sleep 2"), silent);
    assert_eq!(turn("dies", "exit 3"), Err(EOF.into()))
}

/// What the agent hears when it asks for a step of a chat with this mode.
fn heard(name: &str, mode: Mode, options: &str) -> (String, usize) {
    let (dir, spec) = program(name, "");
    let asks = format!(
        r#"echo '{{"jsonrpc":"2.0","id":"p","method":"session/request_permission","params":{{"sessionId":"s","toolCall":{{"toolCallId":"t","title":"make","kind":"execute","rawInput":{{"command":"make"}}}},"options":[{options}]}}}}'"#
    );
    write(
        &spec.exe,
        &format!("read a\n{asks}\nread b\necho \"$b\" > heard\n{DONE}\nread c"),
    );
    let mut c = client(&dir, &spec);
    let mut window = crate::subscription::window::Window::new();
    c.rule(mode);
    let limits = (Duration::from_millis(1500), Duration::from_millis(1500));
    crate::patience::SHORT.set(Some(limits));
    let _ = c.rpc("session/prompt", "{}", &mut window);
    crate::patience::SHORT.set(None);
    let open = c.pending.len();
    drop(c);
    let heard = fs::read_to_string(dir.join("heard")).unwrap_or_default();
    fs::remove_dir_all(dir).unwrap();
    (heard, open)
}
#[test]
fn with_full_access_an_agent_hears_yes_at_once() {
    const ONCE: &str = r#"{"optionId":"y1","name":"Allow","kind":"allow_once"}"#;
    const ALWAYS: &str = r#"{"optionId":"y2","name":"Always","kind":"allow_always"}"#;
    const NO: &str = r#"{"optionId":"n","name":"No","kind":"reject_once"}"#;
    let all = format!("{ONCE},{ALWAYS},{NO}");
    assert!(
        heard("free", Mode::Full, &all)
            .0
            .contains(r#""optionId":"y1""#)
    );
    let lasting = format!("{ALWAYS},{NO}");
    let (words, _) = heard("lasting", Mode::Full, &lasting);
    assert!(words.contains(r#""optionId":"y2""#), "{words}");
    // Without it the user is asked, and so it is when there is no plain yes.
    let (words, _) = heard("asks", Mode::Provider, &all);
    assert!(!words.contains(r#""y1""#) && !words.contains(r#""y2""#));
    assert!(!heard("no-yes", Mode::Full, NO).0.contains(r#""y"#));
}
