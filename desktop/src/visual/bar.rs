//! Pictures of the bar that Ortak draws on Windows. Never compiled into the shipped app.
use super::{
    desk,
    showcase::{Scene, scene},
};
use crate::{
    app::{App, Msg, Tab},
    titlebar::Act,
};
use iced::Size;

fn barred(app: &mut App) {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    if !app.extra.bar.on {
        let size = Size::new(app.width, app.height);
        app.extra.bar.on = true;
        let _ = app.update(Msg::Size(size));
    }
    desk::home(app);
    let full = |t: &Tab| t.ssh.is_none() && t.docs.len() > 1;
    app.active = app.tabs.iter().position(full).unwrap_or(app.active);
    app.left = app.width >= 990.;
}
pub(super) const SCENES: &[Scene] = &[
    scene("show-bar", |app| {
        barred(app);
        iced::Task::none()
    }),
    scene("show-bar-file", |app| {
        barred(app);
        app.update(Act::Open(0).into())
    }),
    scene("show-bar-view", |app| {
        barred(app);
        app.update(Act::Open(2).into())
    }),
    scene("show-bar-settings", |app| {
        barred(app);
        app.update(Msg::Do(crate::shortcuts::Do::Settings))
    }),
];
