//! Open changes wait aside while another branch is open.
use super::*;

/// Two branches with different versions of a file.
fn two() -> Project {
    let p = Project::new();
    p.git(&["switch", "-q", "-c", "iş"]);
    p.write("a.txt", "iş dalındaki\n");
    p.commit("iş");
    p.git(&["switch", "-q", "main"]);
    p
}

#[test]
fn changes_in_the_way_go_aside_and_come_back() {
    let p = two();
    p.write("a.txt", "yarım\n");
    p.write("yeni.txt", "yeni\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Switch("iş".into(), false));
    assert!(a.git_asks());
    for words in ["iş dalına geçmek için", "Engel", "yeni.txt"] {
        assert!(sees(&a, words), "{words}");
    }
    click(&mut a, "Kenara koy ve geç");
    assert_eq!(
        last(&a),
        ("2 dosya kenara kondu, iş dalına geçildi.", false)
    );
    assert_eq!(p.read("a.txt"), "iş dalındaki\n");
    assert!(sees(
        &a,
        "main dalındaki 2 dosyanın değişiklikleri kenarda duruyor."
    ));
    // Here they do not fit, and the copy stays until that is solved.
    click(&mut a, "Geri getir");
    assert!(repo(&a).halted() && repo(&a).aside.is_some());
    p.git(&["checkout", "-q", "HEAD", "--", "a.txt"]);
    p.git(&["clean", "-q", "-f"]);
    send(&mut a, Call::Switch("main".into(), false));
    click(&mut a, "Geri getir");
    assert_eq!(last(&a), ("2 dosyadaki değişiklik geri geldi.", false));
    assert_eq!(
        (p.read("a.txt"), p.read("yeni.txt")),
        ("yarım\n".into(), "yeni\n".into())
    );
    assert!(repo(&a).aside.is_none() && !sees(&a, "değişiklikleri kenarda duruyor"));
}

#[test]
fn another_reason_to_stay_gives_no_such_question() {
    let p = two();
    p.write("a.txt", "yarım\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Switch("yok".into(), false));
    assert!(!a.git_asks() && last(&a).1);
}

#[test]
fn what_lies_aside_is_deleted_only_after_a_question() {
    let p = Project::new();
    let mut a = p.app();
    open(&mut a);
    assert_eq!(a.wish_fails(wishes::PUT), Some("Değişiklik yok"));
    p.write("a.txt", "yarım\n");
    send(&mut a, Call::Look);
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    click(&mut a, "Değişiklikleri kenara koy…");
    click(&mut a, "Kenara koy");
    assert_eq!(a.wish_fails(wishes::RETURN), None);
    send(&mut a, Call::Forget);
    assert!(sees(&a, "Silince geri getiremezsin"));
    send(&mut a, Call::Answer(false));
    assert!(repo(&a).aside.is_some());
    send(&mut a, Call::Forget);
    send(&mut a, Call::Answer(true));
    assert!(repo(&a).aside.is_none());
    assert_eq!(p.git(&["stash", "list"]), "");
}

#[test]
fn what_lies_aside_is_found_after_a_new_start() {
    let p = Project::new();
    p.write("a.txt", "yarım\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::PutAside);
    send(&mut a, Call::Answer(true));
    assert_eq!(p.read("a.txt"), "bir\niki\nüç\n");
    // Nobody has looked at the folder in this window.
    let mut a = p.app();
    assert_eq!(a.wish_fails(wishes::RETURN), None);
    send(&mut a, Call::Return);
    assert_eq!(p.read("a.txt"), "yarım\n");
    assert_eq!(a.wish_fails(wishes::RETURN), Some("Kenarda bir şey yok"));
}
