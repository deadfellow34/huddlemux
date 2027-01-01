//! Count grants and actual native launches, never an assistant's proposed tools.
//! Forward only identifiers, even when the tool result fills a whole provider line.
use crate::{agents::Status, json::Value};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Seats {
    active: Vec<Seat>,
    // A completion can precede its launch. Limit retained identifiers like the roster.
    ended: VecDeque<Seat>,
    returned: VecDeque<String>,
}
#[derive(Clone)]
struct Seat {
    call: String,
    // Kept on an anonymous launch until an explicit call confirms the pairing.
    grant: Option<String>,
    task: String,
    run: String,
    agent: String,
}
pub(crate) enum Event {
    Cancel(String),
    /// A result or an explicit notice that a reserved call never ran.
    Returned(Vec<(String, bool)>),
    Task {
        call: String,
        task: String,
        run: String,
        agent: String,
        start: bool,
        end: bool,
    },
}

fn valid(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}
fn name(v: &Value<'_>) -> String {
    let id = v.text();
    if valid(id) { id.into() } else { String::new() }
}

pub(super) fn event(v: &Value<'_>) -> Option<Event> {
    match v["type"].text() {
        "control_cancel_request" if v["request_id"].exists() => {
            let id = v["request_id"].encode();
            (id.len() <= 512).then_some(Event::Cancel(id))
        }
        "user" => {
            let ids: Vec<_> = v["message"]["content"]
                .items()
                .iter()
                .filter(|p| {
                    p["type"].text() == "tool_result"
                        && crate::agents::result_status(v, p).is_some()
                })
                .filter_map(|p| {
                    let id = name(&p["tool_use_id"]);
                    if id.is_empty() {
                        return None;
                    }
                    let skipped = v["tool_result_meta"]
                        .items()
                        .iter()
                        .any(|m| m["id"].text() == id && m["non_execution_kind"].exists());
                    Some((id, skipped))
                })
                .collect();
            (!ids.is_empty()).then_some(Event::Returned(ids))
        }
        "system" => task(v),
        _ => None,
    }
}

fn task(v: &Value<'_>) -> Option<Event> {
    let kind = v["subtype"].text();
    let ty = v["task_type"].text();
    if !matches!(ty, "" | "local_agent" | "agent" | "subagent")
        || v["ambient"].yes()
        || v["patch"]["ambient"].yes()
    {
        return None;
    }
    let status = match kind {
        "task_updated" => &v["patch"]["status"],
        "task_started" | "task_notification" | "task_progress" => &v["status"],
        _ => return None,
    };
    let start = kind == "task_started" && (!ty.is_empty() || v["subagent_type"].exists());
    let end =
        kind == "task_notification" || Status::parse(status.text()).is_some_and(|s| !s.live());
    if kind != "task_started" && !end {
        return None;
    }
    Some(Event::Task {
        call: name(&v["tool_use_id"]),
        task: name(&v["task_id"]),
        run: name(&v["run_id"]),
        agent: name(&v["agent_id"]),
        start,
        end,
    })
}

impl Seat {
    fn waiting(&self) -> bool {
        self.grant.is_some() && self.task.is_empty()
    }
    fn tentative(&self) -> bool {
        self.grant.is_some() && !self.task.is_empty()
    }
    /// Task ids can be reused. Prefer a run id, then the individual call if
    /// the sender omitted the run id. Older CLIs may only know the task.
    fn ends(&self, active: &Self) -> bool {
        if !self.same(active) {
            return false;
        }
        if !self.run.is_empty() && !active.run.is_empty() {
            return self.run == active.run;
        }
        self.call.is_empty() || active.call.is_empty() || self.call == active.call
    }

    fn same(&self, s: &Self) -> bool {
        !self.call.is_empty() && self.call == s.call
            || !self.task.is_empty() && self.task == s.task
            || !self.agent.is_empty() && self.agent == s.agent
    }

    fn complete_ids(&mut self, old: &Self) {
        if self.call.is_empty() {
            self.call.clone_from(&old.call);
        }
        if self.task.is_empty() {
            self.task.clone_from(&old.task);
        }
        if self.run.is_empty() {
            self.run.clone_from(&old.run);
        }
        if self.agent.is_empty() {
            self.agent.clone_from(&old.agent);
        }
    }
}

fn remember<T>(ended: &mut VecDeque<T>, id: T) {
    ended.push_back(id);
    if ended.len() > 128 {
        ended.pop_front();
    }
}

impl Seats {
    pub(super) fn count(&self) -> usize {
        self.active.len()
    }
    pub(super) fn reserve(&mut self, call: &str, request: &str, places: usize) -> bool {
        if !valid(call) || request == "null" || request.len() > 512 {
            return false;
        }
        if self.active.iter().any(|s| s.call == call) {
            return true;
        }
        if self.count() >= places {
            return false;
        }
        self.active.push(Seat {
            call: call.into(),
            grant: Some(request.into()),
            task: String::new(),
            run: String::new(),
            agent: String::new(),
        });
        true
    }
    pub(super) fn observe(&mut self, event: Event) {
        match event {
            Event::Cancel(id) => self.cancel(&id),
            Event::Returned(ids) => {
                for (id, skipped) in ids {
                    if skipped
                        && let Some(request) = self
                            .active
                            .iter()
                            .find(|s| s.call == id)
                            .and_then(|s| s.grant.clone())
                    {
                        self.cancel(&request);
                    } else {
                        self.active.retain(|s| s.call != id);
                    }
                    remember(&mut self.returned, id);
                }
            }
            Event::Task {
                call,
                task,
                run,
                agent,
                start,
                end,
            } => self.task(
                Seat {
                    call,
                    task,
                    run,
                    agent,
                    grant: None,
                },
                start,
                end,
            ),
        }
    }

    /// Old CLIs omit the call on launch. Use one place, but keep its
    /// reservation interchangeable until the provider supplies a call.
    fn assign(&mut self, index: usize) {
        if let Some(other) = self.active.iter().position(Seat::waiting) {
            self.swap_grants(index, other);
        } else {
            self.active[index].call.clear();
            self.active[index].grant = None;
        }
    }
    fn swap_grants(&mut self, a: usize, b: usize) {
        if let Ok([one, two]) = self.active.get_disjoint_mut([a, b]) {
            std::mem::swap(&mut one.call, &mut two.call);
            std::mem::swap(&mut one.grant, &mut two.grant);
        }
    }
    fn cancel(&mut self, id: &str) {
        if let Some(index) = self
            .active
            .iter()
            .position(|s| s.tentative() && s.grant.as_deref() == Some(id))
        {
            // A cancelled reservation cannot cancel a task already seen running.
            self.assign(index);
        }
        self.active.retain(|s| s.grant.as_deref() != Some(id));
    }
    fn reconcile(&mut self, incoming: &Seat) {
        if incoming.task.is_empty() || incoming.call.is_empty() {
            return;
        }
        let call = self
            .active
            .iter()
            .position(|s| s.grant.is_some() && s.call == incoming.call);
        if let Some(task) = self.active.iter().position(|s| {
            s.tentative()
                && s.task == incoming.task
                && (s.run.is_empty() || incoming.run.is_empty() || s.run == incoming.run)
        }) {
            if let Some(call) = call {
                self.swap_grants(call, task);
            } else {
                // Another anonymous task may already have finished under
                // this call. The provider's explicit pairing takes priority.
                self.active[task].call.clone_from(&incoming.call);
                self.active[task].grant = None;
            }
        } else if let Some(call) = call
            && self.active[call].tentative()
            && self.active[call].task != incoming.task
        {
            self.assign(call);
        }
    }

    fn finished(&mut self, incoming: &mut Seat, start: bool) -> bool {
        if incoming.task.is_empty() {
            return false;
        }
        let matched = self.ended.iter_mut().rev().find(|old| {
            if old.task != incoming.task {
                return false;
            }
            if old.run.is_empty() != incoming.run.is_empty() {
                return !old.call.is_empty() && old.call == incoming.call;
            }
            old.ends(incoming)
        });
        if let Some(old) = matched {
            if start
                && incoming.call.is_empty()
                && old.call.is_empty()
                && let Some(request) = old.grant.take()
                && let Some(waiting) = self
                    .active
                    .iter()
                    .find(|s| s.waiting() && s.grant.as_ref() == Some(&request))
            {
                incoming.call.clone_from(&waiting.call);
            }
            // An early notification lacking both identifiers refers only to this
            // call. A later, different call can reuse the same task name.
            old.complete_ids(incoming);
            return true;
        }
        false
    }
    fn task(&mut self, mut incoming: Seat, start: bool, end: bool) {
        let named = !incoming.task.is_empty();
        let finished = self.finished(&mut incoming, start);
        if !end && (finished || self.returned.contains(&incoming.call)) {
            self.active
                .retain(|s| !s.waiting() || s.call != incoming.call);
            return;
        }
        if incoming.run.is_empty() && self.returned.contains(&incoming.call) {
            return;
        }
        self.reconcile(&incoming);
        if end {
            if let Some(active) = self.active.iter().find(|s| incoming.ends(s)) {
                incoming.complete_ids(active);
            }
            self.active.retain(|s| !incoming.ends(s));
            if named && !finished {
                // An older CLI may deliver an anonymous completion before
                // the start. Only a reservation already here can belong to it.
                if incoming.call.is_empty() {
                    let mut waiting = self.active.iter().filter(|s| s.waiting());
                    if let (Some(only), None) = (waiting.next(), waiting.next()) {
                        incoming.grant.clone_from(&only.grant);
                    }
                }
                remember(&mut self.ended, incoming);
            }
            return;
        }
        if start
            && named
            && incoming.call.is_empty()
            && !self.active.iter().any(|s| incoming.same(s))
            && let Some(seat) = self.active.iter().find(|s| s.waiting())
        {
            incoming.call.clone_from(&seat.call);
            incoming.grant.clone_from(&seat.grant);
        }
        // A new run supersedes the old one. Never carry over the old call ID:
        // a late tool_result for that call belongs to the previous run.
        let mut known = false;
        self.active.retain(|s| {
            if !incoming.same(s) {
                return true;
            }
            known = true;
            if named && !incoming.run.is_empty() && !s.run.is_empty() && s.run != incoming.run {
                remember(&mut self.ended, s.clone());
                if !s.call.is_empty() && s.call != incoming.call {
                    remember(&mut self.returned, s.call.clone());
                }
            } else {
                if incoming.call.is_empty() && s.tentative() {
                    incoming.grant.clone_from(&s.grant);
                }
                incoming.complete_ids(s);
            }
            false
        });
        if (known || start)
            && self.count() < usize::from(u8::MAX)
            && (!incoming.call.is_empty()
                || !incoming.task.is_empty()
                || !incoming.agent.is_empty())
        {
            self.active.push(incoming);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity(task: &str, call: &str, end: bool) -> Event {
        with_run(task, call, "", end)
    }
    fn with_run(task: &str, call: &str, run: &str, end: bool) -> Event {
        Event::Task {
            task: task.into(),
            call: call.into(),
            run: run.into(),
            agent: String::new(),
            start: !end,
            end,
        }
    }

    #[test]
    fn the_last_explicit_completion_can_correct_a_tentative_pairing() {
        for last in ["a", "b"] {
            let mut seats = Seats::default();
            assert!(seats.reserve("a", "first", 2));
            assert!(seats.reserve("b", "second", 2));
            seats.observe(activity("t1", "", false));
            seats.observe(activity("t2", "", false));
            seats.observe(activity("t1", "", true));
            assert_eq!(seats.count(), 1);
            seats.observe(activity("t2", last, true));
            assert_eq!(seats.count(), 0);
        }
    }

    #[test]
    fn an_early_completion_and_late_anonymous_start_take_one_existing_grant() {
        for run in ["", "run"] {
            let mut seats = Seats::default();
            assert!(seats.reserve("first", "r", 1));
            seats.observe(with_run("task", "", run, true));
            seats.observe(with_run("task", "", run, false));
            assert_eq!(seats.count(), 0);
            assert!(seats.reserve("second", "other", 1));
            seats.observe(with_run("task", "", run, false));
            assert_eq!(seats.count(), 1);
        }
    }

    #[test]
    fn an_anonymous_late_start_cannot_consume_a_more_recent_grant() {
        let mut seats = Seats::default();
        seats.observe(activity("t", "", true));
        assert!(seats.reserve("new", "req", 1));
        seats.observe(activity("t", "", false));
        assert_eq!(seats.count(), 1);
    }

    #[test]
    fn an_explicit_call_still_matches_if_only_one_event_knows_the_run() {
        for (early, late, expected) in [("", "run", 0), ("run", "", 0), ("a", "b", 1)] {
            let mut seats = Seats::default();
            seats.observe(with_run("t", "call", early, true));
            seats.observe(with_run("t", "call", late, false));
            assert_eq!(seats.count(), expected, "{early} {late}");
        }
    }

    #[test]
    fn a_nonexecution_result_does_not_kill_a_different_anonymous_launch() {
        let mut seats = Seats::default();
        assert!(seats.reserve("a", "first", 2));
        assert!(seats.reserve("b", "second", 2));
        seats.observe(activity("t", "", false));
        let line=crate::json::parse(br#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a"}]},"tool_result_meta":[{"id":"a","non_execution_kind":"cancelled"}]}"#).unwrap();
        seats.observe(event(&line).unwrap());
        assert_eq!(seats.count(), 1);
        seats.observe(activity("t", "", true));
        assert_eq!(seats.count(), 0);
    }

    #[test]
    fn a_late_start_without_a_run_id_identifies_only_the_early_completion() {
        let mut seats = Seats::default();
        assert!(seats.reserve("a", "first", 1));
        seats.observe(activity("t", "", true));
        seats.observe(activity("t", "a", false));
        assert_eq!(seats.count(), 0);
        assert!(seats.reserve("b", "second", 1));
        seats.observe(activity("t", "b", false));
        assert!(!seats.reserve("c", "third", 1));
        seats.observe(activity("t", "a", true));
        assert_eq!(seats.count(), 1);
        seats.observe(activity("t", "b", true));
        assert_eq!(seats.count(), 0);
    }

    #[test]
    fn parallel_grants_and_anonymous_tasks_free_all_their_places() {
        let mut seats = Seats::default();
        assert!(seats.reserve("a", "first", 2));
        assert!(seats.reserve("b", "second", 2));
        seats.observe(activity("t1", "", false));
        seats.observe(activity("t2", "", false));
        assert_eq!(seats.count(), 2);
        seats.observe(activity("t2", "", true));
        assert_eq!(seats.count(), 1);
        seats.observe(activity("t1", "", true));
        assert_eq!(seats.count(), 0);
        assert!(seats.reserve("c", "third", 2));
        assert!(seats.reserve("d", "fourth", 2));
    }

    #[test]
    fn a_later_explicit_call_settles_only_one_of_two_anonymous_tasks() {
        for first in ["a", "b"] {
            let other = if first == "a" { "b" } else { "a" };
            let mut seats = Seats::default();
            assert!(seats.reserve("a", "first", 2));
            assert!(seats.reserve("b", "second", 2));
            seats.observe(activity("t1", "", false));
            seats.observe(activity("t2", "", false));
            seats.observe(activity("t1", first, true));
            assert_eq!(seats.count(), 1);
            assert_eq!(seats.active[0].task, "t2");
            seats.observe(Event::Returned(vec![(other.into(), false)]));
            assert_eq!(seats.count(), 0);
        }
    }

    #[test]
    fn a_cancel_followed_by_an_anonymous_finish_releases_both_places() {
        for cancelled in ["first", "second"] {
            let mut seats = Seats::default();
            assert!(seats.reserve("a", "first", 2));
            assert!(seats.reserve("b", "second", 2));
            seats.observe(activity("t1", "", false));
            seats.observe(Event::Cancel(cancelled.into()));
            assert_eq!(seats.count(), 1);
            seats.observe(activity("t1", "", true));
            assert_eq!(seats.count(), 0);
        }
    }

    #[test]
    fn an_ambiguous_launch_cannot_take_the_wrong_grant() {
        let mut seats = Seats::default();
        assert!(seats.reserve("a", "first", 2));
        assert!(seats.reserve("b", "second", 2));
        let task = |call: &str, end: bool| Event::Task {
            call: call.into(),
            task: "t2".into(),
            run: String::new(),
            agent: String::new(),
            start: !end,
            end,
        };
        seats.observe(task("", false));
        seats.observe(Event::Cancel("first".into()));
        seats.observe(task("b", true));
        assert_eq!(seats.count(), 0);
    }
}
