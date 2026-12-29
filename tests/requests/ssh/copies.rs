//! A chat over SSH goes on in a copy of its project, which is a project of its own there.
use super::beside::{ASKED, BEGUN, play, repository, text};
use super::*;

const HELLO: &str = r#","features":["asks","own-turns-v1"]"#;
const OP: &str = huddlemux_core::remote::bridge::copies::FEATURE;

/// One word of an answer.
fn word(told: &str, key: &str) -> String {
    let v = json::parse(told.as_bytes()).expect(told);
    assert!(v[key].exists(), "{told}");
    v[key].text().to_owned()
}

#[test]
fn a_copy_is_a_project_of_its_own_until_it_is_taken_away() {
    let f = play(&[&[BEGUN, &text("Bitti"), ASKED]]);
    let dir = f.0.join("proje");
    fs::write(dir.join("oku.txt"), "bir\n").unwrap();
    let git = repository(&dir);
    git(&["add", "."]);
    git(&["commit", "-qm", "iki"]);
    let mut home = Client::open(&f, HELLO);
    let make = r#""action":"make","copy":"k1","words":"Kargo takibi""#;
    let made = home.beside(OP, make);
    let copy = PathBuf::from(word(&made, "dir"));
    assert!(copy.join("oku.txt").exists() && copy != dir, "{made}");
    home.beside(OP, r#""action":"keep","copy":"k1""#);

    // The connection that made it may go. The newest project is the first one of the list.
    home.hangs_up();
    let mut c = Client::open(&f, HELLO);
    assert_eq!(c.project, word(&made, "project"));
    c.ask("claude", "");
    c.end();
    // Something was made there, so the copy stays.
    fs::write(copy.join("yeni.txt"), "x").unwrap();
    let prepare = format!(
        r#""action":"prepare","dir":{}"#,
        quote(&copy.to_string_lossy())
    );
    assert!(c.beside(OP, &prepare).contains("yeni.txt"));
    fs::remove_file(copy.join("yeni.txt")).unwrap();
    let token = word(&c.beside(OP, &prepare), "token");
    let clear = format!(r#""action":"clear","token":"{token}""#);
    c.call("grant", r#","write":false"#, ok);
    assert!(c.beside(OP, &clear).starts_with("Salt okunur"));
    c.call("grant", r#","write":true"#, ok);
    let told = word(&c.beside(OP, &clear), "words");
    assert!(told.contains("kargo-takibi dalı duruyor"), "{told}");
    assert!(!copy.exists());
    c.hangs_up();
    let c = Client::open(&f, HELLO);
    assert_ne!(c.project, word(&made, "project"));
}
/// Codex finds a chat from another folder as well. No other chat of this computer comes along.
#[test]
fn a_chat_of_codex_goes_on_in_a_copy_of_its_project() {
    let f = Fixture::new("");
    let dir = f.0.join("proje");
    let _git = repository(&dir);
    let logs = f.0.join(".codex/sessions/2026/12/20");
    fs::create_dir_all(&logs).unwrap();
    for (id, of) in [("eski", dir.clone()), ("yabanci", f.0.clone())] {
        let meta = format!(
            r#"{{"timestamp":"2026-12-20T10:00:00Z","type":"session_meta","payload":{{"id":"{id}","cwd":{}}}}}"#,
            quote(&of.to_string_lossy())
        );
        let name = format!("rollout-2026-12-20T10-00-00-{id}.jsonl");
        fs::write(logs.join(name), meta + "\n").unwrap();
    }
    let new =
        |id: &str, whole| format!(r#","provider":"codex","from":"{id}","at":null,"whole":{whole}"#);
    let refused = |v: &Value<'_>| v["error"].exists();
    let mut home = Client::open(&f, HELLO);
    assert!(home.call("new", &new("eski", false), refused));
    home.beside(OP, r#""action":"make","copy":"k1","words":"is""#);
    let mut c = Client::open(&f, HELLO);
    assert_ne!(c.project, home.project);
    assert!(!c.call("new", &new("eski", true), refused));
    assert!(c.call("new", &new("yabanci", true), refused));
    assert!(c.call("new", &new("yok", true), refused));
    assert!(c.call(
        "new",
        &new("eski", true).replace("codex", "claude"),
        refused
    ));
}
