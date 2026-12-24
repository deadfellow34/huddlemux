use super::super::fixture::{Repo, same};
use super::super::status::{Change, status};
use super::*;
use std::fs;

fn names(r: &Repo) -> Vec<String> {
    let (list, _) = branches(&r.dir).unwrap();
    list.into_iter().map(|b| b.name).collect()
}
fn find(r: &Repo, name: &str) -> Branch {
    let (list, _) = branches(&r.dir).unwrap();
    let found = list.into_iter().find(|b| b.name == name);
    found.unwrap_or_else(|| panic!("{name} is missing"))
}
/// A commit with a time of its own, so that the order is certain.
fn commit_at(r: &Repo, message: &str, at: i64) {
    let mut git = super::super::bare(&r.dir);
    git.env("GIT_COMMITTER_DATE", format!("{at} +0300"));
    let args = ["commit", "-q", "--allow-empty", "-m", message];
    assert!(git.args(args).status().unwrap().success());
}
fn switch(r: &Repo, name: &str, create: bool) -> Result<String> {
    Switch::prepare(&r.path("alt"), name, create)?.apply()
}
fn current(r: &Repo) -> String {
    r.git(&["symbolic-ref", "--short", "HEAD"])
}
fn change<'a>(changes: &'a [Change], path: &str) -> &'a Change {
    changes.iter().find(|c| c.path == path).unwrap()
}

#[test]
fn the_list_is_ordered_and_leaves_out_followed_branches() {
    let r = Repo::new();
    assert_eq!(names(&r), ["main"]);
    let origin = r.origin();
    commit_at(&r, "ana", 3_000_000_000);
    r.git(&["push", "-q", "-u", "origin", "main"]);
    r.git(&["switch", "-q", "-c", "özellik/ışık"]);
    commit_at(&r, "\u{202e}Işık\u{7} \"yandı\"", 3_000_000_200);
    r.git(&["push", "-q", "-u", "origin", "özellik/ışık"]);
    r.git(&["switch", "-q", "-c", "yalnız-uzakta"]);
    commit_at(&r, "uzak", 3_000_000_100);
    r.git(&["push", "-q", "origin", "yalnız-uzakta"]);
    r.git(&["switch", "-q", "-c", "eski", "main"]);
    commit_at(&r, "eski", 2_000_000_000);
    r.git(&["branch", "-q", "-D", "yalnız-uzakta"]);
    r.git(&["remote", "set-head", "origin", "main"]);
    let side = r.beside("yan klasör");
    r.git(&["worktree", "add", "-q", side.to_str().unwrap(), "main"]);

    let (list, cut) = branches(&r.path("alt")).unwrap();
    assert!(!cut);
    let short = list.iter().map(|b| &*b.name).collect::<Vec<_>>();
    assert_eq!(
        short,
        ["özellik/ışık", "origin/yalnız-uzakta", "main", "eski"]
    );
    let light = &list[0];
    assert_eq!(light.subject, "Işık \"yandı\"");
    assert_eq!(light.at, 3_000_000_200);
    assert_eq!(light.upstream.as_deref(), Some("origin/özellik/ışık"));
    assert_eq!((light.current, light.default), (false, false));
    assert_eq!(list[1].remote.as_deref(), Some("origin"));
    assert!(list[2].default && same(list[2].worktree.as_ref().unwrap(), &side));
    assert!(list[3].current && list[3].worktree.is_none() && list[3].remote.is_none());

    // Without its remote a branch from there cannot be followed any more.
    r.git(&["config", "--remove-section", "remote.origin"]);
    assert_eq!(names(&r), ["özellik/ışık", "main", "eski"]);
    drop(origin);
}

#[test]
fn a_followed_branch_is_listed_when_it_has_something_else() {
    let r = Repo::new();
    r.origin();
    r.git(&["push", "-q", "-u", "origin", "main"]);
    r.git(&["push", "-q", "origin", "main:iş"]);
    assert_eq!(names(&r), ["main", "origin/iş"]);
    let far = find(&r, "origin/iş");
    assert!(!far.followed);
    assert_eq!(far.full(), "refs/remotes/origin/iş");
    assert_eq!(find(&r, "main").full(), "refs/heads/main");

    // Nobody would look for it under another name.
    r.git(&["branch", "-q", "--track", "başka", "origin/iş"]);
    assert_eq!(names(&r), ["başka", "main", "origin/iş"]);
    assert!(find(&r, "origin/iş").followed && !find(&r, "başka").followed);
    r.git(&["branch", "-q", "--track", "iş", "origin/iş"]);
    assert_eq!(names(&r), ["başka", "iş", "main"]);

    // The open one has all that it has sent, so that is news for the others only.
    commit_at(&r, "ana", 3_000_000_000);
    assert_eq!(names(&r), ["main", "başka", "iş"]);
    r.git(&["switch", "-q", "iş"]);
    assert_eq!(names(&r), ["main", "başka", "iş", "origin/main"]);
    let far = find(&r, "origin/main");
    assert!(far.followed && far.subject == "ilk");
    // Somebody else has gone on with the open one, and then it has as well.
    let more = ["commit-tree", "-p", "iş", "-m", "onlar", "iş^{tree}"];
    r.git(&["update-ref", "refs/remotes/origin/iş", &r.git(&more)]);
    assert!(find(&r, "origin/iş").followed);
    r.commit("biz");
    assert_eq!(find(&r, "origin/iş").subject, "onlar");
}

/// More branches than a list shows.
fn many(r: &Repo, prefix: &str) {
    let head = r.head();
    let lines = (0..BRANCHES + 5).map(|n| format!("create {prefix}/dal-{n} {head}\n"));
    let mut git = run::local(&r.dir);
    let input = lines.collect::<String>().into_bytes();
    let done = run::gather(git.args(["update-ref", "--stdin"]), input);
    assert_eq!(done.unwrap().code, Some(0));
}

#[test]
fn a_long_list_is_shortened() {
    let r = Repo::new();
    many(&r, "refs/remotes/origin");
    r.git(&["remote", "add", "origin", "/yok"]);
    let (list, cut) = branches(&r.dir).unwrap();
    assert_eq!((list.len(), cut), (BRANCHES + 1, true));
    many(&r, "refs/heads");
    // The current branch is always in the list, however old it is.
    let mut git = super::super::bare(&r.dir);
    git.env("GIT_COMMITTER_DATE", "1000000000 +0300");
    let amend = ["commit", "-q", "--amend", "--no-edit"];
    assert!(git.args(amend).status().unwrap().success());
    let (list, cut) = branches(&r.dir).unwrap();
    assert_eq!((list.len(), cut), (2 * BRANCHES + 1, true));
    let current = list.iter().filter(|b| b.current).collect::<Vec<_>>();
    assert_eq!((current.len(), &*current[0].name), (1, "main"));
}

#[test]
fn a_long_list_loses_nothing_because_of_a_follower() {
    let r = Repo::new();
    r.origin();
    // By date and name it comes after all the others here.
    r.git(&["branch", "zeytin"]);
    r.git(&["push", "-q", "-u", "origin", "zeytin"]);
    many(&r, "refs/heads");
    let (list, cut) = branches(&r.dir).unwrap();
    assert!(cut && !list.iter().any(|b| b.name == "zeytin"));
    // At least the one that it follows can still be found.
    assert!(find(&r, "origin/zeytin").followed);

    // Those that are followed take no room of the others.
    let r = Repo::new();
    many(&r, "refs/remotes/origin");
    r.git(&["remote", "add", "origin", "/yok"]);
    r.git(&["branch", "-q", "--track", "başka", "origin/dal-0"]);
    let (list, cut) = branches(&r.dir).unwrap();
    let mut far = list.iter().filter(|b| b.remote.is_some());
    assert_eq!(far.clone().filter(|b| !b.followed).count(), BRANCHES);
    assert!(cut && far.any(|b| b.followed && b.name == "origin/dal-0"));
}

#[test]
fn switching_takes_local_changes_along() {
    let r = Repo::new();
    r.git(&["branch", "yan"]);
    r.write("a.txt", "hazır\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", "hazır ve sonrası\n");
    r.write("yeni.txt", "x\n");
    let before = status(&r.dir).unwrap().changes;
    let plan = Switch::prepare(&r.dir, "yan", false).unwrap();
    assert_eq!(plan.title(), "yan dalına geç");
    assert!(plan.detail().contains("Şimdiki dal · main\nHedef · yan"));
    assert_eq!(plan.apply().unwrap(), "yan dalına geçildi.");
    assert_eq!(current(&r), "yan");
    assert_eq!(status(&r.dir).unwrap().changes, before);
    assert_eq!(
        switch(&r, "yeni/dal", true).unwrap(),
        "yeni/dal dalı açıldı."
    );
    assert_eq!(current(&r), "yeni/dal");
    assert_eq!(status(&r.dir).unwrap().changes, before);
    assert_eq!(r.git(&["show", ":a.txt"]), "hazır");
    r.git(&["switch", "-q", "-"]);
    assert_eq!(current(&r), "yan");
}

#[test]
fn a_switch_never_overwrites_a_file() {
    let r = Repo::new();
    r.write(".gitignore", "*.log\n");
    r.commit("kurallar");
    r.git(&["switch", "-q", "-c", "yan"]);
    r.write("a.txt", "yandaki\n");
    r.write("yeni ş.txt", "yandaki\n");
    r.write("gizli.log", "yandaki\n");
    r.write("klasör/iç.txt", "yandaki\n");
    r.git(&["add", "-f", "gizli.log"]);
    r.commit("yan");
    r.git(&["switch", "-q", "main"]);
    for name in ["a.txt", "yeni ş.txt", "gizli.log", "klasör"] {
        r.write(name, "tek kopya\n");
        let before = r.state();
        let error = switch(&r, "yan", false).unwrap_err();
        assert!(
            error.starts_with("Dalın ve dosyaların aynı kaldı"),
            "{error}"
        );
        assert!(
            error.contains(&format!("yazılacaktı: {name}. Önce")),
            "{error}"
        );
        assert_eq!(r.state(), before);
        assert_eq!(r.read(name), "tek kopya\n");
        if name == "a.txt" {
            r.git(&["checkout", "-q", "--", name]);
        } else {
            r.remove(name);
        }
    }
    switch(&r, "yan", false).unwrap();
    assert_eq!(r.read("gizli.log"), "yandaki\n");
}

#[test]
fn a_switch_that_ends_halfway_says_so() {
    let r = Repo::new();
    r.write(".gitattributes", "*.bin filter=bozuk\n");
    r.write("b.bin", "bir\n");
    r.commit("ikili");
    r.git(&["switch", "-q", "-c", "yan"]);
    r.write("a.txt", "yandaki\n");
    r.write("b.bin", "yandaki\n");
    r.commit("yan");
    r.git(&["switch", "-q", "main"]);
    // What Git LFS does when it cannot download a file: the ones before it are written already.
    for (name, value) in [("clean", "cat"), ("smudge", "false"), ("required", "true")] {
        r.git(&["config", &format!("filter.bozuk.{name}"), value]);
    }
    let error = switch(&r, "yan", false).unwrap_err();
    assert!(error.contains("bazıları değişmiş olabilir"), "{error}");
    assert!(error.contains("external filter"), "{error}");
    assert!(!error.contains("aynı kaldı"), "{error}");
    assert_eq!((&*current(&r), &*r.read("a.txt")), ("main", "yandaki\n"));

    // Without that setting Git goes on and only complains.
    r.git(&["config", "filter.bozuk.required", "false"]);
    r.git(&["checkout", "-q", "--", "."]);
    let done = switch(&r, "yan", false).unwrap();
    assert!(
        done.starts_with("yan dalına geçildi. Ama") && done.contains("external filter"),
        "{done}"
    );
}

#[test]
fn a_branch_of_a_remote_gets_a_local_one_that_follows_it() {
    let r = Repo::new();
    let origin = r.origin();
    r.git(&["push", "-q", "-u", "origin", "main"]);
    let other = r.colleague();
    other.git(&["switch", "-q", "-c", "deneme/ı"]);
    other.write("c.txt", "c\n");
    let tip = other.commit("arkadaştan");
    other.git(&["push", "-q", "origin", "deneme/ı"]);
    r.git(&["fetch", "-q"]);
    assert_eq!(
        find(&r, "origin/deneme/ı").remote.as_deref(),
        Some("origin")
    );
    // Whoever owns a remote chooses the name of the branch that a clone starts on.
    r.git(&["branch", "x\u{202e}y"]);
    let plan = Switch::prepare(&r.dir, "x\u{202e}y", false).unwrap();
    assert_eq!(plan.title(), "x y dalına geç");
    assert_eq!(plan.apply().unwrap(), "x y dalına geçildi.");
    switch(&r, "main", false).unwrap();
    // A setting that would make Git pick something by itself.
    r.git(&["config", "checkout.defaultRemote", "yok"]);
    let plan = Switch::prepare(&r.dir, "origin/deneme/ı", false).unwrap();
    assert_eq!(plan.title(), "deneme/ı dalına geç");
    assert_eq!(plan.apply().unwrap(), "deneme/ı dalına geçildi.");
    assert_eq!((current(&r), r.head()), ("deneme/ı".into(), tip));
    let s = status(&r.dir).unwrap();
    assert_eq!(s.upstream.as_deref(), Some("origin/deneme/ı"));
    assert_eq!(names(&r).iter().filter(|n| n.contains("deneme")).count(), 1);

    // An old list may still offer it. Then the local branch is meant.
    assert!(
        switch(&r, "origin/deneme/ı", false)
            .unwrap_err()
            .contains("Zaten deneme/ı")
    );
    switch(&r, "main", false).unwrap();
    assert_eq!(
        switch(&r, "origin/deneme/ı", false).unwrap(),
        "deneme/ı dalına geçildi."
    );
    assert!(
        switch(&r, "origin/main", false)
            .unwrap()
            .starts_with("main")
    );
    r.git(&["branch", "--unset-upstream", "deneme/ı"]);
    let error = switch(&r, "origin/deneme/ı", false).unwrap_err();
    assert!(error.contains("adında başka bir dal zaten var"), "{error}");
    drop(origin);
}

#[test]
fn a_switch_is_refused_with_the_reason() {
    let r = Repo::new();
    r.git(&["branch", "yan"]);
    let error = |name: &str, create: bool| switch(&r, name, create).unwrap_err();
    assert!(error("main", false).contains("Zaten main"));
    assert!(error("yok", false).contains("yok adında bir dal yok"));
    assert!(error("ya*", false).contains("bir dal yok"));
    assert!(error("-f", false).contains("bir dal yok"));
    assert!(error("HEAD~0", false).contains("bir dal yok"));
    assert!(error("yan", true).contains("zaten var"));
    assert!(error("-yan", true).contains("dal adı olamaz"));
    if r.try_git(&["config", "--get", "core.ignoreCase"])
        .is_ok_and(|v| v == "true")
    {
        assert!(error("YAN", true).contains("yan adında bir dal zaten var"));
        r.git(&["branch", "Kutu/iç"]);
        assert!(error("kutu", true).contains("Kutu/iç dalı varken kutu açılamaz"));
        assert!(error("KUTU/iç/alt", true).contains("Kutu/iç dalı varken"));
    }
    // `git switch -Cyan` would move the branch `yan` here and lose what it holds.
    r.git(&["update-ref", "refs/heads/-Cyan", "HEAD"]);
    let text = error("-Cyan", false);
    assert!(text.contains("git branch -m -- -Cyan YENİ_AD"), "{text}");
    r.git(&["branch", "-m", "--", "-Cyan", "düzeltildi"]);

    let side = r.beside("yan klasör");
    r.git(&["worktree", "add", "-q", side.to_str().unwrap(), "yan"]);
    let text = error("yan", false);
    assert!(
        text.contains("yan klasör") && text.contains("O klasörü aç"),
        "{text}"
    );
    fs::remove_dir_all(&side).unwrap();
    assert!(error("yan", false).contains("git worktree prune"));
    r.git(&["worktree", "prune"]);

    let plan = Switch::prepare(&r.dir, "yan", false).unwrap();
    r.commit("araya giren");
    assert!(plan.apply().unwrap_err().contains("bu arada değişti"));

    // Without a branch the way back to these commits would be lost.
    r.git(&["switch", "-q", "--detach"]);
    let lost = r.commit("sahipsiz");
    let text = error("main", false);
    assert!(
        text.contains(short(&lost)) && text.contains("yeni bir dal aç"),
        "{text}"
    );
    switch(&r, "sahipli", true).unwrap();
    switch(&r, "main", false).unwrap();
    assert_eq!(r.git(&["rev-parse", "sahipli"]), lost);

    r.write("a.txt", "x\n");
    r.commit("x");
    r.git(&["switch", "-q", "-c", "çakışan", "HEAD~2"]);
    r.write("a.txt", "y\n");
    r.commit("y");
    assert!(r.try_git(&["merge", "main"]).is_err());
    let text = error("main", false);
    assert!(text.contains("yarım kalmış bir birleştirme"), "{text}");
}

#[test]
fn an_unborn_branch_and_a_failing_hook() {
    let r = Repo::empty();
    fs::create_dir(r.path("alt")).unwrap();
    r.write("a.txt", "x\n");
    assert_eq!(switch(&r, "başka", true).unwrap(), "başka dalı açıldı.");
    assert_eq!(current(&r), "başka");
    r.commit("ilk");
    r.hook("post-checkout", "echo 'kurulum olmadı' >&2; exit 1");
    let done = switch(&r, "yeni", true).unwrap();
    assert!(
        done.starts_with("yeni dalı açıldı. Ama sonrasında"),
        "{done}"
    );
    assert!(done.contains("kurulum olmadı"));
    assert_eq!(current(&r), "yeni");
}

#[test]
fn a_new_branch_keeps_every_state_of_a_file() {
    let r = Repo::new();
    r.git(&["mv", "a.txt", "c.txt"]);
    r.git(&["rm", "-q", "--cached", "alt/b.txt"]);
    switch(&r, "yeni", true).unwrap();
    let s = status(&r.dir).unwrap();
    assert_eq!(change(&s.changes, "c.txt").from, "a.txt");
    assert_eq!(change(&s.changes, "alt/b.txt").kind, Kind::Deleted);
}

#[test]
fn a_branch_that_is_rebased_elsewhere_is_not_opened_here() {
    let r = Repo::new();
    r.git(&["branch", "yan"]);
    let side = r.beside("yan klasör");
    r.git(&["worktree", "add", "-q", side.to_str().unwrap(), "yan"]);
    let inside = |args: &[&str]| r.try_git(&[&["-C", side.to_str().unwrap()], args].concat());
    fs::write(side.join("a.txt"), "yan\n").unwrap();
    inside(&["commit", "-qam", "yan"]).unwrap();
    r.write("a.txt", "ana\n");
    r.commit("ana");
    // The rebase stops at a conflict. Its work tree is on no branch then, but needs this one.
    assert!(inside(&["rebase", "-q", "main"]).is_err());
    let before = r.state();
    let error = switch(&r, "yan", false).unwrap_err();
    assert!(
        error.starts_with("yan dalı başka bir çalışma ağacında açık")
            && error.contains("yan klasör"),
        "{error}"
    );
    assert_eq!(r.state(), before);
}

#[cfg(unix)]
#[test]
fn an_error_names_the_real_reason() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    r.git(&["branch", "yan"]);
    let mode = |mode| {
        for name in [".git", ".git/refs/heads"] {
            fs::set_permissions(r.path(name), fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    mode(0o555);
    // Root may write everywhere.
    let bound = fs::write(r.path(".git/deneme"), "").is_err();
    let ends = [("yan", false), ("yeni", true)].map(|(name, new)| switch(&r, name, new));
    mode(0o755);
    if bound {
        for end in ends {
            let error = end.unwrap_err();
            assert!(error.contains(".git klasörünün izinlerini"), "{error}");
        }
    }
    // A leftover of the branch alone. No file was touched for a new branch.
    r.write(".git/refs/heads/yeni.lock", "");
    let error = switch(&r, "yeni", true).unwrap_err();
    assert!(
        error.starts_with("Git deposunu şu an başka bir işlem"),
        "{error}"
    );
    // Here the files are already those of the other branch.
    r.write(".git/HEAD.lock", "");
    let error = switch(&r, "yan", false).unwrap_err();
    assert!(error.contains("bazıları değişmiş olabilir"), "{error}");
}
