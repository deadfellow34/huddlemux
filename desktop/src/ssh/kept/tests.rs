use super::*;
use crate::{ssh::follow::tests::app, testing::Window};

const DIR: &str = "/srv/magaza";
fn far(space: &str, what: What) -> Yes {
    Yes::new(space, DIR, vec!["SHA256:a".into(), "SHA256:b".into()], what)
}
fn list(changes: &[Change]) -> Vec<Yes> {
    let mut all = Vec::new();
    changes.iter().for_each(|change| change.apply(&mut all));
    all
}

#[test]
fn a_yes_counts_for_the_same_folder_and_known_keys_only() {
    let yes = far("deniz@ofis:22#p1", What::Write);
    let keys = |all: &[&str]| all.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    assert!(yes.holds(DIR, &keys(&["SHA256:a", "SHA256:b"])));
    // A record that has gone changes nothing about the one that is left.
    assert!(yes.holds(DIR, &keys(&["SHA256:b"])));
    assert!(!yes.holds(DIR, &keys(&["SHA256:a", "SHA256:yeni"])));
    assert!(!yes.holds(DIR, &keys(&["SHA256:yeni"])));
    assert!(!yes.holds(DIR, &[]), "nobody knows who that is");
    assert!(!yes.holds("/srv/baska", &keys(&["SHA256:a"])));
}
#[test]
fn what_was_said_before_the_keys_changed_is_over() {
    let space = "deniz@ofis:22#p1";
    let mut new = far(space, What::Full);
    let both = list(&[
        Change::Keep(far(space, What::Write)),
        Change::Keep(new.clone()),
    ]);
    assert!(both.len() == 1 && both[0].write && both[0].full);
    new.keys = vec!["SHA256:yeni".into()];
    let one = list(&[Change::Keep(far(space, What::Write)), Change::Keep(new)]);
    assert!(one.len() == 1 && !one[0].write && one[0].full);
}
#[test]
fn it_is_taken_back_for_one_project_or_a_whole_computer() {
    let (one, two, other) = ("a@ofis:22#p1", "a@ofis:22#p2", "a@ev:22#p1");
    let all = [one, two, other].map(|space| Change::Keep(far(space, What::Write)));
    let with = |change: Change| {
        let mut left = list(&[&all[..], &[change]].concat());
        left.sort_by_key(Yes::space);
        left.iter().map(Yes::space).collect::<Vec<_>>()
    };
    assert_eq!(with(Change::Drop(one.into(), What::Write)), [other, two]);
    assert_eq!(
        with(Change::Drop(one.into(), What::Full)),
        [other, one, two]
    );
    assert_eq!(with(Change::Forget("a@ofis:22".into())), [other]);
    // Full access here and there, and the choice to ask always.
    let here = Yes::new("", "/p", Vec::new(), What::Full);
    let left = list(&[
        Change::Keep(here),
        Change::Keep(far(one, What::Write)),
        Change::NoFull,
    ]);
    assert!(left.len() == 1 && left[0].write);
}
#[test]
fn the_file_gives_back_what_was_written_and_nothing_loose() {
    let home = crate::shared::tests::Home::new("kept");
    let yes = far("deniz@ofis:22#p1", What::Write);
    let here = Yes::new("", "/p", Vec::new(), What::Full);
    let all = store(
        &home.0,
        &[Change::Keep(yes.clone()), Change::Keep(here.clone())],
    );
    assert_eq!(all.unwrap(), [here.clone(), yes.clone()]);
    assert_eq!(read_in(&home.0).unwrap(), [here.clone(), yes.clone()]);
    // Another window takes back what it never saw.
    let forgets = Change::Forget("deniz@ofis:22".into());
    assert_eq!(
        store(&home.0, &[forgets]).unwrap(),
        std::slice::from_ref(&here)
    );
    assert_eq!(read_in(&home.0).unwrap(), [here]);
    // An entry that is bound to no key, or lets write on this computer, is none.
    let mut loose = yes.encode();
    loose["keys"] = json!([]);
    assert_eq!(Yes::decode(&loose), None);
    assert_eq!(
        Yes::decode(&json!({"computer":"","dir":"/p","write":true})),
        None
    );
    std::fs::write(home.0.join(NAME), "[{").unwrap();
    assert!(store(&home.0, &[Change::Keep(yes)]).is_err());
    assert_eq!(std::fs::read(home.0.join(NAME)).unwrap(), b"[{");
}
#[test]
fn writing_opens_by_itself_only_on_the_connection_that_was_proved() {
    let (mut a, _host) = app(true);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.write = false;
    let (line, dir) = (link.generation, link.dir.clone());
    a.ssh.granted.clear();
    let yes = |dir: &str| Some(Yes::new(&space, dir, vec!["SHA256:a".into()], What::Write));
    let tell = |a: &mut App, line, yes| {
        let _ = a.kept_act(Act::Proved(space.clone(), line, yes));
        a.ssh.granted.contains(&space)
    };
    assert!(!tell(&mut a, line + 1, yes(&dir)), "another connection");
    assert!(!tell(&mut a, line, yes("/baska")));
    assert!(!tell(&mut a, line, None));
    assert!(tell(&mut a, line, yes(&dir)));
    // Closing it takes back both, whatever the file says.
    a.ssh.kept = vec![yes(&dir).unwrap()];
    assert!(a.ssh.keeps_writing(&space));
    let _ = a.ssh_event(Ui::Grant(false));
    assert!(!a.ssh.keeps_writing(&space) && a.ssh.granted.is_empty());
    // So does one that was still being proved.
    assert!(!tell(&mut a, line, yes(&dir)));
    let _ = a.ssh_event(Ui::Grant(true));
    assert!(a.ssh.shut.is_empty());
    let _ = a.ssh_event(Ui::Grant(false));
    // The keys come after the user has closed it again: nothing is kept.
    let _ = a.kept_act(Act::Known(
        space.clone(),
        dir,
        What::Write,
        vec!["k".into()],
    ));
    assert!(a.ssh.kept.is_empty());
}
#[test]
fn what_is_kept_stands_with_the_computer_and_can_be_taken_back() {
    let mut a = App::new().0;
    a.ssh_saved();
    let id = a.ssh.profiles[0].id();
    a.ssh.kept = vec![far(&format!("{id}#p1"), What::Write)];
    let _ = a.update(page(Access::Connect));
    let _ = a.ssh_event(Ui::Unfold(id.clone()));
    let mut w = Window::new();
    assert!(w.texts(&a).iter().any(|t| t == "Her zaman açık izinler"));
    w.click(&mut a, "Geri al");
    assert!(a.ssh.kept.is_empty());
    a.ssh.kept = vec![far(&format!("{id}#p1"), What::Write)];
    let _ = a.ssh_event(Ui::Forget(a.ssh.profiles[0].clone()));
    assert!(a.ssh.kept.is_empty());
}
