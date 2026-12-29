//! Turns that outlive their store, and several turns as one.
use super::*;
use std::collections::BTreeSet;

fn paths(store: &Store, (before, after): &(Snapshot, Snapshot)) -> Vec<String> {
    let changes = store.changes(before, after).unwrap();
    changes.into_iter().map(|f| f.path).collect()
}
fn turn(lab: &Lab, store: &Store, work: impl FnOnce()) -> (Snapshot, Snapshot) {
    let before = lab.take(store);
    work();
    (before, lab.take(store))
}
fn back_already(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| (*p).to_owned()).collect()
}
fn back(lab: &Lab, store: &Store, before: &Snapshot, after: &Snapshot) -> Restore {
    let all = paths(store, &(before.clone(), after.clone()));
    Restore::selective(store, &lab.repo, before, after, &all).unwrap()
}

#[test]
fn a_turn_goes_back_after_its_program_has_ended() {
    let lab = Lab::with_files();
    lab.write("eski ad.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    lab.commit();
    lab.write("taslak.txt", "kullanıcının\n");
    let store = lab.store();
    let pair = turn(&lab, &store, || {
        lab.write("oku.txt", "bir\nARA\niki\nüç\n");
        lab.write("taslak.txt", "ajanın\n");
        lab.write("yeni/a.txt", "yepyeni\n");
        lab.remove("silinecek.txt");
        fs::rename(lab.path("eski ad.txt"), lab.path("yeni ad.txt")).unwrap();
    });
    let was = show(&store.changes(&pair.0, &pair.1).unwrap());
    let patch = store.patch(&pair.0, &pair.1, Some("oku.txt")).unwrap();
    let kept = lab.root.join("tur");
    store.keep(&pair.0, &pair.1, &kept).unwrap();
    drop((pair, store));

    let store = lab.store();
    let (before, after) = store.recall(&kept, &lab.repo).unwrap();
    assert_eq!(show(&store.changes(&before, &after).unwrap()), was);
    let again = store.patch(&before, &after, Some("oku.txt")).unwrap();
    assert!(again == patch && patch.contains("+ARA"));
    let plan = back(&lab, &store, &before, &after);
    assert_eq!((plan.files().len(), plan.left().len()), (5, 0));
    plan.run().unwrap();
    assert_eq!(lab.read("taslak.txt"), "kullanıcının\n");
    assert_eq!(lab.read("oku.txt"), "bir\niki\nüç\n");
    assert!(lab.exists("silinecek.txt") && lab.exists("eski ad.txt"));
    assert!(!lab.exists("yeni/a.txt") && !lab.exists("yeni ad.txt"));
    // And once more the other way.
    back(&lab, &store, &after, &before).run().unwrap();
    assert_eq!(lab.read("yeni/a.txt"), "yepyeni\n");
    assert!(!lab.exists("silinecek.txt"));
}
#[test]
fn a_file_that_changed_since_stays() {
    let lab = Lab::with_files();
    let store = lab.store();
    let pair = turn(&lab, &store, || {
        lab.write("oku.txt", "ajan\n");
        lab.write("yeni.txt", "ajan\n");
    });
    let kept = lab.root.join("tur");
    store.keep(&pair.0, &pair.1, &kept).unwrap();
    drop((pair, store));
    lab.write("yeni.txt", "kullanıcı\n");
    let store = lab.store();
    let (before, after) = store.recall(&kept, &lab.repo).unwrap();
    let plan = back(&lab, &store, &before, &after);
    assert_eq!(plan.files()[0].path, "oku.txt");
    assert_eq!(plan.left()[0].path, "yeni.txt");
    plan.run().unwrap();
    assert_eq!(lab.read("yeni.txt"), "kullanıcı\n");
}
#[test]
fn a_record_is_only_for_its_own_folder_and_only_whole() {
    let lab = Lab::with_files();
    let store = lab.store();
    let pair = turn(&lab, &store, || lab.write("oku.txt", "ajan\n"));
    let kept = lab.root.join("tur");
    store.keep(&pair.0, &pair.1, &kept).unwrap();
    let other = Lab::with_files();
    assert!(store.recall(&kept, &other.repo).is_err());
    assert!(store.recall(&kept, &lab.path("kaynak")).is_err());
    fs::write(kept.join("new.files"), "DIRC").unwrap();
    assert!(store.recall(&kept, &lab.repo).is_err());
    assert!(store.recall(&lab.root.join("yok"), &lab.repo).is_err());
    // Too much to be kept leaves nothing behind.
    let pair = turn(&lab, &store, || lab.write("büyük.txt", "x".repeat(5000)));
    let large = lab.root.join("büyük");
    assert!(store.keep(&pair.0, &pair.1, &large).is_err() && !large.exists());
}
#[test]
fn some_turns_go_back_as_one() {
    let lab = Lab::with_files();
    let store = lab.store();
    let first = turn(&lab, &store, || {
        lab.write("oku.txt", "birinci\n");
        lab.write("a.txt", "bambaşka bir metin\n");
        lab.write("ara.txt", "geçici\n");
    });
    // The user goes on with one of them, and writes one that no turn knows.
    lab.write("oku.txt", "birinci\nkullanıcı\n");
    lab.write("kullanıcı.txt", "benim\n");
    let second = turn(&lab, &store, || {
        lab.write("oku.txt", "ikinci\n");
        lab.remove("ara.txt");
        lab.remove("silinecek.txt");
        lab.write("c.txt", "zaten geri alındı\n");
    });
    lab.remove("c.txt");
    let chain = store
        .chain(
            &lab.repo,
            &[
                (first, back_already(&[])),
                (second, back_already(&["c.txt"])),
            ],
        )
        .unwrap();
    assert_eq!(chain.between, ["oku.txt"]);
    let changed = show(&store.changes(&chain.before, &chain.after).unwrap());
    let names: Vec<_> = changed.iter().map(|row| &row[..4]).collect();
    // What came and went in between is no change of all together.
    assert_eq!(names, ["C a.", "M ok", "D si"], "{changed:?}");
    back(&lab, &store, &chain.before, &chain.after)
        .run()
        .unwrap();
    assert_eq!(lab.read("oku.txt"), "bir\niki\nüç\n");
    assert!(!lab.exists("a.txt") && lab.exists("silinecek.txt"));
    assert_eq!(lab.read("kullanıcı.txt"), "benim\n");
    // All of it can be made again.
    back(&lab, &store, &chain.after, &chain.before)
        .run()
        .unwrap();
    assert_eq!(lab.read("oku.txt"), "ikinci\n");
    assert!(lab.exists("a.txt") && !lab.exists("silinecek.txt"));
}
#[cfg(unix)]
#[test]
fn the_rights_of_a_file_come_back_too() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::with_files();
    lab.write("betik.sh", "#!/bin/sh\n");
    let script = lab.path("betik.sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    lab.commit();
    let store = lab.store();
    let pair = turn(&lab, &store, || lab.remove("betik.sh"));
    let kept = lab.root.join("tur");
    store.keep(&pair.0, &pair.1, &kept).unwrap();
    let (before, after) = store.recall(&kept, &lab.repo).unwrap();
    back(&lab, &store, &before, &after).run().unwrap();
    let mode = script.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}
