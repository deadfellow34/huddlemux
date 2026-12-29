use super::*;
use crate::install::EnvInfo;

fn ready() -> App {
    let mut app = App::default();
    let _ = app::pressed(&mut app, Action::EnvReady(EnvInfo::default()));
    app
}
fn all(app: &mut App, keys: &[Key]) {
    for key in keys {
        let _ = press(app, *key);
    }
}

#[test]
fn nothing_can_be_pressed_before_the_computer_is_known() {
    let mut app = App::default();
    assert!(stops(&app).is_empty());
    all(&mut app, &[Key::Next, Key::Enter, Key::Space]);
    assert!(app.work.is_none() && app.focus.is_none());
}

#[test]
fn tab_walks_through_what_is_there_and_back() {
    let mut app = ready();
    assert_eq!(stops(&app), [Control::Options, Control::Primary]);
    all(&mut app, &[Key::Next]);
    assert_eq!(app.focus, Some(Control::Options));
    all(&mut app, &[Key::Before]);
    assert_eq!(app.focus, Some(Control::Primary));
    all(&mut app, &[Key::Next, Key::Space, Key::Next, Key::Next]);
    // The options are open now, and their list comes first.
    assert!(app.options);
    assert_eq!(app.focus, Some(Control::Modes));
}

#[test]
fn the_arrows_choose_in_the_list_and_the_space_bar_ticks() {
    let mut app = ready();
    app.options = true;
    all(&mut app, &[Key::Down]);
    assert_eq!(app.mode, Mode::Both);
    all(&mut app, &[Key::Next, Key::Up]);
    assert_eq!(app.mode, Mode::Remove);
    // What does not belong to the mode is not walked through either.
    assert!(!stops(&app).contains(&Control::Folders));
    all(
        &mut app,
        &[Key::Down, Key::Next, Key::Space, Key::Next, Key::Space],
    );
    assert_eq!(app.mode, Mode::Both);
    assert!(!app.folders && !app.opens);
}

#[test]
fn escape_closes_what_is_open_first() {
    let mut app = ready();
    app.options = true;
    app.focus = Some(Control::Folders);
    all(&mut app, &[Key::Escape]);
    assert!(!app.options);
    // The place that had the focus is gone, so Tab begins anew.
    all(&mut app, &[Key::Next]);
    assert_eq!(app.focus, Some(Control::Options));
}

#[test]
fn a_key_that_is_held_down_presses_once() {
    let enter = keyboard::Key::Named(Named::Enter);
    let read = |modifiers, repeat| Key::read(&enter, modifiers, repeat);
    assert_eq!(read(Modifiers::empty(), false), Some(Key::Enter));
    assert_eq!(read(Modifiers::empty(), true), None);
    assert_eq!(read(Modifiers::CTRL, false), None);
}
