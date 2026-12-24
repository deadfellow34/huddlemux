use super::*;
use crate::{
    app::ArchiveRow,
    data::{Library, Row as Record},
    notes,
    testing::Window,
};
use huddlemux_core::{chat::Chat, connection::Connection, time};
use std::sync::Arc;

#[test]
fn a_chat_is_put_into_a_folder_with_a_label_and_taken_out_again() {
    let mut a = App::new().0;
    let mut chat = Chat::at(Connection::Codex, std::env::temp_dir(), None).unwrap();
    chat.id = Some("a".into());
    let rows = vec![Record {
        title: "Kargo".into(),
        query: "kargo".into(),
        key: notes::key(&chat).unwrap(),
        chat,
        last: time::now(),
    }];
    a.library = Arc::new(Library {
        rows,
        ..Library::default()
    });
    a.left = true;
    a.arrange();
    let which = Which {
        tab: None,
        row: Some(0),
    };
    let _ = a.update(Act::Open(which).into());
    let seen = Window::new().texts(&a);
    assert!(seen.iter().any(|t| t == "Klasör ve etiket"));
    let _ = a.update(Act::Folder("Müşteri".into()).into());
    let _ = a.update(Act::Tint(5).into());
    let _ = a.update(Act::Keep.into());
    assert!(a.labels.is_none());
    assert_eq!(a.rows, [ArchiveRow::Project(0), ArchiveRow::Session(0)]);
    let seen = Window::new().texts(&a);
    assert!(seen.iter().any(|t| t == "Müşteri"));
    // A search finds it by both.
    let found = a.notes.apply(a.library.clone()).rows[0].query.clone();
    assert!(
        found.contains("musteri") || found.contains("müşteri"),
        "{found}"
    );
    assert!(found.contains("mavi"));
    let _ = a.update(crate::sidebar::act::Act::Close("Müşteri".into()).into());
    assert_eq!(a.rows, [ArchiveRow::Project(0)]);
    let _ = a.update(Act::Open(which).into());
    let _ = a.update(Act::Folder("  ".into()).into());
    let _ = a.update(Act::Keep.into());
    assert!(!a.rows.contains(&ArchiveRow::Project(0)));
    assert_eq!(a.notes.tint(&a.library.rows[0].key), 5);
}
