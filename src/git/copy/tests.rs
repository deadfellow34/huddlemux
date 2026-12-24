use super::super::fixture::{Repo, same};
use super::*;

fn make(repo: &Repo, dir: &Path, words: &str, main: bool) -> Result<Copy> {
    let made = super::make(dir, words, main, &[], &AtomicBool::new(false));
    // Whatever happens, the project itself stays as it is.
    assert_eq!(repo.git(&["symbolic-ref", "--short", "HEAD"]), "main");
    made
}

#[test]
fn a_task_names_its_branch() {
    for (words, told) in [
        (
            "Ödeme ekranındaki hatayı bul ve düzelt",
            "odeme-ekranindaki-hatayi-bul-ve",
        ),
        ("İLK IŞIK", "ilk-isik"),
        ("src/app.rs dosyasını böl", "src-app-rs-dosyasini-bol"),
        // A key is longer than any word.
        (
            "sk-ant-api03abcdefghijklmnopqrstuvwxyz ile dene",
            "sk-ant-ile-dene",
        ),
        ("  \n\t", "kopya"),
        ("修复错误", "kopya"),
        ("con", "kopya"),
        ("COM1", "kopya"),
        ("comma", "comma"),
        ("-x ..", "x"),
    ] {
        assert_eq!(name(words), told, "{words}");
        assert!(name(words).len() <= NAME);
    }
}
#[test]
fn a_copy_has_its_own_folder_and_branch() {
    let repo = Repo::new();
    repo.write("a.txt", "değişti\n");
    repo.write("yeni.txt", "yeni\n");
    let found = start(&repo.dir).unwrap();
    let here = Start {
        here: Some("main".into()),
        main: None,
        changed: 2,
        comes: 2,
        others: vec![],
    };
    assert_eq!(found, here);
    let one = make(&repo, &repo.dir, "Yeni tasarım", false).unwrap();
    assert_eq!(one.branch, "yeni-tasarim");
    assert!(same(&one.dir, &repo.beside("depo-yeni-tasarim")));
    // It begins with the last commit; what no commit has stays in the project.
    let text = fs::read_to_string(one.dir.join("a.txt")).unwrap();
    assert_eq!(text, "bir\niki\nüç\n");
    assert!(!one.dir.join("yeni.txt").exists());
    assert_eq!(repo.read("a.txt"), "değişti\n");
    // The same words again, and a folder of the same name that Git does not know.
    fs::create_dir(repo.beside("depo-yeni-tasarim-2")).unwrap();
    let two = make(&repo, &repo.dir, "yeni TASARIM!", false).unwrap();
    assert_eq!(two.branch, "yeni-tasarim-3");
    // A copy of a copy stands beside the project too, and belongs to it.
    let three = super::make(&one.dir, "alt", false, &[], &AtomicBool::new(false)).unwrap();
    assert!(same(&three.dir, &repo.beside("depo-alt")));
    for copy in [&one, &two, &three] {
        assert!(same(&home(&copy.dir).unwrap(), &repo.dir));
    }
}
#[test]
fn the_other_copies_of_a_project_are_told() {
    let repo = Repo::new();
    let one = make(&repo, &repo.dir, "bir", false).unwrap();
    let two = make(&repo, &repo.dir, "iki", false).unwrap();
    let gone = make(&repo, &repo.dir, "uc", false).unwrap();
    fs::remove_dir_all(&gone.dir).unwrap();
    let told = |dir: &Path| -> Vec<(PathBuf, Option<String>)> {
        let others = start(dir).unwrap().others;
        others.into_iter().map(|o| (o.dir, o.branch)).collect()
    };
    let all = told(&repo.dir);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(same(&all[0].0, &one.dir) && all[0].1.as_deref() == Some("bir"));
    assert!(same(&all[1].0, &two.dir));
    // Seen from a copy it is only the other one; the project is no copy.
    let all = told(&two.dir);
    assert!(all.len() == 1 && same(&all[0].0, &one.dir), "{all:?}");
    // On no branch, and in a folder of the project.
    crate::git::run::text(&one.dir, &["checkout", "-q", "--detach"]).unwrap();
    let all = told(&repo.path("alt"));
    assert!(same(&all[0].0, &one.dir.join("alt")) && all[0].1.is_none());
}
#[test]
fn a_list_tells_what_a_copy_holds() {
    let repo = Repo::new();
    let one = make(&repo, &repo.dir, "bir", false).unwrap();
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    // From the project or from one of its copies: the list is the same.
    for from in [&repo.dir, &one.dir] {
        let (project, all) = copies(from, &cancel).unwrap();
        assert!(same(&project, &repo.dir) && all.len() == 1);
        assert!(same(&all[0].dir, &one.dir) && all[0].branch.as_deref() == Some("bir"));
    }
    assert_eq!(open_work(&one.dir, &cancel), Ok(0));
    let (before, whole) = size(&one.dir, &cancel);
    fs::write(one.dir.join("a.txt"), "x".repeat(1000)).unwrap();
    fs::write(one.dir.join("yeni.txt"), "x".repeat(500)).unwrap();
    assert_eq!(open_work(&one.dir, &cancel), Ok(2));
    let now = size(&one.dir, &cancel).0;
    assert!(whole && now > before && now < before + 1600);
}
/// A copy that nobody could read is not one without open work.
#[cfg(unix)]
#[test]
fn a_look_that_was_cut_short_tells_no_number() {
    let repo = Repo::new();
    let one = make(&repo, &repo.dir, "bir", false).unwrap();
    // Git needs this program to compare the file, and it takes its time.
    repo.git(&["config", "filter.slow.clean", "sleep 30; cat"]);
    repo.write(".git/info/attributes", "a.txt filter=slow\n");
    fs::write(one.dir.join("a.txt"), "bir\niki\nÜÇ\n").unwrap();
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let late = cancel.clone();
    let end = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        late.store(true, std::sync::atomic::Ordering::Relaxed)
    });
    let told = open_work(&one.dir, &cancel);
    end.join().unwrap();
    assert!(told.is_err(), "{told:?}");
}
#[test]
fn an_unused_copy_is_undone_and_a_used_one_is_not() {
    let repo = Repo::new();
    let copy = make(&repo, &repo.dir, "vazgeç", false).unwrap();
    let dir = copy.dir.clone();
    copy.undo().unwrap();
    assert!(!dir.exists());
    let branch = repo.try_git(&["rev-parse", "-q", "--verify", "refs/heads/vazgec"]);
    assert!(branch.is_err(), "{branch:?}");
    for (name, work) in [("a.txt", "başka\n"), ("yeni.txt", "yeni\n")] {
        let copy = make(&repo, &repo.dir, "kalsın", false).unwrap();
        let dir = copy.dir.clone();
        fs::write(dir.join(name), work).unwrap();
        assert!(copy.undo().is_err(), "{name}");
        assert!(dir.join(name).is_file());
    }
    // A commit is work too, although nothing is left uncommitted.
    let copy = make(&repo, &repo.dir, "commitli", false).unwrap();
    let dir = copy.dir.clone();
    let text = |args: &[&str]| crate::git::run::text(&dir, args).unwrap();
    text(&["commit", "-q", "--allow-empty", "-m", "iş"]);
    assert!(copy.undo().unwrap_err().contains("çalışılmış") && dir.is_dir());
}
#[test]
fn a_copy_of_a_folder_opens_in_that_folder() {
    let repo = Repo::new();
    let inner = repo.path("alt");
    let copy = make(&repo, &inner, "iş", false).unwrap();
    assert!(same(&copy.dir, &repo.beside("depo-is").join("alt")));
    assert!(copy.dir.join("b.txt").is_file());
    assert!(same(&home(&copy.dir).unwrap(), &inner));
    // A folder that no commit has cannot be opened there.
    fs::create_dir(repo.path("taslak")).unwrap();
    repo.write("taslak/c.txt", "c\n");
    let why = make(&repo, &repo.path("taslak"), "iki", false).unwrap_err();
    assert!(why.contains("taslak klasörü"), "{why}");
    assert!(!repo.beside("depo-iki").exists());
}
#[test]
fn a_copy_can_begin_with_the_main_branch() {
    let repo = Repo::new();
    let first = repo.head();
    repo.git(&["switch", "-q", "-c", "iş"]);
    repo.write("a.txt", "iş\n");
    repo.commit("iş");
    let found = start(&repo.dir).unwrap();
    assert_eq!(found.here.as_deref(), Some("iş"));
    assert_eq!(found.main.as_deref(), Some("main"));
    let none = &AtomicBool::new(false);
    let copy = super::make(&repo.dir, "ana", true, &[], none).unwrap();
    let tip = |copy: &Copy| run::text(&copy.dir, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(tip(&copy), first);
    let copy = super::make(&repo.dir, "buradan", false, &[], none).unwrap();
    assert_eq!(tip(&copy), repo.head());
    // It follows no other branch: a push has to name its own.
    let follows = run::maybe(&copy.dir, &["rev-parse", "-q", "--verify", "@{upstream}"]);
    assert!(!matches!(follows, Ok(Some(_))));
}
#[test]
fn a_main_branch_that_lags_behind_gives_way() {
    let repo = Repo::new();
    repo.origin();
    repo.git(&["push", "-q", "origin", "main"]);
    let friend = repo.colleague();
    friend.write("a.txt", "arkadaş\n");
    friend.commit("arkadaş");
    friend.git(&["push", "-q", "origin", "main"]);
    repo.git(&["fetch", "-q", "origin"]);
    repo.git(&["remote", "set-head", "origin", "main"]);
    let place = Place::find(&repo.dir).unwrap();
    let main = main_branch(&place).unwrap().unwrap();
    let (name, oid) = (main.name, main.oid);
    assert_eq!((name.as_str(), oid), ("main", friend.head()));
    // Commits that only this computer has are not left out.
    repo.write("a.txt", "ben\n");
    repo.commit("ben");
    assert_eq!(main_branch(&place).unwrap().unwrap().oid, repo.head());
}
#[test]
fn what_cannot_be_copied_says_why() {
    let empty = Repo::empty();
    assert!(start(&empty.dir).unwrap_err().contains("henüz commit yok"));
    let none = &AtomicBool::new(false);
    assert!(super::make(&empty.dir, "iş", false, &[], none).is_err());
    let plain = super::super::fixture::plain(&empty);
    assert!(start(&plain).is_err());
    assert_eq!(home(&plain), None);
    assert_eq!(home(&empty.dir), None);
    // Nothing is left of one that was called off.
    let repo = Repo::new();
    let off = AtomicBool::new(true);
    assert!(super::make(&repo.dir, "iş", false, &[], &off).is_err());
    assert!(!repo.beside("depo-is").exists());
    assert_eq!(repo.git(&["branch", "--format=%(refname:short)"]), "main");
}
#[test]
fn a_copy_that_git_gives_up_leaves_nothing() {
    let repo = Repo::new();
    repo.write(".gitattributes", "*.txt filter=bozuk\n");
    repo.commit("süzgeç");
    repo.git(&["config", "filter.bozuk.smudge", "exit 1"]);
    repo.git(&["config", "filter.bozuk.required", "true"]);
    let why = make(&repo, &repo.dir, "iş", false).unwrap_err();
    assert!(!why.contains("duruyor"), "{why}");
    assert!(!repo.beside("depo-is").exists());
    assert_eq!(repo.git(&["branch", "--format=%(refname:short)"]), "main");
    assert_eq!(repo.git(&["worktree", "list"]).lines().count(), 1);
}
#[test]
fn only_a_real_copy_belongs_to_a_project() {
    let repo = Repo::new();
    let copy = make(&repo, &repo.dir, "iş", false).unwrap();
    // Somebody else's folder that only says so.
    let fake = repo.beside("sahte");
    fs::create_dir(&fake).unwrap();
    fs::copy(copy.dir.join(".git"), fake.join(".git")).unwrap();
    assert_eq!(home(&fake), None);
    // The assistants keep their copies inside of the project. The path tells it, also
    // when the folder is gone.
    let own = repo.path(".claude/worktrees/deneme");
    assert_eq!(home(&own), Some(repo.dir.clone()));
    assert_eq!(home(&own.join("alt")), Some(repo.path("alt")));
    assert_eq!(home(&own.join("yok")), Some(repo.dir.clone()));
    assert_eq!(home(&repo.path(".claude/worktrees")), None);
}
#[test]
fn a_copy_goes_when_its_work_is_in_commits() {
    let repo = Repo::new();
    let copy = make(&repo, &repo.dir, "iş", false).unwrap();
    let write = |name: &str, text: &str| fs::write(copy.dir.join(name), text).unwrap();
    let git = |args: &[&str]| run::text(&copy.dir, args).unwrap();
    write("a.txt", "yeni\n");
    let why = Removal::prepare(&copy.dir).unwrap_err();
    assert!(why.contains("a.txt"), "{why}");
    let who = ["-c", "user.name=T", "-c", "user.email=t@example.invalid"];
    git(&[&who[..], &["commit", "-qam", "iş"]].concat());
    write("not.txt", "not\n");
    assert!(Removal::prepare(&copy.dir).unwrap_err().contains("not.txt"));
    fs::remove_file(copy.dir.join("not.txt")).unwrap();
    // Nobody else has the ignored files, so they are named.
    write(".gitignore", ".env\nçıktı/\n");
    git(&["add", ".gitignore"]);
    git(&[&who[..], &["commit", "-qm", "yok say"]].concat());
    write(".env", "GİZLİ=1\n");
    fs::create_dir(copy.dir.join("çıktı")).unwrap();
    write("çıktı/x", "x\n");
    let plan = Removal::prepare(&copy.dir).unwrap();
    assert_eq!(plan.ignored(), (&[".env".into(), "çıktı/".into()][..], 0));
    assert_eq!(plan.branch(), Some("is"));
    assert!(same(plan.project(), &repo.dir));
    // Something new since the question.
    write("a.txt", "daha yeni\n");
    assert!(plan.clone().apply().is_err());
    assert!(copy.dir.is_dir());
    git(&["restore", "a.txt"]);
    let told = plan.apply().unwrap();
    assert!(told.contains("is dalı duruyor"), "{told}");
    assert!(!copy.dir.exists());
    assert_eq!(repo.git(&["log", "-1", "--format=%s", "is"]), "yok say");
}
#[test]
fn commits_without_a_branch_keep_their_copy() {
    let repo = Repo::new();
    let copy = make(&repo, &repo.dir, "iş", false).unwrap();
    run::text(&copy.dir, &["switch", "-q", "--detach"]).unwrap();
    assert_eq!(Removal::prepare(&copy.dir).unwrap().branch(), None);
    let args = ["-c", "user.name=T", "-c", "user.email=t@example.invalid"];
    let commit = ["commit", "-q", "--allow-empty", "-m", "kayıp"];
    run::text(&copy.dir, &[&args[..], &commit].concat()).unwrap();
    let why = Removal::prepare(&copy.dir).unwrap_err();
    assert!(why.contains("hiçbir dalda değil"), "{why}");
    // The project itself is no copy.
    assert!(Removal::prepare(&repo.dir).is_err());
}
#[cfg(unix)]
#[test]
fn a_copy_that_git_gave_up_half_way_is_told_as_removed() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new();
    let copy = make(&repo, &repo.dir, "iş", false).unwrap();
    let who = ["-c", "user.name=T", "-c", "user.email=t@example.invalid"];
    fs::create_dir(copy.dir.join("tutulan")).unwrap();
    fs::write(copy.dir.join("tutulan/x.txt"), "x\n").unwrap();
    run::text(&copy.dir, &["add", "."]).unwrap();
    run::text(
        &copy.dir,
        &[&who[..], &["commit", "-qm", "klasör"]].concat(),
    )
    .unwrap();
    let plan = Removal::prepare(&copy.dir).unwrap();
    // Stands for a file that a program holds on Windows.
    let held = copy.dir.join("tutulan");
    let set = |mode| fs::set_permissions(&held, fs::Permissions::from_mode(mode)).unwrap();
    set(0o555);
    let told = plan.apply();
    set(0o755);
    let told = told.unwrap();
    assert!(told.contains("is dalı duruyor"), "{told}");
    assert!(told.contains(&*copy.dir.to_string_lossy()), "{told}");
    assert_eq!(repo.git(&["branch", "--list", "is"]).trim(), "is");
    let copies = repo.git(&["worktree", "list"]);
    assert_eq!(copies.lines().count(), 1, "{copies}");
}
#[cfg(windows)]
#[test]
fn a_folder_that_a_program_works_in_is_not_touched() {
    let repo = Repo::new();
    let copy = make(&repo, &repo.dir, "iş", false).unwrap();
    let plan = Removal::prepare(&copy.dir).unwrap();
    let mut wait = std::process::Command::new("cmd");
    wait.args(["/c", "ping -n 30 127.0.0.1 >nul"]);
    let mut wait = wait.current_dir(&copy.dir).spawn().unwrap();
    let why = plan.clone().apply().unwrap_err();
    assert!(why.contains("başka bir program"), "{why}");
    assert!(copy.dir.join("a.txt").is_file());
    let _ = std::process::Command::new("taskkill")
        .args(["/T", "/F", "/PID", &wait.id().to_string()])
        .status();
    let _ = wait.wait();
}
