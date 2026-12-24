//! Pictures of what makes a day with many chats easier: the way to those that wait,
//! the list of ones own messages, and what sending does while an answer runs.
use super::{
    desk,
    showcase::{Scene, scene},
};
use crate::{
    app::{App, Msg},
    palette::{Level, Move},
    preferences::Set,
};
use iced::{Task, widget::text_editor::Content};

/// The first chat, with nothing in front of it.
fn home(app: &mut App) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    desk::home(app);
    app.left = app.width >= 990.;
    (app.tab().due, app.tab().end) = (None, None);
    app.update(Msg::Latest)
}
/// Its answer runs and takes directions, and two messages wait.
fn answering(app: &mut App) -> Task<Msg> {
    let task = home(app);
    let t = app.tab();
    t.followups = Default::default();
    t.turn += 1;
    t.busy = true;
    t.start = Some(std::time::Instant::now());
    t.begin_attempt("Aynı düzeltmeyi listeleme ekranına da uygula.".into(), None);
    t.docs
        .last_mut()
        .unwrap()
        .append("Listeleme ekranı aynı bağlantı koduna dayanıyor. Önce onu havuza taşıyorum.");
    for text in [
        "Bitince değişiklikleri kısaca özetle.",
        "Sonra README dosyasına havuz boyutunu ekle.",
    ] {
        t.followups.admit(text.into(), t.turn).unwrap();
    }
    t.followups.show = true;
    t.followups.can_steer = true;
    t.draft = Content::with_text("Testleri de aynı dosyada tut.");
    app.filter();
    Task::batch([task, app.update(Msg::Latest)])
}

pub(super) const SCENES: &[Scene] = &[
    scene("show-steer", answering),
    scene("show-steer-way", |app| {
        let t = app.tab();
        t.on_way("Testleri de aynı dosyada tut.".into(), None);
        t.draft = Content::with_text("Bir de günlük seviyesini denetle.");
        Task::none()
    }),
    scene("show-steer-row", |app| {
        let t = app.tab();
        let row = t.followups.queue.rows()[0].clone();
        t.on_way(row.text, Some(row.id));
        Task::none()
    }),
    scene("show-steer-direct", |app| {
        app.tab().followups.direction = None;
        let direct = vec![Set::Enter(false), Set::Direct(true)];
        app.update(Set::Several(direct).into())
    }),
    scene("show-settings-typing", |app| {
        app.update(Msg::Preferences(crate::app::SettingsTab::Chat))
    }),
    scene("show-own", |app| {
        let plain = vec![Set::Enter(true), Set::Direct(false)];
        let _ = app.update(Set::Several(plain).into());
        let _ = home(app);
        let t = app.tab();
        (t.busy, t.response, t.followups) = (false, None, Default::default());
        t.draft = Content::new();
        app.update(Move::Open(Level::Own, String::new()).into())
    }),
    scene("show-own-part", |app| {
        app.tab().end = Some(4096);
        app.refill();
        Task::none()
    }),
    scene("show-calls", |app| {
        let task = home(app);
        app.left = false;
        let here = app.current().id;
        let others = app.tabs.iter_mut().filter(|t| t.id != here);
        for (key, t) in others.take(2).enumerate() {
            let input = r#"{"command":"pytest -q"}"#.to_owned();
            let ask =
                crate::worker::Request::new(t.id, t.turn, 90 + key as u64, "Bash".into(), input);
            t.pending = vec![ask]
        }
        app.filter();
        task
    }),
];
