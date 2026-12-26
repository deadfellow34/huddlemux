//! HUDDLEMUX_CASE=layout, last steps: the Usage page with readings over a day
//! old. A Codex card measured six days ago (its weekly window still runs, its
//! five-hour window has reset) and a Claude card whose five-hour row is fresh
//! and whose low weekly row was carried over from a report three days old.
//! The cards come from the provider readers the app uses, so the steps run on
//! the code before the age display too. Never compiled into the shipped app.
use super::shot;
use crate::app::{App, Msg, Page};
use huddlemux_core::{
    allowance::{self, Card},
    json::{Value, parse},
    model::Provider,
    time::{self, DAY},
};
use iced::Task;
use serde_json::json;

/// First layout step that belongs here (the one after ssh-verify).
pub(super) const FIRST: usize = 34;
const HOUR: i64 = 3600;
/// Resets sit this far past a whole day or hour, so a countdown keeps its
/// text length ("1g 0sa", not "23sa 59dk") and its wrapping during a run.
const MARGIN: i64 = HOUR / 2;

pub(super) fn run(app: &mut App, step: usize) -> Task<Msg> {
    let msg = match step {
        0 => {
            let _ = app.update(Msg::Escape);
            Msg::Page(Page::Usage)
        }
        1 if app.usage.loading => return Task::none(),
        1 => {
            assert!(app.usage.error.is_empty(), "{}", app.usage.error);
            // Replace what Totals read from the empty HOME. QuotaTime only redraws.
            app.usage.report.cards = cards(time::now());
            app.toast = None;
            Msg::QuotaTime
        }
        2 => return shot(app, "usage-age"),
        _ => Msg::Quit,
    };
    app.visual.stage += 1;
    app.update(msg)
}

fn read(v: serde_json::Value, at: i64, reader: fn(&Value<'_>, i64) -> Vec<Card>) -> Vec<Card> {
    let text = v.to_string();
    reader(&parse(text.as_bytes()).unwrap(), at)
}

fn cards(now: i64) -> Vec<Card> {
    let codex = json!({"rateLimits": {
        "primary": {"usedPercent": 13, "windowDurationMins": 10080,
            "resetsAt": now + DAY + MARGIN},
        "secondary": {"usedPercent": 64, "windowDurationMins": 300,
            "resetsAt": now - 6 * DAY + 5 * HOUR}
    }});
    let report = json!({"account_id": "fixture", "rate_limits": {"limits": [
        {"kind": "weekly_all", "percent": 93, "resets_at": now + 4 * DAY + MARGIN}
    ]}});
    let event = json!({"account_id": "fixture", "rateLimitType": "five_hour",
        "utilization": 0.2, "resetsAt": now + 4 * HOUR + MARGIN});
    let old = read(report, now - 3 * DAY, allowance::claude_report);
    let new = read(event, now - 10 * 60, allowance::claude_event);
    let claude = allowance::combined(Provider::Claude, None, &[&old, &new]);
    assert_eq!(claude.len(), 1);
    assert_eq!(claude[0].windows[1].measured, Some(now - 3 * DAY));
    [read(codex, now - 6 * DAY, allowance::codex), claude].concat()
}
