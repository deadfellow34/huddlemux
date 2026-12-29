//! Over real repositories, with a shell script that answers like `gh` and writes down what it
//! was asked. The real one is never started.
#![cfg(unix)]
use super::super::fixture::Repo;
use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

const VIEW: &str = r#"{"nameWithOwner":"ali/proje","isFork":false,"parent":null,"isPrivate":true,"defaultBranchRef":{"name":"main"}}"#;
const NONE: &str = "[]";
const OPEN: &str = r#"[
 {"number":9,"title":"başkasının","state":"OPEN","isDraft":false,"url":"https://github.com/ali/proje/pull/9","baseRefName":"main","headRepositoryOwner":{"login":"veli"},"statusCheckRollup":[]},
 {"number":8,"title":"eski","state":"CLOSED","isDraft":false,"url":"https://github.com/ali/proje/pull/8","baseRefName":"main","headRepositoryOwner":{"login":"Ali"},"statusCheckRollup":[]},
 {"number":7,"title":"İşi yap\u001b[31m","state":"OPEN","isDraft":false,"url":"https://github.com/ali/proje/pull/7","baseRefName":"main","headRepositoryOwner":{"login":"Ali"},"statusCheckRollup":[
  {"__typename":"CheckRun","name":"test","workflowName":"CI","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/ali/proje/actions/runs/1/job/2"},
  {"__typename":"CheckRun","name":"biçim","workflowName":"CI","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/ali/proje/actions/runs/1/job/3"},
  {"__typename":"CheckRun","name":"yayın","workflowName":"","status":"IN_PROGRESS","conclusion":"","detailsUrl":"javascript:alert(1)"},
  {"__typename":"StatusContext","context":"dış denetim","state":"PENDING","targetUrl":"https://ornek.test/1"}]}]"#;

/// Answers with the files beside it. Every call is written down with its input.
struct Fake {
    dir: PathBuf,
    gh: Gh,
}
impl Fake {
    fn new(r: &Repo) -> Self {
        let dir = r.beside("gh");
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("gh");
        fs::write(
            &script,
            r#"#!/bin/sh
cd "$(dirname "$0")" || exit 9
for a in "$@"; do printf '%s|' "$a" >> calls; done
printf '\n' >> calls
[ "$1-$2" = pr-create ] && cat > input
if [ -f "$1-$2.err" ]; then cat "$1-$2.err" >&2; rm "$1-$2.err"; exit 1; fi
if [ "$3" = github.com/asil/proje ]; then cat parent; exit 0; fi
[ -f "$1-$2" ] && cat "$1-$2"
exit 0
"#,
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let fake = Self {
            gh: Gh::at(script),
            dir,
        };
        fake.says("repo-view", VIEW);
        fake.says("pr-list", NONE);
        fake
    }
    fn says(&self, what: &str, words: &str) {
        fs::write(self.dir.join(what), words).unwrap()
    }
    fn read(&self, what: &str) -> String {
        fs::read_to_string(self.dir.join(what)).unwrap_or_default()
    }
    fn look(&self, r: &Repo) -> std::result::Result<Known, Trouble> {
        look(&self.gh, &r.dir, &AtomicBool::new(false))
    }
}
/// A branch with one commit that GitHub has and one that it does not.
fn branch() -> Repo {
    let r = Repo::new();
    r.git(&["remote", "add", "origin", "git@github.com:ali/proje.git"]);
    r.git(&["update-ref", "refs/remotes/origin/main", "main"]);
    r.git(&["switch", "-q", "-c", "özellik/iş"]);
    r.write("a.txt", "iki\n");
    r.commit("İşi yap\n\nNedeni burada.");
    r.git(&["update-ref", "refs/remotes/origin/özellik/iş", "HEAD"]);
    r.write("a.txt", "üç\n");
    r.commit("İşi bitir");
    r
}
fn draft(title: &str, text: &str) -> Draft {
    Draft {
        title: title.into(),
        text: text.into(),
        base: "main".into(),
        draft: true,
    }
}

#[test]
fn the_branch_is_read_without_asking_anybody() {
    let r = branch();
    let spot = Spot::find(&r.dir).unwrap().unwrap();
    assert_eq!((&*spot.branch, spot.unsent), ("özellik/iş", Some(1)));
    let all = brought(&r.dir).unwrap();
    assert_eq!((all.total, &*all.text), (2, "- İşi yap\n- İşi bitir"));
    assert_eq!((&*all.title, all.commits.len()), ("", 2));
    r.git(&["reset", "-q", "--hard", "HEAD~1"]);
    let all = brought(&r.dir).unwrap();
    assert_eq!((&*all.title, &*all.text), ("İşi yap", "Nedeni burada."));
    r.git(&["switch", "-q", "-c", "gönderilmedi"]);
    assert_eq!(Spot::find(&r.dir).unwrap().unwrap().unsent, None);
    r.git(&[
        "remote",
        "set-url",
        "origin",
        "git@gitlab.com:ali/proje.git",
    ]);
    assert_eq!(Spot::find(&r.dir).unwrap(), None);
    r.git(&["switch", "-q", "main"]);
    assert!(brought(&r.dir).is_err());
}

#[test]
fn the_own_pull_request_comes_with_its_checks() {
    let (r, state) = (branch(), Outcome::Failed);
    let fake = Fake::new(&r);
    assert_eq!(fake.look(&r).unwrap().request, None);
    fake.says("pr-list", OPEN);
    let known = fake.look(&r).unwrap();
    assert!(!known.goal.open && !known.goal.fork && known.goal.main == "main");
    let request = known.request.unwrap();
    // Neither that of another fork with the same branch, nor the newer one that is closed.
    assert_eq!((request.number, request.state), (7, State::Open));
    assert_eq!(request.title, "İşi yap [31m");
    let checks = request.checks.unwrap();
    let rows: Vec<_> = checks.iter().map(|c| (&*c.name, c.outcome)).collect();
    use Outcome::{Passed, Running};
    let want = [
        ("CI / biçim", state),
        ("yayın", Running),
        ("dış denetim", Running),
        ("CI / test", Passed),
    ];
    assert_eq!(rows, want);
    assert_eq!((&*checks[1].page, checks[0].job), ("", Some(3)));
    let calls = fake.read("calls");
    assert!(
        calls.contains("auth|status|--hostname|github.com|"),
        "{calls}"
    );
    assert!(calls.contains("|--repo=github.com/ali/proje|--head=özellik/iş|--state=all|"));
}

#[test]
fn a_pull_request_goes_out_exactly_as_it_was_read() {
    let r = branch();
    let fake = Fake::new(&r);
    let known = fake.look(&r).unwrap();
    let cancel = AtomicBool::new(false);
    fake.says("pr-list", OPEN);
    let odd = "--web $(touch x) `id` \"tırnak\"";
    let text = "- bir\n- iki; rm -rf ~\n";
    let after = create(&fake.gh, &r.dir, &known, &draft(odd, text), &cancel).unwrap();
    assert_eq!(after.request.unwrap().number, 7);
    assert_eq!(fake.read("input"), text);
    let calls = fake.read("calls");
    let want = format!(
        "pr|create|--repo=github.com/ali/proje|--title={odd}|--body-file=-|--base=main|--head=özellik/iş|--draft|\n"
    );
    assert!(calls.contains(&want), "{calls}");
    // Nothing goes out without a title, to no branch, or from another state than the shown one.
    for wrong in [
        draft(" ", ""),
        Draft {
            base: "-x".into(),
            ..draft("a", "")
        },
    ] {
        assert!(create(&fake.gh, &r.dir, &known, &wrong, &cancel).is_err());
    }
    r.write("a.txt", "dört\n");
    r.commit("sonradan");
    let why = create(&fake.gh, &r.dir, &known, &draft("a", ""), &cancel).unwrap_err();
    assert_eq!(why.words, MOVED);
    assert_eq!(fake.read("calls").matches("pr|create|").count(), 1);
}

#[test]
fn a_fork_sends_to_the_repository_it_was_made_from() {
    let r = branch();
    let fake = Fake::new(&r);
    fake.says("repo-view", r#"{"nameWithOwner":"ali/proje","isFork":true,"parent":{"name":"proje","owner":{"login":"asil"}},"isPrivate":false,"defaultBranchRef":{"name":"main"}}"#);
    fake.says("parent", r#"{"nameWithOwner":"asil/proje","isFork":false,"parent":null,"isPrivate":false,"defaultBranchRef":{"name":"ana"}}"#);
    let known = fake.look(&r).unwrap();
    assert!(known.goal.fork && known.goal.open);
    assert_eq!(
        (&*known.goal.name, &*known.goal.main),
        ("asil/proje", "ana")
    );
    let cancel = AtomicBool::new(false);
    create(&fake.gh, &r.dir, &known, &draft("a", ""), &cancel).unwrap();
    let calls = fake.read("calls");
    assert!(calls.contains("|--repo=github.com/asil/proje|"), "{calls}");
    assert!(calls.contains("|--head=ali:özellik/iş|"), "{calls}");
}

#[test]
fn a_failure_says_what_to_do() {
    let r = branch();
    let fake = Fake::new(&r);
    fake.says(
        "auth-status.err",
        "You are not logged into any GitHub hosts. To log in, run: gh auth login\n",
    );
    let why = fake.look(&r).unwrap_err();
    assert!(why.login && why.words.contains("gh auth login"), "{why:?}");
    fake.says("repo-view.err", "error connecting to api.github.com\n");
    assert!(fake.look(&r).unwrap_err().words.contains("ulaşılamadı"));
    // Without a right to the checks the rest is still there.
    fake.says("pr-list", &OPEN.replace("statusCheckRollup", "başka"));
    fake.says(
        "pr-list.err",
        "GraphQL: Resource not accessible by personal access token\n",
    );
    let request = fake.look(&r).unwrap().request.unwrap();
    assert_eq!(request.checks, None);
    fake.says("repo-view", "{bozuk");
    assert_eq!(fake.look(&r).unwrap_err().words, gh::ODD);
    let gone = Gh::at(r.beside("yok"));
    let why = look(&gone, &r.dir, &AtomicBool::new(false)).unwrap_err();
    assert!(why.words.starts_with("gh artık yerinde değil."));
}

#[test]
fn a_failed_check_becomes_a_message_with_the_end_of_its_log() {
    let r = branch();
    let fake = Fake::new(&r);
    fake.says("pr-list", OPEN);
    let known = fake.look(&r).unwrap();
    let checks = known.request.clone().unwrap().checks.unwrap();
    let long = "biçim\tAdım\t2026-01-02T03:04:05.1234567Z eski satır\n".repeat(900);
    let end = "biçim\tAdım\t2026-01-02T03:04:05.1234567Z \u{1b}[31mhata: ```a.txt```\u{1b}[0m\n";
    fake.says("run-view", &(long + end));
    let cancel = AtomicBool::new(false);
    let words = report(Some(&fake.gh), &known, &checks[0], &cancel);
    assert!(words.starts_with(
        "Pull request #7 için “CI / biçim” kontrolü başarısız oldu.\nSayfası: https://github.com/"
    ));
    assert!(
        words.contains("eski satır\nhata: ```a.txt```\n````\n"),
        "{words}"
    );
    assert!(words.chars().count() < LOG + 600 && !words.contains("Adım"));
    let calls = fake.read("calls");
    assert!(calls.contains("run|view|--repo=github.com/ali/proje|--job=3|--log-failed|"));
    // One of somebody else has no log here.
    let words = report(Some(&fake.gh), &known, &checks[2], &cancel);
    assert!(words.contains("https://ornek.test/1") && !words.contains("Günlüğünün"));
}

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
fn answer(head: &str) -> String {
    format!(
        r#"{{"data":{{"repository":{{"autoMergeAllowed":true,"mergeCommitAllowed":false,"squashMergeAllowed":true,"rebaseMergeAllowed":true,"viewerPermission":"WRITE","pullRequest":{{"number":7,"state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","mergeStateStatus":"BLOCKED","reviewDecision":"REVIEW_REQUIRED","headRefOid":"{head}","autoMergeRequest":null,"commits":{{"nodes":[{{"commit":{{"oid":"{HEAD}","statusCheckRollup":{{"contexts":{{"pageInfo":{{"hasNextPage":false}},"nodes":[
  {{"__typename":"CheckRun","name":"test","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/ali/proje/actions/runs/1/job/2","checkSuite":{{"workflowRun":{{"workflow":{{"name":"CI"}}}}}}}},
  {{"__typename":"StatusContext","context":"dış","state":"FAILURE","targetUrl":""}}]}}}}}}}}]}},"reviewThreads":{{"nodes":[
  {{"isResolved":true,"isOutdated":false,"path":"a.txt","line":1,"comments":{{"nodes":[]}}}},
  {{"isResolved":false,"isOutdated":false,"path":"a.txt","line":3,"comments":{{"nodes":[{{"author":{{"login":"veli"}},"body":"Bu ne?\u001b[31m"}}]}}}}]}}}}}}}}}}"#
    )
}

#[test]
fn what_holds_a_merge_back_comes_with_one_question() {
    let r = branch();
    let fake = Fake::new(&r);
    fake.says("pr-list", OPEN);
    fake.says("api-graphql", &answer(HEAD));
    let (known, cancel) = (fake.look(&r).unwrap(), AtomicBool::new(false));
    let seen = seen(&fake.gh, &known, &cancel).unwrap();
    assert_eq!((seen.number, &*seen.head), (7, HEAD));
    assert_eq!((seen.fit, seen.review), (Fit::Blocked, Review::Awaited));
    assert!(!seen.queued && seen.whole);
    assert_eq!(seen.kinds, [Kind::Squash, Kind::Rebase]);
    let names: Vec<_> = seen.checks.iter().map(|c| (&*c.name, c.outcome)).collect();
    let wanted = [("dış", Outcome::Failed), ("CI / test", Outcome::Passed)];
    assert_eq!(names, wanted);
    assert_eq!(seen.threads.len(), 1);
    assert!(seen.threads[0].text.starts_with("Bu ne?") && !seen.threads[0].text.contains('\u{1b}'));
    let calls = fake.read("calls");
    assert!(calls.contains("api|graphql|--hostname=github.com|-f|query="));
    assert!(calls.contains("|-f|owner=ali|-f|name=proje|-F|number=7|"));
    // The same words arrive at the other end.
    let text = seen.write();
    assert_eq!(
        Seen::read(&json::parse(text.as_bytes()).unwrap()),
        Some(seen)
    );
    // The branch has moved on while GitHub answered.
    fake.says("api-graphql", &answer(&HEAD.replace('0', "f")));
    assert!(super::seen(&fake.gh, &known, &cancel).is_err());
}

#[test]
fn a_merge_is_only_for_the_commit_that_was_agreed_to() {
    let r = branch();
    let fake = Fake::new(&r);
    fake.says("pr-list", OPEN);
    let (known, cancel) = (fake.look(&r).unwrap(), AtomicBool::new(false));
    let merge = |head: &str| combine(&fake.gh, &known, (Kind::Squash, head), &cancel);
    assert!(merge("--admin").is_err());
    merge(HEAD).unwrap();
    let_go(&fake.gh, &known, &cancel).unwrap();
    let calls = fake.read("calls");
    let one =
        format!("pr|merge|7|--repo=github.com/ali/proje|--squash|--match-head-commit={HEAD}|");
    assert!(
        calls.contains(&format!("{one}\n")) && !calls.contains("--auto|"),
        "{calls}"
    );
    assert!(calls.contains("|--disable-auto|") && !calls.contains("--admin"));
}

#[test]
fn a_log_goes_on_without_what_signs_somebody_in() {
    let r = branch();
    let fake = Fake::new(&r);
    fake.says("pr-list", OPEN);
    let known = fake.look(&r).unwrap();
    let checks = known.request.clone().unwrap().checks.unwrap();
    let key = format!("ghp_{}", "a1B2c3D4e5".repeat(4));
    fake.says("run-view", &format!("a\tb\terror: GITHUB_TOKEN={key}\n"));
    let cancel = AtomicBool::new(false);
    let log = log(&fake.gh, &known, &checks[0], &cancel);
    assert!(
        log.contains("error") && !log.contains("a1B2c3D4e5"),
        "{log}"
    );
    let words = report(Some(&fake.gh), &known, &checks[0], &cancel);
    assert!(!words.contains("a1B2c3D4e5"));
}

#[test]
fn what_is_known_travels_and_is_checked_at_the_other_end() {
    let r = branch();
    let fake = Fake::new(&r);
    fake.says("pr-list", OPEN);
    let known = fake.look(&r).unwrap();
    let text = known.write();
    let read = |text: &str| Known::read(&json::parse(text.as_bytes()).unwrap());
    assert_eq!(read(&text), Some(known.clone()));
    for (sound, odd) in [
        (r#""goal":"ali/proje""#, r#""goal":"--exec/x""#),
        (r#""host":"github.com""#, r#""host":"a b""#),
        (
            "https://github.com/ali/proje/pull/7",
            "https://ornek.test/x",
        ),
    ] {
        assert!(text.contains(sound), "{text}");
        assert_eq!(read(&text.replace(sound, odd)), None, "{odd}")
    }
    let none = Known {
        request: None,
        ..known
    };
    assert_eq!(read(&none.write()), Some(none));
    let brought = brought(&r.dir).unwrap();
    let text = brought.write();
    assert_eq!(
        Brought::read(&json::parse(text.as_bytes()).unwrap()),
        brought
    );
}
