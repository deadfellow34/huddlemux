//! Pictures of the search in the settings and of the page “Genel”.
//! HUDDLEMUX_FROM=show-settings-search begins here.
use super::Act;
use crate::{
    app::{Msg, SettingsTab},
    visual::showcase::{Scene, scene},
};

pub(crate) const SCENES: &[Scene] = &[
    scene("show-settings-search", |app| {
        app.extra.card = None;
        app.toast = None;
        let _ = app.update(Msg::Preferences(SettingsTab::General));
        app.update(Act::Typed("bildirim".into()).into())
    }),
    scene("show-settings-search-english", |app| {
        let _ = app.update(Act::Typed("dark".into()).into());
        app.update(Act::Step(true).into())
    }),
    scene("show-settings-search-none", |app| {
        app.update(Act::Typed("qxzv".into()).into())
    }),
    scene("show-settings-search-row", |app| {
        let _ = app.update(Act::Typed("geçişler".into()).into());
        app.update(Act::Enter.into())
    }),
    scene("show-general", |app| {
        app.update(Msg::Preferences(SettingsTab::General))
    }),
    scene("show-general-end", |_| {
        iced::widget::operation::snap_to_end(crate::preferences::PREFERENCES)
    }),
];
