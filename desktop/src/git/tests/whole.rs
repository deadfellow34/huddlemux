//! Everything that a branch brings to the main one, in a list of its own.
use super::*;

/// A branch with two commits, and a file that is not committed.
fn ahead() -> Project {
    let p = Project::new();
    p.git(&["switch", "-q", "-c", "ödeme"]);
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.commit("Yazıyı düzelt");
    p.write(
        "ışık/yeni dosya.txt",
        "bir\nconst password = 'çok-gizli';\n",
    );
    p.commit("Dosya ekle");
    p.write("alt/b.txt", "henüz değil\n");
    p
}
/// Presses a row of the "İncelet" menu.
fn menu(a: &mut App, words: &str) {
    let _ = a.update(Msg::Popup(Some(Popup::Review)));
    click(a, words);
    assert!(a.popup.is_none(), "{words}")
}
fn repo_mut(a: &mut App) -> &mut Repo {
    let dir = a.folder().unwrap();
    a.repos.get_mut(&dir).unwrap()
}
fn part(path: &str) -> Side {
    Side::Part(path.into())
}
fn brings(a: &App) -> Vec<&str> {
    let files = a.shown_repo().unwrap().brought.files().iter();
    files.map(|f| f.path.as_str()).collect()
}

#[test]
fn a_branch_shows_all_that_it_adds_up_to() {
    let p = ahead();
    let mut a = full_labels(p.app());
    open(&mut a);
    assert!(sees(&a, "henüz değil"));
    click(&mut a, "Tüm dal");
    assert_eq!(brings(&a), ["a.txt", "ışık/yeni dosya.txt"]);
    assert!(sees(&a, "main dalından beri 2 commit, 2 dosya"));
    // Work that is in no commit yet is no part of it.
    assert!(!sees(&a, "b.txt"));
    // The first file is open beside the list, and the keys lead to the next.
    assert_eq!(repo(&a).side, part("a.txt"));
    assert!(sees(&a, "iki buçuk"));
    send(&mut a, Call::Next(true));
    assert_eq!(repo(&a).side, part("ışık/yeni dosya.txt"));
    assert!(sees(&a, "çok-gizli") && sees(&a, "Yeni"));
    send(&mut a, Call::Next(true));
    assert_eq!(repo(&a).side, part("ışık/yeni dosya.txt"));
    // A commit is not taken back in parts.
    assert!(!deeds(&a).iter().any(|c| matches!(c, Call::Undo(_))));
    send(&mut a, Call::Quote(0));
    let draft = a.current().draft.text();
    assert!(draft.starts_with("`ışık/yeni dosya.txt:1`\n"), "{draft}");
    open(&mut a);

    // The past tells where the branch began.
    send(&mut a, Call::Pane(Pane::Past));
    let mut w = Window::of(Size::new(a.width, a.height));
    let texts = w.texts(&a);
    assert_eq!(texts.iter().filter(|t| *t == "main").count(), 1);
    let name = w.spot(&a, "main").unwrap();
    let first = w.spot(&a, "ilk").unwrap();
    assert!((name.center_y() - first.center_y()).abs() < 4.);
    send(&mut a, Call::Pane(Pane::Whole));
    assert_eq!(repo(&a).side, part("a.txt"));
}

#[test]
fn a_narrow_page_leads_to_a_file_of_the_branch_and_back() {
    let p = ahead();
    let mut a = p.app();
    let _ = a.update(Msg::Size(Size::new(700., 600.)));
    open(&mut a);
    send(&mut a, Call::Pane(Pane::Whole));
    assert_eq!(repo(&a).side, Side::Nothing);
    click(&mut a, "yeni dosya.txt");
    assert!(sees(&a, "çok-gizli") && !sees(&a, "dalından beri"));
    send(&mut a, Msg::Escape);
    assert!(a.page == Page::Git && sees(&a, "a.txt"));
}

#[test]
fn the_list_is_there_only_while_the_branch_has_something_of_its_own() {
    let p = Project::new();
    let mut a = full_labels(p.app());
    open(&mut a);
    assert!(!sees(&a, "Tüm dal"), "the main branch");
    p.git(&["switch", "-q", "-c", "iş"]);
    send(&mut a, Call::Look);
    assert!(!sees(&a, "Tüm dal"), "nothing is new");
    p.write("a.txt", "bir\n");
    p.commit("Kısalt");
    send(&mut a, Call::Look);
    send(&mut a, Call::Pane(Pane::Whole));
    assert!(sees(&a, "main dalından beri 1 commit, 1 dosya"));

    // A new commit joins the list, and the open file stays.
    send(&mut a, Call::Part("a.txt".into()));
    p.write("0.txt", "sıfır\n");
    p.write("a.txt", "bir buçuk\n");
    p.commit("Bir daha");
    send(&mut a, Call::Look);
    assert_eq!(brings(&a), ["0.txt", "a.txt"]);
    assert_eq!(repo(&a).side, part("a.txt"));
    assert!(sees(&a, "bir buçuk") && sees(&a, "2 commit"));
    // The file is as on the main branch again.
    p.write("a.txt", "bir\niki\nüç\n");
    p.commit("Vazgeç");
    send(&mut a, Call::Look);
    assert_eq!(
        (brings(&a), &repo(&a).side),
        (vec!["0.txt"], &part("0.txt"))
    );

    // Another branch is open: the page goes back to what changed.
    p.git(&["switch", "-q", "main"]);
    send(&mut a, Call::Look);
    assert!(repo(&a).pane == Pane::Changes && !sees(&a, "Tüm dal"));
    assert!(matches!(repo(&a).side, Side::Commit(_)));
    // Without a branch nobody asks what it brings.
    p.git(&["switch", "-q", "--detach", "iş"]);
    send(&mut a, Call::Look);
    assert!(!sees(&a, "Tüm dal"));
}

#[test]
fn commits_that_undo_each_other_leave_nothing_to_show() {
    let p = Project::new();
    p.git(&["switch", "-q", "-c", "iş"]);
    p.write("a.txt", "bir\n");
    p.commit("Kısalt");
    p.write("a.txt", "bir\niki\nüç\n");
    p.commit("Vazgeç");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Pane(Pane::Whole));
    assert!(sees(&a, "Fark yok.") && repo(&a).side == Side::Nothing);
}

#[test]
fn a_late_answer_does_not_replace_a_newer_one() {
    let p = ahead();
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Pane(Pane::Whole));
    let dir = a.folder().unwrap();
    let old = ("0".repeat(40), 0);
    let _ = a.update(Call::Whole(dir.clone(), old.clone(), None).into());
    assert!(repo(&a).pane == Pane::Whole && sees(&a, "Tüm dal"));
    let base = repo(&a).whole().unwrap().base.clone();
    let _ = a.update(Call::Since(dir, old, base, Err("eski yanıt".into())).into());
    assert_eq!(brings(&a).len(), 2);
}

#[test]
fn the_check_reads_what_the_branch_has_committed() {
    let p = ahead();
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Pane(Pane::Whole));
    menu(&mut a, "Yerel denetim");
    assert!(sees(&a, "Yerel denetim: tüm dal"));
    assert!(sees(&a, "2 dosya okundu, 1 sorun bulundu."));
    // What is not committed has an own list, and a turn does not replace this one.
    p.write("alt/b.txt", "debugger;\n");
    let dir = a.folder().unwrap();
    let task = a.check(dir.clone(), false);
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    assert!(sees(&a, "1 sorun bulundu.") && !sees(&a, "debugger;"));
    assert!(sees(&a, "Yerel denetim 1 sorun buldu."), "said beside it");
    let _ = a.update(Msg::Seen);
    click(&mut a, "ışık/yeni dosya.txt:2");
    let found = (Pane::Whole, &part("ışık/yeni dosya.txt"));
    assert_eq!((repo(&a).pane, &repo(&a).side), found);
    assert_eq!(repo(&a).target, Some(2));
    let task = a.check(dir.clone(), false);
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    assert!(sees(&a, "Olası gizli anahtar"), "still at the same finding");
    click(&mut a, "Denetime dön");
    assert_eq!(repo(&a).side, Side::Check);
    // Only one file.
    send(&mut a, Call::Part("a.txt".into()));
    let _ = a.update(Call::Narrow.into());
    menu(&mut a, "Yerel denetim");
    assert!(sees(&a, "1 dosyada sorun bulunmadı."));
    let _ = a.update(Call::Narrow.into());
    menu(&mut a, "Yerel denetim");
    assert!(sees(&a, "1 sorun bulundu."));

    // A commit that takes it back leaves the list without it.
    p.write("ışık/yeni dosya.txt", "bir\n");
    p.git(&["commit", "-qm", "Anahtarı çıkar", "ışık"]);
    send(&mut a, Call::Look);
    assert_eq!(repo(&a).side, Side::Check);
    assert!(sees(&a, "2 dosyada sorun bulunmadı."));

    // The way from a chat leads to what is not committed.
    let _ = a.update(Msg::Page(Page::Chat));
    p.write("alt/b.txt", "bir\ndebugger;\n");
    let task = a.check(dir, false);
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    assert!(sees(&a, "Yerel denetim 1 sorun buldu."));
    click(&mut a, "Göster");
    assert!(a.page == Page::Git && repo(&a).pane == Pane::Changes);
    assert!(sees(&a, "debugger;") && !sees(&a, "tüm dal"));
    click(&mut a, "alt/b.txt:2");
    assert_eq!(repo(&a).side, Side::File("alt/b.txt".into()));
}

#[test]
fn a_check_waits_for_the_lines_of_the_branch() {
    let p = ahead();
    let mut a = p.app();
    open(&mut a);
    let lines = a.update(Call::Pane(Pane::Whole).into());
    let _ = a.update(Call::CheckWhole.into());
    assert!(sees(&a, "Okunuyor…") && sees(&a, "Denetleniyor…"));
    run(&mut a, lines, |msg| matches!(msg, Msg::Repo(_)));
    assert!(sees(&a, "2 dosya okundu, 1 sorun bulundu."));
    // Git has no answer.
    repo_mut(&mut a).takes_whole(Err("Dal okunamadı.".into()));
    assert!(sees(&a, "Dal okunamadı.") && !sees(&a, "Denetleniyor…"));
}

#[test]
fn a_review_is_about_the_list_that_is_open() {
    let p = ahead();
    let mut a = p.app();
    open(&mut a);
    let line = |a: &mut App, words: &str| {
        let _ = a.update(Msg::Popup(Some(Popup::Review)));
        let told = Window::new().clicked(a, words);
        let _ = a.update(Msg::Popup(None));
        match &told[..] {
            [Msg::Work(line)] => line.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(line(&mut a, "Codex incelesin…"), "/review codex --all");
    send(&mut a, Call::Pane(Pane::Whole));
    assert_eq!(line(&mut a, "Codex incelesin…"), "/review codex --branch");
    let _ = a.update(Call::Narrow.into());
    assert_eq!(
        line(&mut a, "Claude incelesin…"),
        "/review claude --branch a.txt"
    );

    // The lines to choose from stand beside the files that they are from.
    let ask = |words: &str| Msg::Work(format!("/review codex --select {words}"));
    send(&mut a, ask("--branch a.txt"));
    assert!(sees(&a, "Codex için satır seç") && sees(&a, "iki buçuk"));
    assert!(repo(&a).pane == Pane::Whole && sees(&a, "dalından beri"));
    p.git(&["add", "alt/b.txt"]);
    send(&mut a, ask("--staged"));
    assert!(repo(&a).pane == Pane::Changes && sees(&a, "henüz değil"));
    let mut a = full_labels(p.app());
    open(&mut a);
    send(&mut a, ask("--branch"));
    assert!(sees(&a, "iki buçuk") && sees(&a, "main dalından beri 2 commit"));
    // A typed question about the branch says what it was about.
    send(&mut a, Msg::Work("/diff --branch".into()));
    assert!(sees(&a, "Tüm dal") && !sees(&a, "Çalışma klasörü"));
    send(&mut a, Msg::Work("/review --branch".into()));
    assert!(sees(&a, "1 sorun bulundu.") && !sees(&a, "izlemediği"));

    let mut a = full_labels(far::far(&p));
    send(&mut a, ask("--branch"));
    assert!(sees(&a, "iki buçuk") && sees(&a, "main dalından beri 2 commit"));
    assert!(a.current().git.selection.is_some());
}

#[test]
fn a_branch_of_another_computer_is_shown_as_well() {
    let p = ahead();
    let mut a = full_labels(far::far(&p));
    assert!(sees(&a, "henüz değil"));
    click(&mut a, "Tüm dal");
    assert_eq!(brings(&a), ["a.txt", "ışık/yeni dosya.txt"]);
    assert_eq!(a.current().far.side, part("a.txt"));
    assert!(sees(&a, "main dalından beri 2 commit, 2 dosya") && sees(&a, "iki buçuk"));
    // The lines are here already, so nobody is asked for them.
    let _ = a.update(Call::Next(true).into());
    assert!(!a.current().ssh.as_ref().unwrap().working);
    assert!(sees(&a, "çok-gizli"));
    menu(&mut a, "Yerel denetim");
    assert!(!a.current().ssh.as_ref().unwrap().working);
    assert!(sees(&a, "Yerel denetim: tüm dal") && sees(&a, "1 sorun bulundu."));
    click(&mut a, "ışık/yeni dosya.txt:2");
    assert_eq!(a.current().far.target, Some(2));

    // What is not committed is looked at over there.
    send(&mut a, Call::Check);
    assert!(a.current().far.pane == Pane::Changes && !sees(&a, "tüm dal"));
    send(&mut a, Call::Pane(Pane::Whole));

    // The main branch took a part over in the meantime.
    p.git(&["branch", "-f", "main", "HEAD~1"]);
    send(&mut a, Call::Look);
    assert_eq!(brings(&a), ["ışık/yeni dosya.txt"]);
    // And then all of it.
    p.git(&["branch", "-f", "main", "HEAD"]);
    send(&mut a, Call::Look);
    assert!(a.current().far.pane == Pane::Changes && !sees(&a, "Tüm dal"));
    assert!(sees(&a, "henüz değil"));
}

#[test]
fn whoever_left_while_the_branch_was_read_stays_in_the_chat() {
    let p = ahead();
    let mut a = far::far(&p);
    let own = |msg: &Msg| matches!(msg, Msg::Worked(..) | Msg::Ssh(_));
    send(&mut a, Call::Pane(Pane::Whole));
    // The turn has moved the main branch on.
    p.git(&["branch", "-f", "main", "HEAD~1"]);
    let look = a.far_ends();
    let _ = a.update(Msg::Page(Page::Chat));
    run(&mut a, look, own);
    assert!(a.page == Page::Chat && !a.current().ssh.as_ref().unwrap().working);
    open(&mut a);
    assert_eq!(brings(&a), ["ışık/yeni dosya.txt"]);
}

#[test]
fn a_question_about_the_branch_waits_for_the_one_before_it() {
    let p = ahead();
    let mut a = far::far(&p);
    let own = |msg: &Msg| matches!(msg, Msg::Repo(_) | Msg::Worked(..) | Msg::Ssh(_));
    let first = a.update(Call::Look.into());
    let _ = a.update(Call::Pane(Pane::Whole).into());
    assert!(a.current().git_error.is_empty());
    run(&mut a, first, own);
    assert_eq!(brings(&a).len(), 2);

    // Somebody asks for the changes while the list of the branch is open, and
    // the main branch has all of it by now.
    p.git(&["branch", "-f", "main", "HEAD"]);
    let look = a.ssh_command("/git --all".into());
    run(&mut a, look, own);
    assert!(a.current().far.pane == Pane::Changes && sees(&a, "henüz değil"));
}
