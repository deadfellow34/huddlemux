use super::*;
use crate::{json, turns::Watch};
use std::{fs, process::Command};

/// A project with Git, and a home that holds what its turns changed.
struct Place(PathBuf, Turns);
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Place {
    fn new() -> Self {
        // The bridge resolves the project, while its storage comes from the user's home.
        let base = std::env::temp_dir();
        let base = base.join(format!("huddlemux-turn-op-{}", random_code().unwrap()));
        fs::create_dir_all(base.join("proje")).unwrap();
        let place = Self(base.clone(), Turns::at(base.join("ev")));
        fs::write(place.dir().join("oku.txt"), "bir\n").unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &["commit", "-qm", "ilk"],
        ] {
            let mut git = Command::new("git");
            git.args([
                "-c",
                "user.name=d",
                "-c",
                "user.email=d@d",
                "-c",
                "commit.gpgsign=false",
            ]);
            let done = git.args(args).current_dir(place.dir()).output().unwrap();
            assert!(done.status.success());
        }
        place
    }
    fn dir(&self) -> PathBuf {
        self.0.join("proje").canonicalize().unwrap()
    }
    fn write(&self, name: &str, text: &str) {
        fs::write(self.dir().join(name), text).unwrap()
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir().join(name)).unwrap_or_else(|_| "yok".into())
    }
    fn turn(&self, work: impl FnOnce(&Self)) -> String {
        let shelf = self.1.kept.shelf().unwrap();
        let watch = Watch::with(shelf, self.1.kept.store(), &self.dir()).unwrap();
        work(self);
        let (turn, _) = watch.end("claude", "s-1");
        assert!(turn.unknown.is_empty(), "{}", turn.unknown);
        turn.id
    }
    fn ask(&self, request: &str) -> Result<String, String> {
        self.asks(request, true, false)
    }
    fn asks(&self, request: &str, write: bool, busy: bool) -> Result<String, String> {
        let request = format!("{{{request}}}");
        let v = json::parse(request.as_bytes()).unwrap();
        self.1.work(&v, &self.dir(), write, &|| busy)?()
    }
    /// The word for what was looked at.
    fn token(&self, request: &str) -> String {
        let told = self.ask(request).unwrap();
        json::parse(told.as_bytes()).unwrap()["token"]
            .text()
            .to_owned()
    }
}

#[test]
fn a_window_reads_a_turn_and_takes_a_file_of_it_back() {
    let p = Place::new();
    let id = p.turn(|p| {
        p.write("oku.txt", "bir\niki\n");
        p.write("a.txt", "a\n");
    });
    let told = p.ask(&format!(r#""action":"show","turn":"{id}""#)).unwrap();
    let turn = Turn::read(&json::parse(told.as_bytes()).unwrap()).unwrap();
    assert!(turn.kept && turn.files.len() == 2);
    let of = |chat: &str| {
        p.ask(&format!(
            r#""action":"list","provider":"claude","chat":"{chat}""#
        ))
    };
    assert!(of("s-1").unwrap().contains(&id) && of("s-2").unwrap().contains(r#""turns":[]"#));
    let patch = format!(r#""action":"patch","turn":"{id}","path":"oku.txt""#);
    assert!(p.ask(&patch).unwrap().contains("+iki"));
    let look = format!(r#""action":"look","turn":"{id}","path":"oku.txt""#);
    let told = p.ask(&look).unwrap();
    assert!(told.contains(r#""count":1"#) && p.read("oku.txt") == "bir\niki\n");
    let run = format!(r#""action":"run","token":"{}""#, p.token(&look));
    let done = p.ask(&run).unwrap();
    assert!(done.contains(r#""back":["oku.txt"]"#), "{done}");
    assert_eq!(
        (p.read("oku.txt"), p.read("a.txt")),
        ("bir\n".into(), "a\n".into())
    );
    // The state before it can be brought back, and the word is used up.
    assert_eq!(
        Checkpoint::list_in(&p.0.join("ev"), &p.dir())
            .unwrap()
            .len(),
        1
    );
    assert_eq!(p.ask(&run), Err(OLD.into()));
}
#[test]
fn nothing_is_written_without_the_right_or_while_somebody_works() {
    let p = Place::new();
    let id = p.turn(|p| p.write("oku.txt", "iki\n"));
    let look = format!(r#""action":"look","turn":"{id}""#);
    assert_eq!(p.asks(&look, false, false), Err(READ_ONLY.into()));
    let run = format!(r#""action":"run","token":"{}""#, p.token(&look));
    assert_eq!(p.asks(&run, false, false), Err(READ_ONLY.into()));
    assert_eq!(p.asks(&run, true, true), Err(AT_WORK.into()));
    let home = p.0.join("ev");
    let coming = Checkpoint::coming_in(&home, &p.dir()).unwrap();
    assert_eq!(p.ask(&run), Err(COMING.into()));
    drop(coming);
    assert_eq!(p.ask(r#""action":"run","token":"baska""#), Err(OLD.into()));
    assert_eq!(p.read("oku.txt"), "iki\n");
    // A file that changed since the look stays, and so do all others.
    let run = format!(r#""action":"run","token":"{}""#, p.token(&look));
    p.write("oku.txt", "kullanıcı\n");
    assert!(p.ask(&run).is_err() && p.read("oku.txt") == "kullanıcı\n");
}
#[test]
fn some_turns_go_back_in_one_step() {
    let p = Place::new();
    let first = p.turn(|p| p.write("oku.txt", "iki\n"));
    let last = p.turn(|p| p.write("a.txt", "a\n"));
    let look = format!(r#""action":"look","turns":["{first}","{last}","gitmis"]"#);
    let run = format!(r#""action":"run","token":"{}""#, p.token(&look));
    let done = p.ask(&run).unwrap();
    assert_eq!(
        (p.read("oku.txt"), p.read("a.txt")),
        ("bir\n".into(), "yok".into())
    );
    // What it did can be undone by its own name.
    let done = json::parse(done.as_bytes()).unwrap();
    let id = done["turn"]["id"].text();
    let look = format!(r#""action":"look","turn":"{id}""#);
    let run = format!(r#""action":"run","token":"{}""#, p.token(&look));
    p.ask(&run).unwrap();
    assert_eq!(
        (p.read("oku.txt"), p.read("a.txt")),
        ("iki\n".into(), "a\n".into())
    );
}
#[test]
fn keys_and_strange_requests_get_no_answer() {
    let p = Place::new();
    let id = p.turn(|p| {
        p.write(".npmrc", "token=gizli\n");
        p.write("a.txt", "a\n");
    });
    // It is told that the file changed, and nothing of what is in it.
    let told = p.ask(&format!(r#""action":"show","turn":"{id}""#)).unwrap();
    assert!(told.contains(".npmrc") && !told.contains("gizli"));
    let secret = p.ask(&format!(
        r#""action":"patch","turn":"{id}","path":".npmrc""#
    ));
    assert!(secret.unwrap_err().contains("parola"));
    let many = vec![r#""a""#; SEVERAL + 1].join(",");
    for bad in [
        r#""action":"show","turn":"../proje""#,
        r#""action":"show","turn":"""#,
        r#""action":"list","provider":"rm","chat":"s-1""#,
        r#""action":"list","provider":"claude","chat":"../x""#,
        r#""action":"look","turns":[]"#,
        r#""action":"look","turns":["a","../b"]"#,
        r#""action":"sil""#,
        &format!(r#""action":"look","turns":[{many}]"#),
        &format!(r#""action":"patch","turn":"{id}","path":"""#),
        &format!(r#""action":"patch","turn":"{id}","path":"../gizli""#),
    ] {
        assert_eq!(p.ask(bad), Err(BAD.into()), "{bad}");
    }
    assert_eq!(p.ask(r#""action":"show","turn":"yok-1""#), Err(LATE.into()));
}
#[test]
fn the_program_does_not_end_while_files_are_written() {
    let p = Place::new();
    let id = p.turn(|p| p.write("oku.txt", "iki\n"));
    let token = p.token(&format!(r#""action":"look","turn":"{id}""#));
    let run = format!(r#"{{"action":"run","token":"{token}"}}"#);
    let v = json::parse(run.as_bytes()).unwrap();
    let work = p.1.work(&v, &p.dir(), true, &|| false).unwrap();
    let late = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        work().unwrap()
    });
    // The window is gone, and with it the connection.
    drop(Turns::clone_of(&p.1));
    assert_eq!(p.read("oku.txt"), "bir\n");
    late.join().unwrap();
}
#[test]
fn the_lines_of_a_key_file_do_not_come_with_the_name_of_its_folder() {
    let p = Place::new();
    p.write("ayar", "bir\n");
    let id = p.turn(|p| {
        fs::remove_file(p.dir().join("ayar")).unwrap();
        fs::create_dir(p.dir().join("ayar")).unwrap();
        p.write("ayar/.npmrc", "//registry/:_authToken=gizli\n");
        p.write("oku.txt", "iki\n")
    });
    let patch = |path: &str| {
        p.ask(&format!(
            r#""action":"patch","turn":"{id}","path":"{path}""#
        ))
    };
    for path in ["ayar", "ayar/.npmrc"] {
        assert!(
            patch(path).is_err_and(|why| !why.contains("gizli")),
            "{path}"
        );
    }
    assert!(patch("oku.txt").unwrap().contains("+iki"));
}
