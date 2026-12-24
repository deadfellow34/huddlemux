//! Pictures of what the settings say about the icon beside the clock and the key.
//! Never compiled into the shipped app.
use super::{Event, Outside, summon::Key, summon::Refused};
use crate::{
    app::{Msg, SettingsTab},
    preferences::Set,
    visual::showcase::{Scene, scene},
};

pub(crate) const SCENES: &[Scene] = &[
    scene("show-tray-setting", |app| {
        app.keep.trouble.clear();
        app.update(Msg::Preferences(SettingsTab::General))
    }),
    scene("show-note-setting", |app| {
        let on = Outside {
            content: true,
            ..Outside::default()
        };
        app.keep.trouble.clear();
        let _ = app.update(Set::Outside(on).into());
        app.update(Msg::Preferences(SettingsTab::General))
    }),
    scene("show-tray-setting-on", |app| {
        let on = Outside {
            stays: true,
            key: Key::WinO,
            ..Outside::default()
        };
        let _ = app.update(Set::Outside(on).into());
        let _ = app.update(Event::Starts(Ok(true)).into());
        app.shell.summon.show(Refused::Taken);
        iced::Task::none()
    }),
    // The key belongs to another window.
    scene("show-key-elsewhere", |app| {
        let on = Outside {
            key: Key::WinO,
            ..Outside::default()
        };
        app.keep.trouble.clear();
        app.shell.summon = Default::default();
        let _ = app.update(Set::Outside(on).into());
        app.update(Msg::Preferences(SettingsTab::General))
    }),
];
