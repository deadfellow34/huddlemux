//! Pictures of the panel at the right while much runs beside an answer, of a chat that went on
//! with another assistant, and of its MCP servers.
use super::{
    desk,
    showcase::{Scene, scene},
};
use crate::{
    app::{App, Msg, Popup},
    panel::{self, Tab},
    transfer::Former,
    worker::Handle,
};
use huddlemux_core::{
    agents::{Roster, Status},
    chores::Chore,
    connection::Connection,
    json,
    servers::{Server, State},
};
use iced::Task;
use std::time::{Duration, Instant};

const NAMES: [&str; 14] = [
    "Ödeme paketini incele",
    "Kargo paketini incele",
    "Rapor paketini incele",
    "Giriş ekranını dene",
    "Sepet testlerini yaz",
    "Eski uç noktaları bul",
    "Veritabanı dizinlerini karşılaştır",
    "Çeviri dosyalarını tara",
    "Görselleri küçült",
    "Hata kayıtlarını grupla",
    "Yetki denetimini oku",
    "Bağımlılıkları karşılaştır",
    "Zaman aşımlarını ölç",
    "README örneklerini çalıştır",
];

/// Many sub-agents: nine are done, one has failed, four work.
fn agents() -> Roster {
    let mut r = Roster::default();
    let mut tell = |line: String| r.claude(&json::parse(line.as_bytes()).unwrap());
    for (n, title) in NAMES.iter().enumerate() {
        let about = format!(
            r#""task_id":"a{n}","usage":{{"total_tokens":{},"tool_uses":{},"duration_ms":{}}}"#,
            24_500 + n * 13_100,
            4 + n,
            61_000 + n * 23_000
        );
        tell(format!(
            r#"{{"type":"system","subtype":"task_started",{about},"task_type":"local_agent","subagent_type":"general-purpose","description":"{title}"}}"#
        ));
        let (kind, status) = match n {
            0..4 => ("task_progress", "running"),
            9 => ("task_notification", "failed"),
            _ => ("task_notification", "completed"),
        };
        tell(format!(
            r#"{{"type":"system","subtype":"{kind}",{about},"status":"{status}","summary":"src/kargo/sorgu.py dosyasını okuyor","last_tool_name":"Read"}}"#
        ));
    }
    for row in &mut r.rows {
        (row.model, row.effort) = ("claude-opus-5-6".into(), "xhigh".into())
    }
    r
}
fn chore(id: &str, title: &str, minutes: u64) -> Chore {
    Chore {
        since: Instant::now() - Duration::from_secs(60 * minutes),
        ends: true,
        ..Chore::new(id, title)
    }
}
fn show(app: &mut App, tab: Tab) -> Task<Msg> {
    let panel = app.update(panel::Act::Show(tab).into());
    Task::batch([panel, app.update(Msg::Latest)])
}
/// An answer that runs, with sub-agents and two commands beside it.
fn runs(app: &mut App) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    app.tasks = false;
    desk::home(app);
    app.left = app.width >= 990.;
    let t = app.tab();
    t.chat.connection = Connection::Claude;
    t.worker = Some(Handle::still());
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Bütün paketleri paralel incele.".into(), None);
    t.docs.last_mut().unwrap().agents(agents().rows);
    let rows = vec![
        chore("b1", "npm run dev -- --port 5173", 14),
        chore("b2", "cargo watch -x test", 3),
    ];
    t.left_running(rows);
    t.shows_page("b1".into(), "http://localhost:5173/".into());
    app.sample_ledger();
    app.filter();
    show(app, Tab::Details)
}
/// The same chat after it went on with Codex.
fn past(app: &mut App) -> Task<Msg> {
    let t = app.tab();
    t.busy = false;
    let attempt = t.docs.iter_mut().rev().find_map(|d| d.attempt.as_mut());
    let attempt = attempt.unwrap();
    let mut agents = std::mem::take(&mut attempt.agents);
    attempt.finish(true, false, false);
    agents.iter_mut().for_each(|a| a.status = Status::Complete);
    t.left_running(Vec::new());
    t.chat.connection = Connection::Codex;
    t.former = vec![Former {
        conn: Connection::Claude,
        agents,
        files: Vec::new(),
    }];
    app.sample_ledger();
    app.sample_past();
    app.filter();
    show(app, Tab::Details)
}
fn servers(app: &mut App) -> Task<Msg> {
    let server = |name: &str, state, tools| Server {
        name: name.into(),
        state,
        tools,
        switch: true,
        ..Server::default()
    };
    let rows = vec![
        server("github", State::Ready, Some(38)),
        Server {
            why: "spawn npx ENOENT".into(),
            ..server("depo-arama", State::Failed, None)
        },
        server("claude.ai Google Drive", State::Login, None),
        server("playwright", State::Ready, Some(21)),
        server("postgres", State::Starting, None),
        server("figma", State::Off, None),
        server("sentry", State::Ready, Some(9)),
        server("linear", State::Ready, Some(27)),
    ];
    let t = app.tab();
    t.chat.connection = Connection::Claude;
    t.former.clear();
    t.servers_are(rows);
    show(app, Tab::Details)
}

pub(super) const SCENES: &[Scene] = &[
    scene("show-beside", runs),
    scene("show-beside-menu", |app| {
        app.update(Msg::Popup(Some(Popup::Tabs)))
    }),
    scene("show-beside-tasks", |app| {
        let _ = app.update(Msg::Popup(None));
        app.right = false;
        app.tasks = true;
        Task::none()
    }),
    scene("show-beside-aide", |app| {
        app.tasks = false;
        let turn = app.current().turn;
        app.update(crate::aide::Act::Open(turn, 1).into())
    }),
    scene("show-beside-past", |app| {
        let _ = app.update(crate::aide::Act::Leave.into());
        past(app)
    }),
    scene("show-beside-servers", servers),
    scene("show-beside-server", |app| {
        app.update(crate::mcp::Act::Show.into())
    }),
];
