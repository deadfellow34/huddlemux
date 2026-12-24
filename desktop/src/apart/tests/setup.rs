use super::*;
use crate::{apart::setup::Set, work::Action as Asked};

/// Sends the message in the box and follows it into its copy. Gives what is
/// asked about the command, if anything.
fn begin(a: &mut App) -> Option<String> {
    let _ = a.update(Act::Pick(Place::Copy).into());
    let task = a.update(Msg::Send);
    let _asked = stand_in(a);
    for msg in answers(task) {
        let next = a.update(msg);
        for msg in answers(next) {
            if matches!(msg, Msg::Worked(..)) {
                let _ = a.update(msg);
            }
        }
    }
    let (_, asked) = a.current().approval.as_ref()?;
    match &asked.action {
        Asked::Run(plan) => {
            assert!(same(plan.dir(), &a.current().chat.cwd));
            Some(plan.line.clone())
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_new_copy_is_made_ready_by_the_command_of_its_project() {
    let p = Project::new();
    p.write("package-lock.json", "{}");
    let mut a = app(&p);
    // The files of the project suggest one.
    send(&mut a, Msg::Menu(Menu::Place));
    send(&mut a, Set::Open);
    assert!(a.sheet() && a.menu.is_none());
    let mut w = Window::new();
    assert!(sees(&a, "Yeni kopyaların hazırlığı"));
    assert!(matches!(w.clicked(&a, "Kaydet")[..], [Msg::Apart(_)]));
    // Without a shell this would do something else.
    for wrong in ["git --version && ls", "boyle-bir-program-yok"] {
        let _ = a.update(Set::Text(wrong.into()).into());
        let _ = a.update(Set::Keep.into());
        assert!(a.sheet() && a.prefs.setup.is_empty(), "{wrong}");
    }
    assert!(sees(&a, "Program bulunamadı"));
    let _ = a.update(Set::Text(" git --version ".into()).into());
    let _ = a.update(Set::Keep.into());
    assert!(!a.sheet());
    assert_eq!(a.setup_of(&p.dir), Some("git --version"));
    let read = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(read.setup, a.prefs.setup);

    // It asks once for the project, not once for every copy.
    assert_eq!(begin(&mut a).as_deref(), Some("git --version"));
    assert!(a.current().busy && sees(&a, "Yeni kopyanın kurulum komutu."));
    let key = a.current().approval.as_ref().unwrap().0;
    let id = a.current().id;
    let _ = a.update(Msg::Decide(id, key, true));
    a.tab().busy = false;
    let _ = a.update(Msg::New(Connection::Claude));
    send(&mut a, Msg::Minute);
    a.tab().draft = Content::with_text("İkinci iş");
    assert_eq!(begin(&mut a), None);
    assert!(a.is_copy(&a.current().chat.cwd));

    // In the project itself it is a command like any other.
    let asks = |a: &App, dir: &Path, line: &str| {
        let plan = huddlemux_core::jobs::Plan::new(dir, line).unwrap();
        !a.agreed(&Asked::Run(plan))
    };
    let copy = a.current().chat.cwd.clone();
    assert!(asks(&a, &p.dir, "git --version"));
    assert!(!asks(&a, &copy, "git --version") && asks(&a, &copy, "git status"));
    // Another command has to be agreed to again.
    a.prefs.setup[0].1 = "git status".into();
    assert!(asks(&a, &copy, "git status"));
}
#[test]
fn a_form_is_left_without_a_change() {
    let p = Project::new();
    let mut a = app(&p);
    a.prefs.setup = vec![(p.dir.clone(), "npm ci".into())];
    let _ = a.update(Set::Open.into());
    let _ = a.update(Set::Text("yarn".into()).into());
    let _ = a.update(Msg::Escape);
    assert!(!a.sheet());
    assert_eq!(a.setup_of(&p.dir), Some("npm ci"));
    let _ = a.update(Set::Open.into());
    let _ = a.update(Set::Drop.into());
    assert_eq!(a.setup_of(&p.dir), None);
}
