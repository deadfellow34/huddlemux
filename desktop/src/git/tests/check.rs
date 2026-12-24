//! The offline check: what it shows, and the way through what it found.
use super::*;

#[test]
fn the_check_leads_to_the_line_it_is_about() {
    let p = Project::new();
    p.write("a.txt", "bir\n<<<<<<< benim\nüç\n");
    p.write("yeni.js", "let x = 1;\ndebugger;\n");
    let mut a = p.app();
    send(&mut a, Msg::Work("/review".into()));
    assert!(a.page == Page::Git && repo(&a).side == Side::Check);
    let found: Vec<_> = {
        let check = repo(&a).check.as_ref().unwrap();
        check
            .findings
            .iter()
            .map(|f| (f.file.clone(), f.line))
            .collect()
    };
    assert_eq!(found, [("a.txt".into(), 2), ("yeni.js".into(), 2)]);
    assert!(sees(&a, "yeni.js:2"));
    send(&mut a, Call::Find("yeni.js".into(), 2));
    assert_eq!(repo(&a).side, Side::File("yeni.js".into()));
    assert_eq!(repo(&a).target, Some(2));
    // Only the open file.
    let _ = a.update(Call::Narrow.into());
    send(&mut a, Call::Check);
    assert_eq!(repo(&a).check.as_ref().unwrap().findings.len(), 1);
}

#[test]
fn the_check_after_a_turn_speaks_up_only_for_news() {
    let p = Project::new();
    let mut a = p.app();
    send(&mut a, Msg::Work("/review auto on".into()));
    a.toast = None;
    let id = a.current().id;
    let turn = |a: &mut App| {
        a.toast = None;
        let task = a.git_after(id);
        run(a, task, |msg| matches!(msg, Msg::Repo(_)));
        a.toast.is_some()
    };
    assert!(!turn(&mut a), "nothing was found");
    p.write("a.txt", "bir\ndebugger;\n");
    assert!(turn(&mut a));
    assert!(!turn(&mut a), "the same again");
    send(&mut a, Msg::Work("/review auto off".into()));
    p.write("a.txt", "debugger;\ndebugger;\n");
    assert!(!turn(&mut a));
}

/// One finding of every kind, and a file without any.
fn messy() -> Project {
    let p = Project::new();
    p.write("a.txt", "bir\niki  \nüç\n");
    p.write("alt/b.txt", "bir\niki\nüç\ndört\n");
    p.write("ayar.js", "const x = 1;\nconst password = 'çok-gizli';\n");
    p.write("yeni.js", "let x = 1;\n  debugger;\n");
    p
}
fn trail(a: &App) -> Option<(usize, &str)> {
    let repo = a.shown_repo().unwrap();
    repo.found().map(|(i, f)| (i, &*f.file))
}

#[test]
fn a_result_shows_the_lines_but_no_secret() {
    let p = messy();
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Check);
    let texts = Window::new().texts(&a);
    let has = |words: &str| texts.iter().any(|t| t == words);
    assert!(has("4 dosya okundu, 3 sorun bulundu."), "{texts:?}");
    assert!(has("debugger;") && has("yeni.js:2") && has("Hata ayıklama kodu"));
    assert!(has("iki··") && has("a.txt:2") && has("Satır sonunda boşluk"));
    assert!(has("ayar.js:2") && has("Gizli olabileceği için satır burada yazılmadı."));
    assert!(!texts.iter().any(|t| t.contains("gizli'")), "{texts:?}");
}

#[test]
fn the_way_leads_from_one_finding_to_the_next_and_back_to_all() {
    let p = messy();
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Open("alt/b.txt".into()));
    assert_eq!(trail(&a), None);
    send(&mut a, Call::Check);
    click(&mut a, "yeni.js:2");
    assert_eq!(trail(&a), Some((1, "yeni.js")));
    assert!(sees(&a, "2 / 3") && sees(&a, "Hata ayıklama kodu"));
    assert_eq!(repo(&a).target, Some(2));
    send(&mut a, Call::Found(true));
    assert_eq!(trail(&a), Some((2, "a.txt")));
    assert_eq!(repo(&a).target, Some(2));
    // After the last one comes the first, and the other way around.
    send(&mut a, Call::Found(true));
    assert_eq!(trail(&a), Some((0, "ayar.js")));
    send(&mut a, Call::Found(false));
    assert_eq!(trail(&a), Some((2, "a.txt")));
    // A file that is as it was has nothing to show, so it is left out.
    p.write("a.txt", "bir\niki\nüç\n");
    send(&mut a, Call::Found(false));
    send(&mut a, Call::Look);
    assert_eq!(trail(&a), Some((1, "yeni.js")));
    send(&mut a, Call::Found(true));
    assert_eq!(trail(&a), Some((0, "ayar.js")));

    // Back on the list, it is read again: one of them is gone.
    let task = a.update(Msg::Escape);
    assert!(a.page == Page::Git && repo(&a).side == Side::Check);
    assert!(sees(&a, "3 sorun bulundu"), "the old list until then");
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    assert!(sees(&a, "2 sorun bulundu") && a.toast.is_none());
    // The list closes to what was open before it.
    send(&mut a, Call::Close);
    assert_eq!(repo(&a).side, Side::File("alt/b.txt".into()));

    // Any other way into a file has nothing to do with the list.
    send(&mut a, Call::Check);
    click(&mut a, "yeni.js:2");
    send(&mut a, Call::Open("ayar.js".into()));
    assert_eq!(trail(&a), None);
    assert!(!sees(&a, "Denetime dön"));
}

#[test]
fn the_result_for_one_file_stays_one_for_that_file() {
    let p = messy();
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Open("yeni.js".into()));
    let _ = a.update(Call::Narrow.into());
    send(&mut a, Call::Check);
    click(&mut a, "yeni.js:2");
    // There is only one, so nothing leads to another one.
    assert!(sees(&a, "Denetime dön") && !sees(&a, "1 / 1"));
    send(&mut a, Call::Found(true));
    assert_eq!(trail(&a), Some((0, "yeni.js")));
    click(&mut a, "Denetime dön");
    assert!(sees(&a, "1 dosya okundu, 1 sorun bulundu."));
}

#[test]
fn a_new_result_does_not_lead_somebody_astray() {
    let p = messy();
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Check);
    click(&mut a, "yeni.js:2");
    let dir = a.folder().unwrap();
    // The grave one before it was put right.
    p.write("ayar.js", "const x = 1;\n");
    let task = a.check(dir.clone(), false);
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    assert_eq!(trail(&a), Some((0, "yeni.js")));
    p.write("yeni.js", "let x = 1;\n");
    let task = a.check(dir, false);
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    assert_eq!(trail(&a), None);
}

#[test]
fn a_narrow_page_goes_back_step_by_step() {
    let p = messy();
    let mut a = p.app();
    let _ = a.update(Msg::Size(Size::new(700., 600.)));
    open(&mut a);
    send(&mut a, Call::Check);
    click(&mut a, "ayar.js:2");
    assert_eq!(repo(&a).side, Side::File("ayar.js".into()));
    send(&mut a, Msg::Escape);
    assert_eq!(repo(&a).side, Side::Check);
    send(&mut a, Msg::Escape);
    assert_eq!(repo(&a).side, Side::Nothing);
    send(&mut a, Msg::Escape);
    assert!(a.page == Page::Chat);
}

#[test]
fn a_check_on_another_computer_looks_the_same() {
    let p = messy();
    p.git(&["add", "yeni.js", "ayar.js"]);
    p.write("sonra.txt", "debugger;\n");
    let mut a = far::far(&p);
    send(&mut a, Call::Check);
    assert_eq!(a.current().far.side, Side::Check);
    // That computer compares only what Git knows.
    assert!(sees(&a, "3 sorun bulundu. Yeni dosyalara bakılmadı."));
    click(&mut a, "yeni.js:2");
    assert_eq!(trail(&a), Some((1, "yeni.js")));
    assert!(sees(&a, "2 / 3") && sees(&a, "let x = 1;"));
    assert_eq!(a.current().far.target, Some(2));
    // Nobody has to ask for the list again.
    let _ = a.update(Msg::Escape);
    assert!(!a.current().ssh.as_ref().unwrap().working);
    assert_eq!(a.current().far.side, Side::Check);
    assert!(sees(&a, "3 sorun bulundu"));
}

#[test]
fn a_file_with_one_block_has_its_buttons_beside_the_name() {
    let p = Project::new();
    let long: String = (1..=30).map(|n| format!("satır {n}\n")).collect();
    p.write("uzun.txt", &long);
    p.commit("uzun dosya");
    p.write("uzun.txt", &long.replace("satır 9\n", "dokuz\n"));
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.write("yeni.js", "let x = 1;\n");
    let mut a = p.app();
    open(&mut a);
    let has = |a: &App, own: Call| {
        let own = format!("{own:?}");
        deeds(a).iter().filter(|c| format!("{c:?}") == own).count()
    };
    send(&mut a, Call::Open("a.txt".into()));
    assert!(sees(&a, "iki buçuk") && !sees(&a, "Mesaja ekle"));
    assert_eq!([has(&a, Call::Quote(0)), has(&a, Call::Undo(0))], [1, 1]);
    // What Git does not know yet cannot be taken back in parts.
    send(&mut a, Call::Open("yeni.js".into()));
    assert!(sees(&a, "let x = 1;") && !sees(&a, "Mesaja ekle"));
    assert_eq!([has(&a, Call::Quote(0)), has(&a, Call::Undo(0))], [1, 0]);
    // This one says how many lines come before it, and has them there.
    send(&mut a, Call::Open("uzun.txt".into()));
    assert!(sees(&a, "5 satır göster") && sees(&a, "Mesaja ekle"));
    assert_eq!([has(&a, Call::Quote(0)), has(&a, Call::Undo(0))], [1, 1]);
}

#[test]
fn the_list_comes_back_at_the_same_place() {
    let p = Project::new();
    let many: String = (0..40).map(|_| "dbg!(x)\n").collect();
    p.write("a.rs", &many);
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Check);
    send(&mut a, Call::Find("a.rs".into(), 31));
    let dir = a.folder().unwrap();
    let repo = a.repos.get_mut(&dir).unwrap();
    // Two others stay in view above it.
    assert_eq!(repo.returns(), Some(28. * 50.));
    assert_eq!((repo.returns(), &repo.side), (None, &Side::Check));
}

#[test]
fn a_finding_of_a_file_that_is_as_before_opens_nothing() {
    let p = messy();
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Check);
    p.write("a.txt", "bir\niki\nüç\n");
    send(&mut a, Call::Look);
    click(&mut a, "a.txt:2");
    assert!(sees(&a, "a.txt artık son commit ile aynı."));
    assert_eq!((trail(&a), &repo(&a).side), (None, &Side::Check));
}
