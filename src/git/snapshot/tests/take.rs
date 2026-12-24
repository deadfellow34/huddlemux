//! Which files changed, whatever a turn does to them.
use super::*;

#[test]
fn a_quiet_turn_changes_nothing() {
    let lab = Lab::with_files();
    let store = lab.store();
    assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
    lab.write("taslak.txt", "yeni\n");
    lab.write("oku.txt", "kaydedilmemiş\n");
    assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
}

#[test]
fn finds_created_changed_deleted_and_renamed_files() {
    let lab = Lab::with_files();
    lab.write("taslak.txt", "eski taslak\n");
    lab.write("eski ad.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    lab.write("resim.png", b"\x89PNG\0\x01");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.write("oku.txt", "bir\nIKI\nüç\ndört\n");
        lab.write("taslak.txt", "yeni taslak\n");
        lab.write("kaynak/-ş işlev.rs", "");
        lab.write("yeni klasör/ğ.txt", "ilk satır\nson satır\n");
        lab.write("resim.png", b"\x89PNG\0\x02");
        lab.remove("silinecek.txt");
        fs::rename(lab.path("eski ad.txt"), lab.path("-yeni 'ad'.txt")).unwrap();
    });
    assert_eq!(
        changes,
        [
            "R eski ad.txt > -yeni 'ad'.txt +0 -0",
            "M kaynak/-ş işlev.rs +0 -1",
            "M oku.txt +2 -1",
            "M resim.png +? -?",
            "D silinecek.txt +0 -2",
            "M taslak.txt +1 -1",
            "C yeni klasör/ğ.txt +2 -0",
        ]
    );
}

#[test]
fn only_the_turn_itself_counts() {
    let lab = Lab::with_files();
    lab.write("oku.txt", "kullanıcının işi\n");
    lab.write("kullanıcı.txt", "x\n");
    lab.remove("silinecek.txt");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| lab.write("ajan.txt", "y\n"));
    assert_eq!(changes, ["C ajan.txt +1 -0"]);
}

#[test]
fn a_commit_during_the_turn_hides_nothing() {
    let lab = Lab::with_files();
    lab.write("taslak.txt", "a\n");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.write("oku.txt", "bir\n");
        lab.write("yeni.txt", "kaydedilen\n");
        lab.remove("silinecek.txt");
        lab.commit();
        lab.write("yeni.txt", "kaydedilen\neklenen\n");
    });
    assert_eq!(
        changes,
        [
            "M oku.txt +0 -2",
            "D silinecek.txt +0 -2",
            "C yeni.txt +2 -0"
        ]
    );
}

#[test]
fn a_change_of_the_same_size_in_the_same_second_is_seen() {
    let lab = Lab::with_files();
    let store = lab.store();
    for n in 0..6 {
        lab.write("oku.txt", format!("tur {n}\n"));
        let before = lab.take(&store);
        let time = fs::metadata(lab.path("oku.txt")).unwrap().modified();
        lab.write("oku.txt", format!("TUR {n}\n"));
        // Windows has no second time stamp that would still tell the difference.
        if cfg!(unix) {
            let file = fs::File::options().write(true).open(lab.path("oku.txt"));
            file.unwrap().set_modified(time.unwrap()).unwrap();
        }
        let after = lab.take(&store);
        let changes = show(&store.changes(&before, &after).unwrap());
        assert_eq!(changes, ["M oku.txt +1 -1"], "{n}");
    }
}

#[test]
fn files_and_folders_can_swap_places() {
    let lab = Lab::with_files();
    lab.write("veri", "dosya\n");
    lab.write("klasör/bir.txt", "1\n");
    lab.write("klasör/iki.txt", "2\n");
    lab.commit();
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.remove("veri");
        lab.write("veri/içerik.txt", "artık klasör\nolur\n");
        fs::remove_dir_all(lab.path("klasör")).unwrap();
        lab.write("klasör", "artık dosya\n");
    });
    assert_eq!(
        changes,
        [
            "C klasör +1 -0",
            "D klasör/bir.txt +0 -1",
            "D klasör/iki.txt +0 -1",
            "D veri +0 -1",
            "C veri/içerik.txt +2 -0",
        ]
    );
}

#[test]
fn an_ignore_rule_never_creates_or_deletes_a_file() {
    let lab = Lab::with_files();
    lab.write(".gitignore", ".env\nözel/\n");
    lab.write(".env", "PAROLA=1\n");
    lab.write("özel/not.txt", "x\n");
    lab.write("günlük.log", "y\n");
    lab.commit();
    lab.write("geçici.log", "z\n");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.write(".gitignore", "*.log\n");
        lab.write("yeni.txt", "n\n");
    });
    // Undoing this turn must not touch .env, although Git sees it now for the first time.
    assert_eq!(changes, ["M .gitignore +1 -2", "C yeni.txt +1 -0"]);
    let changes = lab.turn(&store, |lab| lab.write("günlük.log", "yy\n"));
    assert_eq!(changes, ["M günlük.log +1 -1"]);
    let changes = lab.turn(&store, |lab| lab.write("geçici.log", "zz\n"));
    assert_eq!(changes, [""; 0]);
}

/// A rule or another repository can cover the place of a file that is really gone. If Git never
/// had it, the snapshot has the only copy left.
#[test]
fn a_deleted_file_is_not_taken_for_a_hidden_one() {
    let cover: [fn(&Lab); 3] = [
        |lab| lab.write(".gitignore", "veri/\n"),
        |lab| lab.init(&lab.path("veri"), &[]),
        |lab| {
            lab.write(".git/info/exclude", "/veri/\n");
            lab.commit();
        },
    ];
    for (n, cover) in cover.into_iter().enumerate() {
        let lab = Lab::with_files();
        lab.write("veri/kayıtlı.txt", "1\n");
        lab.commit();
        lab.write("veri/ğ.txt", "tek kopya\n");
        lab.write("veri/kalan.txt", "duruyor\n");
        let store = lab.store();
        let before = lab.take(&store);
        lab.remove("veri/ğ.txt");
        lab.git(&["rm", "-q", "veri/kayıtlı.txt"]);
        cover(&lab);
        let after = lab.take(&store);
        let changes = store.changes(&before, &after).unwrap();
        let mut gone = show(&changes);
        gone.retain(|row| !row.contains(".gitignore"));
        assert_eq!(
            gone,
            ["D veri/kayıtlı.txt +0 -1", "D veri/ğ.txt +0 -1"],
            "{n}"
        );
        let paths = ["veri/ğ.txt".into()];
        let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
        plan.apply().unwrap();
        assert_eq!(lab.read("veri/ğ.txt"), "tek kopya\n");
        // The next snapshot does not bring the news again, and knows that the other one is gone.
        assert_eq!(lab.turn(&store, |_| {}), [""; 0], "{n}");
        let last = lab.take(&store);
        let gone = show(&store.changes(&before, &last).unwrap());
        assert!(
            gone.contains(&"D veri/kayıtlı.txt +0 -1".into()),
            "{n} {gone:?}"
        );
    }
}

/// A rule matches the file, but the user keeps it in the repository. Once it was away, Git lists it
/// as ignored, because the snapshots no longer had it.
#[test]
fn a_tracked_file_that_a_rule_matches_comes_back() {
    let lab = Lab::with_files();
    lab.write(".gitignore", "çıktı/\n");
    lab.write("çıktı/paket.js", "1\n");
    lab.git(&["add", "-f", "çıktı/paket.js"]);
    lab.commit();
    let store = lab.store();
    let before = lab.take(&store);
    fs::remove_dir_all(lab.path("çıktı")).unwrap();
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["D çıktı/paket.js +0 -1"]);
    let paths = ["çıktı/paket.js".into()];
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    plan.apply().unwrap();
    let changes = lab.turn(&store, |lab| lab.write("çıktı/paket.js", "1\n2\n"));
    assert_eq!(changes, ["M çıktı/paket.js +1 -0"]);
    // While it is away, Git names only the ignored folder.
    lab.write("çıktı/yok sayılan.js", "x\n");
    lab.remove("çıktı/paket.js");
    lab.take(&store);
    let changes = lab.turn(&store, |lab| lab.write("çıktı/paket.js", "3\n"));
    assert_eq!(changes, ["C çıktı/paket.js +1 -0"]);
}

#[test]
fn rules_from_outside_the_project_count() {
    let lab = Lab::with_files();
    let names = ["klasik.a", "kişisel.b", "depo.c", "görünen.d"];
    fs::create_dir_all(lab.root.join("home/.config/git")).unwrap();
    fs::write(lab.root.join("home/.config/git/ignore"), "*.a\n").unwrap();
    lab.write(".git/info/exclude", "*.c");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| names.iter().for_each(|n| lab.write(n, "1\n")));
    assert_eq!(changes, ["C görünen.d +1 -0", "C kişisel.b +1 -0"]);
    names.iter().for_each(|n| lab.remove(n));
    // A setting replaces the usual place.
    fs::write(lab.root.join("home/kurallar"), "*.b\n").unwrap();
    lab.git(&["config", "core.excludesFile", "~/kurallar"]);
    let changes = lab.turn(&store, |lab| names.iter().for_each(|n| lab.write(n, "1\n")));
    assert_eq!(changes, ["C görünen.d +1 -0", "C klasik.a +1 -0"]);
}

#[test]
fn a_new_file_next_to_ignored_ones_is_new() {
    let lab = Lab::with_files();
    lab.write(".gitignore", "*.log\n");
    lab.write("günlük/dün.log", "1\n");
    lab.commit();
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.write("günlük/özet.md", "1\n");
        lab.write("günlük/bugün.log", "2\n");
    });
    assert_eq!(changes, ["C günlük/özet.md +1 -0"]);
}

#[cfg(unix)]
#[test]
fn links_permissions_and_special_files() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let lab = Lab::with_files();
    symlink("oku.txt", lab.path("bağ")).unwrap();
    lab.write("betik.sh", "echo\n");
    lab.commit();
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.remove("bağ");
        symlink("silinecek.txt", lab.path("bağ")).unwrap();
        symlink("yok", lab.path("boşta")).unwrap();
        let run = fs::Permissions::from_mode(0o755);
        fs::set_permissions(lab.path("betik.sh"), run).unwrap();
        lab.remove("oku.txt");
        let made = Command::new("mkfifo").arg(lab.path("oku.txt")).status();
        assert!(made.unwrap().success());
        fs::rename(lab.path("kaynak"), lab.path("taşınan")).unwrap();
        symlink("taşınan", lab.path("kaynak")).unwrap();
    });
    assert_eq!(
        changes,
        [
            "M bağ +1 -1",
            "M betik.sh +0 -0",
            "C boşta +1 -0",
            "C kaynak +1 -0",
            "D oku.txt +0 -3",
            "R kaynak/-ş işlev.rs > taşınan/-ş işlev.rs +0 -0",
            "R kaynak/ana dosya.rs > taşınan/ana dosya.rs +0 -0",
        ]
    );
}

#[cfg(unix)]
#[test]
fn names_that_a_shell_would_trip_over() {
    let lab = Lab::with_files();
    let store = lab.store();
    let names = [
        " baş",
        "\"tırnak\"",
        "*",
        ":(top)x",
        "a\\b",
        "iki\nsatır",
        "son ",
    ];
    let before = lab.take(&store);
    names.iter().for_each(|n| lab.write(n, "1\n"));
    let after = lab.take(&store);
    let found = store.changes(&before, &after).unwrap();
    let mut found: Vec<_> = found.iter().map(|f| f.path.as_str()).collect();
    found.sort_unstable();
    assert_eq!(found, names);
    for name in names {
        let patch = store.patch(&before, &after, Some(name)).unwrap();
        assert_eq!(patch.matches("diff --git ").count(), 1, "{name}");
    }
}

#[test]
fn a_patch_shows_one_file_or_all() {
    let lab = Lab::with_files();
    lab.write("eski.txt", "1\n2\n3\n4\n5\n6\n");
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("oku.txt", "bir\nIKI\nüç\n");
    lab.remove("eski.txt");
    lab.write("ğ yeni.txt", "1\n2\n3\n4\n5\n6\n7\n");
    let after = lab.take(&store);
    let one = store.patch(&before, &after, Some("oku.txt")).unwrap();
    assert!(one.starts_with("diff --git a/oku.txt b/oku.txt\n"));
    assert!(
        one.ends_with("@@ -1,3 +1,3 @@\n bir\n-iki\n+IKI\n üç\n"),
        "{one}"
    );
    let moved = store.patch(&before, &after, Some("ğ yeni.txt")).unwrap();
    assert!(moved.contains("rename from eski.txt\nrename to ğ yeni.txt\n"));
    assert!(moved.contains("\n+7\n"));
    let all = store.patch(&before, &after, None).unwrap();
    assert!(all.contains(&one) && all.contains(&moved));
    assert_eq!(store.patch(&before, &after, Some("yok")).unwrap(), "");
    assert_eq!(store.patch(&after, &after, None).unwrap(), "");
    // The way back is a diff too.
    let back = store.patch(&after, &before, Some("oku.txt")).unwrap();
    assert!(back.contains("\n-IKI\n+iki\n"));
}

/// Git takes a file from the project instead of its own copy if the index says that both are the
/// same. By now the rules can be others, or somebody writes to the file at this moment.
#[test]
fn a_comparison_does_not_look_at_the_project() {
    let lab = Lab::new();
    lab.write(".gitattributes", "*.txt text\n");
    lab.write("oku.txt", "bir\r\niki\r\n");
    lab.commit();
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("oku.txt", "bir\r\niki\r\nüç\r\n");
    lab.age("oku.txt");
    let after = lab.take(&store);
    lab.write(".gitattributes", "*.txt -text\n");
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["M oku.txt +1 -0"]);
    let patch = store.patch(&before, &after, None).unwrap();
    assert!(patch.ends_with(" iki\n+üç\n"), "{patch}");
}
