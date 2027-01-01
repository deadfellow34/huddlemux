use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

const CX: &str = "01983298-0c62-7541-a321-222222222222";
const CL: &str = "01983298-09ae-4c8c-9c19-333333333333";

struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "ortak-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn put(&self, file: &str, data: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            data.replace("$ROOT", &self.0.to_str().unwrap().replace('\\', "\\\\"))
                .replace("$CX", CX)
                .replace("$CL", CL),
        )
        .unwrap()
    }
    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_huddlemux"));
        c.current_dir(&self.0)
            .env("HOME", &self.0)
            .env("XDG_CACHE_HOME", self.0.join(".cache"))
            .env_remove("CODEX_HOME")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("HUDDLEMUX_HOME")
            .env_remove("HUDDLEMUX_NO_CACHE")
            .env_remove("HUDDLEMUX_THINKING")
            .env_remove("ORTAK_HOME")
            .env_remove("ORTAK_NO_CACHE")
            .env_remove("ORTAK_THINKING")
            .env_remove("OPENAI_API_KEY")
            .env_remove("ANTHROPIC_API_KEY")
            .env("NO_COLOR", "1");
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "{:?}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    }
    fn seed(&self) {
        self.put(".codex/sessions/2026/02/01/rollout-a.jsonl", r#"{"timestamp":"2026-02-01T13:13:00Z","type":"session_meta","payload":{"id":"$CX","cwd":"$ROOT","source":"cli"}}
{"type":"event_msg","payload":{"type":"user_message","message":"Giriş\u001b[31m testi"}}
{"type":"turn_context","payload":{"model":"mini"}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":35,"output_tokens":12,"reasoning_output_tokens":5,"total_tokens":112}}}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":35,"output_tokens":12,"total_tokens":112}}}}
{"type":"token_usage_record","payload":{"thread_id":"$CX","response_id":"r1","model":"mini","usage":{"input_tokens":100,"cached_input_tokens":35,"output_tokens":12,"total_tokens":112}}}
{"type":"token_usage_record","payload":{"thread_id":"$CX","response_id":"r1","model":"mini","usage":{"input_tokens":100,"cached_input_tokens":35,"output_tokens":12,"total_tokens":112}}}
{"type":"token_usage_record","payload":{"thread_id":"foreign","response_id":"r2","model":"foreign","usage":{"total_tokens":777}}}
{"type":"event_msg","payload":{"type":"token_count""#);
        self.put(&format!(".claude/projects/-demo/{CL}.jsonl"),r#"{"type":"user","cwd":"$ROOT","sessionId":"$CL","message":{"role":"user","content":"Yerel arama"}}
{"type":"ai-title","aiTitle":"Müşteri görünümü","sessionId":"$CL"}
{"type":"assistant","sessionId":"$CL","requestId":"req","message":{"model":"sonnet","id":"msg","usage":{"input_tokens":11,"output_tokens":2,"cache_creation_input_tokens":3,"cache_read_input_tokens":9}}}
{"type":"assistant","sessionId":"$CL","requestId":"req","message":{"model":"sonnet","id":"msg","usage":{"input_tokens":11,"output_tokens":2,"cache_creation_input_tokens":3,"cache_read_input_tokens":9}}}
"#);
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn unified_list_is_searchable_and_safe() {
    let h = Home::new();
    h.seed();
    let s = h.ok(&["list"]);
    assert!(
        s.contains("Müşteri görünümü") && s.contains("Giriş") && !s.contains('\x1b'),
        "{s}"
    );
    let s = h.ok(&["list", "--search", "müşteri"]);
    assert!(s.contains("Müşteri") && !s.contains("Giriş"), "{s}");
}
#[test]
fn counts_logical_calls_once() {
    let h = Home::new();
    h.seed();
    let u = h.ok(&["usage", "--all-time"]);
    // The project path includes this process's PID, which can itself contain "777".
    let table = u.split_once("ARAÇ / MODEL").expect("usage table").1;
    assert!(
        table.contains("mini")
            && table.contains("sonnet")
            && table.contains("112")
            && table.contains("25")
            && table.contains("137")
            && !table.contains("777"),
        "{u}"
    );
}
#[test]
fn resume_only_resolves_unique_id() {
    let h = Home::new();
    h.seed();
    assert!(!h.run(&["resume", "01983298", "--dry-run"]).status.success());
    for (id, cmd) in [(CX, "Codex"), (CL, "Claude")] {
        let s = h.ok(&["/resume", &id[..13], "--dry-run"]);
        assert!(
            s.contains(cmd) && s.contains(id) && s.contains(h.0.to_str().unwrap()),
            "{s}"
        );
    }
}
#[test]
fn subagents_count_without_duplicate_resume_entries() {
    let h = Home::new();
    h.seed();
    h.put(".codex/sessions/rollout-b.jsonl",r#"{"type":"session_meta","payload":{"id":"child","session_id":"$CX","source":{"subagent":{"thread_spawn":{"parent_thread_id":"$CX"}}}}}
{"type":"session_meta","payload":{"id":"$CX","cwd":"$ROOT","source":"cli"}}
{"type":"token_usage_record","payload":{"thread_id":"child","model":"helper","usage":{"input_tokens":6,"output_tokens":4}}}"#);
    h.put(&format!(".claude/projects/-demo/{CL}/subagents/agent-1.jsonl"),r#"{"type":"assistant","isSidechain":true,"sessionId":"$CL","requestId":"req","message":{"model":"sonnet","id":"msg","usage":{"input_tokens":11,"output_tokens":2,"cache_creation_input_tokens":3,"cache_read_input_tokens":9}}}
{"type":"assistant","isSidechain":true,"sessionId":"$CL","requestId":"req2","message":{"model":"haiku","id":"msg2","usage":{"input_tokens":3,"output_tokens":4}}}"#);
    let u = h.ok(&["usage", "--all-time"]);
    assert!(
        u.contains("154") && u.contains("helper") && u.contains("haiku"),
        "{u}"
    );
    let l = h.ok(&["list"]);
    assert!(!l.contains("helper") && !l.contains("haiku"), "{l}");
}

#[test]
fn scope_defaults_to_exact_directory_and_can_show_all() {
    let h = Home::new();
    h.seed();
    let nested = h.0.join("alt proje");
    fs::create_dir(&nested).unwrap();
    h.put(".codex/sessions/other.jsonl",r#"{"type":"session_meta","payload":{"id":"0198ab77-abcd-4d00-9876-123456789012","cwd":"$ROOT/alt proje","source":"cli"}}
{"type":"event_msg","payload":{"type":"user_message","message":"Diğer proje"}}
{"type":"token_usage_record","payload":{"model":"other-model","usage":{"input_tokens":200,"output_tokens":1}}}
"#);
    let local = h.ok(&["list"]);
    assert!(
        local.contains("Giriş") && !local.contains("Diğer proje"),
        "{local}"
    );
    let nested_list = h
        .command()
        .current_dir(&nested)
        .arg("list")
        .output()
        .unwrap();
    let text = String::from_utf8(nested_list.stdout).unwrap();
    assert!(
        text.contains("Diğer proje") && !text.contains("Giriş"),
        "{text}"
    );
    let all = h.ok(&["list", "--all"]);
    assert!(
        all.contains("Giriş")
            && all.contains("Diğer proje")
            && all.contains("Bu makinedeki tüm konuşmalar"),
        "{all}"
    );
    assert!(!h.ok(&["usage", "--all-time"]).contains("other-model"));
    assert!(
        h.ok(&["usage", "--all", "--all-time"])
            .contains("other-model")
    );
    assert!(!h.run(&["resume", "0198ab77", "--dry-run"]).status.success());
    assert!(
        h.ok(&["resume", "--all", "0198ab77", "--dry-run"])
            .contains("alt proje")
    );
}

#[test]
fn old_codex_counters_are_cumulative_and_split_across_periods() {
    let h = Home::new();
    h.put(".codex/sessions/old.jsonl",r#"{"type":"session_meta","payload":{"id":"$CX","cwd":"$ROOT"}}
{"type":"turn_context","payload":{"model":"old"}}
{"type":"event_msg","timestamp":"2001-03-12T00:00:00Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":70,"output_tokens":10,"total_tokens":110}}}}
{"type":"event_msg","timestamp":"2001-03-12T00:02:00Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"output_tokens":10,"total_tokens":110}}}}
{"type":"turn_context","payload":{"model":"recent"}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":200,"cached_input_tokens":100,"output_tokens":35,"total_tokens":235}}}}"#);
    let today = h.ok(&["usage", "--today"]);
    assert!(
        today.contains("125")
            && today.contains("recent")
            && !today.lines().any(|l| l.trim_start().starts_with("old ")),
        "{today}"
    );
    let full = h.ok(&["usage", "--all-time"]);
    assert!(
        full.contains("235") && full.contains("110") && full.contains("125"),
        "{full}"
    );
}

#[test]
fn cache_replays_metadata_and_detects_changed_files() {
    let h = Home::new();
    h.seed();
    let a = h.ok(&["list"]);
    assert_eq!(a, h.ok(&["list"]));
    let path = fs::read_dir(h.0.join(".cache/huddlemux"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let body = fs::read_to_string(&path).unwrap();
    for secret in ["Giriş", "Müşteri", CX, CL, h.0.to_str().unwrap()] {
        assert!(!body.contains(secret))
    }
    fs::write(&path, b"invalid").unwrap();
    assert_eq!(a, h.ok(&["list"]));
    h.put(&format!(".claude/projects/-demo/{CL}.jsonl"),r#"{"type":"user","cwd":"$ROOT","sessionId":"$CL","message":{"role":"user","content":"Değişiklik"}}"#);
    let new = h.ok(&["list"]);
    assert!(new.contains("Değişiklik") && !new.contains("Müşteri"));
}

#[test]
fn claude_status_only_saves_limits_and_can_forward_to_another_hud() {
    use std::io::Write;
    use std::process::Stdio;
    let h = Home::new();
    let data=br#"{"session_name":"private","rate_limits":{"five_hour":{"used_percentage":17.5,"resets_at":4102444800},"seven_day":{"used_percentage":23,"resets_at":4102444800}}}"#;
    let mut child = h
        .command()
        .args(["claude-status", "--pass"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(data).unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success());
    assert_eq!(o.stdout, data);
    let saved = fs::read_to_string(h.0.join(".cache/huddlemux/claude-limits.json")).unwrap();
    assert!(!saved.contains("private"));
    let result = h.ok(&["usage", "--provider", "claude"]);
    assert!(
        result.contains("5sa %17.5") && result.contains("7g %23"),
        "{result}"
    );
}

#[test]
fn named_index_and_invalid_rows_do_not_become_commands() {
    let h = Home::new();
    h.put(
        ".codex/sessions/session.jsonl",
        r#"{"type":"session_meta","payload":{"id":"$CX","cwd":"$ROOT"}}
{"type":"event_msg","payload":{"type":"user_message","message":"Saklı"}}
malformed
"#,
    );
    h.put(
        ".codex/session_index.jsonl",
        r#"{"id":"$CX","thread_name":"Yeni başlık"}"#,
    );
    h.put(
        ".codex/sessions/bad.jsonl",
        r#"{"type":"session_meta","payload":{"id":"--bad","cwd":"$ROOT"}}
{"type":"event_msg","payload":{"type":"user_message","message":"unsafe"}}"#,
    );
    let result = h.run(&["list"]);
    assert!(result.status.success());
    let s = String::from_utf8(result.stdout).unwrap();
    assert!(s.contains("Yeni başlık") && !s.contains("Saklı") && !s.contains("unsafe"));
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("Atlanan")
    );
}

#[test]
fn doctor_reports_sources_in_the_recorded_project_without_running_hooks() {
    let h = Home::new();
    h.seed();
    h.put(".codex/hooks.json",r#"{"hooks":{"SessionStart":[{"matcher":"startup|resume","hooks":[{"type":"command","command":"touch SECRET_HOOK"}]}]}}"#);
    h.put(".claude/settings.json",r#"{"hooks":{"Stop":[{"hooks":[{"command":"touch SECRET_HOOK"}]}]},"enabledPlugins":{"test":true},"env":{"PASSWORD":"never-print"}}"#);
    h.put(".claude/settings.local.json", r#"{"disableAllHooks":true}"#);
    h.put("AGENTS.md", "private-instructions");
    h.put("CLAUDE.md", "private-instructions");
    h.put(".agents/skills/basic/SKILL.md", "private-instructions");
    let all = h.ok(&["doctor"]).replace('\\', "/");
    assert_eq!(all.matches(".agents/skills/").count(), 1);
    assert_eq!(all.matches("SessionStart").count(), 1);
    for expected in [
        "SessionStart",
        "Stop",
        "AGENTS.md",
        "CLAUDE.md",
        "disableAllHooks",
        "/hooks",
    ] {
        assert!(all.contains(expected), "{all}");
    }
    for secret in ["SECRET_HOOK", "never-print", "private-instructions"] {
        assert!(!all.contains(secret))
    }
    assert!(!h.0.join("SECRET_HOOK").exists());
    let cwd = h.0.join("other");
    fs::create_dir(&cwd).unwrap();
    let result = h
        .command()
        .current_dir(&cwd)
        .args(["doctor", "--all", CX])
        .output()
        .unwrap();
    let s = String::from_utf8(result.stdout).unwrap();
    assert!(
        s.contains("AGENTS.md") && s.contains("SessionStart") && !s.contains("CLAUDE.md"),
        "{s}"
    );
}

#[cfg(unix)]
impl Home {
    fn mock(&self, bin: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.0.join(bin);
        fs::write(
            &path,
            format!(
                "#!/bin/sh\nset -eu\nprintf '%s\\n' \"$*\" \"$PWD\" >> \"$HOME/calls\"\n{script}"
            ),
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
}
impl Home {
    fn chat(&self, args: &[&str], text: &str) -> Output {
        use std::io::Write;
        use std::process::Stdio;
        let mut command = self.command();
        if args.first() == Some(&"resume") && !args.contains(&"--api") {
            command
                .env("OPENAI_API_KEY", "test-only")
                .env("ANTHROPIC_API_KEY", "test-only");
        }
        let mut child = command
            .env("PATH", &self.0)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
}
#[cfg(unix)]
#[test]
fn codex_backend_is_reused_and_never_inherits_a_paid_key() {
    let h = Home::new();
    h.seed();
    h.mock("codex",r#"
test -z "${OPENAI_API_KEY:-}"
number=3
while IFS= read -r line;do
 printf '%s\n' "$line" >> "$HOME/wire"
 case "$line" in
 *'"initialize"'*) echo '{"id":1,"result":{}}';;
 *'"account/read"'*) echo '{"id":2,"result":{"account":{"type":"chatgpt"}}}';;
 *'"thread/resume"'*) echo '{"id":3,"result":{"thread":{"id":"one"}}}';;
 *'"turn/start"'*) number=$((number+1)); printf '{"id":%s,"result":{"turn":{"id":"turn"}}}\n' "$number"
 echo '{"method":"item/commandExecution/requestApproval","id":101,"params":{"threadId":"one","turnId":"turn","command":"test"}}'
 echo '{"method":"item/agentMessage/delta","params":{"threadId":"one","turnId":"turn","delta":"yanıt "}}'
 echo '{"method":"item/agentMessage/delta","params":{"threadId":"another","delta":"GİZLİ"}}'
 echo '{"method":"turn/completed","params":{"threadId":"one","turn":{"id":"turn","status":"completed"}}}';;
 esac
done
"#);
    let o = h.chat(&["resume", CX], "merhaba\nikinci\n/exit\n");
    assert!(
        o.status.success(),
        "{:?}",
        String::from_utf8_lossy(&o.stderr)
    );
    let output = String::from_utf8(o.stdout).unwrap();
    assert_eq!(output.matches("yanıt").count(), 2, "{output}");
    assert!(!output.contains("GİZLİ"));
    let launches = fs::read_to_string(h.0.join("calls")).unwrap();
    assert_eq!(launches.matches("app-server").count(), 1);
    let wire = fs::read_to_string(h.0.join("wire")).unwrap();
    assert!(wire.contains(CX) && wire.contains("ikinci"));
    assert!(wire.contains(r#""text_elements":[]"#) && wire.contains(r#""modelProvider":"openai""#));
    assert_eq!(wire.matches(r#""decision":"decline""#).count(), 2);
}
#[cfg(unix)]
#[test]
fn claude_stays_in_ortak_and_does_not_duplicate_deltas() {
    let h = Home::new();
    h.seed();
    h.mock("claude",r#"
test -z "${ANTHROPIC_API_KEY:-}"
while IFS= read -r line;do
 case "$line" in
 *'"control_request"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux","response":{"account":{"apiProvider":"firstParty","subscriptionType":"pro"}}}}';;
 *'"user"'*) echo '{"type":"stream_event","event":{"type":"message_start","message":{"model":"claude-sonnet-4-6"}}}'
 echo '{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}}'
 echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Açık özet"}}}'
 echo '{"type":"stream_event","event":{"type":"content_block_stop","index":0}}'
 echo '{"type":"assistant","message":{"model":"claude-sonnet-4-6","content":[{"type":"thinking","thinking":"Açık özet","signature":"PRIVATE"}]}}'
 echo '{"type":"tool_use_summary","summary":"Dosya tarandı"}'
 echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"selam"}}}'
 echo '{"type":"result","subtype":"success","is_error":false,"result":"selam","session_id":"abc"}';;
 esac
done
"#);
    let o = h.chat(
        &["resume", CL],
        "/options\nyaz\n/activity\n/thinking off\n/activity\n/thinking on\n/exit\n",
    );
    assert!(
        o.status.success(),
        "{:?}",
        String::from_utf8_lossy(&o.stderr)
    );
    let output = String::from_utf8(o.stdout).unwrap();
    assert_eq!(output.matches("selam").count(), 1);
    assert_eq!(output.matches("Açık özet").count(), 1);
    assert_eq!(output.matches("Dosya tarandı").count(), 1);
    assert!(!output.contains("PRIVATE"));
    let calls = fs::read_to_string(h.0.join("calls")).unwrap();
    assert!(
        calls.contains("--print")
            && calls.contains("--input-format stream-json")
            && calls.contains("showThinkingSummaries")
            && calls.contains(CL),
        "{calls}"
    );
}
#[cfg(unix)]
#[test]
fn missing_api_key_never_starts_an_external_cli() {
    let h = Home::new();
    h.mock("codex", "exit 3");
    h.mock("claude", "exit 3");
    for (name, key) in [
        ("openai", "OPENAI_API_KEY"),
        ("claude", "ANTHROPIC_API_KEY"),
    ] {
        let o = h.chat(&["new", name, "--api"], "merhaba\n");
        assert!(!o.status.success());
        assert!(String::from_utf8_lossy(&o.stderr).contains(key));
    }
    assert!(!h.0.join("calls").exists());
}

#[test]
fn api_journal_is_distinct_and_cannot_be_rebilled_in_the_wrong_mode() {
    let h = Home::new();
    h.seed();
    h.put(".huddlemux/sessions/o0123456789.jsonl",r#"{"at":1700000000,"provider":"codex","model":"mini","cwd":"$ROOT","user":"Özel API konuşması","assistant":"test cevabı","tokens":{"input_tokens":500,"output_tokens":11,"cached_input_tokens":7,"total_tokens":511}}"#);
    let api = h.ok(&["list", "--api"]);
    assert!(
        api.contains("Özel API konuşması") && api.contains("OAI API") && !api.contains("Giriş"),
        "{api}"
    );
    let sub = h.ok(&["usage", "--subscription", "--all-time"]);
    let all = h.ok(&["usage", "--all-time"]);
    assert!(sub.contains("137") && !sub.contains("511"), "{sub}");
    assert!(all.contains("648") && all.contains("511"), "{all}");
    assert!(
        h.ok(&["resume", "o0123456", "--dry-run"])
            .contains("OpenAI API")
    );
    assert!(
        !h.run(&["resume", "o0123456", "--subscription", "--dry-run"])
            .status
            .success()
    );
    assert!(
        !h.run(&["resume", CL, "--api", "--dry-run"])
            .status
            .success()
    );
}
#[cfg(unix)]
#[test]
fn subscription_does_not_send_a_prompt_to_api_only_accounts() {
    let h = Home::new();
    h.mock(
        "codex",
        r#"
while IFS= read -r line;do
 printf '%s\n' "$line" >> "$HOME/wire"
 case "$line" in
 *'"initialize"'*) echo '{"id":1,"result":{}}';;
 *'"account/read"'*) echo '{"id":2,"result":{"account":{"type":"apiKey"}}}';;
 esac
done
"#,
    );
    let o = h.chat(&["new", "codex"], "secret prompt\n");
    assert!(!o.status.success());
    assert!(
        !fs::read_to_string(h.0.join("wire"))
            .unwrap()
            .contains("secret prompt")
    );
}

#[cfg(unix)]
#[test]
fn local_switches_and_reports_do_not_boot_a_provider_or_move_conversations() {
    let h = Home::new();
    h.seed();
    h.mock("codex", "exit 3");
    h.mock("claude", "exit 3");
    h.put(".huddlemux/sessions/o123456789.jsonl",r#"{"at":1700000000,"provider":"claude","model":"model","cwd":"$ROOT","user":"Soru","assistant":"Yanıt"}"#);
    // The name of an assistant is enough, and a script always starts with Codex.
    for (args, name) in [
        (&["claude", "--dry-run"][..], "Claude"),
        (&["codex", "--dry-run"], "Codex"),
        (&["chat", "--dry-run"], "Codex"),
    ] {
        let said = h.ok(args);
        assert!(said.contains(name), "{args:?} {said}")
    }
    let o = h.chat(&["chat"], "/claude\n/status\n/exit\n");
    assert!(String::from_utf8_lossy(&o.stdout).contains("Claude"));
    let o=h.chat(&["chat"],"/api claude model\n/new\n/status\n/doctor\n/resume o1234567\n/history\n/usage --all --api\n/sub codex\n/status\n/exit\n");
    assert!(
        o.status.success(),
        "{:?}",
        String::from_utf8_lossy(&o.stderr)
    );
    let output = String::from_utf8(o.stdout).unwrap();
    for piece in [
        "Anthropic API",
        "model",
        "ANTHROPIC_API_KEY",
        "Yanıt",
        "Codex · Abonelik",
    ] {
        assert!(output.contains(piece), "{output}");
    }
    assert!(!output.contains("Son bildirilen hesap kotası"));
    assert!(!h.0.join("calls").exists());
    assert!(h.ok(&["new", "openai", "--dry-run"]).contains("Abonelik"));
    assert!(
        h.ok(&["new", "openai", "--api", "--dry-run"])
            .contains("OpenAI API")
    );
}

#[cfg(unix)]
#[test]
fn claude_key_accounts_are_rejected_before_the_first_user_turn() {
    let h = Home::new();
    h.mock("claude",r#"
while IFS= read -r line;do
 printf '%s\n' "$line" >> "$HOME/wire"
 case "$line" in
 *'"control_request"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux","response":{"account":{"apiProvider":"firstParty","apiKeySource":"user","subscriptionType":"pro"}}}}';;
 esac
done
"#);
    let o = h.chat(&["new", "claude"], "secret prompt\n");
    assert!(!o.status.success());
    assert!(
        !fs::read_to_string(h.0.join("wire"))
            .unwrap()
            .contains("secret prompt")
    );
}

#[cfg(unix)]
#[test]
fn effort_and_model_follow_the_existing_codex_thread_and_refresh_hud() {
    let h = Home::new();
    h.put(
        ".codex/config.toml",
        "model = \"gpt-6.3-astra\"\nmodel_reasoning_effort = \"medium\"",
    );
    h.put(".codex/models_cache.json",r#"{"models":[
        {"slug":"gpt-6.3-astra","visibility":"list","context_window":272000,"effective_context_window_percent":95,"supported_reasoning_levels":[{"effort":"medium"},{"effort":"high"}]},
        {"slug":"gpt-6.2-sol","visibility":"list","supported_reasoning_levels":[{"effort":"medium"},{"effort":"high"}]},
        {"slug":"hidden-model","visibility":"hide"}
    ]}"#);
    h.mock("codex",r#"
number=3
while IFS= read -r line; do
printf '%s\n' "$line" >> "$HOME/wire"
case "$line" in
 *'"initialize"'*) echo '{"id":1,"result":{}}';;
 *'"account/read"'*) echo '{"id":2,"result":{"account":{"type":"chatgpt"}}}';;
 *'"thread/start"'*) echo '{"id":3,"result":{"model":"gpt-6.3-astra","thread":{"id":"same"}}}';;
 *'"account/rateLimits/read"'*) echo '{"id":"huddlemux-limits","result":{"rateLimits":{"limitId":"codex","primary":{"windowDurationMins":10080,"usedPercent":36}}}}';;
 *'"turn/start"'*) number=$((number+1))
 printf '{"id":%s,"result":{"turn":{"id":"current"}}}\n' "$number"
 echo '{"method":"item/reasoning/summaryTextDelta","params":{"threadId":"same","turnId":"current","itemId":"think","delta":"Proje inceleniyor"}}'
 echo '{"method":"item/reasoning/textDelta","params":{"threadId":"same","turnId":"current","delta":"RAW"}}'
 echo '{"method":"item/started","params":{"threadId":"same","turnId":"current","item":{"id":"t","type":"commandExecution","command":"cargo test RAW"}}}'
 echo '{"method":"item/completed","params":{"threadId":"same","turnId":"current","item":{"id":"t","type":"commandExecution","exitCode":0,"durationMs":50}}}'
 echo '{"method":"thread/tokenUsage/updated","params":{"threadId":"same","turnId":"current","tokenUsage":{"modelContextWindow":100000,"total":{"totalTokens":42500,"inputTokens":40000,"cachedInputTokens":20000,"outputTokens":2500},"last":{"totalTokens":30000}}}}'
 echo '{"method":"turn/completed","params":{"threadId":"same","turn":{"id":"current","status":"completed"}}}';;
esac
done
"#);
    let o = h.chat(
        &["new", "codex", "--effort", "medium","--thinking","low"],
        "/model\nbir\n/activity\n/model gpt-6.2-sol\n/effort high\n/thinking high\niki\n/activity\n/status\n/exit\n",
    );
    assert!(
        o.status.success(),
        "{:?}",
        String::from_utf8_lossy(&o.stderr)
    );
    let out = String::from_utf8(o.stdout).unwrap();
    for key in [
        "gpt-6.2-sol",
        "high",
        "Haftalık",
        "36%",
        "30%",
        "50%",
        "40.000",
        "2.500",
        "42.500",
        "≈$",
        "258.4K",
    ] {
        assert!(out.contains(key), "{key} in {out}")
    }
    assert!(!out.contains("hidden-model") && !out.contains("RAW"));
    assert_eq!(out.matches("Proje inceleniyor").count(), 1, "{out}");
    assert!(
        out.contains("cargo") && out.contains("50 ms") && out.contains("çıkış 0"),
        "{out}"
    );
    let wire = fs::read_to_string(h.0.join("wire")).unwrap();
    let turns = wire
        .lines()
        .filter(|l| l.contains("turn/start"))
        .collect::<Vec<_>>();
    assert_eq!(turns.len(), 2);
    assert!(turns[0].contains(r#""summary":"none""#));
    assert!(turns[1].contains(r#""summary":"auto""#));
    assert!(turns[0].contains(r#""effort":"medium""#));
    for key in [
        r#""effort":"high""#,
        r#""threadId":"same""#,
        r#""model":"gpt-6.2-sol""#,
    ] {
        assert!(turns[1].contains(key), "{wire}")
    }
    assert_eq!(wire.matches("thread/start").count(), 1);
}

#[cfg(unix)]
#[test]
fn claude_effort_switch_preserves_session_and_uses_reported_model_usage() {
    let h = Home::new();
    h.mock("claude",r#"
while IFS= read -r line; do
 case "$line" in
 *'"control_request"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux","response":{"account":{"apiProvider":"firstParty","subscriptionType":"pro"}}}}';;
 *'"user"'*) echo '{"type":"system","subtype":"init","session_id":"stay","model":"claude-sonnet-5-5"}'
 echo '{"type":"assistant","message":{"usage":{"input_tokens":1200,"output_tokens":300}}}'
 echo '{"type":"result","subtype":"success","session_id":"stay","is_error":false,"result":"ok","usage":{"input_tokens":1200,"output_tokens":300},"modelUsage":{"claude-sonnet-5-5":{"contextWindow":10000}}}';;
 esac
done
"#);
    let o = h.chat(
        &["new", "claude", "--model", "sonnet", "--effort", "low"],
        "bir\n/effort high\niki\n/status\n",
    );
    assert!(
        o.status.success(),
        "{:?}",
        String::from_utf8_lossy(&o.stderr)
    );
    let calls = fs::read_to_string(h.0.join("calls")).unwrap();
    for key in [
        "--effort low",
        "--resume stay",
        "--effort high",
        "--model sonnet",
    ] {
        assert!(calls.contains(key), "{calls}")
    }
    let out = String::from_utf8(o.stdout).unwrap();
    for key in ["12%", "2.400", "600", "claude-sonnet-5-5", "high"] {
        assert!(out.contains(key), "{out}")
    }
}

#[test]
fn api_effort_is_model_specific_and_restored_from_the_journal() {
    let h = Home::new();
    let bad = h.run(&[
        "new",
        "openai",
        "--api",
        "--model",
        "gpt-5.4-mini",
        "--effort",
        "max",
        "--dry-run",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("xhigh"));
    h.put(".huddlemux/sessions/o1234567777.jsonl",r#"{"provider":"claude","cwd":"$ROOT","at":1700000000,"model":"claude-opus-5-5","effort":"xhigh","user":"Test","assistant":"OK"}"#);
    assert!(
        h.ok(&["resume", "o1234567", "--dry-run"])
            .contains("effort xhigh")
    );
    assert!(
        h.ok(&["resume", "o1234567", "--effort", "medium", "--dry-run"])
            .contains("effort medium")
    );
}

#[test]
fn thinking_precedence_and_invalid_values() {
    let h = Home::new();
    assert!(
        h.ok(&["new", "codex", "--dry-run"])
            .contains("thinking medium")
    );
    let mut cmd = h.command();
    cmd.env("ORTAK_THINKING", "low")
        .args(["new", "codex", "--dry-run"]);
    assert!(
        String::from_utf8(cmd.output().unwrap().stdout)
            .unwrap()
            .contains("thinking low")
    );
    assert!(
        String::from_utf8(cmd.args(["--thinking", "high"]).output().unwrap().stdout)
            .unwrap()
            .contains("thinking high")
    );
    assert!(
        !h.run(&["--thinking", "unsupported", "--dry-run"])
            .status
            .success()
    );
}

#[test]
fn resumed_codex_table_keeps_the_last_row_and_avoids_duplicate_events() {
    let h = Home::new();
    let text = format!(
        "  ┌──┐\\n  └──┘\\n\\n| Model | Bilgi |\\n| --- | --- |\\n{}| Son | SON-HÜCRE |",
        "| Örnek | Çok uzun açıklamalı satır |\\n".repeat(150)
    );
    h.put(".codex/sessions/tables.jsonl", &format!(r#"{{"type":"session_meta","payload":{{"id":"$CX","cwd":"$ROOT","source":"cli"}}}}
{{"type":"event_msg","payload":{{"type":"user_message","message":"Tabloyu göster"}}}}
{{"type":"event_msg","payload":{{"type":"agent_message","phase":"final_answer","message":"{text}"}}}}
{{"type":"event_msg","payload":{{"type":"item_completed","item":{{"type":"AgentMessage","phase":"final_answer","content":[{{"text":"{text}"}}]}}}}}}
"#));
    let o = h.chat(&["resume", CX], "/history\n/exit\n");
    assert!(o.status.success());
    let result = String::from_utf8(o.stdout).unwrap();
    assert_eq!(result.matches("SON-HÜCRE").count(), 1);
    assert_eq!(result.matches("Çok uzun").count(), 150);
}

#[test]
fn interrupted_api_tail_is_readable_without_modifying_the_file() {
    let h = Home::new();
    let rel = ".huddlemux/sessions/o223456789.jsonl";
    let ok = r#"{"provider":"codex","model":"demo","cwd":"$ROOT","at":1700000000,"user":"ilk soru","assistant":"sağlam yanıt","tokens":{"input_tokens":15,"output_tokens":12}}"#;
    h.put(
        rel,
        &format!("{ok}\n{{\"provider\":\"codex\",\"user\":\"yarım"),
    );
    let file = h.0.join(rel);
    let before = fs::read(&file).unwrap();
    let list = h.run(&["list", "--all", "--api"]);
    assert!(String::from_utf8_lossy(&list.stdout).contains("ilk soru"));
    assert!(String::from_utf8_lossy(&list.stderr).contains("satır"));
    assert!(
        h.ok(&["resume", "o223456789", "--dry-run"])
            .contains("OpenAI API")
    );
    assert!(h.ok(&["usage", "--all-time", "--api"]).contains("27"));
    assert_eq!(fs::read(&file).unwrap(), before);
    for bad in [
        format!("{ok}\n{{\"broken\"\n"),
        format!("{ok}\n{{\n{ok}\n"),
        format!("{ok}\n{{}}"),
        format!("{ok}\n{}", ok.replace("codex", "claude")),
    ] {
        h.put(rel, &bad);
        assert!(
            !h.run(&["resume", "o223456789", "--dry-run"])
                .status
                .success()
        );
    }
}

#[cfg(unix)]
#[test]
fn fresh_history_checks_identity_without_creating_a_usage_cache() {
    for (file, meta, visible) in [
        ("rollout-2026-demo", r#"{"id":"demo","cwd":"$ROOT"}"#, true),
        ("legacy", r#"{"id":"demo","cwd":"$ROOT"}"#, true),
        ("demo", r#"{"id":"other","cwd":"$ROOT"}"#, false),
        ("demo", r#"{"id":"demo","cwd":"$ROOT/elsewhere"}"#, false),
        (
            "demo",
            r#"{"id":"demo","cwd":"$ROOT","thread_source":"subagent"}"#,
            false,
        ),
    ] {
        let h = Home::new();
        h.put(
            &format!(".codex/sessions/{file}.jsonl"),
            &format!(
                r#"{{"type":"session_meta","payload":{meta}}}
{{"type":"event_msg","payload":{{"type":"user_message","message":"ARŞİV"}}}}"#
            ),
        );
        h.mock("codex",r#"
while IFS= read -r line; do
 case "$line" in
 *'"initialize"'*) echo '{"id":1,"result":{}}';;
 *'"account/read"'*) echo '{"id":2,"result":{"account":{"type":"chatgpt"}}}';;
 *'"thread/start"'*) echo '{"id":3,"result":{"thread":{"id":"demo"}}}';;
 *'"turn/start"'*) echo '{"id":4,"result":{"turn":{"id":"test"}}}'
 echo '{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"test","status":"completed"}}}';;
 esac
done
"#);
        let o = h.chat(&["chat"], "merhaba\n/history\n/exit\n");
        assert!(
            o.status.success(),
            "{:?}",
            String::from_utf8_lossy(&o.stderr)
        );
        let result = String::from_utf8(o.stdout).unwrap();
        assert_eq!(result.contains("ARŞİV"), visible, "{meta} {result}");
        assert!(
            !fs::read_dir(h.0.join(".cache/huddlemux"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|f| f.path().extension().is_some_and(|e| e == "idx"))
        );
    }
}

#[cfg(unix)]
#[test]
fn claude_reader_checks_the_session_after_snapshot_records() {
    for id in ["abc", "foreign"] {
        let h = Home::new();
        h.put(".claude/projects/p/abc.jsonl", &format!(r#"{{"type":"file-history-snapshot"}}
{{"type":"user","cwd":"$ROOT","sessionId":"{id}","message":{{"role":"user","content":"CLAUDE-LOG"}}}}"#));
        h.mock("claude",r#"
while IFS= read -r line;do
 case "$line" in
 *'"control_request"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux","response":{"account":{"apiProvider":"firstParty","subscriptionType":"pro"}}}}';;
 *'"user"'*) echo '{"type":"result","subtype":"success","is_error":false,"result":"selam","session_id":"abc"}';;
 esac
done
"#);
        let o = h.chat(&["new", "claude"], "merhaba\n/history\n/exit\n");
        assert!(
            o.status.success(),
            "{:?}",
            String::from_utf8_lossy(&o.stderr)
        );
        let result = String::from_utf8(o.stdout).unwrap();
        assert_eq!(result.contains("CLAUDE-LOG"), id == "abc", "{result}");
    }
}

#[cfg(unix)]
#[test]
fn noninteractive_jobs_cannot_run_local_commands_or_switch_payment() {
    let h = Home::new();
    h.mock("codex", "exit 5");
    h.mock("claude", "exit 5");
    h.mock("local-helper", "exit 5");
    for (request, expected) in [
        ("/run local-helper", "etkileşimli terminal"),
        ("/agent codex --api merhaba", "OPENAI_API_KEY"),
        ("/agent claude --api merhaba", "ANTHROPIC_API_KEY"),
        ("/review auto claude", "etkileşimli terminal"),
    ] {
        let result = h.chat(&["chat"], &format!("{request}\n/exit\n"));
        assert!(!result.status.success());
        let msg = String::from_utf8_lossy(&result.stderr);
        assert!(msg.contains(expected), "{request} {msg}");
    }
    assert!(!h.0.join("calls").exists());
}

#[cfg(unix)]
#[test]
fn claude_context_is_not_the_billed_total() {
    let h = Home::new();
    h.mock("claude",r#"
while IFS= read -r line; do
 case "$line" in
 *'"control_request"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux","response":{"account":{"apiProvider":"firstParty","subscriptionType":"pro"}}}}';;
 *'"user"'*) echo '{"type":"system","subtype":"init","session_id":"stay","model":"opus"}'
 echo '{"type":"assistant","session_id":"stay","parent_tool_use_id":null,"message":{"model":"anthropic/claude-opus[1m]","usage":{"input_tokens":8000,"cache_creation_input_tokens":10000,"cache_read_input_tokens":450000,"output_tokens":50}}}'
 echo '{"type":"rate_limit_event","rate_limit_info":{"rateLimitType":"seven_day","utilization":0.91}}'
 echo '{"type":"rate_limit_event","rate_limit_info":{"rateLimitType":"five_hour","utilization":0.26}}'
 echo '{"type":"result","subtype":"success","session_id":"stay","result":"ok","usage":{"input_tokens":890000,"output_tokens":300},"modelUsage":{"child":{"contextWindow":2000000},"anthropic/claude-opus":{"contextWindow":1000000}}}';;
 esac
done
"#);
    let o = h.chat(&["new", "claude", "--model", "opus"], "test\n/status\n");
    let s = String::from_utf8(o.stdout).unwrap();
    for part in [
        "468.000 / 1.000.000",
        "532.000 boş",
        "%46,8",
        "%9 kaldı",
        "%74 kaldı",
        "890.000",
    ] {
        assert!(s.contains(part), "{part} in {s}")
    }
}

#[test]
fn claude_partial_statusline_stays_in_the_same_session_and_account() {
    use std::{io::Write, process::Stdio};
    let h = Home::new();
    let sample = |session: &str, account: &str, window: &str| {
        let data = format!(
            r#"{{"account_id":"{account}","session_id":"{session}","rate_limits":{{"{window}":{{"used_percentage":87,"resets_at":4102444800}}}}}}"#
        );
        let mut child = h
            .command()
            .arg("claude-status")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(data.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
        fs::read_to_string(h.0.join(".cache/huddlemux/claude-limits.json")).unwrap()
    };
    sample("session-x", "account-x", "seven_day");
    let pair = sample("session-x", "account-x", "five_hour");
    assert!(pair.contains("five_hour") && pair.contains("seven_day"));
    assert!(!pair.contains("session-x") && !pair.contains("account-x"));
    assert!(!sample("session-x", "account-y", "five_hour").contains("seven_day"));
    assert!(!sample("session-y", "account-y", "seven_day").contains("five_hour"));
    assert!(!sample("", "", "five_hour").contains("seven_day"));
}

/// Asks for the quotas where only the pretended programs of this home are found.
#[cfg(unix)]
fn quotas(h: &Home) -> String {
    let mut ask = h.command();
    let out = ask.env("PATH", &h.0).args(["usage", "--quota"]).output();
    let out = out.unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}
/// A Claude Code that tells its quota, or `answer` in place of it.
#[cfg(unix)]
fn telling_claude(h: &Home, answer: &str) {
    let script = r#"
printf '%s\n' "$*" >> "$HOME/flags"
while IFS= read -r line; do
 printf '%s\n' "$line" >> "$HOME/wire"
 case "$line" in
 *'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux","response":{"capabilities":["get_usage_detached_v1"],"account":{"apiProvider":"firstParty","subscriptionType":"max"}}}}';;
 *'"get_usage"'*) echo 'ANSWER';;
 *'"user"'*) echo '{"type":"system","subtype":"init","session_id":"stay","model":"claude-opus-5-6"}'
 echo '{"type":"result","subtype":"success","session_id":"stay","result":"ok","usage":{"input_tokens":10,"output_tokens":3}}';;
 esac
done
"#;
    h.mock("claude", &script.replace("ANSWER", answer))
}
#[cfg(unix)]
const TOLD: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"huddlemux-limits","response":{"subscription_type":"max","rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":18,"resets_at":"2099-01-01T15:00:00+00:00"},"seven_day":{"utilization":42,"resets_at":"2099-01-04T08:00:00+00:00"}}}}}"#;

#[cfg(unix)]
#[test]
fn claude_tells_its_quota_without_a_message_or_a_session() {
    let h = Home::new();
    telling_claude(&h, TOLD);
    let out = quotas(&h);
    for part in ["Claude Code · max", "Haftalık · %58 kaldı", "%82 kaldı"] {
        assert!(out.contains(part), "{part} in {out}")
    }
    let wire = fs::read_to_string(h.0.join("wire")).unwrap();
    assert!(!wire.contains(r#""type":"user""#), "{wire}");
    let flags = fs::read_to_string(h.0.join("flags")).unwrap();
    for flag in ["--safe-mode", "--no-session-persistence"] {
        assert!(flags.contains(flag), "{flags}")
    }
    // The numbers are still known when nobody is asked, and hold no account.
    let later = h.ok(&["usage"]);
    assert!(later.contains("7g %42.0 kullanıldı"), "{later}");
    let kept = fs::read_to_string(h.0.join(".huddlemux/quota/claude.json")).unwrap();
    assert!(!kept.contains("account"), "{kept}");
    assert_eq!(fs::read_to_string(h.0.join("wire")).unwrap(), wire);
}
#[cfg(unix)]
#[test]
fn a_claude_that_does_not_tell_its_quota_is_named_with_the_way_out() {
    let h = Home::new();
    let error = r#"{"type":"control_response","response":{"subtype":"error","request_id":"huddlemux-limits","error":"Unsupported control request subtype: get_usage"}}"#;
    telling_claude(&h, error);
    let out = quotas(&h);
    assert!(out.contains("claude update"), "{out}");
    let h = Home::new();
    h.mock("claude", "exit 1");
    let out = quotas(&h);
    assert!(out.contains("Claude Code’dan kota alınamadı"), "{out}");
}
#[cfg(unix)]
#[test]
fn a_chat_with_claude_shows_the_quota_after_its_first_turn() {
    let h = Home::new();
    telling_claude(&h, TOLD);
    let o = h.chat(&["new", "claude"], "selam\niki\n/status\n");
    let out = String::from_utf8(o.stdout).unwrap();
    for part in ["%58 kaldı", "%82 kaldı"] {
        assert!(out.contains(part), "{part} in {out}")
    }
}

#[test]
fn huddlemux_home_fresh_install_uses_only_the_new_names() {
    let h = Home::new();
    h.seed();
    h.ok(&["list"]);
    assert!(h.0.join(".cache/huddlemux").is_dir());
    assert!(!h.0.join(".cache/ortak").exists());
    assert!(!h.0.join(".ortak").exists());
}

#[test]
fn huddlemux_home_upgrade_keeps_open_locks_attachments_and_old_clients_together() {
    let h = Home::new();
    h.seed();
    h.put(".ortak/ssh-files/saved.png", "a picture");
    h.put(".ortak/desktop.json", "{}");
    h.put(".ortak/locks/test.lock", "");
    h.put(".cache/ortak/previous", "cache");
    let lock = fs::File::open(h.0.join(".ortak/locks/test.lock")).unwrap();
    lock.lock().unwrap();
    let mut children: Vec<_> = (0..5)
        .map(|_| {
            h.command()
                .arg("list")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for child in &mut children {
        assert!(child.wait().unwrap().success());
    }
    assert_eq!(
        fs::read(h.0.join(".huddlemux/desktop.json")).unwrap(),
        b"{}"
    );
    assert_eq!(
        fs::read(h.0.join(".cache/huddlemux/previous")).unwrap(),
        b"cache"
    );
    assert_eq!(
        fs::read(h.0.join(".ortak/ssh-files/saved.png")).unwrap(),
        b"a picture"
    );
    let same = fs::File::open(h.0.join(".huddlemux/locks/test.lock")).unwrap();
    assert!(matches!(same.try_lock(), Err(fs::TryLockError::WouldBlock)));
    drop(lock);
    // A program that another test starts just now has a copy of every open file until it runs.
    let start = Instant::now();
    while let Err(e) = same.try_lock() {
        assert!(start.elapsed() < Duration::from_secs(20), "{e}");
        thread::sleep(Duration::from_millis(5))
    }
    h.put(".ortak/legacy-write", "saved");
    h.ok(&["list"]);
    assert_eq!(
        fs::read(h.0.join(".huddlemux/legacy-write")).unwrap(),
        b"saved"
    );
}

#[test]
fn huddlemux_home_never_replaces_an_existing_directory_or_moves_overrides() {
    let h = Home::new();
    h.put(".ortak/marker", "old");
    for key in ["HUDDLEMUX_HOME", "ORTAK_HOME"] {
        let result = h
            .command()
            .env(key, h.0.join("custom"))
            .arg("list")
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(!h.0.join(".huddlemux").exists());
    }
    h.put(".huddlemux/marker", "new");
    h.ok(&["list"]);
    assert_eq!(fs::read(h.0.join(".huddlemux/marker")).unwrap(), b"new");
    assert_eq!(fs::read(h.0.join(".ortak/marker")).unwrap(), b"old");
}

#[test]
fn huddlemux_home_recovers_legacy_paths_after_interrupted_rename() {
    let h = Home::new();
    h.put(".huddlemux/.huddlemux-upgrade-v1", "");
    h.put(".huddlemux/ssh-files/picture", "preserved");
    h.ok(&["list"]);
    assert_eq!(
        fs::read(h.0.join(".ortak/ssh-files/picture")).unwrap(),
        b"preserved"
    );
}

#[cfg(unix)]
#[test]
fn huddlemux_home_respects_user_managed_links() {
    let h = Home::new();
    h.put("managed/marker", "saved");
    std::os::unix::fs::symlink("managed", h.0.join(".ortak")).unwrap();
    h.ok(&["list"]);
    assert_eq!(
        fs::read_link(h.0.join(".ortak")).unwrap(),
        PathBuf::from("managed")
    );
    assert!(!h.0.join(".huddlemux").exists());
}

#[test]
fn huddlemux_home_help_and_version_leave_the_previous_profile_untouched() {
    let h = Home::new();
    h.put(".ortak/marker", "old");
    for command in ["--version", "--help"] {
        h.ok(&[command]);
    }
    assert!(!h.0.join(".huddlemux").exists());
    assert!(!h.0.join(".huddlemux-migration.lock").exists());
    assert_eq!(fs::read(h.0.join(".ortak/marker")).unwrap(), b"old");
}

/// The stand-in is chosen by hand, so that the program of the user is never found.
#[cfg(unix)]
#[test]
fn an_account_is_added_used_and_taken_away_in_the_terminal() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let program = home.0.join("claude-yerine");
    let told = home.0.join("told");
    let script = format!(
        "#!/bin/sh\necho \"$1 $2|$CLAUDE_CONFIG_DIR|$CLAUDE_CODE_OAUTH_TOKEN\" >> '{}'\n",
        told.display()
    );
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    home.put(".huddlemux/programs/claude", "$ROOT/claude-yerine");
    home.put(
        ".claude/projects/-is/$CL.jsonl".replace("$CL", CL).as_str(),
        "{\"type\":\"user\",\"sessionId\":\"$CL\",\"cwd\":\"$ROOT\",\"timestamp\":\"2026-12-28T07:40:00.000Z\",\"message\":{\"role\":\"user\",\"content\":\"Kargo\"}}\n",
    );
    let mut add = home.command();
    add.args(["account", "add", "claude", "İş; rm -rf ~"]);
    let out = add
        .env("CLAUDE_CODE_OAUTH_TOKEN", "gizli")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let line = fs::read_to_string(&told).unwrap();
    let (words, rest) = line.trim().split_once('|').unwrap();
    let (dir, token) = rest.split_once('|').unwrap();
    assert_eq!((words, token), ("auth login", ""));
    assert!(dir.starts_with(home.0.join(".huddlemux/accounts").to_str().unwrap()));
    assert!(home.ok(&["account"]).contains("  İş; rm -rf ~"));
    let plan = home.ok(&["new", "claude", "--account", "iş; rm -rf ~", "--dry-run"]);
    assert!(plan.contains("İş; rm -rf ~"), "{plan}");
    assert!(
        !home
            .run(&["new", "claude", "--account", "Ev", "--dry-run"])
            .status
            .success()
    );

    let gone = home.run(&["account", "remove", "claude", "İş; rm -rf ~"]);
    assert!(!gone.status.success());
    home.ok(&["account", "remove", "claude", "İş; rm -rf ~", "--yes"]);
    assert!(!home.ok(&["account"]).contains("rm -rf"));
    assert!(fs::read_to_string(&told).unwrap().contains("auth logout|"));
    assert!(home.0.join(".claude/projects/-is").is_dir());
}
