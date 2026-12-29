//! Conflicts on the page, in real repositories that really have them.
use super::*;
use crate::theme::weight;
use iced::font::Weight;

/// `main` and `yan` have changed two places of a.txt, and `main` has deleted
/// alt/b.txt.
fn apart() -> Project {
    let p = Project::new();
    let text = |first: &str, last: &str| format!("{first}\n1\n2\n3\n4\n5\n6\n7\n{last}\n");
    p.write("a.txt", &text("bir", "son"));
    p.write("c.txt", "c\n");
    p.commit("uzun");
    p.git(&["switch", "-q", "-c", "yan"]);
    p.write("a.txt", &text("yan bir", "yan son"));
    p.write("alt/b.txt", "bir\nyan\nüç\n");
    p.write("c.txt", "yan c\n");
    p.commit("yan işi");
    p.git(&["switch", "-q", "main"]);
    p.write("a.txt", &text("ana bir", "ana son"));
    p.git(&["rm", "-q", "alt/b.txt"]);
    p.commit("ana işi");
    p
}
/// Runs a command of Git that has to stop at a conflict.
fn stops(p: &Project, args: &[&str]) {
    let done = Command::new("git").args(args).current_dir(&p.dir).output();
    assert!(!done.unwrap().status.success(), "{args:?} has no conflict");
}
fn presses(a: &App, words: &str) -> usize {
    let texts = Window::new().texts(a);
    texts.iter().filter(|t| *t == words).count()
}

#[test]
fn a_merge_is_solved_and_finished_on_the_page() {
    let p = apart();
    stops(&p, &["merge", "yan"]);
    let mut a = p.app();
    open(&mut a);
    // Files with a conflict come first, and nothing is ticked for a commit.
    assert_eq!(paths(&a), ["a.txt", "alt/b.txt", "c.txt"]);
    assert_eq!(repo(&a).side, Side::File("a.txt".into()));
    assert!(sees(&a, "3 dosya değişti, 2 tanesinde çakışma var"));
    assert!(!sees(&a, "Önce çakışmaları çöz") && !sees(&a, "seçili"));
    // Both versions stand there with their names, and no mark of Git.
    for words in ["Bu dal", "main", "Gelen dal", "yan", "2 yerde çakışma var"] {
        assert!(sees(&a, words), "{words}");
    }
    assert!(!sees(&a, "<<<<<<<") && !sees(&a, "======="));
    // The lines between the marks are no lines of the file yet.
    let count = |a: &App| {
        let added = repo(a).change("a.txt").and_then(|c| c.added);
        format!("+{}", added.unwrap())
    };
    assert_eq!(presses(&a, &count(&a)), 0);
    assert_eq!(
        (presses(&a, "Bunu al"), presses(&a, "İkisini de al")),
        (4, 2)
    );
    assert!(!sees(&a, "Çözüldü olarak işaretle") && !sees(&a, "Son seçimi geri al"));

    // The first button lets the version of this branch stay.
    click(&mut a, "Bunu al");
    assert!(p.read("a.txt").starts_with("ana bir\n1\n"));
    assert!(sees(&a, "1 yerde çakışma var"));
    click(&mut a, "Son seçimi geri al");
    assert!(p.read("a.txt").starts_with("<<<<<<< HEAD\nana bir\n"));
    assert!(sees(&a, "2 yerde çakışma var") && !sees(&a, "Son seçimi geri al"));
    click(&mut a, "Bunu al");
    click(&mut a, "İkisini de al");
    assert!(p.read("a.txt").ends_with("7\nana son\nyan son\n"));
    assert!(sees(&a, "Bu dosyada çakışma kalmadı."));
    // The other two stand in the list.
    assert_eq!((count(&a), presses(&a, "+1")), ("+1".into(), 3));
    click(&mut a, "Çözüldü olarak işaretle");
    assert_eq!(p.git(&["ls-files", "-u", "--", "a.txt"]), "");

    // The next one opens by itself. One side deleted it.
    assert_eq!(repo(&a).side, Side::File("alt/b.txt".into()));
    assert!(sees(&a, "Bu dal bu dosyayı silmiş, gelen dal değiştirmiş."));
    assert!(sees(&a, "Dosya kalsın") && !sees(&a, "Birleştirmeyi bitir"));
    click(&mut a, "Dosya silinsin");
    assert!(!p.dir.join("alt/b.txt").exists());

    assert!(sees(&a, "çözülecek çakışma yok"));
    click(&mut a, "Birleştirmeyi bitir");
    assert_eq!(last(&a), ("Birleştirme tamamlandı.", false));
    assert_eq!(p.git(&["log", "-1", "--format=%p"]).split(' ').count(), 2);
    assert!(paths(&a).is_empty() && !repo(&a).halted());
}

#[test]
fn a_merge_is_given_up_only_after_a_yes() {
    let p = apart();
    let before = p.git(&["rev-parse", "HEAD"]);
    stops(&p, &["merge", "yan"]);
    let mut a = p.app();
    open(&mut a);
    click(&mut a, "Birleştirmeyi iptal et…");
    assert!(a.git_asks() && sees(&a, "Birleştirme iptal edilsin mi?"));
    assert!(sees(&a, "a.txt") && sees(&a, "c.txt"));
    // Escape is a no.
    let _ = a.update(Msg::Escape);
    assert!(!a.git_asks() && a.page == Page::Git && repo(&a).halted());
    click(&mut a, "Birleştirmeyi iptal et…");
    // An assistant has begun to work on the files in the meantime.
    a.tab().busy = true;
    send(&mut a, Act::Answer(true));
    assert!(repo(&a).halted() && sees(&a, "Bu projede bir yanıt sürüyor."));
    a.tab().busy = false;
    send(&mut a, Act::Answer(true));
    assert!(!last(&a).1, "{}", last(&a).0);
    assert_eq!(p.git(&["rev-parse", "HEAD"]), before);
    assert!(paths(&a).is_empty() && p.read("a.txt").starts_with("ana bir\n"));
}

#[test]
fn a_rebase_goes_from_one_conflict_to_the_next() {
    let p = apart();
    p.git(&["switch", "-q", "yan"]);
    p.write("a.txt", "yine\n");
    p.write("c.txt", "yine c\n");
    p.commit("yine");
    stops(&p, &["rebase", "main"]);
    let mut a = p.app();
    open(&mut a);
    // HEAD is the other branch here.
    assert!(sees(&a, "Üzerine taşındığın dal") && sees(&a, "Senin commit’in"));
    assert!(sees(&a, "(yan işi)") && sees(&a, "Rebase’i iptal et…"));
    for file in ["a.txt", "alt/b.txt"] {
        send(&mut a, Call::Open(file.into()));
        while presses(&a, "Bunu al") > 0 {
            click(&mut a, "Bunu al")
        }
        send(&mut a, Act::Mark);
    }
    // This file is in the list before and after. The conflict is opened anyway.
    send(&mut a, Call::Open("c.txt".into()));
    click(&mut a, "Rebase’i sürdür");
    // That was no end, so the line about the branch still says what there is to do.
    assert!(repo(&a).last.is_none() && sees(&a, "1 dosyada çakışma çözülmeli"));
    assert_eq!(repo(&a).side, Side::File("a.txt".into()));
    // Nothing of the choices before belongs to this file.
    assert!(!sees(&a, "Son seçimi geri al"));
}

#[test]
fn a_file_that_changed_meanwhile_is_not_touched() {
    let p = apart();
    stops(&p, &["merge", "yan"]);
    let mut a = p.app();
    open(&mut a);
    let torn = p.read("a.txt");
    p.write("a.txt", &torn.replace("yan bir", "yan bir buçuk"));
    let now = p.read("a.txt");
    click(&mut a, "Bunu al");
    assert_eq!(p.read("a.txt"), now);
    assert!(sees(&a, "Dosya bu arada değişti."));
    // The page shows the new lines, and now the button works.
    assert!(sees(&a, "yan bir buçuk"));
    click(&mut a, "Bunu al");
    assert!(p.read("a.txt").starts_with("ana bir\n1\n"));

    // The same without a mark that belongs to another one.
    p.write("a.txt", &torn.replacen(">>>>>>> yan\n", "", 1));
    send(&mut a, Call::Look);
    assert!(sees(&a, "işaretlerinden biri eksik"));
    assert!(!sees(&a, "Çözüldü olarak işaretle"));
}

#[test]
fn a_conflict_without_an_operation_has_buttons_too() {
    let p = Project::new();
    p.write("a.txt", "bir\nsaklanan\nüç\n");
    p.git(&["stash", "-q"]);
    p.write("a.txt", "bir\nana\nüç\n");
    p.commit("ana");
    stops(&p, &["stash", "pop"]);
    let mut a = p.app();
    open(&mut a);
    assert!(sees(&a, "1 dosyada çakışma çözülmeli.") && !sees(&a, "iptal et"));
    assert!(sees(&a, "Gelen değişiklik") && sees(&a, "stash"));
    click(&mut a, "İkisini de al");
    assert_eq!(p.read("a.txt"), "bir\nana\nsaklanan\nüç\n");
    click(&mut a, "Çözüldü olarak işaretle");
    // An ordinary change is left, and the form for a commit is back.
    assert!(!repo(&a).halted() && sees(&a, "Önce bir mesaj yaz"));
}

#[test]
fn one_of_two_pictures_is_chosen_below_the_name() {
    let p = Project::new();
    p.write("logo.png", "\0ilk");
    p.commit("logo");
    p.git(&["switch", "-q", "-c", "yan"]);
    p.write("logo.png", "\0yan");
    p.commit("yan");
    p.git(&["switch", "-q", "main"]);
    p.write("logo.png", "\0ana");
    p.commit("ana");
    stops(&p, &["cherry-pick", "yan"]);
    let mut a = p.app();
    open(&mut a);
    assert!(sees(&a, "iki hali var") && sees(&a, "Bu daldaki kalsın"));
    assert!(sees(&a, "Klasörde şu an bu daldaki hali duruyor."));
    click(&mut a, "Alınan commit’teki kalsın");
    assert_eq!(p.read("logo.png"), "\0yan");
    assert!(sees(&a, "Cherry-pick’i sürdür"));

    // A third picture is nobody's version, so none of the two is written over it.
    p.git(&["cherry-pick", "--abort"]);
    stops(&p, &["cherry-pick", "yan"]);
    p.write("logo.png", "\0elle");
    send(&mut a, Call::Look);
    assert!(sees(&a, "sonra sen değiştirmişsin") && !sees(&a, "Bu daldaki kalsın"));
    click(&mut a, "Çözüldü olarak işaretle");
    assert_eq!(p.read("logo.png"), "\0elle");
    assert!(sees(&a, "Cherry-pick’i sürdür"));
}

#[test]
fn a_choice_is_taken_back_only_where_nobody_else_wrote() {
    let p = apart();
    stops(&p, &["merge", "yan"]);
    let mut a = p.app();
    open(&mut a);
    click(&mut a, "Bunu al");
    click(&mut a, "Bunu al");
    assert!(sees(&a, "Bu dosyada çakışma kalmadı."));
    let mine = p.read("a.txt") + "elle eklenen\n";
    p.write("a.txt", &mine);
    click(&mut a, "Son seçimi geri al");
    assert_eq!(p.read("a.txt"), mine);
    assert!(sees(&a, "seçim geri alınmadı"));
    // The one before was made in a file that is gone as well.
    assert!(!sees(&a, "Son seçimi geri al") && sees(&a, "elle eklenen"));

    // Nothing is chosen while an assistant works here.
    send(&mut a, Call::Open("alt/b.txt".into()));
    a.tab().busy = true;
    click(&mut a, "Dosya silinsin");
    assert!(p.dir.join("alt/b.txt").exists());
    assert!(sees(&a, "Bu projede bir yanıt sürüyor."));
}

#[test]
fn a_file_that_is_gone_from_the_folder_can_stay_gone() {
    let p = apart();
    stops(&p, &["merge", "yan"]);
    fs::remove_file(p.dir.join("a.txt")).unwrap();
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Open("a.txt".into()));
    assert!(sees(&a, "Bu dosya klasörde yok."));
    click(&mut a, "Çözüldü olarak işaretle");
    assert_eq!(p.git(&["ls-files", "--", "a.txt"]), "");
}

#[test]
fn a_check_leads_to_the_first_line_of_the_conflict() {
    let p = apart();
    stops(&p, &["merge", "yan"]);
    let mut a = p.app();
    open(&mut a);
    // The mark in line 1 is not drawn. The line after it is.
    send(&mut a, Call::Find("a.txt".into(), 1));
    assert_eq!(repo(&a).target, Some(2));
}

#[test]
fn another_computer_shows_both_versions_without_buttons() {
    let p = apart();
    stops(&p, &["merge", "yan"]);
    let mut a = far::far(&p);
    send(&mut a, Call::Open("a.txt".into()));
    for words in ["Bu dal", "Gelen dal", "ana bir", "yan bir"] {
        assert!(sees(&a, words), "{words}");
    }
    // It can be given up there, but nobody chooses a side from here.
    assert!(sees(&a, "Birleştirmeyi iptal et"));
    for words in ["Bunu al", "İşaretle", "<<<<<<<", "yerde çakışma var"] {
        assert!(!sees(&a, words), "{words}");
    }
}

#[test]
fn the_buttons_fit_into_every_window() {
    let p = apart();
    p.git(&["switch", "-q", "yan"]);
    // The longest names are those of a rebase.
    stops(&p, &["rebase", "main"]);
    let mut a = p.app();
    open(&mut a);
    for (file, buttons) in [
        ("a.txt", ["Bunu al", "İkisini de al"]),
        ("alt/b.txt", ["Dosya silinsin", "Dosya kalsın"]),
    ] {
        send(&mut a, Call::Open(file.into()));
        for width in [608., 760., 1366.] {
            let size = Size::new(width, 600.);
            let _ = a.update(Msg::Size(size));
            // The strip says it shorter where it has to.
            let quit = match a.git_wide() {
                true => "Rebase’i iptal et…",
                false => "İptal et…",
            };
            let mut w = Window::of(size);
            for words in buttons.into_iter().chain([quit]) {
                let at = w.spot(&a, words).expect(words);
                let whole = crate::fit::measure(words, 13., weight(Weight::Medium));
                assert!(at.x + at.width <= width, "{words} at {width}: {at:?}");
                assert!(at.width >= whole.floor(), "{words} at {width}: {at:?}")
            }
        }
    }
}
