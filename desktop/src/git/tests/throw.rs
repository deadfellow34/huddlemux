//! Changes that go away, and come again.
use super::*;
use crate::touched::Records;

fn app(p: &Project) -> App {
    let mut a = p.app();
    a.records = Records::at(&p.base.join("kayıt"));
    open(&mut a);
    a
}

#[test]
fn a_file_goes_back_after_a_question_and_comes_again() {
    let p = Project::new();
    p.write("a.txt", "yarım kalmış\n");
    p.write("yeni/not.txt", "taslak\n");
    let mut a = app(&p);
    send(&mut a, Call::Aim("a.txt".into()));
    assert_eq!(a.popup, Some(Popup::Change));
    send(&mut a, Call::Throw(Some("a.txt".into())));
    assert!(a.popup.is_none() && a.git_asks());
    for words in [
        "a.txt dosyasındaki değişiklik atılsın mı?",
        "son commit’teki haline döner",
        "Huddlemux kapanana kadar geri getirebilirsin",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    // Escape is a no.
    let _ = a.update(Msg::Escape);
    assert_eq!(p.read("a.txt"), "yarım kalmış\n");
    send(&mut a, Call::Throw(Some("a.txt".into())));
    click(&mut a, "At");
    assert_eq!(p.read("a.txt"), "bir\niki\nüç\n");
    assert_eq!(paths(&a), ["yeni/not.txt"]);
    assert!(
        last(&a)
            .0
            .starts_with("a.txt dosyasındaki değişiklik atıldı.")
    );
    click(&mut a, "Geri al");
    assert_eq!(p.read("a.txt"), "yarım kalmış\n");
    assert_eq!(paths(&a), ["a.txt", "yeni/not.txt"]);
    assert_eq!(last(&a), ("1 dosyadaki değişiklik geri geldi.", false));
}

#[test]
fn ticked_files_go_together_and_a_new_one_is_deleted() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    p.write("alt/b.txt", "bu kalsın\n");
    p.write("yeni.txt", "taslak\n");
    let mut a = app(&p);
    send(&mut a, Call::Tick("alt/b.txt".into()));
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    click(&mut a, "Seçili değişiklikleri at…");
    assert!(sees(&a, "2 dosyadaki değişiklikler atılsın mı?") && sees(&a, "silinir"));
    send(&mut a, Call::Answer(true));
    assert_eq!(paths(&a), ["alt/b.txt"]);
    assert!(!p.dir.join("yeni.txt").exists());
    // The way back is still there when the line about it is gone.
    send(&mut a, Call::Dismiss);
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    click(&mut a, "Atılanı geri getir: 2 dosya");
    assert_eq!(p.read("yeni.txt"), "taslak\n");
    assert_eq!(p.read("a.txt"), "değişti\n");
    assert_eq!(a.wish_fails(wishes::BACK), Some("Atılan bir şey yok"));
    // One new file is not a change that goes back but a file that is deleted.
    send(&mut a, Call::Throw(Some("yeni.txt".into())));
    assert!(sees(&a, "yeni.txt silinsin mi?"));
}

#[test]
fn nothing_goes_while_an_answer_is_written() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = app(&p);
    send(&mut a, Call::Throw(Some("a.txt".into())));
    // It began after the question.
    a.tab().busy = true;
    send(&mut a, Call::Answer(true));
    assert_eq!(last(&a), (BUSY, true));
    send(&mut a, Call::Throw(None));
    assert!(!a.git_asks());
    assert_eq!(p.read("a.txt"), "değişti\n");
}

#[test]
fn the_palette_throws_in_a_folder_that_nobody_has_looked_at() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    p.write("yeni.txt", "taslak\n");
    let mut a = p.app();
    a.records = Records::at(&p.base.join("kayıt"));
    assert_eq!(a.wish_fails(wishes::THROW), None);
    send(&mut a, Call::Throw(None));
    assert!(sees(&a, "2 dosyadaki değişiklikler atılsın mı?"));
    // Without a change there is nothing to choose from.
    let clean = Project::new();
    let mut a = clean.app();
    send(&mut a, Call::Throw(None));
    assert_eq!(last(&a), ("Atılacak bir değişiklik yok.", true));
}

#[test]
fn an_undo_belongs_to_the_folder_it_is_about() {
    let (p, other) = (Project::new(), Project::new());
    p.write("a.txt", "yarım kalmış\n");
    let mut a = app(&p);
    let thrown = |a: &mut App| {
        send(a, Call::Throw(Some("a.txt".into())));
        let task = a.update(Call::Answer(true).into());
        // The user goes on in a chat of another project.
        a.page = Page::Chat;
        a.tab().chat.cwd = other.dir.clone();
        run(a, task, |msg| matches!(msg, Msg::Repo(_)));
        assert_eq!(p.read("a.txt"), "bir\niki\nüç\n");
    };
    thrown(&mut a);
    click(&mut a, "Geri al");
    assert_eq!(p.read("a.txt"), "yarım kalmış\n");
    assert!(a.page == Page::Chat && sees(&a, "1 dosyadaki değişiklik geri geldi."));
    assert!(!a.repos.contains_key(&other.dir));
    // An answer is written there again. The change can still come back later.
    a.tab().chat.cwd = p.dir.clone();
    thrown(&mut a);
    a.tab().chat.cwd = p.dir.clone();
    a.tab().busy = true;
    click(&mut a, "Geri al");
    assert!(sees(&a, BUSY));
    assert_eq!(a.wish_fails(wishes::BACK), None);
}
