//! Commits of the main branch or of any other one come into the open one, and
//! the branch goes into the main one.
use super::*;
use crate::palette::{End, Go, Item};
use huddlemux_core::git::write::Source;

/// A branch with one commit, and one on the main branch that it lacks.
fn both() -> Project {
    let p = Project::new();
    p.git(&["switch", "-q", "-c", "iş"]);
    p.write("iş.txt", "iş\n");
    p.commit("İşi yap");
    p.git(&["switch", "-q", "main"]);
    p.write("ana.txt", "ana\n");
    p.commit("Ana dalda düzelt");
    p.git(&["switch", "-q", "iş"]);
    p
}
fn whole(a: &mut App) {
    open(a);
    send(a, Call::Pane(Pane::Whole))
}
fn asks(a: &App) -> bool {
    a.git_asks()
}
fn picked(full: &str) -> Source {
    Source::Branch(full.into())
}
const OTHER: &str = "Başka bir dalı birleştir…";
/// What the menu behind the dots offers.
fn offers(a: &mut App, words: &str) -> bool {
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    let found = sees(a, words);
    let _ = a.update(Msg::Popup(None));
    found
}
/// The rows of the list in the palette, by name.
fn rows(a: &App) -> Vec<&Item> {
    let mut rows: Vec<_> = a.palette.items.iter().collect();
    rows.sort_by(|a, b| a.title.cmp(&b.title));
    rows
}
fn names(a: &App) -> Vec<&str> {
    rows(a).iter().map(|i| i.title.as_str()).collect()
}
fn chosen(a: &App) -> &Item {
    &a.palette.items[a.palette.at]
}

#[test]
fn a_branch_catches_up_and_then_goes_into_the_main_one() {
    let p = both();
    p.write("a.txt", "commit edilmedi\n");
    let mut a = p.app();
    whole(&mut a);
    assert!(sees(&a, "main dalında burada olmayan 1 commit var."));
    // First things first: conflicts belong into this branch.
    assert!(!sees(&a, "main dalına birleştir…"));
    click(&mut a, "main dalındakileri al…");
    for words in [
        "1 commit bu dala alınsın mı?",
        "Nereden",
        "Nereye",
        "Ana dalda düzelt",
        "aynı satırları değiştirdiyse",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    let before = p.git(&["rev-parse", "HEAD"]);
    send(&mut a, Msg::Escape);
    assert!(!asks(&a) && a.page == Page::Git);
    assert_eq!(p.git(&["rev-parse", "HEAD"]), before);

    click(&mut a, "main dalındakileri al…");
    send(&mut a, Call::Answer(true));
    assert_eq!(last(&a), ("main dalından 1 commit alındı.", false));
    assert_eq!(
        (p.read("ana.txt"), p.read("a.txt")),
        ("ana\n".into(), "commit edilmedi\n".into())
    );

    // The list is still open, and the way on is another one now.
    assert_eq!(repo(&a).pane, Pane::Whole);
    assert!(sees(&a, "main dalındaki her şey burada da var."));
    click(&mut a, "main dalına birleştir…");
    for words in [
        "2 commit main dalına birleştirilsin mi?",
        "Uzak depoya bir şey gönderilmez.",
        "Commit etmediğin 1 dosya bu birleştirmeye girmez.",
        "İşi yap",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    assert!(!sees(&a, "Klasör"), "no folder has it open");
    send(&mut a, Call::Answer(true));
    assert_eq!(last(&a), ("2 commit main dalına birleştirildi.", false));
    assert_eq!(p.git(&["rev-parse", "main"]), p.git(&["rev-parse", "HEAD"]));
    // Nothing is left that only this branch has.
    assert!(!sees(&a, "Tüm dal") && repo(&a).pane == Pane::Changes);
    assert_eq!(paths(&a), ["a.txt"]);
    click(&mut a, "main dalına geç");
    assert_eq!(p.git(&["symbolic-ref", "--short", "HEAD"]), "main");
    assert_eq!(p.read("a.txt"), "commit edilmedi\n");
}

#[test]
fn a_branch_without_work_can_only_catch_up() {
    let p = Project::new();
    p.git(&["branch", "iş"]);
    p.write("ana.txt", "ana\n");
    p.commit("Ana dalda düzelt");
    p.git(&["switch", "-q", "iş"]);
    let mut a = p.app();
    whole(&mut a);
    assert!(sees(&a, "Bu dalda henüz yeni commit yok."));
    // There is nothing to review but what is not committed.
    let _ = a.update(Msg::Popup(Some(Popup::Review)));
    assert!(!repo(&a).looks_at_whole());
    let _ = a.update(Msg::Popup(None));
    click(&mut a, "main dalındakileri al…");
    assert!(sees(&a, "dal yalnızca ileri alınır"));
    send(&mut a, Call::Answer(true));
    assert_eq!(p.git(&["rev-parse", "main"]), p.git(&["rev-parse", "HEAD"]));
    assert!(!sees(&a, "Tüm dal"));
}

#[test]
fn any_other_branch_can_be_picked_from_a_list() {
    let p = both();
    // Another folder has this one open, so nobody could switch to it here.
    let copy = p.base.join("kopya");
    let path = copy.to_str().unwrap();
    p.git(&["worktree", "add", "-q", "-b", "kargo", path, "main~1"]);
    fs::write(copy.join("kargo.txt"), "kargo\n").unwrap();
    p.git(&["-C", path, "add", "-A"]);
    p.git(&["-C", path, "commit", "-qm", "Ücreti göster"]);
    let mut a = p.app();
    a.scanning = false;
    open(&mut a);
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    click(&mut a, OTHER);
    // The open one is not among them, and nothing new can be opened here.
    assert_eq!(names(&a), ["kargo", "main"]);
    assert_eq!(rows(&a)[0].note, "Ücreti göster");
    let _ = a.update(Move::Typed("ücreti".into()).into());
    assert_eq!(names(&a), ["kargo"], "found by its last commit");
    let _ = a.update(Move::Typed("yok böyle".into()).into());
    assert!(names(&a).is_empty() && sees(&a, "Dal adı veya son commit’inin başlığını yaz."));

    let _ = a.update(Move::Typed("karg".into()).into());
    let before = p.git(&["rev-parse", "HEAD"]);
    send(&mut a, Move::Enter);
    assert!(asks(&a) && a.popup.is_none());
    for words in [
        "1 commit bu dala alınsın mı?",
        "Ücreti göster",
        "aynı satırları değiştirdiyse",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    let texts = Window::new().texts(&a);
    let from = texts.iter().position(|t| t == "Nereden").unwrap();
    assert_eq!(texts[from..from + 4], ["Nereden", "kargo", "Nereye", "iş"]);
    send(&mut a, Msg::Escape);
    assert!(!asks(&a) && p.git(&["rev-parse", "HEAD"]) == before);
    send(&mut a, Call::Take(picked("refs/heads/kargo")));
    send(&mut a, Call::Answer(true));
    assert_eq!(last(&a), ("kargo dalından 1 commit alındı.", false));
    assert_eq!(
        p.git(&["log", "-1", "--format=%s"]),
        "Merge branch 'kargo' into iş"
    );
    // That was all, and the main branch has not come along.
    assert!(p.dir.join("kargo.txt").exists() && !p.dir.join("ana.txt").exists());
    send(&mut a, Call::Take(picked("refs/heads/kargo")));
    let none = "kargo dalında bu dalda olmayan commit yok.";
    assert!(!asks(&a) && last(&a) == (none, true));
    send(&mut a, Call::Branches);
    let kargo = rows(&a).into_iter().find(|i| i.title == "kargo").unwrap();
    assert!(matches!(kargo.go, Go::Not("Başka klasörde açık")));
}

#[test]
fn a_branch_of_the_remote_can_be_picked_as_well() {
    let p = Project::shared();
    p.git(&["switch", "-q", "-c", "onlar"]);
    p.write("onlar.txt", "onlar\n");
    p.commit("Onların işi");
    p.git(&["push", "-q", "origin", "onlar:main", "onlar:deneme"]);
    p.git(&["switch", "-q", "-c", "iş", "main"]);
    p.git(&["branch", "-q", "-D", "onlar"]);
    p.write("biz.txt", "biz\n");
    p.commit("Bizim iş");
    let mut a = p.app();
    open(&mut a);
    // The main branch is older here than there, and each can be meant.
    send(&mut a, Call::Merge);
    assert_eq!(names(&a), ["main", "origin/deneme", "origin/main"]);
    let marks: Vec<_> = rows(&a).iter().map(|i| i.end.clone()).collect();
    let mark = |words: &str| End::Text(words.into());
    let all = [mark("Varsayılan"), mark("Uzakta"), mark("Varsayılan")];
    assert_eq!(marks, all);
    // Switching leads to the local one in any case.
    send(&mut a, Call::Branches);
    assert_eq!(names(&a), ["iş", "main", "origin/deneme"]);

    send(&mut a, Call::Merge);
    let _ = a.update(Move::Typed("origin/main".into()).into());
    send(&mut a, Move::Enter);
    assert!(sees(&a, "1 commit bu dala alınsın mı?") && sees(&a, "origin/main"));
    send(&mut a, Call::Answer(true));
    assert_eq!(last(&a), ("origin/main dalından 1 commit alındı.", false));
    assert!(p.dir.join("onlar.txt").exists());
    assert!(repo(&a).asked.is_none(), "nobody has asked the remote");
}

#[test]
fn the_palette_leads_from_a_chat_to_the_question() {
    let p = both();
    let mut a = p.app();
    // Nobody has worked in this folder yet.
    let find = |level, words: &str| Move::Open(level, words.into());
    send(&mut a, find(Level::Branches, ""));
    assert_eq!(names(&a), ["iş", "main"]);
    a.branches.clear();
    send(&mut a, find(Level::All, "başka dalı birleştir"));
    assert_eq!(chosen(&a).title, OTHER);
    send(&mut a, Move::Enter);
    assert_eq!((a.palette.level, names(&a)), (Level::Merge, vec!["main"]));
    assert!(a.repos.is_empty(), "to look for one is no work either");
    let _ = a.update(Move::Back.into());
    assert_eq!(chosen(&a).title, OTHER);
    send(&mut a, Move::Enter);
    assert!(a.page == Page::Chat);
    send(&mut a, Move::Enter);
    assert!(a.page == Page::Git && asks(&a) && sees(&a, "Ana dalda düzelt"));
}

#[test]
fn another_branch_is_offered_where_one_is_open() {
    let p = both();
    let mut a = p.app();
    open(&mut a);
    assert!(offers(&mut a, OTHER) && offers(&mut a, "main dalındakileri al…"));
    // Nothing is said about the main branch on itself, but others can come in.
    p.git(&["switch", "-q", "main"]);
    send(&mut a, Call::Look);
    assert!(offers(&mut a, OTHER) && !offers(&mut a, "main dalı"));
    p.git(&["switch", "-q", "--detach"]);
    send(&mut a, Call::Look);
    assert!(!offers(&mut a, OTHER) && offers(&mut a, "Dal değiştir veya aç…"));
}

#[test]
fn a_conflict_leads_straight_to_its_file() {
    // Picked from the list, the main branch is one like all others.
    for from in [Source::Main, picked("refs/heads/main")] {
        conflict(from)
    }
}
fn conflict(from: Source) {
    let p = both();
    p.git(&["switch", "-q", "main"]);
    p.write("a.txt", "bir\nana\nüç\n");
    p.commit("Ana");
    p.git(&["switch", "-q", "iş"]);
    p.write("a.txt", "bir\nbenim\nüç\n");
    p.commit("Benim");
    let mut a = p.app();
    whole(&mut a);
    send(&mut a, Call::Take(from.clone()));
    send(&mut a, Call::Answer(true));
    // No good news: the line about the branch says how it goes on.
    assert!(repo(&a).last.is_none() && repo(&a).halted());
    assert!(sees(&a, "1 dosyada çakışma çözülmeli"));
    assert_eq!(
        (repo(&a).pane, &repo(&a).side),
        (Pane::Changes, &Side::File("a.txt".into()))
    );
    assert!(sees(&a, "Gelen dal") && sees(&a, "Bunu al"));
    // Nothing else can be joined meanwhile.
    send(&mut a, Call::Pane(Pane::Whole));
    assert!(!sees(&a, "main dalındakileri al…") && !offers(&mut a, OTHER));
    send(&mut a, Call::Pane(Pane::Changes));
    click(&mut a, "İkisini de al");
    click(&mut a, "Çözüldü olarak işaretle");
    click(&mut a, "Birleştirmeyi bitir");
    assert_eq!(p.read("a.txt"), "bir\nbenim\nana\nüç\n");
    assert_eq!(
        p.git(&["log", "-1", "--format=%s"]),
        "Merge branch 'main' into iş"
    );

    // Somebody who went back to the chat hears of it there.
    p.git(&["reset", "-q", "--hard", "HEAD~1"]);
    send(&mut a, Call::Look);
    send(&mut a, Call::Take(from));
    let task = a.update(Call::Answer(true).into());
    a.page = Page::Chat;
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    assert!(sees(&a, "main dalıyla çakışma var: a.txt.") && sees(&a, "Göster"));
}

#[test]
fn files_do_not_change_under_an_answer() {
    let p = both();
    let mut a = p.app();
    whole(&mut a);
    a.tab().busy = true;
    click(&mut a, "main dalındakileri al…");
    assert!(!asks(&a) && last(&a) == (BUSY, true));
    send(&mut a, Call::Dismiss);
    send(&mut a, Call::Take(picked("refs/heads/main")));
    assert!(!asks(&a) && last(&a) == (BUSY, true));
    a.tab().busy = false;
    send(&mut a, Call::Dismiss);
    send(&mut a, Call::Take(Source::Main));
    // It began while the question stood there.
    a.tab().busy = true;
    send(&mut a, Call::Answer(true));
    assert!(!asks(&a) && last(&a) == (BUSY, true));
    assert!(!p.dir.join("ana.txt").exists());
}

#[test]
fn an_answer_in_another_folder_of_the_repository_counts_as_well() {
    let p = both();
    p.write("web/bir.txt", "bir\n");
    p.write("api/bir.txt", "bir\n");
    p.commit("iki klasör");
    let mut a = p.app();
    a.tab().chat.cwd = p.dir.join("web");
    let web = a.current().id;
    let chat = Chat::at(Connection::Claude, p.dir.join("api"), None).unwrap();
    let _ = a.new_tab(chat, "Api".into());
    open(&mut a);
    let dir = a.git_folder().unwrap();
    assert!(dir.ends_with("api"));
    assert!(a.current().id != web && !a.at_work(&dir));
    a.tabs[0].busy = true;
    assert!(a.at_work(&dir));
    send(&mut a, Call::Take(picked("refs/heads/main")));
    assert!(!asks(&a) && last(&a) == (BUSY, true));
    // A chat of another project holds nothing up.
    a.tabs[0].chat.cwd = p.base.join("başka");
    assert!(!a.at_work(&dir));
}

#[test]
fn the_folder_of_the_main_branch_changes_as_well() {
    let p = Project::new();
    let copy = p.base.join("proje-iş");
    let path = copy.to_str().unwrap();
    p.git(&["worktree", "add", "-q", "-b", "iş", path]);
    fs::write(copy.join("iş.txt"), "iş\n").unwrap();
    p.git(&["-C", path, "add", "-A"]);
    p.git(&["-C", path, "commit", "-qm", "İşi yap"]);
    // One chat in the project, whose page was open, and one in the copy.
    let mut a = p.app();
    a.tab().chat.id = Some("projedeki".into());
    open(&mut a);
    assert!(paths(&a).is_empty());
    let chat = Chat::at(Connection::Claude, copy.clone(), None).unwrap();
    let _ = a.new_tab(chat, "İş".into());
    // The list of chats was read, and with it which folders are copies.
    let task = a.look_for_homes();
    run(&mut a, task, |msg| matches!(msg, Msg::Apart(_)));
    whole(&mut a);
    let first = a.tabs[0].id;
    a.tabs[0].busy = true;
    click(&mut a, "main dalına birleştir…");
    assert!(!asks(&a) && last(&a).0.starts_with("Ana dalın açık olduğu klasörde"));
    a.tabs[0].busy = false;
    send(&mut a, Call::Land);
    assert!(sees(&a, "Klasör") && sees(&a, "Bu klasördeki dosyalar da yeni haline geçer."));
    a.tabs[0].busy = true;
    send(&mut a, Call::Answer(true));
    assert!(last(&a).1 && !p.dir.join("iş.txt").exists());
    a.tabs[0].busy = false;

    let before = a.repos[&p.dir].status.as_ref().unwrap().oid.clone();
    send(&mut a, Call::Land);
    send(&mut a, Call::Answer(true));
    assert_eq!(last(&a), ("1 commit main dalına birleştirildi.", false));
    assert_eq!(p.read("iş.txt"), "iş\n");
    let there = a.repos[&p.dir].status.as_ref().unwrap();
    assert!(there.oid != before && there.changes.is_empty());
    // The copy has done its work.
    assert!(sees(&a, "Kopyayı kaldır…") && !sees(&a, "main dalına geç"));
    assert_eq!(a.tabs[0].id, first);
}

#[test]
fn a_branch_that_went_apart_from_its_remote_can_be_joined() {
    let p = Project::shared();
    p.git(&["switch", "-q", "-c", "onlar"]);
    p.write("onlar.txt", "onlar\n");
    p.commit("Onların işi");
    p.git(&["push", "-q", "origin", "onlar:main"]);
    p.git(&["switch", "-q", "main"]);
    p.write("biz.txt", "biz\n");
    p.commit("Bizim iş");
    p.git(&["fetch", "-q"]);
    let mut a = p.app();
    open(&mut a);
    assert!(sees(&a, "Dallar ayrıştı") && sees(&a, "Birleştir…"));
    // The other way is still there where it has room.
    assert!(deeds(&a).iter().any(|c| matches!(c, Call::Hand)));
    send(&mut a, Call::Pull);
    let (words, failed) = last(&a);
    assert!(
        failed && words.ends_with("Dosyaların aynı kaldı."),
        "{words}"
    );
    click(&mut a, "Birleştir…");
    assert!(sees(&a, "1 commit bu dala alınsın mı?") && sees(&a, "origin/main"));
    send(&mut a, Call::Answer(true));
    assert_eq!(last(&a), ("origin/main dalından 1 commit alındı.", false));
    assert!(p.dir.join("onlar.txt").exists() && p.dir.join("biz.txt").exists());
    assert!(
        repo(&a).asked.is_none(),
        "nobody has asked the remote but the pull before"
    );
}

#[test]
fn another_computer_tells_how_the_branch_stands_and_joins_it() {
    let p = both();
    let mut a = far::far(&p);
    super::there::knows_less(&mut a);
    send(&mut a, Call::Pane(Pane::Whole));
    assert!(sees(&a, "main dalında burada olmayan 1 commit var."));
    assert!(!sees(&a, "main dalındakileri al…"));
    // One that can do it has the button as well.
    let mut a = far::far(&p);
    send(&mut a, Call::Pane(Pane::Whole));
    click(&mut a, "main dalındakileri al…");
    assert!(a.git_asks() && sees(&a, "alınsın mı?"));
    send(&mut a, Call::Answer(true));
    let last = a.current().far.last.as_ref().unwrap();
    assert!(!last.failed, "{}", last.words);
    assert!(!sees(&a, "main dalında burada olmayan"));
    // Its branches are listed there, as here.
    send(&mut a, Call::Merge);
    assert!(a.palette_open());
}

#[test]
fn the_question_fits_into_every_window() {
    let p = both();
    for i in 0..60 {
        p.git(&[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            &format!("{i} {}", "uzun ".repeat(30)),
        ]);
    }
    let mut a = p.app();
    whole(&mut a);
    send(&mut a, Call::Take(Source::Main));
    send(&mut a, Call::Answer(true));
    send(&mut a, Call::Land);
    for (width, height) in [(608., 416.), (760., 520.), (1366., 768.)] {
        let size = Size::new(width, height);
        let _ = a.update(Msg::Size(size));
        let mut w = Window::of(size);
        assert!(w.texts(&a).iter().any(|t| t == "12 commit daha"));
        let yes = w.spot(&a, "Birleştir").unwrap();
        assert!(
            yes.y + yes.height < height && yes.x + yes.width < width,
            "{yes:?}"
        );
    }
}
