use super::*;
use crate::testing::{WINDOW, Window};
use iced::{Event, mouse};

fn barred() -> App {
    let mut a = App::new().0;
    a.extra.bar.on = true;
    let _ = a.update(Msg::Size(WINDOW));
    a
}
fn sees(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t == words)
}
#[test]
fn every_command_of_the_menus_exists_once() {
    let a = barred();
    let all = a.bar_items();
    let mut seen = Vec::new();
    for title in MENUS
        .iter()
        .flat_map(|(_, groups)| groups.iter())
        .flat_map(|g| g.iter())
    {
        let found = all.iter().filter(|item| item.title == *title).count();
        assert_eq!(found, 1, "{title}");
        assert!(!seen.contains(title), "{title}");
        seen.push(title)
    }
}
#[test]
fn the_page_begins_below_the_bar_and_the_window_keeps_its_size() {
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(WINDOW));
    assert_eq!((a.height, a.window_size()), (WINDOW.height, WINDOW));
    assert!(!sees(&a, "Dosya"));
    let a = barred();
    assert_eq!((a.height, a.window_size()), (WINDOW.height - HIGH, WINDOW));
    assert!(sees(&a, "Dosya") && sees(&a, "Yardım"));
    let part = Rectangle::new((10., 100.).into(), (5., 5.).into());
    assert_eq!(a.in_page(part).y, 100. - HIGH);
}
#[test]
fn a_menu_opens_under_its_name_and_does_what_it_says() {
    let mut a = barred();
    let mut w = Window::new();
    let task = a.update(Act::Open(2).into());
    let _ = w.texts(&a);
    drop(task);
    let at = w.place(&a, "bar-view").expect("its name");
    assert!(at.x > 100. && at.y < HIGH);
    let _ = a.update(Act::At(Some(at)).into());
    assert!(sees(&a, "Tema değiştir…") && !sees(&a, "Klasör aç…"));
    // The pointer goes along the names.
    let _ = a.update(Act::Over(0).into());
    let _ = a.update(Act::At(Some(at)).into());
    assert!(sees(&a, "Klasör aç…") && !sees(&a, "Tema değiştir…"));
    let _ = a.update(Msg::Escape);
    assert!(!a.bar_open());
    // Without an open menu, the pointer opens none.
    let _ = a.update(Act::Over(1).into());
    assert!(!a.bar_open());
    let _ = a.update(Act::Open(0).into());
    let _ = a.update(Act::Run(Box::new(Msg::Do(Do::Settings))).into());
    assert!(!a.bar_open() && a.settings_open());
    let _ = a.update(Act::Open(0).into());
    assert!(!a.bar_open(), "the settings stand in front");
    // A field that lets go of the caret does not leave the page as well.
    let mild = Msg::Mild(Box::new(Msg::Shortcut(Box::new(Msg::Escape))));
    let _ = a.update(mild);
    assert!(a.settings_open());
    let _ = a.update(Msg::Escape);
    assert!(!a.settings_open());
}
#[test]
fn the_way_back_knows_the_chats_that_were_open() {
    let mut a = barred();
    let first = a.current().id;
    a.tab().title = "Bir".into();
    a.tab().chat.id = Some("bir".into());
    let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
    let second = a.current().id;
    if second == first {
        // The empty chat is used again; a second one is put beside it.
        a.serial += 1;
        let tab = crate::app::Tab::new(a.serial, a.current().chat.clone(), "İki".into());
        a.tabs.push(tab);
        let id = a.serial;
        let _ = a.update(Msg::Focus(id));
    }
    let second = a.current().id;
    assert_ne!(first, second);
    assert!(a.on_trail(false).is_none());
    let _ = a.update(Act::Go(true).into());
    assert_eq!(a.current().id, first);
    let _ = a.update(Act::Go(false).into());
    assert_eq!(a.current().id, second);
    // One that was closed is left out.
    a.tabs.retain(|t| t.id != first);
    a.active = 0;
    assert!(a.on_trail(true).is_none())
}
#[test]
fn the_free_part_moves_the_window_and_the_edges_change_its_size() {
    let a = barred();
    let mut w = Window::new();
    let _ = w.texts(&a);
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let mut at = |x: f32, y: f32| w.send(&a, &press, mouse::Cursor::Available((x, y).into()));
    let bar = |msgs: &[Msg]| match msgs {
        [Msg::Extra(extra::Act::Bar(act))] => format!("{act:?}"),
        other => format!("{other:?}"),
    };
    assert_eq!(bar(&at(WINDOW.width * 0.6, 20.)), "Drag");
    assert_eq!(bar(&at(WINDOW.width * 0.6, 1.)), "Resize(North)");
    assert_eq!(bar(&at(1., 300.)), "Resize(West)");
    assert_eq!(
        bar(&at(WINDOW.width - 2., WINDOW.height - 2.)),
        "Resize(SouthEast)"
    );
    let mut a = barred();
    let _ = a.update(Act::Filled(true).into());
    let mut w = Window::new();
    let _ = w.texts(&a);
    let msgs = w.send(&a, &press, mouse::Cursor::Available((1., 300.).into()));
    assert!(!bar(&msgs).contains("Resize"), "it fills the screen")
}
