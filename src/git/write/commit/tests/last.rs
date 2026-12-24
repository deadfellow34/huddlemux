use super::*;

fn amend(r: &Repo, message: &str, paths: &[&str]) -> Outcome {
    let paths = paths.iter().map(ToString::to_string).collect::<Vec<_>>();
    finish(Commit::amend(&r.dir, &r.head(), message, &paths)?).0
}
fn message(r: &Repo) -> String {
    Commit::last(&r.dir).unwrap().1
}

#[test]
fn the_last_commit_gets_other_words_and_more_files() {
    let r = Repo::new();
    let first = r.head();
    r.write("yeni.txt", "yeni\n");
    r.commit("yanlış yazılmış");
    r.git(&[
        "commit",
        "-q",
        "--amend",
        "--no-edit",
        "--author=Başkası <b@example.invalid>",
    ]);
    r.write("a.txt", "bu da girsin\n");
    r.write("alt/b.txt", "bu hazır kalsın\n");
    r.git(&["add", "alt/b.txt"]);
    assert_eq!(message(&r), "yanlış yazılmış");
    let done = amend(&r, "Doğru yazılmış\n\nAyrıntısı.", &["a.txt"]).unwrap();
    assert!(
        done.message.starts_with("Son commit düzeltildi · "),
        "{}",
        done.message
    );
    assert_eq!(r.git(&["rev-parse", "HEAD^"]), first);
    let format = r.git(&["log", "-1", "--format=%an|%s|%b"]);
    assert_eq!(format, "Başkası|Doğru yazılmış|Ayrıntısı.");
    assert_eq!(last(&r), "M\ta.txt\nA\tyeni.txt");
    // What was prepared for another commit is still prepared.
    assert_eq!(short_status(&r), "M  alt/b.txt");
    // Words alone are enough, but something has to be new.
    amend(&r, "Yalnızca mesaj", &[]).unwrap();
    assert_eq!(last(&r), "M\ta.txt\nA\tyeni.txt");
    assert!(amend(&r, "Yalnızca mesaj", &[]).is_err());
    // The first commit of a repository has none before it.
    let r = Repo::new();
    amend(&r, "başka", &[]).unwrap();
    assert_eq!(r.git(&["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn a_commit_that_was_sent_stays_as_it_is() {
    let r = Repo::new();
    r.origin();
    r.git(&["push", "-q", "-u", "origin", "main"]);
    let before = r.state();
    let why = Commit::last(&r.dir).unwrap_err();
    assert!(why.starts_with("Son commit gönderilmiş."), "{why}");
    assert_eq!(
        Commit::amend(&r.dir, &r.head(), "başka", &[]).unwrap_err(),
        why
    );
    assert_eq!(r.state(), before);
    r.write("a.txt", "yeni\n");
    r.commit("burada");
    assert_eq!(message(&r), "burada");
    assert!(Commit::last(&Repo::empty().dir).is_err());
}

#[test]
fn only_the_commit_whose_message_was_read_is_mended() {
    let r = Repo::new();
    r.write("a.txt", "burada\n");
    r.commit("burada");
    let (oid, words) = Commit::last(&r.dir).unwrap();
    assert_eq!((&oid, words.as_str()), (&r.head(), "burada"));
    let ready = Commit::amend(&r.dir, &oid, "başka", &[]).unwrap();
    // Somebody commits before the button is pressed, or between the press and the work.
    r.write("a.txt", "terminalde\n");
    r.commit("terminalde");
    let before = r.state();
    let why = Commit::amend(&r.dir, &oid, "başka", &[]).unwrap_err();
    assert!(why.starts_with("Son commit bu arada değişti"), "{why}");
    assert_eq!(finish(ready).0.unwrap_err().message, why);
    assert_eq!(r.state(), before);
}

#[cfg(unix)]
#[test]
fn hooks_have_their_say_about_an_amended_commit_too() {
    let r = Repo::new();
    r.write("a.txt", "iki\n");
    r.commit("iki");
    let before = r.head();
    r.hook("pre-commit", "echo olmaz >&2; exit 1");
    r.write("a.txt", "üç\n");
    let failure = amend(&r, "üç", &["a.txt"]).unwrap_err();
    assert!(
        failure.message.contains("pre-commit"),
        "{}",
        failure.message
    );
    assert_eq!((r.head(), r.read("a.txt")), (before, "üç\n".into()));
    r.hook("pre-commit", "exit 0");
    r.hook("post-commit", "echo sonra > sonra.txt");
    amend(&r, "üç", &["a.txt"]).unwrap();
    assert_eq!(r.git(&["log", "--format=%s"]), "üç\nilk");
    assert_eq!(short_status(&r), "?? sonra.txt");
    // It may not become empty without a word.
    r.write("a.txt", "bir\niki\nüç\n");
    let failure = amend(&r, "boş", &["a.txt"]).unwrap_err();
    assert_eq!(failure.message, super::super::last::EMPTY);
}
