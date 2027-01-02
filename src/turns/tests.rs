use super::*;
use crate::git::snapshot::Restore;
use std::process::Command;

/// A project with Git, a shelf and a store in a folder of its own.
struct Lab(PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Lab {
    fn new() -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        #[cfg(windows)]
        let base = PathBuf::from(crate::editors::plain(base.to_str().unwrap()));
        let lab = Self(base.join(format!("huddlemux-turns-{}", random_code().unwrap())));
        fs::create_dir_all(lab.dir()).unwrap();
        fs::write(lab.dir().join("oku.txt"), "bir\niki\n").unwrap();
        let git = |args: &[&str]| {
            let mut git = Command::new("git");
            git.args([
                "-c",
                "user.name=d",
                "-c",
                "user.email=d@d",
                "-c",
                "commit.gpgsign=false",
            ]);
            assert!(
                git.args(args)
                    .current_dir(lab.dir())
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        };
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "ilk"]);
        lab
    }
    fn dir(&self) -> PathBuf {
        self.0.join("proje")
    }
    fn shelf(&self) -> Shelf {
        Shelf::of(&self.0)
    }
    fn store(&self) -> Arc<Store> {
        Arc::new(Store::open(&self.0.join("depo")).unwrap())
    }
    fn turn(&self, session: &str, work: impl FnOnce(&Path)) -> Turn {
        let watch = Watch::with(self.shelf(), Ok(self.store()), &self.dir()).unwrap();
        work(&self.dir());
        let id = watch.id().to_owned();
        let (turn, _) = watch.end("codex", session);
        assert_eq!(turn.id, id);
        assert!(turn.unknown.is_empty(), "{}", turn.unknown);
        turn
    }
}

#[test]
fn a_turn_is_found_again_and_goes_back() {
    let lab = Lab::new();
    let new = if cfg!(windows) {
        "yeni 'a'.txt"
    } else {
        "yeni \"a\".txt"
    };
    let turn = lab.turn("s-1", |dir| {
        fs::write(dir.join("oku.txt"), "bir\nüç\n").unwrap();
        fs::write(dir.join(new), "x\n").unwrap();
    });
    assert!(turn.kept && turn.unknown.is_empty());
    let shelf = lab.shelf();
    let found = shelf.find(&turn.id, &lab.dir()).unwrap();
    assert_eq!(found, turn);
    assert_eq!(found.files.len(), 2);
    assert_eq!(found.files[1].path, new);
    assert_eq!(
        (found.files[0].added, found.files[0].removed),
        (Some(1), Some(1))
    );
    let store = lab.store();
    let (before, after) = shelf.recall(&store, &found).unwrap();
    let paths = ["oku.txt".to_owned()];
    let plan = Restore::selective(&store, &lab.dir(), &before, &after, &paths).unwrap();
    plan.run().unwrap();
    let text = fs::read_to_string(lab.dir().join("oku.txt")).unwrap();
    assert_eq!(text, "bir\niki\n");
    // What was taken back is remembered.
    let mut found = found;
    found.back.insert("oku.txt".into());
    shelf.write(&found).unwrap();
    assert_eq!(shelf.find(&turn.id, &lab.dir()).unwrap().back.len(), 1);
}
#[cfg(windows)]
#[test]
fn a_turn_can_be_read_from_a_canonical_windows_store() {
    let lab = Lab::new();
    let home = lab.0.canonicalize().unwrap();
    let shelf = Shelf::of(&home);
    let store = Arc::new(Store::open(&home.join("depo")).unwrap());
    let watch = Watch::with(shelf.clone(), Ok(store.clone()), &lab.dir()).unwrap();
    put(&lab.dir(), "oku.txt", "son\n");
    let (turn, _) = watch.end("codex", "s-1");
    assert!(turn.kept, "{}", turn.unknown);
    let (before, after) = shelf.recall(&store, &turn).unwrap();
    let patch = store.patch(&before, &after, Some("oku.txt")).unwrap();
    assert!(patch.contains("-bir") && patch.contains("+son"));
}
#[test]
fn only_the_own_project_and_a_true_name_find_a_turn() {
    let lab = Lab::new();
    let turn = lab.turn("s-1", |dir| fs::write(dir.join("a.txt"), "a").unwrap());
    let shelf = lab.shelf();
    assert!(shelf.has(&turn.id) && !shelf.has("yok"));
    assert!(shelf.find(&turn.id, &lab.0).is_err());
    let around = format!("../turns-kept/{}", turn.id);
    assert!(shelf.find(&around, &lab.dir()).is_err() && !shelf.has(&around));
    // A folder that was copied or renamed is no other turn.
    fs::rename(lab.shelf().0.join(&turn.id), lab.shelf().0.join("baska")).unwrap();
    assert!(shelf.find("baska", &lab.dir()).is_err());
}
#[test]
fn a_turn_without_a_change_is_known_too_and_a_folder_without_git_says_why() {
    let lab = Lab::new();
    let quiet = lab.turn("s-1", |_| ());
    assert!(quiet.files.is_empty() && quiet.unknown.is_empty() && !quiet.kept);
    assert!(lab.shelf().find(&quiet.id, &lab.dir()).is_ok());
    let bare = lab.0.join("gitsiz");
    fs::create_dir(&bare).unwrap();
    let watch = Watch::with(lab.shelf(), Ok(lab.store()), &bare).unwrap();
    fs::write(bare.join("a.txt"), "a").unwrap();
    let (turn, _) = watch.end("claude", "s-2");
    assert!(!turn.unknown.is_empty() && !turn.kept);
    let found = lab.shelf().find(&turn.id, &bare).unwrap();
    assert_eq!(found.unknown, turn.unknown);
}
#[test]
fn a_chat_has_its_own_turns_and_old_ones_go() {
    let lab = Lab::new();
    for n in 0..TURNS + 2 {
        let session = if n % 2 == 0 { "s-1" } else { "s-2" };
        lab.turn(session, |dir| {
            fs::write(dir.join("a.txt"), n.to_string()).unwrap()
        });
    }
    let shelf = lab.shelf();
    assert_eq!(shelf.places().len(), TURNS);
    let own = shelf.list(&lab.dir(), ("codex", "s-1"), 50);
    assert!(own.len() == TURNS / 2 && own.iter().all(|t| t.session == "s-1"));
    assert!(own.windows(2).all(|two| two[0].id > two[1].id));
    assert!(shelf.list(&lab.dir(), ("claude", "s-1"), 50).is_empty());
    assert_eq!(shelf.list(&lab.dir(), ("codex", "s-1"), 1).len(), 1);
    shelf.tidy(time::now() + (DAYS + 1) * DAY);
    assert!(shelf.places().is_empty());
}
#[test]
fn the_files_of_a_turn_that_are_back_have_all_their_names() {
    let file = |path: &str, from: Option<&str>| FileChange {
        kind: if from.is_some() {
            Kind::Renamed
        } else {
            Kind::Modified
        },
        path: path.into(),
        from: from.map(str::to_owned),
        added: None,
        removed: Some(2),
    };
    let turn = Turn {
        id: "a-1".into(),
        files: vec![file("b.txt", Some("a.txt")), file("c.txt", None)],
        back: ["b.txt".to_owned()].into(),
        of: vec![("x-1".into(), vec!["b.txt".into()])],
        ..Turn::default()
    };
    let text = turn.encode(ROWS);
    assert_eq!(
        Turn::read(&json::parse(text.as_bytes()).unwrap()),
        Some(turn.clone())
    );
    assert_eq!(
        turn.names_back().into_iter().collect::<Vec<_>>(),
        ["a.txt", "b.txt"]
    );
    // A window gets some of the files, and hears how many there are.
    let short = json::parse(turn.encode(1).as_bytes())
        .map(|v| (v["files"].items().len(), v["count"].number::<usize>()));
    assert_eq!(short, Some((1, Some(2))));
}

fn text(lab: &Lab, name: &str) -> String {
    fs::read_to_string(lab.dir().join(name)).unwrap_or_else(|_| "yok".into())
}
fn put(dir: &Path, name: &str, text: &str) {
    fs::write(dir.join(name), text).unwrap()
}
/// Looks and does it, as a window on another computer would: only by the name of the turn.
fn back(lab: &Lab, id: &str, path: Option<&str>, again: bool) -> Result<Done, String> {
    let (shelf, store) = (lab.shelf(), lab.store());
    let turn = shelf.find(id, &lab.dir())?;
    let ends = shelf.recall(&store, &turn)?;
    Plan::one(&store, turn, &ends, path, again)?.run(&shelf)
}
#[test]
fn one_file_goes_back_and_the_rest_later_and_all_come_again() {
    let lab = Lab::new();
    fs::rename(lab.dir().join("oku.txt"), lab.dir().join("eski.txt")).unwrap();
    let turn = lab.turn("s-1", |dir| {
        fs::rename(dir.join("eski.txt"), dir.join("yeni.txt")).unwrap();
        put(dir, "a.txt", "a\n");
    });
    let done = back(&lab, &turn.id, Some("a.txt"), false).unwrap();
    assert_eq!((done.count, text(&lab, "a.txt").as_str()), (1, "yok"));
    assert_eq!(done.turn.back, ["a.txt".to_owned()].into());
    // It is back already.
    assert!(back(&lab, &turn.id, Some("a.txt"), false).is_err());
    let done = back(&lab, &turn.id, None, false).unwrap();
    assert_eq!(
        (done.count, text(&lab, "eski.txt").as_str()),
        (1, "bir\niki\n")
    );
    assert_eq!(
        lab.shelf().find(&turn.id, &lab.dir()).unwrap().back.len(),
        2
    );
    let done = back(&lab, &turn.id, None, true).unwrap();
    assert!(done.count == 2 && done.turn.back.is_empty());
    assert_eq!(
        (text(&lab, "eski.txt"), text(&lab, "a.txt")),
        ("yok".into(), "a\n".into())
    );
}
#[test]
fn some_turns_go_back_in_one_step_and_that_can_be_undone() {
    let lab = Lab::new();
    let first = lab.turn("s-1", |dir| {
        put(dir, "oku.txt", "bir\niki\nüç\n");
        put(dir, "a.txt", "a\n");
    });
    lab.turn("s-1", |_| ());
    put(&lab.dir(), "kullanıcı.txt", "benim\n");
    let last = lab.turn("s-1", |dir| {
        put(dir, "oku.txt", "son\n");
        put(dir, "b.txt", "b\n");
    });
    put(&lab.dir(), "b.txt", "sonradan başka\n");
    let (shelf, store) = (lab.shelf(), lab.store());
    let turns = shelf.list(&lab.dir(), ("codex", "s-1"), 9);
    let plan = Plan::several(&shelf, &store, &lab.dir(), turns).unwrap();
    let shown = plan.shown.clone();
    assert_eq!(
        (shown.count, shown.stay, shown.left[0].path.as_str()),
        (2, 1, "b.txt")
    );
    let json = shown.encode();
    assert_eq!(
        Shown::read(&json::parse(json.as_bytes()).unwrap()),
        Some(shown)
    );
    let done = plan.run_all(&shelf, &store).unwrap();
    let all = |lab: &Lab| ["oku.txt", "a.txt", "b.txt", "kullanıcı.txt"].map(|n| text(lab, n));
    let there = ["bir\niki\n", "yok", "sonradan başka\n", "benim\n"];
    assert_eq!(all(&lab), there.map(str::to_owned));
    let marks = |id: &str| {
        shelf
            .find(id, &lab.dir())
            .unwrap()
            .back
            .into_iter()
            .collect::<Vec<_>>()
    };
    assert_eq!(marks(&first.id), ["a.txt", "oku.txt"]);
    // What stayed is not marked as taken back.
    assert_eq!(marks(&last.id), ["oku.txt"]);
    // It is no turn of the chat.
    assert_eq!(shelf.list(&lab.dir(), ("codex", "s-1"), 9).len(), 3);
    back(&lab, &done.turn.id, None, false).unwrap();
    let then = ["son\n", "a\n", "sonradan başka\n", "benim\n"];
    assert_eq!(all(&lab), then.map(str::to_owned));
    assert!(marks(&first.id).is_empty() && marks(&last.id).is_empty());
}
#[test]
fn a_file_that_changed_between_two_turns_is_named() {
    let lab = Lab::new();
    let first = lab.turn("s-1", |dir| put(dir, "oku.txt", "ajan\n"));
    put(&lab.dir(), "oku.txt", "ajan\nkullanıcı\n");
    let last = lab.turn("s-1", |dir| put(dir, "oku.txt", "ajan\nkullanıcı\najan\n"));
    let (shelf, store) = (lab.shelf(), lab.store());
    let plan = Plan::several(&shelf, &store, &lab.dir(), vec![first, last]).unwrap();
    assert_eq!(plan.shown.between, ["oku.txt"]);
    let quiet = lab.turn("s-2", |_| ());
    assert!(Plan::several(&shelf, &store, &lab.dir(), vec![quiet]).is_err());
}
#[test]
fn a_file_that_stays_is_not_marked_under_its_old_name() {
    let lab = Lab::new();
    let body = "bir\niki\nüç\ndört\nbeş\naltı\n";
    let first = lab.turn("s-1", |dir| {
        put(dir, "x.txt", body);
        put(dir, "z.txt", "z\n")
    });
    let last = lab.turn("s-1", |dir| {
        fs::rename(dir.join("x.txt"), dir.join("y.txt")).unwrap()
    });
    put(&lab.dir(), "y.txt", "benim\n");
    let (shelf, store) = (lab.shelf(), lab.store());
    let plan = Plan::several(
        &shelf,
        &store,
        &lab.dir(),
        vec![first.clone(), last.clone()],
    );
    let done = plan.unwrap().run_all(&shelf, &store).unwrap();
    assert_eq!((done.count, text(&lab, "y.txt").as_str()), (1, "benim\n"));
    let marks = |turn: &Turn| shelf.find(&turn.id, &lab.dir()).unwrap().back;
    assert_eq!(marks(&first), ["z.txt".to_owned()].into());
    assert!(marks(&last).is_empty());
}

/// Its state before would be lost: the snapshot cannot hold it.
#[cfg(unix)]
#[test]
fn nothing_goes_back_when_the_snapshot_before_it_lacks_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::new();
    let turn = lab.turn("s-1", |dir| put(dir, "oku.txt", "son\n"));
    put(&lab.dir(), "başka.db", "x\n");
    let shut = |name: &str, mode: u32| {
        fs::set_permissions(lab.dir().join(name), fs::Permissions::from_mode(mode)).unwrap()
    };
    let go = || {
        let (shelf, store) = (lab.shelf(), lab.store());
        let turn = shelf.find(&turn.id, &lab.dir())?;
        let ends = shelf.recall(&store, &turn)?;
        let plan = Plan::one(&store, turn, &ends, None, false)?;
        shut("oku.txt", 0o000);
        let done = plan.run_safe(&lab.0, &shelf, &store, false);
        shut("oku.txt", 0o644);
        done
    };
    let why = go().unwrap_err();
    assert!(
        why.contains("Önce anlık görüntü alınamadı") && why.contains("oku.txt"),
        "{why}"
    );
    assert_eq!(text(&lab, "oku.txt"), "son\n");
}
