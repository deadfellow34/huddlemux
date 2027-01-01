//! The same page about a project on another computer.
use super::*;
use huddlemux_core::git::status::Kind;

/// The page of a project on another computer. A folder of this one stands in
/// for it.
pub(super) fn far(p: &Project) -> App {
    from(p, false)
}
/// `old` is an Ortak over there that tells only names.
pub(super) fn from(p: &Project, old: bool) -> App {
    let mut a = p.app();
    a.far_from("Ofis", p.dir.clone(), old);
    open(&mut a);
    a
}
fn page(a: &App) -> &Repo {
    &a.current().far
}
fn working(a: &App) -> bool {
    a.current().ssh.as_ref().unwrap().working
}

#[test]
fn another_computer_tells_what_changed_there() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.write("alt/b.txt", "hazır\n");
    p.git(&["add", "alt/b.txt"]);
    p.write("yeni.js", "let x = 1;\ndebugger;\n");
    p.git(&["commit", "-q", "--allow-empty", "-m", "iki"]);
    p.write("alt/b.txt", "başka\n");
    p.git(&["add", "alt/b.txt"]);
    let mut a = far(&p);
    assert!(a.repos.is_empty(), "nothing here was looked at");
    let list: Vec<_> = page(&a).changes().iter().collect();
    let kinds: Vec<_> = list.iter().map(|c| (&*c.path, c.kind)).collect();
    let all = [
        ("a.txt", Kind::Modified),
        ("alt/b.txt", Kind::Modified),
        ("yeni.js", Kind::Untracked),
    ];
    assert_eq!(kinds, all);
    // The same page: a branch, how it stands, and all that is new.
    assert_eq!(page(&a).side, Side::All);
    for words in [
        "main",
        "Ofis",
        "1 commit gönderilmedi.",
        "iki buçuk",
        "başka",
        "debugger;",
        "3 dosya seçili",
    ] {
        assert!(sees(&a, words), "{words}")
    }
    assert!(sees(&a, "Önce bir mesaj yaz"));

    // Nobody has to be asked for the lines that came along.
    let _ = a.update(Call::Open("alt/b.txt".into()).into());
    assert!(!working(&a) && sees(&a, "başka") && !sees(&a, "iki buçuk"));
    let _ = a.update(Call::Next(true).into());
    assert!(!working(&a) && sees(&a, "debugger;"));
    let _ = a.update(Call::Quote(0).into());
    let draft = a.current().draft.text();
    assert!(draft.starts_with("`yeni.js:1`\n```diff\n"), "{draft}");

    send(&mut a, Msg::Work("/git --staged".into()));
    assert_eq!(a.current().git.scope, "--staged");
    assert!(sees(&a, "Hazırlananlar"));
    // A failure stays on the page, above what was there, until it was read.
    send(&mut a, Msg::Work("/git --hepsi".into()));
    assert!(!a.current().git_error.is_empty() && a.page == Page::Git);
    assert!(sees(&a, &a.current().git_error) && sees(&a, "3 dosya seçili"));
    let _ = a.update(Call::Dismiss.into());
    assert!(sees(&a, "1 commit gönderilmedi."));
}

#[test]
fn a_narrow_page_of_another_computer_goes_from_the_list_to_a_file_and_back() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.write("alt/b.txt", "başka\n");
    let mut a = p.app();
    let _ = a.update(Msg::Size(Size::new(700., 600.)));
    a.far("Ofis", p.dir.clone());
    open(&mut a);
    assert!(sees(&a, "b.txt") && !sees(&a, "iki buçuk"));
    click(&mut a, "a.txt");
    assert!(sees(&a, "iki buçuk") && !sees(&a, "b.txt"));
    let _ = a.update(Msg::Escape);
    assert!(a.page == Page::Git && sees(&a, "b.txt"));
    // A review covers the list as well.
    send(&mut a, Call::Check);
    assert!(sees(&a, "Yerel denetim") && !sees(&a, "2 dosya seçili"));
    let _ = a.update(Msg::Escape);
    assert!(a.page == Page::Git && sees(&a, "2 dosya seçili"));
    let _ = a.update(Msg::Escape);
    assert!(a.page == Page::Chat);
}

#[test]
fn the_history_of_another_computer_opens_its_commits() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.commit("Yazıyı düzelt\n\nAyrıntısı burada.");
    let mut a = far(&p);
    // Without a change the last commit is on the page.
    assert!(page(&a).changes().is_empty());
    assert!(matches!(page(&a).side, Side::Commit(_)));
    send(&mut a, Call::Pane(Pane::Past));
    assert_eq!(page(&a).past.len(), 2);
    assert!(page(&a).past[0].unsent && !page(&a).past[1].unsent);
    for words in ["Yazıyı düzelt", "Ayrıntısı burada.", "iki buçuk", "ilk"] {
        assert!(sees(&a, words), "{words}")
    }
    send(&mut a, Call::Next(true));
    assert!(!sees(&a, "iki buçuk") && sees(&a, "b.txt"));
    // A turn there may have made another one.
    p.write("a.txt", "dört\n");
    p.commit("Dördü ekle");
    send(&mut a, Call::Look);
    assert_eq!(page(&a).past.len(), 3);
    send(&mut a, Call::Pane(Pane::Changes));
    for words in [
        "Commit edilecek değişiklik yok.",
        "Son commit’ler",
        "Son commit",
        "Dördü ekle",
    ] {
        assert!(sees(&a, words), "{words}");
    }
}

#[test]
fn an_older_ortak_over_there_is_no_obstacle() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.write("yeni.js", "debugger;\n");
    let mut a = from(&p, true);
    assert!(page(&a).bare && sees(&a, "Gönderilecek commit yok."));
    // What it does not say can be told from the lines that it sends.
    assert!(sees(&a, "1 dosya değişti, 1 yeni") && sees(&a, "iki buçuk"));
    assert_eq!(page(&a).side, Side::File("a.txt".into()));
    send(&mut a, Call::Open("yeni.js".into()));
    assert!(sees(&a, "Yeni dosya, içeriği gelmedi.") && !sees(&a, "Bu commit"));
    send(&mut a, Call::Look);
    assert_eq!(page(&a).change("yeni.js").unwrap().kind, Kind::Untracked);
    // Its commits are only words.
    send(&mut a, Call::Pane(Pane::Past));
    assert_eq!(page(&a).side, Side::Report(a.current().id));
    assert!(sees(&a, "Git çıktısı"));
    assert!(sees(&a, "Commit’lerin içini görmek için"));
    send(&mut a, Call::Pane(Pane::Changes));
    assert!(sees(&a, "iki buçuk") && a.current().git_error.is_empty());
}

#[test]
fn too_many_lines_there_do_not_hide_the_files() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    // Longer than an older Ortak there can send at once.
    p.write("alt/b.txt", &"satır\n".repeat(500_000));
    p.write("rapor.pdf", "%PDF-1.4\n");
    let mut a = from(&p, true);
    assert_eq!(a.current().git_error, "");
    assert!(sees(&a, "rapor.pdf") && page(&a).all.is_none());
    assert_eq!(page(&a).side, Side::File("a.txt".into()));
    assert!(sees(&a, "iki buçuk"));
    send(&mut a, Call::All);
    assert!(sees(&a, "Farkların hepsi birden gelmedi."));
    // A file that cannot be sent says why at its place.
    send(&mut a, Call::Open("alt/b.txt".into()));
    assert!(sees(&a, "2 MiB sınırını") && !sees(&a, "Okunuyor…"));
    // A newer one names it and sends the rest.
    let a = far(&p);
    assert!(page(&a).side == Side::All && sees(&a, "iki buçuk"));
    assert!(sees(&a, "Fark çok uzun, burada gösterilmiyor."));
}

#[test]
fn the_page_looks_again_when_a_turn_there_has_ended() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = far(&p);
    p.write("a.txt", "dört\n");
    let task = a.far_ends();
    assert!(!a.current().busy);
    let own = |msg: &Msg| matches!(msg, Msg::Worked(..) | Msg::Ssh(_));
    run(&mut a, task, own);
    assert!(sees(&a, "dört") && !sees(&a, "iki buçuk"));
}

#[test]
fn a_look_after_a_turn_there_disturbs_nobody() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = far(&p);
    let own = |msg: &Msg| matches!(msg, Msg::Worked(..) | Msg::Ssh(_));
    // Lines for a second opinion are being chosen.
    send(&mut a, Msg::Work("/review codex --select --all".into()));
    let _ = a.update(crate::along::Act::Pick(0..1).into());
    let _ = a.update(crate::along::typed("Neden?"));
    p.write("b.js", "let b;\n");
    let task = a.far_ends();
    run(&mut a, task, own);
    assert!(sees(&a, "Codex için satır seç"));
    let chosen = a.current().git.selection.as_ref().unwrap();
    assert_eq!(chosen.notes.values().collect::<Vec<_>>(), ["Neden?"]);
    assert!(sees(&a, "b.js"), "the list is renewed all the same");
    // The answer is read in the chat meanwhile.
    let task = a.far_ends();
    let _ = a.update(Msg::Page(Page::Chat));
    run(&mut a, task, own);
    assert!(a.page == Page::Chat && !working(&a));
    // So it is when the look fails.
    let task = a.far_ends();
    let _ = a.update(Msg::Page(Page::Chat));
    std::fs::rename(p.dir.join(".git"), p.dir.join("git")).unwrap();
    run(&mut a, task, own);
    std::fs::rename(p.dir.join("git"), p.dir.join(".git")).unwrap();
    assert!(a.page == Page::Chat && !working(&a));
    // What is typed there opens the page.
    send(&mut a, Msg::Work("/git --all".into()));
    assert!(a.page == Page::Git && sees(&a, "b.js"));
}

#[test]
fn a_waiting_message_goes_out_after_the_look() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = far(&p);
    let queue = &mut a.tab().followups.queue;
    queue.add("Testleri de çalıştır".into(), 0).unwrap();
    let _ = a.far_ends();
    a.tab().followups.ready = true;
    let sent = |a: &App| a.current().docs.iter().any(|d| d.user);
    let _ = a.update(Msg::Minute);
    assert!(working(&a) && !sent(&a));
    assert!(!a.current().followups.queue.paused);
    a.tab().ssh.as_mut().unwrap().working = false;
    let _ = a.update(Msg::Minute);
    assert!(sent(&a) && a.current().followups.queue.rows().is_empty());
}

#[test]
fn what_is_left_to_do_there_is_handed_to_the_assistant() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    let mut a = far(&p);
    // A newer host does it itself, after a press on the page.
    assert!(!sees(&a, "bırak"));
    super::there::knows_less(&mut a);
    click(&mut a, "Claude’a bırak");
    assert!(a.page == Page::Chat);
    let draft = |a: &App| a.current().draft.text().trim().to_owned();
    assert_eq!(draft(&a), "Değişiklikleri commit et ve gönder.");
    a.tab().draft = Content::new();
    p.commit("iki");
    open(&mut a);
    send(&mut a, Call::Hand);
    assert_eq!(draft(&a), "Commit’leri gönder.");
    // Nothing is left, and nobody is asked.
    p.git(&["push", "-q"]);
    open(&mut a);
    assert!(sees(&a, "Gönderilecek commit yok.") && !sees(&a, "bırak"));
    // Without the right to write there is nobody to ask either.
    p.write("a.txt", "yine değişti\n");
    send(&mut a, Call::Look);
    assert!(sees(&a, "Claude’a bırak"));
    a.ssh.links.values_mut().for_each(|l| l.write = false);
    assert!(!sees(&a, "Claude’a bırak"));
}

#[test]
fn a_project_there_without_a_repository_says_so() {
    let p = Project::bare();
    let mut a = far(&p);
    assert!(page(&a).status.is_none());
    assert!(sees(&a, &a.current().git_error) && sees(&a, "Yeniden dene"));
    p.git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
    click(&mut a, "Yeniden dene");
    assert!(
        sees(&a, "Bu dalda henüz commit yok."),
        "{}",
        a.current().git_error
    );
}

#[test]
fn a_cached_selection_supersedes_both_pending_and_queued_diffs() {
    let p = Project::new();
    p.write("a.txt", "first\n");
    p.write("b.js", "second\n");
    p.write("c.js", "third\n");
    let mut a = far(&p);
    for all in [false, true] {
        let first = a.update(Msg::Work("/diff -- a.txt".into()));
        assert!(working(&a));
        let _ = a.update(Msg::Work("/diff --all c.js".into()));
        let selected = if all {
            Call::All
        } else {
            Call::Open("b.js".into())
        };
        let _ = a.update(selected.into());
        let expected = if all {
            Side::All
        } else {
            Side::File("b.js".into())
        };
        assert_eq!(page(&a).side, expected);
        run(&mut a, first, |m| {
            matches!(m, Msg::Worked(..) | Msg::Ssh(_))
        });
        assert_eq!(page(&a).side, expected);
        assert!(sees(&a, "second") && !working(&a));
    }
}

#[test]
fn a_manual_diff_replaces_the_lines_in_both_views() {
    let p = Project::new();
    p.write("a.txt", "Alpha\n");
    p.write("b.js", "Other\n");
    let mut a = far(&p);
    assert!(sees(&a, "Alpha"));
    for all_first in [true, false] {
        let (old, new) = if all_first {
            ("Alpha", "Bravo")
        } else {
            ("Bravo", "Delta")
        };
        p.write("a.txt", &format!("{new}\n"));
        send(&mut a, Msg::Work("/diff --all a.txt".into()));
        assert!(sees(&a, new));
        for all in [all_first, !all_first] {
            let pick = if all {
                Call::All
            } else {
                Call::Open("a.txt".into())
            };
            send(&mut a, pick);
            assert!(sees(&a, new) && !sees(&a, old));
            assert_eq!(sees(&a, "Other"), all);
        }
    }
}

#[test]
fn the_file_that_was_pressed_last_is_shown() {
    let p = Project::new();
    for (name, text) in [
        ("a.txt", "bir\niki buçuk\nüç\n"),
        ("b.js", "let b;\n"),
        ("c.js", "let c;\n"),
    ] {
        p.write(name, text)
    }
    let mut a = far(&p);
    let own = |msg: &Msg| matches!(msg, Msg::Worked(..) | Msg::Ssh(_));
    // Two more are pressed before the first answer is here.
    let first = a.update(Msg::Work("/diff -- a.txt".into()));
    for line in ["/diff --all b.js", "/diff --all c.js"] {
        let _ = a.update(Msg::Work(line.into()));
    }
    assert_eq!(
        (a.current().error.as_str(), a.current().git_error.as_str()),
        ("", "")
    );
    run(&mut a, first, own);
    assert!(sees(&a, "let c;") && !sees(&a, "let b;"));
    // What changes a file is not kept for later.
    let first = a.update(Msg::Work("/diff -- a.txt".into()));
    let _ = a.update(Msg::Work("/undo a.txt".into()));
    assert!(sees(&a, "Önceki istek sürüyor. Bitince yeniden dene."));
    run(&mut a, first, own);
    assert!(a.current().approval.is_none() && sees(&a, "iki buçuk"));
    // A check reads only as well.
    let first = a.update(Call::Look.into());
    let _ = a.update(Call::Check.into());
    run(&mut a, first, own);
    assert!(sees(&a, "Yerel denetim") && a.current().git_error.is_empty());
    // Nothing is asked for behind a question.
    let first = a.update(Msg::Work("/undo a.txt".into()));
    let _ = a.update(Msg::Work("/diff --all b.js".into()));
    run(&mut a, first, own);
    assert!(a.current().approval.is_some() && a.current().git_error.is_empty());
    let _ = a.update(Msg::Work("/diff --all b.js".into()));
    assert_eq!(a.current().git_error, "Önce bekleyen isteği yanıtla.");
}

#[test]
fn a_review_on_another_computer_leads_to_its_lines() {
    let p = Project::new();
    p.write("a.txt", "bir\niki\nüç\ndebugger;\n");
    let mut a = far(&p);
    // What is staged is an answer of its own.
    p.git(&["add", "-A"]);
    send(&mut a, Msg::Work("/review --staged".into()));
    assert!(sees(&a, "Eklenen satırlarda 1 sorun bulundu.") && sees(&a, "a.txt:4"));
    let told = Window::new().clicked(&a, "a.txt:4");
    let scope = |msg: &Msg| match msg {
        Msg::Jump(scope, ..) => scope.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(scope(&told[0]), "--staged");
    click(&mut a, "a.txt:4");
    assert_eq!(a.current().git_error, "");
    assert_eq!(page(&a).side, Side::File("a.txt".into()));
    assert_eq!(page(&a).target, Some(4));
    assert!(sees(&a, "debugger;"));
    // Lines for a second opinion, and how many files cannot give any.
    p.write("yeni.txt", "bir\n");
    p.git(&["add", "yeni.txt"]);
    send(&mut a, Msg::Work("/review codex --select --all".into()));
    assert!(sees(&a, "Codex için satır seç") && sees(&a, "1 dosya listede yok"));
}

#[test]
fn a_block_on_another_computer_is_taken_back_after_a_yes() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = far(&p);
    send(&mut a, Msg::Work("/diff -- a.txt".into()));
    send(&mut a, Msg::Work("/undo -h 1 a.txt".into()));
    let t = a.current();
    let (id, key) = (t.id, t.approval.as_ref().expect("a question").0);
    assert_eq!(p.read("a.txt"), "bir\niki buçuk\nüç\n");
    send(&mut a, Msg::Decide(id, key, true));
    assert_eq!(p.read("a.txt"), "bir\niki\nüç\n");
    assert!(sees(&a, "Commit edilecek değişiklik yok."));
    assert!(!sees(&a, "iki buçuk"), "the old answer has gone");
}

#[test]
fn changes_are_read_without_the_right_to_write() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = p.app();
    a.far("Ofis", p.dir.clone());
    a.ssh.links.values_mut().for_each(|l| l.write = false);
    // An older host needs it, and the page offers it.
    open(&mut a);
    assert!(page(&a).status.is_none());
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features
        .push(huddlemux_core::remote::bridge::work::LOOKS.into());
    send(&mut a, Call::Look);
    assert!(page(&a).status.is_some(), "{}", a.current().error);
    // Nothing else goes there.
    let _ = a.ssh_command("/git commit".into());
    assert!(a.current().error.contains("yazmayı aç"));
}

#[test]
fn an_older_ortak_there_is_named_when_a_commit_cannot_open() {
    let p = Project::new();
    let mut a = far(&p);
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features
        .retain(|f| f != huddlemux_core::remote::bridge::work::COMMITS);
    send(&mut a, Call::Pane(Pane::Past));
    assert!(sees(&a, "commit’lerin içini gösteremiyor") && sees(&a, "güncelle"));
    // The list itself is there as before.
    assert!(!page(&a).past.is_empty() && !a.current().ssh.as_ref().unwrap().working);
}
