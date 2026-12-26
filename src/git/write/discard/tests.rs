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
