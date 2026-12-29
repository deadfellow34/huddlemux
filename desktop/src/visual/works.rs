//! Pictures of what runs in the background: the list in the panel, a command with its output,
//! and the agents of a workflow.
use super::{
    desk,
    showcase::{Scene, scene},
};
use crate::{
    app::{App, Msg},
    chores::{Act, look::Seen},
    worker::Handle,
};
use huddlemux_core::{
    agents::Roster,
    chores::{Chore, Printed},
    connection::Connection,
    json,
};
use iced::Task;
use std::{
    fmt::Write,
    sync::Arc,
    time::{Duration, Instant},
};

const COMMAND: &str = "cd web && npm ci --silent\nPORT=5173 npm run dev -- --host 0.0.0.0";

fn agents() -> Roster {
    let mut roster = Roster::default();
    let rows = [
        ("Haritalar", "done", 41, 182_000),
        ("Yaratıklar", "progress", 23, 96_000),
        ("Güçler", "progress", 17, 71_000),
        ("Sesler", "start", 0, 0),
    ];
    let mut all = String::new();
    for (i, (label, state, tools, tokens)) in rows.iter().enumerate() {
        let begun = if *state == "start" {
            ""
        } else {
            r#""startedAt":1,"#
        };
        let _ = write!(
            all,
            r#",{{"type":"workflow_agent","index":{i},"label":"{label}","phaseTitle":"Üretim","model":"claude-haiku-5-5",{begun}"agentId":"w{i}","state":"{state}","toolCalls":{tools},"tokens":{tokens},"lastToolName":"Bash","lastToolSummary":"npm test"}}"#
        );
    }
    let line = format!(
        r#"{{"type":"system","subtype":"task_progress","task_id":"w","workflow_progress":[{}]}}"#,
        &all[1..]
    );
    roster.claude(&json::parse(line.as_bytes()).unwrap());
    roster
}
fn works(app: &mut App) {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    desk::home(app);
    app.left = false;
    let chore = |id: &str, title: &str, minutes: u64| Chore {
        since: Instant::now()
            .checked_sub(Duration::from_secs(minutes * 60))
            .unwrap_or_else(Instant::now),
        ends: true,
        ..Chore::new(id, title)
    };
    let t = app.tab();
    t.chat.connection = Connection::Claude;
    t.worker = Some(Handle::still());
    t.docs.last_mut().unwrap().agents(agents().rows);
    t.left_running(vec![
        Chore {
            workflow: true,
            ..chore("w", "Oyunun haritaları, yaratıkları ve güçleri", 17)
        },
        Chore {
            command: COMMAND.into(),
            ..chore("b", "Geliştirme sunucusunu 5173 kapısında başlat", 6)
        },
    ]);
    app.filter();
}
fn listed(app: &mut App) -> Task<Msg> {
    works(app);
    app.update(Act::Show.into())
}
fn printed(app: &mut App) -> Task<Msg> {
    works(app);
    let task = app.update(Act::Look("b".into()).into());
    let mut text =
        String::from("  VITE v7.1.2  ready in 412 ms\n\n  ➜  Local:   http://localhost:5173/\n");
    for i in 0..40 {
        let _ = writeln!(
            text,
            "[12:0{}:{i:02}] hmr update /src/harita_{i}.ts",
            i % 10
        );
    }
    let serial = app.current().chore_serial();
    let seen = Seen::Text(Printed { text, cut: true });
    let _ = app.update(Act::Seen(app.current().id, serial, Arc::new(seen)).into());
    task
}
fn agent(app: &mut App) -> Task<Msg> {
    works(app);
    app.update(Act::Look("w".into()).into())
}
pub(super) const SCENES: &[Scene] = &[
    scene("show-works-list", listed),
    scene("show-works-output", printed),
    scene("show-works-agents", agent),
];
