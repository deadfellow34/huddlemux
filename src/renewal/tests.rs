use super::*;

#[test]
fn only_three_programs_with_words_of_our_own_can_be_named() {
    for (bin, words) in [
        ("claude", ["update"]),
        ("codex", ["update"]),
        ("agy", ["update"]),
    ] {
        assert_eq!(way(bin).unwrap().1, words);
    }
    for bin in [
        "",
        "opencode",
        "copilot",
        "bash",
        "Claude",
        "claude update",
        "claude;id",
        "../claude",
        "/usr/bin/claude",
        "claude\n",
        "--help",
    ] {
        assert_eq!(
            renew(bin, Path::new(""), false).unwrap_err(),
            UNKNOWN,
            "{bin}"
        );
    }
}
#[test]
fn a_request_needs_the_right_to_write_and_a_program_that_rests() {
    let ask = |text: &str, write, used| {
        let v = json::parse(text.as_bytes()).unwrap();
        answer(&v, Path::new(""), write, used).unwrap_err()
    };
    let renew = r#"{"action":"renew","bin":"claude"}"#;
    assert!(ask(renew, false, false).contains("Salt okunur"));
    assert_eq!(ask(renew, true, true), USED);
    // Nobody hands over words, a place or another program.
    let more = r#"{"action":"renew","bin":"sh","command":"id","args":["-c","id"],"dir":"/"}"#;
    assert_eq!(ask(more, true, false), UNKNOWN);
    assert_eq!(ask(r#"{"action":"install"}"#, true, false), UNKNOWN);
}
#[test]
fn versions_are_read_and_compared_as_numbers() {
    let read = |told| number(told).unwrap_or_default();
    assert_eq!(read("codex-cli 0.180.0"), "0.180.0");
    assert_eq!(read("2.1.358 (Claude Code)"), "2.1.358");
    assert_eq!(read("1.6.5"), "1.6.5");
    assert_eq!(read("v1.2.3-rc.1"), "1.2.3-rc.1");
    for odd in [
        "",
        "codex",
        "1.2",
        "1.2.3.4",
        "a.b.c",
        "<b>1.2</b>",
        "-1.2.3",
    ] {
        assert_eq!(read(odd), "", "{odd}");
    }
    assert!(later("0.181.0", "0.180.9") && later("1.0.0", "1.0.0-rc.1"));
    assert!(!later("0.9.0", "0.10.0") && !later("1.0.0", "1.0.0") && !later("1.0.0", ""));
}
#[test]
fn what_codex_knows_is_only_a_number() {
    let file = env::temp_dir().join(format!("hmux-version-{}.json", std::process::id()));
    let told = |text: &str| {
        fs::write(&file, text).unwrap();
        heard_in(&file)
    };
    let good = r#"{"latest_version":"0.181.0","last_checked_at":"2026-12-28T10:00:00Z"}"#;
    assert_eq!(told(good).as_deref(), Some("0.181.0"));
    for odd in [
        "",
        "{}",
        r#"{"latest_version":7}"#,
        r#"{"latest_version":"yarın"}"#,
        &format!(
            r#"{{"latest_version":"0.181.0","x":"{}"}}"#,
            "x".repeat(5000)
        ),
    ] {
        assert_eq!(told(odd), None);
    }
    fs::remove_file(&file).unwrap();
    assert_eq!(heard_in(&file), None);
}
#[test]
fn the_last_lines_are_kept_as_plain_words() {
    let mut said = Said::default();
    said.hear(b"\x1b[32mBak\xc4\xb1l\xc4\xb1yor\x1b[0m\r\n\r\n");
    // A bar that is written over and over is one line.
    said.hear(b"%1\r%50\r%100\n");
    said.hear(concat!("token=ghp_", "0123456789012345678901234567890123ab\n").as_bytes());
    said.hear("a".repeat(100_000).as_bytes());
    let words = said.words();
    let lines: Vec<_> = words.lines().collect();
    assert_eq!(lines[..2], ["Bakılıyor", "%100"]);
    assert!(!words.contains("ghp_0123456789"), "{words}");
    assert_eq!(lines.last().unwrap().chars().count(), LINE);
    // A key at the place where a long line is cut.
    let mut said = Said::default();
    let key = format!("ghp_{}", "a1B2".repeat(9));
    said.hear(format!("{} {key}", "x".repeat(LINE - 20)).as_bytes());
    assert!(!said.words().contains("ghp_a1B2"));
    let mut said = Said::default();
    (0..100).for_each(|n| said.hear(format!("{n}\n").as_bytes()));
    let words = said.words();
    assert_eq!(words.lines().count(), LINES);
    assert!(words.ends_with("\n99"));
}
#[cfg(unix)]
#[test]
fn the_program_gets_our_words_and_nothing_to_read() {
    use std::os::unix::fs::PermissionsExt;
    let at = env::temp_dir().join(format!("hmux-renewal-{}", std::process::id()));
    fs::create_dir_all(&at).unwrap();
    let at = at.canonicalize().unwrap();
    let program = |text: &str| {
        let file = at.join("codex");
        fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        LaunchSpec::given(&file)
    };
    let place = env::temp_dir().canonicalize().unwrap();
    let go = |spec: &LaunchSpec, limit| run(spec, &["update"], &place, limit);
    let long = Duration::from_secs(20);
    let spec = program(r#"echo "$# $1"; read x || echo boş; echo sorun >&2"#);
    let (ended, said) = go(&spec, long).unwrap();
    assert!(ended && said.contains("1 update") && said.contains("boş") && said.contains("sorun"));
    let (ended, said) = go(&program("echo olmadı; exit 3"), long).unwrap();
    assert_eq!((ended, said.as_str()), (false, "olmadı"));
    // One that leaves a helper behind which goes on writing is over all the same.
    let start = Instant::now();
    let chatty = program("(for i in 1 2 3 4 5 6 7 8; do echo $i; sleep 0.5; done) & exit 0");
    assert!(go(&chatty, long).unwrap().0);
    assert!(start.elapsed() < Duration::from_secs(3));
    // One that never ends is stopped with all that it started.
    let mark = at.join("late");
    let spec = program(&format!("(sleep 2; touch '{}') & sleep 30", mark.display()));
    let start = Instant::now();
    let why = go(&spec, Duration::from_millis(300)).unwrap_err();
    assert!(why.contains("çok uzun") && start.elapsed() < Duration::from_secs(5));
    thread::sleep(Duration::from_millis(2300));
    assert!(!mark.exists());
    fs::remove_dir_all(at).unwrap();
}
#[test]
fn a_window_hears_how_each_program_stands() {
    let all = [Standing {
        bin: "codex".into(),
        installed: true,
        version: "0.180.0".into(),
        newer: "0.181.0".into(),
    }];
    let told = encode(&all);
    let v = json::parse(told.as_bytes()).unwrap();
    let row = &v["assistants"].items()[0];
    assert_eq!(row["bin"].text(), "codex");
    assert!(row["installed"].yes());
    assert_eq!(row["version"].text(), "0.180.0");
    assert_eq!(row["newer"].text(), "0.181.0");
}
#[test]
fn whoever_ends_waits_for_an_update() {
    let run = Run::begins();
    assert!(runs());
    let start = Instant::now();
    let other = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        drop(run)
    });
    finish();
    assert!(start.elapsed() >= Duration::from_millis(300));
    other.join().unwrap();
}
