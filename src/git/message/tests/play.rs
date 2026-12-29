//! Whole runs. The script gets the arguments and the question that the program would get.
use super::super::program::{Host, Trouble};
use super::*;
use std::{process::Command, thread};

const GOOD: &str = r#"{"subject":"Kargo takibini ekle","body":"- neden: ışık\n- sonuç"}"#;
/// Takes in everything and finds the file that Codex answers in.
const TOP: &str = r#"cat > ../soru; printf '%s\n' "$@" > ../ne; pwd > ../nerede
while [ $# -gt 0 ]; do
  case "$1" in --output-last-message) out=$2;; --output-schema) schema=$2;; esac
  shift
done
"#;

struct Play<'a> {
    repo: &'a Repo,
    provider: Provider,
    time: Duration,
}
impl Play<'_> {
    fn run(&self, script: &str, cancel: &Arc<AtomicBool>) -> Result<Suggestion> {
        self.attempt(script, cancel).map_err(|f| f.words)
    }
    fn attempt(
        &self,
        script: &str,
        cancel: &Arc<AtomicBool>,
    ) -> std::result::Result<Suggestion, Failure> {
        let request = Request {
            dir: self.repo.dir.clone(),
            paths: all(self.repo),
            parts: vec![],
            provider: self.provider,
            account: Default::default(),
            model: None,
        };
        let script = format!("{TOP}{script}");
        let host = Host {
            provider: self.provider,
            model: Some("küçük"),
            store: String::new(),
            room: self.repo.beside("oda"),
            start: &|room| {
                let mut sh = Command::new("/bin/sh");
                sh.current_dir(room).args(["-c", &script, "sh"]);
                Ok(sh)
            },
            prove: &|_, _| Ok(()),
        };
        write(&commit(&request), &host, &Patience::new(cancel, self.time))
    }
}
/// A repository with a change, and the program of this provider.
fn play(r: &Repo, provider: Provider) -> Play<'_> {
    r.write("a.txt", "bir\niki buçuk\nüç\n");
    Play {
        repo: r,
        provider,
        time: TIME,
    }
}
fn say(r: &Repo, provider: Provider, script: &str) -> Result<Suggestion> {
    play(r, provider).run(script, &Arc::default())
}
fn beside(r: &Repo, name: &str) -> String {
    fs::read_to_string(r.beside(name)).unwrap_or_default()
}
fn trouble(r: &Repo, provider: Provider, script: &str) -> String {
    say(r, provider, script).unwrap_err()
}

#[test]
fn codex_answers_in_a_file_and_claude_on_the_screen() {
    let r = Repo::new();
    let _ = play(&r, Provider::Codex);
    let before = r.state();
    let script = format!(
        "echo \"$out\" > ../dosya; cat \"$schema\" > ../biçim; echo 'başka bir şey'; printf '%s' '{GOOD}' > \"$out\""
    );
    let s = say(&r, Provider::Codex, &script).unwrap();
    assert_eq!(s.subject, "Kargo takibini ekle");
    assert_eq!(s.text(), "Kargo takibini ekle\n\n- neden: ışık\n- sonuç");
    assert_eq!(s.stamp, stamp(&status(&r.dir).unwrap(), &names(&["a.txt"])));
    let question = beside(&r, "soru");
    assert!(question.contains("+iki buçuk\n") && question.contains("- ilk\n"));
    let given = beside(&r, "ne");
    let given = given.lines().collect::<Vec<_>>();
    assert_eq!(given[0], "exec");
    for option in [
        "--ephemeral",
        "--ignore-user-config",
        "features.shell_tool=false",
    ] {
        assert!(given.contains(&option), "{option}");
    }
    assert!(given.windows(2).any(|w| w == ["--sandbox", "read-only"]));
    assert!(given.windows(2).any(|w| w == ["--model", "küçük"]));
    assert_eq!(given.last(), Some(&"-"));
    let schema = beside(&r, "biçim");
    assert!(crate::json::parse(schema.as_bytes()).is_some());
    // It ran in the empty folder, and the files went away with theirs.
    let room = r.beside("oda");
    assert!(super::super::super::fixture::same(
        Path::new(beside(&r, "nerede").trim()),
        &room
    ));
    assert_eq!(fs::read_dir(&room).unwrap().count(), 0);
    let file = beside(&r, "dosya");
    let file = Path::new(file.trim());
    assert!(file.is_absolute() && !file.parent().unwrap().exists());

    let answer = format!(
        r#"{{"type":"result","subtype":"success","is_error":false,"result":"","structured_output":{GOOD}}}"#
    );
    let s = say(&r, Provider::Claude, &format!("printf '%s' '{answer}'")).unwrap();
    assert_eq!(s.subject, "Kargo takibini ekle");
    let given = beside(&r, "ne");
    let given = given.lines().collect::<Vec<_>>();
    // No tool has the empty name.
    assert!(given.windows(2).any(|w| w == ["--tools", ""]));
    for option in [
        "--print",
        "--safe-mode",
        "--strict-mcp-config",
        "--no-session-persistence",
    ] {
        assert!(given.contains(&option), "{option}");
    }
    assert_eq!(r.state(), before);
}

/// Claude Code puts the content of a file in the place of its name behind an @, unless it is told
/// not to. Rules for assistants and many other files are full of such names.
#[test]
fn a_name_in_the_patch_brings_no_other_file() {
    let r = Repo::new();
    r.write("CLAUDE.md", "Önce @~/.claude/notlar.md dosyasını oku.\n");
    let answer = format!(r#"{{"type":"result","structured_output":{GOOD}}}"#);
    let script =
        format!("echo \"$CLAUDE_CODE_DISABLE_ATTACHMENTS\" > ../ekler; printf '%s' '{answer}'");
    say(&r, Provider::Claude, &script).unwrap();
    assert!(beside(&r, "soru").contains("+Önce @~/.claude/notlar.md dosyasını oku.\n"));
    assert_eq!(beside(&r, "ekler").trim(), "1");
    // And no file may be read, whoever asks for it.
    let given = beside(&r, "ne");
    let settings = given
        .lines()
        .skip_while(|line| *line != "--settings")
        .nth(1);
    let settings = crate::json::parse(settings.unwrap().as_bytes()).unwrap();
    assert!(settings["disableAllHooks"].yes());
    let denied = settings["permissions"]["deny"].items();
    assert!(denied.iter().any(|rule| rule.text() == "Read(//**)"));
}

#[test]
fn chatter_is_no_trouble_and_another_shape_is() {
    let r = Repo::new();
    let framed =
        format!("echo 'Tabii, işte {{bu}}:'; echo '```json'; printf '%s\\n' '{GOOD}' '```'");
    for provider in Provider::ALL {
        let s = say(&r, provider, &framed).unwrap();
        assert_eq!(s.subject, "Kargo takibini ekle");
        let unclear = Trouble::Unclear.words(provider);
        for useless in [
            r#"echo '{"title":"Kargo"}'"#,
            r#"echo '{"subject":"...","body":"GIZLI"}'"#,
            "echo 'Kargo takibini ekle'",
            "true",
        ] {
            assert_eq!(trouble(&r, provider, useless), unclear, "{useless}");
        }
    }
}

#[test]
fn a_program_that_fails_is_told_in_our_words() {
    let r = Repo::new();
    r.write("sınır.txt", "usage limit\n");
    let of = |provider, script: &str| trouble(&r, provider, script);
    let closed = |code| Trouble::Closed(code).words(Provider::Codex);
    // A message does not count when the program failed after it.
    let late = format!("printf '%s' '{GOOD}' > \"$out\"; exit 3");
    assert_eq!(of(Provider::Codex, &late), closed(Some(3)));
    assert_eq!(of(Provider::Codex, "kill -9 $$"), closed(None));
    // Codex repeats the question. What is in it says nothing about the trouble.
    assert_eq!(
        of(Provider::Codex, "cat ../soru >&2; exit 1"),
        closed(Some(1))
    );
    let quota = "cat ../soru >&2; echo 'ERROR: You have hit your usage limit. GIZLI' >&2; exit 1";
    assert_eq!(
        of(Provider::Codex, quota),
        Trouble::Quota.words(Provider::Codex)
    );
    let login = r#"echo '{"type":"result","subtype":"success","is_error":true,"result":"Not logged in GIZLI"}'; exit 1"#;
    assert_eq!(
        of(Provider::Claude, login),
        Trouble::Login.words(Provider::Claude)
    );
    let old = "echo \"error: unknown option '--safe-mode'\" >&2; exit 1";
    assert_eq!(
        of(Provider::Claude, old),
        Trouble::Old.words(Provider::Claude)
    );
    // It could not even be started.
    let request = Request {
        dir: r.dir.clone(),
        paths: all(&r),
        parts: vec![],
        provider: Provider::Codex,
        account: Default::default(),
        model: None,
    };
    let blame = |prove: &dyn Fn(&Path, &Patience<'_>) -> Result<()>| {
        let host = Host {
            provider: Provider::Codex,
            model: None,
            store: String::new(),
            room: r.beside("oda"),
            start: &|_| Ok(Command::new("/ortak/böyle/bir/program/yok")),
            prove,
        };
        let cancel = Arc::default();
        write(&commit(&request), &host, &Patience::new(&cancel, TIME)).unwrap_err()
    };
    let error = blame(&|_, _| Ok(()));
    assert_eq!(error, unable(Trouble::Unstarted.words(Provider::Codex)));
    // Without a proven sign-in nothing starts.
    let login = Trouble::Login.words(Provider::Codex);
    let error = blame(&|_, _| Err(login.clone()));
    assert_eq!(error, unable(login));
    // A key in a file is a reason for every assistant.
    r.write("a.txt", "api_key: 'çok-gizli-değer'\n");
    let error = blame(&|_, _| panic!("nothing may start"));
    assert!(error.words.contains("1. satırında") && !error.assistant);
}

#[test]
fn a_program_without_an_end_is_stopped() {
    let r = Repo::new();
    let start = Instant::now();
    for provider in Provider::ALL {
        let words = trouble(&r, provider, "echo $$ > ../kim; yes");
        assert_eq!(words, Trouble::Endless.words(provider));
        gone(&r);
    }
    // Silence.
    let quiet = Play {
        time: Duration::from_millis(1500),
        ..play(&r, Provider::Codex)
    };
    let end = quiet.run("echo $$ > ../kim; sleep 1000", &Arc::default());
    assert_eq!(end, Err(LATE.into()));
    gone(&r);
    assert!(
        start.elapsed() < Duration::from_secs(60),
        "{:?}",
        start.elapsed()
    );
}

/// The program has answered and is gone, but something that it started goes on talking.
#[test]
fn words_after_the_end_are_not_awaited_for_ever() {
    let r = Repo::new();
    let codex = format!("printf '%s' '{GOOD}' > \"$out\"");
    let claude = format!(r#"printf '%s' '{{"type":"result","structured_output":{GOOD}}}'"#);
    // Both end with the file, or by themselves long after this test has failed.
    let on = "end=$(($(date +%s) + 40)); on() { [ -e ../sürer ] && [ $(date +%s) -lt $end ]; }";
    let words = "while on; do echo x; sleep 0.1; done";
    let flood = "yes & while on; do sleep 0.1; done; kill $!";
    for (provider, answer, talk) in [
        (Provider::Codex, codex, words),
        (Provider::Claude, claude, flood),
    ] {
        fs::write(r.beside("sürer"), "").unwrap();
        let script = format!("echo $$ > ../kim; {on}; ({talk}) >&2 & {answer}");
        let start = Instant::now();
        let message = say(&r, provider, &script);
        let took = start.elapsed();
        fs::remove_file(r.beside("sürer")).unwrap();
        gone(&r);
        assert_eq!(message.unwrap().subject, "Kargo takibini ekle");
        assert!(took < Duration::from_secs(25), "{provider}: {took:?}");
    }
}

#[test]
fn the_user_can_stop_at_any_time() {
    let r = Repo::new();
    let cancel = Arc::default();
    let player = play(&r, Provider::Codex);
    let start = Instant::now();
    let end = thread::scope(|s| {
        // The program has a child of its own.
        let script = "dirname \"$out\" > ../klasör; echo $$ > ../kim; sleep 1000 & sleep 1000";
        let run = s.spawn(|| player.run(script, &cancel));
        while beside(&r, "kim").is_empty() && start.elapsed() < Duration::from_secs(60) {
            thread::sleep(Duration::from_millis(10));
        }
        cancel.store(true, Ordering::Relaxed);
        run.join().unwrap()
    });
    assert_eq!(end, Err(STOPPED.into()));
    assert!(start.elapsed() < Duration::from_secs(60));
    gone(&r);
    let temp = beside(&r, "klasör");
    assert!(!temp.trim().is_empty() && !Path::new(temp.trim()).exists());
    // Stopped before it began, the program is not even started.
    assert_eq!(player.run("echo $$ > ../kim", &cancel), Err(STOPPED.into()));
    assert!(!r.beside("kim").exists());
}
/// Git gives the content of a file to such a filter first, as with large files elsewhere. This one
/// is only slow when somebody asks for the patch.
#[test]
fn a_git_that_hangs_is_stopped_too() {
    let r = Repo::new();
    let filter = "case $(ps -o args= -p $PPID) in *a.txt) ps -o pgid= -p $$ > ../kim; sleep 1000;; esac; cat";
    r.git(&["config", "filter.slow.clean", filter]);
    r.write(".gitattributes", "a.txt filter=slow\n");
    r.write("a.txt", "bir\niki buçuk\nüç\n");
    let request = Request {
        dir: r.dir.clone(),
        paths: names(&["a.txt"]),
        parts: vec![],
        provider: Provider::Codex,
        account: Default::default(),
        model: None,
    };
    let ask = |patience: &Patience<'_>| {
        let host = Host {
            provider: Provider::Codex,
            model: None,
            store: String::new(),
            room: r.beside("oda"),
            start: &|_| panic!("nothing may start"),
            prove: &|_, _| panic!("nobody may be asked"),
        };
        write(&commit(&request), &host, patience)
    };
    let cancel = Arc::default();
    let start = Instant::now();
    let (end, took) = thread::scope(|s| {
        let run = s.spawn(|| ask(&Patience::new(&cancel, TIME)));
        while beside(&r, "kim").is_empty() && start.elapsed() < Duration::from_secs(60) {
            thread::sleep(Duration::from_millis(10));
        }
        cancel.store(true, Ordering::Relaxed);
        let start = Instant::now();
        (run.join().unwrap(), start.elapsed())
    });
    assert_eq!(end, Err(STOPPED.to_owned().into()));
    assert!(took < Duration::from_secs(30), "{took:?}");
    gone(&r);
    // The time counts for Git as well.
    let cancel = Arc::default();
    let start = Instant::now();
    let end = ask(&Patience::new(&cancel, Duration::from_secs(4)));
    let took = start.elapsed();
    assert_eq!(end, Err(LATE.to_owned().into()));
    assert!(took < Duration::from_secs(30), "{took:?}");
    let _ = fs::remove_file(r.beside("kim"));
}
/// The group of the program has no member left.
fn gone(r: &Repo) {
    let group = beside(r, "kim");
    let there = || {
        let mut kill = Command::new("/bin/kill");
        let kill = kill.args(["-0", "--", &format!("-{}", group.trim())]);
        kill.output().unwrap().status.success()
    };
    assert!(!group.trim().is_empty());
    // A killed grandchild waits a moment for somebody to take note of its end.
    let start = Instant::now();
    while there() && start.elapsed() < Duration::from_secs(20) {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!there(), "somebody is still running");
    let _ = fs::remove_file(r.beside("kim"));
}
