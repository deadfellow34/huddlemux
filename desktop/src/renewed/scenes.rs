//! Pictures of a message that waits for the quota, and of the question after a
//! sleep. Never compiled into the shipped app.
use super::{Act, Due};
use crate::{
    app::{App, Msg},
    visual::{
        desk,
        showcase::{Scene, scene},
    },
};
use huddlemux_core::{
    allowance,
    connection::Connection,
    failure::{Failure, Kind},
    json, time,
};
use iced::Task;

/// The last message of the first chat failed, two hours before the quota is there
/// again.
pub(crate) fn full(app: &mut App) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    desk::home(app);
    let claude = |t: &crate::app::Tab| {
        t.ssh.is_none() && !t.docs.is_empty() && t.chat.connection == Connection::Claude
    };
    app.active = app.tabs.iter().position(claude).unwrap_or(app.active);
    app.left = app.width >= 990.;
    let now = time::now();
    let limits = format!(
        r#"{{"rate_limits":{{"limits":[{{"kind":"session","percent":100,"window_minutes":300,"resets_at":{}}},{{"kind":"weekly_all","percent":61,"resets_at":{}}}]}}}}"#,
        now + 2 * 3600,
        now + 4 * time::DAY
    );
    let limits = json::parse(limits.as_bytes()).unwrap();
    let t = app.tab();
    t.followups = Default::default();
    t.limits = allowance::claude_report(&limits, now);
    t.turn += 1;
    t.begin_attempt("Aynı düzeltmeyi listeleme ekranına da uygula.".into(), None);
    let a = t.attempt().unwrap();
    a.failure = Some(Failure::of(Kind::Quota));
    a.finish(true, false, false);
    (t.busy, t.response) = (false, None);
    app.filter();
    app.update(Msg::Latest)
}

pub const SCENES: &[Scene] = &[
    scene("show-quota-full", full),
    scene("show-quota-waits", |app| {
        let id = app.current().id;
        app.update(Act::Wait(id).into())
    }),
    scene("show-quota-close", |app| {
        let id = app.current().id;
        app.update(Msg::Close(id))
    }),
    scene("show-quota-missed", |app| {
        app.ask_answer(false);
        let t = app.tab();
        t.due = t.due.map(|due| Due {
            missed: true,
            ..due
        });
        Task::none()
    }),
];
