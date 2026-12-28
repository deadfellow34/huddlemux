//! How a shared chat stands: how full it is, what is left of the quota, what it has used and
//! with what it works. These are the numbers of the details in the window, in the form that
//! src/remote/facts.js draws. The folder is not told, only the name of the project.
use super::safe_text;
use crate::{
    app::{App, Tab},
    ledger::Spent,
};
use huddlemux_core::index::Stats;
use serde_json::{Value, json};

/// Kinds of tools that are listed. The others are added up.
const TOOLS: usize = 24;
const AGENTS: usize = 24;
/// Characters of the name of a sub-agent.
const NAME: usize = 80;

fn price(s: &Stats) -> f64 {
    if s.usd.is_finite() { s.usd } else { 0. }
}
fn row(s: &Stats) -> Value {
    let t = s.tokens;
    let usd = price(s);
    json!([
        t.input, t.output, t.read, t.write, t.total, s.sub, s.count, usd, s.unpriced
    ])
}
/// What one answer used.
pub(super) fn spent(s: &Spent) -> Value {
    let usd = price(&s.stats);
    json!({"total":s.stats.tokens.total,"usd":usd,"unpriced":s.stats.unpriced,"tools":s.tools})
}
fn short(text: &str) -> String {
    safe_text(text).chars().take(NAME).collect()
}
/// `summary` is off when the work of the assistant is not shown either.
pub(super) fn of(app: &App, t: &Tab, summary: bool) -> Value {
    let context = t.state.context_snapshot();
    let quota = app.rights_of(t).into_iter().filter_map(|r| {
        let used = r.used?;
        Some(json!({"name":r.name,"used":used,"reset":r.reset.unwrap_or(0)}))
    });
    let quota: Vec<_> = quota.collect();
    let told = t.book.told.as_deref();
    let mut tools: Vec<_> = told.map_or(vec![], |told| {
        let first = told.tools.iter().take(TOOLS);
        first.map(|(name, n)| json!([short(name), n])).collect()
    });
    let rest = told.map_or(0, |told| told.tools.iter().skip(TOOLS).map(|t| t.1).sum());
    if rest > 0 {
        tools.push(json!(["Diğer", rest]))
    }
    let book = json!({
        "whole": told.is_none_or(|told| told.whole),
        "partial_coverage": told.is_some_and(|told| told.partial_coverage),
        "stats": row(told.map_or(&t.state.stats, |told| &told.stats)),
        "agents": told.map_or(0, |told| told.agents),
        "seconds": told.map_or(0, |told| told.seconds),
        "tools": tools,
    });
    let attempt = t.docs.last().and_then(|d| d.attempt.as_ref());
    let works = t.busy || t.runs_there();
    let since = attempt.filter(|_| works).and_then(|a| a.started);
    let agents = attempt.filter(|_| summary).map_or(vec![], |a| {
        let row = |a: &huddlemux_core::agents::Agent| {
            json!({"title":short(&a.title),"role":short(&a.role),"model":short(&a.model),"status":a.status.label(),
                "ms":a.millis(),"tokens":a.tokens,"tools":a.tools})
        };
        a.agents.iter().take(AGENTS).map(row).collect()
    });
    json!({
        "connection": t.chat.connection.label(),
        "project": safe_text(&app.project_name(t)),
        "model": safe_text(&t.state.model),
        "effort": app.effort_of(t),
        "context": {"used":context.used,"size":context.capacity,"estimated":context.estimated},
        "quota": quota,
        "book": book,
        "agents": agents,
        "since": since,
    })
}
