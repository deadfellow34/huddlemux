//! Pictures of single settings in the palette, of the row that one leads to, and of the
//! page where a command gets other keys. Then the menu of a chat with a window of its own.
use super::{
    desk,
    showcase::{Scene, scene},
};
use crate::{
    alone::{Act, Found},
    app::{App, Msg, Popup, SettingsTab},
    palette::{Level, Move},
    shortcuts::{Change, Do, Press},
};
use iced::{
    Task,
    keyboard::{Key, Modifiers},
};

fn typed(app: &mut App, words: &str) -> Task<Msg> {
    app.toast = None;
    desk::home(app);
    app.update(Move::Open(Level::All, words.into()).into())
}
/// This key with Ctrl, for the row that waits.
fn press(app: &mut App, key: &str) -> Task<Msg> {
    let key = Key::Character(key.into());
    let press = Press {
        typed: key.clone(),
        key,
        held: Modifiers::COMMAND,
    };
    app.update(Change::Pressed(Box::new(press)).into())
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-palette-settings", |app| typed(app, "yazı")),
    scene("show-setting-marked", |app| {
        let _ = typed(app, "saatleri göster");
        app.update(Move::Enter.into())
    }),
    scene("show-keys-wait", |app| {
        let _ = app.update(Msg::Preferences(SettingsTab::Keys));
        app.update(Change::Ask(Do::Model).into())
    }),
    scene("show-keys-no", |app| press(app, "f")),
    scene("show-keys-own", |app| {
        let _ = press(app, "m");
        let _ = app.update(Change::Ask(Do::Changes).into());
        press(app, "ş")
    }),
    scene("show-alone", |app| {
        let _ = app.update(Msg::SettingsDone);
        app.toast = None;
        desk::home(app);
        app.update(Msg::Popup(Some(Popup::Chat)))
    }),
    scene("show-alone-not", |app| {
        app.tab().busy = true;
        app.update(Msg::Popup(Some(Popup::Row(
            Some(app.current().id),
            None,
            120,
        ))))
    }),
    scene("show-alone-fails", |app| {
        app.tab().busy = false;
        let which = app.this_chat();
        let Some(key) = app.key_of(which) else {
            return Task::none();
        };
        let _ = app.update(Act::Open(which).into());
        let _ = app.update(Act::Called(key.clone(), Found::None).into());
        let _ = app.update(Act::Sent(key, Err("Çıkış kodu 7.".into())).into());
        app.left = true;
        app.update(Msg::Latest)
    }),
];
