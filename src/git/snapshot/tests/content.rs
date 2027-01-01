//! What counts as the content of a file: line endings and filters.
use super::*;

#[test]
fn line_endings_are_not_changes() {
    // Settings of the repository, the user, and a file in the project.
    for (config, attributes) in [("true", ""), ("input", ""), ("false", "* text=auto\n")] {
        let lab = Lab::new();
        lab.git(&["config", "core.autocrlf", "false"]);
        // Written before anybody thought about line endings.
        lab.write("eski.txt", "bir\r\niki\r\nüç\r\n");
        lab.commit();
        lab.git(&["config", "core.autocrlf", config]);
        if !attributes.is_empty() {
            lab.write(".gitattributes", attributes);
        }
        lab.write("oku.txt", "a\r\nb\r\nc\r\n");
        lab.write("düz.txt", "a\nb\n");
        lab.commit();
        let untouched = listing(&lab.path(".git"));
        let store = lab.store();
        assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
        let changes = lab.turn(&store, |lab| {
            lab.write("oku.txt", "a\r\nB\r\nc\r\n");
            lab.write("eski.txt", "bir\r\nIKI\r\nüç\r\n");
            // Only the line endings differ.
            lab.write("düz.txt", "a\r\nb\r\n");
        });
        assert_eq!(changes, ["M eski.txt +1 -1", "M oku.txt +1 -1"], "{config}");
        assert!(listing(&lab.path(".git")) == untouched, "{config}");
    }
}

#[test]
fn restoring_keeps_the_line_endings() {
    let lab = Lab::new();
    lab.git(&["config", "core.autocrlf", "true"]);
    lab.git(&["config", "core.safecrlf", "false"]);
    lab.write("windows.txt", "a\r\nb\r\n");
    lab.write("unix.txt", "a\nb\n");
    lab.write("karışık.txt", "a\r\nb\r\nc\n");
    lab.commit();
    lab.write("yeni windows.txt", "1\r\n2\r\n");
    let store = lab.store();
    let before = lab.take(&store);
    let names = ["windows.txt", "unix.txt", "karışık.txt", "yeni windows.txt"];
    names.iter().for_each(|n| lab.write(n, "ajan\n"));
    let after = lab.take(&store);
    let paths = names.map(String::from);
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    let detail = plan.detail();
    assert_eq!(
        detail.matches("Karışık satır sonları").count(),
        1,
        "{detail}"
    );
    plan.apply().unwrap();
    assert_eq!(lab.read("windows.txt"), "a\r\nb\r\n");
    assert_eq!(lab.read("unix.txt"), "a\nb\n");
    assert_eq!(lab.read("yeni windows.txt"), "1\r\n2\r\n");
    // Git does not know which line was different. Most of them ended in CR LF.
    assert_eq!(lab.read("karışık.txt"), "a\r\nb\r\nc\r\n");
}

/// Git stores both in the same form, but the last one is the user's.
#[test]
fn line_endings_that_changed_after_the_turn_stay() {
    let lab = Lab::new();
    lab.git(&["config", "core.autocrlf", "true"]);
    lab.git(&["config", "core.safecrlf", "false"]);
    lab.write("oku.txt", "a\r\n");
    lab.commit();
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("oku.txt", "b\r\nc\r\n");
    let after = lab.take(&store);
    lab.write("oku.txt", "b\nc\n");
    let paths = ["oku.txt".into()];
    let text = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap_err();
    assert!(text.contains("Bu turdan sonra değişti"), "{text}");
}

/// Git looks closer at files from the same second as its index, so at all files of a fresh clone.
/// When it writes our index it cannot, and it then forgot how large they are.
#[test]
fn files_from_the_second_in_which_the_index_was_written() {
    let lab = Lab::new();
    let stamp = |name: &str, time| {
        let file = fs::File::options().write(true).open(lab.path(name));
        file.unwrap().set_modified(time).unwrap();
    };
    let add = |name: &str| {
        lab.git(&["config", "core.autocrlf", "false"]);
        lab.write(name, format!("{name}\r\niki\r\n"));
        // Match the index time without making a newly created file
        // appear older than the snapshot on filesystems using mtime.
        let time = SystemTime::now();
        stamp(name, time);
        lab.git(&["add", name]);
        lab.git(&["config", "core.autocrlf", "true"]);
        stamp(".git/index", time);
    };
    add("eski.txt");
    // Only for a new file our index has to be written.
    lab.write("yeni.txt", "1\n");
    let store = lab.store();
    let before = lab.take(&store);
    lab.write("eski.txt", "ajan\r\n");
    add("eklenen.txt");
    lab.write("yeni.txt", "2\n");
    let after = lab.take(&store);
    let paths = ["eklenen.txt", "eski.txt"].map(String::from);
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    assert_eq!(plan.left(), []);
    plan.apply().unwrap();
    assert_eq!(lab.read("eski.txt"), "eski.txt\r\niki\r\n");
    assert!(!lab.exists("eklenen.txt"));
}

/// Git still follows rules that are only in its index. They end when the snapshot is written.
#[test]
fn a_rule_file_that_is_gone() {
    let lab = Lab::new();
    lab.git(&["config", "core.safecrlf", "false"]);
    let time = SystemTime::now() - Duration::from_secs(60);
    let stamp = |name: &str| {
        let file = fs::File::options().write(true).open(lab.path(name));
        file.unwrap().set_modified(time).unwrap();
    };
    lab.write(".gitattributes", "*.txt text\n");
    lab.write("oku.txt", "bir\r\niki\r\n");
    stamp("oku.txt");
    lab.commit();
    stamp(".git/index");
    let store = lab.store();
    lab.remove(".gitattributes");
    let before = lab.take(&store);
    lab.write("oku.txt", "bir\r\niki\r\nüç\r\n");
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["M oku.txt +1 -0"]);
    let paths = ["oku.txt".into()];
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    plan.apply().unwrap();
    assert_eq!(lab.read("oku.txt"), "bir\r\niki\r\n");
}

/// Git converts a file or not depending on the version that it already has. A file that was away
/// for a while must be read like before.
#[test]
fn an_old_file_that_comes_back_has_not_changed() {
    let lab = Lab::new();
    lab.git(&["config", "core.autocrlf", "false"]);
    lab.write("eski.txt", "bir\r\niki\r\nüç\r\n");
    lab.write("oku.txt", "1\n");
    lab.commit();
    lab.git(&["config", "core.autocrlf", "true"]);
    let store = lab.store();
    let before = lab.take(&store);
    let old = lab.read("eski.txt");
    lab.remove("eski.txt");
    let after = lab.take(&store);
    let paths = ["eski.txt".into()];
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    plan.apply().unwrap();
    assert_eq!(lab.read("eski.txt"), old);
    let back = lab.take(&store);
    assert_eq!(show(&store.changes(&before, &back).unwrap()), [""; 0]);
    let changes = lab.turn(&store, |lab| {
        lab.write("oku.txt", "2\n");
        lab.git(&["add", "oku.txt"]);
    });
    assert_eq!(changes, ["M oku.txt +1 -1"]);
    // Also if it was missing from the start.
    lab.remove("eski.txt");
    let store = lab.store();
    lab.take(&store);
    lab.write("eski.txt", &old);
    let changes = lab.turn(&store, |lab| {
        lab.write("oku.txt", "3\n");
        lab.git(&["add", "oku.txt"]);
    });
    assert_eq!(changes, ["M oku.txt +1 -1"]);
}

/// Git then stores files in another form that nobody touched.
#[test]
fn new_rules_for_line_endings_change_no_file() {
    let rules = |lab: &Lab| lab.write(".gitattributes", "* text=auto\n");
    let ways: [&dyn Fn(&Lab); 4] = [
        &|lab| {
            rules(lab);
            lab.commit();
        },
        &|lab| {
            rules(lab);
            lab.git(&["add", "--renormalize", "."]);
        },
        &|lab| lab.git(&["config", "core.autocrlf", "true"]),
        &|lab| {
            lab.git(&["config", "core.autocrlf", "input"]);
            lab.git(&["add", "-A"]);
        },
    ];
    for (n, way) in ways.into_iter().enumerate() {
        let lab = Lab::new();
        lab.git(&["config", "core.autocrlf", "false"]);
        lab.write("kayıtlı.txt", "a\r\nb\r\n");
        lab.commit();
        lab.write("yeni.txt", "c\r\nd\r\ne\r\n");
        lab.write("değişen.txt", "f\r\ng\r\n");
        let store = lab.store();
        let mut changes = lab.turn(&store, |lab| {
            lab.write("değişen.txt", "f\r\nğ\r\n");
            way(lab);
        });
        changes.retain(|row| !row.contains(".gitattributes"));
        assert_eq!(changes.len(), 1, "{n} {changes:?}");
        assert!(changes[0].starts_with("M değişen.txt"), "{n} {changes:?}");
    }
}

/// Agents write UTF-8, also over a file that Git expects to be UTF-16.
#[test]
fn encodings_and_keywords_are_kept_byte_for_byte() {
    let lab = Lab::with_files();
    let utf16 = |text: &str| {
        let units = text.encode_utf16().flat_map(u16::to_le_bytes);
        [0xff, 0xfe].into_iter().chain(units).collect::<Vec<u8>>()
    };
    lab.write(
        ".gitattributes",
        "*.rc working-tree-encoding=UTF-16\n*.c ident\n",
    );
    lab.write("bir.rc", utf16("ilk\nşğü\n"));
    lab.write("iki.rc", utf16("ikinci\n"));
    lab.write("ana.c", "// $Id$\nint a;\n");
    lab.commit();
    lab.remove("ana.c");
    lab.git(&["checkout", "-q", "ana.c"]);
    let c = lab.read("ana.c");
    assert!(c.starts_with("// $Id: "), "{c}");
    let untouched = listing(&lab.path(".git"));
    let store = lab.store();
    assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
    let before = lab.take(&store);
    lab.write("bir.rc", utf16("ilk\nşğü\nyeni\n"));
    lab.write("iki.rc", "artık UTF-8\n");
    lab.write("ana.c", c.replace("int a", "int b"));
    lab.write("yeni.rc", "UTF-8\n");
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    let expected = [
        "M ana.c +1 -1",
        "M bir.rc +? -?",
        "M iki.rc +? -?",
        "C yeni.rc +1 -0",
    ];
    assert_eq!(show(&changes), expected);
    let paths: Vec<_> = changes.into_iter().map(|f| f.path).collect();
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    plan.apply().unwrap();
    assert_eq!(fs::read(lab.path("bir.rc")).unwrap(), utf16("ilk\nşğü\n"));
    assert_eq!(fs::read(lab.path("iki.rc")).unwrap(), utf16("ikinci\n"));
    assert_eq!(lab.read("ana.c"), c);
    assert!(!lab.exists("yeni.rc"));
    assert_eq!(listing(&lab.path(".git")), untouched);
}

/// Two filters that leave a trace when they run, and committed files under them. Git stored a
/// pointer for one, as Git LFS does.
fn filtered(lab: &Lab, global: bool) {
    let trace = lab.root.join("filtre çalıştı");
    let run = trace.to_str().unwrap().replace('\\', "/");
    let filter = |name: &str, how: &str| {
        let command = format!("echo x >> '{run}'; cat > /dev/null; echo işaretçi 123");
        format!("[filter \"{name}\"]\n\t{how} = \"{command}\"\n\trequired = true\n")
    };
    lab.write("model.bin", "gerçek içerik\nsatır\n");
    lab.write("veri.dat", "gerçek veri\n");
    lab.write("oku.txt", "1\n");
    lab.age("model.bin");
    lab.age("veri.dat");
    let config = match global {
        true => lab.root.join("global"),
        false => lab.path(".git/config"),
    };
    let old = fs::read_to_string(&config).unwrap();
    fs::write(&config, old + &filter("sahte.lfs", "clean")).unwrap();
    lab.write(
        ".gitattributes",
        "*.bin filter=sahte.lfs\n*.dat filter=süreç\n",
    );
    lab.commit();
    assert!(trace.exists());
    fs::remove_file(trace).unwrap();
    let old = fs::read_to_string(&config).unwrap();
    fs::write(&config, old + &filter("süreç", "process")).unwrap();
}

#[test]
fn filters_never_run_and_real_content_counts() {
    for global in [false, true] {
        let lab = Lab::new();
        filtered(&lab, global);
        let untouched = listing(&lab.path(".git"));
        let store = lab.store();
        assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
        let before = lab.take(&store);
        lab.write("model.bin", "gerçek içerik\nYENİ\n");
        lab.write("veri.dat", "gerçek veri\nek\n");
        lab.write("başka.bin", "yeni dosya\n");
        let after = lab.take(&store);
        let changes = store.changes(&before, &after).unwrap();
        let expected = ["C başka.bin +1 -0", "M model.bin +1 -1", "M veri.dat +1 -0"];
        assert_eq!(show(&changes), expected);
        let patch = store.patch(&before, &after, Some("model.bin")).unwrap();
        assert!(patch.contains("-satır\n+YENİ\n"), "{patch}");
        let paths = ["model.bin", "veri.dat", "başka.bin"].map(String::from);
        let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
        plan.apply().unwrap();
        assert_eq!(lab.read("model.bin"), "gerçek içerik\nsatır\n");
        assert_eq!(lab.read("veri.dat"), "gerçek veri\n");
        assert!(!lab.exists("başka.bin"));
        assert!(!lab.root.join("filtre çalıştı").exists());
        assert_eq!(listing(&lab.path(".git")), untouched);
    }
}

/// What is known about one folder must not be used for another one of the same repository.
#[cfg(unix)]
#[test]
fn a_link_that_points_to_another_folder_later() {
    use std::os::unix::fs::symlink;
    let lab = Lab::new();
    lab.write("kaynak/ana.rs", "fn main() {}\n");
    filtered(&lab, false);
    let store = lab.store();
    let link = lab.root.join("güncel");
    symlink(lab.path("kaynak"), &link).unwrap();
    store.take(&link).unwrap().unwrap();
    fs::remove_file(&link).unwrap();
    symlink(&lab.repo, &link).unwrap();
    let before = store.take(&link).unwrap().unwrap();
    lab.write("model.bin", "gerçek içerik\nYENİ\n");
    let after = store.take(&link).unwrap().unwrap();
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["M model.bin +1 -1"]);
}

#[test]
fn large_files_under_a_filter_are_only_watched() {
    let lab = Lab::new();
    lab.write("başka.bin", "başka içerik\n");
    lab.age("başka.bin");
    filtered(&lab, false);
    let store = lab.store_with(Limits {
        filtered: 0,
        ..CALM
    });
    assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
    let before = lab.take(&store);
    lab.write("model.bin", "gerçek içerik\nsatır\nson\n");
    lab.write("oku.txt", "2\n");
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["M model.bin +? -?", "M oku.txt +1 -1"]);
    // Nobody read the old content. Git only has the pointer, and that is not what was there.
    let unread = "Bu dosya büyük olduğu için içeriği kaydedilmedi, farkı gösterilemiyor. Başka bir dosya seç.";
    for (a, b) in [(&before, &after), (&after, &before)] {
        assert_eq!(store.patch(a, b, Some("model.bin")).unwrap_err(), unread);
        assert!(
            store
                .patch(a, b, Some("oku.txt"))
                .unwrap()
                .contains("@@ -1 +1 @@")
        );
    }
    let paths = ["model.bin", "oku.txt"].map(String::from);
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    assert_eq!(plan.left().len(), 1);
    assert_eq!(plan.left()[0].path, "model.bin");
    plan.apply().unwrap();
    assert_eq!(lab.read("oku.txt"), "1\n");
    assert_eq!(lab.read("model.bin"), "gerçek içerik\nsatır\nson\n");
    // The first change was read, so the next one can be shown.
    let changes = lab.turn(&store, |lab| lab.write("model.bin", "gerçek içerik\n"));
    assert_eq!(changes, ["M model.bin +0 -2"]);
    // For a new name nobody has to know the content.
    let before = lab.take(&store);
    lab.git(&["mv", "başka.bin", "taşındı.bin"]);
    lab.git(&["update-index", "-q", "--refresh"]);
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["R başka.bin > taşındı.bin +? -?"]);
    let patch = store.patch(&before, &after, Some("taşındı.bin")).unwrap();
    assert!(patch.contains("similarity index 100%"), "{patch}");
    // A commit gives a file a new stored form of the same length. The file did not change.
    let stored = |lab: &Lab| {
        lab.run(&lab.repo, &["ls-files", "-s", "taşındı.bin"])
            .stdout
    };
    let old = stored(&lab);
    let changes = lab.turn(&store, |lab| {
        let clean = "filter.sahte.lfs.clean=cat > /dev/null; echo işaretçi 456";
        lab.git(&["update-index", "--force-remove", "taşındı.bin"]);
        lab.git(&["-c", clean, "add", "taşındı.bin"]);
    });
    assert_eq!(changes, [""; 0]);
    assert_ne!(stored(&lab), old);
}

/// In a fresh clone all files are as old as the index. Git then goes by the content, and that
/// never fits without the filter.
#[test]
fn large_files_of_a_fresh_clone_are_only_watched() {
    for folder in ["", "iç/"] {
        let lab = Lab::new();
        for name in ["iç/büyük.bin", "iç/eski.bin", "iç/kalan.bin"] {
            lab.write(name, "gerçek içerik\n");
            lab.age(name);
        }
        lab.write("iç/oku.txt", "1\n");
        filtered(&lab, false);
        let time = lab.path("iç/büyük.bin").metadata().unwrap().modified();
        let index = fs::File::options().write(true).open(lab.path(".git/index"));
        index.unwrap().set_modified(time.unwrap()).unwrap();
        // Reading one of the large files is fine, reading two is too much.
        let store = lab.store_with(Limits {
            filtered: 0,
            bytes: 25,
            ..CALM
        });
        let take = || store.take(&lab.repo.join(folder)).unwrap().unwrap();
        let before = take();
        lab.write("iç/oku.txt", "2\n");
        let after = take();
        let changes = store.changes(&before, &after).unwrap();
        let name = |name: &str| format!("{}{name}", &"iç/"[folder.len()..]);
        assert_eq!(show(&changes), [format!("M {} +1 -1", name("oku.txt"))]);
        lab.write("iç/büyük.bin", "başka içerik\n");
        lab.remove("iç/eski.bin");
        let last = take();
        let changes = store.changes(&after, &last).unwrap();
        let rows = [
            format!("M {} +? -?", name("büyük.bin")),
            format!("D {} +? -?", name("eski.bin")),
        ];
        assert_eq!(show(&changes), rows);
        let paths = [name("büyük.bin"), name("eski.bin")];
        let dir = lab.repo.join(folder);
        let refused = Restore::prepare(&store, &dir, &after, &last, &paths).unwrap_err();
        assert_eq!(refused.matches("Eski içeriği bilinmiyor").count(), 2);
        assert_eq!(show(&store.changes(&last, &take()).unwrap()), [""; 0]);
    }
}

/// Git LFS can be told to leave the pointer in the project, and then Git has the same version
/// before and after. A new time alone means nothing.
#[test]
fn a_pointer_that_takes_the_place_of_the_content() {
    let lab = Lab::new();
    filtered(&lab, false);
    let store = lab.store_with(Limits {
        filtered: 0,
        ..CALM
    });
    let before = lab.take(&store);
    let changes = lab.turn(&store, |lab| {
        lab.write("model.bin", "gerçek içerik\nsatır\n");
        lab.git(&["add", "model.bin"]);
    });
    assert_eq!(changes, [""; 0]);
    lab.write("model.bin", "işaretçi 123\n");
    lab.git(&["add", "model.bin"]);
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["M model.bin +? -?"]);
    let refused = store.patch(&before, &after, Some("model.bin"));
    assert!(refused.unwrap_err().contains("içeriği kaydedilmedi"));
}

/// Two versions of the same size in one second, as old as the index. The time still differs.
#[test]
fn a_large_file_that_changes_within_a_second() {
    let lab = Lab::new();
    filtered(&lab, false);
    let time = SystemTime::now() - Duration::from_secs(60);
    let time = time.duration_since(SystemTime::UNIX_EPOCH).unwrap();
    let stamp = |name: &str, part: u32| {
        let file = fs::File::options().write(true).open(lab.path(name));
        let time = Duration::new(time.as_secs(), part * 1_000_000);
        let time = SystemTime::UNIX_EPOCH + time;
        file.unwrap().set_modified(time).unwrap();
    };
    lab.write("model.bin", "gerçek içerik\n");
    stamp("model.bin", 1);
    lab.git(&["add", "model.bin"]);
    stamp(".git/index", 2);
    let store = lab.store_with(Limits {
        filtered: 0,
        ..CALM
    });
    let changes = lab.turn(&store, |lab| {
        lab.write("model.bin", "GERçek içerik\n");
        stamp("model.bin", 3);
        stamp(".git/index", 4);
    });
    assert_eq!(changes, ["M model.bin +? -?"]);
}
