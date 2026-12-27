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
    assert!(sees(&a, "Commit et…"));
    go(&mut a, Act::There);
    // Without a message nothing happens.
    go(&mut a, Act::Commit);
    assert!(asks(&a));
    let words = std::sync::Arc::new("uzak iş".to_owned());
    let paste = iced::widget::text_editor::Edit::Paste(words);
    go(
        &mut a,
        Act::Text(iced::widget::text_editor::Action::Edit(paste)),
    );
    BRINGS.set(Some("- yeni.txt:1 yanlış"));
    go(&mut a, Act::Go);
    assert!(sees(&a, "yeni.txt:1 yanlış"));
    let asked = crate::errand::ASKED.with_borrow_mut(|all| all.pop().unwrap());
    assert!(asked.1.contains("+taze") && asked.1.contains("+uzakta"));
    go(&mut a, Act::Hand);
    assert!(a.current().draft.text().contains("yeni.txt:1 yanlış"));
    let _ = a.update(Msg::Page(Page::Git));
    go(&mut a, Act::There);
    let words = std::sync::Arc::new("uzak iş".to_owned());
    let paste = iced::widget::text_editor::Edit::Paste(words);
    go(
        &mut a,
        Act::Text(iced::widget::text_editor::Action::Edit(paste)),
    );
    BRINGS.set(Some("TEMİZ."));
    go(&mut a, Act::Go);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "uzak iş");
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn ssh_commit_keeps_the_unchecked_files() {
    let p = Project::new();
    for name in ["one", "two", "three", "four", "five"] {
        p.write(name, name);
    }
    let mut a = super::far::far(&p);
    a.prefs.checks = false;
    go(&mut a, Act::There);
    for name in ["three", "four", "five"] {
        go(&mut a, Act::Toggle(name.into()));
    }
    go(&mut a, Act::Preview);
    let paste = iced::widget::text_editor::Edit::Paste(std::sync::Arc::new("two files".into()));
    go(
        &mut a,
        Act::Text(iced::widget::text_editor::Action::Edit(paste)),
    );
    go(&mut a, Act::Go);
    assert_eq!(
        p.git(&["show", "--format=", "--name-only", "HEAD"]),
        "one\ntwo"
    );
    assert_eq!(p.git(&["status", "--porcelain"]).lines().count(), 3);
}
