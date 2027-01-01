use super::super::super::fixture::Repo;
use super::super::super::status::status;
use super::*;

fn store(r: &Repo) -> Store {
    Store::open(&r.beside("kayıt")).unwrap()
}
fn throw(r: &Repo, store: &Store, paths: &[&str]) -> Result<Discard> {
    let paths = paths.iter().map(ToString::to_string).collect::<Vec<_>>();
    Discard::prepare(store, &r.dir, &paths)
}
fn listed(r: &Repo) -> Vec<String> {
    let changes = status(&r.dir).unwrap().changes;
    changes.into_iter().map(|c| c.path).collect()
}
fn porcelain(r: &Repo) -> String {
    r.git(&["-c", "core.quotePath=false", "status", "--short", "-uall"])
}

#[test]
fn undo_never_treats_an_unrelated_copy_as_the_new_name_of_a_chosen_file() {
    let r = Repo::new();
    let store = store(&r);
    r.write("a.txt", "ordinary edit\n");
    r.write("new.txt", "staged first\n");
    r.git(&["add", "new.txt"]);
    r.write("new.txt", "same content\n");
    let plan = throw(&r, &store, &["a.txt", "new.txt"]).unwrap();
    r.write("copy.txt", "same content\n");
    let (_, pending) = plan.run(&store).unwrap();
    assert!(!r.path("new.txt").exists());
    let (done, left) = pending.bring_back(&store);
    assert!(done.is_ok() && left.is_none(), "{done:?}");
    assert_eq!(r.read("a.txt"), "ordinary edit\n");
    assert_eq!(r.read("copy.txt"), "same content\n");
    assert_eq!(r.read("new.txt"), "same content\n");
    assert_eq!(r.git(&["show", ":new.txt"]), "staged first");
    assert_eq!(r.git(&["ls-files", "--", "copy.txt"]), "");
}

#[cfg(unix)]
#[test]
fn discard_refuses_a_permission_change_while_the_confirmation_is_open() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    let store = store(&r);
    r.write("a.txt", "ordinary edit\n");
    let path = r.path("a.txt");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let plan = throw(&r, &store, &["a.txt"]).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(plan.run(&store).is_err());
    assert_eq!(r.read("a.txt"), "ordinary edit\n");
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn undo_leaves_a_new_permission_change_alone_and_can_be_retried() {
    changed_mode(false);
}

#[cfg(unix)]
#[test]
fn undo_cannot_relearn_a_permission_change_after_a_failed_snapshot() {
    changed_mode(true);
}

#[cfg(unix)]
#[test]
fn a_change_while_recording_checkout_never_becomes_the_undo_baseline() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    let store = store(&r);
    let path = r.path("a.txt");
    let original = r.read("a.txt");
    r.write("a.txt", "ordinary edit\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let plan = throw(&r, &store, &["a.txt"]).unwrap();
    let mut mode = 0;
    let (_, pending) = plan
        .run_with(&store, |store, dir| {
            mode = path.metadata().unwrap().permissions().mode() & 0o777;
            fs::set_permissions(&path, fs::Permissions::from_mode(mode ^ 0o040)).unwrap();
            record(store, dir)
        })
        .unwrap();
    let (done, left) = pending.bring_back(&store);
    assert!(done.is_err());
    assert_eq!(r.read("a.txt"), original);
    assert_eq!(
        path.metadata().unwrap().permissions().mode() & 0o777,
        mode ^ 0o040
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    left.unwrap().bring_back(&store).0.unwrap();
    assert_eq!(r.read("a.txt"), "ordinary edit\n");
}

#[cfg(unix)]
fn changed_mode(missing_after: bool) {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    let store = store(&r);
    let path = r.path("a.txt");
    let original = r.read("a.txt");
    r.write("a.txt", "ordinary edit\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let plan = throw(&r, &store, &["a.txt"]).unwrap();
    let (_, pending) = if missing_after {
        plan.run_with(&store, |_, _| Err("post-checkout snapshot failed".into()))
    } else {
        plan.run(&store)
    }
    .unwrap();
    let mode = path.metadata().unwrap().permissions();
    let changed = if mode.mode() & 0o777 == 0o600 {
        0o640
    } else {
        0o600
    };
    fs::set_permissions(&path, fs::Permissions::from_mode(changed)).unwrap();
    let (done, left) = pending.bring_back(&store);
    assert!(done.is_err(), "{done:?}");
    assert_eq!(
        path.metadata().unwrap().permissions().mode() & 0o777,
        changed
    );
    assert_eq!(r.read("a.txt"), original);
    fs::set_permissions(&path, mode).unwrap();
    left.unwrap().bring_back(&store).0.unwrap();
    assert_eq!(r.read("a.txt"), "ordinary edit\n");
}

#[cfg(unix)]
#[test]
fn discarding_a_read_only_rename_recreates_its_missing_parent() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    let store = store(&r);
    let text = r.read("alt/b.txt");
    r.git(&["mv", "alt/b.txt", "moved.txt"]);
    if r.path("alt").is_dir() {
        fs::remove_dir(r.path("alt")).unwrap();
    }
    fs::set_permissions(r.path("moved.txt"), fs::Permissions::from_mode(0o444)).unwrap();
    let (done, pending) = throw(&r, &store, &["moved.txt"])
        .unwrap()
        .run(&store)
        .unwrap();
    let parent = r.path("alt").metadata().unwrap().permissions();
    assert_eq!(parent.mode() & 0o700, 0o700, "{done:?}");
    assert!(porcelain(&r).is_empty(), "{done:?}");
    assert_eq!(r.read("alt/b.txt"), text);
    assert_eq!(
        r.path("alt/b.txt").metadata().unwrap().permissions().mode() & 0o222,
        0
    );
    pending.bring_back(&store).0.unwrap();
    assert_eq!(r.read("moved.txt"), text);
    assert_eq!(
        r.path("moved.txt").metadata().unwrap().permissions().mode() & 0o777,
        0o444
    );
}

#[test]
fn an_index_failure_after_restoring_a_file_can_be_retried_without_writing_it_again() {
    let r = Repo::new();
    let store = store(&r);
    r.write("a.txt", "only staged\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", "newer on disk\n");
    let (_, mut pending) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    let result = pending.restore(&store, |_, lines| {
        assert!(lines.contains("a.txt"));
        Err("simulated failure".into())
    });
    assert_eq!(result.unwrap_err(), "simulated failure");
    assert_eq!(r.read("a.txt"), "newer on disk\n");
    let file = fs::metadata(r.path("a.txt")).unwrap().modified().unwrap();
    let (done, rest) = pending.bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(r.git(&["show", ":a.txt"]), "only staged");
    assert_eq!(r.read("a.txt"), "newer on disk\n");
    assert_eq!(
        fs::metadata(r.path("a.txt")).unwrap().modified().unwrap(),
        file
    );
}

#[test]
fn a_rename_with_the_target_deleted_never_restores_just_the_unblocked_half() {
    let r = Repo::new();
    let store = store(&r);
    r.git(&["mv", "a.txt", "moved.txt"]);
    r.remove("moved.txt");
    let before = porcelain(&r);
    let (_, pending) = throw(&r, &store, &["moved.txt"])
        .unwrap()
        .run(&store)
        .unwrap();
    let index = r.git(&["ls-files", "--stage"]);
    let source = fs::read(r.path("a.txt")).ok();
    r.write("moved.txt", "later edit\n");
    let (_, rest) = pending.bring_back(&store);
    assert_eq!(index, r.git(&["ls-files", "--stage"]));
    assert_eq!(source, fs::read(r.path("a.txt")).ok());
    assert_eq!(r.read("moved.txt"), "later edit\n");
    r.remove("moved.txt");
    let (done, remaining) = rest.unwrap().bring_back(&store);
    assert!(done.is_ok() && remaining.is_none(), "{done:?}");
    assert_eq!(porcelain(&r), before);
}

#[cfg(unix)]
#[test]
fn restoring_the_owner_execute_bit_preserves_the_other_classes() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    r.git(&["config", "core.filemode", "true"]);
    let path = r.path("a.txt");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    r.commit("script");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o650)).unwrap();
    let store = store(&r);
    let (_, pending) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o707, 0o700);
    assert!(porcelain(&r).is_empty());
    pending.bring_back(&store).0.unwrap();
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o650);
}

#[cfg(unix)]
#[test]
fn a_readable_script_does_not_become_executable_to_every_reader() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    r.git(&["config", "core.filemode", "true"]);
    let store = store(&r);
    let path = r.path("a.txt");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o744)).unwrap();
    r.commit("enable");
    r.write("a.txt", "changed\n");
    let (_, pending) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o744);
    pending.bring_back(&store).0.unwrap();
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o744);
}

#[test]
fn an_intent_to_add_is_never_restored_as_a_staged_empty_file() {
    let r = Repo::new();
    let store = store(&r);
    r.write("next", "on disk only\n");
    r.git(&["add", "-N", "next"]);
    let before = porcelain(&r);
    if let Ok(plan) = throw(&r, &store, &["next"]) {
        let (_, pending) = plan.run(&store).unwrap();
        pending.bring_back(&store).0.unwrap();
    }
    assert_eq!(porcelain(&r), before);
    assert_eq!(r.read("next"), "on disk only\n");
}

#[test]
fn a_partial_restore_keeps_both_sides_of_a_skipped_rename_for_retry() {
    let r = Repo::new();
    let store = store(&r);
    r.git(&["mv", "a.txt", "moved.txt"]);
    r.write("alt/b.txt", "an unrelated change\n");
    let before = porcelain(&r);
    let plan = throw(&r, &store, &["moved.txt", "alt/b.txt"]).unwrap();
    let (_, pending) = plan.run(&store).unwrap();
    r.write(".git/info/exclude", "moved.txt\n");
    r.write("moved.txt", "new file\n");
    let (result, rest) = pending.bring_back(&store);
    assert!(result.is_ok());
    assert_eq!(r.read("alt/b.txt"), "an unrelated change\n");
    assert_eq!(r.read("moved.txt"), "new file\n");
    r.remove("moved.txt");
    let (done, left) = rest.unwrap().bring_back(&store);
    assert!(done.is_ok() && left.is_none(), "{done:?}");
    assert_eq!(porcelain(&r), before);
}

#[test]
fn discarding_a_rename_cannot_unstage_an_unselected_child_of_the_old_name() {
    let r = Repo::new();
    let store = store(&r);
    r.git(&["mv", "a.txt", "moved.txt"]);
    r.write("a.txt/child", "unique staged content\n");
    r.git(&["add", "a.txt/child"]);
    r.remove("a.txt/child");
    fs::remove_dir(r.path("a.txt")).unwrap();
    let before = porcelain(&r);
    if let Ok(plan) = throw(&r, &store, &["moved.txt"]) {
        let _ = plan.run(&store);
    }
    assert_eq!(porcelain(&r), before);
    assert_eq!(r.git(&["show", ":a.txt/child"]), "unique staged content");
}

#[cfg(unix)]
#[test]
fn reverting_and_undoing_a_real_edit_does_not_make_a_private_file_public() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    let store = store(&r);
    let path = r.path("a.txt");
    r.write("a.txt", "edited\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    let (_, pending) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    assert_eq!(mode(), 0o600);
    pending.bring_back(&store).0.unwrap();
    assert_eq!(r.read("a.txt"), "edited\n");
    assert_eq!(mode(), 0o600);
}

#[test]
fn chosen_files_go_back_to_the_last_commit_and_can_be_brought_back() {
    let r = Repo::new();
    for name in ["eski ad.txt", "sil.txt", "kalsın.txt"] {
        r.write(name, &format!("{name}\n1\n2\n3\n4\n"));
    }
    r.commit("dosyalar");
    let store = store(&r);
    // One line is prepared for a commit, another one is not.
    r.write("a.txt", "sıfır\nbir\niki\nüç\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", "sıfır\nbir\niki\nüç\ndört\n");
    r.remove("sil.txt");
    r.git(&["mv", "eski ad.txt", "yeni ad.txt"]);
    // A literal glob in the path, including on Windows where '*' is illegal.
    let pattern = if cfg!(windows) {
        "yeni/alt/[ab].txt"
    } else {
        "yeni/alt/*.txt"
    };
    r.write(pattern, "yıldız\n");
    r.write("yeni/hazır.txt", "hazır\n");
    r.git(&["add", "yeni/hazır.txt"]);
    r.write("kalsın.txt", "buna dokunma\n");
    r.write("yeni.txt", "buna da\n");
    let before = porcelain(&r);
    let chosen = ["a.txt", "sil.txt", "yeni ad.txt", pattern, "yeni/hazır.txt"];
    let plan = throw(&r, &store, &chosen).unwrap();
    let fates: Vec<_> = plan.files().map(|(_, fate)| fate).collect();
    use Fate::*;
    assert_eq!(fates, [Old, Back, Name, Gone, Gone]);
    // Only a look so far.
    assert_eq!(porcelain(&r), before);
    let (done, thrown) = plan.run(&store).unwrap();
    assert_eq!(done.message, "5 dosyadaki değişiklikler atıldı.");
    assert_eq!(listed(&r), ["kalsın.txt", "yeni.txt"]);
    assert_eq!(r.read("a.txt"), "bir\niki\nüç\n");
    assert!(r.path("eski ad.txt").is_file() && r.path("sil.txt").is_file());
    assert!(!r.path("yeni").exists(), "the empty folder went along");
    assert_eq!(r.read("kalsın.txt"), "buna dokunma\n");
    let (back, rest) = thrown.bring_back(&store);
    assert!(rest.is_none(), "{back:?}");
    // What was prepared for a commit is prepared again.
    assert_eq!(porcelain(&r), before);
    assert_eq!(r.git(&["show", ":a.txt"]), "sıfır\nbir\niki\nüç");
    assert_eq!(r.read(pattern), "yıldız\n");
}

#[test]
fn a_file_that_was_changed_again_is_not_written_over() {
    let r = Repo::new();
    let store = store(&r);
    r.write("a.txt", "atılan\n");
    r.write("yeni.txt", "atılan\n");
    let plan = throw(&r, &store, &["a.txt", "yeni.txt"]).unwrap();
    let (_, thrown) = plan.run(&store).unwrap();
    r.write("a.txt", "sonradan yazılan\n");
    let (back, rest) = thrown.bring_back(&store);
    let words = back.unwrap().message;
    assert!(
        words.contains("1 dosya aynı kaldı") && words.contains("a.txt"),
        "{words}"
    );
    assert_eq!(r.read("a.txt"), "sonradan yazılan\n");
    assert_eq!(r.read("yeni.txt"), "atılan\n");
    // Once the way is free, the rest can come as well.
    r.git(&["checkout", "-q", "a.txt"]);
    let (back, rest) = rest.unwrap().bring_back(&store);
    assert!(back.is_ok() && rest.is_none(), "{back:?}");
    assert_eq!(r.read("a.txt"), "atılan\n");
}

#[test]
fn undo_recovers_a_version_that_only_existed_in_the_index() {
    let r = Repo::new();
    let store = store(&r);
    let original = r.read("a.txt");
    r.write("a.txt", "only staged\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", &original);
    let (_, thrown) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    assert!(listed(&r).is_empty());
    let (done, rest) = thrown.bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(r.git(&["show", ":a.txt"]), "only staged");
    assert_eq!(r.read("a.txt"), original);
}

#[test]
fn undo_does_not_depend_on_an_unreachable_staged_blob() {
    let r = Repo::new();
    let store = store(&r);
    r.write("a.txt", "uncommitted stage\n");
    r.git(&["add", "a.txt"]);
    let id = r.git(&["rev-parse", ":a.txt"]);
    r.write("a.txt", "separate edit\n");
    let (_, thrown) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    // Nothing in this temporary repository points at the staged blob now.
    r.git(&["prune", "--expire=now"]);
    assert!(r.try_git(&["cat-file", "-e", &id]).is_err());
    let (done, rest) = thrown.bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(r.git(&["show", ":a.txt"]), "uncommitted stage");
    assert_eq!(r.read("a.txt"), "separate edit\n");
}

#[test]
fn undo_recovers_a_staged_then_deleted_file_alongside_a_worktree_edit() {
    let r = Repo::new();
    let store = store(&r);
    r.write("new.txt", "only staged\n");
    r.git(&["add", "new.txt"]);
    r.remove("new.txt");
    r.write("a.txt", "working copy\n");
    let before = porcelain(&r);
    let plan = throw(&r, &store, &["a.txt", "new.txt"]).unwrap();
    let (_, thrown) = plan.run(&store).unwrap();
    assert!(listed(&r).is_empty());
    let (done, rest) = thrown.bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(porcelain(&r), before);
    assert_eq!(r.git(&["show", ":new.txt"]), "only staged");
    assert!(!r.path("new.txt").exists());
    assert_eq!(r.read("a.txt"), "working copy\n");
}

#[test]
fn discard_refuses_a_new_stage_while_the_confirmation_is_open() {
    let r = Repo::new();
    let store = store(&r);
    r.write("a.txt", "stage one\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", "working copy\n");
    let plan = throw(&r, &store, &["a.txt"]).unwrap();
    // Change only the staged version. Both versions still look like MM.
    r.write("spare.txt", "stage two\n");
    let second = r.git(&["hash-object", "-w", "spare.txt"]);
    r.remove("spare.txt");
    r.git(&["update-index", "--cacheinfo", "100644", &second, "a.txt"]);
    let before = r.state();
    assert_eq!(plan.run(&store).unwrap_err().message, CHANGED);
    assert_eq!(r.state(), before);
    assert_eq!(r.git(&["show", ":a.txt"]), "stage two");
    assert_eq!(r.read("a.txt"), "working copy\n");
}

#[test]
fn undo_keeps_both_versions_when_a_newer_stage_is_in_the_way() {
    let r = Repo::new();
    let store = store(&r);
    let original = r.read("a.txt");
    r.write("a.txt", "original stage\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", "original working copy\n");
    let (_, thrown) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    r.write("a.txt", "newer stage\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", &original);
    let (done, rest) = thrown.bring_back(&store);
    assert!(done.is_err() && rest.is_some(), "{done:?}");
    assert_eq!(r.git(&["show", ":a.txt"]), "newer stage");
    assert_eq!(r.read("a.txt"), original);
    r.git(&["reset", "-q", "HEAD", "--", "a.txt"]);
    let (done, rest) = rest.unwrap().bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(r.git(&["show", ":a.txt"]), "original stage");
    assert_eq!(r.read("a.txt"), "original working copy\n");
}

#[test]
fn undo_leaves_an_untracked_path_that_somebody_has_since_staged_and_removed() {
    let r = Repo::new();
    let store = store(&r);
    r.write("untracked", "original\n");
    let plan = throw(&r, &store, &["untracked"]).unwrap();
    let (_, thrown) = plan.run(&store).unwrap();
    r.write("untracked", "newer\n");
    r.git(&["add", "untracked"]);
    r.remove("untracked");
    let (done, rest) = thrown.bring_back(&store);
    assert!(done.is_err() && rest.is_some(), "{done:?}");
    assert!(!r.path("untracked").exists());
    assert_eq!(r.git(&["show", ":untracked"]), "newer");
    r.git(&["reset", "-q", "HEAD", "--", "untracked"]);
    let (done, rest) = rest.unwrap().bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(r.read("untracked"), "original\n");
    assert_eq!(porcelain(&r), "?? untracked");
}

#[test]
fn undo_cannot_displace_unselected_index_entries_above_or_below_a_name() {
    let r = Repo::new();
    let store = store(&r);
    r.write("above/child", "first\n");
    r.write("below", "second\n");
    r.git(&["add", "above/child", "below"]);
    r.remove("above/child");
    r.remove("below");
    let plan = throw(&r, &store, &["above/child", "below"]).unwrap();
    let (_, thrown) = plan.run(&store).unwrap();
    r.write("above", "new parent\n");
    r.write("below/child", "new child\n");
    r.write("below.txt", "sibling\n");
    r.git(&["add", "above", "below/child", "below.txt"]);
    r.remove("above");
    r.remove("below/child");
    fs::remove_dir(r.path("below")).unwrap();
    let newer = r.git(&["ls-files", "--stage"]);
    let (done, rest) = thrown.bring_back(&store);
    assert_eq!(r.git(&["ls-files", "--stage"]), newer);
    assert!(done.is_err() && rest.is_some(), "{done:?}");
    r.git(&["reset", "-q", "HEAD", "--", "above", "below/child"]);
    let (done, rest) = rest.unwrap().bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(r.git(&["show", ":above/child"]), "first");
    assert_eq!(r.git(&["show", ":below"]), "second");
    assert_eq!(r.git(&["show", ":below.txt"]), "sibling");
}

#[test]
fn undo_restores_the_selected_index_mode_and_leaves_unrelated_stages_alone() {
    let r = Repo::new();
    let store = store(&r);
    r.git(&["update-index", "--chmod=+x", "a.txt"]);
    let mode = r.git(&["ls-files", "--stage", "a.txt"]);
    assert!(mode.starts_with("100755 "), "{mode}");
    let plan = throw(&r, &store, &["a.txt"]).unwrap();
    r.write("alt/b.txt", "during confirmation\n");
    r.git(&["add", "alt/b.txt"]);
    let (_, thrown) = plan.run(&store).unwrap();
    assert!(
        r.git(&["ls-files", "--stage", "a.txt"])
            .starts_with("100644 ")
    );
    assert_eq!(r.git(&["show", ":alt/b.txt"]), "during confirmation");
    r.write("alt/b.txt", "after confirmation\n");
    r.git(&["add", "alt/b.txt"]);
    r.write("alt/b.txt", "another edit\n");
    let (done, rest) = thrown.bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(r.git(&["ls-files", "--stage", "a.txt"]), mode);
    assert_eq!(r.git(&["show", ":alt/b.txt"]), "after confirmation");
    assert_eq!(r.read("alt/b.txt"), "another edit\n");
}

#[cfg(unix)]
#[test]
fn discard_and_undo_leave_private_permissions_on_an_index_only_edit() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    let store = store(&r);
    let original = r.read("a.txt");
    r.write("a.txt", "staged\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", &original);
    let path = r.path("a.txt");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let mode = || path.metadata().unwrap().permissions().mode() & 0o777;
    let (_, thrown) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    assert_eq!(mode(), 0o600);
    let (done, rest) = thrown.bring_back(&store);
    assert!(done.is_ok() && rest.is_none(), "{done:?}");
    assert_eq!(mode(), 0o600);
    assert_eq!(r.git(&["show", ":a.txt"]), "staged");
}

#[test]
fn nothing_is_touched_without_a_copy_or_after_a_change() {
    let r = Repo::new();
    let store = store(&r);
    r.write("a.txt", "bir\n");
    let plan = throw(&r, &store, &["a.txt"]).unwrap();
    r.write("a.txt", "bir ve iki\n");
    assert_eq!(plan.run(&store).unwrap_err().message, CHANGED);
    assert_eq!(r.read("a.txt"), "bir ve iki\n");
    // A file that Git ignores now has no copy.
    r.git(&["rm", "-q", "--cached", "alt/b.txt"]);
    r.write("alt/b.txt", "tek kopya\n");
    r.write(".gitignore", "alt/b.txt\n");
    let why = throw(&r, &store, &["alt/b.txt"]).unwrap_err();
    assert!(why.contains("alt/b.txt geri getirilebilecek"), "{why}");
    assert_eq!(r.read("alt/b.txt"), "tek kopya\n");
    assert!(throw(&r, &store, &["yok.txt"]).is_err() && throw(&r, &store, &[]).is_err());
}

#[test]
fn what_nobody_chose_is_not_deleted_to_make_room() {
    let r = Repo::new();
    let store = store(&r);
    // A folder took the place of a file.
    r.remove("a.txt");
    r.write("a.txt/içinde.txt", "seçilmedi\n");
    let why = throw(&r, &store, &["a.txt"]).unwrap_err();
    assert!(why.contains("a.txt adında artık bir klasör var"), "{why}");
    // A file took the place of a folder.
    r.remove("alt/b.txt");
    fs::remove_dir(r.path("alt")).unwrap();
    r.write("alt", "seçilmedi\n");
    let why = throw(&r, &store, &["alt/b.txt"]).unwrap_err();
    assert!(why.contains("alt klasörünün yerinde"), "{why}");
    // All of them together are no problem.
    let all = ["a.txt", "a.txt/içinde.txt", "alt", "alt/b.txt"];
    let (done, thrown) = throw(&r, &store, &all).unwrap().run(&store).unwrap();
    assert!(listed(&r).is_empty(), "{}", done.message);
    assert_eq!(r.read("alt/b.txt"), "bir\niki\nüç\n");
    let (back, rest) = thrown.bring_back(&store);
    assert!(rest.is_none(), "{back:?}");
    assert_eq!(r.read("alt"), "seçilmedi\n");
    assert_eq!(r.read("a.txt/içinde.txt"), "seçilmedi\n");
}

#[test]
fn before_the_first_commit_new_files_can_go_as_well() {
    let r = Repo::empty();
    let store = store(&r);
    r.write("a.txt", "bir\n");
    r.git(&["add", "a.txt"]);
    let (done, thrown) = throw(&r, &store, &["a.txt"]).unwrap().run(&store).unwrap();
    assert_eq!(done.message, "a.txt silindi.");
    assert!(!r.path("a.txt").exists() && listed(&r).is_empty());
    let (back, _) = thrown.bring_back(&store);
    assert_eq!(back.unwrap().message, "1 dosyadaki değişiklik geri geldi.");
    assert_eq!(porcelain(&r), "A  a.txt");
}
