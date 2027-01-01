//! Taking a turn back.
use super::*;

fn every(store: &Store, before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let changes = store.changes(before, after).unwrap();
    changes.into_iter().map(|f| f.path).collect()
}
fn prepare(lab: &Lab, store: &Store, before: &Snapshot, after: &Snapshot) -> Restore {
    let paths = every(store, before, after);
    Restore::prepare(store, &lab.repo, before, after, &paths).unwrap()
}
/// Files and links outside of .git, with their content and permissions.
fn files(lab: &Lab) -> BTreeMap<PathBuf, (u32, Vec<u8>)> {
    let git = lab.path(".git");
    // Empty folders stay where the file system does not tell how old they are.
    let ages = super::super::age::Moment::now(&lab.root.join("time"))
        .knew(&git)
        .is_some();
    let all = listing(&lab.repo).into_keys();
    all.filter(|p| !p.starts_with(&git) && (ages || !p.is_dir()))
        .map(|path| {
            let meta = path.symlink_metadata().unwrap();
            #[cfg(unix)]
            let mode = std::os::unix::fs::PermissionsExt::mode(&meta.permissions());
            #[cfg(not(unix))]
            let mode = 0;
            let data = if meta.is_symlink() {
                let target = fs::read_link(&path).unwrap();
                target.to_string_lossy().into_owned().into_bytes()
            } else if meta.is_dir() {
                Vec::new()
            } else {
                fs::read(&path).unwrap()
            };
            (path, (mode, data))
        })
        .collect()
}

#[test]
fn everything_is_as_it_was_before() {
    let lab = Lab::with_files();
    lab.write(".gitignore", "*.log\n");
    lab.write("yok sayılan.log", "1\n");
    lab.write("resim.png", b"\x89PNG\0\x01\r\n\n");
    lab.write("eski ad.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    lab.commit();
    lab.write("taslak.txt", "kullanıcının\n");
    lab.write("oku.txt", "hazırlanmış\n");
    lab.git(&["add", "oku.txt"]);
    lab.write("oku.txt", "bir\nkaydedilmemiş\n");
    let store = lab.store();
    let before = lab.take(&store);
    let was = files(&lab);
    lab.write("oku.txt", "ajan\n");
    lab.write("taslak.txt", "ajan\n");
    lab.write("resim.png", b"\x89PNG\0\x02");
    lab.write("yeni/derin/a.txt", "yepyeni içerik\n");
    lab.write("yeni/b.txt", "başka bir şey\n");
    fs::remove_dir_all(lab.path("kaynak")).unwrap();
    fs::rename(lab.path("eski ad.txt"), lab.path("-yeni ad.txt")).unwrap();
    let after = lab.take(&store);
    let git = listing(&lab.path(".git"));
    let plan = prepare(&lab, &store, &before, &after);
    assert_eq!(plan.title(), "8 dosyayı eski haline getir");
    let detail = plan.detail();
    for row in [
        "Eski içeriği yazılacak  ·  oku.txt",
        "Silinecek  ·  yeni/derin/a.txt",
        "Yeniden oluşturulacak  ·  kaynak/-ş işlev.rs",
        "Eski adına dönecek  ·  -yeni ad.txt  ·  eski ad.txt",
    ] {
        assert!(detail.contains(row), "{row}\n{detail}");
    }
    assert!(plan.left().is_empty() && plan.files().len() == 8);
    // Looking is free.
    assert_eq!(lab.read("oku.txt"), "ajan\n");
    assert_eq!(plan.apply().unwrap(), "8 dosya eski haline döndü.");
    assert_eq!(files(&lab), was);
    assert!(listing(&lab.path(".git")) == git);
    let now = lab.take(&store);
    assert_eq!(store.changes(&before, &now).unwrap(), []);
    // The same proposal the other way round does the turn again.
    let plan = prepare(&lab, &store, &after, &now);
    plan.apply().unwrap();
    assert_eq!(lab.read("yeni/derin/a.txt"), "yepyeni içerik\n");
    assert!(!lab.exists("kaynak") && !lab.exists("eski ad.txt"));
}

#[cfg(unix)]
#[test]
fn permissions_and_links_come_back() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let lab = Lab::with_files();
    let mode = |name: &str, mode| {
        fs::set_permissions(lab.path(name), fs::Permissions::from_mode(mode)).unwrap();
    };
    lab.write("betik.sh", "echo 1\n");
    lab.write("özel betik.sh", "echo 1\n");
    lab.write("grup.txt", "1\n");
    lab.write("kayıtlı gizli.txt", "1\n");
    mode("betik.sh", 0o755);
    mode("özel betik.sh", 0o700);
    // Committed like this, but Git only knows that it is not executable.
    mode("kayıtlı gizli.txt", 0o600);
    symlink("oku.txt", lab.path("bağ")).unwrap();
    symlink("kaynak", lab.path("klasör bağı")).unwrap();
    lab.commit();
    lab.write("gizli.txt", "PAROLA\n");
    mode("gizli.txt", 0o600);
    mode("grup.txt", 0o640);
    let store = lab.store();
    let before = lab.take(&store);
    let was = files(&lab);
    lab.write("betik.sh", "echo 2\n");
    mode("betik.sh", 0o644);
    lab.write("özel betik.sh", "echo 2\n");
    lab.remove("gizli.txt");
    lab.remove("grup.txt");
    lab.remove("kayıtlı gizli.txt");
    lab.remove("bağ");
    symlink("silinecek.txt", lab.path("bağ")).unwrap();
    lab.remove("klasör bağı");
    lab.write("klasör bağı", "artık dosya\n");
    lab.remove("oku.txt");
    symlink("kaynak", lab.path("oku.txt")).unwrap();
    let after = lab.take(&store);
    prepare(&lab, &store, &before, &after).apply().unwrap();
    assert_eq!(files(&lab), was);
}

#[test]
fn files_changed_since_are_left_alone() {
    let lab = Lab::with_files();
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("oku.txt", "ajan\n");
    lab.write("yeni.txt", "ajan yazdı\n");
    lab.write("başka.txt", "bambaşka bir metin\n");
    lab.remove("silinecek.txt");
    let after = lab.take(&store);
    // The user goes on working before undoing.
    lab.write("oku.txt", "ajan\nkullanıcı\n");
    lab.remove("başka.txt");
    lab.write("silinecek.txt", "geri geldi\n");
    let mut paths = every(&store, &before, &after);
    paths.push("hiç olmadı.txt".into());
    paths.push("yeni.txt".into());
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    let left: Vec<_> = plan.left().iter().map(|l| (&*l.path, l.reason)).collect();
    let since = "Bu turdan sonra değişti";
    assert_eq!(
        left,
        [
            ("hiç olmadı.txt", "Bu turda değişmedi"),
            ("başka.txt", since),
            ("oku.txt", since),
            ("silinecek.txt", since),
        ]
    );
    assert!(
        plan.detail()
            .contains("Dokunulmayacak  ·  oku.txt  ·  Bu turdan sonra değişti")
    );
    assert_eq!(plan.apply().unwrap(), "1 dosya eski haline döndü.");
    assert!(!lab.exists("yeni.txt") && !lab.exists("başka.txt"));
    assert_eq!(lab.read("oku.txt"), "ajan\nkullanıcı\n");
    assert_eq!(lab.read("silinecek.txt"), "geri geldi\n");
    let prepare =
        |paths: &[String]| Restore::prepare(&store, &lab.repo, &before, &after, paths).unwrap_err();
    let none = prepare(&["oku.txt".into()]);
    assert!(
        none.starts_with("Seçtiğin dosyaların hiçbiri geri alınamıyor. Başka dosya seç.\n"),
        "{none}"
    );
    assert_eq!(prepare(&[]), "Geri almak için en az bir dosya seç.");
    // Who lists the reasons itself gets a plan without files, and no text to take apart.
    let one = ["oku.txt".to_owned()];
    let plan = Restore::look(&store, &lab.repo, &before, &after, &one).unwrap();
    assert!(plan.files().is_empty());
    let left: Vec<_> = plan.left().iter().map(|l| (&*l.path, l.reason)).collect();
    assert_eq!(left, [("oku.txt", since)]);
}

/// What the plan says about a file with line endings of both kinds, and the numbers of `run`.
#[test]
fn a_caller_with_words_of_its_own() {
    let lab = Lab::with_files();
    lab.write("karışık.txt", "bir\r\niki\nüç\n");
    lab.git(&["config", "core.autocrlf", "input"]);
    lab.commit();
    let store = lab.store();
    lab.write("karışık.txt", "bir\r\niki buçuk\nüç\n");
    let before = lab.take(&store);
    lab.write("karışık.txt", "ajan\n");
    lab.write("oku.txt", "ajan\n");
    let after = lab.take(&store);
    let plan = prepare(&lab, &store, &before, &after);
    let mixed = plan.files().iter().filter(|f| plan.mixed(f));
    let mixed: Vec<_> = mixed.map(|f| &*f.path).collect();
    assert_eq!(mixed, ["karışık.txt"]);
    assert_eq!(plan.run().unwrap(), (2, None));
}

#[test]
fn a_late_change_stops_everything() {
    let lab = Lab::with_files();
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("oku.txt", "ajan\n");
    lab.write("yeni.txt", "ajan yazdı\n");
    let after = lab.take(&store);
    let plan = prepare(&lab, &store, &before, &after);
    lab.write("yeni.txt", "kullanıcı\n");
    let refused = plan.apply().unwrap_err();
    assert!(refused.starts_with("Dosyalar bu arada değişti. Hiçbirine dokunulmadı."));
    assert_eq!(lab.read("oku.txt"), "ajan\n");
    assert_eq!(lab.read("yeni.txt"), "kullanıcı\n");
}

#[test]
fn a_place_that_is_taken() {
    let lab = Lab::with_files();
    lab.write("veri/a.txt", "içerik bir\n");
    lab.write("ayar", "dosya\n");
    lab.commit();
    let store = lab.store();
    let before = lab.take(&store);
    // Files and folders swap places.
    fs::remove_dir_all(lab.path("veri")).unwrap();
    lab.write("veri", "şimdi dosya\n");
    lab.remove("ayar");
    lab.write("ayar/x.txt", "şimdi klasör\n");
    let after = lab.take(&store);
    let paths = every(&store, &before, &after);
    assert_eq!(paths.len(), 4);
    let single = |name: &str| {
        Restore::prepare(&store, &lab.repo, &before, &after, &[name.into()]).unwrap_err()
    };
    // Only one half of a swap.
    assert!(single("veri/a.txt").contains("Yerinde başka bir dosya var"));
    assert!(single("ayar").contains("Yerinde başka bir dosya var"));
    lab.write("ayar/yeni.log", "kullanıcının dosyası\n");
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    let left: Vec<_> = plan.left().iter().map(|l| &*l.path).collect();
    assert_eq!(left, ["ayar"]);
    lab.remove("ayar/yeni.log");
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    assert!(plan.left().is_empty());
    plan.apply().unwrap();
    assert_eq!(lab.read("veri/a.txt"), "içerik bir\n");
    assert_eq!(lab.read("ayar"), "dosya\n");
}

/// Git compares times by the second and keeps the first one of these two.
#[test]
fn a_file_written_twice_in_one_second() {
    let lab = Lab::with_files();
    let store = lab.store();
    for n in 0..4 {
        let before = lab.take(&store);
        let was = lab.read("oku.txt");
        lab.write("oku.txt", format!("tur {n}\n"));
        lab.git(&["add", "oku.txt"]);
        lab.write("oku.txt", format!("tur {n}\n"));
        let after = lab.take(&store);
        prepare(&lab, &store, &before, &after).apply().unwrap();
        assert_eq!(lab.read("oku.txt"), was);
        lab.write("oku.txt", format!("{n}\n"));
    }
}

#[test]
fn an_empty_folder_is_not_in_the_way() {
    let lab = Lab::with_files();
    let store = lab.store();
    let before = lab.take(&store);
    lab.remove("oku.txt");
    fs::create_dir_all(lab.path("oku.txt/boş/daha boş")).unwrap();
    let after = lab.take(&store);
    let plan = prepare(&lab, &store, &before, &after);
    plan.apply().unwrap();
    assert_eq!(lab.read("oku.txt"), "bir\niki\nüç\n");
}

#[test]
fn an_ignored_file_is_never_replaced() {
    let lab = Lab::with_files();
    lab.write("not.txt", "eski not\n");
    lab.write("klasör/not.txt", "eski ikinci not\n");
    let store = lab.store();
    let before = lab.take(&store);
    lab.remove("not.txt");
    fs::remove_dir_all(lab.path("klasör")).unwrap();
    let after = lab.take(&store);
    let paths = every(&store, &before, &after);
    assert_eq!(paths, ["klasör/not.txt", "not.txt"]);
    // The user puts something there that Git does not see.
    lab.write(".gitignore", "not.txt\nklasör\n");
    lab.write("not.txt", "yok sayılan içerik\n");
    lab.write("klasör", "yok sayılan dosya\n");
    let refused = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap_err();
    assert_eq!(refused.matches("Dokunulmayacak").count(), 2, "{refused}");
    assert_eq!(lab.read("not.txt"), "yok sayılan içerik\n");
}

#[test]
fn a_renamed_folder_leaves_nothing_behind() {
    let lab = Lab::with_files();
    lab.write("kaynak/ekran/düğme/ana.rs", "fn düğme() {}\n");
    lab.write("belge/not.txt", "burada kalır\n");
    lab.commit();
    let store = lab.store();
    let before = lab.take(&store);
    let was = files(&lab);
    // Both are as old as the folders that they were before.
    fs::rename(lab.path("kaynak/ekran"), lab.path("kaynak/arayüz")).unwrap();
    fs::rename(lab.path("kaynak"), lab.path("src")).unwrap();
    fs::rename(lab.path("silinecek.txt"), lab.path("belge/kalan.txt")).unwrap();
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert!(
        changes.iter().all(|f| f.kind == Kind::Renamed),
        "{changes:?}"
    );
    prepare(&lab, &store, &before, &after).apply().unwrap();
    assert_eq!(files(&lab), was);
}

#[test]
fn a_proposal_that_outlives_its_store_does_nothing() {
    let lab = Lab::with_files();
    let store = lab.store();
    let base = lab.root.join("ortak/snapshots");
    let before = lab.take(&store);
    lab.write("oku.txt", "ajan\n");
    let after = lab.take(&store);
    let plan = prepare(&lab, &store, &before, &after);
    // Makes the last look start from nothing, which creates folders.
    store.0.folders.lock().unwrap().clear();
    drop(store);
    let refused = plan.apply().unwrap_err();
    assert!(
        refused.starts_with("Dosyaların şimdiki hali okunamadı. Hiçbirine dokunulmadı. "),
        "{refused}"
    );
    assert_eq!(lab.read("oku.txt"), "ajan\n");
    // Deleted means deleted.
    let left = fs::read_dir(base).unwrap().map(|r| r.unwrap().file_name());
    assert_eq!(left.collect::<Vec<_>>(), ["open.gate"]);
}

#[test]
fn only_folders_of_the_turn_are_removed() {
    let lab = Lab::with_files();
    fs::create_dir_all(lab.path("boş/vardı")).unwrap();
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("boş/vardı/a.txt", "ilk yeni dosya\n");
    lab.write("yeni/b.txt", "ikinci yeni dosya\n");
    lab.write("yeni/kalan/c.txt", "üçüncü\n");
    let after = lab.take(&store);
    let paths = ["boş/vardı/a.txt", "yeni/b.txt"].map(String::from);
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    plan.apply().unwrap();
    assert!(lab.path("boş/vardı").is_dir());
    assert!(lab.path("yeni/kalan/c.txt").is_file() && !lab.exists("yeni/b.txt"));
}

/// A folder without write permission stops the work in the middle.
#[cfg(unix)]
#[test]
fn a_failure_takes_back_what_was_done() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::with_files();
    lab.write("kilitli/z.txt", "1\n");
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("a yeni/a.txt", "oluşan dosya\n");
    lab.write("oku.txt", "ajan\n");
    lab.remove("silinecek.txt");
    lab.write("kilitli/z.txt", "2\n");
    let after = lab.take(&store);
    let was = files(&lab);
    let plan = prepare(&lab, &store, &before, &after);
    let access = |mode| {
        fs::set_permissions(lab.path("kilitli"), fs::Permissions::from_mode(mode)).unwrap();
    };
    access(0o555);
    if fs::write(lab.path("kilitli/deneme"), "").is_ok() {
        // The superuser may write everywhere.
        access(0o755);
        return;
    }
    let failed = plan.apply().unwrap_err();
    access(0o755);
    assert!(
        failed.starts_with("kilitli/z.txt değiştirilemedi. "),
        "{failed}"
    );
    assert!(
        failed.ends_with("Geri alma durdu, bütün dosyalar yerinde. Yeniden dene."),
        "{failed}"
    );
    assert_eq!(files(&lab), was);
}

/// The turn moved them here from an ignored folder and from outside the project. No snapshot has
/// them, so nobody could bring them back.
#[test]
fn files_that_only_moved_here_stay() {
    // Windows does not number files, and with "minimal" the numbers can be wrong. Then nobody
    // knows whether a changed file is still the same one.
    for (check, unsure) in [("default", cfg!(windows)), ("minimal", true)] {
        let lab = Lab::with_files();
        lab.git(&["config", "core.checkStat", check]);
        lab.write(".gitignore", "/çıktı/\n");
        lab.write("çıktı/rapor.md", "tek kopya\n");
        let outside = lab.root.join("ayarlar.txt");
        fs::write(&outside, "tek kopya\n").unwrap();
        let store = lab.store();
        let before = lab.take(&store);
        if before.0.at.knew(&outside).is_none() {
            return;
        }
        fs::rename(lab.path("çıktı/rapor.md"), lab.path("rapor.md")).unwrap();
        fs::rename(&outside, lab.path("oku.txt")).unwrap();
        lab.write("kaynak/ana dosya.rs", "fn main() { ajan(); }\n");
        lab.write("yeni.txt", "ajan\n");
        let after = lab.take(&store);
        let plan = prepare(&lab, &store, &before, &after);
        let reason = "Bu turdan eski, tek kopyası olabilir";
        let left: Vec<_> = plan.left().iter().map(|l| (&*l.path, l.reason)).collect();
        let expected = [("oku.txt", reason), ("rapor.md", reason)];
        assert_eq!(left, expected[usize::from(unsure)..], "{check}");
        plan.apply().unwrap();
        assert!(!lab.exists("yeni.txt"));
        assert_eq!(lab.read("kaynak/ana dosya.rs"), "fn main() {}\n");
        assert_eq!(lab.read("rapor.md"), "tek kopya\n");
        let one = ["rapor.md".to_string()];
        let failed = Restore::prepare(&store, &lab.repo, &before, &after, &one).unwrap_err();
        assert!(failed.contains(reason), "{failed}");
    }
}

/// They are older than the turn as well, but the snapshot has their content or knows the file.
/// And a copy can have the times of its original.
#[test]
fn moved_and_copied_files_go() {
    let lab = Lab::with_files();
    let outside = lab.root.join("kalıp.txt");
    fs::write(&outside, "kalıp\n").unwrap();
    let store = lab.store();
    let before = lab.take(&store);
    let was = files(&lab);
    fs::rename(lab.path("silinecek.txt"), lab.path("taşındı.txt")).unwrap();
    lab.write("silinecek.txt", "yerine başka bir dosya\n");
    fs::rename(lab.path("oku.txt"), lab.path("başka.txt")).unwrap();
    if cfg!(unix) {
        lab.write("başka.txt", "aynı dosya, baştan yazıldı\n");
    }
    fs::copy(&outside, lab.path("kopya.txt")).unwrap();
    lab.write("indirilen.txt", "ağdan\n");
    lab.age("indirilen.txt");
    lab.write("kaynak/ana dosya.rs", "fn main() { ajan(); }\n");
    let after = lab.take(&store);
    let plan = prepare(&lab, &store, &before, &after);
    assert!(plan.left().is_empty(), "{}", plan.detail());
    plan.apply().unwrap();
    assert_eq!(files(&lab), was);
}

/// There is no place for the old content, so the work does not even begin.
#[cfg(unix)]
#[test]
fn a_project_that_may_not_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::with_files();
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("kaynak/ana dosya.rs", "ajan\n");
    let after = lab.take(&store);
    let was = files(&lab);
    let plan = prepare(&lab, &store, &before, &after);
    let access = |mode| fs::set_permissions(&lab.repo, fs::Permissions::from_mode(mode)).unwrap();
    access(0o555);
    let superuser = fs::write(lab.path("deneme"), "").is_ok();
    let result = plan.apply();
    access(0o755);
    if superuser {
        return;
    }
    let failed = result.unwrap_err();
    let expected = "Eski içerik yazılamadı. Hiçbir dosyaya dokunulmadı. ";
    assert!(failed.starts_with(expected), "{failed}");
    assert_eq!(files(&lab), was);
}

#[test]
fn content_that_git_threw_away_is_not_restored() {
    let lab = Lab::with_files();
    lab.write("oku.txt", "yalnız hazırlık alanında\n");
    lab.git(&["add", "oku.txt"]);
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("oku.txt", "ajan\n");
    lab.write("silinecek.txt", "ajan da yazdı\n");
    let after = lab.take(&store);
    // The old version is only in the user's repository, and the agent cleans up there.
    lab.git(&["add", "oku.txt"]);
    lab.git(&["prune", "--expire=now"]);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["M oku.txt +? -?", "M silinecek.txt +? -?"]);
    let patch = |path| store.patch(&before, &after, Some(path));
    assert!(patch("silinecek.txt").unwrap().contains("+ajan da yazdı\n"));
    assert_eq!(
        patch("oku.txt").unwrap_err(),
        "Eski içerik artık Git deposunda yok, fark gösterilemiyor. Başka bir dosya seç."
    );
    let plan = prepare(&lab, &store, &before, &after);
    let left: Vec<_> = plan.left().iter().map(|l| (&*l.path, l.reason)).collect();
    assert_eq!(left, [("oku.txt", "Eski içeriği bilinmiyor")]);
    plan.apply().unwrap();
    assert_eq!(lab.read("silinecek.txt"), "a\nb\n");
    assert_eq!(lab.read("oku.txt"), "ajan\n");
}

#[test]
fn content_that_git_throws_away_after_the_files_were_listed() {
    let lab = Lab::with_files();
    lab.write("oku.txt", "yalnız hazırlık alanında\n");
    lab.git(&["add", "oku.txt"]);
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("oku.txt", "ajan\n");
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["M oku.txt +1 -1"]);
    lab.git(&["add", "oku.txt"]);
    lab.git(&["prune", "--expire=now"]);
    assert_eq!(
        store.patch(&before, &after, None).unwrap_err(),
        "Eski içerik artık Git deposunda yok, fark gösterilemiyor. Başka bir dosya seç."
    );
}

#[test]
fn selective_undo_preserves_independent_edits_and_refuses_conflicts_or_races() {
    let lab = Lab::with_files();
    let store = lab.store();
    lab.write("a", "base\n2\n3\n4\n5\n");
    let before = lab.take(&store);
    lab.write("a", "agent\n2\n3\n4\n5\n");
    let after = lab.take(&store);
    let plan = || Restore::selective(&store, &lab.repo, &before, &after, &["a".into()]).unwrap();
    lab.write("a", "agent\n2\n3\n4\nlater\n");
    let prepared = plan();
    assert_eq!(prepared.merge_preview("a"), Some("L1 · agent → base"));
    lab.write("a", "conflict\n2\n3\n4\nlater\n");
    assert!(prepared.run().is_err());
    assert!(plan().files().is_empty());
    assert_eq!(
        fs::read_to_string(lab.path("a")).unwrap(),
        "conflict\n2\n3\n4\nlater\n"
    );
    lab.write("a", "agent\n2\n3\n4\nlater\n");
    plan().run().unwrap();
    assert_eq!(
        fs::read_to_string(lab.path("a")).unwrap(),
        "base\n2\n3\n4\nlater\n"
    );
    let redo = Restore::selective(&store, &lab.repo, &after, &before, &["a".into()]).unwrap();
    redo.run().unwrap();
    assert_eq!(
        fs::read_to_string(lab.path("a")).unwrap(),
        "agent\n2\n3\n4\nlater\n"
    );
}
