//! Every kind of repository, and that none of them is touched.
use super::*;

/// Everything that asks Git something, with a staged, a changed and a new file.
fn everything(lab: &Lab, store: &Store) {
    lab.write("oku.txt", "hazırlanan\n");
    lab.git(&["add", "oku.txt"]);
    lab.write("oku.txt", "sonraki\n");
    lab.write("yeni.txt", "x\n");
    let untouched = listing(&lab.path(".git"));
    let before = lab.take(store);
    // The content of a file that the repository already has.
    lab.write("yeni.txt", "bir\niki\nüç\n");
    lab.remove("silinecek.txt");
    let after = lab.take(store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(changes.len(), 2);
    store.patch(&before, &after, None).unwrap();
    let paths: Vec<_> = changes.into_iter().map(|f| f.path).collect();
    let plan = Restore::prepare(store, &lab.repo, &before, &after, &paths).unwrap();
    plan.apply().unwrap();
    assert_eq!(lab.read("yeni.txt"), "x\n");
    assert_eq!(lab.read("silinecek.txt"), "a\nb\n");
    assert_eq!(listing(&lab.path(".git")), untouched);
}

#[test]
fn the_repository_is_only_read() {
    let lab = Lab::with_files();
    // Hooks that would leave a trace, and services that Git starts on its own.
    for hook in ["post-index-change", "pre-commit", "reference-transaction"] {
        let path = lab.path(".git/hooks").join(hook);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "#!/bin/sh\necho ran >> hook-ran\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    lab.git(&["gc", "-q"]);
    lab.git(&["config", "core.fsmonitor", "true"]);
    lab.git(&["config", "core.untrackedCache", "true"]);
    lab.git(&["config", "gc.auto", "1"]);
    everything(&lab, &lab.store());
    assert!(!lab.exists("hook-ran"));
    // The traps do work.
    lab.git(&["-c", "core.hooksPath=.git/hooks", "add", "yeni.txt"]);
    assert!(lab.exists("hook-ran"));
}

#[test]
fn new_and_empty_repositories() {
    let lab = Lab::new();
    let store = lab.store();
    // No index file and no commit.
    assert!(!lab.exists(".git/index"));
    assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
    let changes = lab.turn(&store, |lab| lab.write("ilk.txt", "1\n"));
    assert_eq!(changes, ["C ilk.txt +1 -0"]);
    assert!(!lab.exists(".git/index"));
    lab.commit();
    fs::remove_file(lab.path(".git/index")).unwrap();
    let changes = lab.turn(&store, |lab| lab.remove("ilk.txt"));
    assert_eq!(changes, ["D ilk.txt +0 -1"]);
}

#[test]
fn a_subfolder_sees_only_itself() {
    let lab = Lab::with_files();
    let store = lab.store();
    let dir = lab.path("kaynak");
    let before = store.take(&dir).unwrap().unwrap();
    lab.write("oku.txt", "dışarıda\n");
    lab.write("kaynak/ana dosya.rs", "fn main() { }\n");
    lab.write("kaynak/alt/yeni.rs", "1\n");
    let after = store.take(&dir).unwrap().unwrap();
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(
        show(&changes),
        ["C alt/yeni.rs +1 -0", "M ana dosya.rs +1 -1"]
    );
    let patch = store.patch(&before, &after, Some("alt/yeni.rs")).unwrap();
    assert!(patch.contains("+++ b/alt/yeni.rs\n"));
    let paths = ["ana dosya.rs".into(), "alt/yeni.rs".into()];
    let plan = Restore::prepare(&store, &dir, &before, &after, &paths).unwrap();
    plan.apply().unwrap();
    assert_eq!(lab.read("kaynak/ana dosya.rs"), "fn main() {}\n");
    assert!(!lab.exists("kaynak/alt") && lab.read("oku.txt") == "dışarıda\n");
    // Snapshots of two folders cannot be compared.
    let whole = lab.take(&store);
    assert!(store.changes(&before, &whole).is_err());
}

#[test]
fn linked_worktrees_and_separate_git_folders() {
    let lab = Lab::with_files();
    let tree = lab.root.join("ağaç");
    lab.git(&["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    let apart = lab.root.join("ayrı");
    let git = lab.root.join("ayrı.git");
    lab.init(&apart, &["--separate-git-dir", git.to_str().unwrap()]);
    fs::write(apart.join("oku.txt"), "1\n").unwrap();
    let store = lab.store();
    for dir in [tree, apart] {
        assert!(dir.join(".git").is_file());
        let untouched = (listing(&lab.path(".git")), listing(&git));
        let before = store.take(&dir).unwrap().unwrap();
        fs::write(dir.join("oku.txt"), "2\n").unwrap();
        fs::write(dir.join("yeni.txt"), "tamamen başka\n").unwrap();
        let after = store.take(&dir).unwrap().unwrap();
        let changes = store.changes(&before, &after).unwrap();
        let paths: Vec<_> = changes.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["oku.txt", "yeni.txt"]);
        assert_eq!((listing(&lab.path(".git")), listing(&git)), untouched);
    }
}

/// Nobody ever writes into this pipe.
#[cfg(unix)]
#[test]
fn a_pipe_instead_of_a_rule_file() {
    let lab = Lab::with_files();
    for name in [".git/info/exclude", ".git/info/attributes"] {
        let _ = fs::remove_file(lab.path(name));
        let made = Command::new("mkfifo").arg(lab.path(name)).status();
        assert!(made.unwrap().success());
        let (send, receive) = std::sync::mpsc::channel();
        let (store, repo) = (lab.store(), lab.repo.clone());
        std::thread::spawn(move || send.send(store.take(&repo).map(|s| s.is_some())));
        let taken = receive.recv_timeout(Duration::from_secs(60));
        // Lets the thread go, whatever it did.
        let _ = fs::File::options()
            .read(true)
            .write(true)
            .open(lab.path(name));
        assert_eq!(taken.unwrap(), Ok(true), "{name}");
        lab.remove(name);
    }
}

#[test]
fn split_old_and_new_index_formats() {
    let lab = Lab::with_files();
    for setup in [
        &["--split-index"][..],
        &["--no-split-index", "--index-version", "4"],
        &["--index-version", "3"],
    ] {
        lab.git(&[&["update-index"], setup].concat());
        // Kept in the main file, while the other entries stay in the shared one.
        lab.write("oku.txt", format!("{setup:?}\n"));
        lab.git(&["add", "oku.txt"]);
        let untouched = listing(&lab.path(".git"));
        let store = lab.store();
        assert_eq!(lab.turn(&store, |_| {}), [""; 0], "{setup:?}");
        let changes = lab.turn(&store, |lab| {
            lab.write("oku.txt", "bambaşka\n");
            lab.write("kaynak/ana dosya.rs", "fn main() { }\n");
        });
        let expected = ["M kaynak/ana dosya.rs +1 -1", "M oku.txt +1 -1"];
        assert_eq!(changes, expected, "{setup:?}");
        assert_eq!(listing(&lab.path(".git")), untouched, "{setup:?}");
        lab.write("kaynak/ana dosya.rs", "fn main() {}\n");
    }
}

#[test]
fn a_sparse_checkout() {
    for more in [&[][..], &["--sparse-index"]] {
        let lab = Lab::with_files();
        lab.write("uzak/a.txt", "1\n");
        lab.write("uzak/b.txt", "2\n");
        lab.commit();
        let set = ["sparse-checkout", "set", "--cone"];
        lab.git(&[&set, more, &["kaynak"]].concat());
        assert!(!lab.exists("uzak"));
        let untouched = listing(&lab.path(".git"));
        let store = lab.store();
        assert_eq!(lab.turn(&store, |_| {}), [""; 0], "{more:?}");
        let before = lab.take(&store);
        lab.write("kaynak/ana dosya.rs", "değişti\n");
        // Not checked out, so for the user this is a new file, even with the known content.
        lab.write("uzak/a.txt", "1\n");
        let after = lab.take(&store);
        let changes = store.changes(&before, &after).unwrap();
        let expected = ["M kaynak/ana dosya.rs +1 -1", "C uzak/a.txt +1 -0"];
        assert_eq!(show(&changes), expected, "{more:?}");
        let paths = ["uzak/a.txt".into()];
        let plan = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap();
        plan.apply().unwrap();
        assert!(!lab.exists("uzak"));
        assert_eq!(listing(&lab.path(".git")), untouched, "{more:?}");
    }
}

#[test]
fn a_sha256_repository() {
    let lab = Lab::bare();
    lab.init(&lab.repo, &["--object-format=sha256"]);
    lab.write("oku.txt", "bir\niki\n");
    lab.commit();
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.write("oku.txt", "bir\nüç\n");
        lab.write("yeni.txt", "x\n");
    });
    assert_eq!(changes, ["M oku.txt +1 -1", "C yeni.txt +1 -0"]);
    let changes = lab.turn(&store, |lab| {
        lab.remove("oku.txt");
        lab.remove("yeni.txt");
    });
    assert_eq!(changes, ["D oku.txt +0 -2", "D yeni.txt +0 -1"]);
}

/// A repository with a submodule named "alt modül".
pub(super) fn with_submodule() -> Lab {
    let lab = Lab::with_files();
    let module = lab.root.join("modül");
    lab.init(&module, &[]);
    fs::write(module.join("m.txt"), "1\n").unwrap();
    lab.git_in(&module, &["add", "-A"]);
    lab.git_in(&module, &["commit", "-q", "-m", "bir"]);
    let from = module.to_str().unwrap();
    let add = crate::git::fixture::ADD_MODULE;
    lab.git(&[&add[..], &["--", from, "alt modül"]].concat());
    lab.commit();
    lab
}

#[test]
fn other_repositories_inside_this_one() {
    let lab = with_submodule();
    // One of them has no commit yet, which makes `git add -A` fail.
    lab.init(&lab.path("iç/boş"), &[]);
    lab.init(&lab.path("iç/dolu"), &[]);
    lab.write("iç/dolu/d.txt", "1\n");
    lab.write("iç/boş/b.txt", "1\n");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.write("iç/dolu/d.txt", "2\n");
        lab.write("iç/boş/yeni.txt", "2\n");
        lab.write("alt modül/m.txt", "yalnız içeride\n");
        lab.write("iç/yeni.txt", "2\n");
    });
    assert_eq!(changes, ["C iç/yeni.txt +1 -0"]);
}

#[test]
fn a_submodule_counts_by_its_commit() {
    let lab = with_submodule();
    let store = lab.store();
    let before = lab.take(&store);
    let sub = lab.path("alt modül");
    // Inside it everything works as in any other repository.
    let inside = store.take(&sub).unwrap().unwrap();
    lab.write("alt modül/m.txt", "2\n");
    let changes = store.changes(&inside, &store.take(&sub).unwrap().unwrap());
    assert_eq!(show(&changes.unwrap()), ["M m.txt +1 -1"]);
    let who = ["-c", "user.name=T", "-c", "user.email=t@example.invalid"];
    lab.git_in(&sub, &[&who[..], &["commit", "-qam", "iki"]].concat());
    let after = lab.take(&store);
    let changes = store.changes(&before, &after).unwrap();
    assert_eq!(show(&changes), ["M alt modül +? -?"]);
    let patch = store.patch(&before, &after, None).unwrap();
    assert!(patch.contains("+Subproject commit "));
    let paths = ["alt modül".into()];
    let refused = Restore::prepare(&store, &lab.repo, &before, &after, &paths).unwrap_err();
    assert!(refused.contains("alt modül  ·  Alt modül"), "{refused}");
}

#[test]
fn a_submodule_that_becomes_normal_files_keeps_them() {
    let lab = with_submodule();
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        fs::remove_file(lab.path("alt modül/.git")).unwrap();
        lab.git(&["rm", "-q", "--cached", "alt modül"]);
        lab.write("başka.txt", "1\n");
    });
    // Its files were there before. Undoing "created" would delete them.
    assert_eq!(changes, ["D alt modül +? -?", "C başka.txt +1 -0"]);
}

/// Git does not list an ignored folder if its index has a file of the same name.
#[test]
fn an_ignored_folder_in_the_place_of_a_tracked_file() {
    let lab = Lab::with_files();
    lab.remove("oku.txt");
    lab.write("oku.txt/eski.txt", "eski\n");
    for (rule, other) in [("oku.txt\n", ""), ("", "oku.txt\n")] {
        lab.write(".gitignore", rule);
        let store = lab.store();
        let changes = lab.turn(&store, |lab| lab.write(".gitignore", other));
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert!(changes[0].starts_with("M .gitignore "), "{changes:?}");
    }
}

/// The same with another repository. Git takes one that has a commit for a new submodule.
#[test]
fn a_repository_in_the_place_of_a_tracked_file() {
    for commit in [false, true] {
        let lab = Lab::with_files();
        lab.remove("oku.txt");
        lab.init(&lab.path("oku.txt"), &[]);
        lab.write("oku.txt/eski.txt", "eski\n");
        if commit {
            lab.git_in(
                &lab.path("oku.txt"),
                &["commit", "-q", "--allow-empty", "-m", "bir"],
            );
        }
        let store = lab.store();
        let gone = |lab: &Lab| {
            fs::remove_dir_all(lab.path("oku.txt/.git")).unwrap();
            lab.write("oku.txt/yeni.txt", "yeni\n");
        };
        assert_eq!(lab.turn(&store, gone), [""; 0], "commit: {commit}");
        let changes = lab.turn(&store, |lab| lab.write("oku.txt/eski.txt", "1\n2\n"));
        assert_eq!(changes, ["M oku.txt/eski.txt +2 -1"], "commit: {commit}");
    }
}

#[test]
fn a_folder_that_becomes_a_repository_keeps_its_files() {
    let lab = Lab::with_files();
    lab.write("deney/a.txt", "1\n");
    let store = lab.store();
    let into = lab.turn(&store, |lab| {
        lab.init(&lab.path("deney"), &[]);
        // Makes the next snapshot start from the user's index again.
        lab.git(&["add", "oku.txt"]);
        lab.git(&["update-index", "--force-write-index"]);
    });
    assert_eq!(into, [""; 0]);
    let out = lab.turn(&store, |lab| {
        fs::remove_dir_all(lab.path("deney/.git")).unwrap();
    });
    assert_eq!(out, [""; 0]);
}

#[test]
fn an_unfinished_merge() {
    let lab = Lab::with_files();
    lab.git(&["checkout", "-q", "-b", "yan"]);
    lab.write("oku.txt", "yan\n");
    lab.remove("silinecek.txt");
    lab.commit();
    lab.git(&["checkout", "-q", "-"]);
    lab.write("oku.txt", "ana\n");
    lab.write("silinecek.txt", "değişen\n");
    lab.commit();
    lab.run(&lab.repo, &["merge", "-q", "yan"]);
    assert!(lab.read("oku.txt").contains("<<<<<<<"));
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.write("oku.txt", "çözüldü\n");
        lab.remove("silinecek.txt");
    });
    assert_eq!(changes, ["M oku.txt +1 -5", "D silinecek.txt +0 -1"]);
}

#[test]
fn files_that_are_only_announced() {
    let lab = Lab::with_files();
    lab.write("duyuru.txt", "1\n");
    lab.write("boş söz.txt", "2\n");
    lab.git(&["add", "-N", "duyuru.txt", "boş söz.txt"]);
    lab.remove("boş söz.txt");
    let store = lab.store();
    assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
    let changes = lab.turn(&store, |lab| {
        lab.write("duyuru.txt", "1\n2\n");
        lab.write("yeni.txt", "3\n");
        lab.git(&["add", "-N", "yeni.txt"]);
    });
    assert_eq!(changes, ["M duyuru.txt +1 -0", "C yeni.txt +1 -0"]);
}

#[test]
fn files_that_git_was_told_to_overlook() {
    let lab = Lab::with_files();
    lab.write("yerel.ini", "a=1\n");
    lab.write("gizli.ini", "b=1\n");
    lab.commit();
    lab.git(&["update-index", "--assume-unchanged", "yerel.ini"]);
    lab.git(&["update-index", "--skip-worktree", "gizli.ini"]);
    lab.write("yerel.ini", "a=2\n");
    lab.write("gizli.ini", "b=2\n");
    let store = lab.store();
    assert_eq!(lab.turn(&store, |_| {}), [""; 0]);
    let changes = lab.turn(&store, |lab| {
        lab.write("yerel.ini", "a=3\n");
        lab.write("gizli.ini", "b=3\n");
    });
    assert_eq!(changes, ["M gizli.ini +1 -1", "M yerel.ini +1 -1"]);
    // Also when the first change ever happens in the turn.
    lab.write("yerel.ini", "a=1\n");
    lab.write("gizli.ini", "b=1\n");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| {
        lab.write("yerel.ini", "a=4\n");
        lab.remove("gizli.ini");
    });
    assert_eq!(changes, ["D gizli.ini +0 -1", "M yerel.ini +1 -1"]);
}

/// With both marks Git trusts what it once knew as soon as such a file comes into being.
#[test]
fn an_overlooked_file_that_comes_back() {
    let lab = Lab::with_files();
    for mark in ["--assume-unchanged", "--skip-worktree"] {
        lab.git(&["update-index", mark, "oku.txt"]);
    }
    lab.remove("oku.txt");
    let store = lab.store();
    let changes = lab.turn(&store, |lab| lab.write("oku.txt", "geri geldi\n"));
    assert_eq!(changes, ["C oku.txt +1 -0"]);
    let changes = lab.turn(&store, |lab| lab.write("oku.txt", "1\n2\n"));
    assert_eq!(changes, ["M oku.txt +2 -1"]);
}
