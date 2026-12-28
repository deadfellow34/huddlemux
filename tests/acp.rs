#![cfg(unix)]
use huddlemux_core::{connection::Profile, registry};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Fixture {
    home: PathBuf,
    project: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}
impl Fixture {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "ortak-peer-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let project = home.join("Türkçe proje");
        fs::create_dir(&project).unwrap();
        fs::create_dir(home.join("bin")).unwrap();
        for p in ["agy", "opencode", "copilot", "codex"] {
            let f = home.join("bin").join(p);
            fs::write(&f, include_bytes!("fixtures/test_peer.py")).unwrap();
            fs::set_permissions(f, fs::Permissions::from_mode(0o700)).unwrap()
        }
        Self { home, project }
    }
    fn run(&self, case: &str, args: &[&str], input: &str, ok: bool) -> String {
        let mut child = Command::new(env!("CARGO_BIN_EXE_huddlemux"))
            .args(args)
            .env_clear()
            .current_dir(&self.project)
            .env("PATH", format!("{}/bin:/usr/bin:/bin", self.home.display()))
            .env("HOME", &self.home)
            .env("ORTAK_CASE", case)
            .env("GEMINI_API_KEY", "SENSITIVE")
            .env("GOOGLE_API_KEY", "SENSITIVE")
            .env("ANTHROPIC_API_KEY", "SENSITIVE")
            .env("OPENAI_API_KEY", "SENSITIVE")
            .env("LANG", "en_US.UTF-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let o = child.wait_with_output().unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        assert_eq!(ok, o.status.success(), "{case} {args:?} {text}");
        assert!(!text.contains("SENSITIVE") && !text.contains("PRIVATE"));
        text
    }
    fn wire(&self) -> String {
        fs::read_to_string(self.home.join("capture")).unwrap_or_default()
    }
    fn entries(&self) -> Vec<registry::Entry> {
        registry::read(&self.home.join(".huddlemux")).unwrap()
    }
}
#[test]
fn two_prompts_one_process_and_opaque_identity_on_all_profiles() {
    for provider in ["antigravity", "opencode", "copilot"] {
        let f = Fixture::new();
        let text = f.run(
            "ok",
            &["new", provider],
            "ilk soru\n/model flash\nikinci\n/exit\n",
            true,
        );
        assert_eq!(text.matches("Akış başladı.").count(), 2, "{text}");
        let wire = f.wire();
        assert_eq!(wire.matches("\"method\": \"initialize\"").count(), 2);
        assert_eq!(wire.matches("\"method\": \"session/new\"").count(), 2);
        assert_eq!(wire.matches("\"optionId\": \"no\"").count(), 2);
        assert!(wire.contains("session/close") && wire.contains("session/set_config_option"));
        let all = f.entries();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].model, "flash");
        assert_eq!(all[0].usage.len(), 2);
        assert_eq!(all[0].usage[0].2, "pro");
        assert_eq!(all[0].usage[1].2, "flash");
        let content = fs::read_to_string(f.home.join(".huddlemux/acp-v1/registry.jsonl")).unwrap();
        for secret in [
            "ilk soru",
            "Akış başladı",
            "SENSITIVE",
            "PRIVATE",
            "src/lib.rs",
        ] {
            assert!(!content.contains(secret))
        }
        let id = all[0].id();
        let summary = f.run("ok", &["usage", "--all-time"], "", true);
        assert!(
            summary.contains("Yerel ACP") && summary.contains("34"),
            "{summary}"
        );
        assert!(
            !f.run("ok", &["list", "--subscription"], "", true)
                .contains(&id[..8])
        );
        f.run(
            "ok",
            &["resume", "--provider", provider, &id, "--dry-run"],
            "",
            true,
        );
        f.run("ok", &["resume", &id, "--api"], "", false);
        f.run("ok", &["doctor", "--provider", provider], "", true);
        assert_eq!(wire, f.wire());
        let text = f.run("ok", &["resume", &id], "/load\nson\n/exit\n", true);
        assert_eq!(text.matches("Geçmiş yanıt").count(), 1);
        assert!(!f.wire().contains("session/resume"));
        assert_eq!(f.entries()[0].usage.len(), 3);
    }
}
#[test]
fn an_agent_hears_once_how_the_user_wants_to_be_answered() {
    let f = Fixture::new();
    fs::create_dir_all(f.home.join(".huddlemux")).unwrap();
    let chosen = r#"{"tone":"candid","language":"tr"}"#;
    fs::write(f.home.join(".huddlemux/persona.json"), chosen).unwrap();
    f.run("ok", &["new", "agy"], "ilk soru\nikinci\n/exit\n", true);
    let wire = f.wire();
    assert_eq!(wire.matches("Be direct.").count(), 1, "{wire}");
    let first = wire.find("ilk soru").unwrap();
    let words = wire.find("<user_preferences").unwrap();
    assert!(first < words && words < wire.find("ikinci").unwrap())
}
#[test]
fn list_paginates_scopes_and_requires_provider_for_collisions() {
    let f = Fixture::new();
    for p in ["agy", "copilot"] {
        f.run("ok", &["sync", p], "", true);
    }
    let entries = f.entries();
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0].profile, Profile::Antigravity);
    assert!(entries.iter().all(|r| r.dir == f.project));
    let names = entries.iter().map(|r| r.name.as_str());
    assert_eq!(
        names.collect::<Vec<_>>(),
        ["Arşiv düzeni", "", "Arşiv düzeni", ""]
    );
    let id = entries[0].id();
    let before = f.wire();
    assert!(
        f.run("ok", &["resume", &id, "--dry-run"], "", false)
            .contains("--provider")
    );
    f.run(
        "ok",
        &["resume", "--provider", "agy", &id, "--dry-run"],
        "",
        true,
    );
    assert_eq!(f.wire(), before);
    f.run(
        "resume",
        &["resume", "--provider", "agy", &id],
        "devam\n",
        true,
    );
    assert!(f.wire().contains("session/resume"));
    assert!(!f.wire().contains("session/load"));
    // A session that reports no title keeps the one from the list.
    assert_eq!(f.entries()[0].name, "Arşiv düzeni");
    f.run(
        "missing",
        &["resume", "--provider", "agy", &id],
        "devam\n",
        false,
    );
    assert!(!f.wire().contains("session/new"));
}
#[test]
fn no_fallback_checks_fail_closed_and_offline_commands_do_not_spawn() {
    let f = Fixture::new();
    f.run("ok", &["new", "agy", "--api"], "", false);
    f.run("ok", &["new", "codex"], "/api agy\n", false);
    f.run("ok", &["new", "codex"], "/agent agy oku\n", false);
    f.run("ok", &["sync", "agy", "--dry-run"], "", true);
    f.run("ok", &["check", "agy", "--dry-run"], "", true);
    f.run("ok", &["new", "agy", "--dry-run"], "", true);
    assert!(f.wire().is_empty());
    assert!(
        f.run("stderr", &["check", "agy"], "", true)
            .contains("Protokol hazır")
    );
    assert!(!f.wire().contains("session/new"));
    assert!(
        f.run("login", &["new", "agy"], "selam\n", false)
            .contains("Giriş gerekiyor")
    );
    assert!(!f.wire().contains("session/prompt"));
    for case in ["old", "v2", "bad", "eof", "large"] {
        f.run(case, &["check", "agy"], "", false);
    }
    let before = f.wire();
    f.run("none", &["sync", "agy"], "", false);
    assert!(!f.wire()[before.len()..].contains("session/list"));
    f.run("ok", &["new", "codex"], "/acp agy\nselam\n", true);
    assert!(f.wire().contains("session/prompt"));
    fs::remove_file(f.home.join("bin/agy")).unwrap();
    assert!(
        f.run("ok", &["check", "agy"], "", false)
            .contains("Program bulunamadı")
    );
}
#[test]
fn invalid_permissions_and_two_outstanding_requests() {
    for case in ["wrong", "permanent", "oversize", "double"] {
        let f = Fixture::new();
        f.run(case, &["new", "agy"], "selam\n", true);
        let wire = f.wire();
        assert!(!wire.contains("\"optionId\": \"yes\""));
        if case == "double" {
            assert_eq!(wire.matches("\"optionId\": \"no\"").count(), 2)
        } else {
            assert!(wire.contains("cancelled"), "{wire}")
        }
    }
}
#[test]
fn preview_then_full_matches_a_clean_scan() {
    use huddlemux_core::{
        index::{Filter, Index},
        time,
    };
    let f = Fixture::new();
    let path = f.home.join(".codex/sessions");
    fs::create_dir_all(&path).unwrap();
    let dir = huddlemux_core::json::quote(&f.project.to_string_lossy());
    let mut s = format!(r#"{{"type":"session_meta","payload":{{"id":"demo","cwd":{dir}}}}}"#);
    for n in 1..=3 {
        s.push_str(&format!("\n{{\"timestamp\":\"2026-01-01T00:00:00Z\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":{{\"total_token_usage\":{{\"total_tokens\":{n}}}}}}}}}"));
    }
    fs::write(path.join("demo.jsonl"), s).unwrap();
    if std::env::var_os("ORTAK_FIXTURE_CHILD").is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "preview_then_full_matches_a_clean_scan"])
            .env_clear()
            .env("HOME", &f.home)
            .env("ORTAK_FIXTURE_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let mut a = Index::new().unwrap();
    let mut b = Index::new().unwrap();
    a.preview();
    a.refresh();
    b.refresh();
    let filter = Filter {
        all: true,
        ..Default::default()
    };
    let now = time::now();
    let total = a.snapshot(&filter, 0, now).total;
    assert_eq!(total.tokens.total, 3);
    assert_eq!(total.tokens, b.snapshot(&filter, 0, now).total.tokens);
    assert_eq!(total.count, 3)
}

#[test]
fn released_acp_session_recovers_its_selected_model() {
    use huddlemux_core::{
        chat::Chat,
        connection::Connection,
        engine::{Engine, Probe},
    };
    if std::env::var_os("ORTAK_IDLE_CHILD").is_none() {
        let f = Fixture::new();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "released_acp_session_recovers_its_selected_model",
            ])
            .env_clear()
            .env("HOME", &f.home)
            .env("PATH", format!("{}/bin:/usr/bin:/bin", f.home.display()))
            .env("ORTAK_IDLE_CHILD", "1")
            .current_dir(&f.project)
            .status()
            .unwrap();
        assert!(status.success());
        let wire = f.wire();
        assert!(wire.contains("session/resume") || wire.contains("session/load"));
        assert!(f.entries()[0].usage.is_empty());
        return;
    }
    let mut chat = Chat::at(
        Connection::LocalAcp(Profile::Antigravity),
        std::env::current_dir().unwrap(),
        None,
    )
    .unwrap();
    let mut out = Probe::new(&chat);
    let mut engine = Engine::default();
    chat.model = Some("missing".into());
    assert!(engine.open(&mut chat, false, &mut out).is_err());
    assert!(chat.id.is_none() && chat.remote.is_none() && engine.local.is_none());
    chat.model = None;
    engine.open(&mut chat, false, &mut out).unwrap();
    assert_eq!(chat.model.as_deref(), Some("pro"));
    engine
        .configure(&mut chat, "model", "flash", &mut out)
        .unwrap();
    drop(engine);
    // The test server reports "pro" again at every resume.
    for _ in 0..2 {
        let mut resumed = Engine::default();
        resumed.open(&mut chat, false, &mut out).unwrap();
        assert_eq!(chat.model.as_deref(), Some("flash"));
        assert_eq!(out.0.model, "flash");
        out.0.model.clear();
    }
}

/// The list of the chats knows a model of agy by the name in its log, with the effort in it.
#[test]
fn a_reopened_agy_chat_goes_on_with_its_own_model_and_effort() {
    use huddlemux_core::{
        chat::Chat,
        connection::Connection,
        engine::{Engine, Probe},
    };
    if std::env::var_os("ORTAK_REOPEN_CHILD").is_none() {
        let f = Fixture::new();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "a_reopened_agy_chat_goes_on_with_its_own_model_and_effort",
            ])
            .env_clear()
            .env("HOME", &f.home)
            .env("PATH", format!("{}/bin:/usr/bin:/bin", f.home.display()))
            .env("ORTAK_REOPEN_CHILD", "1")
            .current_dir(&f.project)
            .status()
            .unwrap();
        assert!(status.success());
        let wire = f.wire();
        assert_eq!(wire.matches(r#""value": "high""#).count(), 1, "{wire}");
        return;
    }
    let mut chat = Chat::at(
        Connection::LocalAcp(Profile::Antigravity),
        std::env::current_dir().unwrap(),
        None,
    )
    .unwrap();
    let mut out = Probe::new(&chat);
    Engine::default().open(&mut chat, false, &mut out).unwrap();
    // The test server begins with "pro" at every resume, as agy does with its default.
    let mut opened = |model: &str| {
        let mut again = chat.clone();
        (again.model, again.effort) = (Some(model.into()), None);
        Engine::default().open(&mut again, false, &mut out).unwrap();
        again.model.unwrap()
    };
    assert_eq!(opened("flash-low"), "flash");
    assert_eq!(opened("flash"), "flash");
    assert_eq!(opened("pro-high"), "pro");
    assert_eq!(opened("withdrawn-high"), "pro");
}

#[test]
fn cancellation_during_an_approval_keeps_reported_usage_and_releases_the_session() {
    use huddlemux_core::{
        chat::Chat,
        connection::Connection,
        engine::Engine,
        hud::Hud,
        stream::{Answer, Ask, Sink},
    };
    if std::env::var_os("ORTAK_CANCEL_CHILD").is_none() {
        let f = Fixture::new();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "cancellation_during_an_approval_keeps_reported_usage_and_releases_the_session",
            ])
            .env_clear()
            .env("HOME", &f.home)
            .env("PATH", format!("{}/bin:/usr/bin:/bin", f.home.display()))
            .env("ORTAK_CASE", "cancel")
            .env("ORTAK_CANCEL_CHILD", "1")
            .current_dir(&f.project)
            .status()
            .unwrap();
        assert!(status.success());
        let wire = f.wire();
        for e in ["session/cancel", "cancelled", "session/close"] {
            assert!(wire.contains(e), "{wire}")
        }
        assert_eq!(f.entries()[0].usage[0].1.total, 17);
        return;
    }
    struct SinkProbe(Hud, bool);
    impl Sink for SinkProbe {
        fn state(&mut self) -> &mut Hud {
            &mut self.0
        }
        fn push(&mut self, _: &str) {}
        fn cancelled(&self) -> bool {
            self.1
        }
        fn request(&mut self, _: u64, ask: &Ask) -> Option<Answer> {
            assert!(ask.detail.contains("src/lib.rs"));
            self.1 = true;
            None
        }
    }
    let mut chat = Chat::at(
        Connection::LocalAcp(Profile::Antigravity),
        std::env::current_dir().unwrap(),
        None,
    )
    .unwrap();
    let mut probe = SinkProbe(Hud::new(&chat, &Default::default()), false);
    let mut engine = Engine::default();
    engine
        .send(
            &mut chat,
            &huddlemux_core::system::own().unwrap(),
            "dene",
            &mut probe,
        )
        .unwrap();
    assert!(probe.1);
    let id = chat.remote.as_deref().unwrap();
    assert!(huddlemux_core::system::session_lock(chat.connection, id).is_err());
    drop(engine);
    assert!(huddlemux_core::system::session_lock(chat.connection, id).is_ok());
}

#[test]
fn probe_timeout_terminates_the_unresponsive_process() {
    let f = Fixture::new();
    let start = std::time::Instant::now();
    assert!(
        f.run("timeout", &["check", "agy"], "", false)
            .contains("Zaman aşımı")
    );
    assert!(start.elapsed().as_secs() < 29)
}

#[test]
fn routing_profile_and_final_usage_never_fall_back_to_an_api() {
    let f = Fixture::new();
    f.run("final", &["new", "codex"], "/acp agy\nilk\n/exit\n", true);
    assert!(f.wire().contains("session/prompt"));
    assert!(!f.wire().contains("thread/start"));
    let rows = f.entries();
    assert_eq!(rows[0].usage.len(), 1);
    assert_eq!(rows[0].usage[0].1.total, 20);
    let before = f.wire();
    f.run("ok", &["new", "codex"], "/api agy\n", false);
    f.run("ok", &["new", "codex"], "/agent agy oku\n", false);
    assert_eq!(before, f.wire());
}
#[test]
fn session_does_not_accept_reused_permission_or_partial_diffs() {
    for case in ["stale", "bad-patch", "duplicate-choice"] {
        let f = Fixture::new();
        f.run(case, &["new", "opencode"], "bir\niki\n", true);
        let wire = f.wire();
        assert!(wire.contains("cancelled"), "{wire}");
        assert!(!wire.contains("\"optionId\": \"yes\""))
    }
}
