//! Copies for a chat on another computer. The host is a folder of this one (ssh/stub.rs).
use super::*;
use crate::{
    apart::{
        all::Ask,
        far::{BEHIND, Do},
        onward::Do as On,
    },
    reader::{ground, space_of},
    ssh::stub::{far_home, far_reach},
};

/// All that the window asks of the other computer about copies, and what comes back.
fn go(a: &mut App, msg: impl Into<Msg>) {
    let mut next = vec![msg.into()];
    while !next.is_empty() {
        let msg = next.remove(0);
        for told in answers(a.update(msg)) {
            if matches!(told, Msg::Apart(_)) {
                next.push(told)
            }
        }
    }
}
fn far(p: &Project) -> App {
    let mut a = p.app();
    a.far("Ofis", p.dir.clone());
    a.apart.reach = Some(far_reach(far_home(&p.dir)));
    a.tab().draft = Content::with_text("Ödeme ekranını düzelt");
    go(&mut a, Msg::Minute);
    a
}
fn space(a: &App) -> String {
    a.current().ssh.as_ref().unwrap().space.clone()
}
fn dir(a: &App) -> PathBuf {
    PathBuf::from(&a.ssh_link().unwrap().dir)
}
/// The chat in view has one answer.
fn begun(a: &mut App) {
    let t = a.tab();
    t.draft = Content::new();
    t.title = "Kargo takibi".into();
    t.chat.id = Some("eski".into());
    t.add_doc(Doc::new(true, "Soru".into()));
    t.add_doc(Doc::new(false, "Yanıt".into()));
}

#[test]
fn a_new_chat_over_ssh_begins_in_a_copy_there() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = far(&p);
    let home = space(&a);
    assert!(a.picks_place());
    go(&mut a, Msg::Menu(Menu::Place));
    assert!(sees(&a, "Nerede çalışsın?") && sees(&a, "Commit edilmemiş 1 dosya gelmez."));
    go(&mut a, Act::Pick(Place::Work));
    assert!(sees(&a, "Yeni kopyada, 1 dosyayla, main dalından"));
    go(&mut a, Msg::Send);
    // The chat is in the copy, on a connection of its own, and has been sent.
    assert_ne!(space(&a), home);
    assert_eq!(
        dir(&a).file_name(),
        Some("proje-odeme-ekranini-duzelt".as_ref())
    );
    assert_eq!(
        std::fs::read_to_string(dir(&a).join("a.txt")).unwrap(),
        "değişti\n"
    );
    let t = a.current();
    assert!(t.busy && !t.makes() && t.error.is_empty(), "{}", t.error);
    assert!(a.ssh_link().unwrap().write && a.is_copy(&ground(&space(&a))));
    assert_eq!(a.home_of(&ground(&space(&a))), ground(&home));
    assert!(a.ssh.links.contains_key(&home));
}
#[test]
fn a_chat_over_ssh_goes_on_in_a_copy_with_quotes() {
    let p = Project::new();
    let mut a = far(&p);
    let home = space(&a);
    begun(&mut a);
    assert_eq!(a.no_onward(), None);
    go(&mut a, On::Ask(None));
    assert!(a.onward_open() && sees(&a, "kargo-takibi (main dalından)"));
    go(&mut a, On::Go);
    let t = a.current();
    assert_ne!(space(&a), home);
    // Claude cannot open its session from another folder.
    assert!(t.chat.fork.is_none() && t.carry.is_some() && t.chat.id.is_none());
    let old = |t: &&Tab| t.ssh.as_ref().is_some_and(|s| s.space == home) && t.docs.len() == 2;
    assert!(a.tabs.iter().any(|t| old(&t)), "the old chat stays");
    // Back in the menu the project can be entered from the copy.
    a.tab().carry = None;
    a.tab().docs.clear();
    let rows = a.place_rows();
    assert_eq!(rows[0].title, HERE);
    assert!(rows.iter().any(|r| r.title == "Kopyayı kaldır…"));
    go(&mut a, rows[0].msg.clone());
    assert_eq!(space(&a), home);
}
#[test]
fn a_copy_over_ssh_goes_after_a_yes_and_closes_its_chats() {
    let p = Project::new();
    let mut a = far(&p);
    let home = space(&a);
    begun(&mut a);
    go(&mut a, On::Ask(None));
    go(&mut a, On::Go);
    let (copy, by) = (dir(&a), space(&a));
    // What was written there and not sent keeps it.
    a.tab().draft = Content::with_text("yarım");
    go(&mut a, Do::Ask(by.clone(), copy.clone()));
    assert!(a.apart.leaving.is_none() && a.toast.is_some());
    a.tab().draft = Content::new();
    go(&mut a, Do::Ask(by.clone(), copy.clone()));
    assert!(a.sheet() && sees(&a, "“proje-kargo-takibi” kopyası kaldırılsın mı?"));
    go(&mut a, Do::Answer(false));
    assert!(!a.sheet() && copy.exists());
    go(&mut a, Do::Ask(by.clone(), copy.clone()));
    go(&mut a, Do::Answer(true));
    assert!(!copy.exists(), "the host still has the checkout");
    assert!(
        !a.ssh.links.contains_key(&by),
        "the closed checkout still has a connection"
    );
    assert_eq!(space(&a), home);
}
#[test]
fn nobody_reaches_the_copy_so_it_goes_again() {
    let p = Project::new();
    let mut a = far(&p);
    a.apart.reach = None;
    go(&mut a, Act::Pick(Place::Copy));
    go(&mut a, Msg::Send);
    let t = a.current();
    assert!(t.error.starts_with("Kopyaya bağlanılamadı"), "{}", t.error);
    assert!(!t.makes() && t.draft.text().starts_with("Ödeme"));
    assert!(!p.dir.with_file_name("proje-odeme-ekranini-duzelt").exists());
}
#[test]
fn an_older_host_or_a_missing_permission_is_named() {
    let p = Project::new();
    let mut a = p.app();
    a.far_from("Ofis", p.dir.clone(), true);
    go(&mut a, Msg::Minute);
    assert_eq!(a.no_copy(), Some(BEHIND));
    assert!(!a.picks_place() && !sees(&a, "Ofis: "));
    a.prefs.apart = true;
    assert!(!a.needs_copy_before_send());
    let mut a = far(&p);
    a.prefs.apart = true;
    assert!(a.needs_copy_before_send());
    let here = space(&a);
    a.ssh.links.get_mut(&here).unwrap().write = false;
    assert!(a.no_copy().is_some() && !a.needs_copy_before_send());
}
#[test]
fn the_page_with_all_copies_has_those_of_other_computers() {
    let p = Project::new();
    copy::make(&p.dir, "Rapor sayfası", false, &[], &AtomicBool::new(false)).unwrap();
    let mut a = far(&p);
    a.library = library(vec![]);
    let _ = a.apart_act(Act::All(Ask::Read));
    let asks = answers(a.read_far_copies());
    asks.into_iter().for_each(|msg| drop(a.update(msg)));
    assert_eq!(a.apart.all.far_rows(), 1);
    let by = space(&a);
    assert!(space_of(&ground(&by)).is_some());
    let copy = p.dir.with_file_name("proje-rapor-sayfasi");
    go(&mut a, Do::Ask(by, copy.clone()));
    assert!(
        a.apart
            .leaving
            .as_ref()
            .is_some_and(|l| l.is(space(&a).split('#').next().unwrap(), &copy))
    );
    go(&mut a, Do::Answer(true));
    assert!(!copy.exists() && a.apart.all.far_rows() == 0);
}
#[test]
fn a_project_is_entered_with_the_right_that_the_user_gave_it() {
    let p = Project::new();
    let mut a = far(&p);
    let home = space(&a);
    begun(&mut a);
    go(&mut a, On::Ask(None));
    go(&mut a, On::Go);
    assert!(a.ssh_link().unwrap().write, "the copy was wished with it");
    // Writing was closed for the project, and its connection is gone.
    a.ssh.links.remove(&home);
    a.tab().carry = None;
    a.tab().docs.clear();
    let list = far_home(&p.dir).join("ssh-projects.json");
    let known = std::fs::read(&list).unwrap();
    let mut known: serde_json::Value = serde_json::from_slice(&known).unwrap();
    let project = serde_json::json!({"id":"proje","dir":p.dir});
    known.as_array_mut().unwrap().push(project);
    std::fs::write(&list, known.to_string()).unwrap();
    // Another computer is just being connected to.
    a.ssh.testing = true;
    let turn = a.ssh.generation();
    go(&mut a, Do::Enter(ground(&home)));
    assert_eq!(space(&a), home);
    assert!(!a.ssh_link().unwrap().write && !a.ssh_granted(&home));
    assert!(a.ssh.testing && a.ssh.generation() == turn);
}
#[test]
fn what_was_written_while_a_copy_goes_is_kept() {
    let p = Project::new();
    let mut a = far(&p);
    let home = space(&a);
    begun(&mut a);
    go(&mut a, On::Ask(None));
    go(&mut a, On::Go);
    let copy = space(&a);
    a.tab().draft = Content::with_text("Geç yazıldı");
    let _ = a.ssh_gone(&copy, Some(&home));
    let kept = |t: &Tab| t.draft.text().trim_end() == "Geç yazıldı";
    let there = |t: &Tab| t.ssh.as_ref().is_some_and(|s| s.space == home);
    assert!(a.tabs.iter().any(|t| kept(t) && there(t)));
}
