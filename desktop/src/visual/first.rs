//! Pictures of a chat that has not begun, and of one whose messages are elsewhere.
use super::{
    desk::home,
    showcase::{Scene, scene},
};
use crate::{
    app::{App, Msg, missed},
    palette::{Level, Move},
    probes::Probes,
    worker::{Command, Output},
};
use huddlemux_core::{
    allowance,
    connection::Connection,
    failure::{Failure, Kind},
    json,
    model::home as user,
    time,
};
use iced::{Task, widget::text_editor::Content};

/// The chat of the other pictures, with nothing open over it.
fn chat(app: &mut App) {
    home(app);
    app.menu = None;
    app.toast = None;
    let t = app.tab();
    t.side = None;
    t.carry = None;
    t.transfer = None;
}
/// A turn that ended like this.
fn turn(app: &mut App, ask: &str, answer: &str, kind: Kind) {
    let t = app.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(ask.into(), None);
    if !answer.is_empty() {
        t.apply_output(Output::Delta(answer.into()))
    }
    if let Some(a) = t.attempt() {
        a.finish(true, !answer.is_empty(), kind == Kind::Cancelled);
        a.started = Some(time::now() - 74);
        a.ended = Some(time::now());
        a.failure = Some(Failure::of(kind))
    }
    t.busy = false;
    t.response = None
}
/// A new chat with Claude in the project of the other pictures.
fn new(app: &mut App) -> Task<Msg> {
    chat(app);
    let task = app.update(Msg::New(Connection::Claude));
    app.filter();
    task
}
pub(crate) const SCENES: &[Scene] = &[
    // Everything in an answer that can be pressed, beside code that cannot.
    scene("show-names", |app| {
        chat(app);
        let answer = "Eski kodları ayıkladım, ayrıntısı `ESKI-KOD-AYIKLAMA-2026-12-23.md` dosyasında. `src/takip.py:42` ve `tests/test_takip.py` değişti, `HAVUZ_BOYU` aynı kaldı.\n\n- Rapor: /home/deniz/raporlar/hydra-2026-12-22/rapor-h3.md\n- Sayfa: [kargo belgeleri](https://ornek.dev/kargo)\n- Komut: `pytest -q`\n\n| Dosya | Değişiklik |\n|---|---|\n| `src/takip.py` | Boş numara en başta eleniyor |\n| `src/havuz.py` | Yeni dosya |\n\n### `src/havuz.py` ne yapıyor?\n\nBağlantıları açık tutuyor, **`src/takip.py`** da oradan alıyor.";
        turn(app, "Eski kodları ayıkla.", answer, Kind::Cancelled);
        if let Some(a) = app.tab().attempt() {
            a.failure = None
        }
        app.update(Msg::Latest)
    }),
    scene("show-start", |app| {
        let task = new(app);
        let dir = app.current().chat.cwd.clone();
        app.diagnostics = Probes::sample(&dir, time::now());
        let found = vec!["python -m pytest".into()];
        let _ = app.update(crate::tasks::Act::Found(dir, found).into());
        task
    }),
    scene("show-start-mode", |app| {
        app.update(Msg::Menu(crate::app::Menu::Mode))
    }),
    scene("show-start-model", |app| {
        app.update(Msg::Menu(crate::app::Menu::Model))
    }),
    scene("show-start-written", |app| {
        app.menu = None;
        let words = "Teslim edilen kargolar listede görünmeye devam ediyor.";
        app.tab().draft = Content::with_text(words);
        Task::none()
    }),
    scene("show-start-projects", |app| {
        app.tab().draft = Content::new();
        app.update(Move::Open(Level::Projects, String::new()).into())
    }),
    scene("show-start-new", |app| {
        let _ = app.update(Msg::Escape);
        let dir = std::path::PathBuf::from(user().unwrap_or_default());
        let name = "projeler/musteri-destek-paneli-yeni-surum";
        app.update(Msg::Project(Some(dir.join(name))))
    }),
    scene("show-start-first", |app| {
        app.tab().chat.cwd = Default::default();
        Task::none()
    }),
    scene("show-start-free", |app| {
        let place = crate::free::dir().unwrap_or_default();
        app.update(Msg::Project(Some(place)))
    }),
    scene("show-start-carry", |app| {
        chat(app);
        app.tab().chat.cwd = crate::free::dir().unwrap_or_default();
        let _ = app.update(Msg::Project(None));
        app.update(Msg::Popup(Some(crate::app::Popup::Chat)))
    }),
    scene("show-start-drop", |app| {
        let _ = new(app);
        app.tab().chat.cwd = Default::default();
        app.update(crate::pictures::Act::Over(true).into())
    }),
    scene("show-start-bare", |app| {
        let _ = app.update(crate::pictures::Act::Over(false).into());
        let _ = new(app);
        app.tab().chat.cwd = Default::default();
        app.library = Default::default();
        app.prefs.recent.clear();
        app.diagnostics = Default::default();
        app.filter();
        Task::none()
    }),
    scene("show-failed", |app| {
        chat(app);
        let dir = app.current().chat.cwd.clone();
        app.diagnostics = Probes::sample(&dir, time::now());
        let t = app.tab();
        t.chat.connection = Connection::Claude;
        t.state.model = "claude-opus-5-6".into();
        turn(app, "Testleri çalıştır.", "", Kind::Login);
        let started = "Önce bağlantı testlerine bakıyorum.";
        turn(app, "Şimdi dene.", started, Kind::Cancelled);
        let words = "Listede teslim edilenler hâlâ görünüyor, onu da düzelt.";
        turn(
            app,
            words,
            "Süzgeci `src/takip.py` içinde buldum.",
            Kind::Quota,
        );
        app.update(Msg::Latest)
    }),
    scene("show-quota-low", |app| {
        chat(app);
        let now = time::now();
        let reading = format!(
            r#"{{"rateLimitType":"five_hour","utilization":0.92,"resetsAt":{}}}"#,
            now + 3 * 3600 + 640
        );
        let reading = json::parse(reading.as_bytes()).expect("a reading");
        let t = app.tab();
        t.chat.connection = Connection::Claude;
        t.limits = allowance::claude_event(&reading, now);
        t.turn = t.turn.max(1);
        (app.focused, app.toast) = (true, None);
        app.tell_low()
    }),
    scene("show-failed-model", |app| {
        turn(app, "Yeniden dene.", "", Kind::Model);
        let t = app.tab();
        t.state.model = "claude-opus-5-6".into();
        if let Some(a) = t.docs.last_mut().and_then(|d| d.attempt.as_mut()) {
            a.model = "claude-opus-5-6".into();
            a.details = true
        }
        app.update(Msg::Latest)
    }),
    scene("show-older", |app| {
        chat(app);
        let t = app.tab();
        t.end = Some(1);
        t.follow = false;
        // The list counts from its end.
        let top = iced::widget::scrollable::AbsoluteOffset { x: 0., y: 1e6 };
        let order = Command::Open(true);
        app.tab().error = missed(&order).into();
        app.tab().order = Some(order);
        iced::widget::operation::scroll_to(crate::steady::LIST, top)
    }),
    scene("show-elsewhere", |app| {
        let t = app.tab();
        t.error.clear();
        t.end = None;
        t.docs.clear();
        t.reflow();
        t.chat.connection = Connection::LocalAcp(huddlemux_core::connection::Profile::OpenCode);
        t.state.model.clear();
        t.chat.remote = Some("oturum".into());
        t.title = "Fatura şablonu".into();
        Task::none()
    }),
];
