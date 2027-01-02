use super::*;
use std::process::Command;

struct Place {
    root: PathBuf,
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl Place {
    /// A repository with `a.txt` (v1) in its only commit.
    fn new(name: &str) -> Self {
        let id = std::process::id();
        let root = std::env::temp_dir().join(format!("huddlemux-cp-{name}-{id}"));
        let _ = fs::remove_dir_all(&root);
        let place = Self { root };
        fs::create_dir_all(place.repo()).unwrap();
        place.git(&["init", "-q"]);
        // Keep this LF fixture independent of Git for Windows' checkout defaults.
        place.git(&["config", "core.autocrlf", "false"]);
        place.write("a.txt", "v1\n");
        place.git(&["add", "a.txt"]);
        place.git(&["commit", "-q", "-m", "init"]);
        place
    }
    fn repo(&self) -> PathBuf {
        self.root.join("repo")
    }
    fn base(&self) -> PathBuf {
        self.root.join("store")
    }
    fn git(&self, args: &[&str]) {
        let ran = crate::git::command(&self.repo())
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .status();
        assert!(ran.unwrap().success());
    }
    fn write(&self, name: &str, text: &str) {
        let path = self.repo().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    }
    fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.repo().join(name)).ok()
    }
    fn capture(&self, label: &str) -> Checkpoint {
        Checkpoint::capture_in(&self.base(), &self.repo(), label).unwrap()
    }
    fn restore(&self, id: &str) -> Result<Checkpoint, String> {
        Checkpoint::restore_in(&self.base(), &self.repo(), id)
    }
    fn list(&self) -> Vec<Checkpoint> {
        Checkpoint::list_in(&self.base(), &self.repo()).unwrap()
    }
}

#[test]
fn captures_and_restores_working_tree_without_touching_head() {
    let p = Place::new("restore");
    p.write("a.txt", "v2\n");
    let cp = p.capture("Önceki hal");
    assert_eq!(p.list().len(), 1);
    p.write("a.txt", "v3 broken\n");
    p.restore(&cp.id).unwrap();
    assert_eq!(p.read("a.txt").unwrap(), "v2\n");
    // Nothing of its own work stays behind beside the list.
    let left = fs::read_dir(p.base().join("checkpoints")).unwrap();
    assert_eq!(left.count(), 1);
}

#[cfg(windows)]
#[test]
fn a_checkpoint_in_a_canonical_windows_folder_round_trips() {
    let p = Place::new("longpath");
    fs::create_dir_all(p.base()).unwrap();
    let base = p.base().canonicalize().unwrap();
    p.write("a.txt", "v2\n");
    let saved = Checkpoint::capture_in(&base, &p.repo(), "local").unwrap();
    p.write("a.txt", "v3\n");
    Checkpoint::restore_in(&base, &p.repo(), &saved.id).unwrap();
    assert_eq!(p.read("a.txt").as_deref(), Some("v2\n"));
}

#[test]
fn an_inherited_git_worktree_cannot_redirect_a_checkpoint_restore() {
    const TEST_ROOT: &str = "HMUX_CHECKPOINT_TARGET_TEST";
    if let Some(root) = std::env::var_os(TEST_ROOT) {
        let root = PathBuf::from(root);
        let (base, repo) = (root.join("store"), root.join("repo"));
        let list = Checkpoint::list_in(&base, &repo).unwrap();
        Checkpoint::restore_in(&base, &repo, &list[0].id).unwrap();
        return;
    }
    // The two repositories share an initial tree, so the object exists in both.
    let chosen = Place::new("selected");
    let other = Place::new("inherited");
    chosen.capture("v1");
    chosen.write("a.txt", "selected edit\n");
    other.write("a.txt", "unrelated edit\n");
    let outcome = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", thread::current().name().unwrap()])
        .env(TEST_ROOT, &chosen.root)
        .env("GIT_DIR", other.repo().join(".git"))
        .env("GIT_WORK_TREE", other.repo())
        .output()
        .unwrap();
    assert!(outcome.status.success(), "{outcome:?}");
    assert_eq!(other.read("a.txt").as_deref(), Some("unrelated edit\n"));
    assert_eq!(chosen.read("a.txt").as_deref(), Some("v1\n"));
}

#[test]
#[cfg(unix)]
fn a_trailing_space_in_the_repository_name_never_targets_its_neighbour() {
    let p = Place::new("trailing-space");
    let other = p.root.join("repo ");
    fs::create_dir(&other).unwrap();
    p.git(&["init", "-q", "../repo "]);
    let file = other.join("a.txt");
    fs::write(&file, "other-v1").unwrap();
    let cp = Checkpoint::capture_in(&p.base(), &other, "other").unwrap();
    fs::write(&file, "other-v2").unwrap();
    p.write("a.txt", "neighbour-v2");
    Checkpoint::restore_in(&p.base(), &other, &cp.id).unwrap();
    assert_eq!(p.read("a.txt").as_deref(), Some("neighbour-v2"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "other-v1");
}

#[test]
fn what_a_restore_replaces_can_be_brought_back() {
    let p = Place::new("undo");
    let cp = p.capture("İlk");
    p.write("a.txt", "yeni iş\n");
    p.write("sonra.txt", "sonradan\n");
    p.restore(&cp.id).unwrap();
    assert_eq!(p.read("a.txt").unwrap(), "v1\n");
    assert_eq!(p.read("sonra.txt").unwrap(), "sonradan\n");
    let list = p.list();
    assert_eq!(list[0].label, "Geri almadan önceki hal · İlk");
    p.restore(&list[0].id).unwrap();
    assert_eq!(p.read("a.txt").unwrap(), "yeni iş\n");
}

#[test]
fn a_restore_that_changes_nothing_says_so_and_saves_nothing() {
    let p = Place::new("same");
    let cp = p.capture("İlk");
    assert!(p.restore(&cp.id).unwrap_err().contains("zaten"));
    assert_eq!(p.list().len(), 1);
}

#[test]
fn a_file_that_nobody_has_saved_is_not_overwritten() {
    let p = Place::new("ignored");
    p.write("ayar.env", "eski\n");
    let cp = p.capture("İlk");
    p.write(".gitignore", "ayar.env\n");
    p.write("ayar.env", "tek kopya\n");
    p.write("a.txt", "v2\n");
    let why = p.restore(&cp.id).unwrap_err();
    assert!(
        why.contains("ayar.env") && why.contains("dokunulmadı"),
        "{why}"
    );
    assert_eq!(p.read("ayar.env").unwrap(), "tek kopya\n");
    assert_eq!(p.read("a.txt").unwrap(), "v2\n");
    assert_eq!(p.list().len(), 1);
}

#[test]
fn a_file_that_is_ignored_by_now_but_unchanged_does_not_hold_up_a_restore() {
    let p = Place::new("unchanged");
    p.write("ayar.env", "eski\n");
    p.write("çıktı/yazı.log", "satır\n");
    let cp = p.capture("İlk");
    p.write(".gitignore", "ayar.env\nçıktı/\n");
    p.write("a.txt", "v2\n");
    p.restore(&cp.id).unwrap();
    assert_eq!(p.read("a.txt").unwrap(), "v1\n");
    assert_eq!(p.read("ayar.env").unwrap(), "eski\n");
}

#[cfg(unix)]
#[test]
fn the_right_to_run_an_ignored_file_comes_back() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("runs");
    p.write("araç.sh", "#!/bin/sh\n");
    let tool = p.repo().join("araç.sh");
    let set = |mode| fs::set_permissions(&tool, fs::Permissions::from_mode(mode)).unwrap();
    set(0o755);
    let cp = p.capture("İlk");
    p.write(".gitignore", "araç.sh\n");
    set(0o644);
    p.restore(&cp.id).unwrap();
    let mode = || tool.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(), 0o755);
    assert!(p.restore(&cp.id).unwrap_err().contains("zaten"));
    // Git does not look at it here, so the checkpoint says nothing of it.
    p.git(&["config", "core.fileMode", "false"]);
    fs::remove_file(p.repo().join(".gitignore")).unwrap();
    let cp = p.capture("İkinci");
    p.write(".gitignore", "araç.sh\n");
    assert!(p.restore(&cp.id).unwrap_err().contains("zaten"));
    assert_eq!(mode(), 0o755);
}

#[test]
fn a_folder_in_the_place_of_a_file_and_the_other_way_round_stay() {
    let p = Place::new("folder");
    p.write("x", "dosya\n");
    p.write("k/y", "klasörde\n");
    let cp = p.capture("İlk");
    fs::remove_file(p.repo().join("x")).unwrap();
    p.write("x/z", "yeni\n");
    let why = p.restore(&cp.id).unwrap_err();
    assert!(why.contains("klasör"), "{why}");
    assert_eq!(p.read("x/z").unwrap(), "yeni\n");
    fs::remove_dir_all(p.repo().join("x")).unwrap();
    fs::remove_dir_all(p.repo().join("k")).unwrap();
    p.write("k", "artık dosya\n");
    let why = p.restore(&cp.id).unwrap_err();
    assert!(why.contains("k/y"), "{why}");
    assert_eq!(p.read("k").unwrap(), "artık dosya\n");
}

#[test]
fn a_full_list_keeps_the_one_that_is_restored() {
    let p = Place::new("full");
    let first = p.capture("en eski");
    for n in 1..MAX_CHECKPOINTS {
        p.write("a.txt", &format!("{n}\n"));
        p.capture(&n.to_string());
    }
    assert_eq!(p.list().last().unwrap().id, first.id);
    p.restore(&first.id).unwrap();
    let list = p.list();
    assert_eq!(list.len(), MAX_CHECKPOINTS);
    assert_eq!(list.last().unwrap().id, first.id);
    assert!(list[0].label.starts_with(BEFORE));
}

#[test]
fn a_checkpoint_that_git_has_cleaned_up_touches_nothing() {
    let p = Place::new("pruned");
    p.write("a.txt", "yalnız burada\n");
    p.write("b.txt", "bu da\n");
    let cp = p.capture("İlk");
    p.write("a.txt", "v3\n");
    p.write("b.txt", "v3\n");
    let out = crate::git::command(&p.repo())
        .args(["rev-parse", &format!("{}:b.txt", cp.tree)])
        .output()
        .unwrap();
    let blob = String::from_utf8(out.stdout).unwrap().trim().to_owned();
    let object = p
        .repo()
        .join(".git/objects")
        .join(&blob[..2])
        .join(&blob[2..]);
    fs::remove_file(object).unwrap();
    assert!(p.restore(&cp.id).unwrap_err().contains("temizlemiş"));
    assert_eq!(p.read("a.txt").unwrap(), "v3\n");
}

#[test]
fn snapshots_that_are_taken_at_once_all_stay_in_the_list() {
    let place = Place::new("once");
    let (base, repo) = (place.base(), place.repo());
    thread::scope(|all| {
        for n in 0..6 {
            let (base, repo) = (&base, &repo);
            all.spawn(move || Checkpoint::capture_in(base, repo, &format!("{n}")).unwrap());
        }
    });
    assert_eq!(Checkpoint::list_in(&base, &repo).unwrap().len(), 6);
}

#[test]
fn an_answer_waits_for_a_snapshot_until_it_is_there_or_nobody_takes_it_any_more() {
    let place = Place::new("coming");
    let (base, repo) = (place.base(), place.repo());
    Checkpoint::wait_in(&base, &repo, || true);
    let coming = Checkpoint::coming_in(&base, &repo).unwrap();
    // Whoever stops the answer ends the wait.
    let looks = std::cell::Cell::new(0);
    let goes_on = || {
        looks.set(looks.get() + 1);
        looks.get() < 5
    };
    Checkpoint::wait_in(&base, &repo, goes_on);
    assert_eq!(looks.get(), 5);
    thread::scope(|all| {
        let waits = all.spawn(|| Checkpoint::wait_in(&base, &repo, || true));
        thread::sleep(Duration::from_millis(100));
        assert!(!waits.is_finished());
        drop(coming);
        waits.join().unwrap()
    });
    // The program that took it was ended in the middle.
    let left = Checkpoint::marks(&base, &repo).join("left");
    fs::write(&left, "").unwrap();
    Checkpoint::wait_in(&base, &repo, || true);
    assert!(!left.exists());
}

/// Another window may look for marks at any moment.
#[test]
fn nobody_takes_a_mark_that_has_just_been_made_for_one_that_was_left_behind() {
    let place = Place::new("mark");
    let (base, repo) = (place.base(), place.repo());
    let over = std::sync::atomic::AtomicBool::new(false);
    thread::scope(|all| {
        for _ in 0..2 {
            all.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    Checkpoint::wait_in(&base, &repo, || !over.load(Ordering::Relaxed))
                }
            });
        }
        let lost = (0..2000).find_map(|n| {
            let coming = match Checkpoint::coming_in(&base, &repo) {
                Ok(coming) => coming,
                Err(why) => return Some(format!("{n}: {why}")),
            };
            (!coming.path.exists()).then(|| format!("{n}: gone"))
        });
        over.store(true, Ordering::Relaxed);
        assert_eq!(lost, None);
    });
    let marks = Checkpoint::marks(&base, &repo);
    Checkpoint::wait_in(&base, &repo, || true);
    assert_eq!(fs::read_dir(marks).unwrap().count(), 0);
}

/// Its lock says nothing, so it must not hold up each message from now on.
#[test]
fn a_mark_that_cannot_be_looked_at_holds_up_nobody() {
    let place = Place::new("closed");
    let (base, repo) = (place.base(), place.repo());
    fs::create_dir_all(Checkpoint::marks(&base, &repo).join("closed")).unwrap();
    let looks = std::cell::Cell::new(0);
    Checkpoint::wait_in(&base, &repo, || {
        looks.set(looks.get() + 1);
        looks.get() < 20
    });
    assert!(looks.get() < 2, "it waits until somebody stops it");
}

#[test]
fn nothing_is_restored_while_a_snapshot_is_taken() {
    let p = Place::new("beside");
    p.write("a.txt", "v2\n");
    let cp = p.capture("İki");
    p.write("a.txt", "v3\n");
    let coming = Checkpoint::coming_in(&p.base(), &p.repo()).unwrap();
    assert_eq!(p.restore(&cp.id).unwrap_err(), COMING);
    assert_eq!(p.read("a.txt").unwrap(), "v3\n");
    drop(coming);
    p.restore(&cp.id).unwrap();
    assert_eq!(p.read("a.txt").unwrap(), "v2\n");
}

#[test]
fn a_snapshot_holds_the_whole_worktree_but_not_a_nested_repository() {
    let p = Place::new("siblings");
    p.write("one/a", "1");
    p.write("two/b", "2");
    let base = p.base();
    let two = p.repo().join("two");
    let old = Checkpoint::capture_in(&base, &two, "old").unwrap();
    p.git(&["init", "-q", "two/separate"]);
    p.write("one/a", "3");
    let mark = Checkpoint::coming_in(&base, &p.repo().join("one")).unwrap();
    assert!(Checkpoint::is_taken(&base, &two));
    assert!(Checkpoint::is_taken(&base, &p.repo()));
    assert!(!Checkpoint::is_taken(&base, &two.join("separate")));
    assert_eq!(
        Checkpoint::restore_in(&base, &two, &old.id).unwrap_err(),
        COMING
    );
    drop(mark);
    assert!(!Checkpoint::is_taken(&base, &two));
    assert_eq!(Checkpoint::list_in(&base, &two).unwrap(), [old]);
}

#[test]
fn an_edit_while_the_restore_waits_for_the_backup_list_survives() {
    let p = Place::new("edit");
    let cp = p.capture("v1");
    // The interrupted restore must not evict an older checkpoint, either.
    let mut full = vec![cp.clone()];
    full.extend((1..MAX_CHECKPOINTS).map(|i| Checkpoint {
        id: format!("cp-{i}"),
        ..cp.clone()
    }));
    let list = Checkpoint::store_path(&p.base(), &p.repo());
    fs::write(&list, encode_list(&full)).unwrap();
    assert_eq!(p.list(), full);
    p.write("a.txt", "v2\n");
    let blob = crate::git::command(&p.repo())
        .args(["hash-object", "a.txt"])
        .output()
        .unwrap();
    let id = String::from_utf8(blob.stdout).unwrap();
    let blob = p
        .repo()
        .join(".git/objects")
        .join(&id[..2])
        .join(id[2..].trim());
    // The object exists once Git took the old bytes. The list lock stops the
    // restore before it can write, without relying on how long Git takes.
    let lock = Checkpoint::locks(&p.base(), &p.repo()).with_extension("lock");
    let result = thread::scope(|all| {
        let held = system::lock(&lock, true).unwrap();
        let work = all.spawn(|| p.restore(&cp.id));
        let start = std::time::Instant::now();
        while !blob.exists() && !work.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(15));
            thread::sleep(Duration::from_millis(5));
        }
        assert!(blob.exists() && !work.is_finished());
        let marked = Checkpoint::is_taken(&p.base(), &p.repo());
        p.write("a.txt", "v3\n");
        drop(held);
        (work.join().unwrap(), marked)
    });
    assert_eq!(p.read("a.txt").as_deref(), Some("v3\n"));
    assert!(result.0.is_err() && result.1);
    assert_eq!(p.list(), full);
    assert!(!Checkpoint::is_taken(&p.base(), &p.repo()));
}

#[test]
fn a_list_that_cannot_be_read_is_never_replaced() {
    let p = Place::new("unread");
    let first = p.capture("ilk");
    let list = Checkpoint::store_path(&p.base(), &p.repo());
    let duplicates = encode_list(&[first.clone(), first.clone()]);
    for text in [
        "",
        "{",
        r#"{"items":"x"}"#,
        r#"{"items":[{"id":"cp-1","tree":"beefbad","label":"one","at":0}],"items":[]}"#,
        r#"{"items":[{"id":"cp-1","tree":"beefbad","label":"one","at":4,"at":0}]}"#,
        r#"{"items":[{"id":"cp-1","tree":null}]}"#,
        r#"{"items":[{"id":"cp-1","tree":"beefbad","label":"one","at":"yesterday"}]}"#,
        &duplicates,
    ] {
        fs::write(&list, text).unwrap();
        assert!(Checkpoint::capture_in(&p.base(), &p.repo(), "yeni").is_err());
        assert!(
            p.restore(&first.id)
                .unwrap_err()
                .contains("Liste okunamadı")
        );
        assert_eq!(fs::read_to_string(&list).unwrap(), text);
    }
    fs::remove_file(&list).unwrap();
    // Neither is one that only does not open.
    fs::create_dir(&list).unwrap();
    assert!(Checkpoint::list_in(&p.base(), &p.repo()).is_err());
}

/// Takes the right to read a file away, and gives it back.
#[cfg(unix)]
fn shut(p: &Place, name: &str, yes: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = if yes { 0o000 } else { 0o644 };
    fs::set_permissions(p.repo().join(name), fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
#[test]
fn one_file_that_cannot_be_read_does_not_stop_the_snapshot_and_is_left_alone() {
    let p = Place::new("locked");
    p.write("kilitli.db", "ilk\n");
    p.git(&["add", "-A"]);
    p.git(&["commit", "-q", "-m", "iki"]);
    p.write("kilitli.db", "benim\n");
    p.write("yeni.db", "yeni\n");
    p.write("a.txt", "v2\n");
    for name in ["kilitli.db", "yeni.db"] {
        shut(&p, name, true);
    }
    p.git(&["init", "-q", "boş"]);
    let cp = p.capture("Eksik");
    assert_eq!(cp.missing, ["boş/", "kilitli.db", "yeni.db"]);
    assert!(cp.told_missing().contains("kilitli.db"));
    assert_eq!(p.list()[0], cp, "the list keeps the names");
    assert_eq!(cp.lacks(&p.repo(), ["a.txt"].into_iter()), Ok(None));
    let some = ["a.txt", "boş/x", "kilitli.db"];
    assert_eq!(cp.lacks(&p.repo(), some.into_iter()), Ok(Some("boş/x")));

    // Still shut, and then readable with other content: the restore leaves them as they are.
    p.write("a.txt", "v3\n");
    p.restore(&cp.id).unwrap();
    assert_eq!(p.read("a.txt").unwrap(), "v2\n");
    for name in ["kilitli.db", "yeni.db"] {
        shut(&p, name, false);
    }
    p.write("a.txt", "v4\n");
    p.restore(&cp.id).unwrap();
    assert_eq!(p.read("a.txt").unwrap(), "v2\n");
    assert_eq!(p.read("kilitli.db").unwrap(), "benim\n");
    assert_eq!(p.read("yeni.db").unwrap(), "yeni\n");
    assert!(p.repo().join("boş/.git").exists());

    // A snapshot has it, but what is there now could not be saved.
    let cp = p.capture("Tam");
    assert_eq!(cp.missing, ["boş/"]);
    p.write("kilitli.db", "daha yeni\n");
    shut(&p, "kilitli.db", true);
    let why = p.restore(&cp.id).unwrap_err();
    assert!(
        why.contains("kilitli.db") && why.contains("saklanamıyor"),
        "{why}"
    );
    shut(&p, "kilitli.db", false);
    assert_eq!(p.read("kilitli.db").unwrap(), "daha yeni\n");
}

#[test]
fn another_failure_of_git_still_stops_the_snapshot() {
    let p = Place::new("fails");
    p.write(".gitattributes", "*.txt filter=bozuk\n");
    p.git(&["config", "filter.bozuk.clean", "false"]);
    p.git(&["config", "filter.bozuk.required", "true"]);
    p.write("a.txt", "v2\n");
    assert!(Checkpoint::capture_in(&p.base(), &p.repo(), "x").is_err());
    assert!(p.list().is_empty());
}

#[test]
fn a_name_with_other_small_and_capital_letters_does_not_hold_up_a_restore() {
    let p = Place::new("letters");
    if !p.repo().join("A.TXT").exists() {
        return;
    }
    p.git(&["config", "core.ignoreCase", "true"]);
    p.write("Oku.md", "bir\n");
    p.write("Aynı.md", "aynı\n");
    p.git(&["add", "-A"]);
    p.git(&["commit", "-q", "-m", "iki"]);
    let cp = p.capture("İlk");
    p.git(&["mv", "Oku.md", "OKU.md"]);
    p.git(&["mv", "Aynı.md", "AYNI.md"]);
    p.git(&["commit", "-q", "-m", "adlar"]);
    p.write("OKU.md", "iki\n");
    p.write("a.txt", "v2\n");
    p.restore(&cp.id).unwrap();
    assert_eq!(p.read("OKU.md").unwrap(), "bir\n");
    assert_eq!(p.read("AYNI.md").unwrap(), "aynı\n");
    assert_eq!(p.read("a.txt").unwrap(), "v1\n");
    // And back again.
    let back = p.list()[0].id.clone();
    p.restore(&back).unwrap();
    assert_eq!(p.read("OKU.md").unwrap(), "iki\n");
    assert_eq!(p.read("a.txt").unwrap(), "v2\n");
}

#[cfg(unix)]
#[test]
fn without_the_list_of_ignored_files_there_is_no_snapshot() {
    let p = Place::new("unlisted");
    p.write("alt/.gitignore", "*.log\n");
    p.write("alt/gizli.log", "gizli\n");
    shut(&p, "alt/.gitignore", true);
    let made = Checkpoint::capture_in(&p.base(), &p.repo(), "Eksik");
    shut(&p, "alt/.gitignore", false);
    assert!(made.is_err(), "{made:?}");
}
