use super::super::super::fixture::{ODD, Repo};
use super::super::super::status::{Operation, operation, status};
use super::*;
use std::time::{Duration, SystemTime};

mod hooks;
mod last;
mod parts;
mod together;

type Outcome = std::result::Result<Done, Failure>;
fn prepare(r: &Repo, message: &str, paths: &[&str], branch: Option<&str>) -> Result<Commit> {
    let paths = paths.iter().map(ToString::to_string).collect::<Vec<_>>();
    Commit::prepare(&r.dir, message, &paths, branch)
}
fn finish(commit: Commit) -> (Outcome, Vec<Step>) {
    let mut steps = vec![];
    let end = commit.run(&mut |step| steps.push(step), &AtomicBool::new(false));
    (end, steps)
}
fn commit(r: &Repo, message: &str, paths: &[&str]) -> Done {
    finish(prepare(r, message, paths, None).unwrap()).0.unwrap()
}
/// Names and kinds of the files in the last commit.
fn last(r: &Repo) -> String {
    let show = ["show", "--format=", "--name-status", "-M", "HEAD"];
    r.git(&[&["-c", "core.quotePath=false"], &show[..]].concat())
}
fn short_status(r: &Repo) -> String {
    let args = ["-c", "core.quotePath=false", "status", "--short", "-uall"];
    r.git(&args)
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}
fn at_head(r: &Repo, path: &str) -> String {
    r.git(&["show", &format!("HEAD:{path}")])
}
#[test]
fn chosen_files_are_committed_as_they_are_and_the_rest_stays_staged() {
    let r = Repo::new();
    for name in ["sil.txt", "eski ad.txt", "diğer.txt"] {
        r.write(name, &format!("{name}\n1\n2\n3\n"));
    }
    let first = r.commit("dosyalar");
    // Chosen, with one line staged and another one only on disk.
    r.write("a.txt", "sıfır\nbir\niki\nüç\n");
    r.git(&["add", "a.txt"]);
    r.write("a.txt", "sıfır\nbir\niki\nüç\ndört\n");
    r.write(ODD, "yeni\n");
    r.remove("sil.txt");
    r.git(&["mv", "eski ad.txt", "yeni ad.txt"]);
    // Not chosen, in all the ways something can be staged.
    r.write("diğer.txt", "hazır\n");
    r.git(&["add", "diğer.txt"]);
    r.write("diğer.txt", "hazır ve sonrası\n");
    r.write("hazır yeni.txt", "x\n");
    r.git(&["add", "hazır yeni.txt"]);
    r.git(&["rm", "-q", "--cached", "alt/b.txt"]);
    let staged = r.git(&["ls-files", "--stage", "diğer.txt", "hazır yeni.txt"]);

    let chosen = [ODD, "sil.txt", "yeni ad.txt", "a.txt", "a.txt"];
    let plan = prepare(&r, "Işık düzeltildi\r\n\r\n#12 için\n", &chosen, None).unwrap();
    assert_eq!(plan.title(), "4 dosyayı commit et");
    let detail = plan.detail();
    for part in [
        "Dal · main",
        "Mesaj · Işık düzeltildi",
        "sil.txt · Silindi",
        "yeni ad.txt · Adı değişti, önce eski ad.txt",
    ] {
        assert!(detail.contains(part), "{part} is missing in {detail}");
    }
    let (end, steps) = finish(plan);
    let done = end.unwrap();
    assert!(
        done.message.starts_with("Commit oluşturuldu · "),
        "{done:?}"
    );
    assert_eq!(steps[0].phase, Phase::Prepare);
    assert!(steps.iter().any(|s| s.phase == Phase::Commit));

    assert_eq!(r.git(&["rev-parse", "HEAD^"]), first);
    assert_eq!(
        r.git(&["log", "-1", "--format=%B"]),
        "Işık düzeltildi\n\n#12 için"
    );
    let mut files = last(&r).lines().map(str::to_owned).collect::<Vec<_>>();
    files.sort();
    let odd = r.git(&["-c", "core.quotePath=false", "ls-files", "--", ODD]);
    let mut expected = vec![
        format!("A\t{odd}"),
        "D\tsil.txt".into(),
        "M\ta.txt".into(),
        "R100\teski ad.txt\tyeni ad.txt".into(),
    ];
    expected.sort();
    assert_eq!(files, expected);
    assert_eq!(at_head(&r, "a.txt"), "sıfır\nbir\niki\nüç\ndört");
    assert_eq!(
        r.git(&["ls-files", "--stage", "diğer.txt", "hazır yeni.txt"]),
        staged
    );
    assert_eq!(
        short_status(&r),
        "D  alt/b.txt\nMM diğer.txt\nA  \"hazır yeni.txt\"\n?? alt/b.txt"
    );
}

#[test]
fn every_plan_can_move_to_a_worker_and_back() {
    fn check<T: Clone + std::fmt::Debug + Send + Sync + 'static>() {}
    check::<super::super::super::status::Status>();
    check::<super::super::super::branch::Switch>();
    check::<Commit>();
    check::<super::super::Push>();
    check::<super::super::Pull>();
    check::<super::super::Fetch>();
    check::<Step>();
    check::<Outcome>();
}

#[test]
fn a_part_that_is_staged_for_another_file_survives() {
    let r = Repo::new();
    r.write("alt/b.txt", "hazır\n");
    r.git(&["add", "alt/b.txt"]);
    r.write("alt/b.txt", "bir\niki\nüç\n");
    r.write("a.txt", "x\n");
    commit(&r, "a", &["a.txt"]);
    assert_eq!(last(&r), "M\ta.txt");
    assert_eq!(r.git(&["show", ":alt/b.txt"]), "hazır");
    assert_eq!(short_status(&r), "MM alt/b.txt");
}

#[test]
fn the_first_commit_and_a_branch_before_it() {
    let r = Repo::empty();
    r.write(ODD, "bir\n");
    r.write("sonra.txt", "x\n");
    r.git(&["add", "sonra.txt"]);
    let before = r.state();
    r.hook("pre-commit", "exit 1");
    let plan = prepare(&r, "ilk", &[ODD], Some("başka/dal")).unwrap();
    assert!(finish(plan).0.is_err());
    assert_eq!(r.state(), before);
    fs::remove_file(r.path(".git/hooks/pre-commit")).unwrap();

    let plan = prepare(&r, "ilk", &[ODD], Some("başka/dal")).unwrap();
    finish(plan).0.unwrap();
    assert_eq!(r.git(&["symbolic-ref", "HEAD"]), "refs/heads/başka/dal");
    assert_eq!(r.git(&["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(short_status(&r), "A  sonra.txt");
    assert!(r.try_git(&["rev-parse", "--verify", "-q", "main"]).is_err());
}

#[test]
fn a_new_branch_is_opened_for_the_commit() {
    let r = Repo::new();
    let first = r.head();
    r.write("a.txt", "x\n");
    r.write("alt/b.txt", "hazır\n");
    r.git(&["add", "alt/b.txt"]);
    let plan = prepare(&r, "iş", &["a.txt"], Some("özellik/ışık")).unwrap();
    assert!(
        plan.detail()
            .contains("Yeni dal · özellik/ışık\nAyrıldığı yer · main")
    );
    let done = finish(plan).0.unwrap();
    assert!(done.message.starts_with("özellik/ışık dalı açıldı"));
    assert_eq!(r.git(&["symbolic-ref", "HEAD"]), "refs/heads/özellik/ışık");
    assert_eq!(r.git(&["rev-parse", "main"]), first);
    assert_eq!(r.git(&["rev-parse", "HEAD^"]), first);
    assert_eq!(short_status(&r), "M  alt/b.txt");
    r.git(&["switch", "-q", "-"]);
    assert_eq!(r.git(&["symbolic-ref", "HEAD"]), "refs/heads/main");
}

#[test]
fn a_detached_head_is_allowed_and_explained() {
    let r = Repo::new();
    let main = r.head();
    r.git(&["switch", "-q", "--detach"]);
    r.write("a.txt", "x\n");
    let plan = prepare(&r, "serbest", &["a.txt"], None).unwrap();
    assert!(plan.detail().contains("hiçbir dalda görünmez"));
    finish(plan).0.unwrap();
    assert!(r.try_git(&["symbolic-ref", "-q", "HEAD"]).is_err());
    assert_eq!(r.git(&["rev-parse", "HEAD^"]), main);
    assert_eq!(r.git(&["rev-parse", "main"]), main);
}

#[test]
fn a_branch_can_start_from_a_detached_head() {
    let r = Repo::new();
    r.git(&["switch", "-q", "--detach"]);
    r.write("a.txt", "x\n");
    let plan = prepare(&r, "serbest", &["a.txt"], Some("yeni")).unwrap();
    assert!(plan.detail().contains("Ayrıldığı yer · ayrık HEAD"));
    finish(plan).0.unwrap();
    assert_eq!(r.git(&["symbolic-ref", "--short", "HEAD"]), "yeni");
    assert_eq!(
        r.git(&["rev-parse", "HEAD^"]),
        r.git(&["rev-parse", "main"])
    );
}

#[test]
fn filters_and_line_ends_apply_as_with_git_add() {
    let r = Repo::new();
    r.git(&["config", "core.autocrlf", "true"]);
    r.git(&["config", "filter.şifre.clean", "tr a-z b-za"]);
    r.git(&["config", "filter.şifre.smudge", "tr b-za a-z"]);
    r.write(".gitattributes", "*.gizli filter=şifre -text\n");
    r.write("a.gizli", "abc\n");
    r.write("satır.txt", "bir\r\niki\r\n");
    commit(&r, "süzgeç", &[".gitattributes", "a.gizli", "satır.txt"]);
    assert_eq!(at_head(&r, "a.gizli"), "bcd");
    assert_eq!(at_head(&r, "satır.txt"), "bir\niki");
    assert_eq!(r.read("satır.txt"), "bir\r\niki\r\n");
    assert_eq!(short_status(&r), "");
}

#[test]
fn a_change_in_the_same_moment_as_the_index_is_seen() {
    let r = Repo::new();
    r.git(&["config", "core.trustCtime", "false"]);
    let time = SystemTime::now() - Duration::from_secs(60);
    let stamp = |name| {
        let file = fs::File::options().write(true).open(r.path(name));
        file.unwrap().set_modified(time).unwrap();
    };
    stamp("a.txt");
    r.git(&["update-index", "--refresh"]);
    stamp(".git/index");
    // As long as before, so only the time of the index tells Git to read the file.
    r.write("a.txt", "bir\niki\nÜÇ\n");
    stamp("a.txt");
    commit(&r, "a", &["a.txt"]);
    assert_eq!(at_head(&r, "a.txt"), "bir\niki\nÜÇ");
}

#[cfg(unix)]
#[test]
fn names_are_never_patterns_and_odd_ones_block_nothing_silently() {
    let r = Repo::new();
    let odd = [
        "*",
        "[a].txt",
        ":(top)a.txt",
        ":!x",
        "a.txt ",
        " ",
        "~",
        "$HOME",
        "`x`",
    ];
    for name in odd {
        r.write(name, "x\n");
    }
    r.write("a.txt", "değişti\n");
    r.write("satır\nsonu", "x\n");
    r.git(&["add", "satır\nsonu"]);
    let s = status(&r.dir).unwrap();
    assert!(s.truncated && s.changes.len() == odd.len() + 1);
    commit(&r, "tuhaf", &odd);
    let files = r.git(&["show", "--format=", "--name-only", "-z", "HEAD"]);
    let mut files = files.split_terminator('\0').collect::<Vec<_>>();
    let mut expected = odd.to_vec();
    files.sort_unstable();
    expected.sort_unstable();
    assert_eq!(files, expected);
    let left = status(&r.dir).unwrap();
    assert_eq!((left.changes.len(), &*left.changes[0].path), (1, "a.txt"));
    assert_eq!(
        r.git(&["diff", "--cached", "--name-only", "-z"]),
        "satır\nsonu\0"
    );

    // Such a name cannot be put back faithfully, so nothing is attempted.
    let blob = r.git(&["rev-parse", "HEAD:a.txt"]);
    let line = [format!("100644 {blob}\t").as_bytes(), b"\xfd\xfe.txt\0"].concat();
    let mut git = run::local(&r.dir);
    run::feed(git.args(["update-index", "-z", "--index-info"]), line).unwrap();
    assert!(status(&r.dir).unwrap().truncated);
    let before = r.state();
    let end = finish(prepare(&r, "x", &["a.txt"], None).unwrap()).0;
    assert!(end.unwrap_err().message.contains("UTF-8 olmayan"));
    assert_eq!(r.state(), before);
}

#[test]
fn unusual_changes_that_git_commit_only_refuses() {
    let r = Repo::new();
    r.write("dosya", "x\n");
    r.write("klasör/iç", "x\n");
    r.write("Büyük.txt", "x\n");
    r.commit("dosyalar");
    // The file stays on disk and only leaves the repository.
    r.git(&["rm", "-q", "--cached", "a.txt"]);
    commit(&r, "bırak", &["a.txt"]);
    assert_eq!(last(&r), "D\ta.txt");
    assert_eq!(short_status(&r), "?? a.txt");
    assert_eq!(r.read("a.txt"), "bir\niki\nüç\n");

    // A name that only changes in case.
    r.git(&["mv", "Büyük.txt", "büyük.txt"]);
    commit(&r, "harf", &["büyük.txt"]);
    assert_eq!(last(&r), "R100\tBüyük.txt\tbüyük.txt");
    assert_eq!(short_status(&r), "?? a.txt");

    // A file and a folder trade places, and both sides have to be chosen.
    r.remove("dosya");
    r.write("dosya/iç", "y\n");
    fs::remove_dir_all(r.path("klasör")).unwrap();
    r.write("klasör", "y\n");
    let error = |paths: &[&str]| prepare(&r, "x", paths, None).unwrap_err();
    assert!(error(&["dosya/iç"]).starts_with("dosya dosyasını da seç"));
    assert!(error(&["klasör"]).starts_with("klasör/iç dosyasını da seç"));
    let before = r.state();
    commit(&r, "yer", &["dosya", "dosya/iç", "klasör", "klasör/iç"]);
    assert_ne!(r.state(), before);
    assert_eq!(last(&r), "D\tdosya\nA\tdosya/iç\nA\tklasör\nD\tklasör/iç");
    assert_eq!(short_status(&r), "?? a.txt");
}

#[cfg(unix)]
#[test]
fn links_and_modes_are_part_of_a_commit() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let r = Repo::new();
    symlink("a.txt", r.path("bağ")).unwrap();
    let run = fs::Permissions::from_mode(0o755);
    fs::set_permissions(r.path("a.txt"), run).unwrap();
    let plan = prepare(&r, "kip", &["bağ", "a.txt"], None).unwrap();
    // The link now leads somewhere else than it did in the question.
    fs::remove_file(r.path("bağ")).unwrap();
    symlink("alt/b.txt", r.path("bağ")).unwrap();
    assert_eq!(finish(plan).0.unwrap_err().message, CHANGED);
    commit(&r, "kip", &["bağ", "a.txt"]);
    let tree = r.git(&["-c", "core.quotePath=false", "ls-tree", "HEAD"]);
    assert!(
        tree.contains("100755 blob") && tree.contains("120000 blob"),
        "{tree}"
    );
    assert_eq!(short_status(&r), "");
}

#[test]
fn nothing_is_written_when_something_changed_after_the_question() {
    let r = Repo::new();
    r.write("a.txt", "bir\n");
    let plan = || prepare(&r, "a", &["a.txt"], None).unwrap();
    let refused = |plan: Commit| {
        let before = r.state();
        assert_eq!(finish(plan).0.unwrap_err().message, CHANGED);
        assert_eq!(r.state(), before);
    };
    // Same length, so that only the content tells them apart.
    let old = plan();
    r.write("a.txt", "iki\n");
    refused(old);
    let old = plan();
    r.git(&["switch", "-q", "-c", "yan"]);
    refused(old);
    let old = plan();
    r.git(&["commit", "-q", "--allow-empty", "-m", "araya giren"]);
    refused(old);
    let old = prepare(&r, "a", &["a.txt"], Some("yeni")).unwrap();
    r.git(&["branch", "yeni"]);
    assert!(finish(old).0.unwrap_err().message.contains("zaten var"));
    // Another file does not matter.
    let old = plan();
    r.write("başka.txt", "x\n");
    finish(old).0.unwrap();
    assert_eq!(last(&r), "M\ta.txt");
    // Cancelled before anything happened.
    r.write("a.txt", "üç\n");
    let before = r.state();
    let end = plan().run(&mut |_| {}, &AtomicBool::new(true));
    assert_eq!(end.unwrap_err().message, CANCELLED);
    assert_eq!(r.state(), before);
}

#[test]
fn chosen_files_leave_the_list_even_without_a_part_in_the_commit() {
    let r = Repo::new();
    // Staged and then taken back on disk, and staged and then deleted.
    r.write("a.txt", "x\n");
    r.write("yok.txt", "x\n");
    r.git(&["add", "a.txt", "yok.txt"]);
    r.write("a.txt", "bir\niki\nüç\n");
    r.remove("yok.txt");
    r.write("alt/b.txt", "x\n");
    // Not chosen, and only announced.
    r.write("duyuru.txt", "x\n");
    r.git(&["add", "-N", "duyuru.txt"]);
    commit(&r, "x", &["a.txt", "alt/b.txt", "yok.txt"]);
    assert_eq!(last(&r), "M\talt/b.txt");
    assert_eq!(short_status(&r), " A duyuru.txt");
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), "");
}

#[test]
fn a_file_that_moved_twice_is_committed_under_its_last_name() {
    let r = Repo::new();
    let first = r.head();
    let moved = || {
        r.git(&["mv", "a.txt", "ara.txt"]);
        fs::rename(r.path("ara.txt"), r.path("son.txt")).unwrap();
        r.git(&["add", "-N", "son.txt"]);
    };
    moved();
    let plan = prepare(&r, "x", &["son.txt"], None).unwrap();
    assert!(plan.detail().contains("son.txt · Adı değişti, önce a.txt"));
    finish(plan).0.unwrap();
    assert_eq!(last(&r), "R100\ta.txt\tson.txt");
    // Nobody chose the name in between. It is staged, but there is no such file any more.
    assert_eq!(short_status(&r), "AD ara.txt");

    r.git(&["reset", "-q", "--hard", &first]);
    moved();
    commit(&r, "x", &["ara.txt", "son.txt"]);
    assert_eq!(last(&r), "R100\ta.txt\tson.txt");
    assert_eq!(short_status(&r), "");

    // A copy whose original only left the index. Each of them can go alone.
    r.git(&["reset", "-q", "--hard", &first]);
    fs::copy(r.path("a.txt"), r.path("kopya.txt")).unwrap();
    r.git(&["add", "kopya.txt"]);
    r.git(&["rm", "-q", "--cached", "a.txt"]);
    commit(&r, "x", &["kopya.txt"]);
    assert_eq!(last(&r), "A\tkopya.txt");
    assert_eq!(short_status(&r), "D  a.txt\n?? a.txt");
    commit(&r, "x", &["a.txt"]);
    assert_eq!(last(&r), "D\ta.txt");
    assert_eq!(short_status(&r), "?? a.txt");
}

#[test]
fn a_commit_of_somebody_else_in_the_same_moment_is_not_undone() {
    let r = Repo::new();
    r.write("a.txt", "x\n");
    // Theirs waited for a hook. Git does not keep the index locked for that long.
    r.write("alt/b.txt", "başkasından\n");
    r.git(&["add", "alt/b.txt"]);
    let tree = r.git(&["write-tree"]);
    let side = r.git(&["commit-tree", "-m", "yan", &tree]);
    let args = ["commit-tree", "-p", "HEAD", "-p", &side, "-m", "birleşme"];
    let theirs = r.git(&[&args[..], &[&tree]].concat());
    let plan = prepare(&r, "benim", &["a.txt"], None).unwrap();
    let temp = Temp::new().unwrap();
    let (cancel, mut quiet) = (AtomicBool::new(false), |_: Step| {});
    let mut job = Job::new(&mut quiet, &cancel, WRITING);
    let mut index = plan.collect(&temp, &job).unwrap();
    // After the last look and before Git starts.
    r.git(&["update-ref", "HEAD", &theirs]);
    let failure = plan.write(&mut index, &temp, &mut job).unwrap_err();
    drop(index);
    assert!(failure.message.contains("başka bir commit oluştu"));
    assert_eq!((r.head(), &*short_status(&r)), (theirs, " M a.txt"));
    // Nothing stands in the way of a second try.
    commit(&r, "benim", &["a.txt"]);
    assert_eq!((&*last(&r), &*short_status(&r)), ("M\ta.txt", ""));
    assert_eq!(at_head(&r, "alt/b.txt"), "başkasından");

    // Nothing goes back when the message does not tell whose commit it is, and it can fail
    // too, for example when a third commit has arrived.
    for (message, hooks) in [("benim", false), ("başkası", true)] {
        r.git(&["reset", "-q"]);
        r.write("a.txt", &format!("{message}\n"));
        let args = ["commit-tree", "-p", "HEAD", "-m", message, "HEAD^{tree}"];
        let theirs = r.git(&args);
        let plan = prepare(&r, "benim", &["a.txt"], None).unwrap();
        let mut index = plan.collect(&temp, &job).unwrap();
        r.git(&["update-ref", "HEAD", &theirs]);
        if hooks {
            r.hook("post-commit", ": > ../geç");
            r.hook("reference-transaction", "[ ! -e ../geç ]");
        }
        let failure = plan.write(&mut index, &temp, &mut job).unwrap_err();
        assert!(failure.message.contains("git log"), "{failure:?}");
        assert_eq!(r.git(&["rev-parse", "HEAD^"]), theirs);
    }
}

#[test]
fn a_cleanup_by_git_does_not_delete_what_is_only_staged() {
    let r = Repo::new();
    for (key, value) in [
        ("gc.auto", "1"),
        ("gc.pruneExpire", "now"),
        ("gc.autoDetach", "false"),
        ("maintenance.autoDetach", "false"),
    ] {
        r.git(&["config", key, value]);
    }
    // Git guesses the number of loose objects from those whose id starts with 17.
    for text in ["263\n", "410\n", "523\n"] {
        r.write("on yedi", text);
        assert!(r.git(&["hash-object", "-w", "on yedi"]).starts_with("17"));
    }
    r.remove("on yedi");
    r.write("alt/b.txt", "yalnızca hazırlık alanında\n");
    r.git(&["add", "alt/b.txt"]);
    r.write("alt/b.txt", "daha yeni\n");
    r.write("a.txt", "x\n");
    commit(&r, "x", &["a.txt"]);
    assert_eq!(r.git(&["show", ":alt/b.txt"]), "yalnızca hazırlık alanında");
    assert_eq!(short_status(&r), "MM alt/b.txt");
}

#[test]
fn refusals_name_the_reason() {
    let r = Repo::new();
    r.write("a.txt", "x\n");
    r.git(&["branch", "var/olan"]);
    r.git(&["update-ref", "refs/remotes/origin/uzak", "HEAD"]);
    let before = r.state();
    let refuse = |message: &str, paths: &[&str], branch: Option<&str>, part: &str| {
        let error = prepare(&r, message, paths, branch).unwrap_err();
        assert!(error.contains(part), "{error} should contain {part}");
    };
    refuse(" \n\t\r\n", &["a.txt"], None, "mesajı boş");
    refuse("a\0b", &["a.txt"], None, "görünmeyen");
    refuse(&"x".repeat(MESSAGE + 1), &["a.txt"], None, "64 KiB");
    refuse("x", &[], None, "bir dosya seç");
    refuse(
        "x",
        &["a.txt", "alt/b.txt"],
        None,
        "alt/b.txt değişiklik listesinde yok",
    );
    refuse("x", &["../a.txt"], None, "listesinde yok");
    refuse("x", &["alt"], None, "listesinde yok");
    refuse("x", &["a.txt"], Some(""), "adı boş");
    for name in [
        "a b",
        "-x",
        "a..b",
        "HEAD",
        "@",
        "@{-1}",
        "a.lock",
        "/a",
        "a/",
        "a//b",
        "a~1",
        "refs/heads/a",
        "a\u{202e}b",
        "a\nb",
        "a:b",
        "a*",
    ] {
        refuse("x", &["a.txt"], Some(name), "dal adı olamaz");
    }
    refuse("x", &["a.txt"], Some("main"), "Zaten main");
    refuse("x", &["a.txt"], Some("var/olan"), "zaten var");
    refuse("x", &["a.txt"], Some("var"), "var/olan dalı varken");
    refuse(
        "x",
        &["a.txt"],
        Some("var/olan/alt"),
        "var/olan dalı varken",
    );
    refuse(
        "x",
        &["a.txt"],
        Some("origin/uzak"),
        "uzaktaki bir dalın adı",
    );
    assert_eq!(r.state(), before);

    let nested = r.path("iç");
    fs::create_dir(&nested).unwrap();
    r.git(&["init", "-q", "--template=", nested.to_str().unwrap()]);
    refuse("x", &["iç/"], None, "ayrı bir Git deposu");
    r.write("geçici.txt", "x\n");
    r.git(&["add", "geçici.txt"]);
    r.remove("geçici.txt");
    refuse("x", &["geçici.txt"], None, "artık yok");
    r.git(&["config", "--unset", "user.email"]);
    r.git(&["config", "user.useConfigOnly", "true"]);
    refuse("x", &["a.txt"], None, "user.email");
}

#[test]
fn an_unfinished_merge_and_a_conflict_block_the_commit() {
    let r = Repo::new();
    r.git(&["switch", "-q", "-c", "yan"]);
    r.write("a.txt", "yan\n");
    r.commit("yan");
    r.git(&["switch", "-q", "main"]);
    r.write("a.txt", "ana\n");
    r.commit("ana");
    r.write("alt/b.txt", "x\n");
    assert!(r.try_git(&["merge", "yan"]).is_err());
    let place = Place::find(&r.dir).unwrap();
    assert_eq!(operation(&place).unwrap(), Some(Operation::Merge));
    let error = prepare(&r, "x", &["alt/b.txt"], None).unwrap_err();
    assert!(
        error.contains("yarım kalmış bir birleştirme (merge)"),
        "{error}"
    );
    r.git(&["merge", "--abort"]);

    // `git stash pop` leaves a conflict behind and no operation.
    r.write("a.txt", "kenarda\n");
    r.git(&["stash", "-q"]);
    r.write("a.txt", "yeni ana\n");
    commit(&r, "yeni ana", &["a.txt"]);
    assert!(r.try_git(&["stash", "pop"]).is_err());
    r.write("yeni.txt", "x\n");
    assert_eq!(operation(&place).unwrap(), None);
    let error = prepare(&r, "x", &["yeni.txt"], None).unwrap_err();
    assert!(error.contains("çakışma var: a.txt"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_locked_index_is_reported_after_the_commit() {
    let r = Repo::new();
    r.write("a.txt", "x\n");
    // Somebody took our lock for a leftover, and then something new got in the way.
    r.hook("commit-msg", "rm .git/index.lock && mkdir .git/index.lock");
    let done = commit(&r, "a", &["a.txt"]);
    assert!(
        done.message.contains("Hazırlık alanı güncellenemedi"),
        "{done:?}"
    );
    assert_eq!(last(&r), "M\ta.txt");
    fs::remove_dir(r.path(".git/index.lock")).unwrap();
    r.git(&["add", "a.txt"]);
    assert_eq!(short_status(&r), "");
}

#[test]
fn other_kinds_of_repositories() {
    // A second work tree has its own index and its own HEAD.
    let r = Repo::new();
    let side = r.beside("yan klasör");
    r.git(&["worktree", "add", "-q", "-b", "yan", side.to_str().unwrap()]);
    fs::write(side.join("a.txt"), "x\n").unwrap();
    let before = r.state().0;
    let plan = Commit::prepare(&side.join("alt"), "yan", &["a.txt".into()], None).unwrap();
    finish(plan).0.unwrap();
    assert_eq!(r.state().0, before);
    assert_eq!(r.git(&["log", "-1", "--format=%s", "yan"]), "yan");
    assert!(status(&side).unwrap().changes.is_empty());

    // A submodule is one line in the list: the commit it is on.
    let r = Repo::new();
    let part = Repo::new();
    let add = crate::git::fixture::ADD_MODULE;
    r.git(
        &[
            &["-c", "protocol.file.allow=always"][..],
            &add,
            &["--", part.dir.to_str().unwrap(), "parça"],
        ]
        .concat(),
    );
    r.commit("parça");
    let inside = |args: &[&str]| r.git(&[&["-C", "parça"], args].concat());
    inside(&["config", "user.name", "Deneme"]);
    inside(&["config", "user.email", "deneme@example.invalid"]);
    // What is only changed inside cannot be committed from here.
    r.write("parça/a.txt", "içeride\n");
    assert!(status(&r.dir).unwrap().changes.is_empty());
    inside(&["checkout", "-q", "--", "."]);
    inside(&["commit", "-q", "--allow-empty", "-m", "yeni"]);
    let changes = status(&r.dir).unwrap().changes;
    assert_eq!((changes.len(), &*changes[0].path), (1, "parça"));
    let plan = prepare(&r, "parça", &["parça"], None).unwrap();
    inside(&["commit", "-q", "--allow-empty", "-m", "daha yeni"]);
    assert_eq!(finish(plan).0.unwrap_err().message, CHANGED);
    commit(&r, "parça", &["parça"]);
    assert_eq!(short_status(&r), "");
    assert_eq!(last(&r), "M\tparça");

    // Other ways to store the index.
    for (key, value) in [
        ("core.splitIndex", "true"),
        ("index.version", "4"),
        ("feature.manyFiles", "true"),
        ("i18n.commitEncoding", "ISO-8859-9"),
    ] {
        let r = Repo::new();
        r.git(&["config", key, value]);
        r.write("b.txt", "hazır\n");
        r.git(&["add", "b.txt"]);
        r.write("a.txt", "x\n");
        commit(&r, "ışık", &["a.txt"]);
        let subject = r.git(&["log", "-1", "--format=%s", "--encoding=UTF-8"]);
        assert_eq!(subject, "ışık", "{key}");
        assert_eq!(
            (last(&r).as_str(), short_status(&r).as_str()),
            ("M\ta.txt", "A  b.txt")
        );
        r.git(&["fsck", "--strict"]);
    }

    // Longer ids, and branches in tables. Older versions of Git know neither.
    for option in ["--object-format=sha256", "--ref-format=reftable"] {
        let r = Repo::empty();
        fs::remove_dir_all(r.path(".git")).unwrap();
        if r.try_git(&["init", "-q", "--template=", option]).is_err() {
            continue;
        }
        r.git(&["config", "user.name", "Deneme"]);
        r.git(&["config", "user.email", "deneme@example.invalid"]);
        r.write("a.txt", "x\n");
        r.write("b.txt", "x\n");
        r.git(&["add", "b.txt"]);
        commit(&r, "ilk", &["a.txt"]);
        assert_eq!(
            (last(&r).as_str(), short_status(&r).as_str()),
            ("A\ta.txt", "A  b.txt")
        );
        r.write("a.txt", "y\n");
        let before = r.state();
        r.hook("pre-commit", "exit 1");
        let plan = prepare(&r, "iki", &["a.txt"], Some("yeni")).unwrap();
        assert!(finish(plan).0.is_err());
        assert_eq!(r.state(), before, "{option}");
        fs::remove_file(r.path(".git/hooks/pre-commit")).unwrap();
        let plan = prepare(&r, "iki", &["a.txt"], Some("yeni")).unwrap();
        finish(plan).0.unwrap();
        assert_eq!(short_status(&r), "A  b.txt");
    }
}

#[test]
fn a_commit_goes_to_the_branch_that_was_seen_or_nowhere() {
    let r = Repo::new();
    r.git(&["branch", "iş"]);
    r.write("a.txt", "yeni\n");
    let on = |seen| prepare(&r, "Bir", &["a.txt"], None).unwrap().on(seen);
    // Somebody has switched in a terminal.
    r.git(&["switch", "-q", "iş"]);
    let before = r.state();
    let why = on(Some("main")).unwrap_err();
    assert!(
        why.contains("main dalına commit edecektin") && why.contains("iş açık"),
        "{why}"
    );
    assert!(on(Some("")).unwrap_err().contains("Hiçbir dalda değilken"));
    assert_eq!(r.state(), before);
    // An older window tells nothing.
    assert!(on(None).is_ok());
    finish(on(Some("iş")).unwrap()).0.unwrap();
    // On no branch.
    r.git(&["switch", "-q", "--detach"]);
    r.write("a.txt", "daha yeni\n");
    assert!(on(Some("iş")).unwrap_err().contains("ayrık HEAD"));
    finish(on(Some("")).unwrap()).0.unwrap();
    // On a branch without a commit.
    let r = Repo::empty();
    r.write("a.txt", "ilk\n");
    let first = prepare(&r, "İlk", &["a.txt"], None).unwrap();
    assert!(first.clone().on(Some("iş")).is_err());
    finish(first.on(Some("main")).unwrap()).0.unwrap();
}
