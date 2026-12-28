use super::*;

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
        let ran = Command::new("git")
            .current_dir(self.repo())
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
        Checkpoint::list_in(&self.base(), &self.repo())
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
    let out = Command::new("git")
        .current_dir(p.repo())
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
    assert_eq!(Checkpoint::list_in(&base, &repo).len(), 6);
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
