use super::super::super::fixture::Repo;
use super::super::super::status::status;
use super::*;

fn run(plan: PutAside) -> std::result::Result<Done, Failure> {
    plan.run(&mut |_| {}, &AtomicBool::new(false))
}
fn back(r: &Repo) -> std::result::Result<Done, Failure> {
    let aside = Aside::find(&r.dir).unwrap().unwrap();
    aside.run(&mut |_| {}, &AtomicBool::new(false))
}
fn porcelain(r: &Repo) -> String {
    r.git(&["-c", "core.quotePath=false", "status", "--short", "-uall"])
}
/// Two branches with different versions of `a.txt`. The open one is `main`.
fn two() -> Repo {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "iş"]);
    r.write("a.txt", "iş dalındaki\n");
    r.write("ortak.txt", "iş dalında var\n");
    r.commit("iş");
    r.git(&["switch", "-q", "main"]);
    r
}

#[test]
fn open_changes_wait_aside_while_another_branch_is_open() {
    let r = two();
    r.write("alt/b.txt", "yolda engel değil\n");
    // Nothing is in the way, so there is nothing to ask.
    assert_eq!(PutAside::for_branch(&r.dir, "iş").unwrap(), None);
    r.write("a.txt", "yarım kalan iş\n");
    r.write("yeni [1].txt", "yeni\n");
    r.write("hazır.txt", "hazır\n");
    r.git(&["add", "hazır.txt"]);
    // One of the user's own stays where it is.
    r.write("a.txt", "başka\n");
    r.git(&["stash", "push", "-q", "-m", "benim", "--", "a.txt"]);
    assert_eq!(Aside::find(&r.dir).unwrap(), None);
    r.write("a.txt", "yarım kalan iş\n");
    let before = porcelain(&r);
    let plan = PutAside::for_branch(&r.dir, "iş").unwrap().unwrap();
    assert_eq!(plan.target(), Some(("iş", &["a.txt".to_owned()][..])));
    assert_eq!(plan.files().1, 4);
    let done = run(plan).unwrap();
    assert_eq!(done.message, "4 dosya kenara kondu, iş dalına geçildi.");
    assert_eq!(porcelain(&r), "");
    assert_eq!(r.read("a.txt"), "iş dalındaki\n");
    let aside = Aside::find(&r.dir).unwrap().unwrap();
    assert_eq!((&*aside.branch, aside.total), ("main", 4));
    assert!(aside.files.contains(&"yeni [1].txt".to_owned()));
    r.git(&["switch", "-q", "main"]);
    assert_eq!(
        back(&r).unwrap().message,
        "4 dosyadaki değişiklik geri geldi."
    );
    assert_eq!(porcelain(&r), before);
    assert_eq!(Aside::find(&r.dir).unwrap(), None);
    assert!(r.git(&["stash", "list"]).ends_with(": benim"));
}

#[test]
fn changes_that_do_not_fit_stay_aside_until_everything_is_solved() {
    let r = two();
    r.write("a.txt", "yarım kalan iş\n");
    r.write("yeni.txt", "yeni\n");
    run(PutAside::for_branch(&r.dir, "iş").unwrap().unwrap()).unwrap();
    // A new file has no room.
    r.write("yeni.txt", "başka bir dosya\n");
    let why = back(&r).unwrap_err().message;
    assert!(why.contains("yeni.txt"), "{why}");
    assert_eq!(porcelain(&r), "?? yeni.txt");
    r.remove("yeni.txt");
    // Both branches changed the same line.
    let done = back(&r).unwrap();
    assert!(done.halted && done.message.contains("a.txt"), "{done:?}");
    assert!(r.read("a.txt").contains("<<<<<<<"));
    assert!(Aside::find(&r.dir).unwrap().is_some());
    r.git(&["checkout", "-q", "HEAD", "--", "a.txt"]);
    r.remove("yeni.txt");
    // An open change of the same file is not written over.
    r.write("a.txt", "yeni bir iş\n");
    let why = back(&r).unwrap_err().message;
    assert!(why.contains("a.txt"), "{why}");
    assert_eq!(r.read("a.txt"), "yeni bir iş\n");
    let aside = Aside::find(&r.dir).unwrap().unwrap();
    assert_eq!(
        aside.clone().forget().unwrap().message,
        "Kenardaki değişiklikler silindi."
    );
    assert!(aside.forget().is_err());
}

#[test]
fn without_a_branch_the_changes_go_aside_as_well() {
    let r = Repo::new();
    assert_eq!(PutAside::prepare(&r.dir).unwrap_err(), NOTHING);
    // One file with another name is one file.
    r.git(&["mv", "a.txt", "yeni ad.txt"]);
    let done = run(PutAside::prepare(&r.dir).unwrap()).unwrap();
    assert_eq!(done.message, "1 dosyadaki değişiklik kenara kondu.");
    assert!(status(&r.dir).unwrap().changes.is_empty());
    let aside = Aside::find(&r.dir).unwrap().unwrap();
    assert_eq!(
        (aside.total, &*aside.files),
        (1, &["yeni ad.txt".to_owned()][..])
    );
    // An ignored file in the way does not go aside, so this is not offered for it.
    let r = two();
    r.write(".gitignore", "ortak.txt\n");
    r.write("ortak.txt", "tek kopya\n");
    assert_eq!(PutAside::for_branch(&r.dir, "iş").unwrap(), None);
    assert!(PutAside::prepare(&Repo::empty().dir).is_err());
}

#[test]
fn what_comes_back_never_writes_over_an_ignored_file() {
    // Tracked on one branch, and ignored on the other.
    let r = Repo::new();
    r.write("ayar.env", "ANAHTAR=ortak\n");
    r.commit("ayar");
    r.git(&["switch", "-q", "-c", "iş"]);
    r.git(&["rm", "-q", "--cached", "ayar.env"]);
    r.write(".gitignore", "ayar.env\n*.gizli\n");
    r.git(&["add", ".gitignore"]);
    r.git(&["commit", "-q", "-m", "ayar yok sayılıyor"]);
    r.remove("ayar.env");
    r.git(&["switch", "-q", "main"]);
    let keeps = |name: &str| {
        r.git(&["switch", "-q", "iş"]);
        r.write(name, "tek kopya\n");
        let why = back(&r).unwrap_err().message;
        assert!(why.contains(name), "{why}");
        assert_eq!(r.read(name), "tek kopya\n");
        assert_eq!(porcelain(&r), "");
        assert!(Aside::find(&r.dir).unwrap().is_some());
        // Without it everything comes.
        r.remove(name);
        r.git(&["switch", "-q", "main"]);
        back(&r).unwrap();
        assert_eq!(Aside::find(&r.dir).unwrap(), None);
    };
    r.write("ayar.env", "ANAHTAR=yarım\n");
    run(PutAside::prepare(&r.dir).unwrap()).unwrap();
    keeps("ayar.env");
    assert_eq!(r.read("ayar.env"), "ANAHTAR=yarım\n");
    r.git(&["checkout", "-q", "--", "ayar.env"]);
    // Staged as a new file.
    r.write("yeni.gizli", "hazır\n");
    r.git(&["add", "yeni.gizli"]);
    run(PutAside::prepare(&r.dir).unwrap()).unwrap();
    keeps("yeni.gizli");
    assert_eq!(r.read("yeni.gizli"), "hazır\n");
    r.git(&["rm", "-q", "-f", "yeni.gizli"]);
    // A new file that needs a folder where an ignored file is.
    r.write("x.gizli/yeni.txt", "yeni\n");
    run(PutAside::prepare(&r.dir).unwrap()).unwrap();
    keeps("x.gizli");
    assert_eq!(r.read("x.gizli/yeni.txt"), "yeni\n");
}

#[test]
fn a_staged_version_that_is_nowhere_else_stays_aside() {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "iş"]);
    r.write("a.txt", "iş\niki\nüç\n");
    r.commit("iş");
    r.git(&["switch", "-q", "main"]);
    // The staged version does not fit on the other branch, but the saved one does.
    r.write("a.txt", "hazır\niki\nüç\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", "bir\niki\nson\n");
    run(PutAside::prepare(&r.dir).unwrap()).unwrap();
    let id = Aside::find(&r.dir).unwrap().unwrap().id;
    r.git(&["switch", "-q", "iş"]);
    let done = back(&r).unwrap();
    assert!(!done.halted);
    assert!(
        done.message.contains("a.txt") && done.message.contains("kenarda duruyor"),
        "{done:?}"
    );
    assert_eq!(r.read("a.txt"), "iş\niki\nson\n");
    assert_eq!(Aside::find(&r.dir).unwrap().unwrap().id, id);
    assert_eq!(r.git(&["show", &format!("{id}^2:a.txt")]), "hazır\niki\nüç");
    r.git(&["checkout", "-q", "--", "a.txt"]);
    Aside::find(&r.dir).unwrap().unwrap().forget().unwrap();

    // What was staged is what was saved, so nothing is lost.
    r.git(&["switch", "-q", "main"]);
    r.write("a.txt", "bir\niki\nson\n");
    r.git(&["add", "a.txt"]);
    run(PutAside::prepare(&r.dir).unwrap()).unwrap();
    r.git(&["switch", "-q", "iş"]);
    back(&r).unwrap();
    assert_eq!(Aside::find(&r.dir).unwrap(), None);
}

#[test]
fn what_comes_back_does_not_follow_a_folder_to_its_new_name() {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "iş"]);
    r.git(&["mv", "alt", "yeni"]);
    r.write(".gitignore", "*.gizli\n");
    r.commit("yeni ad");
    r.git(&["switch", "-q", "main"]);
    r.write("alt/not.gizli", "kenardaki\n");
    r.git(&["add", "alt/not.gizli"]);
    run(PutAside::prepare(&r.dir).unwrap()).unwrap();
    r.git(&["switch", "-q", "iş"]);
    r.write("yeni/not.gizli", "tek kopya\n");
    assert!(!back(&r).unwrap().halted);
    assert_eq!(r.read("yeni/not.gizli"), "tek kopya\n");
    assert_eq!(r.read("alt/not.gizli"), "kenardaki\n");
}

#[test]
fn what_is_staged_here_stays_when_changes_come_back() {
    let r = two();
    r.write("y.txt", "ilk\n");
    r.commit("y");
    r.write("a.txt", "kenarda hazır\n");
    r.git(&["add", "a.txt"]);
    run(PutAside::prepare(&r.dir).unwrap()).unwrap();
    // Only a part of it is staged, and no other place has that version.
    r.write("y.txt", "hazır\n");
    r.write("tek.txt", "yalnız indekste\n");
    r.git(&["add", "y.txt", "tek.txt"]);
    r.write("y.txt", "hazır\nve sonrası\n");
    std::fs::remove_file(r.dir.join("tek.txt")).unwrap();
    assert!(!back(&r).unwrap().halted);
    assert_eq!(r.read("a.txt"), "kenarda hazır\n");
    assert_eq!(r.git(&["show", ":y.txt"]), "hazır");
    assert_eq!(r.git(&["show", ":tek.txt"]), "yalnız indekste");
    assert_eq!(r.read("y.txt"), "hazır\nve sonrası\n");
    assert_eq!(Aside::find(&r.dir).unwrap(), None);
}
