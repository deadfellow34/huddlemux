use super::*;
use crate::json;
use std::{env, io::Write};
mod accounts;
mod agents;
mod partial;
mod silent;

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
fn a_call_has_the_same_price_in_every_usage_total() {
    let now = 1_797_752_520;
    let model = "gpt-6.2-astra";
    let tokens = Tokens {
        input: 300_000,
        read: 1_000,
        output: 200,
        total: 300_200,
        ..Default::default()
    };
    let call = |at, model: &str| crate::model::Call {
        at,
        model: model.into(),
        key: None,
        tokens,
    };
    let mut main = Log::empty(Provider::Codex);
    main.id = "main".into();
    main.calls.push(call(now - 40 * time::DAY, model));
    main.calls.push(call(now, ""));
    let mut agent = Log::empty(Provider::Codex);
    agent.parent = Some(main.id.clone());
    agent.calls.push(call(now, model));
    let index = Index::of(vec![main, agent]);
    let filter = Filter {
        all: true,
        ..Default::default()
    };
    let report = index.snapshot(&filter, 7, now);
    let session = &report.sessions[0];
    let cost = crate::hud::estimate(model, tokens).unwrap();
    for stats in [
        session.period,
        report.total,
        report.by_provider[&Provider::Codex],
        report.subscription,
        report.daily[&(time::since(now, 1), Provider::Codex)],
    ] {
        assert_eq!((stats.count, stats.usd, stats.unpriced), (2, cost, true));
    }
    let priced = report.by_model[&(Provider::Codex, model)];
    assert_eq!(
        (priced.usd, priced.unpriced, priced.sub),
        (cost, false, tokens.total)
    );
    assert!(report.by_model[&(Provider::Codex, "bilinmiyor")].unpriced);
    assert_eq!(session.usage.usd, 2. * cost);
    assert_eq!(session.usage.sub, tokens.total);
    assert_eq!(report.total.sub, tokens.total);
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

#[test]
#[ignore = "offline idle activity benchmark"]
fn bench_idle_with_subagents() {
    let home = env::temp_dir().join(format!("huddlemux-idle-{}", cache::hash(SystemTime::now())));
    for n in 0..30 {
        let project = home.join(format!("claude/projects/p-{n}"));
        let children = project.join("a/subagents");
        fs::create_dir_all(&children).unwrap();
        fs::write(project.join("a.jsonl"), "{}\n").unwrap();
        for j in 0..20 {
            fs::write(children.join(format!("child-{j}.jsonl")), "{}\n").unwrap();
        }
    }
    let mut idx = index(&home);
    assert_eq!(idx.logs().0.len(), 630);
    idx.pulse();
    let mut samples = Vec::new();
    for _ in 0..31 {
        let start = std::time::Instant::now();
        let pulse = idx.pulse();
        samples.push(start.elapsed().as_micros());
        assert!(pulse.grown.is_none());
    }
    samples.sort_unstable();
    println!("30 projects, 600 child logs median_us={}", samples[15]);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn activity_walk_skips_only_logs_with_a_parent() {
    let home = env::temp_dir().join(format!("huddlemux-walk-{}", cache::hash(SystemTime::now())));
    let paths = [
        "claude/projects/project/s.jsonl",
        "claude/projects/project/s/subagents/one.jsonl",
        "claude/projects/project/s/subagents/deeper/two.jsonl",
        "claude/projects/another/task.jsonl",
        "codex/sessions/2026/12/27/session.jsonl",
    ];
    for path in paths {
        let file = home.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "{}\n").unwrap();
    }
    let idx = index(&home);
    let all = idx.logs().0;
    assert_eq!(all.len(), 5);
    let parents = |logs: Vec<FileInfo>| {
        let mut names: Vec<_> = logs
            .into_iter()
            .filter(|f| f.parent.is_none())
            .map(|f| f.path)
            .collect();
        names.sort();
        names
    };
    let (active, errors) = idx.logs_with_children::<false>();
    assert_eq!((active.len(), errors), (3, 0));
    assert_eq!(parents(active), parents(all));
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn codex_chat_ledger_matches_index_including_separate_child_records() {
    let home = env::temp_dir().join(format!("hmux-count-{}", cache::hash(SystemTime::now())));
    let sessions = home.join("codex/sessions");
    fs::create_dir_all(&sessions).unwrap();
    let log = sessions.join("rollout-root.jsonl");
    fs::write(&log,r#"{"timestamp":"2026-12-20T10:01:00Z","type":"session_meta","payload":{"id":"root","cwd":"/tmp/demo","source":"cli"}}
{"timestamp":"2026-12-20T10:01:01Z","type":"event_msg","payload":{"type":"user_message","message":"probe"}}
{"timestamp":"2026-12-20T10:01:02Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":90,"cached_input_tokens":30,"output_tokens":10,"total_tokens":100}}}}
"#).unwrap();
    let child = sessions.join("rollout-child.jsonl");
    fs::write(&child,r#"{"timestamp":"2026-12-20T10:01:03Z","type":"session_meta","payload":{"id":"child","session_id":"root","source":{"subagent":{"thread_spawn":{"parent_thread_id":"root"}}},"cwd":"/tmp/demo"}}
{"timestamp":"2026-12-20T10:01:04Z","type":"token_usage_record","payload":{"thread_id":"child","response_id":"call","model":"helper","usage":{"input_tokens":30,"output_tokens":10}}}
"#).unwrap();
    let mut idx = index(&home);
    let mut chat = crate::chat::Chat::new(Provider::Codex, None).unwrap();
    chat.id = Some("root".into());
    let mut ledgers = crate::archive::ledger::Ledgers::default();
    // Read the same data twice, then append one duplicate and one new record.
    for expected in [140, 140, 180] {
        if expected == 180 {
            let mut append = std::fs::OpenOptions::new()
                .append(true)
                .open(&child)
                .unwrap();
            for id in ["call", "later"] {
                writeln!(append, r#"{{"timestamp":"2026-12-20T10:01:05Z","type":"token_usage_record","payload":{{"thread_id":"child","response_id":"{id}","model":"helper","usage":{{"input_tokens":30,"output_tokens":10}}}}}}"#).unwrap();
            }
        }
        // Read complete logs without touching the user's on-disk index.
        for file in idx.logs().0 {
            let log = parse::read(&file.path, file.provider, 0, None, None, false).unwrap();
            idx.data.insert(file.path, (file.stamp, log));
        }
        let report = idx.snapshot(
            &Filter {
                all: true,
                ..Default::default()
            },
            30,
            1798200000,
        );
        let ledger = ledgers
            .read(&log, &chat, std::time::Duration::from_secs(2))
            .unwrap();
        assert!(ledger.whole);
        assert_eq!(report.sessions[0].usage.tokens.total, expected);
        assert_eq!(ledger.stats, report.sessions[0].usage);
        assert_eq!(ledger.stats.tokens.read, 30);
        assert_eq!(ledger.stats.sub, expected - 100);
        assert_eq!(ledger.agents, 1);
        assert_eq!(ledger.turns[0].stats, ledger.stats);
        let wire = crate::remote::bridge::ledger::encode(&ledger);
        let decoded = crate::remote::bridge::ledger::decode(&json::parse(wire.as_bytes()).unwrap());
        assert_eq!(decoded, Some(ledger));
    }
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn codex_descendants_without_session_ids_follow_parent_links_in_both_views() {
    let home = env::temp_dir().join(format!("hmux-tree-{}", cache::hash(SystemTime::now())));
    let sessions = home.join("codex/sessions/2022/01/01");
    fs::create_dir_all(&sessions).unwrap();
    let root = sessions.join("rollout-root.jsonl");
    fs::write(&root,concat!(
        r#"{"timestamp":"2022-01-01T10:00:00Z","type":"session_meta","payload":{"id":"root","cwd":"/tmp/demo","source":"cli"}}"#,"\n",
        r#"{"timestamp":"2022-01-01T10:01:00Z","type":"event_msg","payload":{"type":"user_message","message":"probe"}}"#,"\n"
    )).unwrap();
    let add = |id: &str, parent: &str, when: &str| {
        fs::write(sessions.join(format!("rollout-{id}.jsonl")),format!(
            r#"{{"type":"session_meta","payload":{{"id":"{id}","source":{{"subagent":{{"thread_spawn":{{"parent_thread_id":"{parent}"}}}}}}}}}}
{{"timestamp":"2022-01-01T10:01:{when}Z","type":"token_usage_record","payload":{{"thread_id":"{id}","response_id":"response-{id}","usage":{{"input_tokens":10}}}}}}
"#)).unwrap();
    };
    add("z", "b", "05");
    add("b", "a", "04");
    add("cycle-x", "cycle-y", "06");
    add("cycle-y", "cycle-x", "07");
    let mut chat = crate::chat::Chat::new(Provider::Codex, None).unwrap();
    chat.id = Some("root".into());
    let mut ledgers = crate::archive::ledger::Ledgers::default();
    for expected in [0, 3, 3] {
        if expected > 0 && !sessions.join("rollout-a.jsonl").exists() {
            // The parent arrives after its descendants. The latter are newer
            // and therefore sorted first in both the index and ledger scan.
            add("a", "root", "03");
        }
        let mut idx = index(&home);
        for file in idx.logs().0 {
            let log = parse::read(&file.path, file.provider, 0, None, None, false).unwrap();
            idx.data.insert(file.path, (file.stamp, log));
        }
        let report = idx.snapshot(
            &Filter {
                all: true,
                ..Default::default()
            },
            0,
            1798200000,
        );
        let ledger = ledgers
            .read(&root, &chat, std::time::Duration::from_secs(2))
            .unwrap();
        let session = &report.sessions[0];
        assert_eq!(
            (ledger.agents, session.agents),
            (expected, expected as usize)
        );
        assert_eq!(ledger.stats, session.usage);
        assert_eq!(ledger.stats.sub, expected * 10);
        assert_eq!(ledger.stats.tokens.total, expected * 10);
        assert!(ledger.whole);
    }
    fs::remove_dir_all(home).unwrap();
}
