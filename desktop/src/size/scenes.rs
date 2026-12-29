//! Pictures of the card of `/context`, for each assistant and each of its answers.
use super::{Act, State};
use crate::{
    app::{App, Msg, SettingsTab},
    preferences::Set,
    visual::showcase::{Scene, scene},
};
use huddlemux_core::{
    catalog::Catalog,
    connection::{Connection, Profile},
    context_size::Size,
};
use iced::{Task, widget::text_editor::Content};
use std::{path::Path, sync::Arc};

const MODELS: &str = r#"{"models":[{"slug":"gpt-6.3-astra","visibility":"list","context_window":272000,"max_context_window":872000,"effective_context_window_percent":95,"supported_reasoning_levels":[{"effort":"low"},{"effort":"high"}]}]}"#;

/// The chat in front belongs to this assistant and holds so much.
fn chat(app: &mut App, conn: Connection, model: &str, used: u64, all: u64) {
    crate::visual::desk::home(app);
    let dir = std::env::temp_dir().join(format!("huddlemux-size-scene-{}", std::process::id()));
    let written = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join("models_cache.json"), MODELS));
    if let Err(e) = written {
        println!("size scenes: no models: {e}")
    }
    let library = Arc::make_mut(&mut app.library);
    library.catalog = Arc::new(Catalog::from_homes(&dir, Path::new("/nirgends")));
    let _ = std::fs::remove_dir_all(&dir);
    (app.toast, app.extra.card, app.menu) = (None, None, None);
    app.prefs.context_sizes = Default::default();
    let t = app.tab();
    (t.size, t.busy) = (State::default(), false);
    t.chat.connection = conn;
    t.chat.model = Some(model.to_owned()).filter(|m| !m.is_empty());
    t.state.model = model.into();
    (t.state.context, t.state.capacity) = (Some(used), Some(all));
    t.state.measured = Some(1);
    t.draft = Content::new()
}
fn codex(app: &mut App) {
    chat(app, Connection::Codex, "gpt-6.3-astra", 186_000, 258_400)
}
fn acts(app: &mut App, acts: impl IntoIterator<Item = Act>) -> Task<Msg> {
    let open = app.slash("/context");
    let id = app.current().id;
    let acts = acts.into_iter();
    let done: Vec<_> = acts
        .map(|act| app.update(Msg::ContextSize(id, act)))
        .collect();
    Task::batch([open, Task::batch(done)])
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-size-codex", |app| {
        codex(app);
        acts(app, [])
    }),
    scene("show-size-codex-picked", |app| {
        codex(app);
        acts(app, [Act::Pick(Size::Largest), Act::Usual(true)])
    }),
    scene("show-size-codex-ask", |app| {
        codex(app);
        acts(app, [Act::Type("128k".into()), Act::Enter])
    }),
    scene("show-size-codex-excerpts", |app| {
        codex(app);
        let open = acts(app, []);
        Task::batch([open, app.suite_act(crate::suite::Act::CtxTab(2))])
    }),
    scene("show-size-claude", |app| {
        chat(app, Connection::Claude, "opus", 312_000, 1_000_000);
        acts(app, [Act::Pick(Size::Tokens(600_000))])
    }),
    scene("show-size-agy", |app| {
        let agy = Connection::LocalAcp(Profile::Antigravity);
        chat(app, agy, "", 212_000, 1_000_000);
        acts(app, [])
    }),
    scene("show-size-suggestions", |app| {
        codex(app);
        app.tab().draft = Content::with_text("/context ");
        crate::app::focus()
    }),
    scene("show-size-settings", |app| {
        codex(app);
        let set = app.update(Set::ContextSize(Connection::Codex, Size::Largest).into());
        let goal = crate::preferences::Goal {
            tab: SettingsTab::Chat,
            title: "Codex bağlam boyutu".into(),
        };
        Task::batch([set, app.update(Msg::Setting(goal))])
    }),
];
