use super::super::fixture::{ODD, Repo, plain};
use super::*;
use std::fs;

fn find<'a>(status: &'a Status, path: &str) -> &'a Change {
    let found = status.changes.iter().find(|c| c.path == path);
    found.unwrap_or_else(|| panic!("{path} is missing in {:?}", status.changes))
}
/// Kind, staged, unstaged, added and removed lines.
fn facts(status: &Status, path: &str) -> (Kind, bool, bool, Option<u32>, Option<u32>) {
    let c = find(status, path);
    (c.kind, c.staged, c.unstaged, c.added, c.removed)
}

#[test]
fn every_kind_of_change_is_compared_with_head() {
    let r = Repo::new();
    let lines = (0..30).map(|n| format!("{n}\n")).collect::<String>();
    for name in [
        "eski ad.txt",
        "silinen.txt",
        "hazır.txt",
        "yarım.txt",
        "iz.txt",
    ] {
        r.write(name, &lines);
    }
    r.commit("dosyalar");
    r.write("a.txt", "bir\niki\nüç\ndört\n");
    r.git(&["mv", "--", "eski ad.txt", ODD]);
    r.write(ODD, &format!("{lines}yeni\n"));
    r.remove("silinen.txt");
    r.write("hazır.txt", &lines.replace("5\n", ""));
    r.git(&["add", "hazır.txt"]);
    // One line staged, another one only in the file. The total is what counts.
    r.write("yarım.txt", &format!("x\n{lines}"));
    r.git(&["add", "yarım.txt"]);
    r.write("yarım.txt", &format!("x\n{lines}y\n"));
    r.write("yeni klasör/ş ı.txt", "bir\niki");
    r.write("eklenen.txt", "bir\n");
    r.git(&["add", "eklenen.txt"]);
    // Leaves the index but stays on disk.
    r.git(&["rm", "-q", "--cached", "iz.txt"]);
    fs::write(r.path("ikili.bin"), b"a\0b\n").unwrap();

    let s = status(&r.dir).unwrap();
    assert_eq!(s.head, Head::Branch("main".into()));
    assert_eq!(s.oid, r.head());
    assert!(!s.truncated && s.operation.is_none());
    assert_eq!(s.changes.len(), 9);
    assert!(s.changes.is_sorted_by_key(|c| c.path.clone()));
    let line = |a, b| (Some(a), Some(b));
    for (path, kind, staged, unstaged, (added, removed)) in [
        ("a.txt", Kind::Modified, false, true, line(1, 0)),
        (ODD, Kind::Renamed, true, true, line(1, 0)),
        ("silinen.txt", Kind::Deleted, false, true, line(0, 30)),
        ("yarım.txt", Kind::Modified, true, true, line(2, 0)),
        (
            "yeni klasör/ş ı.txt",
            Kind::Untracked,
            false,
            true,
            line(2, 0),
        ),
        ("eklenen.txt", Kind::Added, true, false, line(1, 0)),
        ("iz.txt", Kind::Deleted, true, true, line(0, 30)),
        ("ikili.bin", Kind::Untracked, false, true, (None, None)),
    ] {
        assert_eq!(
            facts(&s, path),
            (kind, staged, unstaged, added, removed),
            "{path}"
        );
    }
    assert_eq!(find(&s, ODD).from, "eski ad.txt");
    assert_eq!(find(&s, "a.txt").from, "");
    // The same names as the older list.
    let names = s.changes.iter().map(|c| c.path.clone()).collect::<Vec<_>>();
    let mut old = crate::git::files(&r.dir).unwrap().1;
    old.dedup();
    assert_eq!(names, old);
}

#[test]
fn a_subfolder_shows_the_whole_repository_with_names_from_the_root() {
    let r = Repo::new();
    r.write("alt/b.txt", "bir\n");
    r.write("üst.txt", "x\n");
    let s = status(&r.path("alt")).unwrap();
    assert_eq!(s, status(&r.dir).unwrap());
    assert_eq!(find(&s, "alt/b.txt").removed, Some(2));
    let patch = file_diff(&r.path("alt"), find(&s, "üst.txt")).unwrap();
    assert!(
        patch.contains("+++ b/üst.txt\n@@ -0,0 +1 @@\n+x\n"),
        "{patch}"
    );
    let patch = file_diff(&r.path("alt"), find(&s, "alt/b.txt")).unwrap();
    assert!(patch.contains("+++ b/alt/b.txt") && patch.contains("\n-üç\n"));
}

#[test]
fn a_repository_without_a_commit_works() {
    let r = Repo::empty();
    let s = status(&r.dir).unwrap();
    assert_eq!(s.head, Head::Unborn("main".into()));
    assert!(s.oid.is_empty() && s.changes.is_empty() && s.upstream.is_none());
    r.write(ODD, "bir\niki\n");
    r.write("b.txt", "bir\n");
    r.git(&["add", "b.txt"]);
    r.write("b.txt", "bir\niki\n");
    let s = status(&r.dir).unwrap();
    assert_eq!(
        facts(&s, "b.txt"),
        (Kind::Added, true, true, Some(2), Some(0))
    );
    assert_eq!(
        facts(&s, ODD),
        (Kind::Untracked, false, true, Some(2), Some(0))
    );
    let patch = file_diff(&r.dir, find(&s, "b.txt")).unwrap();
    assert!(patch.contains("new file mode") && patch.contains("+bir\n+iki\n"));
    let patch = file_diff(&r.dir, find(&s, ODD)).unwrap();
    assert!(patch.contains("new file mode") && patch.contains("+bir\n+iki\n"));
}

#[test]
fn head_and_upstream() {
    let r = Repo::new();
    let origin = r.origin();
    let s = status(&r.dir).unwrap();
    assert_eq!((s.ahead, s.upstream, s.default), (1, None, true));
    assert_eq!(s.remote.as_deref(), Some("origin"));
    r.git(&["push", "-q", "-u", "origin", "main"]);
    let other = r.colleague();
    other.write("c.txt", "c\n");
    other.commit("arkadaştan");
    other.git(&["push", "-q"]);
    r.git(&["fetch", "-q"]);
    r.commit("benden 1");
    r.commit("benden 2");
    let s = status(&r.dir).unwrap();
    assert_eq!((s.ahead, s.behind, s.gone), (2, 1, false));
    assert_eq!(s.upstream.as_deref(), Some("origin/main"));

    r.git(&["switch", "-q", "-c", "özellik/ışık"]);
    let s = status(&r.dir).unwrap();
    assert_eq!(s.head, Head::Branch("özellik/ışık".into()));
    assert_eq!((s.ahead, s.behind, s.default), (2, 0, false));
    r.git(&["push", "-q", "-u", "origin", "özellik/ışık"]);
    assert_eq!(status(&r.dir).unwrap().ahead, 0);
    r.git(&["update-ref", "-d", "refs/remotes/origin/özellik/ışık"]);
    let s = status(&r.dir).unwrap();
    assert_eq!(s.upstream.as_deref(), Some("origin/özellik/ışık"));
    assert_eq!((s.gone, s.ahead), (true, 2));

    // The remote's own choice wins over the usual names.
    r.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/özellik/ışık",
    ]);
    assert!(status(&r.dir).unwrap().default);

    r.git(&["switch", "-q", "--detach", "HEAD~1"]);
    let s = status(&r.dir).unwrap();
    assert_eq!(s.head, Head::Detached(short(&r.head()).into()));
    assert!(s.upstream.is_none() && !s.default && s.branch().is_none());
    assert_eq!((s.ahead, s.remote.as_deref()), (0, Some("origin")));

    r.git(&["switch", "-q", "main"]);
    r.git(&[
        "config",
        "branch.main.pushRemote",
        "https://ali:gizli@ornek.test/x",
    ]);
    let s = status(&r.dir).unwrap();
    assert_eq!(s.remote.as_deref(), Some("https://ornek.test/x"));
    drop(origin);
}

#[test]
fn unfinished_operations_and_conflicts() {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "yan"]);
    r.write("a.txt", "yan\niki\nüç\n");
    let yan = r.commit("yan");
    r.git(&["switch", "-q", "main"]);
    r.write("a.txt", "ana\niki\nüç\n");
    let ana = r.commit("ana");
    let now = || status(&r.dir).unwrap().operation;
    assert_eq!(now(), None);

    assert!(r.try_git(&["merge", "yan"]).is_err());
    let s = status(&r.dir).unwrap();
    assert_eq!(s.operation, Some(Operation::Merge));
    let (kind, staged, unstaged, added, _) = facts(&s, "a.txt");
    assert_eq!((kind, staged, unstaged), (Kind::Conflict, false, true));
    assert!(added.unwrap() > 0);
    let patch = file_diff(&r.dir, find(&s, "a.txt")).unwrap();
    assert!(patch.contains("+<<<<<<< HEAD"), "{patch}");
    r.git(&["merge", "--abort"]);

    for (start, stop, expected) in [
        ("cherry-pick", "--abort", Operation::CherryPick),
        ("rebase", "--abort", Operation::Rebase),
    ] {
        assert!(r.try_git(&[start, "yan"]).is_err());
        assert_eq!(now(), Some(expected));
        r.git(&[start, stop]);
        assert_eq!(now(), None);
    }
    r.git(&["cherry-pick", "--allow-empty", "--quit"]);
    assert!(r.try_git(&["revert", "--no-edit", &yan]).is_err());
    assert_eq!(now(), Some(Operation::Revert));
    r.git(&["revert", "--abort"]);
    r.git(&["bisect", "start"]);
    assert_eq!(now(), Some(Operation::Bisect));
    r.git(&["bisect", "reset"]);
    let mail = r.beside("yama");
    let patch = r.git(&["format-patch", "--stdout", "-1", "yan"]);
    fs::write(&mail, patch + "\n").unwrap();
    assert!(r.try_git(&["am", mail.to_str().unwrap()]).is_err());
    assert_eq!(now(), Some(Operation::Am));
    r.git(&["am", "--abort"]);
    assert_eq!((now(), r.head()), (None, ana));
}

#[test]
fn a_long_list_is_shortened_and_keeps_conflicts() {
    let r = Repo::new();
    fs::create_dir(r.path("çok")).unwrap();
    for n in 0..CHANGES + 20 {
        fs::write(r.path(&format!("çok/{n:05}")), "x\n").unwrap();
    }
    let s = status(&r.dir).unwrap();
    assert!(s.truncated);
    assert_eq!(s.changes.len(), CHANGES);
    r.commit("çok");
    for n in 0..CHANGES + 20 {
        fs::remove_file(r.path(&format!("çok/{n:05}"))).unwrap();
    }
    let blob = r.git(&["rev-parse", "HEAD:a.txt"]);
    let input = format!(
        "0 {} 0\tz.txt\n100644 {blob} 1\tz.txt\n100644 {blob} 2\tz.txt\n100644 {blob} 3\tz.txt\n",
        "0".repeat(40)
    );
    let mut git = run::local(&r.dir);
    let done = run::gather(git.args(["update-index", "--index-info"]), input.into());
    assert_eq!(done.unwrap().code, Some(0));
    let s = status(&r.dir).unwrap();
    assert!(s.truncated);
    assert_eq!(s.changes.len(), CHANGES + 1);
    assert_eq!(find(&s, "z.txt").kind, Kind::Conflict);
}

#[test]
fn unusual_changes_have_a_patch_or_a_sentence() {
    let r = Repo::new();
    r.write("yeni.txt", "x\n");
    r.git(&["add", "-N", "yeni.txt"]);
    r.write("a.txt", "değişti\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", "bir\niki\nüç\n");
    r.write("yok.txt", "başka\n");
    r.git(&["add", "yok.txt"]);
    r.remove("yok.txt");
    fs::write(r.path("ikili"), b"\0\x01").unwrap();
    fs::write(r.path("latin5.txt"), b"\xfd\xfe\xf0 \xddstanbul\n").unwrap();
    r.write("-", "tek tire\n");
    let nested = r.path("iç depo");
    fs::create_dir(&nested).unwrap();
    r.git(&["init", "-q", "--template=", nested.to_str().unwrap()]);
    let s = status(&r.dir).unwrap();
    let patch = |name: &str| file_diff(&r.dir, find(&s, name));
    assert_eq!(
        facts(&s, "yeni.txt"),
        (Kind::Added, false, true, Some(1), Some(0))
    );
    assert!(patch("yeni.txt").unwrap().contains("+x\n"));
    assert_eq!(
        facts(&s, "a.txt"),
        (Kind::Modified, true, true, Some(0), Some(0))
    );
    assert_eq!(patch("a.txt").unwrap(), SAME);
    assert_eq!(
        facts(&s, "yok.txt"),
        (Kind::Deleted, true, true, Some(0), Some(0))
    );
    assert_eq!(patch("yok.txt").unwrap(), SAME);
    assert_eq!(patch("ikili").unwrap(), BINARY);
    assert!(patch("latin5.txt").unwrap().contains("stanbul"));
    let dash = patch("-").unwrap();
    assert!(dash.starts_with("diff --git a/- b/-\n"), "{dash}");
    assert!(dash.contains("\n+++ b/-\n") && dash.contains("+tek tire"));
    assert_eq!(facts(&s, "iç depo/").0, Kind::Untracked);
    assert!(patch("iç depo/").unwrap().starts_with("Bu klasör ayrı"));

    // The list may be older than the files.
    r.git(&["rm", "-q", "--cached", "yeni.txt"]);
    assert!(patch("yeni.txt").unwrap().contains("+x\n"));
    r.remove("yeni.txt");
    assert_eq!(patch("yeni.txt").unwrap(), SAME);
    r.remove("ikili");
    assert!(patch("ikili").unwrap_err().contains("listesini yenile"));
    let mut wrong = find(&s, "a.txt").clone();
    for path in [
        "../a.txt",
        "/etc/hosts",
        ".git/config",
        "alt/../../x",
        "",
        "a\0b",
    ] {
        wrong.path = path.into();
        assert!(file_diff(&r.dir, &wrong).is_err(), "{path}");
    }
}

#[test]
fn a_rename_is_judged_by_head_and_the_files() {
    let r = Repo::new();
    let lines = (0..30).map(|n| format!("{n}\n")).collect::<String>();
    r.write("ilk ad.txt", &lines);
    r.write("kopyalanan.txt", &lines.replace('1', "bir"));
    r.commit("dosyalar");
    // Staged under one name, then moved and announced under another.
    r.git(&["mv", "ilk ad.txt", "ara ad.txt"]);
    fs::rename(r.path("ara ad.txt"), r.path("son ad.txt")).unwrap();
    r.git(&["add", "-N", "son ad.txt"]);
    // The same with a file that HEAD does not know.
    r.write("yeni ara.txt", "x\ny\nz\n");
    r.git(&["add", "yeni ara.txt"]);
    fs::rename(r.path("yeni ara.txt"), r.path("yeni son.txt")).unwrap();
    r.git(&["add", "-N", "yeni son.txt"]);
    // Looks like a rename, but the old file is still there.
    fs::copy(r.path("kopyalanan.txt"), r.path("kopya.txt")).unwrap();
    r.git(&["add", "kopya.txt"]);
    r.git(&["rm", "-q", "--cached", "kopyalanan.txt"]);

    let s = status(&r.dir).unwrap();
    let line = |a, b| (Some(a), Some(b));
    for (path, from, kind, staged, unstaged, (added, removed)) in [
        ("ara ad.txt", "", Kind::Deleted, true, true, line(0, 0)),
        ("kopya.txt", "", Kind::Added, true, false, line(30, 0)),
        ("kopyalanan.txt", "", Kind::Deleted, true, true, line(0, 30)),
        (
            "son ad.txt",
            "ilk ad.txt",
            Kind::Renamed,
            true,
            true,
            line(0, 0),
        ),
        ("yeni ara.txt", "", Kind::Deleted, true, true, line(0, 0)),
        ("yeni son.txt", "", Kind::Added, false, true, line(3, 0)),
    ] {
        let expected = (kind, staged, unstaged, added, removed);
        assert_eq!(facts(&s, path), expected, "{path}");
        assert_eq!(find(&s, path).from, from);
    }
    assert_eq!(s.changes.len(), 6);
    let patch = |name: &str| file_diff(&r.dir, find(&s, name)).unwrap();
    assert!(patch("son ad.txt").contains("rename from ilk ad.txt"));
    assert_eq!(patch("ara ad.txt"), SAME);
    assert!(patch("yeni son.txt").contains("+x\n+y\n+z\n"));
}

#[test]
fn a_large_patch_is_an_error_and_not_a_flood() {
    let r = Repo::new();
    let text = format!("{}\n", "ş".repeat(600)).repeat(2500);
    r.write("büyük.txt", &text);
    let s = status(&r.dir).unwrap();
    let change = find(&s, "büyük.txt");
    assert_eq!(change.added, None);
    assert!(file_diff(&r.dir, change).unwrap_err().contains("2 MiB"));
}

#[cfg(unix)]
#[test]
fn links_are_shown_and_never_followed() {
    use std::os::unix::fs::symlink;
    let r = Repo::new();
    let secret = plain(&r).join("gizli.txt");
    fs::write(&secret, "ÇOK GİZLİ\n").unwrap();
    symlink(&secret, r.path("bağ")).unwrap();
    r.remove("a.txt");
    symlink(&secret, r.path("a.txt")).unwrap();
    let s = status(&r.dir).unwrap();
    assert_eq!(
        facts(&s, "bağ"),
        (Kind::Untracked, false, true, Some(1), Some(0))
    );
    assert_eq!(find(&s, "a.txt").kind, Kind::Type);
    for name in ["bağ", "a.txt"] {
        let patch = file_diff(&r.dir, find(&s, name)).unwrap();
        assert!(patch.contains("new file mode 120000"), "{patch}");
        assert!(patch.contains("gizli.txt") && !patch.contains("ÇOK GİZLİ"));
    }
    // Git itself would look into this folder and find a file of this name.
    let outside = secret.parent().unwrap();
    fs::write(outside.join("null"), "ÇOK GİZLİ\n").unwrap();
    symlink(outside, r.path("klasöre")).unwrap();
    let s = status(&r.dir).unwrap();
    let patch = file_diff(&r.dir, find(&s, "klasöre")).unwrap();
    assert!(patch.contains("new file mode 120000") && !patch.contains("ÇOK GİZLİ"));
    // A folder that turned into a link leads out of the repository.
    r.write("klasör/gizli.txt", "x\n");
    let s = status(&r.dir).unwrap();
    fs::remove_dir_all(r.path("klasör")).unwrap();
    symlink(outside, r.path("klasör")).unwrap();
    assert!(file_diff(&r.dir, find(&s, "klasör/gizli.txt")).is_err());
}

#[test]
fn git_target_a_named_branch_diff_excludes_untracked_files() {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "topic"]);
    r.write("a.txt", "committed\n");
    r.commit("change");
    r.write("local.txt", "only on disk\n");
    assert_eq!(crate::git::diff(&r.dir, "--branch local.txt").unwrap(), "");
    assert!(
        crate::git::diff(&r.dir, "--all local.txt")
            .unwrap()
            .contains("+only on disk")
    );
}

#[test]
fn git_target_an_explicit_name_keeps_its_initial_space_during_undo() {
    let r = Repo::new();
    r.write(" a.txt", "first\n");
    r.commit("space");
    r.write(" a.txt", "intended\n");
    r.write("a.txt", "neighbour\n");
    let mut history = crate::git::History::default();
    history
        .execute(&r.dir, "-h 1  a.txt", false, |_, _| Ok(true))
        .unwrap();
    assert_eq!(r.read("a.txt"), "neighbour\n");
    assert_eq!(r.read(" a.txt"), "first\n");
    history.execute(&r.dir, "", true, |_, _| Ok(true)).unwrap();
    assert_eq!(r.read(" a.txt"), "intended\n");
}

#[cfg(unix)]
#[test]
fn git_target_commands_keep_the_exact_file_during_preview_and_undo() {
    use crate::{
        actions::{ResultView, Supervisor},
        chat::Chat,
        connection::Connection,
    };
    let r = Repo::new();
    r.write("file ", "start\n");
    r.write("file", "other\n");
    r.commit("two names");
    r.write("file ", "selected\n");
    r.write("file", "unchanged by undo\n");
    let chat = Chat::at(Connection::Codex, r.dir.clone(), None).unwrap();
    let mut work = Supervisor::default();
    let ResultView::Git(view) = work.command(&chat, "/diff -- file ").unwrap() else {
        panic!("missing diff");
    };
    assert_eq!(view.file, "file ");
    assert!(view.patch.contains("+selected"));
    let ResultView::Confirm(proposal) = work.command(&chat, "/undo -h 1 file ").unwrap() else {
        panic!("missing approval");
    };
    work.execute(&chat, proposal.action).unwrap();
    assert_eq!(r.read("file "), "start\n");
    assert_eq!(r.read("file"), "unchanged by undo\n");
}

#[cfg(unix)]
#[test]
fn git_target_an_explicit_diff_keeps_both_ends_of_the_name() {
    let r = Repo::new();
    r.write(" a.txt ", "original\n");
    r.commit("space");
    r.write(" a.txt ", "staged\n");
    r.write("a.txt", "neighbour\n");
    r.git(&["add", "-A"]);
    r.write(" a.txt ", "new\n");
    r.write("a.txt", "other\n");
    for (scope, line) in [("--", "+new"), ("--all", "+new"), ("--staged", "+staged")] {
        let patch = crate::git::diff(&r.dir, &format!("{scope}  a.txt ")).unwrap();
        assert!(patch.contains(line), "{patch}");
    }
}

#[cfg(unix)]
#[test]
fn git_target_a_root_keeps_spaces_and_does_not_end_at_a_carriage_return() {
    let r = Repo::new();
    let spaced = r.beside("repo ");
    fs::rename(&r.dir, &spaced).unwrap();
    assert!(crate::git::opinion::Snapshot::capture(&spaced, "--all").is_ok());
    let odd = r.beside("repo\r");
    fs::rename(&spaced, &odd).unwrap();
    if let Ok(root) = crate::git::top(&odd) {
        assert_eq!(root, odd);
    }
}

#[cfg(unix)]
#[test]
fn git_target_a_literal_backslash_never_becomes_a_directory_separator() {
    let r = Repo::new();
    r.write("a/b/test", "neighbour\n");
    r.write(r"a\b/test", "original\n");
    r.commit("two paths");
    r.write("a/b/test", "unchanged here\n");
    r.write(r"a\b/test", "undo this\n");
    let mut history = crate::git::History::default();
    history
        .execute(&r.path(r"a\b"), "test", false, |_, _| Ok(true))
        .unwrap();
    assert_eq!(r.read("a/b/test"), "unchanged here\n");
    assert_eq!(r.read(r"a\b/test"), "original\n");
}

#[test]
fn the_older_diff_shows_a_named_untracked_file() {
    let r = Repo::new();
    r.write(ODD, "bir\niki\n");
    r.write("alt/yeni dosya.txt", "x\n");
    r.write("alt/b.txt", "bir\n");
    r.write(".gitignore", "*.log\n");
    r.write("iz.log", "x\n");
    let diff = |dir: &Path, arg: &str| crate::git::diff(dir, arg).unwrap();
    for scope in ["--", "--all"] {
        let patch = diff(&r.dir, &format!("{scope} {ODD}"));
        assert!(
            patch.contains("new file mode") && patch.contains("+bir\n+iki\n"),
            "{patch}"
        );
        let (report, _) = crate::git::inspect_patch(&patch);
        assert!(report.contains("1 dosya"), "{report}");
    }
    // Only the index is asked for, and there is nothing in it.
    assert_eq!(diff(&r.dir, &format!("--staged {ODD}")), "");
    assert_eq!(diff(&r.dir, "iz.log"), "");
    assert_eq!(diff(&r.dir, "yok.txt"), "");
    assert_eq!(diff(&r.dir, "a.txt"), "");
    // A folder is not a file, and without a name nothing changes.
    assert!(!diff(&r.dir, "alt").contains("yeni dosya"));
    assert!(!diff(&r.dir, "").contains("yeni dosya"));
    // Names relative to the folder and names from the list both work.
    for name in ["yeni dosya.txt", "alt/yeni dosya.txt"] {
        let patch = diff(&r.path("alt"), name);
        assert!(patch.contains("+++ b/alt/yeni dosya.txt"), "{name} {patch}");
    }
    assert!(diff(&r.path("alt"), "alt/b.txt").contains("-iki"));
}

#[cfg(unix)]
#[test]
fn a_new_link_looks_the_same_before_and_after_git_add() {
    use std::os::unix::fs::symlink;
    let r = Repo::new();
    let outside = plain(&r);
    fs::write(outside.join("null"), "ÇOK GİZLİ\n").unwrap();
    // Whoever opens this one waits for somebody to write into it.
    let pipe = r.beside("boru");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let links = [
        ("klasöre", &*outside),
        ("bağ \"tırnak\" \\ ters", Path::new("a.txt")),
        ("sekme\tli", &*outside),
        ("-tire", &*outside),
        ("yok", Path::new("iki\nsatır")),
        ("boruya", &*pipe),
    ];
    let started = std::time::Instant::now();
    let patches = links.map(|(name, target)| {
        symlink(target, r.path(name)).unwrap();
        crate::git::diff(&r.dir, &format!("-- {name}")).unwrap()
    });
    assert!(started.elapsed().as_secs() < 20);
    r.git(&["add", "-A"]);
    for ((name, _), patch) in links.iter().zip(patches) {
        let staged = crate::git::diff(&r.dir, &format!("--staged {name}")).unwrap();
        let staged = staged.split_inclusive('\n');
        let staged = staged.filter(|row| !row.starts_with("index "));
        assert_eq!(patch.replace("\\011", "\\t"), staged.collect::<String>());
        assert!(!patch.contains("ÇOK GİZLİ"));
    }
}

#[test]
fn errors_say_what_to_do() {
    let r = Repo::new();
    let error = status(&plain(&r)).unwrap_err();
    assert!(error.contains("git init"), "{error}");
    let error = status(&r.path("yok")).unwrap_err();
    assert!(error.contains("yeniden seç"), "{error}");
    let error = status(&r.path(".git")).unwrap_err();
    assert!(error.contains("çalışma klasörü yok"), "{error}");
}

#[test]
fn settings_of_the_user_do_not_change_the_answer() {
    let r = Repo::new();
    r.git(&["mv", "a.txt", "c.txt"]);
    r.write("yeni.txt", "x\n");
    let before = status(&r.dir).unwrap();
    let patches = |s: &Status| {
        let all = s.changes.iter().map(|c| file_diff(&r.dir, c).unwrap());
        all.collect::<Vec<_>>()
    };
    let expected = patches(&before);
    for (key, value) in [
        ("status.showUntrackedFiles", "no"),
        ("status.renames", "false"),
        ("status.aheadBehind", "false"),
        ("status.relativePaths", "true"),
        ("status.showStash", "true"),
        ("status.branch", "false"),
        ("diff.noprefix", "true"),
        ("diff.mnemonicPrefix", "true"),
        ("diff.renames", "copies"),
        ("diff.external", "yok-boyle-program"),
        ("diff.context", "0"),
        ("diff.submodule", "log"),
        ("color.ui", "always"),
        ("core.quotePath", "true"),
        ("core.pager", "yok-boyle-program"),
    ] {
        r.git(&["config", key, value]);
    }
    let after = status(&r.path("alt")).unwrap();
    assert_eq!(before, after);
    assert_eq!(expected, patches(&after));
}
