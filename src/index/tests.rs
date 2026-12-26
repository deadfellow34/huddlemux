use super::*;
use crate::json;
use std::io::Write;
mod agents;

fn index(home: &Path) -> Index {
    Index {
        codex: home.join("codex"),
        claude: home.join("claude"),
        own: home.join("ortak"),
        ..Index::of(Vec::new())
    }
}

/// Reads the logs like a scan, but keeps nothing in the home of the user.
fn scan(index: &mut Index) {
    for f in index.logs().0 {
        let log = parse::read(&f.path, f.provider, 0, f.parent.as_deref(), None, true);
        index.data.insert(f.path, (f.stamp, log.unwrap()));
    }
}

#[test]
fn a_new_chat_is_told_from_one_that_goes_on() {
    let id = cache::hash(SystemTime::now());
    let home = env::temp_dir().join(format!("ortak-grew-{id}"));
    let project = home.join("claude/projects/-proje");
    fs::create_dir_all(project.join("a/subagents")).unwrap();
    let mut index = index(&home);
    assert_eq!(index.pulse().grown, None);

    let says = |id: &str, text: &str| {
        format!(
            "{{\"type\":\"user\",\"sessionId\":\"{id}\",\"cwd\":\"/proje\",\"timestamp\":\"2026-12-20T07:40:00.000Z\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n"
        )
    };
    let add = |path: PathBuf, text: &str| {
        let file = fs::OpenOptions::new().create(true).append(true).open(path);
        file.unwrap().write_all(text.as_bytes()).unwrap()
    };
    add(project.join("a.jsonl"), &says("a", "Merhaba"));
    assert_eq!(index.pulse().grown, Some(Grown::New));
    // It is told once, also when no scan can read it.
    assert_eq!(index.pulse().grown, None);
    scan(&mut index);
    assert_eq!((index.data.len(), index.pulse().grown), (1, None));

    add(project.join("a.jsonl"), &says("a", "Devam"));
    assert_eq!(index.pulse().grown, Some(Grown::Known));
    scan(&mut index);
    add(project.join("a/subagents/agent-b.jsonl"), &says("a", "Alt"));
    assert_eq!(index.pulse().grown, None);
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_log_that_is_held_open_has_its_real_size() {
    let id = cache::hash(SystemTime::now());
    let home = env::temp_dir().join(format!("ortak-held-{id}"));
    let day = home.join("codex/sessions/2026/12/20");
    fs::create_dir_all(&day).unwrap();
    let mut file = fs::File::create(day.join("rollout-a.jsonl")).unwrap();
    file.write_all(b"{}\n").unwrap();
    file.flush().unwrap();
    let sizes = |i: &Index| i.logs().0.iter().map(|f| f.stamp.len).collect::<Vec<_>>();
    assert_eq!(sizes(&index(&home)), [3]);
    drop(file);
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_list_knows_who_is_at_work_without_opening_a_chat() {
    let id = cache::hash(SystemTime::now());
    let home = env::temp_dir().join(format!("ortak-lively-{id}"));
    let project = home.join("claude/projects/-proje");
    fs::create_dir_all(&project).unwrap();
    let path = project.join("a.jsonl");
    let add = |minute: i64, kind: &str, message: &str| {
        let file = fs::OpenOptions::new().create(true).append(true).open(&path);
        writeln!(
            file.unwrap(),
            r#"{{"type":"{kind}","sessionId":"a","cwd":"/proje","timestamp":"2026-12-20T07:{minute}:00.000Z","message":{message}}}"#
        )
        .unwrap()
    };
    let mut index = index(&home);
    let ends = |index: &mut Index| {
        let lively = index.pulse().lively?;
        Some(lively.iter().map(|log| log.end).collect::<Vec<_>>())
    };
    let runs = End {
        runs: true,
        answered: None,
    };
    add(40, "user", r#"{"content":"Merhaba"}"#);
    // It is not listed yet.
    assert_eq!(ends(&mut index), None);
    scan(&mut index);
    assert_eq!(ends(&mut index), Some(vec![runs]));
    assert_eq!(ends(&mut index), None);
    // That it goes on is nothing new.
    let call = r#"{"stop_reason":"tool_use","content":[{"type":"tool_use","id":"t"}]}"#;
    add(41, "assistant", call);
    assert_eq!(ends(&mut index), None);
    assert_eq!(index.written_to()[0].end, runs);
    let text = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"Bitti"}]}"#;
    add(42, "assistant", text);
    let done = End {
        runs: false,
        answered: Some(1_797_752_520),
    };
    assert_eq!(ends(&mut index), Some(vec![done]));
    // What is no part of a turn changes nothing.
    add(43, "last-prompt", "{}");
    assert_eq!(index.written_to()[0].end, done);
    // After half an hour of silence nobody works on it.
    add(44, "user", r#"{"content":"Devam"}"#);
    assert_eq!(ends(&mut index), Some(vec![runs]));
    let long_ago = SystemTime::now() - Duration::from_secs(SILENCE as u64 + 60);
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(long_ago).unwrap();
    assert_eq!(ends(&mut index), Some(vec![]));
    assert_eq!(ends(&mut index), None);
    drop(file);
    fs::remove_dir_all(home).unwrap()
}
#[test]
fn a_quota_from_a_clock_that_was_ahead_hides_nothing() {
    let id = cache::hash(SystemTime::now());
    let home = env::temp_dir().join(format!("ortak-clock-{id}"));
    let folder = home.join("codex/sessions");
    fs::create_dir_all(&folder).unwrap();
    let told = |year: u32, used: u32| {
        format!(
            "{{\"type\":\"event_msg\",\"timestamp\":\"{year}-01-02T07:40:00.000Z\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":{{\"primary\":{{\"used_percent\":{used},\"window_minutes\":10080}}}}}}}}\n"
        )
    };
    let used = |logs: &[String]| {
        for (i, log) in logs.iter().enumerate() {
            let head = format!(
                "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{i}\",\"cwd\":\"/proje\"}}}}\n"
            );
            fs::write(folder.join(format!("{i}.jsonl")), head + log).unwrap()
        }
        let mut index = index(&home);
        scan(&mut index);
        let report = index.snapshot(&Filter::default(), 7, time::now());
        let used = |q: Option<&Quota>| q.unwrap().windows[0].used;
        assert_eq!(
            used(report.codex),
            used(index.latest_quota(Provider::Codex))
        );
        used(report.codex)
    };
    let (sound, wrong) = (told(2026, 20), told(2999, 90));
    // In one log, whatever comes first, and in two of them.
    assert_eq!(used(&[format!("{wrong}{sound}")]), 20.);
    assert_eq!(used(&[format!("{sound}{wrong}")]), 20.);
    assert_eq!(used(&[sound, wrong.clone()]), 20.);
    // It is still better than nothing.
    assert_eq!(used(&[wrong.clone(), wrong]), 90.);
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn neon_steps_repeat_across_sessions_but_not_within_one_session() {
    let transcript = |id: &str| {
        let mut log = Log::empty(Provider::Acp(crate::connection::Profile::Antigravity));
        log.id = id.to_owned();
        log.cwd = PathBuf::from(id);
        log.source = crate::connection::Source::Remote(id.into());
        let row = json::parse(
            br#"{"type":"PLANNER_RESPONSE","step_index":1,"input_tokens":90,"output_tokens":10}"#,
        )
        .unwrap();
        for _ in 0..2 {
            log.calls
                .push(parse::antigravity_call(&row, 10, "neon").unwrap());
        }
        log
    };
    let index = Index::of(vec![transcript("a"), transcript("b")]);
    let all = Filter {
        all: true,
        ..Filter::default()
    };
    assert_eq!(index.snapshot(&all, 0, 10).total.tokens.total, 200);
    for dir in ["a", "b"] {
        let one = Filter {
            dir: dir.into(),
            ..Filter::default()
        };
        assert_eq!(index.snapshot(&one, 0, 10).total.tokens.total, 100);
    }
}

#[test]
fn codex_names_follow_replacements_truncation_and_removal() {
    let root = env::temp_dir().join(format!("hmux-names-{}", cache::hash(SystemTime::now())));
    let mut idx = index(&root);
    fs::create_dir_all(&idx.codex).unwrap();
    let path = idx.codex.join("session_index.jsonl");
    let write = |name: &str| {
        fs::write(
            &path,
            format!(r#"{{"id":"session","thread_name":"{name}"}}"#),
        )
        .unwrap();
    };
    write("first");
    idx.scan_titles();
    assert_eq!(idx.titles["session"], "first");
    let initial = idx.titles["session"].as_ptr();
    idx.scan_titles();
    assert_eq!(idx.titles["session"].as_ptr(), initial);
    write("other");
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(10))
        .unwrap();
    drop(file);
    idx.scan_titles();
    assert_eq!(idx.titles["session"], "other");
    fs::write(&path, "").unwrap();
    idx.scan_titles();
    assert!(idx.titles.is_empty());
    write("final");
    idx.scan_titles();
    assert_eq!(idx.titles["session"], "final");
    fs::remove_dir_all(root).unwrap();
    idx.scan_titles();
    assert!(idx.titles.is_empty());
}

#[test]
fn a_warm_index_sees_registry_and_transcript_changes_independently() {
    // HOME is process-wide. Only this instance sees the synthetic transcripts.
    let Ok(dir) = env::var("HUDDLEMUX_TEST_INDEX_HOME") else {
        let home = env::temp_dir().join(format!("hmux-aux-{}", cache::hash(SystemTime::now())));
        fs::create_dir(&home).unwrap();
        let result = std::process::Command::new(env::current_exe().unwrap())
            .args(["--exact", thread::current().name().unwrap()])
            .env_clear()
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("HUDDLEMUX_TEST_INDEX_HOME", &home)
            .env("HUDDLEMUX_NO_CACHE", "1")
            .env("HUDDLEMUX_AGY_BRAIN", home.join("brain"))
            .status()
            .unwrap();
        fs::remove_dir_all(home).unwrap();
        assert!(result.success());
        return;
    };
    let home = Path::new(&dir);
    let mut idx = index(home);
    let path = crate::registry::path(&idx.own);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let row = |id: &str, n: u64| {
        let cwd = json::quote(&dir);
        format!(
            r#"{{"version":1,"profile":"agy","id":"{id}","cwd":{cwd},"name":"{id}","usage":[{{"at":1,"input_tokens":{n}}}]}}"#
        )
    };
    let file = |id: &str| {
        let logs = home.join(format!("brain/{id}/.system_generated/logs"));
        fs::create_dir_all(&logs).unwrap();
        logs.join("transcript.jsonl")
    };
    let response = |n: u64| {
        format!(r#"{{"type":"PLANNER_RESPONSE","step_index":1,"input_tokens":{n},"model":"neon"}}"#)
    };
    let total = |idx: &Index| {
        idx.local
            .iter()
            .map(|log| log.calls[0].tokens.total)
            .collect::<Vec<_>>()
    };
    let alpha = file("alpha");
    let beta = file("beta");
    fs::write(&alpha, response(10)).unwrap();
    fs::write(&beta, "{}\n").unwrap();
    fs::write(&path, format!("{}\n{}", row("alpha", 1), row("beta", 2))).unwrap();
    assert_eq!(idx.scan_with_activity(false).len(), 2);
    assert_eq!(total(&idx), [1, 2]);
    idx.refresh();
    assert_eq!(total(&idx), [10, 2]);
    let calls = idx.local[0].calls.as_ptr();
    idx.refresh();
    assert_eq!(idx.local[0].calls.as_ptr(), calls);
    // The registry may change order while an unrelated transcript is unchanged.
    fs::write(&path, format!("{}\n{}", row("beta", 23), row("alpha", 14))).unwrap();
    idx.refresh();
    assert_eq!(total(&idx), [23, 10]);
    assert_eq!(idx.local[1].calls.as_ptr(), calls);
    fs::write(&beta, response(20)).unwrap();
    idx.refresh();
    assert_eq!(total(&idx), [20, 10]);
    fs::remove_file(&alpha).unwrap();
    assert_eq!(idx.scan_with_activity(true).len(), 1);
    assert_eq!(total(&idx), [20, 14]);
    fs::write(&alpha, response(110)).unwrap();
    idx.refresh();
    assert_eq!(total(&idx), [20, 110]);
    idx.preview();
    assert_eq!(total(&idx), [23, 14]);
    fs::write(&path, "broken").unwrap();
    idx.refresh();
    assert!(idx.local.is_empty() && idx.errors == 1);
    idx.refresh();
    assert_eq!(idx.errors, 1);
    fs::remove_file(&path).unwrap();
    idx.refresh();
    assert!(idx.local.is_empty() && idx.errors == 0);
}

#[test]
fn a_codex_child_is_indexed_but_never_polled_as_a_listed_chat() {
    let home = env::temp_dir().join(format!("hmux-child-{}", cache::hash(SystemTime::now())));
    let day = home.join("codex/sessions/2026/12/26");
    fs::create_dir_all(&day).unwrap();
    let path = day.join("rollout-child.jsonl");
    fs::write(&path,concat!(
        r#"{"timestamp":"2026-12-26T01:20:00.000Z","type":"session_meta","payload":{"id":"child","session_id":"main","cwd":"/proje","thread_source":"subagent"}}"#,"\n",
        r#"{"timestamp":"2026-12-26T01:21:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"Test"}}"#,"\n"
    )).unwrap();
    let mut index = index(&home);
    assert!(index.scan_with_activity(true).is_empty());
    assert_eq!(index.data[&path].1.parent.as_deref(), Some("main"));
    assert!(index.written_to().is_empty());
    assert!(!index.ends.contains_key(&path));
    fs::remove_dir_all(home).unwrap();
}
