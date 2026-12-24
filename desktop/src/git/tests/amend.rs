//! The last commit gets other words or more files.
use super::*;

fn field(a: &App) -> String {
    repo(a).message.text().trim().to_owned()
}

#[test]
fn the_last_commit_is_mended_with_what_is_ticked() {
    let p = Project::new();
    p.write("a.txt", "bu da girsin\n");
    p.write("alt/b.txt", "bu sonra\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Tick("alt/b.txt".into()));
    say(&mut a, "sonraki iş");
    let _ = a.update(Msg::Popup(Some(Popup::Commit)));
    click(&mut a, "Son commit’i düzelt");
    assert!(a.popup.is_none());
    assert_eq!(field(&a), "ilk");
    assert!(sees(&a, "Son commit düzeltiliyor") && sees(&a, "Son commit’i 1 dosyayla düzelt"));
    // Nothing would change.
    send(&mut a, Call::TickAll);
    send(&mut a, Call::TickAll);
    assert!(sees(&a, "Mesajı değiştir ya da dosya seç"));
    send(&mut a, Call::Tick("a.txt".into()));
    say(&mut a, "ilk sürüm");
    send(&mut a, Call::Save);
    assert!(
        last(&a).0.starts_with("Son commit düzeltildi"),
        "{:?}",
        last(&a)
    );
    assert_eq!(p.git(&["log", "--format=%s"]), "ilk sürüm");
    assert_eq!(p.git(&["show", "HEAD:a.txt"]), "bu da girsin");
    assert_eq!(paths(&a), ["alt/b.txt"]);
    // What was written before is there for the next commit.
    assert_eq!(field(&a), "sonraki iş");
    assert!(repo(&a).amend.is_none());
}

#[test]
fn words_can_be_mended_with_nothing_left_to_commit() {
    let p = Project::new();
    let mut a = p.app();
    open(&mut a);
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    click(&mut a, "Son commit’i düzelt");
    say(&mut a, "ilk sürüm");
    assert!(sees(&a, "Son commit’in mesajını düzelt"));
    // Another press leaves it, and Git has done nothing.
    send(&mut a, Call::Amend);
    assert_eq!(field(&a), "ilk sürüm");
    send(&mut a, Call::Amend);
    assert_eq!(field(&a), "ilk");
    say(&mut a, "ilk sürüm");
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["log", "--format=%s"]), "ilk sürüm");
}

#[test]
fn a_commit_that_was_sent_is_left_alone() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    let _ = a.update(Msg::Popup(Some(Popup::Commit)));
    assert!(sees(&a, "Son commit zaten gönderilmiş"));
    assert_eq!(
        a.wish_fails(wishes::AMEND),
        Some("Son commit zaten gönderilmiş")
    );
    send(&mut a, Call::Amend);
    assert!(last(&a).0.starts_with("Son commit gönderilmiş.") && repo(&a).amend.is_none());
    // A commit that comes on top in a terminal ends it as well.
    p.commit("burada");
    send(&mut a, Call::Look);
    say(&mut a, "yazıyordum");
    send(&mut a, Call::Amend);
    assert_eq!(field(&a), "burada");
    p.write("a.txt", "yine\n");
    p.commit("terminalde");
    send(&mut a, Call::Look);
    assert!(repo(&a).amend.is_none());
    assert_eq!(field(&a), "yazıyordum");
}

#[test]
fn a_commit_that_nobody_has_seen_yet_is_never_mended() {
    let p = Project::new();
    p.write("a.txt", "burada\n");
    p.commit("burada");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Amend);
    assert_eq!(field(&a), "burada");
    say(&mut a, "daha iyi sözler");
    // It comes in a terminal, and the button is pressed before the next look.
    p.write("a.txt", "terminalde\n");
    p.commit("terminalde");
    let before = p.git(&["rev-parse", "HEAD"]);
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["rev-parse", "HEAD"]), before);
    assert!(last(&a).0.starts_with("Son commit bu arada değişti") && last(&a).1);
    assert!(repo(&a).amend.is_none());
}

#[test]
fn it_is_the_newest_commit_even_when_the_list_is_older() {
    let p = Project::new();
    let mut a = p.app();
    open(&mut a);
    p.write("a.txt", "terminalde\n");
    p.commit("terminalde");
    send(&mut a, Call::Amend);
    assert!(repo(&a).amend.is_some());
    assert_eq!(field(&a), "terminalde");
    say(&mut a, "doğrusu");
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["log", "--format=%s"]), "doğrusu\nilk");
}

#[test]
fn the_palette_mends_in_a_folder_that_nobody_has_looked_at() {
    let p = Project::new();
    let mut a = p.app();
    assert_eq!(a.wish_fails(wishes::AMEND), None);
    send(&mut a, Call::Amend);
    assert!(a.page == Page::Git && repo(&a).amend.is_some());
    assert_eq!(field(&a), "ilk");
}
