use super::*;
use crate::{
    data::{Library, Row},
    testing::Window,
};
use huddlemux_core::{chat::Chat, connection::Connection};
use std::path::PathBuf;

/// Chats of two projects, from the newest to the oldest. The first one is open.
fn app(chats: &[(&str, &str, i64)]) -> App {
    let (mut a, _) = App::new();
    let now = time::now();
    let row = |&(id, dir, days): &(&str, &str, i64)| {
        let dir = PathBuf::from("/isler").join(dir);
        let mut chat = Chat::at(Connection::Codex, dir, None).unwrap();
        chat.id = Some(id.into());
        Row {
            title: format!("Sohbet {id}"),
            query: id.into(),
            key: crate::notes::key(&chat).unwrap(),
            chat,
            last: now - days * time::DAY - 60,
        }
    };
    a.library = Arc::new(Library {
        rows: chats.iter().map(row).collect(),
        ..Library::default()
    });
    a.tab().chat = a.library.rows[0].chat.clone();
    a.tab().title = "Sohbet a".into();
    a.arrange();
    a
}
const CHATS: [(&str, &str, i64); 4] = [
    ("a", "kargo", 0),
    ("b", "rapor", 1),
    ("c", "kargo", 2),
    ("d", "rapor", 40),
];
fn press(a: &mut App, held: Modifiers, title: &str) {
    let _ = a.update(Msg::Held(held));
    let mut w = Window::new();
    w.click(a, title);
    let _ = a.update(Msg::Held(Modifiers::empty()));
}
fn chosen(a: &App) -> Vec<&str> {
    let ids = a.picked.keys.iter().map(|k| k.rsplit(':').next().unwrap());
    let mut ids: Vec<_> = ids.collect();
    ids.sort();
    ids
}

#[test]
fn a_press_with_a_held_key_chooses_chats() {
    let mut a = app(&CHATS);
    press(&mut a, Modifiers::COMMAND, "Sohbet b");
    assert_eq!(chosen(&a), ["b"]);
    assert_eq!(a.current().title, "Sohbet a");
    let texts = Window::new().texts(&a);
    assert!(texts.iter().any(|t| t == "1 seçildi"), "{texts:?}");
    press(&mut a, Modifiers::SHIFT, "Sohbet d");
    assert_eq!(chosen(&a), ["b", "c", "d"]);
    press(&mut a, Modifiers::COMMAND, "Sohbet c");
    assert_eq!(chosen(&a), ["b", "d"]);
    let _ = a.update(Msg::Escape);
    assert!(a.picked.none());
    // Without a chosen one it goes from the open chat on.
    press(&mut a, Modifiers::SHIFT, "Sohbet b");
    assert_eq!(chosen(&a), ["a", "b"]);
    // A plain press opens a chat as ever.
    press(&mut a, Modifiers::empty(), "Sohbet c");
    assert!(a.picked.none());
    assert_eq!(a.current().title, "Sohbet c");
}

#[test]
fn overlapping_ranges_stay_unique_and_follow_the_project_filter() {
    let mut a = app(&CHATS);
    let pick = |a: &mut App, i: usize, range| {
        let key = a.library.rows[i].key.clone();
        a.pick_chat(key, range);
    };
    pick(&mut a, 3, false);
    pick(&mut a, 0, true);
    pick(&mut a, 1, true);
    assert_eq!(chosen(&a), ["a", "b", "c", "d"]);
    a.prefs.scope = Some("/isler/kargo".into());
    a.arrange();
    assert_eq!(chosen(&a), ["a", "c"]);
    // The previous anchor left the list. Shift now toggles just this row.
    pick(&mut a, 2, true);
    assert_eq!(chosen(&a), ["a"]);
}

#[test]
fn a_group_scrolled_past_its_header_still_names_the_assistant() {
    let ids: Vec<_> = (0..90).map(|i| format!("chat-{i}")).collect();
    let chats: Vec<_> = ids.iter().map(|s| (s.as_str(), "kargo", 0)).collect();
    let mut a = app(&chats);
    a.prefs.grouped = true;
    a.whole.push("/isler/kargo".into());
    a.arrange();
    a.archive_offset = 1800.;
    let labels = Window::new().read(a.recent(a.ink()));
    assert!(labels.iter().any(|s| s.starts_with("Sohbet chat-")));
    assert!(!labels.iter().any(|s| s == "kargo"));
    assert!(
        labels
            .iter()
            .any(|s| s == crate::view::short_name(Connection::Codex))
    );
}

#[test]
fn chosen_chats_are_put_away_together_and_come_back_together() {
    let mut a = app(&CHATS);
    press(&mut a, Modifiers::COMMAND, "Sohbet b");
    press(&mut a, Modifiers::COMMAND, "Sohbet d");
    let _ = a.update(Act::Chosen(What::Pin).into());
    assert_eq!(a.prefs.pinned.len(), 2);
    let all = |a: &App| a.rows.iter().filter(|r| r.chat()).count();
    let keys: Vec<_> = a.library.rows.iter().map(|r| r.key.clone()).collect();
    for key in &keys[1..] {
        let _ = a.update(Act::Pick(key.clone(), false).into());
    }
    let _ = a.update(Act::Chosen(What::PutAway).into());
    assert_eq!((all(&a), a.picked.none()), (1, true));
    assert_eq!(a.rows.last(), Some(&ArchiveRow::Shelf(3)));
    Window::new().click(&mut a, "Geri al");
    assert_eq!(all(&a), 4);
    // What works stays where it is.
    a.tab().busy = true;
    let _ = a.update(Act::Pick(keys[0].clone(), false).into());
    let _ = a.update(Act::Chosen(What::PutAway).into());
    assert!(!a.notes.away(&keys[0], 0) && all(&a) == 4);
}

#[test]
fn undo_restores_the_two_existing_archive_dates_among_five() {
    let mut a = app(&[
        CHATS[0],
        CHATS[1],
        CHATS[2],
        CHATS[3],
        ("e", "rapor", 3),
        ("f", "rapor", 2),
    ]);
    let keys: Vec<_> = a.library.rows[1..].iter().map(|r| r.key.clone()).collect();
    let now = time::now();
    a.notes.put_away(&keys[0], Some(now - 5));
    a.notes.put_away(&keys[3], Some(now - 10));
    let before = a.notes.clone();
    let _ = a.put_all_away(keys);
    assert_eq!(a.rows.last(), Some(&ArchiveRow::Shelf(5)));
    Window::new().click(&mut a, "Geri al");
    assert_eq!(a.notes, before);
    assert_eq!(a.rows.last(), Some(&ArchiveRow::Shelf(2)));
}

#[test]
fn old_chats_are_put_away_at_once() {
    let mut a = app(&CHATS);
    assert_eq!(a.old_chats(), [a.library.rows[3].key.clone()]);
    a.prefs.pinned.push(a.library.rows[3].key.clone());
    assert!(a.old_chats().is_empty());
    a.prefs.pinned.clear();
    let _ = a.update(Act::PutOldAway.into());
    assert!(a.old_chats().is_empty());
    assert_eq!(a.rows.last(), Some(&ArchiveRow::Shelf(1)));
}

#[test]
fn the_list_stands_by_project_when_the_user_wants_it() {
    let mut a = app(&CHATS);
    let _ = a.update(Act::Group(true).into());
    assert!(a.prefs.grouped);
    let texts = |a: &App| Window::new().texts(a);
    let shown = texts(&a);
    let at = |what: &str| shown.iter().position(|t| t == what).unwrap();
    assert!(at("kargo") < at("Sohbet a") && at("Sohbet c") < at("rapor"));
    assert!(at("rapor") < at("Sohbet b") && at("Sohbet b") < at("Sohbet d"));
    // Under its project a chat tells its assistant instead of the project again.
    assert_eq!(shown.iter().filter(|t| *t == "rapor").count(), 1);
    let _ = a.update(Act::Fold("/isler/rapor".into()).into());
    assert_eq!(a.prefs.folded, [PathBuf::from("/isler/rapor")]);
    let shown = texts(&a);
    assert!(shown.iter().any(|t| t == "rapor") && !shown.iter().any(|t| t == "Sohbet b"));
    let _ = a.update(Act::Fold("/isler/rapor".into()).into());
    assert!(a.prefs.folded.is_empty());
    // A list of one project has nothing to group.
    let _ = a.update(Msg::Only(Some("/isler/rapor".into())));
    assert!(!a.rows.iter().any(|r| matches!(r, ArchiveRow::Project(_))));
}

#[test]
fn the_narrowest_sidebar_keeps_the_folder_button_beside_a_long_name() {
    use iced::{Event, Point, mouse};
    let long = "çalışma-alanı-".repeat(12);
    let mut a = app(&[("a", &long, 0)]);
    a.prefs.left = 216.;
    let mut w = Window::new();
    let y = w.spot(&a, "Tüm projeler").unwrap().center().y;
    a.prefs.scope = Some(PathBuf::from("/isler").join(&long));
    a.arrange();
    let at = Point::new(a.prefs.left - 30., y);
    let mut click = |button| {
        let event = Event::Mouse(button);
        w.send(&a, &event, mouse::Cursor::Available(at))
    };
    click(mouse::Event::ButtonPressed(mouse::Button::Left));
    assert!(
        click(mouse::Event::ButtonReleased(mouse::Button::Left))
            .iter()
            .any(|msg| matches!(msg, Msg::Choose))
    );
}

#[test]
fn the_current_chat_stays_aligned_and_status_clicks_open_the_chat() {
    use iced::{Event, Point, mouse};
    let mut a = app(&[("a", "kargo", 0), ("b", "rapor", 0)]);
    a.prefs.left = 216.;
    let mut w = Window::new();
    let current = w.spot(&a, "Sohbet a").unwrap();
    let other = w.spot(&a, "Sohbet b").unwrap();
    assert_eq!(current.x, other.x);
    assert_eq!(current.width, other.width);
    assert!((other.y - current.y - crate::layout::CARD).abs() < 1.);
    // The right end of the second line is below the hover controls.
    let at = Point::new(a.prefs.left - 42., other.y + 29.);
    let mut messages = Vec::new();
    for event in [
        mouse::Event::CursorMoved { position: at },
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        messages.extend(w.send(&a, &Event::Mouse(event), mouse::Cursor::Available(at)));
    }
    assert!(messages.iter().any(|m| matches!(m, Msg::Open(1))));
}

#[test]
fn a_row_under_the_pointer_has_buttons_for_the_pin_and_the_archive() {
    use iced::{Event, Point, mouse};
    let mut a = app(&CHATS);
    let c_key = a.library.rows[2].key.clone();
    // Everything that a press on the row does, from its left to its right.
    let presses = |a: &App, title: &str| {
        let mut w = Window::new();
        let at = w.spot(a, title).unwrap().center();
        let mut told = Vec::new();
        for x in (60..320).step_by(8) {
            let over = mouse::Cursor::Available(Point::new(x as f32, at.y));
            let events = [
                mouse::Event::CursorMoved {
                    position: Point::new(x as f32, at.y),
                },
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ];
            for event in events {
                for msg in w.send(a, &Event::Mouse(event), over) {
                    if let Msg::Act(act) = msg {
                        told.push(act)
                    }
                }
            }
        }
        told
    };
    let told = presses(&a, "Sohbet c");
    assert!(told.iter().any(|m| matches!(m, Act::Pin(k) if *k == c_key)));
    assert!(told.iter().any(|m| matches!(m, Act::PutAway(_))));
    let _ = a.update(Act::Pin(c_key.clone()).into());
    assert_eq!(a.prefs.pinned, std::slice::from_ref(&c_key));
    assert!(Window::new().texts(&a).iter().any(|t| t == "Sabitlenenler"));
    let _ = a.update(Act::Pin(c_key).into());
    assert!(a.prefs.pinned.is_empty());
    // What works is not put away.
    a.tab().busy = true;
    let told = presses(&a, "Sohbet a");
    assert!(told.iter().any(|m| matches!(m, Act::Pin(_))));
    assert!(!told.iter().any(|m| matches!(m, Act::PutAway(_))));
}

#[test]
fn session_index_preserves_first_match_across_fifty_thousand_records() {
    let mut a = app(&CHATS);
    let base = a.library.rows[0].clone();
    let mut rows = Vec::new();
    for i in 0..50_000 {
        let mut row = base.clone();
        row.chat.id = Some(i.to_string());
        rows.push(row);
    }
    a.library = Arc::new(Library {
        rows,
        ..Default::default()
    });
    for i in 0..100 {
        let chat = a.library.rows[49_999 - i].chat.clone();
        if i == 0 {
            a.tab().chat = chat;
        } else {
            a.tabs.push(Tab::new(i as u64 + 1, chat, i.to_string()));
        }
    }
    let mut comparisons = 0;
    let expected: Vec<_> = a
        .tabs
        .iter()
        .map(|t| {
            a.library.rows.iter().position(|r| {
                comparisons += 1;
                t.matches(&r.chat)
            })
        })
        .collect();
    assert_eq!(a.tab_records(), expected);
    assert!(comparisons > 4_900_000);
}
