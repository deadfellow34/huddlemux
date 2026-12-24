use super::*;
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
