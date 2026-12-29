//! The pull request, with a shell script in the place of GitHub's program.
use super::*;
use huddlemux_core::git::request::Gh;
use message::{Failure, Request as Wish};

use std::{os::unix::fs::PermissionsExt, sync::atomic::AtomicBool};

const VIEW: &str = r#"{"nameWithOwner":"ali/proje","isFork":false,"parent":null,"isPrivate":false,"defaultBranchRef":{"name":"main"}}"#;
const LIST: &str = r#"[{"number":7,"title":"İşi yap","state":"OPEN","isDraft":true,"url":"https://github.com/ali/proje/pull/7","baseRefName":"main","headRepositoryOwner":{"login":"ali"},"statusCheckRollup":[
 {"__typename":"CheckRun","name":"test","workflowName":"CI","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/ali/proje/actions/runs/1/job/3"},
 {"__typename":"CheckRun","name":"biçim","workflowName":"CI","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":""}]}]"#;
const SCRIPT: &str = r#"#!/bin/sh
cd "$(dirname "$0")" || exit 9
for a in "$@"; do printf '%s|' "$a" >> calls; done
printf '\n' >> calls
if [ -f "$1-$2.err" ]; then cat "$1-$2.err" >&2; rm "$1-$2.err"; exit 1; fi
[ "$1-$2" = pr-create ] && { cat > input; cp later pr-list; }
[ -f "$1-$2" ] && cat "$1-$2"
exit 0
"#;

/// A branch with a commit that GitHub has.
pub(super) fn branch() -> Project {
    let p = Project::new();
    p.git(&["remote", "add", "origin", "git@github.com:ali/proje.git"]);
    p.git(&["update-ref", "refs/remotes/origin/main", "main"]);
    p.git(&["switch", "-q", "-c", "iş"]);
    p.write("a.txt", "değişti\n");
    p.commit("İşi yap\n\nNedeni burada.");
    p.git(&["update-ref", "refs/remotes/origin/iş", "HEAD"]);
    fs::create_dir_all(p.base.join("gh")).unwrap();
    for (name, words) in [
        ("gh", SCRIPT),
        ("repo-view", VIEW),
        ("pr-list", "[]"),
        ("later", LIST),
    ] {
        fs::write(p.base.join("gh").join(name), words).unwrap()
    }
    let mode = fs::Permissions::from_mode(0o755);
    fs::set_permissions(p.base.join("gh/gh"), mode).unwrap();
    p
}
pub(super) fn page(p: &Project) -> App {
    let mut a = p.app();
    let gh = p.base.join("gh/gh");
    a.forge.find = Arc::new(move |_| Some(Gh::at(gh.clone())));
    open(&mut a);
    a
}
pub(super) fn read(p: &Project, name: &str) -> String {
    fs::read_to_string(p.base.join("gh").join(name)).unwrap_or_default()
}

#[test]
fn a_pull_request_is_opened_from_a_card_that_shows_everything() {
    let p = branch();
    let mut a = page(&p);
    // Nobody is asked before a press.
    assert_eq!(read(&p, "calls"), "");
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    click(&mut a, request::OPEN);
    assert!(a.git_asks());
    for words in ["ali/proje", "iş (1 commit)", "Bu depo herkese açık."] {
        assert!(sees(&a, words), "{words}");
    }
    send(&mut a, Ask::Title("Başlık".into()));
    send(&mut a, Ask::Draft);
    assert!(!read(&p, "calls").contains("create"));
    click(&mut a, "Pull request aç");
    assert!(!a.git_asks());
    assert_eq!(read(&p, "input"), "Nedeni burada.");
    let calls = read(&p, "calls");
    let want = "pr|create|--repo=github.com/ali/proje|--title=Başlık|--body-file=-|--base=main|--head=iş|--draft|";
    assert!(calls.contains(want), "{calls}");
    for words in ["#7 İşi yap", "Taslak", "1 kontrol başarısız", "CI / biçim"] {
        assert!(sees(&a, words), "{words}");
    }
}

#[test]
fn a_failed_check_goes_into_the_message() {
    let p = branch();
    fs::copy(p.base.join("gh/later"), p.base.join("gh/pr-list")).unwrap();
    fs::write(p.base.join("gh/run-view"), "test\tAdım\thata burada\n").unwrap();
    let mut a = page(&p);
    // The one that is open already is shown instead of the card.
    send(&mut a, Ask::Look(true));
    assert!(!a.git_asks());
    click(&mut a, "Mesaja ekle");
    let words = a.current().draft.text();
    assert!(words.contains("“CI / test” kontrolü başarısız"), "{words}");
    assert!(words.contains("hata burada") && a.page == Page::Chat);
    // It belongs to this branch, and is read anew only on request.
    let calls = read(&p, "calls");
    p.git(&["switch", "-q", "main"]);
    open(&mut a);
    send(&mut a, Call::Look);
    assert!(!sees(&a, "#7 İşi yap") && read(&p, "calls") == calls);
}

#[test]
fn a_failure_keeps_what_was_typed() {
    let p = branch();
    let mut a = page(&p);
    send(&mut a, Ask::Look(true));
    send(&mut a, Ask::Title("Benim başlığım".into()));
    fs::write(
        p.base.join("gh/pr-create.err"),
        "error connecting to api.github.com",
    )
    .unwrap();
    send(&mut a, Ask::Answer(true));
    assert!(a.git_asks() && sees(&a, "GitHub’a ulaşılamadı."));
    let _ = a.leave_git();
    assert!(!a.git_asks() && a.page == Page::Git);
    fs::write(
        p.base.join("gh/auth-status.err"),
        "To log in, run: gh auth login",
    )
    .unwrap();
    send(&mut a, Ask::Look(true));
    assert!(!a.git_asks() && sees(&a, "Terminalde gh auth login yaz"));
    click(&mut a, "Yenile");
    assert!(sees(&a, "Bu dalın pull request’i yok."));
    click(&mut a, request::OPEN);
    let title = |a: &App| repo(a).hub.typed_title().to_owned();
    assert_eq!(title(&a), "Benim başlığım");
}

#[test]
fn a_branch_that_was_not_sent_goes_out_first() {
    let p = branch();
    p.git(&["update-ref", "-d", "refs/remotes/origin/iş"]);
    let mut a = page(&p);
    send(&mut a, Ask::Look(true));
    assert!(!a.git_asks() && sees(&a, "önce gönder"));
    // Without a remote there is nothing to ask for.
    assert_eq!(a.wish_fails(wishes::REQUEST), None);
    p.git(&["remote", "remove", "origin"]);
    send(&mut a, Call::Look);
    assert_eq!(a.wish_fails(wishes::REQUEST), Some("Uzak depo bağlı değil"));
}

#[test]
fn the_assistant_writes_the_text_and_the_own_words_come_back() {
    let p = branch();
    let mut a = page(&p);
    let base = p.git(&["rev-parse", "main"]);
    a.forge.write = Arc::new(move |wish: &Wish, since: &str, _: &Arc<AtomicBool>| {
        assert!(since == base && wish.paths.is_empty());
        Ok::<_, Failure>(Suggestion {
            subject: "Yazılan başlık".into(),
            body: "Yazılan metin".into(),
            note: "1 dosya gösterilmedi.".into(),
            stamp: 0,
        })
    });
    send(&mut a, Ask::Look(true));
    click(&mut a, "Codex yazsın");
    assert_eq!(repo(&a).hub.typed_title(), "Yazılan başlık");
    assert!(sees(&a, "1 dosya gösterilmedi.") && !read(&p, "calls").contains("create"));
    click(&mut a, "Önceki metne dön");
    assert_eq!(repo(&a).hub.typed_title(), "İşi yap");
}
