use super::super::{Project, Root, files, worker::Slot};
use super::{
    super::registered_in,
    told::{Going, Made, read_look, read_rows, read_start},
    *,
};
use crate::{connection::Connection, json, remote::sessions::Board, time};
use std::{fs, process::Command};

/// A project with Git, and a home where the open projects are listed.
struct Place(PathBuf, Copies);
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Place {
    fn new() -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = base.join(format!("huddlemux-copy-op-{}", random_code().unwrap()));
        fs::create_dir_all(base.join("proje")).unwrap();
        let place = Self(base.clone(), Copies::at(base.join("ev")));
        fs::write(place.dir().join("oku.txt"), "bir\n").unwrap();
        for args in ["init -q -b main", "add .", "commit -qm ilk"] {
            place.git(&place.dir(), args);
        }
        register_in(&base.join("ev"), &place.dir(), true).unwrap();
        place
    }
    fn git(&self, dir: &Path, args: &str) {
        let own = "-c user.name=d -c user.email=d@d -c commit.gpgsign=false";
        let all = own.split(' ').chain(args.split(' '));
        let done = Command::new("git").args(all).current_dir(dir).output();
        assert!(done.unwrap().status.success(), "{args}");
    }
    fn dir(&self) -> PathBuf {
        self.0.join("proje")
    }
    fn open(&self, dir: &Path) -> bool {
        registered_in(&self.0.join("ev"), dir)
    }
    fn asks(&self, request: &str, write: bool, busy: bool) -> Result<String> {
        let request = format!("{{{request}}}");
        let v = json::parse(request.as_bytes()).unwrap();
        let at_work = |_: &Path| busy;
        self.1.work(&v, &self.dir(), write, None, &at_work)?()
    }
    fn ask(&self, request: &str) -> Result<String> {
        self.asks(request, true, false)
    }
    fn read<T>(&self, request: &str, how: impl FnOnce(&Value<'_>) -> T) -> T {
        let told = self.ask(request).unwrap();
        how(&json::parse(told.as_bytes()).unwrap())
    }
    fn make(&self, more: &str) -> Made {
        let ask = format!(r#""action":"make","copy":"k1","words":"Ödeme hatası"{more}"#);
        self.read(&ask, Made::read).unwrap()
    }
}
fn quoted(dir: &Path) -> String {
    quote(&dir.to_string_lossy())
}

#[test]
fn a_copy_is_made_with_the_open_work_and_can_be_entered() {
    let p = Place::new();
    fs::write(p.dir().join("oku.txt"), "bir\niki\n").unwrap();
    let (start, _) = p.read(r#""action":"start""#, read_start);
    assert_eq!((start.here.as_deref(), start.comes), (Some("main"), 1));
    let ask = r#""action":"look","words":"Ödeme hatası""#;
    let (seen, whole) = p.read(ask, read_look).unwrap();
    assert!(!whole && seen.loose.is_ok_and(|loose| loose.files == 1));

    let made = p.make(r#","work":true"#);
    assert_eq!((&made.dir, &made.branch), (&seen.dir, &seen.branch));
    assert_eq!(made.branch, "odeme-hatasi");
    assert_eq!(made.lost, Vec::<String>::new());
    let text = fs::read_to_string(made.dir.join("oku.txt")).unwrap();
    assert_eq!(text, "bir\niki\n");
    let roots = roots_in(&p.0.join("ev")).unwrap();
    let root = roots.iter().find(|root| root.id == made.project).unwrap();
    assert_eq!(root.dir, made.dir.canonicalize().unwrap());
    let (home, rows) = p.read(r#""action":"list""#, read_rows).unwrap();
    assert_eq!(home.canonicalize().unwrap(), p.dir());
    assert_eq!((rows.len(), rows[0].open), (1, Some(1)));
    // From the copy it is seen where it comes from.
    let v = json::parse(br#"{"action":"place"}"#).unwrap();
    let told = p.1.at_once(&v, &made.dir, false).unwrap();
    let place = told::Place::read(&json::parse(told.as_bytes()).unwrap());
    assert!(place.under);
    assert_eq!(place.home.unwrap().canonicalize().unwrap(), p.dir());
    assert!(
        roots
            .iter()
            .any(|r| r.dir == p.dir() && Some(&r.id) == place.project.as_ref())
    );
}
#[test]
fn a_copy_that_nobody_wants_goes_with_its_branch() {
    for gone in ["drop", "hangs up", "kept"] {
        let mut p = Place::new();
        let made = p.make("");
        // The registry keeps canonical paths. Remember this one before
        // deletion, so a stale entry cannot look like a successful close.
        let registered = made.dir.canonicalize().unwrap();
        match gone {
            "drop" => drop(p.ask(r#""action":"drop","copy":"k1""#).unwrap()),
            "kept" => {
                p.ask(r#""action":"keep","copy":"k1""#).unwrap();
                p.1 = Copies::default()
            }
            _ => p.1 = Copies::default(),
        }
        let stays = gone == "kept";
        assert_eq!(made.dir.exists(), stays, "{gone}");
        assert_eq!(p.open(&registered), stays, "{gone}");
        assert!(p.open(&p.dir()));
    }
}
#[test]
fn a_copy_goes_after_a_look_and_only_when_nobody_works_there() {
    let p = Place::new();
    let made = p.make("");
    let registered = made.dir.canonicalize().unwrap();
    let ask = format!(r#""action":"prepare","dir":{}"#, quoted(&made.dir));
    let going = p.read(&ask, Going::read).unwrap();
    assert_eq!(going.branch.as_deref(), Some("odeme-hatasi"));
    let clear = |token: &str| format!(r#""action":"clear","token":"{token}""#);
    assert_eq!(p.asks(&clear(&going.token), true, true), Err(BUSY.into()));
    // The word is good for one try.
    assert_eq!(p.ask(&clear(&going.token)), Err(OLD.into()));
    let going = p.read(&ask, Going::read).unwrap();
    let told = p.ask(&clear(&going.token)).unwrap();
    assert!(told.contains("odeme-hatasi dalı duruyor"), "{told}");
    assert!(!made.dir.exists() && !p.open(&registered) && p.open(&p.dir()));
    // Open work keeps it.
    let made = p.make("");
    fs::write(made.dir.join("yeni.txt"), "x").unwrap();
    let ask = format!(r#""action":"prepare","dir":{}"#, quoted(&made.dir));
    assert!(p.ask(&ask).unwrap_err().contains("yeni.txt"));
}
#[test]
fn a_window_reaches_no_other_folder_and_needs_the_permission() {
    let p = Place::new();
    let other = p.0.join("baska");
    fs::create_dir_all(&other).unwrap();
    for dir in [&other, &p.dir(), &p.0, &p.dir().join("../baska")] {
        for action in ["enter", "prepare"] {
            let ask = format!(r#""action":"{action}","dir":{}"#, quoted(dir));
            assert_eq!(p.ask(&ask), Err(STRANGE.into()), "{action} {dir:?}");
        }
        assert!(!p.open(dir) || *dir == p.dir());
    }
    let made = p.make("");
    let registered = made.dir.canonicalize().unwrap();
    p.1.0.close(&registered).unwrap();
    let enter = format!(r#""action":"enter","dir":{}"#, quoted(&made.dir));
    for action in [
        &enter,
        r#""action":"make","copy":"k2""#,
        r#""action":"drop","copy":"k1""#,
        r#""action":"clear","token":"x""#,
    ] {
        assert_eq!(p.asks(action, false, false), Err(READ_ONLY.into()));
    }
    assert!(!p.open(&registered));
    p.ask(&enter).unwrap();
    assert!(p.open(&registered));
    let odd = [
        r#""action":"make","copy":"../k""#,
        r#""action":"make","copy":"k1""#,
        r#""action":"enter","dir":"proje""#,
        r#""action":"what""#,
    ];
    for ask in odd {
        assert_eq!(p.ask(ask), Err(BAD.into()), "{ask}");
    }
}
#[test]
fn a_copy_that_is_given_up_on_its_way_leaves_nothing() {
    let p = Place::new();
    let v = json::parse(br#"{"action":"make","copy":"k1","words":"is"}"#).unwrap();
    let make = p.1.work(&v, &p.dir(), true, None, &|_| false).unwrap();
    p.ask(r#""action":"drop","copy":"k1""#).unwrap();
    assert!(make().is_err());
    let (home, left) = p.read(r#""action":"list""#, read_rows).unwrap();
    assert_eq!(home.canonicalize().unwrap(), p.dir());
    assert!(left.is_empty());
    assert_eq!(roots_in(&p.0.join("ev")).unwrap().len(), 1);
}
#[test]
fn a_copy_that_somebody_works_in_is_not_given_up() {
    let p = Place::new();
    let made = p.make("");
    let registered = made.dir.canonicalize().unwrap();
    let give = r#""action":"drop","copy":"k1""#;
    assert_eq!(p.asks(give, true, true), Err(BUSY.into()));
    assert!(made.dir.exists() && p.open(&registered));
    // Not at the end of the connection either.
    p.1.0.kept().works = Some(|_| true);
    let mut p = p;
    p.1 = Copies::default();
    assert!(made.dir.exists() && p.open(&registered));
}
#[test]
fn a_part_of_a_repository_opens_only_that_part_of_a_copy() {
    let p = Place::new();
    let part = p.dir().join("alt");
    fs::create_dir_all(&part).unwrap();
    fs::write(part.join("a.txt"), "a\n").unwrap();
    p.git(&p.dir(), "add .");
    p.git(&p.dir(), "commit -qm alt");
    p.git(&p.dir(), "worktree add -q ../kopya");
    let copy = p.0.join("kopya");
    let enter = |dir: &Path| {
        let ask = format!(r#"{{"action":"enter","dir":{}}}"#, quoted(dir));
        p.1.at_once(&json::parse(ask.as_bytes()).unwrap(), &part, true)
    };
    assert!(enter(&copy).is_err() && !p.open(&copy));
    enter(&copy.join("alt")).unwrap();
    assert!(p.open(&copy.join("alt")) && !p.open(&copy));
}
#[test]
fn copies_that_were_not_reached_count_as_on_their_way() {
    let p = Place::new();
    for n in 0..AT_ONCE {
        let ask = format!(r#""action":"make","copy":"n{n}","words":"is {n}""#);
        p.ask(&ask).unwrap();
    }
    let more = r#""action":"make","copy":"mehr","words":"is""#;
    assert_eq!(p.ask(more), Err(MANY.into()));
    p.ask(r#""action":"keep","copy":"n0""#).unwrap();
    p.ask(more).unwrap();
}

/// A new connection knows of an agent in the copy only from the log of its chat.
#[test]
fn a_copy_stays_while_a_run_of_a_followed_chat_works_in_it() {
    let shelf = crate::accounts::tests::Place::new("copies-apart");
    let p = Place::new();
    let made = p.make("");
    let now = time::now();
    let stamp = |before: i64| {
        let (at, (y, m, d)) = (now - before, time::civil(time::day(now - before)));
        let (h, min, s) = (at / 3600 % 24, at / 60 % 60, at % 60);
        format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.000Z")
    };
    let (y, m, d) = time::civil(time::day(now));
    let day = format!("codex/sessions/{y:04}/{m:02}/{d:02}");
    let run = shelf.dir.join(day).join("rollout-r1.jsonl");
    fs::create_dir_all(run.parent().unwrap()).unwrap();
    let event = |before: i64, kind: &str| {
        let at = stamp(before);
        format!(
            r#"{{"timestamp":"{at}","type":"event_msg","payload":{{"type":"{kind}","turn_id":"t"}}}}"#
        )
    };
    let (at, place) = (stamp(20), quoted(&made.dir));
    let head = format!(
        r#"{{"timestamp":"{at}","type":"session_meta","payload":{{"id":"r1","timestamp":"{at}","cwd":{place},"originator":"codex_exec","source":"exec"}}}}"#
    );
    fs::write(&run, format!("{head}\n{}\n", event(20, "task_started"))).unwrap();
    let command = quote(&format!("cd {} && codex exec -", made.dir.display()));
    let log = [
        format!(
            r#"{{"type":"user","timestamp":"{}","message":{{"content":"Başlat"}}}}"#,
            stamp(30)
        ),
        format!(
            r#"{{"type":"assistant","timestamp":"{}","message":{{"stop_reason":"tool_use","content":[{{"type":"tool_use","id":"t1","name":"Bash","input":{{"command":{command}}}}}]}}}}"#,
            stamp(25)
        ),
        format!(
            r#"{{"type":"user","timestamp":"{}","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":"0"}}]}}}}"#,
            stamp(15)
        ),
        format!(
            r#"{{"type":"assistant","timestamp":"{}","message":{{"stop_reason":"end_turn","content":[{{"type":"text","text":"Başlattım."}}]}}}}"#,
            stamp(10)
        ),
    ];
    let source = p.0.join("log.jsonl");
    fs::write(&source, log.join("\n") + "\n").unwrap();

    let mut chat = Chat::at(Connection::Claude, p.dir(), None).unwrap();
    chat.source = Some(source);
    let mut project = project(p.dir());
    project.slots.insert(1, Slot::new(chat));
    let ask = json::parse(br#"{"op":"follow","key":1}"#).unwrap();
    let told = project.follow(1, &ask).unwrap();
    assert!(told.contains(r#""outside":true"#), "{told}");
    let clears = |project: &Project| {
        let ask = format!(r#""action":"prepare","dir":{}"#, quoted(&made.dir));
        let token = p.read(&ask, Going::read).unwrap().token;
        let ask = format!(r#"{{"action":"clear","token":"{token}"}}"#);
        let at_work = |dir: &Path| project.apart_below(dir);
        let v = json::parse(ask.as_bytes()).unwrap();
        p.1.work(&v, &p.dir(), true, None, &at_work)?()
    };
    assert_eq!(clears(&project), Err(BUSY.into()));
    // It ends, and the window does not look again.
    let text = fs::read_to_string(&run).unwrap();
    fs::write(&run, format!("{text}{}\n", event(1, "task_complete"))).unwrap();
    clears(&project).unwrap();
    assert!(!made.dir.exists());
}
fn project(dir: PathBuf) -> Project {
    let board = Board::new(dir.clone(), false, false, None).unwrap();
    Project {
        board,
        jobs: Default::default(),
        roads: Default::default(),
        errands: Default::default(),
        files: files::Files::at(dir.join("dosyalar")),
        loans: Default::default(),
        books: Default::default(),
        checks: Default::default(),
        slow: Default::default(),
        leaves: String::new(),
        tree: Default::default(),
        turns: Default::default(),
        copies: Default::default(),
        slots: Default::default(),
        catalog: Default::default(),
        write: true,
        able: Default::default(),
        next: 1_000_000,
        root: Root {
            id: "a".repeat(24),
            dir,
        },
    }
}
