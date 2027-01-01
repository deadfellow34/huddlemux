use super::*;
use crate::git::fixture::Repo;

#[cfg(unix)]
#[test]
fn reverting_content_keeps_private_permissions_and_unrelated_mode_changes() {
    use std::os::unix::fs::PermissionsExt;

    let r = Repo::empty();
    r.git(&["config", "core.filemode", "true"]);
    let original = "one\n2\n3\n4\n5\n6\n7\n8\n9\nten\n";
    let path = r.path("private.txt");
    r.write("private.txt", original);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    r.git(&["add", "--", "private.txt"]);
    for (mode, last) in [(0o600, "ten"), (0o700, "TEN"), (0o640, "TEN")] {
        let remaining = original.replace("ten", last);
        r.write("private.txt", &remaining.replace("one", "ONE"));
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        let hunks = list_hunks(&r.dir).unwrap();
        assert_eq!(hunks.len(), if last == "ten" { 1 } else { 2 });
        revert_hunk(&r.dir, &hunks[0].patch).unwrap();
        assert_eq!(r.read("private.txt"), remaining);
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, mode);
        assert_eq!(r.git(&["show", ":private.txt"]), original.trim_end());
    }
}

#[test]
fn literal_paths_survive_listing_transport_and_reversal() {
    let r = Repo::empty();
    let mut names = vec!["-ışık  bir.txt", "folder b/part b/a.txt", "a.txt"];
    if cfg!(unix) {
        names.push("a \"quote\" \\ file.txt");
    }
    for name in &names {
        r.write(name, "old\n");
    }
    r.git(&["add", "-A"]);
    r.git(&["config", "core.quotePath", "true"]);
    for option in ["diff.noprefix", "diff.mnemonicprefix"] {
        r.git(&["config", option, "true"]);
        for name in &names {
            r.write(name, "new\n");
        }
        let hunks = list_hunks(&r.dir).unwrap();
        assert_eq!(hunks.len(), names.len());
        let wire = encode_hunks(&hunks);
        assert_eq!(decode_hunks(&json::parse(wire.as_bytes()).unwrap()), hunks);
        for name in &names {
            let selected = hunks.iter().find(|h| h.file == *name).unwrap();
            revert_hunk(&r.dir, &selected.patch).unwrap();
            assert_eq!(r.read(name), "old\n");
        }
        r.git(&["config", option, "false"]);
    }
}

#[test]
fn a_deleted_quoted_name_uses_the_old_side() {
    let r = Repo::empty();
    let name = "ışık b/old file.txt";
    r.write(name, "old\n");
    r.git(&["add", "-A"]);
    r.remove(name);
    let hunks = list_hunks(&r.dir).unwrap();
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].file, name);
    revert_hunk(&r.dir, &hunks[0].patch).unwrap();
    assert_eq!(r.read(name), "old\n");
}

#[test]
fn a_stale_block_cannot_discard_a_later_edit_in_the_same_file() {
    let r = Repo::empty();
    let original = "one\n2\n3\n4\n5\n6\n7\n8\n9\nten\n";
    r.write("a", original);
    r.git(&["add", "-A"]);
    let first = original.replace("one", "ONE");
    r.write("a", &first);
    let patch = list_hunks(&r.dir).unwrap().remove(0).patch;
    let second = first.replace("ten", "TEN");
    r.write("a", &second);
    assert!(revert_hunk(&r.dir, &patch).is_err());
    assert_eq!(r.read("a"), second);
}
