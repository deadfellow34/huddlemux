use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

mod asked;
mod left;
mod own;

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
    let (dir, spec) = program("held", "echo tam; echo uyarı >&2; sleep 30 & exit 0");
    let start = Instant::now();
    let all = run_probe(&spec, &dir, &["x"], false).unwrap();
    let only = run_probe(&spec, &dir, &["x"], true).unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert_eq!((all.trim(), only.trim()), ("tam uyarı", "tam"));
    assert!(start.elapsed() < Duration::from_secs(20))
}

fn client(name: &str, script: &str) -> (PathBuf, Client) {
    let (dir, spec) = program(name, &format!("echo ready\n{script}"));
    let mut cmd = std::process::Command::new(&spec.exe);
    cmd.current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let pipe = Pipe::from_child(cmd.spawn().unwrap()).unwrap();
    // Time the agent after startup. On a busy build machine, spawning a new
    // executable can itself take longer than the simulated silence limit.
    let ready = pipe
        .lines
        .recv_timeout(Duration::from_secs(15))
        .unwrap()
        .unwrap();
    assert_eq!(ready, b"ready\n");
    let client = Client {
        pipe,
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
        order: Default::default(),
        live: Default::default(),
        pending: HashMap::new(),
        seen: HashSet::new(),
        pieces: Default::default(),
        usage: None,
        base_stats: None,
        ledger: Default::default(),
        last_peek: None,
        steered: None,
        closed: false,
        free: false,
        down: false,
        picked: None,
        words: None,
        own: Default::default(),
    };
    (dir, client)
}
#[test]
fn a_long_turn_shows_its_last_steps_and_the_true_lines() {
    let (dir, mut agent) = client("many-steps", "read end");
    let mut out = crate::subscription::window::Window::new();
    let mut step = |agent: &mut Client, n: usize, rest: &str| {
        let v = format!(r#"{{"toolCallId":"t{n}","title":"Adım {n}"{rest}}}"#);
        agent.tool(&json::parse(v.as_bytes()).unwrap(), &mut out)
    };
    step(&mut agent, 0, "");
    for n in 1..300 {
        step(&mut agent, n, r#","status":"completed""#)
    }
    assert!(agent.tools.len() <= STEPS && agent.order.len() == agent.tools.len());
    assert!(agent.tools.contains_key("t0"), "it still runs");
    assert!(agent.tools.contains_key("t299"));

    let lines: String = (1..=50).map(|n| format!("satır {n};\n")).collect();
    fs::write(dir.join("a.rs"), &lines).unwrap();
    let edit =
        r#","content":[{"type":"diff","path":"a.rs","oldText":"satır 40;\n","newText":"kırk;\n"}]"#;
    step(&mut agent, 300, edit);
    assert!(agent.tools["t300"].patch.contains("@@ -40,1 +40,1 @@"));
    // The same after it was written, and a passage that stands there twice.
    fs::write(dir.join("a.rs"), lines.replace("satır 40;", "kırk;")).unwrap();
    step(&mut agent, 301, edit);
    assert!(agent.tools["t301"].patch.contains("@@ -40,1 +40,1 @@"));
    fs::write(dir.join("a.rs"), lines.clone() + &lines).unwrap();
    step(&mut agent, 302, edit);
    assert!(agent.tools["t302"].patch.contains("@@ -1,1 +1,1 @@"));
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn idle_release_needs_a_way_back_and_no_unsent_instructions() {
    let (dir, mut agent) = client("idle-release", "read end");
    assert!(!agent.can_resume_after_idle());
    agent.caps.resume = true;
    assert!(agent.can_resume_after_idle());
    agent.words = Some("Use the project conventions".into());
    assert!(!agent.can_resume_after_idle());
    agent.caps.resume = false;
    agent.caps.load = true;
    assert!(!agent.can_resume_after_idle());
    agent.words = None;
    assert!(agent.can_resume_after_idle());
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn saving_a_resumed_session_does_not_charge_a_replayed_usage_event() {
    let (dir, mut agent) = client("usage-on-resume", "read end");
    let mut out = crate::subscription::window::Window::new();
    let usage = Tokens {
        input: 10,
        total: 10,
        ..Default::default()
    };
    agent.apply_live_usage(usage, &mut out);
    agent.save(&mut out).unwrap();
    assert_eq!(out.state().stats.tokens.total, 0);
    agent.base_stats = Some(out.state().stats);
    agent.apply_live_usage(usage, &mut out);
    agent.save(&mut out).unwrap();
    agent.save(&mut out).unwrap();
    assert_eq!(out.state().stats.tokens.total, 10);
    assert_eq!(registry::read(&dir).unwrap()[0].usage.len(), 1);
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}

const DONE: &str = r#"echo '{"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}'"#;

#[test]
fn subagent_limit_guides_only_ordinary_agy_prompts() {
    for (name, profile, text, limit, expected) in [
        ("agy-limit", Profile::Antigravity, "dene", Some(20), true),
        (
            "agy-command",
            Profile::Antigravity,
            " /plan",
            Some(20),
            false,
        ),
        ("agy-default", Profile::Antigravity, "dene", None, false),
        ("other-limit", Profile::OpenCode, "dene", Some(20), false),
    ] {
        let (dir, mut c) = client(
            name,
            &format!("IFS= read -r line\nprintf '%s' \"$line\" > prompt\n{DONE}\nread end"),
        );
        c.profile = profile;
        c.words = Some("Keep it brief.".into());
        let mut out = crate::subscription::window::Window::new();
        let connection = crate::connection::Connection::LocalAcp(profile);
        let mut chat = crate::chat::Chat::at(connection, dir.clone(), None).unwrap();
        chat.subagent_limit = limit.and_then(std::num::NonZeroU8::new);
        let asked = crate::subagents::asked(&chat);
        c.send_with_limit(text, &[], asked, &mut out).unwrap();
        let bytes = fs::read(dir.join("prompt")).unwrap();
        let req = json::parse(&bytes).unwrap();
        let parts = req["params"]["prompt"].items();
        assert_eq!(parts[0]["text"].text(), text);
        if text.trim_start().starts_with('/') {
            assert_eq!(parts.len(), 1);
            assert!(c.words.is_some());
        } else {
            let words = parts[1]["text"].text();
            assert!(words.contains("Keep it brief."));
            assert_eq!(words.contains("at most 20 subagents"), expected);
        }
        drop(c);
        fs::remove_dir_all(dir).unwrap();
    }
}

/// How a turn ends with an agent that does this after it got the message.
fn turn(name: &str, does: &str) -> Result<()> {
    let (dir, mut c) = client(name, &format!("read a\n{does}\n{DONE}\nread b"));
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
    let asks = format!(
        r#"echo '{{"jsonrpc":"2.0","id":"p","method":"session/request_permission","params":{{"sessionId":"s","toolCall":{{"toolCallId":"t","title":"make","kind":"execute","rawInput":{{"command":"make"}}}},"options":[{options}]}}}}'"#
    );
    let (dir, mut c) = client(
        name,
        &format!("read a\n{asks}\nread b\necho \"$b\" > heard\n{DONE}\nread c"),
    );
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

/// Two directions are already waiting when the agent runs its first tool.
struct Directions {
    window: crate::subscription::window::Window,
    messages: std::array::IntoIter<&'static str, 2>,
}
impl Sink for Directions {
    fn state(&mut self) -> &mut crate::hud::Hud {
        self.window.state()
    }
    fn push(&mut self, text: &str) {
        self.window.told.push(text.into());
    }
    fn steering(&mut self, status: Steering) {
        self.window.told.push(format!("{status:?}"));
    }
    fn take_direction(&mut self) -> Option<String> {
        if self.state().progress.tools == 0 {
            return None;
        }
        assert!(self.state().progress.active.is_empty());
        let direction = self.messages.next()?;
        self.push(direction);
        Some(direction.into())
    }
    fn event(&mut self, event: Event) {
        if let Event::Commands(_) = event {
            self.window.stopped = true;
        }
    }
    fn cancelled(&self) -> bool {
        self.window.stopped
    }
}

fn steer(name: &str, after: &str) -> (Result<()>, Vec<String>) {
    let script = r#"
hear() {
    IFS= read -r line || exit 1
    case "$line" in *"$1"*) ;; *) exit 1 ;; esac
}
hear session/prompt
echo '{"jsonrpc":"2.0","id":"p","method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"t","kind":"execute","title":"make"},"options":[{"optionId":"y","kind":"allow_once"}]}}'
hear selected
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed"}}}'
hear session/cancel
echo '{"jsonrpc":"2.0","id":1,"result":{"stopReason":"cancelled"}}'
hear first
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"other","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"other"}}}}'
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"usage_update","used":2}}}'
"#;
    let (dir, mut agent) = client(name, &format!("{script}\n{after}\nread end"));
    agent.profile = Profile::OpenCode;
    agent.rule(Mode::Full);
    let mut out = Directions {
        window: crate::subscription::window::Window::new(),
        messages: ["first", "second"].into_iter(),
    };
    let limit = Duration::from_secs(2);
    crate::patience::SHORT.set(Some((limit, limit)));
    let result = agent.send("start", &[], &mut out);
    crate::patience::SHORT.set(None);
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
    (result, out.window.told)
}

#[test]
fn a_direction_waits_for_the_previous_prompt_to_be_heard() {
    let after = r#"
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"reply"}}}}'
hear session/cancel
echo '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"cancelled"}}'
hear second
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
"#;
    let (result, events) = steer("acp-steer", after);
    result.unwrap();
    assert_eq!(
        events,
        ["Ready", "first", "Accepted", "reply", "second", "Accepted"]
    );
}

#[test]
fn a_replacement_that_fails_or_is_stopped_gets_no_receipt() {
    let rejected = r#"echo '{"jsonrpc":"2.0","id":2,"error":{"code":-32601}}'"#;
    let stopped = r#"
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"available_commands_update","availableCommands":[]}}}'
hear session/cancel
echo '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"cancelled"}}'
"#;
    for (name, after, ok) in [
        ("acp-rejected", rejected, false),
        ("acp-disconnected", "exit 1", false),
        ("acp-stopped", stopped, true),
    ] {
        let (result, events) = steer(name, after);
        assert_eq!(result.is_ok(), ok, "{name}: {result:?}");
        assert_eq!(events, ["Ready", "first", "Unconfirmed"], "{name}");
    }
}

#[test]
fn cached_tokens_count_as_input_as_with_the_others() {
    let told = |text: &str| {
        let t = usage(&json::parse(text.as_bytes()).unwrap()).unwrap();
        (t.input, t.read, t.output, t.total)
    };
    // The end of a real turn of agy 1.6.4: the cached ones stand beside the input.
    let agy = r#"{"inputTokens":4545,"outputTokens":139,"cachedReadTokens":26242,"cachedWriteTokens":0,"thoughtTokens":84,"totalTokens":30926}"#;
    assert_eq!(told(agy), (30787, 26242, 139, 30926));
    // Another agent has them in the input already.
    let within = r#"{"inputTokens":100,"outputTokens":10,"cachedReadTokens":80,"totalTokens":110}"#;
    assert_eq!(told(within), (100, 80, 10, 110));
}
