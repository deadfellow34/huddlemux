//! Giving up in time, and staying correct while others write.
use super::*;
use crate::git::snapshot::{Fail, lists::Lists, record::Job, site::Site};
use std::{
    sync::{Arc, atomic::AtomicBool},
    thread,
    time::Instant,
};

fn skipped(store: &Store, dir: &Path) -> Skip {
    assert!(store.take(dir).unwrap().is_none());
    match store.attempt(dir).unwrap() {
        Attempt::Skipped(reason) => reason,
        Attempt::Taken(_) => panic!("{} was recorded", dir.display()),
    }
}

#[test]
fn folders_without_a_repository() {
    let lab = Lab::bare();
    let store = lab.store();
    assert_eq!(skipped(&store, &lab.repo), Skip::NoRepository);
    // An empty .git folder is no repository. Git looks further up as well.
    fs::create_dir(lab.path(".git")).unwrap();
    assert_eq!(skipped(&store, &lab.repo), Skip::NoRepository);
    fs::remove_dir(lab.path(".git")).unwrap();
    lab.init(&lab.repo, &[]);
    assert_eq!(skipped(&store, &lab.path(".git")), Skip::NoRepository);
    let bare = lab.root.join("çıplak");
    lab.init(&bare, &["--bare"]);
    assert_eq!(skipped(&store, &bare), Skip::NoRepository);
    // A broken repository and a missing folder are errors, and they say so.
    fs::write(lab.path(".git/HEAD"), "").unwrap();
    let broken = store.take(&lab.repo).unwrap_err();
    let next = "Yeniden dene, yine olmazsa depoyu git status ile denetle.";
    assert!(
        broken.starts_with(&format!("Git işlemi başarısız. {next} fatal: ")),
        "{broken}"
    );
    assert!(
        store
            .take(&lab.path("yok"))
            .unwrap_err()
            .starts_with("Klasör açılamadı. ")
    );
    let none = store.take(Path::new("")).unwrap_err();
    assert!(
        none.starts_with("Klasör yolu geçersiz. Klasörü yeniden seç. "),
        "{none}"
    );
}

#[test]
fn an_ignored_folder() {
    let lab = Lab::with_files();
    lab.write(".gitignore", "çıktı/\nkısmen/*\n!kısmen/-kal/\n");
    lab.write("çıktı/alt/a.txt", "1\n");
    lab.write("kısmen/-kal/b.txt", "1\n");
    lab.write("kısmen/git/b.txt", "1\n");
    let store = lab.store();
    for name in ["çıktı", "çıktı/alt", "kısmen/git"] {
        assert_eq!(skipped(&store, &lab.path(name)), Skip::Ignored, "{name}");
    }
    for name in ["kısmen", "kısmen/-kal", "kaynak"] {
        assert!(store.take(&lab.path(name)).unwrap().is_some(), "{name}");
    }
}

#[test]
fn too_much_to_record() {
    let lab = Lab::with_files();
    for n in 0..20 {
        lab.write(&format!("çok/{n}.txt"), format!("{n}\n").repeat(50));
    }
    let tight = |change: fn(&mut Limits)| {
        let mut limits = CALM;
        change(&mut limits);
        lab.store_with(limits)
    };
    let store = tight(|l| l.files = 19);
    assert_eq!(skipped(&store, &lab.repo), Skip::TooManyFiles);
    assert_eq!(
        skipped(&tight(|l| l.listing = 100), &lab.repo),
        Skip::TooManyFiles
    );
    assert_eq!(
        skipped(&tight(|l| l.index = 100), &lab.repo),
        Skip::TooManyFiles
    );
    assert_eq!(
        skipped(&tight(|l| l.bytes = 1000), &lab.repo),
        Skip::TooLarge
    );
    assert_eq!(
        skipped(&tight(|l| l.total = 1000), &lab.repo),
        Skip::TooLarge
    );
    assert_eq!(
        skipped(&tight(|l| l.time = Duration::ZERO), &lab.repo),
        Skip::TooSlow
    );
    // Exactly at the limit is fine, and a smaller folder is too.
    assert!(tight(|l| l.files = 20).take(&lab.repo).unwrap().is_some());
    assert!(store.take(&lab.path("kaynak")).unwrap().is_some());
    // Tracked files that did not change cost nothing.
    lab.commit();
    assert!(tight(|l| l.files = 0).take(&lab.repo).unwrap().is_some());
}

/// Looking at every file of a huge tree would take longer than the snapshot may.
#[cfg(unix)]
#[test]
fn too_much_is_given_up_before_all_of_it_is_opened() {
    let lab = Lab::with_files();
    let names = ["1.txt", "2.txt", "3.txt", "4.txt", "kapalı.txt"];
    names.iter().for_each(|n| lab.write(n, "eski\n"));
    lab.commit();
    names.iter().for_each(|n| lab.write(n, "yeni içerik\n"));
    let Some(open) = close(&lab, "kapalı.txt") else {
        return;
    };
    // The last one would be an error of its own.
    assert!(lab.store().take(&lab.repo).is_err());
    let store = lab.store_with(Limits { files: 3, ..CALM });
    assert_eq!(skipped(&store, &lab.repo), Skip::TooManyFiles);
    open();
}

#[test]
fn the_time_also_ends_while_files_are_opened() {
    let lab = Lab::with_files();
    let store = lab.store();
    let env = lab.env();
    let site = Site::locate(&lab.repo, &env, Instant::now() + CALM.time).unwrap();
    let job = |until| Job {
        inner: &store.0,
        dir: &lab.repo,
        site: &site,
        limits: &CALM,
        until,
    };
    let lists = Lists {
        fresh: b"oku.txt\0".to_vec(),
        ..Lists::default()
    };
    let (now, none) = (Instant::now(), BTreeMap::new());
    assert!(job(now + CALM.time).plan(&lists, &[], &none).is_ok());
    let late = job(now).plan(&lists, &[], &none).err();
    assert!(matches!(late, Some(Fail::Skip(Skip::TooSlow))));
}

#[test]
fn a_folder_that_was_too_much_is_not_asked_again_at_once() {
    let lab = Lab::with_files();
    lab.write("yeni.txt", "1\n");
    let store = lab.store_with(Limits { files: 0, ..CALM });
    let pause = |until: Instant| {
        let mut paused = store.0.paused.lock().unwrap();
        paused.values_mut().for_each(|p| p.0 = until);
    };
    let began = Instant::now();
    assert!(store.take(&lab.repo).unwrap().is_none());
    // Much longer than the attempt took.
    let until = store.0.paused.lock().unwrap()[&lab.repo].0;
    assert!(until - began > Duration::from_millis(100));
    // The reason is gone, but the answer stays for a while.
    lab.remove("yeni.txt");
    pause(Instant::now() + Duration::from_secs(600));
    assert_eq!(skipped(&store, &lab.repo), Skip::TooManyFiles);
    pause(Instant::now());
    assert!(store.take(&lab.repo).unwrap().is_some());
}

#[test]
fn a_copied_project_is_not_a_changed_one() {
    let lab = Lab::new();
    for n in 0..300 {
        lab.write(&format!("{}/{n}.txt", n % 7), format!("{n}\n"));
    }
    lab.commit();
    // Same content, new times, like after `cp -R`.
    for n in 0..300 {
        lab.age(&format!("{}/{n}.txt", n % 7));
    }
    let untouched = listing(&lab.path(".git"));
    let store = lab.store_with(Limits { files: 5, ..CALM });
    let changes = lab.turn(&store, |lab| lab.write("0/7.txt", "yedi\n"));
    assert_eq!(changes, ["M 0/7.txt +1 -1"]);
    assert!(listing(&lab.path(".git")) == untouched);
}

#[test]
fn recorded_content_goes_away_with_its_snapshots() {
    let lab = Lab::with_files();
    let store = lab.store_with(Limits { keep: 0, ..CALM });
    let places = || {
        let rows = fs::read_dir(&store.0.home.path).unwrap();
        rows.filter(|r| r.as_ref().unwrap().file_type().unwrap().is_dir())
            .count()
    };
    let mut last = lab.take(&store);
    for n in 0..5 {
        lab.write("oku.txt", format!("{n}\n"));
        let next = lab.take(&store);
        // The two snapshots do not share their content any more.
        let changes = store.changes(&last, &next).unwrap();
        assert_eq!(changes.len(), 1);
        store.patch(&last, &next, Some("oku.txt")).unwrap();
        last = next;
        assert!(places() <= 3, "{}", places());
    }
    assert!(store.0.used() < 100);
}

/// The store remembers the last snapshot of every folder. That must not use up the space of the
/// next project.
#[test]
fn content_that_nobody_needs_makes_room() {
    let labs: Vec<_> = (0..5).map(|_| Lab::with_files()).collect();
    let store = labs[0].store_with(Limits {
        total: 3000,
        ..CALM
    });
    labs.iter()
        .for_each(|lab| lab.write("veri.txt", "x".repeat(900)));
    for lab in &labs {
        lab.take(&store);
    }
    assert!(store.0.used() <= 3000);
    // What somebody holds stays, and then it is too much.
    let held: Vec<_> = labs[..3].iter().map(|lab| lab.take(&store)).collect();
    assert_eq!(skipped(&store, &labs[3].repo), Skip::TooLarge);
    drop(held);
    store.0.paused.lock().unwrap().clear();
    lab_changes_once_more(&store, &labs[3]);
}
fn lab_changes_once_more(store: &Store, lab: &Lab) {
    let changes = lab.turn(store, |lab| lab.write("oku.txt", "bir\n"));
    assert_eq!(changes, ["M oku.txt +0 -2"]);
}

#[test]
fn a_huge_patch_is_refused() {
    let lab = Lab::with_files();
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("dev.txt", "uzunca bir satır daha\n".repeat(120_000));
    lab.write("oku.txt", "küçük\n");
    let after = lab.take(&store);
    let refused = store.patch(&before, &after, None).unwrap_err();
    assert_eq!(refused, "Fark 2 MiB sınırını geçti. Tek dosya seç.");
    // This one is a single file already.
    let refused = store.patch(&before, &after, Some("dev.txt")).unwrap_err();
    assert_eq!(
        refused,
        "Bu dosyanın farkı 2 MiB sınırını geçti. Farkı git diff ile aç."
    );
    assert!(
        store
            .patch(&before, &after, Some("oku.txt"))
            .unwrap()
            .contains("+küçük")
    );
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(changes[0].added, Some(120_000));
}

/// None if this user can open everything.
#[cfg(unix)]
fn close(lab: &Lab, name: &str) -> Option<impl Fn()> {
    use std::os::unix::fs::PermissionsExt;
    let path = lab.path(name);
    let old = fs::metadata(&path).unwrap().permissions();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let open = fs::File::open(&path).is_ok();
    (!open).then_some(move || fs::set_permissions(&path, old.clone()).unwrap())
}

/// Git looks closer at a file from the same second as its index. In a closed folder it cannot, and
/// it then took the file for unchanged for good.
#[cfg(unix)]
#[test]
fn a_change_in_a_folder_that_was_closed_for_a_while() {
    let lab = Lab::with_files();
    lab.git(&["config", "core.trustCtime", "false"]);
    let time = SystemTime::now() - Duration::from_secs(60);
    let same_second = |name: &str| {
        let file = fs::File::options().write(true).open(lab.path(name));
        file.unwrap().set_modified(time).unwrap();
    };
    same_second("kaynak/ana dosya.rs");
    lab.git(&["update-index", "--refresh"]);
    same_second(".git/index");
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("kaynak/ana dosya.rs", "fn niam() {}\n");
    same_second("kaynak/ana dosya.rs");
    lab.write("oku.txt", "");
    let Some(open) = close(&lab, "kaynak") else {
        return;
    };
    lab.take(&store);
    open();
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    let wanted = ["M kaynak/ana dosya.rs +1 -1", "M oku.txt +0 -3"];
    assert_eq!(show(&changes), wanted);
}

#[cfg(unix)]
#[test]
fn what_cannot_be_opened_is_neither_new_nor_gone() {
    let lab = Lab::with_files();
    lab.write("veritabanı/iç/a.dat", "kullanıcının verisi\n");
    lab.write("kapalı.txt", "x\n");
    let Some(open) = close(&lab, "veritabanı") else {
        return;
    };
    let open_file = close(&lab, "kapalı.txt").unwrap();
    let store = lab.store();
    // Undoing this turn must not delete them.
    let changes = lab.turn(&store, |lab| {
        open();
        open_file();
        lab.write("yeni.txt", "1\n");
    });
    assert_eq!(changes, ["C yeni.txt +1 -0"]);
    let changes = lab.turn(&store, |lab| {
        assert!(close(lab, "veritabanı").is_some());
        lab.write("yeni.txt", "2\n");
        // Makes the next snapshot start from the user's index again.
        lab.git(&["add", "yeni.txt"]);
    });
    assert_eq!(changes, ["M yeni.txt +1 -1"]);
    open();
    // A file that Git knows cannot be left out, so this one has a name in the message.
    lab.write("oku.txt", "değişti\n");
    let open = close(&lab, "oku.txt").unwrap();
    let refused = store.take(&lab.repo).unwrap_err();
    assert!(
        refused.starts_with("oku.txt okunamadı. İznini düzeltip yeniden dene."),
        "{refused}"
    );
    open();
    assert!(store.take(&lab.repo).unwrap().is_some());
}

#[test]
fn several_turns_in_one_folder() {
    let lab = Lab::with_files();
    let store = lab.store();
    let first = lab.take(&store);
    lab.write("oku.txt", "bir\n");
    lab.write("yeni.txt", "iki\n");
    let all: Vec<_> = thread::scope(|s| {
        let started: Vec<_> = (0..4).map(|_| s.spawn(|| lab.take(&store))).collect();
        started.into_iter().map(|t| t.join().unwrap()).collect()
    });
    for one in &all {
        let changes = store.changes(&first, one).unwrap();
        assert_eq!(show(&changes), ["M oku.txt +0 -2", "C yeni.txt +1 -0"]);
        assert_eq!(store.changes(&all[0], one).unwrap(), []);
    }
}

#[test]
fn others_may_write_at_the_same_time() {
    let lab = Lab::with_files();
    let store = lab.store();
    let stop = Arc::new(AtomicBool::new(false));
    let writer = thread::spawn({
        let (stop, repo) = (stop.clone(), lab.repo.clone());
        move || {
            let mut n = 0_usize;
            while !stop.load(Ordering::Relaxed) {
                n += 1;
                let path = repo.join(format!("hızlı/{}", n % 40));
                // Files, folders with the same names, and nothing, in turn.
                let _ = match n / 40 % 3 {
                    0 => fs::create_dir_all(repo.join("hızlı"))
                        .and_then(|()| fs::write(&path, format!("{n}\n").repeat(n % 500))),
                    1 => fs::remove_file(&path)
                        .and_then(|()| fs::create_dir(&path))
                        .and_then(|()| fs::write(path.join("iç"), "1\n")),
                    _ => fs::remove_dir_all(&path),
                };
            }
        }
    });
    let mut good = Vec::new();
    for _ in 0..12 {
        match store.take(&lab.repo) {
            Ok(snapshot) => good.extend(snapshot),
            // Windows calls a file that is just being deleted unreadable.
            Err(text) => assert!(
                text.starts_with("Dosyalar kaydedilemedi. ")
                    || cfg!(windows) && text.contains(" okunamadı. "),
                "{text}"
            ),
        }
    }
    stop.store(true, Ordering::Relaxed);
    writer.join().unwrap();
    for pair in good.windows(2) {
        store.changes(&pair[0], &pair[1]).unwrap();
        store.patch(&pair[0], &pair[1], None).unwrap();
    }
    // Once it is quiet, the snapshot shows exactly what is there.
    let before = lab.take(&store);
    fs::remove_dir_all(lab.path("hızlı")).unwrap_or_default();
    let after = lab.take(&store);
    let gone = store.changes(&before, &after).unwrap();
    assert!(
        gone.iter()
            .all(|f| f.kind == Kind::Deleted && f.path.starts_with("hızlı/"))
    );
    let last = lab.turn(&store, |_| {});
    assert_eq!(last, [""; 0]);
}
