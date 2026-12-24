use super::super::fixture::{Repo, plain};
use super::*;
use crate::json;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        match from.is_dir() {
            true => copy(&from, &to),
            false => drop(fs::copy(&from, &to).unwrap()),
        }
    }
}
/// A folder with notes in it and a repository at each of these places.
fn folder(repo: &Repo, places: &[&str]) -> PathBuf {
    let dir = plain(repo);
    fs::write(dir.join("not.txt"), "bir\n").unwrap();
    for place in places {
        let place = dir.join(place);
        copy(&repo.dir, &place)
    }
    dir
}
fn paths(found: &[Nested]) -> Vec<&str> {
    found.iter().map(|one| &*one.path).collect()
}
fn act(from: i64, words: &str, files: &[&str]) -> Act {
    Act {
        from,
        to: Some(from + 1),
        ran: true,
        words: words.into(),
        files: files.iter().map(|file| (*file).into()).collect(),
        ..Act::default()
    }
}

#[test]
fn the_repositories_below_a_folder_are_found() {
    let r = Repo::new();
    let dir = folder(
        &r,
        &[
            "Işık projesi",
            "bilgi/kopya",
            ".geçici/araçlar/parça",
            "node_modules/paket",
            "bir/iki/üç/dört/beş",
        ],
    );
    // What a repository has inside belongs to it.
    let inner = dir.join("Işık projesi/dış/parça");
    fs::create_dir_all(inner.join(".git")).unwrap();
    fs::write(inner.join(".git/HEAD"), "ref: refs/heads/x\n").unwrap();
    // This is no repository.
    fs::create_dir_all(dir.join("boş/.git")).unwrap();
    let found = nested(&dir, &[]);
    assert_eq!(
        paths(&found),
        ["Işık projesi", "bilgi/kopya", ".geçici/araçlar/parça"]
    );
    assert!(found.iter().all(|one| one.branch == "main" && one.at > 0));
    assert_eq!(found[1].name(), ("kopya", "bilgi"));
    assert_eq!(found[0].name(), ("Işık projesi", ""));
    for one in &found {
        assert!(place(&dir, &one.path).is_some_and(|dir| dir.join("a.txt").is_file()));
    }
}

#[test]
fn a_further_work_tree_is_one_and_a_loose_head_has_no_branch() {
    let r = Repo::new();
    let dir = folder(&r, &["ana"]);
    let git = |args: &[&str]| {
        let done = super::super::bare(&dir.join("ana")).args(args).output();
        assert!(done.unwrap().status.success(), "{args:?}")
    };
    git(&["worktree", "add", "-q", "-b", "yan/iş", "../yan"]);
    git(&["checkout", "-q", "--detach"]);
    let mut found = nested(&dir, &[]);
    found.sort_by(|a, b| a.path.cmp(&b.path));
    let told: Vec<_> = found.iter().map(|one| (&*one.path, &*one.branch)).collect();
    assert_eq!(told, [("ana", ""), ("yan", "yan/iş")]);
}

#[test]
fn nobody_asks_a_server_that_a_file_names() {
    let r = Repo::new();
    let dir = folder(&r, &[]);
    let trap = dir.join("tuzak");
    fs::create_dir_all(&trap).unwrap();
    for server in [
        r"\\sunucu\pay\git",
        "//sunucu/pay/git",
        r"\??\UNC\sunucu\pay",
    ] {
        fs::write(trap.join(".git"), format!("gitdir: {server}\n")).unwrap();
        assert_eq!(head(&trap), None, "{server}");
    }
    assert!(nested(&dir, &[]).is_empty());
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
    let r = Repo::new();
    let dir = folder(&r, &["ana"]);
    std::os::unix::fs::symlink(&r.dir, dir.join("dışarı")).unwrap();
    std::os::unix::fs::symlink(&dir, dir.join("ana/geri")).unwrap();
    assert_eq!(paths(&nested(&dir, &[])), ["ana"]);
    assert_eq!(place(&dir, "dışarı"), None, "it leads out of the project");
}

#[test]
fn only_a_place_below_the_folder_has_a_name() {
    let r = Repo::new();
    let dir = folder(&r, &["ana"]);
    assert!(place(&dir, "ana").is_some());
    for name in [
        "",
        ".",
        "..",
        "../depo",
        "ana/..",
        "ana/../ana",
        "ana/",
        "/ana",
        "./ana",
        "ana/.git",
        "ana/.GIT",
        "yok",
        "ana//",
        r.dir.to_str().unwrap(),
    ] {
        assert_eq!(place(&dir, name), None, "{name}");
    }
    #[cfg(windows)]
    for name in [
        r"..\depo",
        r"C:\Windows",
        "C:",
        r"\\sunucu\pay",
        r"ana\.git",
    ] {
        assert_eq!(place(&dir, name), None, "{name}");
    }
    // The folder has gone meanwhile.
    fs::remove_dir_all(dir.join("ana")).unwrap();
    assert_eq!(place(&dir, "ana"), None);
}

#[test]
fn where_the_chat_has_worked_comes_first() {
    let r = Repo::new();
    let dir = folder(&r, &["ana", "ana-2", "bilgi/yan"]);
    let whole = |path: &str| dir.join(path).to_string_lossy().into_owned();
    let first = |acts: &[Act]| {
        let found = nested(&dir, acts);
        let own = found.iter().filter(|one| one.own > 0).count();
        (found[0].path.clone(), own)
    };
    // A file by its whole path, and one from the project on.
    let far = whole("bilgi/yan/a.txt");
    assert_eq!(first(&[act(5, "", &[&far])]), ("bilgi/yan".into(), 1));
    let near = act(9, "", &["ana-2/a.txt"]);
    assert_eq!(
        first(&[near.clone(), act(5, "", &[&far])]),
        ("ana-2".into(), 2)
    );
    // The last one counts, also when it was only a command.
    let command = format!("cd \"{}\" && git commit -m x", whole("bilgi/yan"));
    assert_eq!(
        first(&[act(20, &command, &[]), near]),
        ("bilgi/yan".into(), 2)
    );
    assert_eq!(
        first(&[act(1, "git -C ana-2 log", &[])]),
        ("ana-2".into(), 1)
    );
    // A name that only begins like it, or a command that has nothing to do with Git.
    assert_eq!(first(&[act(1, "git -C ana-3 log; cat ana/x", &[])]).1, 0);
    assert_eq!(first(&[act(1, "ls ana-2", &["başka/ana/a.txt"])]).1, 0);
    // One that nobody allowed, one that still waits for a yes, and a file that waits for it.
    let refused = Act {
        ran: false,
        ..act(1, "git -C ana status", &["ana/a.txt"])
    };
    let waits = Act {
        to: None,
        ..refused.clone()
    };
    assert_eq!(first(&[refused, waits]).1, 0);
    // The message of a commit somewhere else names it.
    let other = "cd ../web && git commit -m 'ana: düzelt' && git push origin ana-2";
    assert_eq!(first(&[act(1, other, &[])]).1, 0);
    // A host knows its folder in the long form of Windows.
    #[cfg(windows)]
    {
        let long = dir.canonicalize().unwrap();
        let acts = [act(5, "", &[&far.replace('/', "\\")])];
        assert_eq!(worked("bilgi/yan", &places(&long, &acts)), 6);
    }
}

#[test]
fn a_list_from_another_computer_names_only_places_below() {
    let one = Nested {
        path: "bilgi/\"yan\"".into(),
        branch: "iş".into(),
        at: 7,
        own: 3,
    };
    let read = |text: &str| Nested::read(&json::parse(text.as_bytes()).unwrap());
    assert_eq!(read(&one.write()), Some(one));
    assert_eq!(read(r#"{"branch":"x"}"#), None);
    for path in ["..", "a/../..", "/etc", "a/.git"] {
        let told = format!(r#"{{"path":"{path}","branch":"x"}}"#);
        assert_eq!(read(&told), None, "{path}");
    }
    assert_eq!(read(r#"{"path":"a"}"#).unwrap().path, "a");
}

#[test]
fn a_project_with_a_repository_of_its_own_stands_before_the_others() {
    let r = Repo::new();
    let dir = folder(&r, &["ana"]);
    copy(&r.dir.join(".git"), &dir.join(".git"));
    let found = nested(&dir, &[act(5, "git -C ana log", &[])]);
    assert_eq!(paths(&found), ["", "ana"]);
    assert_eq!((&*found[0].branch, found[0].own), ("main", 0));
    let text = found[0].write();
    let read = Nested::read(&json::parse(text.as_bytes()).unwrap());
    assert_eq!(read.as_ref(), Some(&found[0]));
}
