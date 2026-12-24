use super::super::super::fixture::Repo;
use super::super::{Copy, make};
use super::*;

/// Settings that Git ignores, with a list or without one.
fn project(list: &str) -> Repo {
    let r = Repo::new();
    r.write(
        ".gitignore",
        ".env*\n!.env.örnek\n*.log\nnode_modules/\ngizli/\n",
    );
    r.write(".env.örnek", "AD=\n");
    if !list.is_empty() {
        r.write(LIST, list);
    }
    r.commit("kurallar");
    r.write(".env", "AD=değer\n");
    r.write("alt/.env.local", "AD=yerel\n");
    r.write("node_modules/x/.env", "AD=başkasının\n");
    r.write("gizli/anahtar.json", "{}\n");
    r.write("çıktı.log", "satır\n");
    r.write("yeni.txt", "izlenmiyor\n");
    r
}
fn copy(r: &Repo, picked: &[&str]) -> Copy {
    let picked: Vec<_> = picked.iter().map(|name| (*name).to_owned()).collect();
    make(&r.dir, "iş", false, &picked, &AtomicBool::new(false)).unwrap()
}

#[test]
fn the_list_of_the_project_follows_the_rules_of_gitignore() {
    // A file that Git does not ignore stays where it is, also when it is named.
    let r = project("# yerel ayarlar\n.env*\n!node_modules/**\n/gizli/\nyeni.txt\na.txt\n");
    let found = local(&r.dir).unwrap();
    let files = [".env", "alt/.env.local", "gizli/anahtar.json"];
    assert_eq!(
        (found.listed, &*found.files),
        (true, &files.map(String::from)[..])
    );
    let made = copy(&r, &[]);
    assert_eq!(
        (&*made.along.files, &*made.along.trouble),
        (&*found.files, "")
    );
    let read = |name: &str| fs::read_to_string(made.dir.join(name)).ok();
    assert_eq!(read("alt/.env.local").as_deref(), Some("AD=yerel\n"));
    assert!(read("yeni.txt").is_none() && read("node_modules/x/.env").is_none());
    // Nobody has worked there, so it can go again with them.
    let dir = made.dir.clone();
    made.undo().unwrap();
    assert!(!dir.exists() && r.read(".env") == "AD=değer\n");
}

#[test]
fn without_a_list_the_usual_files_are_offered_and_only_picked_ones_come() {
    let r = project("");
    let found = local(&r.dir).unwrap();
    assert_eq!(
        (found.listed, &*found.files),
        (false, &[".env".into(), "alt/.env.local".into()][..])
    );
    let made = copy(&r, &[]);
    assert!(made.along == Along::default() && !made.dir.join(".env").exists());
    made.undo().unwrap();
    // A name that was not offered is no way to another file.
    let made = copy(&r, &[".env", "gizli/anahtar.json", "../başka"]);
    assert_eq!(made.along.files, [".env"]);
    // Something of the user's own keeps the copy, with everything in it.
    fs::write(made.dir.join("çıktı.log"), "iş\n").unwrap();
    let dir = made.dir.clone();
    assert!(made.undo().is_err() && dir.join(".env").is_file());
}

#[test]
fn a_file_that_git_would_see_in_the_copy_stays_out() {
    let r = project("/.env\n");
    // The last commit knows no such rule yet.
    r.git(&["rm", "-q", "--cached", ".gitignore"]);
    r.git(&["commit", "-q", "-m", "kuralsız"]);
    let made = copy(&r, &[]);
    assert!(made.along.files.is_empty() && !made.dir.join(".env").exists());
    assert!(made.along.trouble.starts_with(".env kopyaya gelmedi"));
}

#[test]
fn too_much_is_left_and_said() {
    let r = project("*.log\n");
    for n in 0..FILES + 3 {
        r.write(&format!("günlük/{n}.log"), "x\n");
    }
    let found = local(&r.dir).unwrap();
    assert_eq!((found.files.len(), found.left), (FILES, 4));
    r.write(LIST, &"#".repeat(RULES as usize + 1));
    assert!(local(&r.dir).unwrap_err().contains("64 KiB"));
}

#[cfg(unix)]
#[test]
fn no_link_is_followed() {
    use std::os::unix::fs::symlink;
    let r = project("/.env*\nalt/.env*\nalt2/.env\n");
    let out = r.beside("dışarı");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("sır"), "dışarıdaki\n").unwrap();
    fs::remove_file(r.path(".env")).unwrap();
    symlink(out.join("sır"), r.path(".env")).unwrap();
    let found = local(&r.dir).unwrap();
    assert_eq!(
        (&*found.files, found.left),
        (&["alt/.env.local".to_owned()][..], 1)
    );
    // In the commit a link stands where the folder of the file is here.
    symlink(&out, r.path("alt2")).unwrap();
    r.git(&["add", "alt2"]);
    r.git(&["commit", "-q", "-m", "bağ"]);
    fs::remove_file(r.path("alt2")).unwrap();
    r.write("alt2/.env", "AD=içerideki\n");
    let made = copy(&r, &[]);
    assert_eq!(made.along.files, ["alt/.env.local"]);
    assert!(made.along.trouble.contains("alt2/.env") && !out.join(".env").exists());
    // A list that is a link itself counts for nothing.
    fs::remove_file(r.path(LIST)).unwrap();
    symlink(out.join("sır"), r.path(LIST)).unwrap();
    assert!(!local(&r.dir).unwrap().listed);
}
