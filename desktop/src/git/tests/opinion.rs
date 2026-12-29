//! What a second look at the changes costs is said before it is asked for.
use super::{
    writer::{Known, search},
    *,
};
use crate::app::Popup;

#[test]
fn a_second_opinion_runs_on_the_subscription_where_that_is_possible() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    a.tab().chat.connection = Connection::Claude;
    // Nobody has looked for the program yet, and most have it.
    for (codex, title, line) in [
        (None, "İkinci görüş al", "/review codex --all"),
        (Some(Known::Here), "İkinci görüş al", "/review codex --all"),
        (
            Some(Known::Gone),
            "İkinci görüş al (ücretli)",
            "/review codex --turn",
        ),
    ] {
        if let Some(codex) = codex {
            search(&mut a, codex, Known::Here)
        }
        let second = a.second_opinion(None);
        assert_eq!((second.title, &*second.line), (title, line));
        let costs = second.hint.contains("ücretlendirilir") && second.hint.contains("API anahtarı");
        assert_eq!(costs, codex == Some(Known::Gone), "{}", second.hint);
        assert_eq!(second.hint.contains("aboneliğinle"), !costs);
    }
    // The other one looks, not the one that has worked.
    a.tab().chat.connection = Connection::Codex;
    assert!(a.second_opinion(None).line.starts_with("/review claude"));
    // It asks before anything goes out, as every review does.
    open(&mut a);
    let task = a.update(Msg::Work("/review claude --all".into()));
    run(&mut a, task, |msg| matches!(msg, Msg::Worked(..)));
    let detail = a.current().approval.as_ref().map(|(_, p)| &p.detail);
    assert!(
        detail
            .unwrap()
            .contains("aboneliğine Git farkı gönderilecek")
    );
}

#[test]
fn the_menu_says_what_needs_a_key() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    let _ = a.update(Msg::Size(Size::new(1300., 900.)));
    let _ = a.update(Msg::Popup(Some(Popup::Review)));
    for words in [
        "Aboneliğinle çalışır.",
        "API anahtarı gerekir",
        "ayrı ücretlendirilir",
    ] {
        assert!(sees(&a, words), "{words}");
    }
}
