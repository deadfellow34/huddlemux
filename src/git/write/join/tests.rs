use super::super::super::fixture::Repo;
use super::super::super::status::Operation;
use super::super::super::tear::solve;
use super::super::{Finish, GiveUp};
use super::*;
#[cfg(unix)]
use std::{sync::atomic::Ordering, time::Instant};

/// `yan` is open and has one commit of its own, and so has `main`.
fn apart() -> Repo {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "yan"]);
    r.write("yan.txt", "yan\n");
    r.commit("yan");
    r.git(&["switch", "-q", "main"]);
    r.write("a.txt", "bir\niki\nana\n");
    r.write("ana.txt", "ana\n");
    r.commit("ana");
    r.git(&["switch", "-q", "yan"]);
    r
}
/// The same, but both have changed the last line of a.txt.
fn torn() -> Repo {
    let r = apart();
    r.write("a.txt", "bir\niki\nyan\n");
    r.commit("yan 2");
    r
}
fn take(r: &Repo, from: Source) -> Outcome {
    Merge::prepare(&r.dir, from)?.run(&mut |_| {}, &AtomicBool::new(false))
}
fn land(dir: &Path) -> Outcome {
    Land::prepare(dir)?.run(&mut |_| {}, &AtomicBool::new(false))
}
fn halted(r: &Repo) -> Option<Operation> {
    operation(&Place::find(&r.dir).unwrap()).unwrap()
}
fn parents(r: &Repo) -> usize {
    r.git(&["log", "-1", "--format=%P"])
        .split_whitespace()
        .count()
}
/// Refused with these words, and nothing has changed.
fn refused(r: &Repo, words: &str) {
    refuses(r, Source::Main, words)
}
fn refuses(r: &Repo, from: Source, words: &str) {
    let before = r.state();
    let said = Merge::prepare(&r.dir, from).unwrap_err();
    assert!(said.contains(words), "{said}");
    assert_eq!(r.state(), before);
}
fn picked(full: &str) -> Source {
    Source::Branch(full.into())
}

#[test]
fn commits_of_the_main_branch_come_into_the_open_one() {
    let r = apart();
    // Not committed, and not touched by the other side.
    r.write("alt/b.txt", "benim\n");
    r.write("not.txt", "not\n");
    let merge = Merge::prepare(&r.dir, Source::Main).unwrap();
    assert_eq!((&*merge.name, merge.total), ("main", 1));
    assert_eq!(merge.commits, ["ana"]);
    let mut steps = Vec::new();
    let done = merge.run(&mut |s| steps.push(s.phase), &AtomicBool::new(false));
    let done = done.unwrap();
    assert_eq!(done.message, "main dalından 1 commit alındı.");
    assert!(!done.halted);
    assert_eq!(steps[0], Phase::Update);
    assert_eq!(r.read("a.txt"), "bir\niki\nana\n");
    assert_eq!(
        (r.read("yan.txt"), r.read("ana.txt")),
        ("yan\n".into(), "ana\n".into())
    );
    assert_eq!(
        (r.read("alt/b.txt"), r.read("not.txt")),
        ("benim\n".into(), "not\n".into())
    );
    assert_eq!(parents(&r), 2);
    assert_eq!(
        r.git(&["log", "-1", "--format=%B"]),
        "Merge branch 'main' into yan"
    );
    let log = r.git(&["reflog", "-1", "--format=%gs"]);
    assert!(log.starts_with("merge main: Merge made by"), "{log}");
    // Nothing else has moved, and there is nothing left to take.
    assert_eq!(r.git(&["log", "-1", "--format=%s", "main"]), "ana");
    refused(&r, "main dalında bu dalda olmayan commit yok");
}

#[test]
fn a_branch_without_commits_of_its_own_only_moves() {
    let r = Repo::new();
    r.git(&["branch", "yan"]);
    r.write("a.txt", "yeni\n");
    let main = r.commit("ana");
    r.git(&["switch", "-q", "yan"]);
    // No commit is made, so nobody has to be named and nothing staged is in the way.
    r.git(&["config", "--unset", "user.email"]);
    r.git(&["config", "user.useConfigOnly", "true"]);
    r.write("alt/b.txt", "benim\n");
    r.git(&["add", "-A"]);
    take(&r, Source::Main).unwrap();
    assert_eq!((r.head(), r.read("a.txt")), (main, "yeni\n".into()));
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), "alt/b.txt");
}

#[test]
fn a_conflict_waits_to_be_solved() {
    let r = torn();
    let before = r.head();
    let done = take(&r, Source::Main).unwrap();
    assert!(done.halted);
    assert_eq!(
        done.message,
        "main dalıyla çakışma var: a.txt. Çözünce birleştirmeyi bitir."
    );
    assert_eq!(halted(&r), Some(Operation::Merge));
    refused(&r, "birleştirme");
    let quit = GiveUp::prepare(&r.dir).unwrap();
    quit.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!((r.head(), halted(&r)), (before, None));

    r.git(&["config", "rerere.enabled", "true"]);
    r.git(&["config", "rerere.autoUpdate", "true"]);
    assert!(take(&r, Source::Main).unwrap().halted);
    r.write("a.txt", "bir\niki\nana ve yan\n");
    solve(&r.dir, "a.txt").unwrap();
    let finish = Finish::prepare(&r.dir).unwrap();
    finish.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(parents(&r), 2);
    assert_eq!(
        r.git(&["log", "-1", "--format=%B"]),
        "Merge branch 'main' into yan"
    );

    // Git still knows how that was solved, and does not commit it by itself.
    r.git(&["reset", "-q", "--hard", "HEAD~1"]);
    let done = take(&r, Source::Main).unwrap();
    assert!(
        done.halted && done.message.contains("daha önce yaptığın gibi"),
        "{done:?}"
    );
    assert_eq!(r.read("a.txt"), "bir\niki\nana ve yan\n");
    let finish = Finish::prepare(&r.dir).unwrap();
    finish.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!((halted(&r), parents(&r)), (None, 2));
}

#[test]
fn nothing_of_the_user_is_written_over() {
    let r = apart();
    r.write("a.txt", "benim\n");
    let before = r.state().1;
    let said = take(&r, Source::Main).unwrap_err();
    assert!(
        said.message.contains("üzerine yazılacaktı: a.txt."),
        "{said:?}"
    );
    assert_eq!((r.state().1, r.read("a.txt")), (before, "benim\n".into()));
    r.git(&["add", "a.txt"]);
    refused(
        &r,
        "Hazırlanmış ama commit edilmemiş değişiklikler var: a.txt.",
    );
    r.git(&["reset", "-q", "--hard"]);

    // Git would spare the first one only.
    for ignored in [false, true] {
        if ignored {
            r.write(".git/info/exclude", "ana.txt\n");
        }
        r.write("ana.txt", "benim\n");
        refused(&r, "üzerine yazılacaktı: ana.txt.");
        assert_eq!(r.read("ana.txt"), "benim\n");
        r.remove("ana.txt");
        r.write("ana.txt/benim.txt", "benim\n");
        refused(&r, "üzerine yazılacaktı: ana.txt/benim.txt.");
        fs::remove_dir_all(r.path("ana.txt")).unwrap();
    }
    // An empty folder holds nothing.
    fs::create_dir(r.path("ana.txt")).unwrap();
    take(&r, Source::Main).unwrap();
    assert_eq!(r.read("ana.txt"), "ana\n");
}

#[test]
fn files_that_git_knows_may_give_way() {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "yan"]);
    r.write("yan.txt", "yan\n");
    r.commit("yan");
    r.git(&["switch", "-q", "main"]);
    // A file becomes a folder, and a folder becomes a file.
    r.git(&["rm", "-q", "a.txt", "alt/b.txt"]);
    r.write("a.txt/yeni.txt", "yeni\n");
    r.write("alt", "dosya\n");
    r.commit("ana");
    r.git(&["switch", "-q", "yan"]);
    take(&r, Source::Main).unwrap();
    assert_eq!(r.git(&["ls-files"]), "a.txt/yeni.txt\nalt\nyan.txt");
    assert_eq!(
        (r.read("a.txt/yeni.txt"), r.read("alt")),
        ("yeni\n".into(), "dosya\n".into())
    );

    // The same file under another name, on a disk that takes both for one.
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "yan"]);
    r.write("yan.txt", "yan\n");
    r.commit("yan");
    r.git(&["switch", "-q", "main"]);
    r.git(&["mv", "a.txt", "A.txt"]);
    r.commit("ana");
    r.git(&["switch", "-q", "yan"]);
    take(&r, Source::Main).unwrap();
    assert_eq!(r.git(&["ls-files"]), "A.txt\nalt/b.txt\nyan.txt");
    assert_eq!(r.git(&["status", "--porcelain"]), "");
}

#[test]
fn own_settings_do_not_change_what_was_asked_for() {
    let r = apart();
    r.git(&["config", "merge.ff", "only"]);
    let options = "--squash --no-commit --no-ff --log";
    r.git(&["config", "branch.yan.mergeOptions", options]);
    r.git(&["config", "merge.autoStash", "true"]);
    r.write("alt/b.txt", "benim\n");
    take(&r, Source::Main).unwrap();
    assert_eq!((parents(&r), halted(&r)), (2, None));
    assert_eq!(r.read("alt/b.txt"), "benim\n");
    assert_eq!(r.git(&["stash", "list"]), "");
}

#[test]
fn a_merge_that_cannot_work_is_refused_before_anything_changes() {
    let r = apart();
    r.git(&["config", "--unset", "user.email"]);
    r.git(&["config", "user.useConfigOnly", "true"]);
    refused(&r, "Git senin adını ve e-postanı bilmiyor");
    r.git(&["switch", "-q", "main"]);
    refused(&r, "Zaten main dalındasın");
    r.git(&["switch", "-q", "--detach"]);
    refused(&r, "HEAD hiçbir dalda değil");
    r.git(&["switch", "-q", "--orphan", "boş"]);
    refused(&r, "henüz commit yok");
    r.git(&["config", "user.email", "x@example.invalid"]);
    r.write("z.txt", "z\n");
    r.commit("ayrı");
    refused(&r, "ortak bir geçmişi yok");
    r.git(&["branch", "-m", "main", "gövde"]);
    refused(&r, "ana dalı bulunamadı");
}

#[test]
fn a_hook_can_refuse_and_the_merge_waits() {
    let r = apart();
    r.hook("pre-merge-commit", "echo olmaz; exit 1");
    let said = take(&r, Source::Main).unwrap_err();
    assert!(
        said.message.starts_with("pre-merge-commit hook’u"),
        "{said:?}"
    );
    assert!(said.output.contains("olmaz"));
    assert_eq!(halted(&r), Some(Operation::Merge));
    let finish = Finish::prepare(&r.dir).unwrap();
    finish.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!((parents(&r), halted(&r)), (2, None));
}

#[cfg(unix)]
#[test]
fn a_merge_that_was_stopped_leaves_nothing_behind() {
    for hook in ["pre-merge-commit", "commit-msg", "post-merge"] {
        let r = apart();
        r.write("alt/b.txt", "benim\n");
        r.write("not.txt", "not\n");
        let status = |r: &Repo| r.git(&["status", "--porcelain", "-uall"]);
        let (before, now) = (r.head(), status(&r));
        r.hook(hook, "sleep 1000");
        let stop = AtomicBool::new(false);
        let merge = Merge::prepare(&r.dir, Source::Main).unwrap();
        // Too early: half of the files would be new.
        stop.store(true, Ordering::Relaxed);
        let started = Instant::now();
        let ended = merge.run(&mut |_| {}, &stop);
        assert!(started.elapsed().as_secs() < 60, "{hook}");
        assert_eq!(halted(&r), None, "{hook}");
        assert_eq!(status(&r), now, "{hook}");
        assert_eq!(r.read("alt/b.txt"), "benim\n");
        if hook == "post-merge" {
            let words = "main dalından 1 commit alındı.\nSonraki hook durduruldu.";
            assert_eq!(ended.unwrap().message, words);
            assert_eq!(parents(&r), 2);
            continue;
        }
        let words = "Birleştirme durduruldu. Dosyaların önceki halinde.";
        assert_eq!(ended.unwrap_err().message, words, "{hook}");
        assert_eq!((r.head(), r.path("ana.txt").exists()), (before, false));
    }
    // A hook that has changed what came in: that is not thrown away.
    let r = apart();
    let edit = "echo hook >> ana.txt; echo değişti; sleep 1000";
    r.hook("pre-merge-commit", edit);
    let stop = AtomicBool::new(false);
    let merge = Merge::prepare(&r.dir, Source::Main).unwrap();
    let mut heard = |step: Step| {
        if step.line == "değişti" {
            stop.store(true, Ordering::Relaxed)
        }
    };
    let said = merge.run(&mut heard, &stop).unwrap_err();
    // Whether the hook or Git ends first is chance. After its hook, Git still writes down
    // that a merge is open, and then the merge can be given up as a whole.
    let words = match halted(&r) {
        Some(_) => "İşlem yarım duruyor",
        None => "dosyalarda kaldı",
    };
    assert!(said.message.contains(words), "{said:?}");
    assert_eq!(r.read("ana.txt"), "ana\nhook\n");
}

#[test]
fn a_branch_that_went_apart_from_its_remote_takes_that_one_too() {
    let r = Repo::new();
    refused(&r, "Zaten main dalındasın");
    let none = Merge::prepare(&r.dir, Source::Upstream).unwrap_err();
    assert_eq!(none, "Bu dal başka bir dalı izlemiyor.");
    r.origin();
    r.git(&["push", "-q", "-u", "origin", "main"]);
    let other = r.colleague();
    other.write("onlar.txt", "onlar\n");
    other.commit("onlar");
    other.git(&["push", "-q"]);
    r.write("biz.txt", "biz\n");
    r.commit("biz");
    // Nobody is asked: only what was fetched before counts.
    let none = Merge::prepare(&r.dir, Source::Upstream).unwrap_err();
    assert!(
        none.contains("origin/main dalında bu dalda olmayan commit yok"),
        "{none}"
    );
    r.git(&["fetch", "-q"]);
    let done = take(&r, Source::Upstream).unwrap();
    assert_eq!(done.message, "origin/main dalından 1 commit alındı.");
    let title = r.git(&["log", "-1", "--format=%s"]);
    assert_eq!(title, "Merge remote-tracking branch 'origin/main'");
    r.git(&["push", "-q"]);

    // The main branch of the remote is ahead of the own one, so it is taken from there.
    other.git(&["pull", "-q"]);
    other.write("yine.txt", "yine\n");
    other.commit("yine");
    other.git(&["push", "-q"]);
    r.git(&["switch", "-q", "-c", "yan"]);
    r.write("yan.txt", "yan\n");
    r.commit("yan");
    r.git(&["fetch", "-q"]);
    // Not every Git version records origin/HEAD on fetch after a remote was added.
    r.git(&["remote", "set-head", "origin", "main"]);
    let done = take(&r, Source::Main).unwrap();
    assert_eq!(done.message, "origin/main dalından 1 commit alındı.");
    assert_eq!(r.read("yine.txt"), "yine\n");
    let title = r.git(&["log", "-1", "--format=%s"]);
    assert_eq!(title, "Merge remote-tracking branch 'origin/main' into yan");
}

#[test]
fn any_other_branch_of_this_computer_can_be_picked() {
    let r = apart();
    // Another folder has it open, and its name looks like that of one from a remote.
    let copy = r.beside("kopya");
    let path = copy.to_str().unwrap();
    r.git(&["worktree", "add", "-q", "-b", "origin/iş", path, "main~1"]);
    let there = |args: &[&str]| r.git(&[&["-C", path], args].concat());
    fs::write(copy.join("is.txt"), "iş\n").unwrap();
    there(&["add", "-A"]);
    there(&["commit", "-qm", "iş"]);
    let before = there(&["status", "--porcelain=v2", "--branch"]);

    let merge = Merge::prepare(&r.dir, picked("refs/heads/origin/iş")).unwrap();
    assert_eq!((&*merge.name, &*merge.branch), ("origin/iş", "yan"));
    assert_eq!((merge.total, &*merge.commits[0]), (1, "iş"));
    let done = merge.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(done.message, "origin/iş dalından 1 commit alındı.");
    let title = r.git(&["log", "-1", "--format=%B"]);
    assert_eq!(title, "Merge branch 'origin/iş' into yan");
    // Nothing of the main branch has come along, and the other folder is as it was.
    assert_eq!(r.git(&["ls-files"]), "a.txt\nalt/b.txt\nis.txt\nyan.txt");
    assert_eq!(there(&["status", "--porcelain=v2", "--branch"]), before);
    let none = "origin/iş dalında bu dalda olmayan commit yok.";
    refuses(&r, picked("refs/heads/origin/iş"), none);
}

#[test]
fn a_picked_branch_of_a_remote_is_taken_as_it_is_known_here() {
    let r = apart();
    r.origin();
    r.git(&["push", "-q", "origin", "main"]);
    let other = r.colleague();
    other.git(&["switch", "-q", "-c", "iş"]);
    other.write("is.txt", "iş\n");
    other.commit("iş");
    other.git(&["push", "-q", "-u", "origin", "iş"]);
    r.git(&["fetch", "-q"]);
    other.write("is.txt", "sonra\n");
    other.commit("sonra");
    other.git(&["push", "-q"]);
    // The own branch of that name is another one.
    r.git(&["branch", "--no-track", "iş", "yan"]);
    let none = "iş dalında bu dalda olmayan commit yok.";
    refuses(&r, picked("refs/heads/iş"), none);

    let there = r.git(&["ls-remote", "origin"]);
    let merge = Merge::prepare(&r.dir, picked("refs/remotes/origin/iş")).unwrap();
    assert_eq!(merge.commits, ["iş", "ana"]);
    let done = merge.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(done.message, "origin/iş dalından 2 commit alındı.");
    let title = r.git(&["log", "-1", "--format=%s"]);
    assert_eq!(title, "Merge remote-tracking branch 'origin/iş' into yan");
    // Nothing was fetched for it and nothing sent.
    assert_eq!(r.read("is.txt"), "iş\n");
    assert_eq!(r.git(&["ls-remote", "origin"]), there);
}

#[test]
fn a_picked_name_is_never_read_as_something_else() {
    let r = apart();
    // Git makes no such branch by itself, but a repository can hold one.
    r.git(&["update-ref", "refs/heads/--abort", "main"]);
    let done = take(&r, picked("refs/heads/--abort")).unwrap();
    assert_eq!(done.message, "--abort dalından 1 commit alındı.");
    let title = r.git(&["log", "-1", "--format=%s"]);
    assert_eq!(title, "Merge branch '--abort' into yan");

    // For Git alone a tag comes before a branch of the same name.
    let r = apart();
    r.git(&["tag", "iş", "main"]);
    r.git(&["branch", "iş", "yan"]);
    let none = "iş dalında bu dalda olmayan commit yok.";
    refuses(&r, picked("refs/heads/iş"), none);

    // Git would find a commit for some of these, and take others for a pattern or an option.
    r.git(&["branch", "klasör/iş", "main"]);
    let id = r.git(&["rev-parse", "main"]);
    for name in [
        "yok",
        "klasör",
        "main~0",
        "main^{commit}",
        "ma*",
        "../tags/iş",
    ] {
        let words = format!("{name} dalı artık yok. Listeyi yenile.");
        refuses(&r, picked(&format!("refs/heads/{name}")), &words);
    }
    for name in [
        "refs/remotes/origin/main",
        "refs/tags/iş",
        "main",
        "HEAD",
        &id,
    ] {
        refuses(&r, picked(name), "dalı artık yok. Listeyi yenile.");
    }
    refuses(&r, picked("--all"), "--all dalı artık yok.");
}

#[test]
fn a_picked_branch_has_to_be_another_one_and_stay_as_it_was() {
    let r = apart();
    let own = "Zaten yan dalındasın. Birleştirmek için başka bir dal seç.";
    refuses(&r, picked("refs/heads/yan"), own);

    r.git(&["branch", "iş", "main"]);
    let prepare = || Merge::prepare(&r.dir, picked("refs/heads/iş")).unwrap();
    let run = |merge: Merge| {
        let ended = merge.run(&mut |_| {}, &AtomicBool::new(false));
        ended.unwrap_err().message
    };
    let before = r.head();
    let merge = prepare();
    let more = ["commit-tree", "-p", "iş", "-m", "sonra", "iş^{tree}"];
    r.git(&["update-ref", "refs/heads/iş", &r.git(&more)]);
    assert_eq!(run(merge), CHANGED);
    let merge = prepare();
    r.git(&["branch", "-q", "-D", "iş"]);
    assert_eq!(run(merge), "iş dalı artık yok. Listeyi yenile.");
    assert_eq!((r.head(), halted(&r)), (before, None));
}

#[test]
fn a_conflict_with_a_picked_branch_waits_as_well() {
    let r = torn();
    r.git(&["branch", "iş", "main"]);
    let before = r.head();
    let done = take(&r, picked("refs/heads/iş")).unwrap();
    assert!(done.halted);
    assert_eq!(
        done.message,
        "iş dalıyla çakışma var: a.txt. Çözünce birleştirmeyi bitir."
    );
    assert_eq!(halted(&r), Some(Operation::Merge));
    let quit = GiveUp::prepare(&r.dir).unwrap();
    quit.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!((r.head(), halted(&r)), (before, None));
}

#[test]
fn a_branch_that_moves_meanwhile_is_not_merged() {
    let r = apart();
    let merge = Merge::prepare(&r.dir, Source::Main).unwrap();
    r.write("yan.txt", "yan 2\n");
    let now = r.commit("yan 2");
    let said = merge.run(&mut |_| {}, &AtomicBool::new(false)).unwrap_err();
    assert_eq!((said.message.as_str(), r.head()), (CHANGED, now));
    take(&r, Source::Main).unwrap();
    let ready = Land::prepare(&r.dir).unwrap();
    r.write("yan.txt", "yan 3\n");
    r.commit("yan 3");
    let said = ready.run(&mut |_| {}, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(said.message, CHANGED);
    assert_eq!(r.git(&["log", "-1", "--format=%s", "main"]), "ana");
}

#[test]
fn the_main_branch_moves_forward_where_it_is_open_nowhere() {
    let r = apart();
    let said = Land::prepare(&r.dir).unwrap_err();
    assert!(
        said.starts_with("main dalında bu dalda olmayan 1 commit var."),
        "{said}"
    );
    take(&r, Source::Main).unwrap();
    r.write("alt/b.txt", "benim\n");
    let before = r.git(&["status", "--porcelain"]);
    let ready = Land::prepare(&r.dir).unwrap();
    assert_eq!((&*ready.main, &ready.home, ready.total), ("main", &None, 2));
    assert_eq!(ready.commits[1], "yan");
    let done = land(&r.dir).unwrap();
    assert_eq!(done.message, "2 commit main dalına birleştirildi.");
    assert_eq!(r.git(&["rev-parse", "main"]), r.head());
    assert_eq!(r.git(&["status", "--porcelain"]), before);
    assert_eq!(r.git(&["symbolic-ref", "--short", "HEAD"]), "yan");
    let log = r.git(&["reflog", "-1", "--format=%gs", "main"]);
    assert_eq!(log, "merge yan: Fast-forward");
    let said = Land::prepare(&r.dir).unwrap_err();
    assert_eq!(said, "main dalında bu dalın bütün commit’leri var.");
}

#[test]
fn the_folder_of_the_main_branch_gets_the_files() {
    let r = Repo::new();
    let copy = r.beside("kopya ışığı");
    let path = copy.to_str().unwrap();
    r.git(&["worktree", "add", "-q", "-b", "yan", path]);
    let there = |args: &[&str]| r.git(&[&["-C", path], args].concat());
    fs::write(copy.join("yan.txt"), "yan\n").unwrap();
    there(&["add", "-A"]);
    there(&["commit", "-qm", "yan"]);
    // Something of the user is in the way there, also when nothing ignores it.
    r.write(".git/info/exclude", "yan.txt\n");
    r.write("yan.txt", "benim\n");
    let before = r.state().1;
    let said = land(&copy).unwrap_err();
    // The diagnostic quotes the folder as Git spells it, with slashes on Windows too.
    let folder = r.git(&["rev-parse", "--show-toplevel"]);
    assert_eq!(Path::new(&folder), r.dir);
    let start = format!("main dalı {folder} klasöründe açık. ");
    assert!(said.message.starts_with(&start), "{said:?}");
    assert!(
        said.message.contains("üzerine yazılacaktı: yan.txt."),
        "{said:?}"
    );
    assert_eq!((r.state().1, r.read("yan.txt")), (before, "benim\n".into()));
    r.remove("yan.txt");

    // Other changes there stay.
    r.write("a.txt", "benim\n");
    let ready = Land::prepare(&copy).unwrap();
    assert_eq!(ready.home.as_deref(), Some(&*r.dir));
    let done = ready.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(done.message, "1 commit main dalına birleştirildi.");
    assert_eq!(
        (r.read("yan.txt"), r.read("a.txt")),
        ("yan\n".into(), "benim\n".into())
    );
    assert_eq!(r.head(), there(&["rev-parse", "HEAD"]));
    let log = r.git(&["reflog", "-1", "--format=%gs"]);
    assert_eq!(log, "merge yan: Fast-forward");
}

#[test]
fn a_main_branch_that_is_busy_elsewhere_is_left_alone() {
    let r = torn();
    take(&r, Source::Main).unwrap_or_else(|e| panic!("{e:?}"));
    r.write("a.txt", "bir\niki\nana ve yan\n");
    solve(&r.dir, "a.txt").unwrap();
    let finish = Finish::prepare(&r.dir).unwrap();
    finish.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
    r.git(&["branch", "eski", "yan~2"]);
    let copy = r.beside("başka");
    let path = copy.to_str().unwrap();
    r.git(&["worktree", "add", "-q", path, "main"]);
    let there = |args: &[&str]| r.try_git(&[&["-C", path], args].concat());
    // Main goes onto a commit that has another a.txt, and stops there.
    r.git(&["branch", "öbür", "yan^1"]);
    assert!(there(&["rebase", "öbür"]).is_err());
    let main = r.git(&["rev-parse", "main"]);
    let said = Land::prepare(&r.dir).unwrap_err();
    assert!(
        said.contains("main dalında yarım kalmış bir rebase var"),
        "{said}"
    );
    there(&["rebase", "--abort"]).unwrap();

    // Something is half done in its folder.
    assert!(there(&["merge", "öbür"]).is_err());
    let said = Land::prepare(&r.dir).unwrap_err();
    assert!(
        said.starts_with("main dalı ") && said.contains("birleştirme"),
        "{said}"
    );
    there(&["merge", "--abort"]).unwrap();
    assert_eq!(r.git(&["rev-parse", "main"]), main);

    // The folder was thrown away without telling Git.
    fs::remove_dir_all(&copy).unwrap();
    let said = Land::prepare(&r.dir).unwrap_err();
    assert!(said.contains("git worktree prune"), "{said}");
    r.git(&["worktree", "prune"]);
    land(&r.dir).unwrap();
    assert_eq!(r.git(&["rev-parse", "main"]), r.head());
}

#[test]
fn without_a_main_branch_here_there_is_nothing_to_move() {
    let r = apart();
    r.origin();
    r.git(&["push", "-q", "origin", "main"]);
    r.git(&["remote", "set-head", "origin", "main"]);
    take(&r, Source::Main).unwrap();
    r.git(&["branch", "-D", "main"]);
    let said = Land::prepare(&r.dir).unwrap_err();
    assert!(said.contains("bu bilgisayarda yok"), "{said}");
}

#[test]
fn a_file_that_was_deleted_here_is_not_in_the_way() {
    let r = apart();
    r.git(&["rm", "-q", "alt/b.txt"]);
    r.commit("sil");
    // Git does not know it any more, and the other branch has not touched it.
    r.write("alt/b.txt", "benim\n");
    take(&r, Source::Main).unwrap();
    assert_eq!((parents(&r), halted(&r)), (2, None));
    assert_eq!(r.read("alt/b.txt"), "benim\n");
    assert_eq!(r.git(&["ls-files", "--", "alt"]), "");
}
