//! Others who use the repository at the same time, such as an agent or a second terminal.
//! A hook plays them once it has forgotten the private index of the commit.
use super::*;
use std::thread;

/// Waits for the lock as a patient program would, for at most ten seconds.
const PATIENT: &str = "unset GIT_INDEX_FILE
    patient() { n=0; until \"$@\" 2>/dev/null; do n=$((n+1)); [ $n -lt 100 ] || return 1; sleep 0.1; done; }";

#[test]
fn a_lock_that_stays_is_noticed_before_anything_is_written() {
    let r = Repo::new();
    r.write("a.txt", "x\n");
    let lock = r.path(".git/index.lock");
    fs::write(&lock, "").unwrap();
    let before = r.state();
    for branch in [None, Some("yeni")] {
        let plan = prepare(&r, "a", &["a.txt"], branch).unwrap();
        let failure = finish(plan).0.unwrap_err();
        assert!(
            failure.message.contains(".git/index.lock dosyasını sil"),
            "{failure:?}"
        );
        assert_eq!(r.state(), before);
    }
    // Most of them are gone after a moment.
    let plan = prepare(&r, "a", &["a.txt"], None).unwrap();
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(400));
            fs::remove_file(&lock).unwrap();
        });
        finish(plan).0.unwrap();
    });
    assert_eq!((&*last(&r), &*short_status(&r)), ("M\ta.txt", ""));
}

#[test]
fn nobody_can_stage_or_commit_while_a_commit_is_made() {
    let r = Repo::new();
    r.hook(
        "pre-commit",
        "unset GIT_INDEX_FILE
         echo sonraki > alt/b.txt
         git add alt/b.txt 2>/dev/null && echo eklendi
         git commit -q --no-verify --allow-empty -m araya 2>/dev/null && echo girdi
         echo bitti",
    );
    r.write("a.txt", "seçilen\n");
    let done = commit(&r, "a", &["a.txt"]);
    assert_eq!(done.output, "bitti");
    assert_eq!(r.git(&["log", "--format=%s"]), "a\nilk");
    assert_eq!(short_status(&r), " M alt/b.txt");
}

/// Somebody does this once while the chosen files are read, which can take long. A filter plays
/// them, because the index is not locked yet.
fn meanwhile(r: &Repo, script: &str) {
    let _ = fs::remove_dir(r.beside("bir"));
    r.write(".git/info/attributes", "*.txt filter=araya\n");
    r.git(&["config", "filter.araya.clean", "sh ../süzgeç.sh"]);
    let script = format!(
        "if [ -n \"$GIT_INDEX_FILE\" ] && mkdir ../bir 2>/dev/null
         then (unset GIT_INDEX_FILE; {script}) < /dev/null > /dev/null 2>&1
         fi
         cat"
    );
    fs::write(r.beside("süzgeç.sh"), script).unwrap();
}

#[test]
fn what_others_do_while_the_files_are_read_is_respected() {
    let r = Repo::new();
    let run = || {
        r.write("a.txt", "seçilen\n");
        r.write("alt/b.txt", "seçilen\n");
        let plan = prepare(&r, "a", &["a.txt", "alt/b.txt"], None).unwrap();
        finish(plan).0
    };
    for (script, log) in [
        ("echo sonraki > alt/b.txt", "ilk"),
        #[cfg(unix)]
        ("chmod +x alt/b.txt", "ilk"),
        (
            "git commit -q --allow-empty --no-verify -m araya",
            "araya\nilk",
        ),
    ] {
        meanwhile(&r, script);
        assert_eq!(run().unwrap_err().message, super::super::CHANGED);
        assert_eq!(r.git(&["log", "--format=%s"]), log);
        assert_eq!(r.git(&["diff", "--cached", "--name-only"]), "");
    }
    // Staged later, so it is newer than the commit.
    meanwhile(
        &r,
        "id=$(echo sonraki | git hash-object -w --stdin); git update-index --cacheinfo 100644,$id,a.txt",
    );
    run().unwrap();
    assert_eq!(at_head(&r, "a.txt"), "seçilen");
    assert_eq!(r.git(&["show", ":a.txt"]), "sonraki");
    assert_eq!(short_status(&r), "MM a.txt");
}

#[test]
fn the_next_commit_does_not_undo_this_one() {
    // From the real index, and from the private one as hooks do that know nothing about it.
    for patient in [PATIENT, "patient() { \"$@\"; }"] {
        let r = Repo::new();
        r.hook(
            "post-commit",
            &format!(
                "[ -e ../bir ] && exit; : > ../bir
                 {patient}
                 echo x > yeni.txt; patient git add yeni.txt; git commit -q -m sonraki"
            ),
        );
        r.write("a.txt", "x\n");
        let done = commit(&r, "a", &["a.txt"]);
        assert_eq!(r.git(&["log", "--format=%s"]), "sonraki\na\nilk");
        let ours = r.git(&["rev-parse", "HEAD^"]);
        assert_eq!(done.message, format!("Commit oluşturuldu · {}", &ours[..8]));
        assert_eq!((&*last(&r), &*short_status(&r)), ("A\tyeni.txt", ""));
    }
}

#[test]
fn a_commit_that_a_hook_adds_is_not_taken_for_somebody_elses() {
    let formats = "echo düzenli >> a.txt; git add a.txt";
    for (before, message, clear) in [
        ("", "a", true),
        (formats, "sürüm 2", true),
        // Neither the files nor the message tell which commit is whose.
        (formats, "a", false),
    ] {
        let r = Repo::new();
        r.hook(
            "pre-commit",
            &format!("[ ! -e ../bir ] || exit 0\n{before}"),
        );
        r.hook(
            "post-commit",
            &format!(
                "[ -e ../bir ] && exit; : > ../bir
                 n=0; while [ -e .git/index.lock ] && [ $n -lt 100 ]; do n=$((n+1)); sleep 0.1; done
                 echo 2 > sürüm.txt; git add sürüm.txt; git commit -q -m '{message}'"
            ),
        );
        r.write("a.txt", "x\n");
        let plan = prepare(&r, "a", &["a.txt"], None).unwrap();
        let temp = Temp::new().unwrap();
        let (cancel, mut quiet) = (AtomicBool::new(false), |_: Step| {});
        let mut job = Job::new(&mut quiet, &cancel, WRITING);
        let mut index = plan.collect(&temp, &job).unwrap();
        plan.write(&mut index, &temp, &mut job).unwrap();
        let log = r.git(&["log", "--format=%s"]);
        assert_eq!(log, format!("{message}\na\nilk"));
        assert_eq!((&*last(&r), &*short_status(&r)), ("A\tsürüm.txt", ""));
        // The same when the hook is faster than the look at its beginning. In doubt nothing is
        // taken back.
        match plan.landed(&index, None, true) {
            Ok(landed) => assert!(clear && landed.unwrap().new == r.git(&["rev-parse", "HEAD^"])),
            Err(e) => assert!(!clear && e.contains("git log"), "{e}"),
        }
        assert_eq!(r.git(&["log", "--format=%s"]), log);
    }
}

#[test]
fn the_index_does_not_wait_for_the_last_hook() {
    for r in [Repo::new(), Repo::empty()] {
        r.hook(
            "post-commit",
            &format!("{PATIENT}\npatient git diff --cached --quiet && echo temiz || echo kirli"),
        );
        r.write("a.txt", "x\n");
        assert_eq!(commit(&r, "a", &["a.txt"]).output, "temiz");
        assert_eq!(short_status(&r), "");
    }
}

#[test]
fn the_last_hook_can_change_the_commit_and_stage_something() {
    let r = Repo::new();
    r.hook(
        "post-commit",
        &format!(
            "[ -e ../bir ] && exit; : > ../bir
             echo 2 > sürüm.txt; git add sürüm.txt; git commit -q --amend --no-edit
             {PATIENT}
             echo sonraki > a.txt; echo sonraki > alt/b.txt; patient git add a.txt alt/b.txt"
        ),
    );
    r.write("a.txt", "seçilen\n");
    commit(&r, "a", &["a.txt"]);
    assert_eq!(last(&r), "M\ta.txt\nA\tsürüm.txt");
    assert_eq!(at_head(&r, "a.txt"), "seçilen");
    assert_eq!(short_status(&r), "M  a.txt\nM  alt/b.txt");
}

#[test]
fn only_one_of_several_commits_at_once_can_win() {
    let r = Repo::new();
    let names = ["1.txt", "2.txt", "3.txt", "4.txt", "5.txt"];
    for name in names {
        r.write(name, "bir\n");
    }
    let first = r.commit("dosyalar");
    for name in names {
        r.write(name, "iki\n");
    }
    let plans = names.map(|name| prepare(&r, name, &[name], None).unwrap());
    let won = thread::scope(|scope| {
        let running = plans.map(|plan| scope.spawn(|| finish(plan).0.is_ok()));
        running.map(|commit| commit.join().unwrap())
    });
    let won = names.iter().zip(won).filter(|(_, won)| *won);
    let won = won.map(|(name, _)| *name).collect::<Vec<_>>();
    assert_eq!(won.len(), 1, "{won:?}");
    assert_eq!(r.git(&["rev-parse", "HEAD^"]), first);
    assert_eq!(last(&r), format!("M\t{}", won[0]));
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), "");
}
