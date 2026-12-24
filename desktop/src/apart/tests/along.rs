use super::*;
use crate::apart::setup::Set;

/// A project with a file that Git ignores.
fn project(list: &str) -> Project {
    let p = Project::new();
    p.write(".gitignore", ".env*\n");
    if !list.is_empty() {
        p.write(".worktreeinclude", list);
    }
    p.commit("kurallar");
    p.write(".env", "AD=değer\n");
    p.write("alt/.env.local", "AD=yerel\n");
    p
}
/// Makes a copy for what is in the box, and gives the folder.
fn begin(a: &mut App) -> PathBuf {
    let _ = a.update(Act::Pick(Place::Copy).into());
    let task = a.update(Msg::Send);
    let _asked = stand_in(a);
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    a.current().chat.cwd.clone()
}

#[test]
fn local_files_come_along_once_they_are_ticked() {
    let p = project("");
    let mut a = app(&p);
    send(&mut a, Msg::Menu(Menu::Place));
    assert!(sees(&a, "Yerel dosyalar…") && sees(&a, "Yeni kopyaya gelmez: .env, alt/.env.local"));
    send(&mut a, Set::Open);
    assert!(sees(&a, "Birlikte gelecek yerel dosyalar"));
    // Off at first: whoever presses nothing gets the copy as before.
    let mut w = Window::new();
    for msg in w.clicked(&a, ".env") {
        let _ = a.update(msg);
    }
    for msg in w.clicked(&a, "Kaydet") {
        let _ = a.update(msg);
    }
    assert!(!a.sheet() && a.setup_of(&p.dir).is_none());
    assert_eq!(a.prefs.along, [(p.dir.clone(), vec![".env".to_owned()])]);
    let read = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(read.along, a.prefs.along);
    send(&mut a, Msg::Menu(Menu::Place));
    assert!(sees(&a, "Yeni kopyaya gelir: .env"));
    let copy = begin(&mut a);
    assert!(copy != p.dir && copy.join(".env").is_file());
    assert!(!copy.join("alt/.env.local").exists());
}
#[test]
fn a_list_of_the_project_is_named_and_followed() {
    let p = project("/.env\n");
    let mut a = app(&p);
    send(&mut a, Msg::Menu(Menu::Place));
    send(&mut a, Set::Open);
    assert!(sees(&a, "Projenin .worktreeinclude dosyası seçiyor."));
    let _ = a.update(Set::Leave.into());
    assert!(begin(&mut a).join(".env").is_file() && a.toast.is_none());
}
#[test]
fn a_file_that_cannot_come_is_told() {
    let p = Project::new();
    p.write(".worktreeinclude", "/.env\n");
    p.commit("liste");
    p.write(".gitignore", ".env\n");
    p.write(".env", "AD=değer\n");
    let mut a = app(&p);
    let copy = begin(&mut a);
    assert!(copy != p.dir && !copy.join(".env").exists());
    assert!(sees(&a, ".env kopyaya gelmedi"));
}
