//! Project timeline. Commands, files and message bodies stay in the original tabs.
//! Only verification outcomes and a per-project read cursor are stored locally.
use super::{
    Act, App, Msg, Task,
    automation::{Project, Run},
    blocking, extra,
};
use crate::touched;
use huddlemux_core::{cache, system, time};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const HISTORY: usize = 256;

#[derive(Default)]
pub struct State {
    pub(super) key: u64,
    pub(super) data: Value,
    pub(super) error: String,
    pub(super) expanded: Option<(u64, u64)>,
    pub(super) page: usize,
    pub(super) failures: bool,
    pub(super) sequence: u64,
}
#[derive(Debug, Clone)]
pub enum Action {
    Open,
    Mark,
    Page(usize),
    /// Only the turns in which something went wrong.
    Failures(bool),
    Toggle(u64, u64),
    Visit(u64, u64, Option<(u64, String)>),
    Loaded(u64, u64, Result<Value, String>),
}
pub(super) fn msg(action: Action) -> Msg {
    Act::Timeline(action).into()
}

pub(super) fn key(p: &Project) -> u64 {
    cache::hash(p.storage_key())
}

enum Change {
    Read,
    Seen(i64),
    Check(Value),
}
fn apply(data: &mut Value, change: Change) -> Result<(), String> {
    match change {
        Change::Read => {}
        Change::Seen(at) => data["seen"] = json!(at.max(data["seen"].as_i64().unwrap_or(0))),
        Change::Check(entry) => {
            if data["checks"].is_null() {
                data["checks"] = json!([])
            }
            let list = data["checks"].as_array_mut().ok_or("timeline.json")?;
            list.push(entry);
            list.drain(..list.len().saturating_sub(HISTORY));
        }
    }
    Ok(())
}
fn journal(key: u64, change: Change) -> Result<Value, String> {
    let home = system::own()?.join("timeline");
    system::private(&home).map_err(|e| e.to_string())?;
    let _lock = system::lock(&home.join("timeline.lock"), true)?;
    let path = home.join(format!("{key:016x}.json"));
    let mut data: Value = match std::fs::read(&path) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e.to_string()),
    };
    if !data.is_object() {
        return Err("timeline.json".into());
    }
    if !matches!(change, Change::Read) {
        apply(&mut data, change)?;
        system::atomic(&path, data.to_string().as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(data)
}

/// Only record actual verification command results, never infer success from prose.
/// No agent prompts, command strings, output or file names are written here.
pub(super) fn checked(run: &Run, passed: bool, code: i32, retries: u8) -> Task<Msg> {
    if cfg!(test) || run.turn == 0 || run.project.dir.is_empty() {
        return Task::none();
    }
    let project = key(&run.project);
    let entry = json!({"at":time::now(),"agent":run.agent.provider().bin(),"passed":passed,"code":code,"retries":retries});
    blocking(
        move || journal(project, Change::Check(entry)).map(|_| ()),
        Msg::Saved,
    )
    .then(|result| match result {
        Msg::Saved(Ok(())) => Task::none(),
        error => Task::done(error),
    })
}

#[derive(Default, Debug, PartialEq)]
pub(super) struct Score {
    pub(super) checked: usize,
    pub(super) passed: usize,
    pub(super) first: usize,
}
pub(super) fn scores(data: &Value) -> BTreeMap<&str, Score> {
    let mut totals = BTreeMap::<&str, Score>::new();
    for row in data["checks"].as_array().into_iter().flatten() {
        let (Some(agent), Some(ok)) = (row["agent"].as_str(), row["passed"].as_bool()) else {
            continue;
        };
        let score = totals.entry(agent).or_default();
        score.checked += 1;
        score.passed += usize::from(ok);
        score.first += usize::from(ok && row["retries"].as_u64() == Some(0));
    }
    totals
}

impl App {
    pub(super) fn timeline_act(&mut self, action: Action) -> Task<Msg> {
        let project = self.automation_project(self.current());
        let id = key(&project);
        let state = &mut self.extra.suite.timeline;
        let change = match action {
            Action::Open => {
                *state = State {
                    key: id,
                    sequence: state.sequence,
                    ..Default::default()
                };
                Change::Read
            }
            _ if state.key != id => return Task::none(),
            Action::Mark => Change::Seen(time::now()),
            Action::Loaded(k, seq, result) => {
                if k == id && seq == state.sequence {
                    match result {
                        Ok(data) => {
                            state.data = data;
                            state.error.clear()
                        }
                        Err(e) => state.error = e,
                    }
                }
                return Task::none();
            }
            Action::Visit(tab, doc, file) => {
                if !self.tabs.iter().any(|t| {
                    t.id == tab
                        && self.automation_project(t) == project
                        && t.docs.iter().any(|d| d.key == doc)
                }) {
                    return Task::none();
                }
                let close = self.update(extra::Act::Leave.into());
                let focus = self.update(Msg::Focus(tab));
                let go = match file {
                    None => crate::walk::Act::To(tab, doc).into(),
                    Some((turn, path)) => {
                        touched::Act::Show(touched::At { tab, turn }, path).into()
                    }
                };
                return Task::batch([close, focus]).chain(Task::done(go));
            }
            Action::Toggle(tab, doc) => {
                state.expanded = (state.expanded != Some((tab, doc))).then_some((tab, doc));
                return Task::none();
            }
            Action::Page(n) => {
                state.page = n;
                return Task::none();
            }
            Action::Failures(only) => {
                state.failures = only;
                state.page = 0;
                return Task::none();
            }
        };
        if cfg!(test) || project.dir.is_empty() {
            return Task::none();
        }
        state.sequence = state.sequence.wrapping_add(1);
        let seq = state.sequence;
        blocking(
            move || journal(id, change),
            move |r| msg(Action::Loaded(id, seq, r)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_measured_results_count_and_retries_are_distinct() {
        let data = json!({"checks":[{"agent":"a","passed":false,"retries":0},{"agent":"a","passed":true,"retries":1},{"agent":"b","passed":true,"retries":0},{"agent":"a"}]});
        let totals = scores(&data);
        assert_eq!(
            totals["a"],
            Score {
                checked: 2,
                passed: 1,
                first: 0
            }
        );
        assert_eq!(
            totals["b"],
            Score {
                checked: 1,
                passed: 1,
                first: 1
            }
        );
    }
    #[test]
    fn the_log_is_bounded_and_a_late_mark_cannot_rewind_it() {
        let mut data = json!({});
        for i in 0..HISTORY + 2 {
            apply(&mut data, Change::Check(json!(i))).unwrap()
        }
        assert_eq!(data["checks"].as_array().unwrap().len(), HISTORY);
        assert_eq!(data["checks"][0], 2);
        apply(&mut data, Change::Seen(20)).unwrap();
        apply(&mut data, Change::Seen(5)).unwrap();
        assert_eq!(data["seen"], 20);
    }
}
