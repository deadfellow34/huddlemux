//! Pictures of every step of the welcome page, of its note and its rows in the settings.
//! HUDDLEMUX_FROM=show-welcome begins here.
use super::*;
use crate::{
    app::SettingsTab,
    probes::Probes,
    storage::Act as Old,
    visual::showcase::{Scene, scene},
};
use huddlemux_core::{
    chat::Chat,
    connection::{Connection, Profile},
    mode::Mode,
    storage::State,
    time,
};
use iced::widget::{scrollable::AbsoluteOffset, text_editor::Content};

fn found(app: &mut App) {
    app.diagnostics = Probes::sample("".as_ref(), time::now());
}
/// A computer on which nothing was ever chosen.
fn first(app: &mut App) -> Task<Msg> {
    (app.toast, app.extra.card) = (None, None);
    app.tab().chat.cwd = Default::default();
    found(app);
    app.extra.welcome.start = Start::First;
    go(app, "look")
}
/// Without asking any program on the computer that takes the picture.
fn go(app: &mut App, key: &str) -> Task<Msg> {
    app.extra.welcome.step = Some(0);
    app.diagnostics = Probes::default();
    let _ = app.welcome_act(Act::Go(steps::at(key)));
    found(app);
    iced::widget::operation::scroll_to(frame::BODY, AbsoluteOffset { x: 0., y: 0. })
}
fn old(app: &mut App, place: String, days: u32, count: usize) {
    let state = State {
        days,
        folder: Some((8 << 30, count)),
        soon: 15,
        ..State::default()
    };
    let _ = app.storage_act(Old::Told(place, Ok(state)));
}
fn office(app: &mut App) {
    app.far("Ofis", "/srv/proje".into());
    for link in app.ssh.links.values_mut() {
        link.features.extend([
            huddlemux_core::storage::FEATURE.into(),
            huddlemux_core::subagents::FEATURE.into(),
            huddlemux_core::hands::FEATURE.into(),
        ])
    }
}
fn begins(app: &mut App, mode: Mode) {
    let begin = app.prefs.fix(true).with_partner(Connection::Claude);
    let begin = begin.with_choice(Connection::Claude, Some("opus".into()), Some("high".into()));
    app.prefs.begin = begin.with_mode(mode);
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-welcome", first),
    scene("show-welcome-assistants", |app| go(app, "assistants")),
    scene("show-welcome-none", |app| {
        let task = go(app, "assistants");
        app.diagnostics = Probes::none("".as_ref());
        task
    }),
    scene("show-welcome-model", |app| go(app, "model")),
    scene("show-welcome-fixed", |app| {
        begins(app, Mode::Provider);
        go(app, "model")
    }),
    scene("show-welcome-mode", |app| go(app, "mode")),
    scene("show-welcome-auto", |app| {
        begins(app, Mode::Auto);
        go(app, "mode")
    }),
    scene("show-welcome-full", |app| app.welcome_act(Act::Full(None))),
    scene("show-welcome-agents", |app| {
        app.extra.card = None;
        go(app, "agents")
    }),
    scene("show-welcome-chats", |app| {
        let task = go(app, "chats");
        old(app, String::new(), 30, 1240);
        task
    }),
    scene("show-welcome-chats-far", |app| {
        office(app);
        let there = app.storage_names().pop().map(|(id, _)| id);
        let there = there.unwrap_or_default();
        old(app, there.clone(), 90, 3120);
        app.extra.welcome.place = Some(there);
        Task::none()
    }),
    scene("show-welcome-daily", |app| go(app, "daily")),
    scene("show-welcome-end", |app| {
        let chat = Chat::at(Connection::Claude, Default::default(), None).expect("a chat");
        let _ = app.new_tab(chat, String::new());
        go(app, "end")
    }),
    scene("show-welcome-again", |app| {
        app.extra.welcome.step = None;
        app.welcome_act(Act::Open)
    }),
    scene("show-welcome-note", |app| {
        let _ = app.welcome_act(Act::Close);
        app.extra.welcome.start = Start::Updated;
        (app.ready, app.focused) = (true, true);
        app.welcome_note()
    }),
    scene("show-welcome-setting", |app| {
        app.toast = None;
        app.update(Msg::Preferences(SettingsTab::General))
    }),
    scene("show-begin-settings", |app| {
        app.update(Msg::Preferences(SettingsTab::Chat))
    }),
    scene("show-begin-full", |app| {
        app.page = Page::Chat;
        let begin = app.prefs.begin.clone().with_mode(Mode::Full);
        let _ = app.update(begin.into());
        app.tab().chat.cwd = std::env::temp_dir();
        app.tab().draft = Content::with_text("Testleri çalıştır ve bozulanı düzelt");
        // As a press on the arrow does. No program is started here.
        app.asks_first();
        Task::none()
    }),
    scene("show-begin-line", |app| {
        app.tab().rights.asks = false;
        let begin = app.prefs.begin.clone().with_mode(Mode::Auto);
        let _ = app.update(begin.into());
        let _ = app.update(Msg::New(Connection::LocalAcp(Profile::Antigravity)));
        Task::none()
    }),
];
