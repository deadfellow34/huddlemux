//! Upper and lower case and other spellings of one name. Most tests need a file system of a
//! certain kind and do nothing on the others.
use super::*;
use crate::git::snapshot::names::{folded, words};

/// Some case-insensitive filesystems accept a move onto the identical
/// directory entry without updating the stored spelling.
fn respell(lab: &Lab, old: &str, new: &str) {
    let temp = lab.root.join("rename-in-progress");
    fs::rename(lab.path(old), &temp).unwrap();
    fs::rename(temp, lab.path(new)).unwrap();
}

/// Only where the file system ignores case. Git looks for the old name there and finds it.
#[test]
fn a_new_spelling_is_not_a_second_file() {
    for ignore_case in ["true", "false"] {
        let lab = Lab::with_files();
        if !lab.ignores_case() {
            return;
        }
        lab.git(&["config", "core.ignoreCase", ignore_case]);
        let text = "1\n2\n3\n4\n5\n6\n7\n8\n";
        lab.write("Şablon.md", "tek kopya\n");
        lab.write("Çıktı/ğ.txt", text);
        lab.commit();
        let store = lab.store();
        let before = lab.take(&store);
        respell(&lab, "Şablon.md", "şablon.md");
        respell(&lab, "Çıktı", "çıktı");
        lab.write("çıktı/ikinci.txt", "yeni\n");
        // Git sees this change under the old name as well.
        lab.write("çıktı/ğ.txt", format!("{text}9\n"));
        let after = lab.take(&store);
        let changes = store.changes(&before, &after).unwrap();
        let expected = [
            "C çıktı/ikinci.txt +1 -0",
            "R Çıktı/ğ.txt > çıktı/ğ.txt +1 -0",
            "R Şablon.md > şablon.md +0 -0",
        ];
        assert_eq!(show(&changes), expected);
        // It stays the same file in the next turn, also after a commit by somebody else.
        assert_eq!(lab.turn(&store, |lab| lab.commit()), [""; 0]);
        let paths: Vec<_> = changes.into_iter().map(|f| f.path).collect();
        let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
        assert!(plan.left().is_empty(), "{}", plan.detail());
        plan.apply().unwrap();
        let names = ["kaynak", "oku.txt", "silinecek.txt", "Çıktı", "Şablon.md"];
        assert_eq!(lab.names(), names);
        assert_eq!(lab.read("Şablon.md"), "tek kopya\n");
        assert_eq!(lab.read("Çıktı/ğ.txt"), text);
    }
}

/// File systems know more spellings of one name than upper and lower case. "g\u{306}" is a "ğ" in
/// two parts, as Finder writes it. Git on macOS recomposes it, Git on Windows keeps both.
#[test]
fn spellings_that_only_the_disk_knows() {
    for (old, new, expected) in [
        (
            "Straße.txt",
            "Strasse.txt",
            "R Straße.txt > Strasse.txt +0 -0",
        ),
        (
            "strasse.txt",
            "straße.txt",
            "R strasse.txt > straße.txt +0 -0",
        ),
        ("Ğa.txt", "g\u{306}a.txt", "R Ğa.txt > ğa.txt +0 -0"),
        (
            "dag\u{306}/Ş.txt",
            "dag\u{306}/ş.txt",
            if cfg!(target_os = "macos") {
                "R dağ/Ş.txt > dağ/ş.txt +0 -0"
            } else {
                "R dag\u{306}/Ş.txt > dag\u{306}/ş.txt +0 -0"
            },
        ),
        ("dağ.txt", "dag\u{306}.txt", ""),
    ] {
        let lab = Lab::with_files();
        lab.write(old, "tek kopya\n");
        if !lab.exists(new) || !lab.ignores_case() {
            continue;
        }
        lab.commit();
        let store = lab.store();
        let before = lab.take(&store);
        respell(&lab, old, new);
        let after = lab.take(&store);
        let changes = store.changes(&before, &after).unwrap();
        assert_eq!(show(&changes).concat(), expected);
        assert_eq!(lab.turn(&store, |lab| lab.write("oku.txt", "")).len(), 1);
        assert_eq!(lab.turn(&store, |lab| lab.commit()), [""; 0], "{old}");
        let paths: Vec<_> = changes.into_iter().map(|f| f.path).collect();
        if !paths.is_empty() {
            let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
            assert!(plan.left().is_empty(), "{}", plan.detail());
            plan.apply().unwrap();
        }
        assert_eq!(lab.read(old), "tek kopya\n");
        assert_eq!(lab.names().len(), 4, "{:?}", lab.names());
    }
}

/// The index has another spelling than the disk from the start, and Git lists neither.
#[test]
fn an_ignored_spelling_is_still_the_same_file() {
    for (old, new) in [("Ş.txt", "ş.txt"), ("dag\u{306}/Ş.txt", "dag\u{306}/ş.txt")] {
        let lab = Lab::with_files();
        if !lab.ignores_case() {
            return;
        }
        lab.write(old, "tek kopya\n");
        lab.write(".gitignore", "");
        lab.commit();
        fs::rename(lab.path(old), lab.path(new)).unwrap();
        let store = lab.store();
        for rule in ["*\n", ""] {
            let changes = lab.turn(&store, |lab| {
                lab.write(".gitignore", rule);
                // The next snapshot has to start from the user's index again.
                lab.git(&["update-index", "--force-write-index"]);
            });
            assert_eq!(changes.len(), 1, "{changes:?}");
            assert!(changes[0].starts_with("M .gitignore "), "{changes:?}");
        }
    }
}

/// Each snapshot has the file under its own spelling, and Git lists the new one as ignored.
#[test]
fn a_file_written_again_under_another_spelling() {
    let lab = Lab::with_files();
    if !lab.ignores_case() {
        return;
    }
    lab.write("Ğ.txt", "tek kopya\n");
    lab.commit();
    lab.write(".gitignore", "*\n");
    let store = lab.store();
    let before = lab.take(&store);
    lab.remove("Ğ.txt");
    lab.write("ğ.txt", "başka\n");
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    // Without the first row an undo would delete the file and bring nothing back.
    assert_eq!(show(&changes), ["D Ğ.txt +0 -1", "C ğ.txt +1 -0"]);
    let paths: Vec<_> = changes.into_iter().map(|f| f.path).collect();
    let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
    assert!(plan.left().is_empty(), "{}", plan.detail());
    plan.apply().unwrap();
    assert_eq!(lab.read("Ğ.txt"), "tek kopya\n");
    assert!(lab.names().contains(&"Ğ.txt".into()), "{:?}", lab.names());
}

/// A folder in the place of a file makes the lists run twice. The file that Git was told to
/// overlook must not be read under its old name in the second round.
#[test]
fn an_overlooked_file_with_another_spelling() {
    let lab = Lab::with_files();
    if !lab.ignores_case() {
        return;
    }
    lab.write("Ğ.txt", "tek kopya\n");
    lab.commit();
    lab.git(&["update-index", "--assume-unchanged", "Ğ.txt"]);
    fs::rename(lab.path("Ğ.txt"), lab.path("ğ.txt")).unwrap();
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.remove("oku.txt");
        lab.write("oku.txt/yeni.txt", "1\n");
        lab.git(&["update-index", "--force-write-index"]);
    });
    assert_eq!(changes, ["D oku.txt +0 -3", "C oku.txt/yeni.txt +1 -0"]);
}

/// The first snapshot does not have the file, but knows that there is one.
#[test]
fn a_hidden_file_that_appears_under_another_spelling() {
    for (old, new) in [
        ("Ğ.log", "ğ.log"),
        ("Straße.log", "Strasse.log"),
        ("ẞ.log", "SS.log"),
    ] {
        let lab = Lab::with_files();
        lab.write(".gitignore", "*.log\n");
        lab.write(old, "tek kopya\n");
        if !lab.exists(new) {
            continue;
        }
        let store = lab.store();
        let changes = lab.turn(&store, |lab| {
            fs::rename(lab.path(old), lab.path(new)).unwrap();
            lab.write(".gitignore", "");
        });
        assert_eq!(changes, ["M .gitignore +0 -1"], "{old}");
    }
}

/// The project is a subfolder that is called "Alt" in the index and "alt" on disk. Git takes its
/// files neither for tracked nor for new ones there.
#[test]
fn a_project_folder_with_another_spelling() {
    for (old, new) in [("Alt", "alt"), ("Şey", "şey")] {
        let lab = Lab::with_files();
        if !lab.ignores_case() {
            return;
        }
        lab.write(&format!("{old}/iç/x.txt"), "1\n");
        lab.write(&format!("{old}/y.txt"), "1\n");
        lab.commit();
        fs::rename(lab.path(old), lab.path(new)).unwrap();
        let store = lab.store();
        let dir = lab.path(new);
        let before = store.take(&dir).unwrap().unwrap();
        fs::write(dir.join("iç/x.txt"), "2\n").unwrap();
        fs::write(dir.join("yeni.txt"), "2\n").unwrap();
        fs::remove_file(dir.join("y.txt")).unwrap();
        let after = store.take(&dir).unwrap().unwrap();
        let changes = store.changes(&before, &after).unwrap();
        let expected = ["M iç/x.txt +1 -1", "D y.txt +0 -1", "C yeni.txt +1 -0"];
        assert_eq!(show(&changes), expected, "{new}");
        let paths: Vec<_> = changes.into_iter().map(|f| f.path).collect();
        let plan = Restore::prepare(&store, &dir, &before, &after, &paths).unwrap();
        plan.apply().unwrap();
        assert_eq!(fs::read(dir.join("iç/x.txt")).unwrap(), b"1\n");
        assert_eq!(fs::read(dir.join("y.txt")).unwrap(), b"1\n");
        let back = store.take(&dir).unwrap().unwrap();
        assert_eq!(store.changes(&before, &back).unwrap(), []);
    }
}

/// A hard link gives the file a second name in the same folder. It is not the one that is meant.
#[test]
fn a_file_with_two_names_and_another_spelling() {
    for (old, new) in [("A.txt", "a.txt"), ("Ğ.txt", "ğ.txt")] {
        // The order in which a folder lists its files is not known.
        for other in ["b.txt", "z.txt", "0.txt", "ikinci ad.txt"] {
            let lab = Lab::with_files();
            if !lab.ignores_case() {
                return;
            }
            lab.write(old, "tek kopya\n");
            lab.commit();
            fs::rename(lab.path(old), lab.path(new)).unwrap();
            fs::hard_link(lab.path(new), lab.path(other)).unwrap();
            let store = lab.store();
            assert_eq!(lab.turn(&store, |_| {}), [""; 0], "{new} {other}");
            assert_eq!(
                lab.turn(&store, |lab| lab.commit()),
                [""; 0],
                "{new} {other}"
            );
            let changes = lab.turn(&store, |lab| lab.remove(new));
            assert_eq!(changes.len(), 1, "{new} {other} {changes:?}");
        }
    }
}

#[test]
fn a_submodule_with_another_spelling() {
    let lab = repositories::with_submodule();
    if !lab.ignores_case() {
        return;
    }
    let store = lab.store();
    let rename = |lab: &Lab| fs::rename(lab.path("alt modül"), lab.path("alt modÜl")).unwrap();
    assert_eq!(lab.turn(&store, rename), [""; 0]);
}

/// The other way round: a project that was copied from a Mac says that case does not matter.
#[test]
fn a_wrong_case_setting_hides_no_file() {
    let lab = Lab::with_files();
    if lab.ignores_case() {
        return;
    }
    lab.git(&["config", "core.ignoreCase", "true"]);
    lab.write("OKU.txt", "tek kopya\n");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| lab.git(&["rm", "-q", "oku.txt"]));
    // Git lists the other one only now. Undoing "created" would delete it.
    assert_eq!(changes, ["D oku.txt +0 -3"]);
}

#[test]
fn spellings_of_one_letter() {
    for (a, b) in [
        ("Ğ", "ğ"),
        ("Straße", "STRASSE"),
        ("ẞ", "ss"),
        ("οδος", "οδοσ"),
    ] {
        assert_eq!(folded(a), folded(b));
    }
    for (a, b) in [("ı", "i"), ("KIZ", "kız"), ("İ", "i"), ("ğ", "g")] {
        assert_ne!(folded(a), folded(b));
    }
}

#[test]
fn words_that_git_quoted() {
    let text = " 'ğ.txt' 'it'\\''s'\\!'' '-a  b' '' 'c\\d\n'\n";
    assert_eq!(words(text), ["ğ.txt", "it's!", "-a  b", "", "c\\d\n"]);
    assert_eq!(words("\n"), [""; 0]);
}
