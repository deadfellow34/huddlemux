use super::*;
use crate::{errand::BRINGS, extra::Card, git::before::Act};

fn go(a: &mut App, msg: impl Into<Msg>) {
    let task = a.update(msg.into());
    let own = |msg: &Msg| matches!(msg, Msg::Repo(_) | Msg::Ssh(_) | Msg::Extra(_));
    run(a, task, own)
}
fn asks(a: &App) -> bool {
    matches!(a.extra.card, Some(Card::Before(_)))
}
#[test]
fn a_commit_waits_until_its_changes_were_read() {
    let p = Project::new();
    p.write("a.txt", "parola=1\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "ikinci");
    a.prefs.checks = true;
    BRINGS.set(Some("- a.txt:1 parola var, sil."));
    go(&mut a, Call::Save);
    assert!(asks(&a) && sees(&a, "a.txt:1 parola var"));
    let asked = crate::errand::ASKED.with_borrow_mut(|all| all.pop().unwrap());
    assert!(asked.1.contains("+parola=1") && !asked.2);
    assert_eq!(p.git(&["log", "--format=%s"]), "ilk");
    // The user says so, and it is not read again.
    go(&mut a, Act::Commit);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "ikinci");
    p.write("a.txt", "temiz\n");
    go(&mut a, Call::Look);
    say(&mut a, "üçüncü");
    BRINGS.set(Some("**TEMIZ**"));
    go(&mut a, Call::Save);
    assert!(!asks(&a) && !a.extra.checked);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "üçüncü");
}
#[test]
fn the_same_on_another_computer() {
    let p = Project::new();
    p.write("a.txt", "uzakta\n");
    p.write("yeni.txt", "taze\n");
    let mut a = super::far::far(&p);
    a.prefs.checks = true;
    // Without a message nothing happens.
    go(&mut a, Call::Save);
    assert!(!asks(&a));
    super::there::say(&mut a, "uzak iş");
    BRINGS.set(Some("- yeni.txt:1 yanlış"));
    go(&mut a, Call::Save);
    assert!(sees(&a, "yeni.txt:1 yanlış"));
    let asked = crate::errand::ASKED.with_borrow_mut(|all| all.pop().unwrap());
    assert!(asked.1.contains("+taze") && asked.1.contains("+uzakta"));
    go(&mut a, Act::Hand);
    assert!(!asks(&a) && a.current().draft.text().contains("yeni.txt:1 yanlış"));
    // The message is still there, and what was changed since goes along.
    p.write("düzeltme.txt", "yeni\n");
    open(&mut a);
    BRINGS.set(Some("TEMİZ."));
    go(&mut a, Call::Save);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "uzak iş");
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}
/// Someone changed the branch in a terminal after the page was read.
#[test]
fn a_commit_does_not_go_to_a_branch_that_the_page_does_not_show() {
    for there in [false, true] {
        let p = Project::new();
        p.write("a.txt", "değişti\n");
        let mut a = match there {
            true => super::far::far(&p),
            false => p.app(),
        };
        open(&mut a);
        match there {
            true => super::there::say(&mut a, "ikinci"),
            false => say(&mut a, "ikinci"),
        }
        p.git(&["switch", "-q", "-c", "başka"]);
        send(&mut a, Call::Save);
        let shown = |a: &App| a.shown_repo().unwrap().on();
        let last = a.shown_repo().unwrap().last.as_ref().unwrap();
        assert!(last.failed, "{}", last.words);
        assert!(
            last.words
                .contains("main dalına commit edecektin, şimdi başka açık")
        );
        assert_eq!(p.git(&["log", "--all", "--format=%s"]), "ilk");
        // The page shows it now, with the message still there, and the next press does it.
        assert_eq!(shown(&a).as_deref(), Some("başka"));
        send(&mut a, Call::Save);
        assert_eq!(p.git(&["log", "-1", "--format=%s", "başka"]), "ikinci");
        assert_eq!(p.git(&["log", "-1", "--format=%s", "main"]), "ilk");
    }
}
#[test]
fn a_commit_without_a_branch_and_the_first_one_of_a_project_go_on() {
    let p = Project::new();
    p.git(&["switch", "-q", "--detach"]);
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "ayrık");
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "ayrık");

    let p = Project::bare();
    p.git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
    p.settings();
    p.write("a.txt", "bir\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "ilk");
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "ilk");
}
#[test]
fn a_branch_that_changed_during_the_reading_stops_the_commit() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "ikinci");
    a.prefs.checks = true;
    BRINGS.set(Some("- a.txt:1 yanlış"));
    go(&mut a, Call::Save);
    assert!(asks(&a));
    p.git(&["switch", "-q", "-c", "başka"]);
    go(&mut a, Call::Look);
    go(&mut a, Act::Commit);
    assert!(!asks(&a));
    assert!(a.toast.as_ref().unwrap().words().contains("Dal değişti"));
    assert_eq!(p.git(&["log", "--all", "--format=%s"]), "ilk");
}
