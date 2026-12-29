//! Old and new lines beside each other, and the lines that a patch leaves out.
use super::*;

/// A long file with a change near its start and one near its end.
fn long() -> Project {
    let p = Project::bare();
    p.git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
    p.settings();
    p.write("uzun.txt", &text(&[]));
    p.commit("ilk");
    p.write("uzun.txt", &text(&[10, 90]));
    p
}
fn text(changed: &[u32]) -> String {
    let line = |i| match changed.contains(&i) {
        true => format!("yeni {i}\n"),
        false => format!("satır {i}\n"),
    };
    (1..=100).map(line).collect()
}
/// The page in a window with room for two columns.
const ROOM: Size = Size::new(1500., 700.);
fn broad(a: &App, words: &str) -> bool {
    let texts = Window::of(ROOM).texts(a);
    texts.iter().any(|t| t.contains(words))
}
fn press(a: &mut App, words: &str) {
    for msg in Window::of(ROOM).clicked(a, words) {
        send(a, msg)
    }
}

#[test]
fn hidden_lines_open_where_they_are() {
    let p = long();
    let mut a = p.app();
    open(&mut a);
    assert!(sees(&a, "yeni 90") && !sees(&a, "satır 60"));
    click(&mut a, "73 satırın 40’ını göster");
    assert!(sees(&a, "satır 60") && sees(&a, "satır 47") && !sees(&a, "satır 46"));
    click(&mut a, "33 satır göster");
    assert!(sees(&a, "satır 14\n") && !sees(&a, "satır 5\n"));
    click(&mut a, "6 satır göster");
    assert!(sees(&a, "satır 5\n") && !sees(&a, "göster"));
    // Reading again leaves them open, and a block is still the one of Git.
    send(&mut a, Call::Look);
    assert!(sees(&a, "satır 60"));
    assert!(deeds(&a).iter().any(|c| matches!(c, Call::Undo(1))));
    send(&mut a, Call::Quote(1));
    let draft = a.current().draft.text();
    assert!(
        draft.contains("yeni 90") && !draft.contains("yeni 10"),
        "{draft}"
    );
    // Another file, or the same one later, begins closed.
    send(&mut a, Msg::Page(Page::Git));
    send(&mut a, Call::Output);
    send(&mut a, Call::Open("uzun.txt".into()));
    assert!(!sees(&a, "satır 60"));
}
#[test]
fn a_file_that_has_changed_since_opens_nothing() {
    let p = long();
    let mut a = p.app();
    open(&mut a);
    let file = a.shown_mut().unwrap();
    // Git compares and the file is read a moment later: here the patch is an older one.
    let Some(Ok(sheet)) = &file.sheet else {
        panic!("no lines")
    };
    let mut old = sheet.files[0].clone();
    assert!(!old.widen(&[(90, 40)], &text(&[10, 91])));
    assert_eq!(old, sheet.files[0]);
    // What cannot be read is said, and the lines of the patch stay.
    let sheet = Sheet {
        files: vec![old],
        tight: Some("Satırlar açılamadı."),
        ..Sheet::default()
    };
    let side = file.side.clone();
    let _ = a.sheet_came(&p.dir, side, Ok(Arc::new(sheet)));
    assert!(a.toast.is_some() && sees(&a, "yeni 90"));
}
#[test]
fn both_versions_stand_beside_each_other_where_there_is_room() {
    let p = long();
    let mut a = p.app();
    let _ = a.update(Msg::Size(ROOM));
    open(&mut a);
    assert!(broad(&a, "Alt alta") && a.prefs.split.is_none());
    let times = |a: &App, words: &str| {
        let texts = Window::of(ROOM).texts(a);
        texts.iter().filter(|t| t.contains(words)).count()
    };
    assert_eq!([times(&a, "satır 12"), times(&a, "yeni 10")], [1, 1]);
    press(&mut a, "Yan yana");
    assert_eq!(a.prefs.split, Some(true));
    // What has not changed is on both sides.
    assert_eq!([times(&a, "satır 12"), times(&a, "yeni 10")], [2, 1]);
    // The tools of a block stand there once.
    let undos = deeds(&a).into_iter().filter(|c| matches!(c, Call::Undo(0)));
    assert_eq!(undos.count(), 1);
    press(&mut a, "73 satırın 40’ını göster");
    assert!(broad(&a, "satır 60"));
    // Without room nothing is offered, and the choice is kept.
    let _ = a.update(Msg::Size(Size::new(680., 700.)));
    assert!(!sees(&a, "Alt alta") && sees(&a, "yeni 10"));
    let known = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(known.split, Some(true));
}
#[test]
fn much_room_brings_two_columns_until_somebody_chooses() {
    let p = long();
    let mut a = p.app();
    let large = Size::new(2200., 1200.);
    let _ = a.update(Msg::Size(large));
    open(&mut a);
    let times = |a: &App| {
        let texts = Window::of(large).texts(a);
        texts.iter().filter(|t| t.contains("satır 12")).count()
    };
    assert_eq!(times(&a), 2);
    for msg in Window::of(large).clicked(&a, "Alt alta") {
        let _ = a.update(msg);
    }
    assert_eq!((times(&a), a.prefs.split), (1, Some(false)));
    // It is the same after a start, and what an older version wrote says nothing.
    let known = |text: &str| crate::platform::Prefs::parse(text.as_bytes()).split;
    assert_eq!(known(&a.prefs.encode()), Some(false));
    assert_eq!(known(r#"{"split":false}"#), None);
    assert_eq!(known(r#"{"split":true}"#), Some(true));
}
#[test]
fn a_new_file_has_one_column() {
    let p = long();
    p.write("ek.txt", "bir\niki\n");
    let mut a = p.app();
    let _ = a.update(Msg::Size(ROOM));
    a.prefs.split = Some(true);
    open(&mut a);
    send(&mut a, Call::Open("ek.txt".into()));
    assert!(broad(&a, "bir\niki") && !broad(&a, "Alt alta"));
}
#[test]
fn hidden_lines_open_behind_the_mark_that_windows_programs_write() {
    let p = long();
    let marked = |changed: &[u32]| format!("\u{feff}{}", text(changed));
    p.write("uzun.txt", &marked(&[]));
    p.commit("işaretli");
    p.write("uzun.txt", &marked(&[2, 90]));
    let mut a = p.app();
    open(&mut a);
    click(&mut a, "81 satırın 40’ını göster");
    assert!(sees(&a, "satır 60") && a.toast.is_none());
}
#[test]
fn a_file_that_is_too_large_says_so() {
    let p = long();
    let large = |changed: &[u32]| text(changed) + &"son\n".repeat(600_000);
    p.write("uzun.txt", &large(&[]));
    p.commit("büyük");
    p.write("uzun.txt", &large(&[10, 90]));
    let mut a = p.app();
    open(&mut a);
    click(&mut a, "73 satırın 40’ını göster");
    assert!(sees(&a, "çok büyük") && !sees(&a, "değişmiş olabilir"));
    assert!(sees(&a, "yeni 90") && !sees(&a, "satır 60"));
}
