use super::super::super::fixture::{ODD, Repo, same};
use super::super::super::status::status;
use super::*;
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
};

type Finished = (Outcome, Vec<Step>);
fn run(act: impl FnOnce(&mut dyn FnMut(Step), &AtomicBool) -> Outcome) -> Finished {
    let mut steps = vec![];
    let end = act(&mut |step| steps.push(step), &AtomicBool::new(false));
    (end, steps)
}
fn push(r: &Repo) -> Outcome {
    let push = Push::prepare(&r.dir)?;
    run(|report, cancel| push.run(report, cancel)).0
}
fn pull(r: &Repo) -> Outcome {
    let pull = Pull::prepare(&r.dir)?;
    run(|report, cancel| pull.run(report, cancel)).0
}
fn fetch_now(r: &Repo) -> Outcome {
    let fetch = Fetch::prepare(&r.dir)?;
    run(|report, cancel| fetch.run(report, cancel)).0
}
fn at(r: &Repo, place: &Path, name: &str) -> String {
    r.git(&["--git-dir", place.to_str().unwrap(), "rev-parse", name])
}
/// A repository whose `main` is on its remote already.
fn shared() -> (Repo, PathBuf) {
    let r = Repo::new();
    let origin = r.origin();
    push(&r).unwrap();
    (r, origin)
}
/// Somebody else changes a file on `main` and pushes it.
fn elsewhere(r: &Repo, name: &str, text: &str) -> String {
    let other = r.colleague();
    other.write(name, text);
    let new = other.commit("arkadaştan");
    other.git(&["push", "-q", "origin", "main"]);
    new
}

#[test]
fn the_first_push_creates_the_branch_and_follows_it() {
    let r = Repo::new();
    let origin = r.origin();
    r.git(&["switch", "-q", "-c", "özellik/ışık"]);
    r.write(ODD, "x\n");
    let new = r.commit("\u{202e}İkinci \"commit\"");
    let plan = Push::prepare(&r.path("alt")).unwrap();
    assert_eq!(plan.destination, "origin/özellik/ışık");
    assert!(same(Path::new(&plan.address), &origin));
    assert!(plan.first && !plan.default);
    assert_eq!(
        (plan.total, &*plan.commits),
        (2, &["İkinci \"commit\"".into(), "ilk".into()][..])
    );
    assert_eq!(plan.title(), "2 commit’i origin/özellik/ışık dalına gönder");
    assert!(plan.detail().contains("ilk kez") && plan.detail().contains("Commit · ilk"));
    let (end, steps) = run(|report, cancel| plan.run(report, cancel));
    assert!(end.unwrap().message.contains("dalı oluşturuldu"));
    assert_eq!(steps[0].phase, Phase::Push);
    assert_eq!(at(&r, &origin, "refs/heads/özellik/ışık"), new);
    let s = status(&r.dir).unwrap();
    assert_eq!(s.upstream.as_deref(), Some("origin/özellik/ışık"));
    assert_eq!((s.ahead, s.behind, s.gone), (0, 0, false));

    let refused = Push::prepare(&r.dir).unwrap_err();
    assert!(refused.contains("yeni commit yok"), "{refused}");
    r.commit("üç");
    let plan = Push::prepare(&r.dir).unwrap();
    assert_eq!(
        (plan.first, plan.total, &*plan.commits),
        (false, 1, &["üç".into()][..])
    );
    run(|report, cancel| plan.run(report, cancel)).0.unwrap();
    assert_eq!(at(&r, &origin, "refs/heads/özellik/ışık"), r.head());
}

#[test]
fn a_branch_made_from_the_default_one_never_lands_on_it() {
    let (r, origin) = shared();
    let main = r.head();
    // This follows origin/main, as Git does by itself in such a case.
    r.git(&["switch", "-q", "-c", "iş", "--track", "origin/main"]);
    r.commit("iş");
    let plan = Push::prepare(&r.dir).unwrap();
    assert_eq!((&*plan.destination, plan.default), ("origin/iş", false));
    run(|report, cancel| plan.run(report, cancel)).0.unwrap();
    assert_eq!(at(&r, &origin, "main"), main);
    assert_eq!(
        status(&r.dir).unwrap().upstream.as_deref(),
        Some("origin/iş")
    );

    // Another name on the remote is fine when it was chosen on purpose.
    r.git(&["switch", "-q", "-c", "yerel-ad", "--track", "origin/iş"]);
    r.commit("aynı dala");
    assert_eq!(Push::prepare(&r.dir).unwrap().destination, "origin/iş");
    r.git(&["switch", "-q", "main"]);
    r.commit("ana");
    let plan = Push::prepare(&r.dir).unwrap();
    assert!(plan.default && plan.detail().contains("varsayılan dalı"));
}

#[test]
fn a_fork_is_pushed_to_while_the_original_is_followed() {
    let (r, _) = shared();
    let fork = r.beside("çatal.git");
    r.git(&[
        "init",
        "-q",
        "--bare",
        "--template=",
        fork.to_str().unwrap(),
    ]);
    r.git(&["remote", "add", "çatal", fork.to_str().unwrap()]);
    r.git(&["config", "remote.pushDefault", "çatal"]);
    r.commit("çatala");
    let plan = Push::prepare(&r.dir).unwrap();
    assert_eq!((&*plan.destination, plan.first), ("çatal/main", true));
    run(|report, cancel| plan.run(report, cancel)).0.unwrap();
    assert_eq!(at(&r, &fork, "main"), r.head());
    let s = status(&r.dir).unwrap();
    assert_eq!(s.upstream.as_deref(), Some("origin/main"));
    assert_eq!((s.remote.as_deref(), s.ahead), (Some("çatal"), 1));
}

#[test]
fn every_address_of_a_push_is_named() {
    let (r, origin) = shared();
    let copy = r.beside("yedek.git");
    let (origin, copy) = (origin.to_str().unwrap(), copy.to_str().unwrap());
    r.git(&["init", "-q", "--bare", "--template=", copy]);
    for address in [origin, copy] {
        r.git(&["remote", "set-url", "--add", "--push", "origin", address]);
    }
    let new = r.commit("ikisine de");
    let plan = Push::prepare(&r.dir).unwrap();
    assert_eq!(plan.address, format!("{origin}, {copy}"));
    run(|report, cancel| plan.run(report, cancel)).0.unwrap();
    for address in [origin, copy] {
        assert_eq!(at(&r, Path::new(address), "main"), new);
    }
}

#[test]
fn a_push_is_refused_before_it_can_do_harm() {
    let r = Repo::empty();
    let refusal = || Push::prepare(&r.dir).unwrap_err();
    assert!(refusal().contains("henüz commit yok"));
    r.write("a.txt", "x\n");
    r.commit("ilk");
    assert!(refusal().contains("git remote add origin"));
    r.git(&["remote", "add", "bir", "/yok/bir"]);
    r.git(&["remote", "add", "iki", "/yok/iki"]);
    assert!(refusal().contains("remote.pushDefault"));
    r.git(&["switch", "-q", "--detach"]);
    assert!(refusal().contains("HEAD hiçbir dalda değil"));

    let (r, origin) = shared();
    let refusal = || Push::prepare(&r.dir).unwrap_err();
    let new = elsewhere(&r, "c.txt", "c\n");
    // Nobody fetched yet, so only the remote can say no. It is never forced.
    r.commit("benden");
    let failure = push(&r).unwrap_err();
    assert_eq!(failure.message, BEHIND, "{failure:?}");
    assert_eq!(at(&r, &origin, "main"), new);
    fetch_now(&r).unwrap();
    assert!(refusal().contains("Dallar ayrışmış: sende 1, origin/main dalında 1"));
    r.git(&["reset", "-q", "--hard", "HEAD^"]);
    assert!(refusal().contains("sende olmayan 1 commit var"));

    // Something new after the question.
    r.git(&["reset", "-q", "--hard", "origin/main"]);
    r.commit("bir");
    let plan = Push::prepare(&r.dir).unwrap();
    r.commit("iki");
    let (end, _) = run(|report, cancel| plan.run(report, cancel));
    assert_eq!(end.unwrap_err().message, CHANGED);
    assert_eq!(at(&r, &origin, "main"), new);
}

#[test]
fn hooks_on_both_sides_can_stop_a_push() {
    let (r, origin) = shared();
    let before = r.head();
    r.commit("yeni");
    r.hook("pre-push", "echo 'testler kırmızı' >&2; exit 1");
    let failure = push(&r).unwrap_err();
    assert!(
        failure.message.starts_with("pre-push hook’u"),
        "{failure:?}"
    );
    assert!(failure.output.contains("testler kırmızı"));
    r.hook("pre-push", "exit 0");
    let hook = origin.join("hooks");
    fs::create_dir_all(&hook).unwrap();
    fs::rename(r.path(".git/hooks/pre-push"), hook.join("pre-receive")).unwrap();
    fs::write(
        hook.join("pre-receive"),
        "#!/bin/sh\necho dal korumalı; exit 1\n",
    )
    .unwrap();
    let failure = push(&r).unwrap_err();
    assert!(
        failure
            .message
            .starts_with("Uzak depo gönderiyi kabul etmedi"),
        "{failure:?}"
    );
    assert!(failure.output.contains("dal korumalı"));
    assert_eq!(at(&r, &origin, "main"), before);
}

#[cfg(unix)]
#[test]
fn an_endless_push_can_be_cancelled() {
    let (r, origin) = shared();
    let before = r.head();
    r.commit("yeni");
    r.hook("pre-push", "echo başladı >&2; sleep 1000");
    let cancel = AtomicBool::new(false);
    let push = Push::prepare(&r.dir).unwrap();
    let end = push.run(
        &mut |step| {
            if step.phase == Phase::Hook("pre-push".into()) && step.line == "başladı" {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
        &cancel,
    );
    let failure = end.unwrap_err();
    assert!(
        failure.message.starts_with("Gönderme durduruldu"),
        "{failure:?}"
    );
    assert_eq!(at(&r, &origin, "main"), before);
    let left = fs::read_dir(r.path(".git")).unwrap();
    let locks = left.filter(|f| f.as_ref().unwrap().path().extension() == Some("lock".as_ref()));
    assert_eq!(locks.count(), 0);
}

#[test]
fn a_pull_only_moves_forward_and_keeps_local_changes() {
    let (r, _) = shared();
    let up_to_date = pull(&r).unwrap();
    assert!(up_to_date.message.contains("dalın güncel"));
    // Settings that would turn a merge into something else.
    r.git(&["config", "branch.main.mergeoptions", "--squash --no-commit"]);
    r.git(&["config", "merge.autoStash", "true"]);
    let new = elsewhere(&r, "a.txt", "arkadaşın\n");
    r.write("alt/b.txt", "benim\n");
    r.write("yeni.txt", "benim\n");
    let plan = Pull::prepare(&r.path("alt")).unwrap();
    assert_eq!(plan.source, "origin/main");
    let (end, steps) = run(|report, cancel| plan.run(report, cancel));
    assert_eq!(end.unwrap().message, "1 yeni commit alındı.");
    assert!(steps.iter().any(|s| s.phase == Phase::Update));
    assert_eq!(r.head(), new);
    assert_eq!(
        (r.read("a.txt"), r.read("alt/b.txt")),
        ("arkadaşın\n".into(), "benim\n".into())
    );

    // Three ways to be in the way: changed, not tracked, and ignored.
    for (name, ignore) in [("a.txt", false), ("yeni.txt", false), ("gizli.log", true)] {
        if ignore {
            r.write(".git/info/exclude", "*.log\n");
        }
        r.write(name, "tek kopya\n");
        elsewhere(&r, name, "daha yeni\n");
        let before = r.head();
        let failure = pull(&r).unwrap_err();
        assert!(failure.message.contains(name), "{failure:?}");
        assert!(
            failure
                .message
                .starts_with("Dalın ve dosyaların aynı kaldı")
        );
        assert_eq!((r.head(), r.read(name)), (before, "tek kopya\n".into()));
        if name == "a.txt" {
            r.git(&["checkout", "-q", "--", name]);
        } else {
            r.remove(name);
        }
        pull(&r).unwrap();
        assert_eq!(r.read(name), "daha yeni\n");
    }
}

#[test]
fn a_pull_that_ends_halfway_says_so() {
    let (r, _) = shared();
    elsewhere(&r, "a.txt", "arkadaşın\n");
    elsewhere(&r, "b.bin", "arkadaşın\n");
    r.write(".git/info/attributes", "*.bin filter=bozuk\n");
    for (name, value) in [("clean", "cat"), ("smudge", "false"), ("required", "true")] {
        r.git(&["config", &format!("filter.bozuk.{name}"), value]);
    }
    let before = r.head();
    let failure = pull(&r).unwrap_err();
    assert!(
        failure.message.contains("bazıları değişmiş olabilir")
            && !failure.message.contains("aynı kaldı"),
        "{failure:?}"
    );
    assert!(failure.output.contains("external filter"), "{failure:?}");
    assert_eq!((r.head(), &*r.read("a.txt")), (before, "arkadaşın\n"));
}

#[cfg(unix)]
#[test]
fn a_pull_can_be_stopped_once_the_files_are_there() {
    let (r, _) = shared();
    let new = elsewhere(&r, "a.txt", "arkadaşın\n");
    r.hook("post-merge", "echo başladı; sleep 60");
    let cancel = AtomicBool::new(false);
    let mut stop = |step: Step| {
        if step.line == "başladı" {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    };
    let started = Instant::now();
    let done = Pull::prepare(&r.dir).unwrap().run(&mut stop, &cancel);
    let done = done.unwrap();
    assert!(started.elapsed() < Duration::from_secs(45));
    assert_eq!(
        done.message,
        "1 yeni commit alındı.\nSonraki hook durduruldu."
    );
    assert_eq!((r.head(), &*r.read("a.txt")), (new, "arkadaşın\n"));
}

#[test]
fn a_pull_does_not_move_a_branch_that_was_opened_meanwhile() {
    let (r, _) = shared();
    elsewhere(&r, "a.txt", "arkadaşın\n");
    r.git(&["branch", "başka"]);
    // Runs in this repository while the pull waits for the remote.
    let slow = "git switch -q başka\nexec git upload-pack \"$@\"\n";
    fs::write(r.beside("yavaş.sh"), slow).unwrap();
    r.git(&["config", "remote.origin.uploadpack", "sh ../yavaş.sh"]);
    let before = r.git(&["for-each-ref", "refs/heads"]);
    assert_eq!(pull(&r).unwrap_err().message, CHANGED);
    assert_eq!(r.git(&["symbolic-ref", "--short", "HEAD"]), "başka");
    assert_eq!(r.git(&["for-each-ref", "refs/heads"]), before);
}

#[test]
fn a_pull_never_merges_or_guesses() {
    let (r, origin) = shared();
    elsewhere(&r, "c.txt", "c\n");
    let mine = r.commit("benden");
    r.git(&["config", "pull.rebase", "true"]);
    r.git(&["config", "merge.ff", "false"]);
    let failure = pull(&r).unwrap_err();
    assert!(
        failure.message.starts_with("Dallar ayrışmış: sende 1"),
        "{failure:?}"
    );
    assert_eq!(r.head(), mine);

    r.git(&["switch", "-q", "-c", "yalnız"]);
    let refused = Pull::prepare(&r.dir).unwrap_err();
    assert!(refused.contains("izlemiyor"), "{refused}");
    // A push may have sent the user here, because the branch exists there already.
    assert!(
        refused.contains("git branch --set-upstream-to"),
        "{refused}"
    );
    push(&r).unwrap();
    r.git(&[
        "--git-dir",
        origin.to_str().unwrap(),
        "update-ref",
        "-d",
        "refs/heads/yalnız",
    ]);
    r.git(&["update-ref", "-d", "refs/remotes/origin/yalnız"]);
    let failure = pull(&r).unwrap_err();
    assert!(failure.message.contains("uzakta yok"), "{failure:?}");
    r.git(&["switch", "-q", "--detach"]);
    assert!(
        Pull::prepare(&r.dir)
            .unwrap_err()
            .contains("hiçbir dalda değil")
    );
    // Fetching needs no branch.
    fetch_now(&r).unwrap();
}

#[test]
fn the_first_pull_of_an_empty_clone() {
    let (r, origin) = shared();
    let empty = Repo::empty();
    empty.git(&["remote", "add", "origin", origin.to_str().unwrap()]);
    empty.git(&["config", "branch.main.remote", "origin"]);
    empty.git(&["config", "branch.main.merge", "refs/heads/main"]);
    empty.write("benim.txt", "x\n");
    pull(&empty).unwrap();
    assert_eq!(empty.head(), r.head());
    assert_eq!(empty.read("a.txt"), "bir\niki\nüç\n");
    assert_eq!(empty.read("benim.txt"), "x\n");
}

/// A repository without a commit that follows the `main` of `origin`.
fn unborn(origin: &Path) -> Repo {
    let empty = Repo::empty();
    empty.git(&["remote", "add", "origin", origin.to_str().unwrap()]);
    empty.git(&["config", "branch.main.remote", "origin"]);
    empty.git(&["config", "branch.main.merge", "refs/heads/main"]);
    empty.write(".git/info/exclude", ".env\n*.log\ngizli\n");
    empty
}

#[test]
fn the_first_pull_never_writes_over_an_ignored_file() {
    let (r, origin) = shared();
    elsewhere(&r, ".env", "ANAHTAR=onların\n");
    elsewhere(&r, "gizli/b.txt", "onların\n");
    elsewhere(&r, "sonuç.log", "onların\n");
    pull(&r).unwrap();
    let refuses = |empty: &Repo, name: &str| {
        let failure = pull(empty).unwrap_err();
        assert!(failure.message.contains(name), "{failure:?}");
        assert!(failure.message.contains("aynı kaldı"), "{failure:?}");
        assert!(empty.try_git(&["rev-parse", "--verify", "HEAD"]).is_err());
        assert!(!empty.path("a.txt").exists(), "nothing was written");
    };
    // A file of the same name with other content.
    let empty = unborn(&origin);
    empty.write(".env", "ANAHTAR=benim\n");
    refuses(&empty, ".env");
    assert_eq!(empty.read(".env"), "ANAHTAR=benim\n");
    // With the same content nothing is lost.
    empty.write(".env", "ANAHTAR=onların\n");
    pull(&empty).unwrap();
    assert_eq!(
        (empty.head(), empty.read("a.txt")),
        (r.head(), r.read("a.txt"))
    );

    // A file where a folder has to be.
    let empty = unborn(&origin);
    empty.write("gizli", "benim\n");
    refuses(&empty, "gizli");
    assert_eq!(empty.read("gizli"), "benim\n");
    // A folder where a file has to be.
    let empty = unborn(&origin);
    empty.write("sonuç.log/not.txt", "benim\n");
    refuses(&empty, "sonuç.log");
    assert_eq!(empty.read("sonuç.log/not.txt"), "benim\n");
}

#[test]
fn the_first_pull_sees_an_ignored_file_through_small_and_capital_letters() {
    let (r, origin) = shared();
    elsewhere(&r, ".env", "ANAHTAR=onların\n");
    let empty = unborn(&origin);
    empty.write(".git/info/exclude", ".ENV\n.env\n");
    empty.write(".ENV", "ANAHTAR=benim\n");
    let folds = empty.path(".env").exists();
    assert_eq!(pull(&empty).is_err(), folds);
    assert_eq!(empty.read(".ENV"), "ANAHTAR=benim\n");
}

/// A filter can take something out of a file. Then the same commit is not the same file.
#[test]
fn the_first_pull_compares_files_as_they_are_on_disk() {
    let (r, origin) = shared();
    elsewhere(&r, ".env", "ANAHTAR=\n");
    let empty = unborn(&origin);
    empty.write(".git/info/attributes", ".env filter=sil\n");
    empty.git(&["config", "filter.sil.clean", "sed 's/=.*/=/'"]);
    empty.write(".env", "ANAHTAR=benim\n");
    assert!(pull(&empty).unwrap_err().message.contains(".env"));
    assert_eq!(empty.read(".env"), "ANAHTAR=benim\n");
}

#[test]
fn a_fetch_changes_neither_files_nor_branches() {
    let r = Repo::new();
    assert!(
        Fetch::prepare(&r.dir)
            .unwrap_err()
            .contains("git remote add")
    );
    let (r, _) = shared();
    let new = elsewhere(&r, "c.txt", "c\n");
    let before = r.head();
    let (end, steps) = {
        let fetch = Fetch::prepare(&r.path("alt")).unwrap();
        assert!(fetch.detail().contains("Kaynak · origin"));
        run(|report, cancel| fetch.run(report, cancel))
    };
    end.unwrap();
    assert_eq!(steps[0].phase, Phase::Fetch);
    assert_eq!(
        (r.head(), r.git(&["rev-parse", "origin/main"])),
        (before, new)
    );
    assert_eq!(status(&r.dir).unwrap().behind, 1);
    let fetch = Fetch::prepare(&r.dir).unwrap();
    let pull = Pull::prepare(&r.dir).unwrap();
    r.git(&["remote", "set-url", "origin", "/yok/böyle bir depo"]);
    // Not the address that was confirmed.
    for (end, _) in [
        run(|report, cancel| fetch.run(report, cancel)),
        run(|report, cancel| pull.run(report, cancel)),
    ] {
        assert_eq!(end.unwrap_err().message, CHANGED);
    }
    let failure = fetch_now(&r).unwrap_err();
    assert!(
        failure.message.starts_with("Uzak depo bulunamadı"),
        "{failure:?}"
    );
}

/// A server that wants a password, on this computer only. Returns its port.
fn locked() -> u16 {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in server.incoming().take(20) {
            let mut stream = stream.unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    port
}

#[test]
fn the_tags_of_an_address_are_read_from_anywhere() {
    let r = Repo::new();
    r.git(&["tag", "v0.9.3"]);
    r.git(&["tag", "-a", "v0.10.0", "-m", "yeni"]);
    let elsewhere = r.path("başka yer");
    fs::create_dir_all(&elsewhere).unwrap();
    let mut names = tags(&r.dir.to_string_lossy(), &elsewhere).unwrap();
    names.sort();
    assert_eq!(names, ["v0.10.0", "v0.9.3"]);
    assert!(tags("/yok/böyle bir depo", &elsewhere).is_err());
    // An address is no option, and a login that is missing is not asked for.
    assert!(tags("--upload-pack=touch x", &elsewhere).is_err());
    let start = Instant::now();
    let address = format!("http://127.0.0.1:{}/depo.git", locked());
    assert!(tags(&address, &elsewhere).is_err());
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_missing_login_fails_at_once_and_never_asks() {
    let (r, _) = shared();
    r.commit("yeni");
    // Git Credential Manager asks in a window of its own unless it is told not to.
    r.git(&[
        "config",
        "credential.helper",
        "!f() { echo \"$GCM_INTERACTIVE $(git config credential.interactive)\" > ../soran; }; f",
    ]);
    let port = locked();
    for login in ["", "ali:yanlış-parola@"] {
        let url = format!("http://{login}127.0.0.1:{port}/ali/proje.git");
        r.git(&["remote", "set-url", "origin", &url]);
        // Would open a window with a question.
        r.git(&["config", "core.askPass", "yok-böyle-bir-program"]);
        let plan = Push::prepare(&r.dir).unwrap();
        assert!(!plan.detail().contains("yanlış-parola"));
        let started = Instant::now();
        for failure in [push(&r).unwrap_err(), fetch_now(&r).unwrap_err()] {
            assert!(
                failure.message.starts_with("Uzak depo giriş istiyor"),
                "{failure:?}"
            );
            assert!(!failure.output.contains("yanlış-parola"), "{failure:?}");
        }
        assert!(started.elapsed() < Duration::from_secs(20));
        let told = fs::read_to_string(r.beside("soran")).unwrap();
        assert_eq!(told, "never false\n");
    }
}

#[cfg(unix)]
#[test]
fn ssh_gets_no_terminal_and_its_errors_are_explained() {
    use std::os::unix::fs::PermissionsExt;
    let (r, _) = shared();
    let ssh = r.beside("sahte-ssh");
    r.git(&[
        "config",
        "core.sshCommand",
        &format!("\"{}\"", ssh.display()),
    ]);
    r.git(&[
        "remote",
        "set-url",
        "origin",
        "git@ornek.invalid:ali/proje.git",
    ]);
    for (says, expected) in [
        // Reading from the terminal must fail and not wait.
        (
            "read x </dev/tty && echo 'sorabildi'; echo 'git@ornek.invalid: Permission denied (publickey).'",
            "Sunucu SSH anahtarını kabul etmedi",
        ),
        (
            "echo 'Host key verification failed.'",
            "Sunucunun SSH kimliği",
        ),
        (
            "echo 'ssh: Could not resolve hostname ornek.invalid: x'",
            "Sunucuya ulaşılamadı",
        ),
        (
            "[ \"$SSH_ASKPASS_REQUIRE\" = never ] && [ -z \"$SSH_ASKPASS\" ] && echo 'ERROR: Repository not found.'",
            "Uzak depo bulunamadı",
        ),
    ] {
        fs::write(&ssh, format!("#!/bin/sh\n{{ {says}; }} >&2\nexit 255\n")).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
        let failure = fetch_now(&r).unwrap_err();
        assert!(failure.message.starts_with(expected), "{failure:?}");
        assert!(!failure.output.contains("sorabildi"));
    }
    for missing in ["yok-böyle-bir-program", "yok-böyle-bir-program -v"] {
        r.git(&["config", "core.sshCommand", missing]);
        let failure = fetch_now(&r).unwrap_err();
        assert!(
            failure.message.contains("gereken bir program bulunamadı"),
            "{failure:?}"
        );
    }
}

#[test]
fn a_name_cannot_disguise_itself() {
    let r = Repo::new();
    let origin = r.origin();
    // Whoever owns a remote chooses the name of the branch that a clone starts on.
    let name = "a\u{202e}b";
    r.git(&["switch", "-q", "-c", name]);
    let plan = Push::prepare(&r.dir).unwrap();
    assert_eq!(plan.destination, "origin/a b");
    assert!(!(plan.title() + &plan.detail()).contains('\u{202e}'));
    let done = run(|report, cancel| plan.run(report, cancel)).0.unwrap();
    assert!(!done.message.contains('\u{202e}'), "{done:?}");
    assert_eq!(at(&r, &origin, name), r.head());
    let plan = Pull::prepare(&r.dir).unwrap();
    assert!(!(plan.title() + &plan.detail()).contains('\u{202e}'));
}

#[test]
fn the_page_belongs_to_the_branch_on_the_remote() {
    let (r, _) = shared();
    let page = || pull_request_page(&r.path("alt"));
    assert_eq!(page(), None);
    r.git(&["switch", "-q", "-c", "özellik/a"]);
    r.git(&[
        "remote",
        "set-url",
        "origin",
        "https://ali:gizli@github.com/ali/proje.git",
    ]);
    assert_eq!(
        page().as_deref(),
        Some("https://github.com/ali/proje/compare/%C3%B6zellik%2Fa?expand=1")
    );
    r.git(&[
        "remote",
        "set-url",
        "--push",
        "origin",
        "git@gitlab.com:ali/proje.git",
    ]);
    assert!(
        page()
            .unwrap()
            .starts_with("https://gitlab.com/ali/proje/-/")
    );
    r.git(&["switch", "-q", "--detach"]);
    assert_eq!(page(), None);
}

#[test]
fn only_a_push_is_told_to_pull_first() {
    let rejected = " ! [rejected] a -> origin/a (non-fast-forward)";
    assert_eq!(cause(rejected, true), Some(BEHIND));
    assert_eq!(cause(rejected, false), None);
    assert_eq!(cause("! [remote rejected] a -> a (x)", false), None);
    for push in [true, false] {
        let refused = cause("git@x: Permission denied (publickey).", push);
        assert!(refused.unwrap().contains("ssh-add"));
    }
}

#[test]
fn only_openssh_gets_the_option_against_questions() {
    for (command, quiet) in [
        ("ssh", true),
        ("ssh -i ~/.ssh/iş", true),
        ("/usr/bin/ssh -v", true),
        (r"'C:\Windows\System32\OpenSSH\ssh.exe'", true),
        ("\"C:/Program Files/Git/usr/bin/SSH.EXE\" -v", true),
        ("plink -batch", false),
        (r"'C:\Program Files\PuTTY\plink.exe'", false),
        ("sshpass -e ssh", false),
        ("", false),
    ] {
        let expected = quiet.then(|| format!("{command} -oBatchMode=yes"));
        assert_eq!(batch(command), expected, "{command}");
    }
}
