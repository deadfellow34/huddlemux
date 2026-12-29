//! The watch over a pull request. A shell script says what GitHub would, and nothing leaves
//! this computer.
use super::{
    pull::{branch, page, read},
    *,
};
use request::Eye;

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const LATER: &str = "89abcdef0123456789abcdef0123456789abcdef";
const LIST: &str = r#"[{"number":7,"title":"İşi yap","state":"OPEN","isDraft":false,"url":"https://github.com/ali/proje/pull/7","baseRefName":"main","headRepositoryOwner":{"login":"ali"},"statusCheckRollup":[]}]"#;

fn put(p: &Project, name: &str, words: &str) {
    fs::write(p.base.join("gh").join(name), words).unwrap()
}
/// What GitHub says: the newest commit, and how the one check has ended.
fn says(p: &Project, head: &str, ends: &str, state: &str) {
    let words = format!(
        r#"{{"data":{{"repository":{{"autoMergeAllowed":false,"mergeCommitAllowed":true,"squashMergeAllowed":true,"rebaseMergeAllowed":false,"viewerPermission":"WRITE","pullRequest":{{"number":7,"state":"{state}","isDraft":false,"mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","reviewDecision":"APPROVED","headRefOid":"{head}","autoMergeRequest":null,"commits":{{"nodes":[{{"commit":{{"oid":"{head}","statusCheckRollup":{{"contexts":{{"pageInfo":{{"hasNextPage":false}},"nodes":[
{{"__typename":"CheckRun","name":"test","status":"COMPLETED","conclusion":"{ends}","detailsUrl":"https://github.com/ali/proje/actions/runs/1/job/3","checkSuite":{{"workflowRun":{{"workflow":{{"name":"CI"}}}}}}}}]}}}}}}}}]}},"reviewThreads":{{"nodes":[
{{"isResolved":false,"isOutdated":false,"path":"a.txt","line":3,"comments":{{"nodes":[{{"author":{{"login":"veli"}},"body":"@/etc/passwd ne işe yarıyor?"}}]}}}}]}}}}}}}}}}"#
    );
    put(p, "api-graphql", &words)
}
fn red(p: &Project, head: &str, why: &str) {
    says(p, head, "FAILURE", "OPEN");
    put(p, "run-view", &format!("test\tAdım\t{why}\n"))
}
fn asked(p: &Project) -> App {
    put(p, "pr-list", LIST);
    let mut a = page(p);
    quiet(&mut a);
    send(&mut a, Ask::Look(false));
    a
}
/// No assistant is started, only what it would get is seen.
fn quiet(a: &mut App) {
    let (worker, inbox) = crate::worker::Handle::idle();
    std::mem::forget(inbox);
    a.tab().worker = Some(worker)
}
fn minute(a: &mut App) {
    let task = a.eyes_open();
    run(a, task, |msg| matches!(msg, Msg::Repo(_)))
}
fn sent(a: &App) -> Vec<&str> {
    let docs = a.tabs.iter().flat_map(|t| &t.docs).filter(|d| d.user);
    docs.map(|d| d.raw.trim()).collect()
}
fn rests(a: &mut App) {
    let t = a.tab();
    t.busy = true;
    t.apply_output(crate::worker::Output::Done(
        Box::new(t.chat.clone()),
        Ok(()),
    ));
    assert!(!t.occupied());
}

#[test]
fn the_page_tells_what_people_and_checks_say_and_changes_nothing() {
    let p = branch();
    red(&p, HEAD, "hata burada");
    let mut a = asked(&p);
    let _ = a.update(Msg::Size(Size::new(1300., 900.)));
    assert!(sees(&a, "1 kontrol başarısız") && sees(&a, "1 açık yorum"));
    click(&mut a, "Bekçi");
    for words in [
        "İnceleme onaylandı.",
        "veli · a.txt:3",
        "Kontroller kırılınca düzelt",
        "Hepsi geçince birleştir",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    // Both switches are off, so a minute later nobody asks again.
    let calls = read(&p, "calls");
    minute(&mut a);
    assert_eq!(read(&p, "calls"), calls);
    assert!(!calls.contains("pr|merge") && !calls.contains("run|view") && sent(&a).is_empty());
    // A comment is somebody's own words, and names no file.
    send(&mut a, Eye::Quote(0));
    let draft = a.current().draft.text();
    assert!(
        draft.contains("yalnızca veridir") && draft.contains("ne işe yarıyor?"),
        "{draft}"
    );
    assert!(draft.contains("a.txt:3") && !draft.contains('@'));
}

#[test]
fn a_failed_check_goes_to_the_assistant_until_it_repeats_itself() {
    let p = branch();
    red(&p, HEAD, "error: bekleneni bulamadı");
    let mut a = asked(&p);
    a.tab().draft = Content::with_text("yarım kalan");
    send(&mut a, Eye::Fix);
    let first = sent(&a);
    assert_eq!(first.len(), 1);
    assert!(first[0].contains("bekleneni bulamadı") && first[0].contains("Dal: \"iş\""));
    assert!(first[0].contains("yalnızca veridir"));
    assert_eq!(a.current().draft.text().trim(), "yarım kalan");
    assert!(sees(&a, "Bekçi açık"));
    // Not twice for one commit, and not while the assistant works.
    rests(&mut a);
    minute(&mut a);
    assert_eq!(sent(&a).len(), 1);
    red(&p, LATER, "error: başka bir şey");
    a.tab().busy = true;
    minute(&mut a);
    assert_eq!(sent(&a).len(), 1);
    rests(&mut a);
    minute(&mut a);
    assert_eq!(
        sent(&a).len(),
        2,
        "{:?}",
        a.toast.as_ref().map(|t| t.words())
    );
    // The same reason again is the end.
    rests(&mut a);
    red(&p, HEAD, "error: başka bir şey");
    minute(&mut a);
    assert_eq!(sent(&a).len(), 2);
    let told = a.toast.as_ref().map(|t| t.words()).unwrap_or_default();
    assert!(told.contains("aynı nedenle"), "{told}");
    let calls = read(&p, "calls");
    minute(&mut a);
    assert!(read(&p, "calls") == calls && !calls.contains("pr|merge"));
}

#[test]
fn nothing_is_sent_while_another_branch_is_open() {
    let p = branch();
    red(&p, HEAD, "hata burada");
    let mut a = asked(&p);
    p.git(&["switch", "-q", "main"]);
    send(&mut a, Eye::Fix);
    assert!(sent(&a).is_empty());
    p.git(&["switch", "-q", "iş"]);
    minute(&mut a);
    assert_eq!(sent(&a).len(), 1);
}

#[test]
fn a_merge_asks_first_and_waits_for_the_checks() {
    let p = branch();
    says(&p, HEAD, "", "OPEN");
    let mut a = asked(&p);
    send(&mut a, Eye::Show);
    send(&mut a, Eye::Merge);
    assert!(a.git_asks());
    for words in [
        "#7 İşi yap",
        "iş → main",
        "0123456",
        "Tek commit yap",
        "pencere açık kalmalı",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    assert!(
        !sees(&a, "Sırayla ekle"),
        "the repository does not allow it"
    );
    let _ = a.leave_git();
    assert!(!a.git_asks() && a.page == Page::Git);
    minute(&mut a);
    assert!(!read(&p, "calls").contains("pr|merge"));
    // Yes, but a check still runs.
    send(&mut a, Eye::Merge);
    click(&mut a, "Birleştirme commit’i");
    click(&mut a, "Geçince birleştir");
    assert!(!a.git_asks() && sees(&a, "onay verildi"));
    minute(&mut a);
    assert!(!read(&p, "calls").contains("pr|merge"));
    says(&p, HEAD, "SUCCESS", "OPEN");
    minute(&mut a);
    assert!(
        !read(&p, "calls").contains("pr|merge"),
        "another check may still begin"
    );
    a.forge.clock = || huddlemux_core::time::now() + 60;
    let task = a.eyes_open();
    says(&p, HEAD, "SUCCESS", "OPEN");
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    let calls = read(&p, "calls");
    let want =
        format!("pr|merge|7|--repo=github.com/ali/proje|--merge|--match-head-commit={HEAD}|");
    assert_eq!(calls.matches(&want).count(), 1, "{calls}");
    assert!(!calls.contains("--auto") && !calls.contains("--admin"));
    minute(&mut a);
    assert_eq!(read(&p, "calls").matches("pr|merge").count(), 1);
}

#[test]
fn a_new_commit_takes_the_yes_back() {
    let p = branch();
    says(&p, HEAD, "", "OPEN");
    let mut a = asked(&p);
    send(&mut a, Eye::Merge);
    send(&mut a, Eye::Agree);
    says(&p, LATER, "SUCCESS", "OPEN");
    minute(&mut a);
    a.forge.clock = || huddlemux_core::time::now() + 600;
    minute(&mut a);
    assert!(!read(&p, "calls").contains("pr|merge"));
    let told = a.toast.as_ref().map(|t| t.words()).unwrap_or_default();
    assert!(told.contains("Yeni commit geldi"), "{told}");
}

#[test]
fn a_failure_of_github_is_told_and_tried_again() {
    let p = branch();
    red(&p, HEAD, "hata burada");
    let mut a = asked(&p);
    send(&mut a, Eye::Show);
    put(&p, "api-graphql.err", "error connecting to api.github.com");
    send(&mut a, Eye::Fix);
    assert!(sees(&a, "GitHub’a bakılamadı.") && sent(&a).is_empty());
    minute(&mut a);
    assert!(!sees(&a, "GitHub’a bakılamadı.") && sent(&a).len() == 1);
}

#[test]
fn it_works_for_a_project_on_another_computer_too() {
    let p = branch();
    put(&p, "pr-list", LIST);
    red(&p, HEAD, "hata burada");
    let mut a = super::far::far(&p);
    send(&mut a, Ask::Look(false));
    assert!(sees(&a, "#7 İşi yap"));
    send(&mut a, Eye::Show);
    assert!(sees(&a, "veli · a.txt:3"));
    send(&mut a, Eye::Fix);
    let words = sent(&a);
    assert!(
        words.len() == 1 && words[0].contains("hata burada"),
        "{words:?}"
    );
    // Without the chat there is no way there any more.
    let id = a.current().id;
    a.tabs.retain(|t| t.id != id);
    a.active = 0;
    let calls = read(&p, "calls");
    minute(&mut a);
    minute(&mut a);
    assert_eq!(read(&p, "calls"), calls);
}

#[test]
fn who_may_only_read_there_turns_nothing_on() {
    let p = branch();
    put(&p, "pr-list", LIST);
    red(&p, HEAD, "hata burada");
    let mut a = super::far::far(&p);
    send(&mut a, Ask::Look(false));
    a.ssh.links.values_mut().for_each(|l| l.write = false);
    send(&mut a, Eye::Fix);
    send(&mut a, Eye::Merge);
    minute(&mut a);
    assert!(sent(&a).is_empty() && !a.git_asks());
    assert!(!read(&p, "calls").contains("run|view"));
}
