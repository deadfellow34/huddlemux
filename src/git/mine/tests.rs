use super::super::{fixture::Repo, status::status};
use super::*;

const NOW: i64 = 1_800_000_000;

fn act(from: i64, to: i64, words: &str) -> Act {
    Act {
        from,
        to: Some(to),
        words: words.into(),
        ..Act::default()
    }
}
fn commit(id: &str, at: i64, subject: &str) -> (Entry, i64) {
    let entry = Entry {
        id: format!("{id:0<40}"),
        subject: subject.into(),
        author: "Deneme".into(),
        at,
        merge: false,
        unsent: false,
    };
    (entry, at)
}

#[test]
fn a_commit_belongs_to_the_command_that_names_it() {
    let mine = act(
        NOW,
        NOW + 9,
        "git add -A && git commit -qm \"fix: davet bağlantısı oda kodunu korur\"",
    );
    let commits = [
        commit(
            "aaaaaaa1",
            NOW + 5,
            "fix: davet bağlantısı oda kodunu korur",
        ),
        // Another chat made it while the command ran.
        commit("bbbbbbb2", NOW + 6, "feat: başka sohbetin işi burada"),
        // An older one with the same words.
        commit(
            "ccccccc3",
            NOW - 90,
            "fix: davet bağlantısı oda kodunu korur",
        ),
    ];
    assert_eq!(own(&[mine], &commits), [true, false, false]);
    // The command went on in the background, and only its words tell.
    let later = act(
        NOW,
        NOW,
        "nohup sh -c 'git commit -m \"docs: rapor yazıldı ve bitti\"' &",
    );
    let commits = [
        commit("aaaaaaa1", NOW + 900, "docs: rapor yazıldı ve bitti"),
        commit("bbbbbbb2", NOW + 901, "docs: başka bir şey"),
        commit("ccccccc3", NOW + LATE * 2, "docs: rapor yazıldı ve bitti"),
    ];
    assert_eq!(own(&[later], &commits), [true, false, false]);
}

#[test]
fn a_commit_without_its_words_is_found_by_its_time_or_id() {
    let commits = [
        commit("aaaaaaa1", NOW + 5, "feat: mesajı bir dosyadan gelen iş"),
        commit("bbbbbbb2", NOW + 60, "feat: başka sohbetin işi burada"),
    ];
    let file = act(NOW, NOW + 9, "cd /p && git -C . commit -q -F /tmp/mesaj");
    assert_eq!(own(&[file], &commits), [true, false]);
    // One that only looks has made nothing.
    for words in [
        "git log --oneline",
        "git show aaaaaaa1",
        "grep commit README.md",
        "git status | grep 'x' ; echo a b c d e f g h commit",
    ] {
        assert_eq!(
            own(&[act(NOW, NOW + 9, words)], &commits),
            [false; 2],
            "{words}"
        );
    }
    // A script told the id of what it made, and of an older one.
    let mut script = act(NOW, NOW + 9, "./commit.sh && git log -2 --format=%h");
    script.ids = vec!["aaaaaaa".into(), "bbbbbbb".into()];
    assert_eq!(own(&[script], &commits), [true, false]);
    // One that waited for the commit of another chat saw it, too.
    let mut waits = act(NOW, NOW + 9, "until git log -1 | grep x; do sleep 1; done");
    waits.ids = vec!["aaaaaaa".into()];
    assert_eq!(own(&[waits], &commits), [false; 2]);
    // So long that others may have made it.
    let long = act(NOW, NOW + SHORT * 2, "make && git commit -F mesaj");
    assert_eq!(own(&[long], &commits), [false; 2]);
    // The end was never logged.
    let open = Act {
        to: None,
        ..act(NOW, 0, "git commit -F mesaj")
    };
    assert_eq!(own(&[open], &commits), [true, true]);
}

#[test]
fn all_words_of_a_first_line_have_to_be_there() {
    let subject = "fix(desktop): `Komut` her yerde görünür";
    let commits = [
        commit("aaaaaaa1", NOW + 5, subject),
        commit(
            "bbbbbbb2",
            NOW + 800,
            "fix(desktop): `Dosya` her yerde görünür",
        ),
        commit("ccccccc3", NOW + 900, "Merge branch 'başka'"),
        commit("ddddddd4", NOW + 901, "fix: kısa"),
    ];
    for words in [
        r#"git commit -m "fix(desktop): \`Komut\` her yerde görünür""#,
        "git commit -m 'fix(desktop): `Komut` her yerde görünür'",
    ] {
        let words = format!("{words} && git merge -m \"Merge branch 'iş'\" iş # fix: kısa");
        let made = own(&[act(NOW, NOW + 9, &words)], &commits);
        assert_eq!(made, [true, false, false, false], "{words}");
    }
    // Many letters are enough, for a very long line can have been cut.
    let long = "ş".repeat(90);
    assert_eq!(opening(&long).chars().count(), LONG);
    assert_eq!(opening("kısa"), "kısa");
}

#[test]
fn a_command_that_commits_is_known() {
    for words in [
        "git commit",
        "/usr/bin/git -c a=b commit -m x",
        "(git merge iş)",
    ] {
        assert!(commits_with(words), "{words}");
    }
    for words in ["git\ncommit", "digit commit", "commit", ""] {
        assert!(!commits_with(words), "{words}");
    }
}

#[test]
fn a_chat_is_told_its_commits_and_what_it_left_open() {
    let r = Repo::new();
    let now = crate::time::now();
    r.write("a.txt", "sohbet\n");
    let id = r.commit("feat: sohbetin yaptığı değişiklik");
    // The edit must end after the commit even when Git took more than a second.
    let after_commit = crate::time::now();
    r.write("a.txt", "yine sohbet\n");
    r.write("alt/b.txt", "komutla\n");
    r.write("yeni.txt", "başkası\n");
    let mut wrote = act(after_commit, after_commit + 1, "");
    wrote.files = vec![r.path("a.txt").display().to_string()];
    let acts = [
        act(
            now - 1,
            after_commit + 5,
            "git commit -am 'feat: sohbetin yaptığı değişiklik'",
        ),
        act(
            now - 1,
            after_commit + 5,
            "python3 - <<'E'\nopen('alt/b.txt','w')\nE",
        ),
        wrote.clone(),
    ];
    let seen = |acts: &[Act]| mine(&r.dir, &status(&r.dir).unwrap(), acts).unwrap();
    let told = seen(&acts);
    assert_eq!(told.commits.len(), 1);
    assert_eq!(told.commits[0].id, id);
    assert_eq!(told.files, ["a.txt", "alt/b.txt"]);
    // Another chat has done nothing here, and one before did something else.
    assert_eq!(seen(&[]), Mine::default());
    let old = act(
        now - 9000,
        now - 8990,
        "git commit -am 'a' && touch alt/b.txt a.txt",
    );
    assert_eq!(seen(&[old]), Mine::default());
    // What was removed has no time any more.
    r.remove("alt/b.txt");
    let told = seen(&[act(now - 1, after_commit + 5, "rm alt/b.txt")]);
    assert_eq!(told.files, ["alt/b.txt"]);
    // A commit on another branch counts, and one that was made anew is told once.
    r.git(&["stash", "-q"]);
    r.git(&["switch", "-q", "-c", "eski"]);
    r.git(&["switch", "-q", "main"]);
    r.git(&[
        "commit",
        "-q",
        "--amend",
        "--no-edit",
        "--allow-empty",
        "-n",
    ]);
    assert_eq!(seen(&acts).commits.len(), 1);
}

/// A chat in `folder` whose tool wrote this file just now.
fn wrote(file: &str) -> Act {
    let now = crate::time::now();
    let mut act = act(now, now + 1, "");
    act.files = vec![file.into()];
    act
}

#[test]
fn a_file_is_told_by_its_whole_path() {
    let r = Repo::new();
    for name in ["src/a.rs", "ek/src/a.rs", "a.rs"] {
        r.write(name, "yeni\n");
    }
    let seen = |dir: &Path, file: &str| {
        let acts = [wrote(file)];
        mine(dir, &status(&r.dir).unwrap(), &acts).unwrap().files
    };
    let whole = r.path("ek/src/a.rs").display().to_string();
    assert_eq!(seen(&r.dir, &whole), ["ek/src/a.rs"]);
    assert_eq!(seen(&r.dir, "src/a.rs"), ["src/a.rs"]);
    // Codex names a file from the folder of the chat.
    assert_eq!(seen(&r.path("ek"), "src/a.rs"), ["ek/src/a.rs"]);
    assert_eq!(seen(&r.path("ek"), "./../a.rs"), ["a.rs"]);
    // The same name somewhere else is another file.
    assert_eq!(seen(&r.dir, "/baska/yer/src/a.rs"), [""; 0]);
    assert_eq!(seen(&r.dir, "../src/a.rs"), [""; 0]);
    #[cfg(unix)]
    {
        let link = r.dir.with_extension("link");
        std::os::unix::fs::symlink(&r.dir, &link).unwrap();
        let through = link.join("src/a.rs").display().to_string();
        assert_eq!(seen(&link, &through), ["src/a.rs"]);
        std::fs::remove_file(&link).unwrap();
    }
}

#[test]
fn the_repository_can_lie_below_the_folder_of_the_chat() {
    let r = Repo::new();
    r.write("a.txt", "değişti\n");
    let above = r.dir.parent().unwrap();
    let name = r.dir.file_name().unwrap().to_str().unwrap();
    let mut act = wrote(&format!("{name}/a.txt"));
    let told = |act: &Act| {
        let status = status(&r.dir).unwrap();
        mine(above, &status, std::slice::from_ref(act)).unwrap()
    };
    assert_eq!(told(&act).files, ["a.txt"]);
    act.words = "cd depo && git commit -am 'ikinci değişiklik'".into();
    r.commit("ikinci değişiklik");
    let told = told(&act);
    assert_eq!((told.files.len(), told.commits.len()), (0, 1));
}

#[test]
fn a_file_that_somebody_committed_since_then_is_not_open_any_more() {
    let r = Repo::new();
    r.write("a.txt", "sohbet\n");
    r.write("yeni.txt", "sohbet\n");
    let now = crate::time::now();
    let mut old = act(now - 60, now - 50, "");
    old.files = vec!["a.txt".into(), "yeni.txt".into()];
    r.git(&["add", "a.txt"]);
    r.git(&["commit", "-qm", "elle yapılan commit"]);
    r.write("a.txt", "başka sohbet\n");
    // Another chat has written into the file that was committed.
    let told = mine(&r.dir, &status(&r.dir).unwrap(), &[old]).unwrap();
    assert_eq!(told.files, ["yeni.txt"], "nobody has committed this one");
    assert_eq!(told.commits, []);
}
