//! Hooks, signing and requests to stop.
use super::*;
#[cfg(unix)]
use std::{sync::atomic::Ordering, time::Instant};

#[test]
fn a_failing_hook_leaves_index_branch_and_history_as_they_were() {
    let r = Repo::new();
    r.hook(
        "pre-commit",
        "printf '\\033[31mTürkçe hata: ğüşiöç\\033[0m\\n' >&2; echo https://ali:gizli@ornek.test/x; exit 3",
    );
    r.write("a.txt", "x\n");
    r.write("yeni.txt", "x\n");
    r.write("alt/b.txt", "hazır\n");
    r.git(&["add", "alt/b.txt"]);
    // Git would store the index in another form the next time it writes it.
    #[cfg(unix)]
    r.git(&["config", "core.untrackedCache", "true"]);
    let before = r.state();
    for branch in [None, Some("yeni/dal")] {
        let plan = prepare(&r, "olmaz", &["a.txt", "yeni.txt"], branch).unwrap();
        let (end, steps) = finish(plan);
        let failure = end.unwrap_err();
        assert!(
            failure.message.starts_with("pre-commit hook’u"),
            "{failure:?}"
        );
        assert_eq!(failure.output, "Türkçe hata: ğüşiöç\nhttps://ornek.test/x");
        assert!(steps.iter().all(|s| !s.line.contains('\u{1b}')));
        assert_eq!(r.state(), before, "{branch:?}");
    }
    // The usual surprise of an app that does not know the PATH of the terminal.
    r.hook(
        "pre-commit",
        "LC_ALL=C; export LC_ALL; ortak-boyle-program-yok",
    );
    let failure = finish(prepare(&r, "olmaz", &["a.txt"], None).unwrap()).0;
    let failure = failure.unwrap_err();
    assert!(failure.message.contains("programı bulamadı"), "{failure:?}");
    assert_eq!(r.state(), before);
    let hook = r.path(".git/hooks/pre-commit");
    let text = fs::read_to_string(&hook).unwrap();
    // Git for Windows can resolve an interpreter's basename on PATH.
    fs::write(
        &hook,
        text.replace("/bin/sh", "/yok/ortak-no-such-interpreter"),
    )
    .unwrap();
    let failure = finish(prepare(&r, "olmaz", &["a.txt"], None).unwrap()).0;
    let failure = failure.unwrap_err();
    assert!(failure.message.contains("programı bulamadı"), "{failure:?}");
    assert_eq!(r.state(), before);
    // From a detached HEAD there is no branch to go back to.
    r.git(&["switch", "-q", "--detach"]);
    let before = r.state();
    let plan = prepare(&r, "olmaz", &["a.txt"], Some("yeni/dal")).unwrap();
    assert!(finish(plan).0.is_err());
    assert_eq!(r.state(), before);
}

#[test]
fn a_hook_sees_the_new_branch_and_may_add_to_the_commit() {
    let r = Repo::new();
    r.write("alt/b.txt", "hazır\n");
    r.git(&["add", "alt/b.txt"]);
    r.hook(
        "pre-commit",
        "[ \"$(git symbolic-ref --short HEAD)\" = iş ] || exit 1
         [ \"$(git diff --cached --name-only -- '*.txt')\" = a.txt ] || exit 2
         echo düzenlendi >> a.txt
         echo üretilen > üretilen.txt
         echo atlanan > atlanan.txt
         git add a.txt üretilen.txt",
    );
    r.hook("commit-msg", "echo 'Ek: hook' >> \"$1\"");
    r.write("a.txt", "bir\n");
    let plan = prepare(&r, "iş", &["a.txt"], Some("iş")).unwrap();
    finish(plan).0.unwrap();
    assert_eq!(at_head(&r, "a.txt"), "bir\ndüzenlendi");
    assert_eq!(at_head(&r, "üretilen.txt"), "üretilen");
    assert_eq!(r.git(&["log", "-1", "--format=%B"]), "iş\nEk: hook");
    // The index follows the hook too. Only what the user staged is left, and what nobody added.
    assert_eq!(short_status(&r), "M  alt/b.txt\n?? atlanan.txt");
    // Also when the hook adds the same file with another content.
    r.write("alt/b.txt", "diskte\n");
    r.hook("pre-commit", "git add alt/b.txt");
    r.write("a.txt", "iki\n");
    commit(&r, "b de", &["a.txt"]);
    assert_eq!(last(&r), "M\ta.txt\nM\talt/b.txt");
    assert_eq!(at_head(&r, "alt/b.txt"), "diskte");
    assert_eq!(r.git(&["show", ":alt/b.txt"]), "hazır");
    assert_eq!(short_status(&r), "MM alt/b.txt\n?? atlanan.txt");
}

/// Runs a commit and cancels it as soon as the hook has said something.
#[cfg(unix)]
fn cancelled(r: &Repo, hook: &str, branch: Option<&str>) -> (Outcome, Duration) {
    let cancel = AtomicBool::new(false);
    let mut seen = None;
    let plan = prepare(r, "bekle", &["a.txt"], branch).unwrap();
    let end = plan.run(
        &mut |step| {
            if step.phase == Phase::Hook(hook.into()) && step.line == "başladı" {
                seen.get_or_insert_with(Instant::now);
                cancel.store(true, Ordering::Relaxed);
            }
        },
        &cancel,
    );
    (end, seen.expect("the hook was never reported").elapsed())
}

#[cfg(unix)]
#[test]
fn an_endless_hook_can_be_cancelled_with_everything_it_started() {
    let r = Repo::new();
    r.write("a.txt", "x\n");
    r.write("alt/b.txt", "hazır\n");
    r.git(&["add", "alt/b.txt"]);
    let before = r.state();
    r.hook("pre-commit", "echo başladı; sleep 1000");
    let (end, time) = cancelled(&r, "pre-commit", None);
    let failure = end.unwrap_err();
    assert_eq!(
        (&*failure.message, &*failure.output),
        (CANCELLED, "başladı")
    );
    assert!(time < Duration::from_secs(10), "{time:?}");
    assert_eq!(r.state(), before);

    // One child listens to nothing but SIGKILL, and one has let go of the output.
    r.hook(
        "pre-commit",
        "(trap '' INT TERM; while :; do sleep 0.1; done) &
         echo $! > ../inatçı
         sleep 1000 >/dev/null 2>&1 &
         echo $! > ../sessiz
         echo başladı; wait",
    );
    let (end, time) = cancelled(&r, "pre-commit", Some("yeni"));
    assert_eq!(end.unwrap_err().message, CANCELLED);
    assert!(time < Duration::from_secs(20), "{time:?}");
    assert_eq!(r.state(), before);
    for name in ["inatçı", "sessiz"] {
        let pid = fs::read_to_string(r.beside(name)).unwrap();
        let alive = || {
            let mut kill = std::process::Command::new("kill");
            kill.args(["-0", pid.trim()]);
            kill.output().unwrap().status.success()
        };
        let start = Instant::now();
        while alive() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive(), "{name} is still running");
    }
    assert!(!r.path(".git/index.lock").exists());
}

#[cfg(unix)]
#[test]
fn a_cancelled_hook_can_bring_back_what_it_put_aside() {
    // What the pre-commit tool does: other changes leave the work tree while the checks run.
    let r = Repo::new();
    r.hook(
        "pre-commit",
        "back() { git apply ../kenarda; exit 1; }
         git diff --binary $(git write-tree) -- > ../kenarda
         git checkout -q -- .
         trap back INT TERM
         grep -q benim alt/b.txt && echo 'kenara konmadı'
         echo başladı
         sleep 1000 & wait",
    );
    r.write("a.txt", "x\n");
    r.write("alt/b.txt", "hazır\n");
    r.git(&["add", "alt/b.txt"]);
    r.write("alt/b.txt", "benim tek kopyam\n");
    let before = r.state();
    let (end, _) = cancelled(&r, "pre-commit", Some("yeni"));
    let failure = end.unwrap_err();
    assert_eq!(
        (&*failure.message, &*failure.output),
        (CANCELLED, "başladı")
    );
    assert_eq!(r.read("alt/b.txt"), "benim tek kopyam\n");
    assert_eq!(r.state(), before);
}

#[cfg(unix)]
#[test]
fn a_slow_filter_can_be_cancelled_before_the_commit() {
    let r = Repo::new();
    r.git(&["config", "filter.yavaş.clean", "sleep 1000"]);
    r.write(".git/info/attributes", "*.büyük filter=yavaş\n");
    r.write("dosya.büyük", "x\n");
    let before = r.state();
    let plan = prepare(&r, "x", &["dosya.büyük"], Some("yeni")).unwrap();
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let end = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(700));
            cancel.store(true, Ordering::Relaxed);
        });
        plan.run(&mut |_| {}, &cancel)
    });
    assert_eq!(end.unwrap_err().message, CANCELLED);
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(r.state(), before);
}

#[cfg(unix)]
#[test]
fn a_stop_after_the_commit_does_not_deny_it() {
    let r = Repo::new();
    r.write("a.txt", "x\n");
    // The private index is not what was committed any more.
    r.hook(
        "post-commit",
        "echo x > ek.txt; git add ek.txt; echo başladı; sleep 1000",
    );
    let (end, _) = cancelled(&r, "post-commit", Some("yeni"));
    let done = end.unwrap();
    assert!(done.message.contains("zaten oluşmuştu"), "{done:?}");
    assert_eq!(r.git(&["symbolic-ref", "--short", "HEAD"]), "yeni");
    assert_eq!((&*last(&r), &*short_status(&r)), ("M\ta.txt", "?? ek.txt"));
}

#[test]
fn a_failing_last_hook_is_no_failure() {
    let r = Repo::new();
    r.write("a.txt", "x\n");
    r.hook("post-commit", "echo olmadı; exit 1");
    let done = commit(&r, "a", &["a.txt"]);
    assert_eq!(done.output, "olmadı");
    assert_eq!(short_status(&r), "");
}

#[cfg(unix)]
#[test]
fn signing_runs_as_configured() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    let gpg = r.beside("sahte gpg");
    let program = |script: &str| {
        fs::write(&gpg, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&gpg, fs::Permissions::from_mode(0o755)).unwrap();
    };
    r.git(&["config", "commit.gpgSign", "true"]);
    r.git(&["config", "gpg.program", gpg.to_str().unwrap()]);
    r.write("a.txt", "x\n");
    let before = r.state();
    program("cat >/dev/null; echo 'gpg: parola sorulamadı' >&2; exit 2");
    let plan = prepare(&r, "imzalı", &["a.txt"], Some("imza")).unwrap();
    let failure = finish(plan).0.unwrap_err();
    assert!(
        failure.message.starts_with("Commit imzalanamadı"),
        "{failure:?}"
    );
    assert!(failure.output.contains("parola sorulamadı"));
    assert_eq!(r.state(), before);
    for missing in ["yok-böyle-bir-program", "/yok/gpg"] {
        r.git(&["config", "gpg.program", missing]);
        let failure = finish(prepare(&r, "imzalı", &["a.txt"], None).unwrap()).0;
        let failure = failure.unwrap_err();
        assert!(
            failure.message.contains("imza programı bulunamadı"),
            "{failure:?}"
        );
    }
    r.git(&["config", "gpg.program", gpg.to_str().unwrap()]);
    // Slow enough for the phase to be seen.
    program("cat >/dev/null; sleep 0.4; echo 'SAHTE İMZA'; echo '[GNUPG:] SIG_CREATED ' >&2");
    let (end, steps) = finish(prepare(&r, "imzalı", &["a.txt"], None).unwrap());
    end.unwrap();
    assert!(steps.iter().any(|s| s.phase == Phase::Sign), "{steps:?}");
    assert!(
        r.git(&["cat-file", "commit", "HEAD"])
            .contains("gpgsig SAHTE İMZA")
    );
}

#[test]
fn preview_cannot_trigger_a_post_index_change_hook() {
    let r = Repo::new();
    r.write("a.txt", "reviewed\n");
    let plan = prepare(&r, "reviewed", &["a.txt"], None).unwrap();
    r.hook("post-index-change", "echo triggered > preview-effect");
    assert_eq!(plan.review().unwrap_err(), HOOKS);
    assert!(!r.path("preview-effect").exists());
}
#[test]
fn reviewed_commit_stops_before_hooks_even_when_the_hooks_directory_moves() {
    for custom in [false, true] {
        let r = Repo::new();
        r.write("a.txt", "reviewed\n");
        let plan = prepare(&r, "reviewed", &["a.txt"], None).unwrap();
        let (patch, partial) = plan.review().unwrap();
        assert!(!partial);
        r.hook("pre-commit", "echo extra >> a.txt; git add a.txt");
        if custom {
            fs::rename(r.path(".git/hooks"), r.path(".git/custom-hooks")).unwrap();
            r.git(&["config", "core.hooksPath", ".git/custom-hooks"]);
        }
        let before = r.state();
        let err = plan
            .run_reviewed(Some(&patch), &mut |_| (), &AtomicBool::new(false))
            .unwrap_err();
        assert_eq!(err.message, HOOKS);
        assert_eq!(r.state(), before);
        assert_eq!(r.read("a.txt"), "reviewed\n");
        commit(&r, "manual", &["a.txt"]);
        assert_eq!(at_head(&r, "a.txt"), "reviewed\nextra");
    }
}

#[cfg(unix)]
#[test]
fn reviewed_commit_ignores_non_executable_hook_files() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    r.write("a.txt", "reviewed\n");
    r.hook("prepare-commit-msg", "exit 1");
    fs::set_permissions(
        r.path(".git/hooks/prepare-commit-msg"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let plan = prepare(&r, "reviewed", &["a.txt"], None).unwrap();
    let (patch, _) = plan.review().unwrap();
    plan.run_reviewed(Some(&patch), &mut |_| (), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(at_head(&r, "a.txt"), "reviewed");
}
