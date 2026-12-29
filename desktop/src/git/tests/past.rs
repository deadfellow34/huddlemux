//! The history and the search among it, here and on another computer.
use super::*;

fn many(p: &Project) {
    for (name, words) in [
        ("sepet.txt", "Sepeti ekle"),
        ("kargo.txt", "Kargo ücretini hesapla"),
        (
            "kargo.txt",
            "Uzun bir başlık, çünkü neyin neden değiştiğini anlatıyor ve bir satıra hiçbir zaman sığmıyor",
        ),
    ] {
        p.write(name, words);
        p.commit(words)
    }
}
fn list(a: &App) -> Vec<&str> {
    let repo = a.shown_repo().unwrap();
    repo.past.iter().map(|e| e.subject.as_str()).collect()
}
fn seek(a: &mut App, words: &str) {
    send(a, Call::Seek(Seek::Words(words.into())));
    send(a, Call::Seek(Seek::Go))
}
fn both() -> Vec<(Project, App)> {
    let make = |far: bool| {
        let p = Project::new();
        many(&p);
        let a = match far {
            true => super::far::far(&p),
            false => {
                let mut a = p.app();
                open(&mut a);
                a
            }
        };
        (p, a)
    };
    vec![make(false), make(true)]
}

#[test]
fn one_field_finds_words_people_files_and_ids() {
    for (p, mut a) in both() {
        send(&mut a, Call::Pane(Pane::Past));
        assert_eq!(list(&a).len(), 4);
        seek(&mut a, "sepet");
        assert_eq!(list(&a), ["Sepeti ekle"]);
        assert!(sees(&a, "Sepeti ekle"));
        seek(&mut a, "kargo.txt");
        assert_eq!(list(&a).len(), 2);
        let id = p.git(&["rev-parse", "HEAD~2"]);
        seek(&mut a, &id[..9]);
        assert_eq!(list(&a), ["Sepeti ekle"]);
        seek(&mut a, "böyle bir şey yok");
        assert!(list(&a).is_empty() && sees(&a, "Commit bulunamadı."));
        send(&mut a, Call::Seek(Seek::Clear));
        assert_eq!(list(&a).len(), 4);
    }
}

#[test]
fn an_empty_list_says_whether_it_is_read_failed_or_empty() {
    for (p, mut a) in both() {
        let task = a.update(Call::Pane(Pane::Past).into());
        a.shown_mut().unwrap().past.clear();
        assert!(sees(&a, "Okunuyor…") && !sees(&a, "Commit bulunamadı."));
        drop(task);
        let (git, away) = (p.dir.join(".git"), p.dir.join("git"));
        fs::rename(&git, &away).unwrap();
        send(&mut a, Call::Seek(Seek::Go));
        assert!(sees(&a, "Yeniden dene") && !sees(&a, "Commit bulunamadı."));
        fs::rename(&away, &git).unwrap();
        send(&mut a, Call::Seek(Seek::Go));
        assert_eq!(list(&a).len(), 4);
    }
}

#[test]
fn a_clean_tree_shows_the_latest_commits_and_opens_the_last() {
    for (p, mut a) in both() {
        let _ = a.update(Msg::Size(Size::new(1200., 800.)));
        assert!(sees(&a, "Commit edilecek değişiklik yok.") && sees(&a, "Son commit’ler"));
        assert!(sees(&a, "Sepeti ekle") && sees(&a, "Son commit"));
        // The whole subject stands above its author.
        let texts = Window::of(Size::new(1200., 800.)).texts(&a);
        let whole = texts
            .iter()
            .filter(|t| t.ends_with("hiçbir zaman sığmıyor"));
        assert!(whole.count() >= 2, "{texts:?}");
        // Another one stays open while nothing new comes.
        send(&mut a, Call::Next(true));
        let open = a.shown_repo().unwrap().side.clone();
        assert_eq!(open, Side::Commit(p.git(&["rev-parse", "HEAD~1"])));
        send(&mut a, Call::Look);
        assert_eq!(a.shown_repo().unwrap().side, open);
        p.write("a.txt", "yeni\n");
        p.commit("En yenisi");
        send(&mut a, Call::Look);
        assert_eq!(
            a.shown_repo().unwrap().side,
            Side::Commit(p.git(&["rev-parse", "HEAD"]))
        );
        assert_eq!(list(&a)[0], "En yenisi");
    }
}

#[test]
fn a_search_does_not_follow_into_the_list_of_a_clean_tree() {
    let p = Project::new();
    many(&p);
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Pane(Pane::Past));
    seek(&mut a, "sepet");
    send(&mut a, Call::Pane(Pane::Changes));
    assert_eq!(list(&a).len(), 4);
    assert!(sees(&a, "Son commit’ler"));
}

#[test]
fn a_push_takes_the_marks_away() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    p.commit("bir iş");
    let mut a = p.app();
    open(&mut a);
    assert!(a.shown_repo().unwrap().past[0].unsent);
    send(&mut a, Call::Send);
    send(&mut a, Call::Answer(true));
    assert!(!a.shown_repo().unwrap().past[0].unsent);
}
