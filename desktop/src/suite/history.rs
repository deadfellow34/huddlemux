//! Project-scoped, opt-in history controls. Never apply a late result to another project.
use super::{Act, App, Msg, Task};
use huddlemux_core::{json as wire, remote::bridge::history};
use serde_json::{Value, json};

#[derive(Default)]
pub struct State {
    pub(super) key: String,
    pub(super) status: Value,
    pub(super) busy: bool,
    pub(super) confirm: bool,
    pub(super) limits: Option<Value>,
    pub(super) error: String,
    pub(super) revision: u64,
    pub(super) query: String,
    pub(super) offset: u64,
    pub(super) applied: String,
    pub(super) anchor: Option<String>,
    /// The changes of the file in view, read once.
    pub(super) files: Vec<crate::diff::File>,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Confirm,
    Query(String),
    Anchor(String, String),
    Apply(String, Value),
    Loaded(String, u64, Result<Value, String>),
}

pub(super) fn msg(a: Action) -> Msg {
    Act::History(a).into()
}

impl App {
    pub(super) fn supports_history_range(&self) -> bool {
        self.current().ssh.is_none()
            || self
                .ssh_link()
                .is_some_and(|link| link.knows("history-range-v1"))
    }

    pub(super) fn history_act(&mut self, action: Action) -> Task<Msg> {
        let key = self.profile_key();
        let writable = self.may_work();
        let range = self.supports_history_range();
        let h = &mut self.extra.suite.history;
        let mut request = match action {
            Action::Open => {
                h.anchor = None;
                h.query.clear();
                h.offset = 0;
                h.key = key.clone();
                h.status = Value::Null;
                json!({"action":"status"})
            }
            Action::Anchor(k, item)
                if k == key
                    && h.key == key
                    && !h.busy
                    && writable
                    && range
                    && h.status["points"]
                        .as_array()
                        .is_some_and(|rows| rows.iter().any(|p| p["id"] == item)) =>
            {
                if h.anchor.as_ref() == Some(&item) {
                    h.anchor = None;
                    return Task::none();
                }
                let Some(first) = h.anchor.take() else {
                    h.anchor = Some(item);
                    return Task::none();
                };
                json!({"action":"compare","item_id":first,"other":item})
            }
            Action::Query(q) if h.key == key && !h.busy => {
                h.query = q;
                return Task::none();
            }
            Action::Confirm if h.key == key && writable && !h.busy => {
                h.confirm = !h.confirm;
                return Task::none();
            }
            Action::Apply(k, req)
                if k == key
                    && k == h.key
                    && !h.busy
                    && writable
                    && (range || req["action"] != "compare")
                    && (req["action"] != "clear" || h.confirm) =>
            {
                if req["action"] == "configure" && h.limits.as_ref() != Some(&req) {
                    let same = |key: &str| req[key] == h.status[key];
                    h.limits = (!same("days") || !same("limit")).then_some(req);
                    return Task::none();
                }
                h.anchor = None;
                req
            }
            Action::Loaded(k, revision, res) if k == h.key && revision == h.revision => {
                h.busy = false;
                match res {
                    Ok(v) => {
                        if v["review"]["files"].is_array() {
                            h.offset = v["review"]["offset"].as_u64().unwrap_or_default();
                            h.applied = v["review"]["query"].as_str().unwrap_or_default().into();
                            h.query = h.applied.clone();
                        }
                        let patch = v["review"]["patch"].as_str();
                        h.files = patch.map_or_else(Vec::new, |patch| crate::diff::read(patch).0);
                        h.status = v
                    }
                    Err(why) => h.error = why,
                }
                return Task::none();
            }
            _ => return Task::none(),
        };
        h.limits = None;
        h.busy = true;
        h.confirm = false;
        h.error.clear();
        h.revision = h.revision.wrapping_add(1);
        let revision = h.revision;
        request["op"] = json!("history-v1");
        let local = request.clone();
        let checks = if request["action"] == "compare" && request["name"].is_null() {
            self.timeline_act(super::timeline::Action::Open)
        } else {
            Task::none()
        };
        let read = self.suite_bridge(
            request,
            Ok,
            move |dir| {
                let raw = local.to_string();
                let v = wire::parse(raw.as_bytes()).ok_or("Geçersiz istek.")?;
                let data = history::handle(&dir, &v, false)?;
                serde_json::from_str(&data).map_err(|e| e.to_string())
            },
            move |r| msg(Action::Loaded(key.clone(), revision, r)),
        );
        Task::batch([read, checks])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::App,
        extra::Card,
        testing::{WINDOW, Window},
    };

    #[test]
    fn comparing_points_is_scoped_to_the_current_project_and_current_list() {
        let (mut app, _) = App::new();
        let _ = app.update(Msg::Size(WINDOW));
        app.tab().chat.cwd = "/example".into();
        app.extra.card = Some(Card::Suite(super::super::DialogKind::History));
        let key = app.profile_key();
        let h = &mut app.extra.suite.history;
        h.key = key.clone();
        h.status = json!({"enabled":true, "points":[{"id":"a"},{"id":"b"}]});
        let mut w = Window::of(WINDOW);
        let labels = w.texts(&app);
        assert_eq!(labels.iter().filter(|s| *s == "Karşılaştır").count(), 2);
        let _ = app.history_act(Action::Anchor(key.clone(), "missing".into()));
        assert!(app.extra.suite.history.anchor.is_none());
        let _ = app.history_act(Action::Anchor(key.clone(), "a".into()));
        let labels = w.texts(&app);
        assert!(labels.iter().any(|s| s == "Bununla karşılaştır"));
        app.tab().chat.cwd = "/unrelated".into();
        let _ = app.history_act(Action::Anchor(key.clone(), "b".into()));
        assert!(!app.extra.suite.history.busy);
        app.tab().chat.cwd = "/example".into();
        let _ = app.history_act(Action::Anchor(key, "b".into()));
        assert!(app.extra.suite.history.busy);
        assert!(app.extra.suite.history.anchor.is_none());
    }

    #[test]
    fn a_new_limit_waits_for_a_yes_and_the_old_one_asks_nothing() {
        let (mut app, _) = App::new();
        app.tab().chat.cwd = "/example".into();
        let key = app.profile_key();
        let h = &mut app.extra.suite.history;
        h.key = key.clone();
        h.status = json!({"enabled":true, "days":14, "limit":1024, "points":[]});
        let set = |days: u64| {
            let request = json!({"action":"configure","enabled":true,"days":days,"limit":1024,"confirmed":true});
            Action::Apply(key.clone(), request)
        };
        let _ = app.history_act(set(30));
        assert!(app.extra.suite.history.limits.is_some() && !app.extra.suite.history.busy);
        let _ = app.history_act(set(14));
        assert!(app.extra.suite.history.limits.is_none() && !app.extra.suite.history.busy);
    }
}
