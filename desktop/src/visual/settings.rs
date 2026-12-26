//! HUDDLEMUX_CASE=settings-size: opens every settings page in the live window,
//! measures the dialog after each step and takes one screenshot per page.
//! The rows go to settings-size.json for scripts/ui_smoke.py. Never compiled
//! into the shipped app.
use super::{Frame, shot};
use crate::{
    app::{App, Msg, Page, SettingsTab},
    preferences::{Geometry, NARROW},
    ssh::{Access, page},
};
use huddlemux_core::connection::Connection;
use iced::{Size, Task, advanced::widget::operate};
use serde_json::json;
use std::path::Path;

/// Apply the change, wait for loads and add fixtures, measure, screenshot.
const PHASES: usize = 4;

/// Opens the next page, or sets up a fixture for the open one.
type Change = fn(&mut App) -> Task<Msg>;

fn fixture(app: &mut App, open: bool) -> Task<Msg> {
    app.remote.fixture(open);
    Task::none()
}

fn step(app: &App, i: usize) -> Option<(&'static str, Change)> {
    Some(match i {
        0 => ("settings-general", |a| {
            a.update(Msg::Preferences(SettingsTab::General))
        }),
        1 => ("settings-look", |a| {
            a.update(Msg::Preferences(SettingsTab::Look))
        }),
        2 => ("settings-chat", |a| {
            a.update(Msg::Preferences(SettingsTab::Chat))
        }),
        3 => ("settings-keys", |a| {
            a.update(Msg::Preferences(SettingsTab::Keys))
        }),
        4 => ("settings-connections", |a| {
            a.update(Msg::Page(Page::Connections))
        }),
        5 => ("settings-connection-detail", |a| {
            a.update(Msg::ProbeDetail(Connection::Claude))
        }),
        6 => ("settings-usage", |a| a.update(Msg::Page(Page::Usage))),
        7 => ("settings-remote", |a| a.update(page(Access::Connect))),
        8 => ("settings-remote-ssh", |a| a.update(page(Access::Ssh))),
        9 => ("settings-remote-share", |a| a.update(page(Access::Share))),
        10 => ("settings-remote-code", |a| a.update(page(Access::Code))),
        11 => ("settings-remote-list", |a| fixture(a, false)),
        12 => ("settings-remote-history", |a| fixture(a, true)),
        13 => ("settings-about", |a| {
            a.update(Msg::Preferences(SettingsTab::About))
        }),
        14 if app.width < NARROW => ("settings-index", |a| a.update(Msg::SettingsIndex)),
        _ => return None,
    })
}

fn loading(app: &App) -> bool {
    app.usage.loading || Connection::ALL.iter().any(|&c| app.diagnostics.pending(c))
}

/// Quota cards only arrive from real providers; show three fixed ones.
fn prepare(app: &mut App, name: &str) {
    if name == "settings-usage" {
        app.usage.report.cards = crate::usage::sample_cards(huddlemux_core::time::now());
        app.usage.owner = app.usage_owner();
    }
}

pub fn run(app: &mut App, dir: &Path) -> Task<Msg> {
    let stage = app.visual.stage;
    let Some((name, change)) = step(app, stage / PHASES) else {
        return finish(app, dir);
    };
    match stage % PHASES {
        0 => {
            app.visual.stage += 1;
            change(app)
        }
        1 if loading(app) => Task::none(),
        1 => {
            prepare(app, name);
            app.visual.stage += 1;
            Task::none()
        }
        2 => {
            app.visual.taking = true;
            operate(Geometry::default()).map(|g| Msg::Visual(Frame::Geometry(g)))
        }
        _ => shot(app, name),
    }
}

/// Records the measured live window tree for the current step.
pub fn measured(app: &mut App, g: Geometry) {
    let window = Size::new(app.width, app.height);
    let name = step(app, app.visual.stage / PHASES).map_or("?", |s| s.0);
    let scrolls: Vec<_> = g
        .scrolls
        .iter()
        .map(|s| {
            json!({
                "id": s.id.as_ref().map(|id| format!("{id:?}")),
                "overflows": s.overflows(),
                "lane": s.bounds.width - s.content.width,
            })
        })
        .collect();
    let row = json!({
        "name": name,
        "window": [window.width, window.height],
        "dialog": g.dialog().map(|d| [d.width, d.height]),
        "problems": g.problems(window),
        "scrolls": scrolls,
    });
    println!("settings-size: {row}");
    app.visual.dialogs.push(row);
    app.visual.taking = false;
    app.visual.stage += 1;
}

fn finish(app: &mut App, dir: &Path) -> Task<Msg> {
    let rows = serde_json::Value::Array(std::mem::take(&mut app.visual.dialogs));
    std::fs::write(
        dir.join("settings-size.json"),
        serde_json::to_string_pretty(&rows).unwrap(),
    )
    .unwrap();
    app.update(Msg::Quit)
}
