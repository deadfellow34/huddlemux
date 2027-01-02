//! A project that is in no repository itself, with some in the folders below it.
use super::{far::far, mine::told_at, *};
use crate::palette::{Level, Move};
use huddlemux_core::remote::bridge::work::NESTED;

/// A repository with one commit and an open change at each of these places.
fn below(places: &[&str]) -> Project {
    let p = Project::bare();
    p.write("not.txt", "bir\n");
    for place in places {
        add(&p, place)
    }
    p
}
fn add(p: &Project, place: &str) {
    fs::create_dir_all(p.dir.join(place)).unwrap();
    let git = |args: &[&str]| p.git(&[&["-C", place], args].concat());
    git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
    for (key, value) in [
        ("user.name", "Deneme"),
        ("user.email", "deneme@example.invalid"),
        ("commit.gpgSign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&["config", key, value]);
    }
    p.write(&format!("{place}/a.txt"), "bir\n");
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", &format!("{place} başladı")]);
    p.write(
        &format!("{place}/a.txt"),
        &format!("{place} içinde değişti\n"),
    );
}
fn choose(a: &mut App, name: &str) {
    send(a, Call::Into(name.into()))
}

#[test]
fn the_repositories_below_a_project_are_offered_and_the_choice_stays() {
    let p = below(&["Işık", "bilgi/yan"]);
    let mut a = p.app();
    open(&mut a);
    for words in [
        "Alt klasörlerde 2 Git deposu var.",
        "Işık",
        "main dalı, bilgi içinde",
        "Bu klasörde yeni depo başlat",
    ] {
        assert!(sees(&a, words), "{words}")
    }
    // Git ran in none of them.
    assert_eq!(a.repos.len(), 1);
    assert!(!p.dir.join(".git").exists());
    click(&mut a, "yan");
    assert_eq!(paths(&a), ["a.txt"]);
    assert!(sees(&a, "bilgi/yan içinde değişti") && sees(&a, "main"));
    assert_eq!(a.prefs.nested.len(), 1);
    // What is said about a file is said from the project on.
    send(&mut a, Call::Quote(0));
    let draft = a.current().draft.text();
    assert!(draft.starts_with("`bilgi/yan/a.txt"), "{draft}");
    // A commit is made there.
    open(&mut a);
    say(&mut a, "Düzelt");
    send(&mut a, Call::Save);
    assert_eq!(
        p.git(&["-C", "bilgi/yan", "log", "-1", "--format=%s"]),
        "Düzelt"
    );
    assert!(paths(&a).is_empty() && sees(&a, "Düzelt"));

    // The next chat of the project goes there by itself, also after a new start.
    let kept = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(kept.nested, a.prefs.nested);
    let mut b = p.app();
    b.prefs.nested = kept.nested;
    open(&mut b);
    assert!(sees(&b, "Düzelt") && b.current().nested() == Some("bilgi/yan"));
}

#[test]
fn a_chat_shows_the_repository_that_it_has_worked_in() {
    let p = below(&["ana", "yan"]);
    let mut a = p.app();
    a.prefs.nested = vec![(p.dir.to_string_lossy().into(), "ana".into())];
    let commit = "cd yan && git add -A && git commit -m 'feat: sohbetin yaptığı değişiklik'";
    p.git(&[
        "-C",
        "yan",
        "commit",
        "-qam",
        "feat: sohbetin yaptığı değişiklik",
    ]);
    let at = p.git(&["-C", "yan", "log", "-1", "--format=%cI"]);
    told_at(&mut a, &p, "sohbet-1", &at, &[commit]);
    open(&mut a);
    assert_eq!(a.current().nested(), Some("yan"));
    assert_eq!(a.own_count(repo(&a)), 1);
    send(&mut a, Call::Pane(Pane::Chat));
    assert!(sees(&a, "1 commit") && sees(&a, "feat: sohbetin yaptığı değişiklik"));
    // The file of another repository leads there.
    let file = p.dir.join("ana/a.txt").to_string_lossy().into_owned();
    let task = a.show_changed(file);
    let own = |msg: &Msg| matches!(msg, Msg::Repo(_));
    run(&mut a, task, own);
    assert_eq!(a.current().nested(), Some("ana"));
    assert_eq!(repo(&a).side, Side::File("a.txt".into()));
}

#[test]
fn typed_commands_are_about_the_repository_on_the_page() {
    let p = below(&["ana"]);
    let mut a = p.app();
    open(&mut a);
    assert!(sees(&a, "Bir alt klasörde Git deposu var."));
    choose(&mut a, "ana");
    send(&mut a, Msg::Work("/diff".into()));
    assert!(a.current().git.patch.contains("+ana içinde değişti"));
    send(&mut a, Call::Check);
    assert!(sees(&a, "Yerel denetim"));
    // The way back is asked for and done there.
    send(&mut a, Call::Open("a.txt".into()));
    send(&mut a, Call::Undo(0));
    let key = a.current().approval.as_ref().unwrap().0;
    let id = a.current().id;
    send(&mut a, Msg::Decide(id, key, true));
    assert_eq!(p.read("ana/a.txt"), "bir\n");
}

#[test]
fn another_repository_is_chosen_from_the_list() {
    let p = below(&["ana", "yan"]);
    let mut a = p.app();
    open(&mut a);
    choose(&mut a, "ana");
    send(&mut a, Call::Repos);
    assert_eq!(a.palette.level, Level::Nested);
    let titles = |a: &App| -> Vec<_> { a.palette.items.iter().map(|i| i.title.clone()).collect() };
    assert_eq!(titles(&a).len(), 2);
    // One that came since is found when the list opens.
    add(&p, "yeni");
    let _ = a.update(Msg::Popup(None));
    send(&mut a, Call::Repos);
    assert_eq!(titles(&a).len(), 3);
    assert_eq!(
        a.current().nested(),
        Some("ana"),
        "nothing else has changed"
    );
    send(&mut a, Move::Typed("yan".into()));
    send(&mut a, Move::Enter);
    assert!(!a.palette_open() && a.current().nested() == Some("yan"));
    assert!(sees(&a, "yan içinde değişti"));
    // A name that nobody has told is no place to go to.
    choose(&mut a, "../başka");
    assert_eq!(a.current().nested(), Some("yan"));
}

#[test]
fn one_that_is_gone_gives_way_to_the_others() {
    let p = below(&["ana", "yan"]);
    let mut a = p.app();
    open(&mut a);
    choose(&mut a, "ana");
    crate::testing::remove_fixture(&p.dir.join("ana")).unwrap();
    send(&mut a, Call::Look);
    assert!(sees(&a, "Bir alt klasörde Git deposu var.") && sees(&a, "yan"));
    assert_eq!(a.current().nested(), None);
    // The folder itself can still become one.
    click(&mut a, "Bu klasörde yeni depo başlat");
    assert!(p.dir.join(".git").exists());
    assert!(paths(&a).contains(&"not.txt"));
    assert_eq!(a.no_branches(), None);
    // The page can go to one below it and back again.
    send(&mut a, Call::Repos);
    assert!(sees(&a, "Projenin kendi klasörü"));
    choose(&mut a, "yan");
    assert_eq!(paths(&a), ["a.txt"]);
    choose(&mut a, "");
    assert!(a.current().nested().is_none() && paths(&a).contains(&"not.txt"));
    assert!(a.prefs.nested.is_empty());
}

#[test]
fn a_chat_in_another_project_has_nothing_to_do_with_it() {
    let p = below(&["ana"]);
    let other = Project::new();
    let mut a = p.app();
    open(&mut a);
    choose(&mut a, "ana");
    a.tab().chat.cwd = other.dir.clone();
    assert_eq!(a.current().nested(), None);
    open(&mut a);
    assert!(sees(&a, "ilk") && repo(&a).outer.is_empty());
}

#[test]
fn another_computer_tells_of_the_repositories_below_as_well() {
    let p = below(&["ana", "bilgi/yan"]);
    let mut a = far(&p);
    assert!(
        sees(&a, "Alt klasörlerde 2 Git deposu var."),
        "{}",
        a.current().git_error
    );
    assert!(!sees(&a, "yeni depo başlat"), "that is done there");
    click(&mut a, "yan");
    let page = |a: &App| a.current().far.changes().len();
    assert!(page(&a) == 1 && sees(&a, "bilgi/yan içinde değişti"));
    assert!(a.repos.is_empty(), "nothing here was looked at");
    send(&mut a, Call::Pane(Pane::Past));
    assert!(sees(&a, "bilgi/yan başladı"));
    let file = a.current().far.inside("a.txt");
    assert_eq!(file.as_deref(), Some("bilgi/yan/a.txt"));
    // Another one: nothing of the first is left on the page.
    send(&mut a, Call::Repos);
    send(&mut a, Move::Typed("ana".into()));
    send(&mut a, Move::Enter);
    assert!(sees(&a, "ana içinde değişti") && !sees(&a, "bilgi/yan"));
    // It goes away there.
    crate::testing::remove_fixture(&p.dir.join("ana")).unwrap();
    send(&mut a, Call::Look);
    assert!(sees(&a, "Bir alt klasörde Git deposu var."));

    // An Ortak there that cannot tell says what it always said.
    let mut a = p.app();
    a.far("Ofis", p.dir.clone());
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.retain(|f| f != NESTED);
    open(&mut a);
    assert!(sees(&a, "Bu klasörde Git deposu yok."));
    assert!(sees(&a, "alt klasörlerdeki depoları gösteremiyor"));
}

fn own(msg: &Msg) -> bool {
    matches!(msg, Msg::Repo(_) | Msg::Worked(..) | Msg::Ssh(_))
}
fn decide(a: &mut App) {
    let key = a.current().approval.as_ref().unwrap().0;
    let id = a.current().id;
    send(a, Msg::Decide(id, key, true));
}

#[test]
fn an_answer_stays_with_the_repository_that_it_is_about() {
    let p = below(&["ana", "yan"]);
    let mut a = p.app();
    open(&mut a);
    choose(&mut a, "ana");
    let report = Side::Report(a.current().id);
    send(&mut a, Msg::Work("/diff a.txt".into()));
    assert!(repo(&a).side == report && sees(&a, "ana içinde değişti"));
    // The assistant looks from the project.
    send(&mut a, Call::Quote(0));
    let draft = a.current().draft.text();
    assert!(draft.starts_with("`ana/a.txt"), "{draft}");
    open(&mut a);
    choose(&mut a, "yan");
    send(&mut a, Msg::Work("/diff a.txt".into()));
    assert!(repo(&a).side == report && sees(&a, "yan içinde değişti"));
    // The chat has one answer, and it is not about this one.
    choose(&mut a, "ana");
    assert!(repo(&a).side != report && !sees(&a, "yan içinde değişti"));

    // It comes when the page is already about another one.
    let task = a.update(Msg::Work("/diff a.txt".into()));
    choose(&mut a, "yan");
    run(&mut a, task, own);
    assert!(repo(&a).side != report && !sees(&a, "ana içinde değişti"));

    // So does a question: what it does happens where it was asked for.
    choose(&mut a, "ana");
    send(&mut a, Call::Open("a.txt".into()));
    let task = a.update(Call::Undo(0).into());
    choose(&mut a, "yan");
    run(&mut a, task, own);
    a.page = crate::app::Page::Chat;
    let place = crate::platform::tilde(&p.dir.join("ana"));
    assert!(sees(&a, &place), "the card names the repository: {place}");
    decide(&mut a);
    assert_eq!(p.read("ana/a.txt"), "bir\n");
    assert_eq!(p.read("yan/a.txt"), "yan içinde değişti\n");
    open(&mut a);
    assert!(a.current().nested() == Some("yan") && repo(&a).last.is_none());
    // The toast leads back to it.
    let there = Call::GoIn(
        p.dir.join("ana"),
        Box::new(Msg::Page(crate::app::Page::Git)),
    );
    send(&mut a, there);
    assert_eq!(a.current().nested(), Some("ana"));
    assert!(repo(&a).last.is_some());
}

#[test]
fn a_command_without_a_repository_leaves_the_list_there() {
    let p = below(&["ana", "yan"]);
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Msg::Work("/diff".into()));
    assert!(sees(&a, "Alt klasörlerde 2 Git deposu var."));
    click(&mut a, "yan");
    assert_eq!(paths(&a), ["a.txt"]);
}

#[test]
fn a_review_shows_what_it_found_in_the_repository() {
    use crate::along::Act;
    let p = below(&["ana", "yan"]);
    let mut a = p.app();
    open(&mut a);
    choose(&mut a, "ana");
    send(&mut a, Call::Open("a.txt".into()));
    a.review_came(&p.dir.join("ana"), 1, &["`a.txt:1` · Bu satır yanlış."]);
    let task = a.read_finds();
    run(&mut a, task, |msg| matches!(msg, Msg::Along(_)));
    assert!(sees(&a, "1 bulgu") && sees(&a, "Bu satır yanlış."));
    // It is not about the file with the same name beside it.
    choose(&mut a, "yan");
    send(&mut a, Call::Open("a.txt".into()));
    assert!(!sees(&a, "1 bulgu") && !sees(&a, "Bu satır yanlış."));
    choose(&mut a, "ana");
    let key = a.finds()[0].key;
    let _ = a.update(Act::Find(key, true).into());
    let taken: Vec<_> = a.current().along.written().collect();
    assert_eq!(taken[0].path, "ana/a.txt");
}

#[test]
fn there_a_question_about_one_does_not_hold_up_another() {
    let p = below(&["ana", "yan"]);
    let mut a = far(&p);
    click(&mut a, "ana");
    send(&mut a, Call::Open("a.txt".into()));
    let ask = a.update(Call::Undo(0).into());
    let look = a.update(Call::Into("yan".into()).into());
    run(&mut a, ask, own);
    run(&mut a, look, own);
    assert_eq!(a.current().about, Some("ana".into()));
    decide(&mut a);
    assert_eq!(p.read("ana/a.txt"), "bir\n");
    assert!(sees(&a, "yan içinde değişti"), "{}", a.current().git_error);
    // The assistant starts in the project, so it is told where to go.
    send(&mut a, Call::Hand);
    let draft = a.current().draft.text();
    assert!(
        draft.starts_with("`yan` klasöründeki Git deposunda çalış."),
        "{draft}"
    );
}

#[test]
fn every_chat_of_the_project_gets_the_list() {
    let p = below(&["ana", "yan"]);
    let mut a = p.app();
    open(&mut a);
    let chat = crate::app::Tab::new(77, a.current().chat.clone(), "Diğer".into());
    a.tabs.push(chat);
    a.active = 1;
    // Git has just told that this folder is in no repository, so it is not asked again.
    let task = a.look_at(p.dir.clone(), false);
    run(&mut a, task, own);
    assert!(sees(&a, "Alt klasörlerde 2 Git deposu var."));
}

#[test]
fn a_file_of_the_project_alone_is_not_said_to_be_the_same() {
    let p = below(&["ana"]);
    let mut a = p.app();
    open(&mut a);
    choose(&mut a, "ana");
    let file = p.dir.join("not.txt").to_string_lossy().into_owned();
    let task = a.show_changed(file);
    run(&mut a, task, own);
    let task = a.look_at(p.dir.join("ana"), true);
    run(&mut a, task, own);
    assert!(sees(&a, "Bu dosya açık olan Git deposunda değil."));
}

#[test]
fn there_the_list_takes_nothing_away_from_the_page() {
    let p = below(&["ana", "yan"]);
    let mut a = far(&p);
    click(&mut a, "ana");
    // The list opens while the page still waits for its lines.
    let look = a.update(Call::Into("yan".into()).into());
    let list = a.update(Call::Repos.into());
    run(&mut a, look, own);
    run(&mut a, list, own);
    assert!(a.palette_open());
    let _ = a.update(Msg::Popup(None));
    assert!(sees(&a, "yan içinde değişti"), "{}", a.current().git_error);
    // And while two requests are on their way.
    let first = a.update(Call::Look.into());
    let second = a.update(Call::Into("ana".into()).into());
    let list = a.update(Call::Repos.into());
    for task in [first, second, list] {
        run(&mut a, task, own);
    }
    let _ = a.update(Msg::Popup(None));
    assert!(sees(&a, "ana içinde değişti"), "{}", a.current().git_error);
}

#[test]
fn there_a_command_from_the_chat_leads_to_the_list() {
    let p = below(&["ana", "yan"]);
    let mut a = p.app();
    a.far("Ofis", p.dir.clone());
    assert!(a.page == crate::app::Page::Chat);
    send(&mut a, Msg::Work("/diff".into()));
    assert!(a.page == crate::app::Page::Git);
    assert!(
        sees(&a, "Alt klasörlerde 2 Git deposu var."),
        "{}",
        a.current().git_error
    );
}

#[test]
fn there_a_late_error_does_not_close_the_new_one() {
    let p = below(&["ana", "yan", "üç"]);
    let mut a = far(&p);
    click(&mut a, "ana");
    crate::testing::remove_fixture(&p.dir.join("ana")).unwrap();
    let late = a.update(Call::Look.into());
    let look = a.update(Call::Into("yan".into()).into());
    run(&mut a, late, own);
    run(&mut a, look, own);
    assert_eq!(a.current().nested(), Some("yan"));
    assert!(sees(&a, "yan içinde değişti"), "{}", a.current().git_error);
}

#[test]
fn a_broken_repository_of_the_project_is_no_choice() {
    let p = below(&["ana"]);
    fs::create_dir_all(p.dir.join(".git")).unwrap();
    p.write(".git/HEAD", "ref: refs/heads/main\n");
    let mut a = p.app();
    open(&mut a);
    assert!(sees(&a, "Bir alt klasörde Git deposu var."));
    // A file outside of the project belongs to none of them.
    let outside = p.dir.with_file_name("x.txt").to_string_lossy().into_owned();
    let task = a.show_changed(outside);
    run(&mut a, task, own);
    assert_eq!(a.current().nested(), None);
    // There as well, also when nothing lies below it.
    crate::testing::remove_fixture(&p.dir.join("ana")).unwrap();
    let a = far(&p);
    assert!(
        sees(&a, "Bu klasörde Git deposu yok."),
        "{}",
        a.current().git_error
    );
}

#[test]
fn there_every_repository_keeps_its_message_and_its_run() {
    let p = below(&["ana", "yan"]);
    let mut a = far(&p);
    let typed = |a: &App| a.current().far.message.text().trim().to_owned();
    choose(&mut a, "ana");
    super::there::say(&mut a, "Ana için");
    let ana = a.git_place().unwrap();
    choose(&mut a, "ana");
    assert_eq!(typed(&a), "Ana için", "the same one again changes nothing");

    // It is chosen while a commit in the other one is on its way.
    let task = a.update(Call::Save.into());
    choose(&mut a, "yan");
    assert!(typed(&a).is_empty() && a.current().far.run.is_none());
    assert!(a.git_work().next().is_some(), "it still runs");
    super::there::say(&mut a, "Yan için");
    // What follows for the first one goes to that one.
    let wire = format!("{:?}", a.wire(&ana, false).unwrap());
    assert!(wire.contains(r#""repo":"ana""#), "{wire}");
    run(&mut a, task, own);
    let last = |place: &str| p.git(&["-C", place, "log", "-1", "--format=%s"]);
    assert_eq!(
        (last("ana"), last("yan")),
        ("Ana için".into(), "yan başladı".into())
    );
    assert!(a.git_work().next().is_none());
    assert_eq!(typed(&a), "Yan için");
    // The toast leads back to it, and the message is used up.
    let there = Call::GoIn(ana, Box::new(Msg::Page(crate::app::Page::Git)));
    send(&mut a, there);
    assert_eq!(a.current().nested(), Some("ana"));
    assert!(typed(&a).is_empty() && a.current().far.changes().is_empty());
    choose(&mut a, "yan");
    assert_eq!(typed(&a), "Yan için");
    assert_eq!(paths_there(&a), ["a.txt"]);
}
fn paths_there(a: &App) -> Vec<&str> {
    let changes = a.current().far.changes().iter();
    changes.map(|c| c.path.as_str()).collect()
}
