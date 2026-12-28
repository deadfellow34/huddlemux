//! Changed lines that somebody chooses for a question to an API.
use super::*;
use crate::along::Act;
use iced::keyboard::key::Named;

#[test]
fn lines_are_chosen_with_a_press_and_shown_before_they_go() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\ndört\npassword = 'x'\n");
    p.write("yeni.txt", "bir\n");
    p.git(&["add", "yeni.txt"]);
    let mut a = p.app();
    open(&mut a);
    // The lines are those of the changed files, so these stand beside them.
    send(&mut a, Call::Pane(Pane::Past));
    send(&mut a, Msg::Work("/review codex --select --all".into()));
    assert_eq!(repo(&a).pane, Pane::Changes);
    assert!(sees(&a, "Codex için satır seç") && sees(&a, "1 dosya listede yok"));
    assert!(sees(
        &a,
        "Yalnızca seçtiğin satırlar ve notların Codex’e gider."
    ));
    let show = "Gönderilecek metni göster";
    assert!(sees(
        &a,
        "Sormak istediğin satırları yanlarındaki + ile seç."
    ));
    let mut w = Window::new();
    assert!(w.clicked(&a, show).is_empty());

    // The question has the same field as a note for a message.
    w.choose(&mut a, "iki buçuk");
    assert!(sees(&a, "1 satır seçildi") && sees(&a, "Vazgeç"));
    let _ = a.update(crate::along::typed("Neden buçuk?"));
    let _ = a.update(Act::Done.into());
    assert!(sees(&a, "Neden buçuk?") && !sees(&a, "Vazgeç"));
    // It is about these lines, so no message takes it along.
    assert!(!a.current().laden());
    // A line that would never be sent says why, and nobody can choose it.
    assert!(sees(&a, "Gizli olabilir, seçilemez"));
    w.choose(&mut a, "password");
    assert!(sees(&a, "1 satır seçildi"));
    // Two lines without a word are one part.
    w.choose(&mut a, "dört");
    let _ = a.update(Act::Done.into());
    assert!(sees(&a, "2 satır seçildi") && sees(&a, "Seçildi, sorusuz gidecek."));
    let last = {
        let s = a.current().git.selection.as_ref().unwrap();
        s.lines.iter().position(|line| line.body == "dört").unwrap()
    };
    let _ = a.update(Act::Unpick(last).into());

    click(&mut a, show);
    let (id, key, words) = {
        let t = a.current();
        let (key, card) = t.approval.as_ref().expect("the whole text first");
        (t.id, *key, card.detail.clone())
    };
    assert!(words.contains("iki buçuk") && words.contains("Neden buçuk?"));
    assert!(!words.contains("dört"), "{words}");
    let _ = a.update(Msg::Decide(id, key, false));
    // A new choice that is given up is none.
    w.choose(&mut a, "dört");
    let _ = a.update(Act::Undo.into());
    assert!(sees(&a, "1 satır seçildi"));
}

/// The questions of the chosen lines, by their code.
fn asked(a: &App) -> Vec<(&str, &str)> {
    let s = a.current().git.selection.as_ref().unwrap();
    let asked = s.notes.iter();
    asked
        .map(|(&i, note)| (&*s.lines[i].body, &**note))
        .collect()
}
#[test]
fn a_line_over_a_question_gets_one_of_its_own() {
    let p = Project::new();
    p.write("a.txt", "bir\niki\nüç\ndört\nbeş\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Msg::Work("/review codex --select --all".into()));
    let (above, below) = (Act::Pick(0..1), Act::Pick(1..2));
    let _ = a.update(below.into());
    let _ = a.update(crate::along::typed("Neden?"));
    let _ = a.update(Act::Done.into());
    let _ = a.update(above.clone().into());
    assert!(sees(&a, "Satır 4") && sees(&a, "Vazgeç") && !sees(&a, "4–5"));
    let _ = a.update(crate::along::typed("Bu ne?"));
    assert_eq!(asked(&a), [("dört", "Bu ne?"), ("beş", "Neden?")]);
    // Giving it up takes nothing from the line below.
    let _ = a.update(Act::Undo.into());
    assert_eq!(asked(&a), [("beş", "Neden?")]);
    let _ = a.update(Act::Pick(0..2).into());
    let _ = a.update(Act::Undo.into());
    assert_eq!(asked(&a), [("dört", ""), ("beş", "Neden?")]);
    // Without a word they are one part again, and one press lets go of both.
    assert!(sees(&a, "Satır 4–5"));
    let _ = a.update(Act::Unpick(1).into());
    assert!(asked(&a).is_empty());
}
#[test]
fn escape_in_the_field_of_a_question_stays_on_the_page() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Msg::Work("/review codex --select --all".into()));
    let mut w = Window::new();
    w.choose(&mut a, "iki buçuk");
    for msg in w.key(&a, Named::Escape, Default::default()) {
        let _ = a.update(msg);
    }
    let escape = Msg::Shortcut(Box::new(Msg::Escape));
    let _ = a.update(escape.clone());
    assert!(a.page == Page::Git && asked(&a).is_empty() && !sees(&a, "Vazgeç"));
    assert!(sees(&a, "Codex için satır seç"));
    // One that only took marks away does not leave the page.
    let mild = Msg::Mild(Box::new(escape.clone()));
    for _ in 0..4 {
        let _ = a.update(mild.clone());
    }
    assert!(a.page == Page::Git);
    for _ in 0..4 {
        let _ = a.update(escape.clone());
    }
    assert!(a.page == Page::Chat);
}

#[test]
fn a_question_that_is_too_long_ends_where_it_can_be_sent() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = p.app();
    send(&mut a, Msg::Work("/review codex --select --all".into()));
    let _ = a.update(Act::Pick(0..2).into());
    let _ = a.update(crate::along::typed(&"ş".repeat(400)));
    let s = a.current().git.selection.as_ref().unwrap();
    let notes: Vec<_> = s.notes.values().map(String::len).collect();
    assert_eq!(notes, [0, 512]);
    assert!(s.preview().is_ok());
}
