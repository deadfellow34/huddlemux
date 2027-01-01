//! Chats that were opened and in which nobody ever said a word.
use super::*;

/// The names that a list shows, with or without the silent chats.
fn names(index: &Index, silent: bool) -> Vec<String> {
    let all = Filter {
        all: true,
        silent,
        ..Default::default()
    };
    let report = index.snapshot(&all, 0, time::now());
    let name = |s: &Session| match &s.log.source {
        crate::connection::Source::Remote(id) => id.clone(),
        _ => s.log.id.clone(),
    };
    let mut names: Vec<_> = report.sessions.iter().map(name).collect();
    names.sort();
    names
}

#[test]
fn a_chat_without_a_word_is_not_listed() {
    // The folders of the assistants are process-wide.
    let Ok(dir) = env::var("HUDDLEMUX_TEST_SILENT_HOME") else {
        let home = env::temp_dir().join(format!("hmux-silent-{}", cache::hash(SystemTime::now())));
        fs::create_dir(&home).unwrap();
        let result = std::process::Command::new(env::current_exe().unwrap())
            .args(["--exact", thread::current().name().unwrap()])
            .env_clear()
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("HUDDLEMUX_HOME", home.join("ortak"))
            .env("HUDDLEMUX_TEST_SILENT_HOME", &home)
            .env("HUDDLEMUX_NO_CACHE", "1")
            .env("HUDDLEMUX_AGY_BRAIN", home.join("brain"))
            .status()
            .unwrap();
        fs::remove_dir_all(home).unwrap();
        assert!(result.success());
        return;
    };
    let home = Path::new(&dir);
    let cwd = json::quote(&dir);
    let write = |path: PathBuf, text: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    };
    let mut idx = index(home);
    let row = |profile: &str, id: &str, name: &str, usage: &str| {
        format!(
            r#"{{"version":1,"profile":"{profile}","id":"{id}","cwd":{cwd},"at":5,"model":"neon","name":"{name}","usage":[{usage}]}}"#
        )
    };
    let rows = [
        // Its models were looked at, and that was all.
        row("agy", "menus", "", ""),
        row("agy", "system", "", ""),
        // The name comes late or never, and so do the tokens of an answer that was stopped.
        row("agy", "asked", "", ""),
        row("agy", "named", "Kargo", ""),
        row("agy", "used", "", r#"{"at":1,"input_tokens":5}"#),
        // Of other assistants nobody knows here whether something was said.
        row("opencode", "other", "", ""),
    ];
    let registry = crate::registry::path(&idx.own);
    write(registry.clone(), &rows.join("\n"));
    let log = |id: &str| {
        home.join(format!(
            "brain/{id}/.system_generated/logs/transcript.jsonl"
        ))
    };
    let said = |source: &str, kind: &str| {
        format!(r#"{{"step_index":0,"source":"{source}","type":"{kind}","content":"Selam"}}"#)
            + "\n"
    };
    write(log("system"), &said("SYSTEM", "SYSTEM_MESSAGE"));
    write(log("asked"), &said("USER_EXPLICIT", "USER_INPUT"));

    let claude = |id: &str, more: &str| {
        let path = home.join(format!("claude/projects/-proje/{id}.jsonl"));
        let row = format!(
            r#"{{"sessionId":"{id}","cwd":{cwd},"timestamp":"2026-12-20T07:40:00.000Z",{more}}}"#
        );
        write(path, &(row + "\n"))
    };
    claude("c-empty", r#""type":"system","subtype":"init""#);
    claude(
        "c-asked",
        r#""type":"user","message":{"role":"user","content":"Merhaba"}"#,
    );
    let codex = |id: &str, more: &str| {
        let path = home.join(format!("codex/sessions/2026/12/20/rollout-{id}.jsonl"));
        let head = format!(
            r#"{{"timestamp":"2026-12-20T07:40:00Z","type":"session_meta","payload":{{"id":"{id}","cwd":{cwd}}}}}"#
        );
        write(path, &format!("{head}\n{more}\n"))
    };
    codex("x-empty", "");
    codex(
        "x-asked",
        r#"{"timestamp":"2026-12-20T07:40:01Z","type":"event_msg","payload":{"type":"user_message","message":"Merhaba"}}"#,
    );
    let told = ["asked", "c-asked", "named", "other", "used", "x-asked"];
    for full in [false, true] {
        idx.scan_with_activity(full);
        assert_eq!(names(&idx, false), told);
        // Whoever has such a chat open still finds it.
        let all = names(&idx, true);
        assert_eq!(all.len(), told.len() + 2);
        assert!(all.contains(&"menus".into()) && all.contains(&"system".into()));
    }
    // Without a name of its own it is called by the first words, as in every other assistant.
    let named = |idx: &Index, id: &str| {
        let of =
            |log: &&Log| matches!(&log.source, crate::connection::Source::Remote(r) if r == id);
        idx.local.iter().find(of).unwrap().title.clone()
    };
    assert_eq!(named(&idx, "asked"), "Selam");
    assert_eq!(named(&idx, "named"), "Kargo");
    assert!(named(&idx, "menus").is_empty() && named(&idx, "used").is_empty());
    // One that is open right now is listed, and so is one whose first question has just gone.
    let agy = crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity);
    let open = crate::system::session_lock(agy, "menus").unwrap();
    assert!(names(&idx, false).contains(&"menus".into()));
    drop(open);
    assert_eq!(names(&idx, false), told);
    write(log("menus"), &said("USER_EXPLICIT", "USER_INPUT"));
    idx.preview();
    assert!(names(&idx, false).contains(&"menus".into()));
    // Without the folder of its logs nothing is known.
    fs::remove_dir_all(home.join("brain")).unwrap();
    idx.preview();
    assert_eq!(names(&idx, false).len(), told.len() + 2);
}
