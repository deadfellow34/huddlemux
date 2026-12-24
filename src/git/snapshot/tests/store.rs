//! The private folder: who may see it, when it goes away, and what belongs to it.
use super::*;

fn folders(base: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(base)
        .unwrap()
        .map(|r| r.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "open.gate")
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn a_store_deletes_its_own_folder_and_leftovers_only() {
    let lab = Lab::with_files();
    let base = lab.root.join("ortak/snapshots");
    lab.write("gizli.txt", "PAROLA\n");
    let first = lab.store();
    let snapshot = lab.take(&first);
    let live = folders(&base);
    assert_eq!(live.len(), 2);
    // Left behind by a process that crashed: a lock file that nobody holds.
    let name = "s-1-00000000000000ff";
    fs::create_dir_all(base.join(name).join("git-1/objects/ab")).unwrap();
    fs::write(base.join(name).join("git-1/objects/ab/cd"), "x").unwrap();
    fs::write(base.join(format!("{name}.lock")), "").unwrap();
    // Not ours, so it stays.
    fs::write(base.join("not.txt"), "").unwrap();
    let second = lab.store();
    let now = folders(&base);
    assert!(!now.iter().any(|n| n.starts_with(name)), "{now:?}");
    assert!(live.iter().all(|n| now.contains(n)));
    assert_eq!(now.len(), 5);
    drop(second);
    assert_eq!(folders(&base).len(), 3);
    let again = lab.take(&first);
    assert!(first.changes(&snapshot, &again).unwrap().is_empty());
    // The content is gone at once, even if somebody still holds a snapshot.
    drop(first);
    assert_eq!(folders(&base), ["not.txt"]);
    drop((snapshot, again));
}

#[test]
fn many_windows_open_at_the_same_time() {
    let lab = Lab::bare();
    let base = lab.root.join("ortak/snapshots");
    let stores: Vec<_> = std::thread::scope(|s| {
        let open = || s.spawn(|| Store::open(&base).unwrap());
        let started: Vec<_> = (0..8).map(|_| open()).collect();
        started.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(folders(&base).len(), 16);
    let alive = stores.iter().all(|s| s.0.home.path.join("empty").is_file());
    assert!(alive);
    drop(stores);
    assert_eq!(folders(&base), [""; 0]);
}

#[cfg(unix)]
#[test]
fn only_the_user_can_open_the_folder() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::with_files();
    let base = lab.root.join("ortak/snapshots");
    let store = lab.store();
    lab.take(&store);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&base), 0o700);
    assert_eq!(mode(&store.0.home.path), 0o700);
    // Also below a folder that was there before with wider permissions.
    fs::set_permissions(&base, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(mode(&lab.store().0.home.path), 0o700);
}

#[test]
fn a_store_inside_the_project_does_not_record_itself() {
    let lab = Lab::with_files();
    // The strongest rule a project can have against ignoring something.
    lab.write(".gitignore", "!*\n");
    lab.commit();
    let base = lab.path("ayar [x]/ortak");
    let store = Store::with(&base, CALM, lab.env()).unwrap();
    let before = lab.take(&store);
    lab.write("ayar [x]/kendi dosyam.txt", "1\n");
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["C ayar [x]/kendi dosyam.txt +1 -0"]);
}

#[test]
fn snapshots_belong_to_one_store() {
    let lab = Lab::with_files();
    let (one, two) = (lab.store(), lab.store());
    let (a, b) = (lab.take(&one), lab.take(&two));
    assert!(one.changes(&a, &b).is_err());
    assert!(two.patch(&a, &a, None).is_err());
}

/// Somebody cleaned up while Ortak runs.
#[test]
fn a_store_that_is_gone() {
    let lab = Lab::with_files();
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("oku.txt", "ajan\n");
    let after = lab.take(&store);
    store.changes(&before, &after).unwrap();
    fs::remove_dir_all(&store.0.home.path).unwrap();
    let paths = ["oku.txt".into()];
    let failed = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap_err();
    let text = "Dosyaların eski içeriği okunamadı. Hiçbir dosyaya dokunulmadı. Disk alanını denetleyip yeniden dene. ";
    assert!(failed.starts_with(text), "{failed}");
    assert_eq!(lab.read("oku.txt"), "ajan\n");
    let failed = store.take(&lab.repo).unwrap_err();
    assert!(
        failed.starts_with("Değişiklik kaydı yazılamadı. "),
        "{failed}"
    );
}

#[test]
fn every_message_is_for_a_person() {
    use Skip::*;
    for reason in [NoRepository, Ignored, TooManyFiles, TooLarge, TooSlow] {
        let text = reason.message();
        // What happened, then what to do.
        assert_eq!(text.matches(". ").count(), 1, "{text}");
        assert!(text.ends_with('.') && !text.contains(" - ") && !text.contains('—'));
    }
}
