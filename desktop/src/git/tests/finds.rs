//! What a review found, on the page with the lines.
use super::*;
use crate::along::Act;

/// A review with this answer has ended in the folder.
fn reviewed(a: &mut App, job: usize, answer: &[&str]) {
    let dir = a.current().chat.cwd.clone();
    a.review_came(&dir, job, answer);
    let task = a.read_finds();
    run(a, task, |msg| matches!(msg, Msg::Along(_)));
}
fn project() -> (Project, App) {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\ndört\n");
    p.write("alt/b.txt", "bir\niki\nüç\nson\n");
    let mut a = p.app();
    reviewed(
        &mut a,
        1,
        &[
            "`a.txt:2` · Buçuk olmaz.",
            "`alt/b.txt:4` · Son satır boş kalmalı.",
            "`c.txt:1` · Böyle bir dosya yok.",
            "Genel olarak iyi.",
        ],
    );
    open(&mut a);
    (p, a)
}

#[test]
fn findings_stand_under_their_lines_and_lead_from_one_to_the_next() {
    let (_p, mut a) = project();
    assert_eq!(a.finds().len(), 2);
    send(&mut a, Act::ToFind(None));
    assert_eq!(repo(&a).side, Side::File("a.txt".into()));
    assert_eq!(repo(&a).target, Some(2));
    assert!(sees(&a, "2 bulgu") && sees(&a, "1 / 2"));
    assert!(sees(&a, "İnceleme, satır 2") && sees(&a, "Buçuk olmaz."));
    assert!(!sees(&a, "Son satır boş kalmalı."));
    let key = a.finds()[1].key;
    send(&mut a, Act::ToFind(Some(key)));
    assert_eq!(repo(&a).side, Side::File("alt/b.txt".into()));
    assert!(sees(&a, "2 / 2") && sees(&a, "Son satır boş kalmalı."));
    // The same answer is read once more, and an older review.
    reviewed(&mut a, 1, &["`a.txt:3` · Eski."]);
    assert_eq!(a.finds().len(), 2);
    // Only the answer that they come from leads to them.
    assert!(a.shows_find(1, key) && !a.shows_find(1, 9));
    assert!(!a.shows_find(2, key), "the same part of another review");
    let _ = a.update(Act::FindsOver.into());
    assert!(a.finds().is_empty() && !sees(&a, "bulgu"));
}
#[test]
fn a_finding_becomes_a_note_of_the_message_or_is_passed() {
    let (_p, mut a) = project();
    send(&mut a, Act::ToFind(None));
    let mut w = Window::new();
    w.settle_on(&mut a, "Mesaja ekle");
    assert_eq!(a.current().along.told(), "1 satır notu");
    let sent = a.current().written().text;
    assert!(
        sent.contains("`a.txt:2`") && sent.contains("iki buçuk"),
        "{sent}"
    );
    assert!(sent.contains("İnceleme bulgusu: Buçuk olmaz."), "{sent}");
    assert!(sees(&a, "1 bulgu") && a.page == Page::Git);
    send(&mut a, Act::ToFind(None));
    w.settle_on(&mut a, "Geç");
    assert!(a.finds().is_empty() && a.current().along.told() == "1 satır notu");
}
#[test]
fn a_finding_about_a_changed_line_says_so() {
    let (p, mut a) = project();
    p.write("a.txt", "bir\niki\nüç\ndört\n");
    send(&mut a, Call::Look);
    send(&mut a, Act::ToFind(None));
    // The line is as it was in the last commit, but no longer as the review saw it.
    assert!(sees(&a, "İnceleme, satır 2, satır değişmiş"));
    // Lines have come above it: it moves along.
    p.write("a.txt", "yeni\nbir\niki buçuk\nüç\ndört\n");
    send(&mut a, Call::Look);
    assert!(sees(&a, "İnceleme, satır 2") && !sees(&a, "satır değişmiş"));
}
