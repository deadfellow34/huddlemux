#![cfg(unix)]
use super::*;
use crate::{git::fixture::Repo, git::wire::errand::Face, json};

fn ask(errands: &mut Errands, repo: &Repo, words: &str) -> Result<String, String> {
    let v = json::parse(words.as_bytes()).unwrap();
    errands.answer(&v, &repo.dir, true, false)
}
/// Begins it and waits for its end.
fn whole(errands: &mut Errands, repo: &Repo, fields: &str) -> String {
    let words = format!(r#"{{"action":"begin",{fields}}}"#);
    let begun = ask(errands, repo, &words).unwrap();
    let key = field(&begun, "run");
    let start = Instant::now();
    loop {
        let words = format!(r#"{{"action":"follow","run":"{key}"}}"#);
        let told = ask(errands, repo, &words).unwrap();
        if !told.contains(r#""pending":true"#) {
            return told;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{fields}");
        thread::sleep(Duration::from_millis(5));
    }
}
fn field(text: &str, key: &str) -> String {
    json::parse(text.as_bytes()).unwrap()[key].text().to_owned()
}
fn code(told: &str) -> String {
    json::parse(told.as_bytes()).unwrap()["done"]["code"]
        .text()
        .to_owned()
}
fn bin(repo: &Repo) -> Errands {
    // No test may write into the folder of the user.
    Errands::with(Tools {
        store: Some(repo.beside("kayit")),
        ..Tools::default()
    })
}
#[test]
fn the_lines_of_a_commit_can_be_read_before_it_is_made() {
    let r = Repo::new();
    r.write("a.txt", "yeni\n");
    r.write("b.txt", "bu kalsın\n");
    let mut e = Errands::default();
    let fields = r#""message":"İki","paths":["a.txt"]"#;
    let told = whole(&mut e, &r, &format!(r#""what":"review",{fields}"#));
    let v = json::parse(told.as_bytes()).unwrap();
    let patch = v["done"]["patch"].text();
    assert!(
        patch.contains("+yeni") && !patch.contains("kalsın"),
        "{told}"
    );
    let commit = |review: &str| format!(r#""what":"commit",{fields},"review":{}"#, quote(review));
    let head = r.head();
    let told = whole(&mut e, &r, &commit("başka satırlar"));
    assert!(
        told.starts_with(r#"{"failed""#) && r.head() == head,
        "{told}"
    );
    let told = whole(&mut e, &r, &commit(patch));
    assert!(told.starts_with(r#"{"done""#) && r.head() != head, "{told}");
}

#[test]
fn commits_are_sent_only_after_a_yes_and_taken_only_forward() {
    let r = Repo::new();
    let origin = r.origin();
    let mut e = Errands::default();
    r.write("a.txt", "yeni\n");
    let told = whole(
        &mut e,
        &r,
        r#""what":"commit","message":"İki","paths":["a.txt"]"#,
    );
    assert!(told.starts_with(r#"{"done":{"message":"#), "{told}");
    let told = whole(&mut e, &r, r#""what":"push""#);
    let v = json::parse(told.as_bytes()).unwrap();
    let Some(Face::Push { to, first, .. }) = Face::read(&v["done"]) else {
        panic!("{told}")
    };
    assert_eq!((&*to, first), ("origin/main", true));
    let there = || {
        std::fs::read_dir(origin.join("refs/heads"))
            .unwrap()
            .count()
    };
    assert_eq!(there(), 0, "nobody has said yes");
    let odd = r#"{"action":"begin","what":"go","code":"başka"}"#;
    assert!(ask(&mut e, &r, odd).is_err());
    let go = format!(r#""what":"go","code":"{}""#, code(&told));
    let told = whole(&mut e, &r, &go);
    assert!(told.contains("origin/main") && there() == 1, "{told}");
    // The code counts once.
    let again = format!(r#"{{"action":"begin",{go}}}"#);
    assert!(ask(&mut e, &r, &again).is_err());
    let other = r.colleague();
    other.write("b.txt", "x");
    other.commit("başkasından");
    other.git(&["push", "-q"]);
    assert!(whole(&mut e, &r, r#""what":"fetch""#).starts_with(r#"{"done""#));
    assert!(!r.path("b.txt").exists());
    assert!(whole(&mut e, &r, r#""what":"pull""#).starts_with(r#"{"done""#));
    assert!(r.path("b.txt").exists());
    // Both sides have moved on: nothing is forced, and nothing is merged unasked.
    other.commit("onların");
    other.git(&["push", "-q"]);
    let head = r.commit("bizim");
    let told = whole(&mut e, &r, r#""what":"pull""#);
    assert!(told.starts_with(r#"{"failed""#), "{told}");
    assert_eq!(r.head(), head);
}

#[test]
fn thrown_and_put_aside_changes_come_back() {
    let r = Repo::new();
    let mut e = bin(&r);
    r.write("a.txt", "değişti\n");
    r.write("yeni.txt", "yeni\n");
    let told = whole(&mut e, &r, r#""what":"throw","paths":["a.txt","yeni.txt"]"#);
    assert_eq!(r.read("a.txt"), "değişti\n");
    let go = format!(r#""what":"go","code":"{}""#, code(&told));
    let told = whole(&mut e, &r, &go);
    assert!(told.contains("Bağlantı kapanana kadar"), "{told}");
    assert!(r.read("a.txt") == "bir\niki\nüç\n" && !r.path("yeni.txt").exists());
    let state = whole(&mut e, &r, r#""what":"state""#);
    assert!(state.contains(r#""bin":"2 dosya""#), "{state}");
    whole(&mut e, &r, r#""what":"restore""#);
    assert!(r.read("a.txt") == "değişti\n" && r.path("yeni.txt").exists());
    let told = whole(&mut e, &r, r#""what":"aside""#);
    let go = format!(r#""what":"go","code":"{}""#, code(&told));
    whole(&mut e, &r, &go);
    assert!(!r.path("yeni.txt").exists());
    let state = whole(&mut e, &r, r#""what":"state""#);
    let v = json::parse(state.as_bytes()).unwrap();
    let id = v["done"]["aside"]["id"].text().to_owned();
    let other = whole(&mut e, &r, r#""what":"return","lying":"0123456789""#);
    assert!(other.contains("artık yok"), "{other}");
    whole(&mut e, &r, &format!(r#""what":"return","lying":"{id}""#));
    assert_eq!(r.read("a.txt"), "değişti\n");
}

#[test]
fn a_hook_that_hangs_is_stopped_and_other_requests_go_on() {
    let r = Repo::new();
    r.hook("pre-commit", "echo bekliyor; sleep 60");
    r.write("a.txt", "yeni\n");
    let mut e = Errands::default();
    let words = r#"{"action":"begin","what":"commit","message":"İki","paths":["a.txt"]}"#;
    let key = field(&ask(&mut e, &r, words).unwrap(), "run");
    let follow = format!(r#"{{"action":"follow","run":"{key}"}}"#);
    let start = Instant::now();
    while !ask(&mut e, &r, &follow)
        .unwrap()
        .contains("hook:pre-commit")
    {
        assert!(start.elapsed() < Duration::from_secs(30));
        thread::sleep(Duration::from_millis(5));
    }
    assert!(e.running());
    assert!(whole(&mut e, &r, r#""what":"past","words":"ilk""#).contains(r#""subject":"ilk""#));
    ask(&mut e, &r, &format!(r#"{{"action":"stop","run":"{key}"}}"#)).unwrap();
    let start = Instant::now();
    while ask(&mut e, &r, &follow).unwrap().contains("pending") {
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!e.running() && r.git(&["log", "--format=%s"]) == "ilk");
}

#[test]
fn without_permission_there_are_only_looks() {
    let r = Repo::new();
    let mut e = Errands::default();
    let mut may = |words: &str| {
        let v = json::parse(words.as_bytes()).unwrap();
        e.answer(&v, &r.dir, false, false)
    };
    for what in ["state", "past", "page"] {
        may(&format!(r#"{{"action":"begin","what":"{what}"}}"#)).unwrap();
    }
    for what in [
        "commit", "push", "go", "pull", "fetch", "throw", "restore", "aside", "return", "forget",
        "finish", "quit", "tie", "suggest", "create", "merge", "let-go",
    ] {
        let told = may(&format!(r#"{{"action":"begin","what":"{what}"}}"#));
        assert_eq!(told, Err(READ_ONLY.into()), "{what}");
    }
}

#[test]
fn what_moves_files_waits_for_an_assistant() {
    let r = Repo::new();
    r.write("a.txt", "yeni\n");
    let mut e = bin(&r);
    let told = whole(&mut e, &r, r#""what":"throw","paths":["a.txt"]"#);
    let go = format!(
        r#"{{"action":"begin","what":"go","code":"{}"}}"#,
        code(&told)
    );
    let v = json::parse(go.as_bytes()).unwrap();
    assert!(e.moves(&v));
    let busy = e.answer(&v, &r.dir, true, true);
    assert_eq!(busy, Err(AT_WORK.into()));
    let push = json::parse(br#"{"action":"begin","what":"push"}"#).unwrap();
    assert!(!e.moves(&push));
    assert_eq!(r.read("a.txt"), "yeni\n");
}

#[test]
fn an_assistant_here_writes_about_the_chosen_files() {
    let r = Repo::new();
    let mut e = Errands::with(Tools {
        writer: Arc::new(|wish, since, _| match since {
            None if wish.paths == ["a.txt"] && !wish.account.usual() => {
                Err(wish.account.to_string().into())
            }
            None if wish.paths == ["a.txt"] => Ok(Suggestion {
                subject: "Kısa \"söz\"".into(),
                body: "Bir\nİki".into(),
                note: String::new(),
                stamp: u64::MAX,
            }),
            _ => Err(String::from("olmaz").into()),
        }),
        ..Tools::default()
    });
    let ask = r#""what":"suggest","provider":"claude","paths":["a.txt"]"#;
    let told = whole(&mut e, &r, ask);
    let v = json::parse(told.as_bytes()).unwrap();
    let words = errand::read_suggestion(&v["done"]).unwrap();
    assert_eq!((&*words.subject, words.stamp), ("Kısa \"söz\"", u64::MAX));
    // The account of the chat pays for it, and nobody else does.
    let other = format!(r#"{ask},"account":"00000000000000a2""#);
    let told = whole(&mut e, &r, &other);
    let v = json::parse(told.as_bytes()).unwrap();
    let failed = errand::read_suggestion(&v["done"]).unwrap_err();
    assert_eq!(failed.words, "00000000000000a2");
    let odd = format!(r#"{{"action":"begin",{ask},"account":"../2"}}"#);
    assert!(self::ask(&mut e, &r, &odd).is_err());
    let ask = r#""what":"introduce","provider":"claude","since":"abc""#;
    let told = whole(&mut e, &r, ask);
    let v = json::parse(told.as_bytes()).unwrap();
    assert_eq!(
        errand::read_suggestion(&v["done"]).unwrap_err().words,
        "olmaz"
    );
}

#[test]
fn a_missing_login_is_told_for_the_computer_that_lacks_it() {
    let r = Repo::new();
    // Refused at once: nothing listens there, and nobody can be asked.
    r.git(&["remote", "add", "origin", "https://127.0.0.1:9/a.git"]);
    let mut e = Errands::default();
    let told = whole(&mut e, &r, r#""what":"fetch""#);
    assert!(told.contains("Sunucuya ulaşılamadı"), "{told}");
    let words = crate::git::write::told_away(
        "Uzak depo bağlandı, ama yenilikleri alınamadı. Uzak depo giriş istiyor, ama kayıtlı geçerli bir giriş yok. Terminalde bir kez git fetch çalıştırıp giriş yap, sonra tekrar dene.",
    );
    assert!(words.contains("O bilgisayarın terminalinde"), "{words}");
    let fake = r.beside("gh");
    std::fs::write(&fake, "#!/bin/sh\necho 'run gh auth login' >&2; exit 4\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    r.git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/ali/proje",
    ]);
    let mut e = Errands::with(Tools {
        gh: |dir| Some(Gh::at(dir.parent()?.join("gh"))),
        ..Tools::default()
    });
    let told = whole(&mut e, &r, r#""what":"request""#);
    assert!(told.contains("Uzak bilgisayarda gh"), "{told}");
}

#[test]
fn only_a_pull_request_of_the_open_folder_is_looked_at() {
    use std::os::unix::fs::PermissionsExt;
    const VIEW: &str = r#"{"nameWithOwner":"ali/proje","isFork":false,"parent":null,"isPrivate":true,"defaultBranchRef":{"name":"main"}}"#;
    let r = Repo::new();
    r.git(&["remote", "add", "origin", "https://github.com/ali/proje"]);
    let fake = r.beside("gh");
    let calls = r.beside("calls");
    let script = format!(
        "#!/bin/sh\nprintf '%s|' \"$@\" >> \"$(dirname \"$0\")/calls\"\n[ \"$1\" = repo ] && echo '{VIEW}'\n[ \"$1-$2\" = pr-list ] && echo '[]'\nexit 0\n"
    );
    std::fs::write(&fake, script).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut e = Errands::with(Tools {
        gh: |dir| Some(Gh::at(dir.parent()?.join("gh"))),
        ..Tools::default()
    });
    let told = whole(&mut e, &r, r#""what":"request""#);
    let v = json::parse(told.as_bytes()).unwrap();
    let known = crate::git::request::Known::read(&v["done"]["known"]).unwrap();
    let own = known.write();
    // The window names it, so it can name another one that this login can see.
    let other = own.replace("ali/proje", "ali/gizli");
    for what in ["watch", "let-go"] {
        let ask = |known: &str| format!(r#""what":"{what}","known":{known}"#);
        let told = whole(&mut e, &r, &ask(&other));
        assert!(told.contains("açık klasörün deposunda değil"), "{told}");
        let told = whole(&mut e, &r, &ask(&own));
        assert!(!told.contains("deposunda değil"), "{told}");
        // Another connection has not asked for it yet, and looks itself.
        let mut later = Errands::with(Tools {
            gh: |dir| Some(Gh::at(dir.parent()?.join("gh"))),
            ..Tools::default()
        });
        let told = whole(&mut later, &r, &ask(&own));
        assert!(!told.contains("deposunda değil"), "{told}");
    }
    assert!(!std::fs::read_to_string(calls).unwrap().contains("gizli"));
}
