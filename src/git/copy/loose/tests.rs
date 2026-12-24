use super::super::super::fixture::{Repo, same};
use super::super::{Copy, Look, look, make, start};
use super::*;

fn copy(r: &Repo) -> Copy {
    let on = AtomicBool::new(false);
    let mut made = make(&r.dir, "iş", false, &[], &on).unwrap();
    made.bring_work(&on);
    made
}
fn seen(r: &Repo) -> Look {
    look(&r.dir, "Süre sınırı").unwrap()
}

#[test]
fn the_card_knows_the_branch_the_folder_and_the_files() {
    let r = Repo::new();
    let found = seen(&r);
    assert_eq!(
        (&*found.branch, found.here.as_deref()),
        ("sure-siniri", Some("main"))
    );
    assert_eq!(found.loose, Ok(Loose::default()));
    let made = make(&r.dir, "Süre sınırı", false, &[], &AtomicBool::new(false)).unwrap();
    assert!(same(&found.dir, &made.dir) && made.branch == found.branch);
    // Nothing was made for the look, and the next one has another name.
    assert_eq!(seen(&r).branch, "sure-siniri-2");
}
#[test]
fn work_without_a_commit_comes_along_and_stays() {
    let r = Repo::new();
    r.write("klasör/eski.txt", "eski\n");
    r.write("dosya", "bir dosyaydı\n");
    r.write("gider.txt", "gider\n");
    r.commit("dosyalar");
    r.write("a.txt", "değişti\n");
    r.write("hazır.txt", "eklendi\n");
    r.git(&["add", "hazır.txt"]);
    r.write("yeni/iç/dosya.txt", "yeni\n");
    r.remove("klasör/eski.txt");
    r.remove("dosya");
    r.write("dosya/içinde.txt", "artık klasör\n");
    // Out of Git, but still on disk.
    r.git(&["rm", "-q", "--cached", "gider.txt"]);
    let before = r.git(&["status", "--porcelain"]);
    assert_eq!(seen(&r).loose.unwrap().files, 7);
    let made = copy(&r);
    assert_eq!(made.trouble, "");
    let read = |name: &str| fs::read_to_string(made.dir.join(name)).ok();
    for (name, text) in [
        ("a.txt", "değişti\n"),
        ("hazır.txt", "eklendi\n"),
        ("yeni/iç/dosya.txt", "yeni\n"),
        ("dosya/içinde.txt", "artık klasör\n"),
        ("gider.txt", "gider\n"),
    ] {
        assert_eq!(read(name).as_deref(), Some(text), "{name}");
        assert_eq!(r.read(name), text, "{name}");
    }
    assert!(!made.dir.join("klasör").exists());
    assert_eq!(r.git(&["status", "--porcelain"]), before);
    // Nobody has worked there, so it can go again.
    let dir = made.dir.clone();
    made.undo().unwrap();
    assert!(!dir.exists() && r.git(&["branch", "--list", "is"]).is_empty());
    assert_eq!(r.git(&["status", "--porcelain"]), before);
}
#[test]
fn a_copy_with_work_of_its_own_is_kept() {
    let r = Repo::new();
    r.write("a.txt", "değişti\n");
    let change: [fn(&Path); 3] = [
        |dir| fs::write(dir.join("a.txt"), "başka bir şey\n").unwrap(),
        |dir| fs::write(dir.join("b.txt"), "yeni\n").unwrap(),
        |dir| fs::remove_file(dir.join("a.txt")).unwrap(),
    ];
    for change in change {
        let made = copy(&r);
        let dir = made.dir.clone();
        change(&dir);
        assert!(made.undo().is_err() && dir.exists());
    }
}
#[test]
fn what_is_ignored_or_too_large_stays_behind() {
    let r = Repo::new();
    r.write(".gitignore", "*.log\n");
    r.commit("kural");
    r.write("çıktı.log", "satır\n");
    r.write("büyük.bin", &"x".repeat(NEW as usize + 1));
    r.write("a.txt", &"y".repeat(NEW as usize + 1));
    let found = seen(&r).loose.unwrap();
    // A file that Git knows may be larger.
    assert_eq!(
        (found.files, &*found.left, found.all()),
        (1, &["büyük.bin".into()][..], 2)
    );
    let made = copy(&r);
    assert!(!made.dir.join("çıktı.log").exists() && !made.dir.join("büyük.bin").exists());
    assert!(made.dir.join("a.txt").metadata().unwrap().len() > NEW);
    // A folder full of files from a program does not all come.
    for n in 0..FILES + NAMES + 5 {
        r.write(&format!("çok/{n}.txt"), "x\n")
    }
    let found = seen(&r).loose.unwrap();
    assert_eq!(
        (found.files, found.left.len(), found.more),
        (FILES, NAMES, 7)
    );
}
#[test]
fn a_file_that_left_git_and_is_ignored_now_stays_behind() {
    let r = Repo::new();
    r.write(".env", "ANAHTAR=eski\n");
    r.write("dugme.txt", "düğme\n");
    r.commit("ayarlar");
    r.git(&["rm", "-q", "--cached", ".env"]);
    r.write(".gitignore", ".env\n");
    r.write(".env", "ANAHTAR=yeni\n");
    let found = seen(&r).loose.unwrap();
    assert_eq!((found.files, &*found.left), (1, &[".env".into()][..]));
    let begin = start(&r.dir).unwrap();
    assert_eq!((begin.changed, begin.comes), (2, 1));
    let made = copy(&r);
    // The copy has what the commit has, and no commit there can take the new one.
    let there = fs::read_to_string(made.dir.join(".env")).unwrap();
    assert_eq!((&*there, &*made.trouble), ("ANAHTAR=eski\n", ""));
    assert_eq!(made.left.left, [".env"]);
    assert_eq!(r.read(".env"), "ANAHTAR=yeni\n");
    // A new name that differs only in its case is no such file.
    r.git(&["mv", "dugme.txt", "Dugme.txt"]);
    assert_eq!(seen(&r).loose.unwrap().left, [".env"]);
    assert_eq!(copy(&r).trouble, "");
}
#[cfg(unix)]
#[test]
fn no_link_is_followed_or_copied() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let r = Repo::new();
    let out = r.beside("dışarı");
    fs::create_dir(&out).unwrap();
    fs::write(out.join("sır.txt"), "sır\n").unwrap();
    r.write("yol/dosya.txt", "bir\n");
    symlink(&out, r.path("eski")).unwrap();
    r.commit("bağlantı");
    // A link that leads out, one inside, and a folder that has become a link.
    symlink(out.join("sır.txt"), r.path("sır.txt")).unwrap();
    symlink("a.txt", r.path("iç")).unwrap();
    fs::remove_dir_all(r.path("yol")).unwrap();
    symlink(&out, r.path("yol")).unwrap();
    // In the project a folder has replaced the link that the copy still has.
    fs::remove_file(r.path("eski")).unwrap();
    r.write("eski/yeni.txt", "yeni\n");
    r.write("çalışır.sh", "#!/bin/sh\n");
    fs::set_permissions(r.path("çalışır.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    let found = seen(&r).loose.unwrap();
    let mut left = found.left.clone();
    left.sort();
    assert_eq!(left, ["iç", "sır.txt", "yol"]);
    let made = copy(&r);
    assert_eq!(made.trouble, "");
    assert!(made.dir.join("eski").symlink_metadata().unwrap().is_dir());
    assert_eq!(
        fs::read_to_string(made.dir.join("eski/yeni.txt")).unwrap(),
        "yeni\n"
    );
    let names: Vec<_> = fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["sır.txt"]);
    for name in ["sır.txt", "iç", "yol"] {
        assert!(made.dir.join(name).symlink_metadata().is_err(), "{name}");
    }
    let mode = made
        .dir
        .join("çalışır.sh")
        .metadata()
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111);
}
#[test]
fn half_a_merge_does_not_come() {
    let r = Repo::new();
    r.git(&["checkout", "-q", "-b", "yan"]);
    r.write("a.txt", "yan\n");
    r.commit("yan");
    r.git(&["checkout", "-q", "main"]);
    r.write("a.txt", "ana\n");
    r.commit("ana");
    let _ = r.try_git(&["merge", "-q", "yan"]);
    // The copy itself can be made.
    let why = seen(&r).loose.unwrap_err();
    assert!(why.contains("birleştirme"), "{why}");
    let made = copy(&r);
    assert!(made.trouble.contains("birleştirme"));
    assert_eq!(fs::read_to_string(made.dir.join("a.txt")).unwrap(), "ana\n");
}
#[test]
fn only_names_below_the_folder_are_used() {
    for name in [
        "",
        "../a",
        "/a",
        "a/../../b",
        ".git/config",
        "alt/.GIT/hooks/x",
    ] {
        assert!(!inside(name), "{name}");
    }
    assert!(inside("alt/.github/a.yml") && inside(".gitignore"));
}
