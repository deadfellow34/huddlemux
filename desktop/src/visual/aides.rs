//! Pictures of the sheet with what one sub-agent did: while it works, when it is done,
//! of Codex, which keeps the task to itself, and without a log.
use super::{
    desk,
    showcase::{Scene, scene},
};
use crate::{
    aide::{Act, Seen},
    app::{App, Menu, Msg, SettingsTab},
    preferences::Set,
    worker::Handle,
};
use huddlemux_core::{
    agents::Roster,
    archive::story::{Entry, Part},
    connection::Connection,
    hands::{By, Choice},
    json,
    model::Provider,
    time,
};
use iced::Task;
use std::sync::Arc;

const TASK: &str = "Kargo paketini incele. Yalnız src/kargo ve tests/kargo_test.py dosyalarına bak.\n\nŞunları ara:\n- Aynı işi yapan işlevler\n- Bağlantıyı kapatmadan dönen yollar\n- Testi olmayan hata durumları\n\nHiçbir dosyayı değiştirme. Bulduklarını önem sırasıyla, dosya ve satırıyla yaz.";
const LOOKS: &str = "Önce paketin giriş noktalarını okuyorum, sonra testlerle karşılaştıracağım.";
const FOUND: &str = "Bağlantı `getir()` içinde iki yerde kapanmadan dönüyor. Test yalnız başarılı yolu deniyor, onu doğruluyorum.";
const ANSWER: &str = "Kargo paketinde üç sorun var:\n\n1. **Kapanmayan bağlantı:** `src/kargo/sorgu.py:42` zaman aşımında bağlantıyı havuza geri vermiyor.\n2. **Yinelenen işlev:** `durum_oku` ile `durum_getir` aynı sorguyu yapıyor, ikincisi kullanılmıyor.\n3. **Eksik test:** Boş yanıt hiçbir testte yok.\n\nİlkini düzeltmek yeterli:\n\n```python\nwith havuz.baglan() as baglanti:\n    return sorgula(baglanti, kod)\n```";

/// Three sub-agents of the first chat, of which the second one is `status`.
fn crew(app: &mut App, connection: Connection, status: &str) -> u64 {
    let mut r = Roster::default();
    let mut tell = |line: String| r.claude(&json::parse(line.as_bytes()).unwrap());
    let all = [
        ("a1", "Ödeme paketini incele", "completed", 48_000, 12),
        ("a2", "Kargo paketini incele", status, 61_000, 7),
        ("a3", "Rapor paketini incele", "completed", 34_000, 5),
    ];
    for (id, title, status, ms, tools) in all {
        let about = format!(
            r#""task_id":"{id}","usage":{{"total_tokens":18400,"tool_uses":{tools},"duration_ms":{ms}}}"#
        );
        tell(format!(
            r#"{{"type":"system","subtype":"task_started",{about},"task_type":"local_agent","subagent_type":"Explore","description":"{title}"}}"#
        ));
        tell(format!(
            r#"{{"type":"system","subtype":"task_notification",{about},"status":"{status}","summary":"src/kargo dizinini okudu"}}"#
        ));
    }
    for row in &mut r.rows {
        row.model = "claude-haiku-5-5".into()
    }
    let t = app.tab();
    t.chat.connection = connection;
    t.worker = Some(Handle::still());
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(
        "Üç paketi paralel incele, sonra ortak sorunları listele.".into(),
        None,
    );
    t.docs.last_mut().unwrap().agents(r.rows);
    t.attempt().unwrap().roster_open = true;
    t.turn
}
fn open(app: &mut App, connection: Connection, status: &str, seen: Seen) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    desk::home(app);
    app.left = app.width >= 990.;
    let turn = crew(app, connection, status);
    app.filter();
    let opened = app.update(Act::Open(turn, 2).into());
    let t = app.current();
    let serial = t.aides.open.as_ref().unwrap().serial();
    let _ = app.update(Act::Told(t.id, serial, Arc::new(seen)).into());
    opened
}
/// Claude Code leads and Codex does the work.
fn hired(app: &mut App) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    desk::home(app);
    app.left = app.width >= 990.;
    crew(app, Connection::Claude, "running");
    app.tab().hands = Some(By::Codex);
    for row in &mut app.tab().attempt().unwrap().agents {
        row.by = Some(Provider::Codex);
        (row.model, row.effort) = ("gpt-6-luna".into(), "high".into());
    }
    app.filter();
    app.update(Msg::Latest)
}
fn entry(user: bool, ago: i64, part: Part) -> Entry {
    Entry {
        user,
        part,
        at: Some(time::now() - ago),
        pictures: 0,
        sent: Vec::new(),
        mark: None,
    }
}
fn step(id: &str, kind: &str, input: &str, status: &str) -> Part {
    Part::Step(Box::new(huddlemux_core::stream::Tool {
        id: id.into(),
        kind: kind.into(),
        status: status.into(),
        input: input.into(),
        detail: input.into(),
        output: if kind == "Bash" {
            "4 passed in 1.20s".into()
        } else {
            String::new()
        },
        ..Default::default()
    }))
}
/// What a sub-agent did, as far as it has come.
fn story(done: bool, task: bool) -> Seen {
    let ok = "Tamamlandı";
    let said = |ago, text: &str| entry(false, ago, Part::Text(text.into()));
    let did = |ago, step| entry(false, ago, step);
    let mut entries = vec![
        entry(true, 61, Part::Text(TASK.into())),
        entry(
            false,
            60,
            Part::Thought("Üç dosya var. Bağlantıyı açan yer sorgu.py olmalı.".into()),
        ),
        said(58, LOOKS),
        did(56, step("1", "Glob", "src/kargo/**/*.py", ok)),
        did(54, step("2", "Read", "src/kargo/sorgu.py", ok)),
        did(50, step("3", "Read", "src/kargo/durum.py", ok)),
        did(46, step("4", "Grep", "baglan\\(", ok)),
        did(40, step("5", "Read", "tests/kargo_test.py", ok)),
        did(36, step("6", "Read", "src/kargo/hata.py", ok)),
        said(24, FOUND),
    ];
    let status = if done { ok } else { "Çalışıyor" };
    entries.push(did(
        12,
        step("7", "Bash", "pytest -q tests/kargo_test.py", status),
    ));
    if done {
        entries.push(said(2, ANSWER))
    }
    if !task {
        entries.remove(0);
    }
    Seen::News {
        anew: false,
        entries,
        cut: false,
        sealed: !task,
    }
}

pub(super) const SCENES: &[Scene] = &[
    scene("show-hired", hired),
    scene("show-hired-menu", |app| {
        app.update(Msg::Menu(Menu::AgentLimit))
    }),
    scene("show-hired-settings", |app| {
        let _ = app.update(Msg::Escape);
        let choice = Choice {
            by: By::Codex,
            model: Some("gpt-6-luna".into()),
            effort: Some("high".into()),
        };
        let _ = app.update(Set::Hands(choice).into());
        let page = app.update(Msg::Preferences(SettingsTab::Chat));
        let end = iced::widget::scrollable::RelativeOffset { x: 0., y: 0.72 };
        page.chain(iced::widget::operation::snap_to(
            crate::preferences::PREFERENCES,
            end,
        ))
    }),
    scene("show-aide", |app| {
        open(app, Connection::Claude, "running", story(false, true))
    }),
    scene("show-aide-top", |app| {
        let _ = app.update(Act::Whole(0).into());
        iced::widget::operation::scroll_to(
            "aide",
            iced::widget::scrollable::AbsoluteOffset { x: 0., y: 10_000. },
        )
    }),
    scene("show-aide-ending", |app| {
        let _ = app.update(Act::Whole(0).into());
        app.update(Act::Stop.into())
    }),
    scene("show-aide-stopped", |app| {
        let turn = app.current().turn;
        let mut rows = app.tab().attempt().unwrap().agents.clone();
        let mut r = Roster::default();
        r.rows.append(&mut rows);
        let line = r#"{"type":"system","subtype":"task_updated","task_id":"a2","patch":{"status":"killed"}}"#;
        r.claude(&json::parse(line.as_bytes()).unwrap());
        app.tab().turn(turn).unwrap().agents = r.rows;
        app.update(Msg::Minute)
    }),
    scene("show-aide-lost", |app| {
        let opened = open(app, Connection::Claude, "running", story(false, true));
        let _ = app.update(Act::Stop.into());
        let mut rows = app.tab().attempt().unwrap().agents.clone();
        rows[1].lost();
        app.tab().attempt().unwrap().agents = rows;
        let _ = app.update(Msg::Minute);
        opened
    }),
    scene("show-aide-along", |app| {
        let _ = app.update(Msg::Escape);
        app.toast = None;
        crew(app, Connection::Claude, "running");
        let t = app.tab();
        t.turn += 1;
        t.begin_attempt("Bu arada README dosyasını güncelle.".into(), None);
        Task::none()
    }),
    scene("show-aide-done", |app| {
        open(app, Connection::Claude, "completed", story(true, true))
    }),
    scene("show-aide-sealed", |app| {
        open(app, Connection::Codex, "completed", story(true, false))
    }),
    scene("show-aide-none", |app| {
        open(app, Connection::Claude, "completed", Seen::Nothing)
    }),
    scene("show-aide-rows", |app| app.update(Act::Leave.into())),
];
