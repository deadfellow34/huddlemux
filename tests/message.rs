//! A commit message from end to end. The program is found on the PATH, proves its sign-in and
//! is asked, all in a home of its own: a script takes the place of Codex and Claude Code.
#![cfg(unix)]
use huddlemux_core::{
    git::message::{Request, Suggestion, suggest},
    model::Provider,
};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Far more than any step here takes, also on a busy computer.
const LIMIT: Duration = Duration::from_secs(60);
const HOME: &str = "ORTAK_MESSAGE_FIXTURE";
const STOPPED: &str = "Mesaj yazımı durduruldu.";
/// Never connects to anything. It writes down how it was called and what it was asked.
const PROGRAM: &str = r#"#!/bin/sh
name=$(basename "$0")
echo "$name $*" >> "$HOME/calls"
account() {
  [ -f "$HOME/$name.account" ] || { sleep 1000 & echo $! >> "$HOME/sleepers"; wait; }
  cat "$HOME/$name.account"
}
case " $* " in
*' app-server '*) while read -r line; do case "$line" in
  *'"method":"initialize"'*) echo '{"id":1,"result":{}}';;
  *account/read*) account=$(account) || exit; echo "{\"id\":2,\"result\":{\"account\":$account}}";;
  esac; done;;
*' --input-format '*) while read -r line; do case "$line" in
  *'"subtype":"initialize"'*) account=$(account) || exit
    echo "{\"type\":\"control_response\",\"response\":{\"request_id\":\"huddlemux\",\"response\":{\"account\":$account}}}";;
  esac; done;;
*) env > "$HOME/$name.env"; pwd > "$HOME/$name.pwd"; cat > "$HOME/$name.asked"; cat "$HOME/$name.answer";;
esac
"#;

/// Runs the calling test once more in a process that knows only this home. The outer one
/// prepares it and gets None.
fn home(test: &str, prepare: impl FnOnce(&Path)) -> Option<PathBuf> {
    if let Some(home) = env::var_os(HOME) {
        return Some(home.into());
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = (std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let home = env::temp_dir().join(format!("ortak-mesaj-{}-{}", id.0, id.1));
    fs::create_dir_all(home.join("bin")).unwrap();
    let home = home.canonicalize().unwrap();
    for name in ["codex", "claude"] {
        let path = home.join("bin").join(name);
        fs::write(&path, PROGRAM).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    prepare(&home);
    let status = Command::new(env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env_clear()
        .env(HOME, &home)
        .env("HOME", &home)
        .env("PATH", format!("{}/bin:/usr/bin:/bin", home.display()))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // None of these may reach a program that runs on a subscription.
        .env("OPENAI_API_KEY", "gizli")
        .env("CODEX_API_KEY", "gizli")
        .env("ANTHROPIC_API_KEY", "gizli")
        .env("ANTHROPIC_AUTH_TOKEN", "gizli")
        .env("ANTHROPIC_BASE_URL", "http://gizli.invalid")
        .status();
    fs::remove_dir_all(&home).unwrap();
    assert!(status.unwrap().success());
    None
}
/// One commit and one change in the project.
fn project(home: &Path) {
    let dir = home.join("proje");
    fs::create_dir(&dir).unwrap();
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        let user = [
            "-c",
            "user.name=Deneme",
            "-c",
            "user.email=a@example.invalid",
        ];
        git.args(user).args(args).current_dir(&dir);
        git.env("HOME", home).env("GIT_CONFIG_NOSYSTEM", "1");
        assert!(git.output().unwrap().status.success(), "{args:?}");
    };
    git(&["init", "-q", "--template=", "-b", "main"]);
    fs::write(dir.join("a.txt"), "bir\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "ilk"]);
    fs::write(dir.join("a.txt"), "iki\n").unwrap();
}
/// Without a message the assistant is the reason here, unless somebody stopped it.
fn ask(home: &Path, provider: Provider, cancel: &Arc<AtomicBool>) -> Result<Suggestion, String> {
    let request = Request {
        account: Default::default(),
        dir: home.join("proje"),
        paths: vec!["a.txt".into()],
        parts: vec![],
        provider,
        model: None,
    };
    suggest(&request, cancel).map_err(|failure| {
        assert_eq!(failure.assistant, failure.words != STOPPED);
        failure.words
    })
}
fn read(home: &Path, name: &str) -> String {
    fs::read_to_string(home.join(name)).unwrap_or_default()
}

#[test]
fn a_program_on_the_path_writes_the_message() {
    let test = "a_program_on_the_path_writes_the_message";
    let Some(home) = home(test, |home| {
        project(home);
        let good = r#"{"subject":"Yazıyı düzelt","body":""}"#;
        let claude = r#"{"type":"result","subtype":"success","structured_output":"#;
        for (name, text) in [
            ("codex.account", r#"{"type":"chatgpt"}"#),
            ("codex.answer", good),
            (
                "claude.account",
                r#"{"apiProvider":"firstParty","subscriptionType":"pro"}"#,
            ),
            ("claude.answer", &format!("{claude}{good}}}")),
        ] {
            fs::write(home.join(name), text).unwrap();
        }
        fs::create_dir(home.join(".codex")).unwrap();
        let config = "cli_auth_credentials_store = \"keyring\"\nmodel = \"x\"\n";
        fs::write(home.join(".codex/config.toml"), config).unwrap();
    }) else {
        return;
    };
    for provider in Provider::ALL {
        let s = ask(&home, provider, &Arc::default()).unwrap();
        assert_eq!(s.text(), "Yazıyı düzelt");
        let name = provider.bin();
        let asked = read(&home, &format!("{name}.asked"));
        assert!(asked.contains("-bir\n+iki\n") && asked.contains("- ilk\n"));
        assert!(!read(&home, &format!("{name}.env")).contains("gizli"));
        // The same empty folder every time, and never the project.
        let room = home.join(".huddlemux/commit-message");
        assert_eq!(Path::new(read(&home, &format!("{name}.pwd")).trim()), room);
        assert_eq!(fs::read_dir(&room).unwrap().count(), 0);
        let mode = room.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    let calls = read(&home, "calls");
    let calls = calls.lines().collect::<Vec<_>>();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert!(calls[0].starts_with("codex app-server"));
    assert!(calls[1].starts_with("codex exec --ephemeral"));
    // The one setting that decides where the sign-in is found.
    assert!(calls[1].contains(r#"-c cli_auth_credentials_store="keyring""#));
    assert!(calls[2].contains("--safe-mode") && calls[3].contains("--safe-mode"));
    let git = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(home.join("proje"))
        .output()
        .unwrap();
    assert_eq!(git.stdout, b" M a.txt\n");
}

#[test]
fn without_a_subscription_nothing_is_asked() {
    let test = "without_a_subscription_nothing_is_asked";
    let Some(home) = home(test, |home| {
        project(home);
        let key = r#"{"apiProvider":"firstParty","subscriptionType":"pro","apiKeySource":"x"}"#;
        fs::write(home.join("claude.account"), key).unwrap();
        fs::write(home.join("codex.account"), r#"{"type":"apiKey"}"#).unwrap();
    }) else {
        return;
    };
    for (provider, words) in [
        (Provider::Codex, "codex login"),
        (Provider::Claude, "/login"),
    ] {
        let error = ask(&home, provider, &Arc::default()).unwrap_err();
        assert!(error.contains(words), "{error}");
        assert!(!home.join(format!("{}.asked", provider.bin())).exists());
    }
    // A program that lies in the project is not taken.
    fs::remove_file(home.join("bin/codex")).unwrap();
    let error = ask(&home, Provider::Codex, &Arc::default()).unwrap_err();
    assert!(error.contains("Program bulunamadı."), "{error}");
}

/// Waits for the end of a process and tells whether it came.
fn gone(pid: &str) -> bool {
    let there = || {
        let kill = Command::new("/bin/kill").args(["-0", pid]).output();
        kill.unwrap().status.success()
    };
    let start = Instant::now();
    while there() && start.elapsed() < LIMIT / 4 {
        thread::sleep(Duration::from_millis(20));
    }
    !there()
}

#[test]
fn the_proof_of_the_sign_in_can_be_stopped_too() {
    let test = "the_proof_of_the_sign_in_can_be_stopped_too";
    // Without an account the program stays silent, and a child of it does too.
    let Some(home) = home(test, project) else {
        return;
    };
    for (nth, provider) in Provider::ALL.into_iter().enumerate() {
        let cancel = Arc::default();
        let start = Instant::now();
        let child = || read(&home, "sleepers").lines().nth(nth).map(String::from);
        let end = thread::scope(|s| {
            let run = s.spawn(|| ask(&home, provider, &cancel));
            while child().is_none() && start.elapsed() < LIMIT {
                thread::sleep(Duration::from_millis(10));
            }
            cancel.store(true, Ordering::Relaxed);
            run.join().unwrap()
        });
        assert_eq!(end, Err(STOPPED.into()));
        assert!(start.elapsed() < LIMIT);
        let child = child().unwrap();
        let gone = gone(&child);
        // This test leaves nothing behind either way.
        let _ = Command::new("/bin/kill").args(["-9", &child]).output();
        assert!(gone, "{provider} left a process behind");
    }
}
