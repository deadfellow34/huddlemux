use super::super::super::fixture::Repo;
use super::super::super::tear::solve;
use super::super::{Done, Failure};
use super::*;

/// `main` and `yan` have changed the same line of a.txt, in one commit or in several.
fn apart(commits: usize) -> Repo {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "yan"]);
    for i in 1..=commits {
        r.write("a.txt", &format!("bir\nyan {i}\nüç\n"));
        r.write(&format!("yan{i}.txt"), "yan\n");
        r.commit(&format!("yan {i}"));
    }
    r.git(&["switch", "-q", "main"]);
    r.write("a.txt", "bir\nana\nüç\n");
    r.commit("ana");
    r
}
fn stopped(r: &Repo, args: &[&str]) {
    assert!(r.try_git(args).is_err(), "{args:?} has no conflict");
}
fn halted(r: &Repo) -> Option<Operation> {
    operation(&Place::find(&r.dir).unwrap()).unwrap()
}
fn finish(r: &Repo) -> std::result::Result<Done, Failure> {
    Finish::prepare(&r.dir)?.run(&mut |_| {}, &AtomicBool::new(false))
}
fn give_up(r: &Repo) -> std::result::Result<Done, Failure> {
    GiveUp::prepare(&r.dir)?.run(&mut |_| {}, &AtomicBool::new(false))
}
/// Chooses these words for a.txt.
fn decide(r: &Repo, text: &str) {
    r.write("a.txt", text);
    solve(&r.dir, "a.txt").unwrap();
}

#[test]
fn a_merge_is_finished_when_its_conflicts_are_solved() {
    let r = apart(1);
    stopped(&r, &["merge", "yan"]);
    let early = Finish::prepare(&r.dir).unwrap_err();
    assert_eq!(early, "Önce çakışmaları çöz: a.txt.");
    decide(&r, "bir\nikisi\nüç\n");
    // Something else that is not part of it.
    r.write("alt/b.txt", "bir\niki\nüç\nbenim\n");

    r.hook("pre-commit", "echo olmaz; exit 1");
    let refused = finish(&r).unwrap_err();
    assert!(
        refused.message.starts_with("pre-commit hook’u"),
        "{refused:?}"
    );
    assert!(refused.output.contains("olmaz"));
    assert_eq!(halted(&r), Some(Operation::Merge));
    r.hook("pre-commit", "exit 0");

    let mut steps = Vec::new();
    let ready = Finish::prepare(&r.dir).unwrap();
    let done = ready.run(&mut |s| steps.push(s.phase), &AtomicBool::new(false));
    assert_eq!(done.unwrap().message, "Birleştirme tamamlandı.");
    assert_eq!(steps[0], Phase::Commit);
    assert_eq!(halted(&r), None);
    assert_eq!(r.git(&["log", "-1", "--format=%P"]).split(' ').count(), 2);
    let message = r.git(&["log", "-1", "--format=%B"]);
    assert!(
        !message.contains('#') && message.contains("yan"),
        "{message}"
    );
    assert_eq!(r.git(&["show", "HEAD:a.txt"]), "bir\nikisi\nüç");
    assert!(r.read("alt/b.txt").ends_with("benim\n"));
    assert_eq!(finish(&r).unwrap_err().message, OVER);
}

#[test]
fn giving_up_brings_back_what_was_before() {
    let r = apart(1);
    r.write("alt/b.txt", "bir\niki\nüç\nbenim\n");
    let before = r.head();
    stopped(&r, &["merge", "yan"]);
    let ready = GiveUp::prepare(&r.dir).unwrap();
    assert_eq!(ready.files().collect::<Vec<_>>(), ["a.txt", "yan1.txt"]);
    decide(&r, "bir\nseçtim\nüç\n");
    // What the question named is not what would go now.
    let late = ready.run(&mut |_| {}, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(late.message, OVER);
    // This would be gone without a trace.
    r.write("a.txt", "bir\nsonradan\nüç\n");
    let kept = give_up(&r).unwrap_err();
    assert!(kept.message.contains("silmemek için durdu"), "{kept:?}");
    assert_eq!(r.read("a.txt"), "bir\nsonradan\nüç\n");
    solve_again(&r);
    assert!(give_up(&r).unwrap().message.starts_with("İptal edildi."));
    assert_eq!((halted(&r), r.head()), (None, before));
    assert_eq!(r.read("a.txt"), "bir\nana\nüç\n");
    assert!(!r.path("yan1.txt").exists());
    assert!(r.read("alt/b.txt").ends_with("benim\n"));
}
fn solve_again(r: &Repo) {
    r.git(&["add", "a.txt"]);
}

#[test]
fn a_rebase_stops_at_every_conflict_and_can_be_given_up() {
    let r = apart(2);
    r.git(&["switch", "-q", "yan"]);
    let before = r.head();
    stopped(&r, &["rebase", "main"]);
    assert_eq!(halted(&r), Some(Operation::Rebase));
    assert!(give_up(&r).is_ok());
    assert_eq!(r.head(), before);
    assert_eq!(r.git(&["branch", "--show-current"]), "yan");

    stopped(&r, &["rebase", "main"]);
    decide(&r, "bir\nana, yan 1\nüç\n");
    let next = finish(&r).unwrap().message;
    assert_eq!(next, "Sıradaki commit’te de çakışma var: a.txt.");
    decide(&r, "bir\nana, yan 2\nüç\n");
    assert_eq!(finish(&r).unwrap().message, "Rebase tamamlandı.");
    assert_eq!(r.git(&["log", "--format=%s"]), "yan 2\nyan 1\nana\nilk");
    assert_eq!(halted(&r), None);
}

#[test]
fn giving_up_a_rebase_names_every_file_that_goes_back() {
    let r = apart(1);
    r.write("b.txt", "eski\n");
    r.commit("b");
    r.git(&["switch", "-q", "yan"]);
    r.write("c.txt", "eski\n");
    r.commit("c");
    stopped(&r, &["rebase", "main"]);
    r.write("b.txt", "sonradan\n");
    r.write("yeni.txt", "kalır\n");
    let quit = GiveUp::prepare(&r.dir).unwrap();
    let names: Vec<_> = quit.files().collect();
    assert_eq!(names, ["a.txt", "yan1.txt", "b.txt"]);
    assert!(give_up(&r).is_ok());
    assert!(!r.path("b.txt").exists() && r.path("yeni.txt").exists());
}

#[test]
fn a_mailed_patch_that_did_not_fit_is_never_called_applied() {
    let r = apart(1);
    let patch = r.git(&["format-patch", "-1", "yan", "-o", "../yama-iki"]);
    r.write("a.txt", "hiç benzemez\n");
    r.commit("başka");
    stopped(&r, &["am", &patch]);
    assert!(finish(&r).unwrap_err().message.contains("git am --skip"));
    r.write("a.txt", "elle\n");
    let why = finish(&r).unwrap_err().message;
    assert!(
        why.contains("a.txt") && halted(&r) == Some(Operation::Am),
        "{why}"
    );
    r.git(&["add", "a.txt"]);
    assert_eq!(finish(&r).unwrap().message, "Yama uygulandı.");
    assert_eq!(r.git(&["log", "-1", "--format=%s"]), "yan 1");
}

#[test]
fn a_rebase_that_wants_a_message_is_left_to_the_terminal() {
    let r = apart(2);
    r.git(&["switch", "-q", "yan"]);
    stopped(&r, &["rebase", "main"]);
    decide(&r, "bir\nana, yan 1\nüç\n");
    let todo = r.path(".git/rebase-merge/git-rebase-todo");
    let plain = fs::read_to_string(&todo).unwrap();
    for (line, wants) in [
        ("reword abc iş", true),
        ("s abc iş", true),
        ("fixup -c abc iş", true),
        ("fixup abc iş", false),
        ("exec echo reword", false),
        ("# reword abc", false),
    ] {
        fs::write(&todo, format!("{plain}{line}\n")).unwrap();
        let answer = Finish::prepare(&r.dir);
        assert_eq!(answer.is_err(), wants, "{line}: {answer:?}");
    }
    fs::write(&todo, &plain).unwrap();
    // The one that stopped is named in the list of those that are done.
    let done = r.path(".git/rebase-merge/done");
    let list = fs::read_to_string(&done).unwrap();
    fs::write(&done, list.replacen("pick", "reword", 1)).unwrap();
    assert!(Finish::prepare(&r.dir).unwrap_err().contains("--continue"));
}

#[test]
fn picked_reverted_and_mailed_commits_end_like_a_merge() {
    // Both versions say the same in the end, so the commit is left out.
    let r = apart(1);
    r.git(&["rm", "-q", "--cached", "a.txt"]);
    r.git(&["reset", "-q", "--hard"]);
    stopped(&r, &["cherry-pick", "yan"]);
    assert_eq!(halted(&r), Some(Operation::CherryPick));
    let head = r.head();
    decide(&r, "bir\nana\nüç\n");
    r.git(&["rm", "-q", "-f", "yan1.txt"]);
    let skipped = finish(&r).unwrap().message;
    assert!(
        skipped.contains("atlandı. Cherry-pick tamamlandı."),
        "{skipped}"
    );
    assert_eq!((halted(&r), r.head()), (None, head));
    stopped(&r, &["cherry-pick", "yan"]);
    decide(&r, "bir\nana ve yan\nüç\n");
    assert_eq!(finish(&r).unwrap().message, "Cherry-pick tamamlandı.");
    assert_eq!(r.git(&["log", "-1", "--format=%s"]), "yan 1");

    r.write("a.txt", "bir\nyine\nüç\n");
    r.commit("yine");
    stopped(&r, &["revert", "--no-edit", "HEAD~1"]);
    assert_eq!(halted(&r), Some(Operation::Revert));
    assert!(give_up(&r).is_ok());
    stopped(&r, &["revert", "--no-edit", "HEAD~1"]);
    decide(&r, "bir\ngeri\nüç\n");
    assert_eq!(finish(&r).unwrap().message, "Geri alma tamamlandı.");

    let patch = r.git(&["format-patch", "-1", "yan", "-o", "../yama"]);
    stopped(&r, &["am", "--3way", &patch]);
    assert_eq!(halted(&r), Some(Operation::Am));
    decide(&r, "bir\nyamalı\nüç\n");
    assert_eq!(finish(&r).unwrap().message, "Yama uygulandı.");
    assert_eq!(r.git(&["log", "-1", "--format=%s"]), "yan 1");
}

#[test]
fn a_search_for_a_bug_only_ends_here() {
    let r = Repo::new();
    for i in 0..4 {
        r.commit(&format!("{i}"));
    }
    r.git(&["bisect", "start", "HEAD", "HEAD~4"]);
    assert_eq!(halted(&r), Some(Operation::Bisect));
    assert!(
        Finish::prepare(&r.dir)
            .unwrap_err()
            .contains("git bisect good")
    );
    assert!(
        give_up(&r)
            .unwrap()
            .message
            .starts_with("Hata araması bitti.")
    );
    assert_eq!(r.git(&["branch", "--show-current"]), "main");
    assert_eq!(GiveUp::prepare(&r.dir).unwrap_err(), OVER);
}
