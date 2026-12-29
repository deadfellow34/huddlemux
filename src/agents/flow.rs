//! The agents that a workflow of Claude Code has started. No line begins or ends one of them
//! by itself: the news of the workflow lists them all whenever one has got further, and says
//! between that how many tools each has used.
use super::{Agent, MAX, Roster, Status, key, public, replace};
use crate::json::Value;
use std::collections::BTreeSet;

/// Workflows that are told apart at a time.
const FLOWS: usize = 16;

#[derive(Default, Clone, Debug)]
pub(super) struct Flows(Vec<Flow>);
#[derive(Clone, Debug)]
struct Flow {
    task: String,
    /// Those that got a row. One that is over and gone from the list does not come back.
    seen: BTreeSet<u64>,
    /// It has ended. Lines that come late begin nothing any more.
    over: bool,
}
impl Flows {
    fn of(&mut self, task: &str) -> &mut Flow {
        let known = self.0.iter().position(|f| f.task == task);
        let at = known.unwrap_or_else(|| {
            if self.0.len() >= FLOWS {
                let over = self.0.iter().position(|f| f.over);
                self.0.remove(over.unwrap_or(0));
            }
            self.0.push(Flow {
                task: task.into(),
                seen: BTreeSet::new(),
                over: false,
            });
            self.0.len() - 1
        });
        &mut self.0[at]
    }
    fn knows(&self, task: &str) -> bool {
        self.0.iter().any(|f| f.task == task)
    }
}
/// The place in its workflow is the only name that an agent has from the beginning.
fn name(task: &str, index: u64) -> String {
    format!("{task}#{index}")
}
fn status(v: &Value<'_>) -> Option<Status> {
    Some(match v["state"].text() {
        // It waits until one of those before it is done.
        "start" if !v["startedAt"].exists() => Status::Waiting,
        "start" | "progress" => Status::Running,
        "done" => Status::Complete,
        "error" => Status::Failed,
        _ => return None,
    })
}
impl Agent {
    /// The name of the background work that it belongs to. Empty when it was started by
    /// itself. It ends only together with that work.
    pub fn flow(&self) -> &str {
        &self.flow
    }
    /// What it did last, and what came of it.
    fn deeds(&mut self, v: &Value<'_>) {
        let (tool, what) = (v["lastToolName"].text(), v["lastToolSummary"].text());
        let whole = format!("{tool}: {what}");
        // A command that nobody else may read is left out, and only the tool is named.
        let last = match what.is_empty() || public(&whole).is_empty() {
            true => tool,
            false => &whole,
        };
        for words in [last, v["error"].text(), v["resultPreview"].text()] {
            // Each list tells it once more.
            if !self.history.contains(&public(words)) {
                self.note(words)
            }
        }
    }
}
impl Roster {
    /// The line is about a workflow or its agents.
    pub(crate) fn tells_flow(&self, v: &Value<'_>) -> bool {
        v["task_type"].text() == "local_workflow"
            || v["workflow_progress"].exists()
            || v["workflow_agent_tool_calls"].exists()
            || self.flows.knows(v["task_id"].text())
    }
    pub(super) fn flow(&mut self, kind: &str, v: &Value<'_>) {
        let task = v["task_id"].text();
        if !key(task) || task.len() > 128 {
            return;
        }
        let flow = self.flows.of(task);
        flow.over &= kind != "task_started";
        for agent in v["workflow_progress"].items() {
            if agent["type"].text() == "workflow_agent" {
                self.member(task, agent)
            }
        }
        for used in v["workflow_agent_tool_calls"].items() {
            let row = used["index"].number().map(|index| name(task, index));
            if let Some(i) = row.and_then(|name| self.find(&name)) {
                let a = &mut self.rows[i];
                a.tools = used["toolCalls"].number().or(a.tools);
                a.updated = std::time::Instant::now()
            }
        }
        let told = match kind {
            "task_updated" => &v["patch"]["status"],
            "task_notification" => &v["status"],
            _ => return,
        };
        if let Some(end) = Status::parse(told.text()).filter(|s| !s.live()) {
            self.flow_ends(task, end)
        }
    }
    fn member(&mut self, task: &str, v: &Value<'_>) {
        let (Some(index), Some(status)) = (v["index"].number::<u64>(), status(v)) else {
            return;
        };
        let name = name(task, index);
        let flow = self.flows.of(task);
        let (over, seen) = (flow.over, flow.seen.contains(&index));
        // One that works always gets a row, as soon as there is room. One that is over takes
        // no place from another.
        let late = seen || over || self.rows.len() >= MAX;
        if over && status.live() || !status.live() && late && !self.contains(&name) {
            return;
        }
        let Some(a) = self.get(&[&name], "", true, "") else {
            return;
        };
        a.flow = task.into();
        a.background = true;
        a.named(v["agentId"].text());
        a.settings(v);
        replace(&mut a.title, v["label"].text());
        replace(&mut a.role, v["phaseTitle"].text());
        a.usage(v["tokens"].number().filter(|&n: &u64| n > 0));
        a.tools = v["toolCalls"].number().or(a.tools);
        a.deeds(v);
        if a.status != status {
            // The time in the queue is no work.
            let queued = (a.status == Status::Waiting).then_some(0);
            a.set(status, v["durationMs"].number().or(queued))
        }
        self.flows.of(task).seen.insert(index);
        if let Some(i) = self.find(&name) {
            self.follow(i);
        }
    }
    /// Those that still work end with it.
    fn flow_ends(&mut self, task: &str, end: Status) {
        let rows = self.rows.iter_mut();
        for a in rows.filter(|a| a.flow == task && a.status.live()) {
            a.set(end, None)
        }
        self.flows.of(task).over = true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn tell(r: &mut Roster, line: &str) {
        r.claude(&parse(line.as_bytes()).unwrap())
    }
    fn agent(index: u64, state: &str, more: &str) -> String {
        format!(
            r#"{{"type":"workflow_agent","index":{index},"label":"iş {index}","phaseTitle":"Bir","model":"claude-haiku-5-5","state":"{state}"{more}}}"#
        )
    }
    fn news(kind: &str, more: &str, agents: &[String]) -> String {
        format!(
            r#"{{"type":"system","subtype":"{kind}","task_id":"w1","tool_use_id":"toolu_1"{more},"workflow_progress":[{{"type":"workflow_phase","index":1,"title":"Bir"}},{}]}}"#,
            agents.join(",")
        )
    }
    fn begun(id: &str) -> String {
        format!(r#","startedAt":1798524826867,"agentId":"{id}""#)
    }
    fn seen(r: &Roster) -> Vec<(&str, Status, Option<u64>)> {
        let rows = r.rows.iter();
        rows.map(|a| (a.title.as_str(), a.status, a.tools))
            .collect()
    }
    const START: &str = r#"{"type":"system","subtype":"task_started","task_id":"w1","tool_use_id":"toolu_1","description":"iki ajan","task_type":"local_workflow","workflow_name":"mini"}"#;

    #[test]
    fn the_agents_of_a_workflow_stand_in_the_list_with_what_they_do() {
        let mut r = Roster::default();
        tell(&mut r, START);
        assert!(r.rows.is_empty(), "the workflow itself is no agent");
        let two = [agent(1, "start", &begun("a4")), agent(2, "start", "")];
        tell(&mut r, &news("task_progress", "", &two));
        assert_eq!(
            seen(&r),
            [
                ("iş 1", Status::Running, None),
                ("iş 2", Status::Waiting, None)
            ]
        );
        let a = &r.rows[0];
        assert_eq!((a.id(), a.flow(), a.role.as_str()), ("a4", "w1", "Bir"));
        assert_eq!(a.model, "claude-haiku-5-5");
        // Between the lists only the tools are counted.
        let used = r#"{"type":"system","subtype":"task_progress","task_id":"w1","workflow_agent_tool_calls":[{"index":1,"toolCalls":3},{"index":9,"toolCalls":1}]}"#;
        tell(&mut r, used);
        assert_eq!(seen(&r)[0].2, Some(3));
        let done = r#","agentId":"a4","startedAt":1,"tokens":13974,"toolCalls":4,"durationMs":8064,"lastToolName":"Bash","lastToolSummary":"npm test","resultPreview":"Bitti""#;
        let two = [agent(1, "done", done), agent(2, "progress", &begun("b7"))];
        for _ in 0..3 {
            tell(&mut r, &news("task_progress", "", &two))
        }
        let a = &r.rows[0];
        assert_eq!((a.status, a.millis()), (Status::Complete, 8064));
        assert_eq!((a.tokens, a.tools), (Some(13974), Some(4)));
        assert_eq!(a.history, ["Bash: npm test", "Bitti"]);
        assert_eq!((r.rows[1].id(), r.rows[1].status), ("b7", Status::Running));
    }
    #[test]
    fn a_command_with_a_secret_is_named_by_its_tool() {
        let mut r = Roster::default();
        let secret = r#","agentId":"a4","startedAt":1,"lastToolName":"Bash","lastToolSummary":"TOKEN=abc ./deploy""#;
        tell(
            &mut r,
            &news("task_progress", "", &[agent(1, "progress", secret)]),
        );
        assert_eq!(r.rows[0].history, ["Bash"]);
    }
    #[test]
    fn those_that_work_end_with_their_workflow() {
        for (kind, end, status) in [
            (
                "task_notification",
                r#","status":"completed""#,
                Status::Complete,
            ),
            (
                "task_notification",
                r#","status":"stopped""#,
                Status::Stopped,
            ),
            (
                "task_updated",
                r#","patch":{"status":"killed"}"#,
                Status::Stopped,
            ),
            (
                "task_updated",
                r#","patch":{"status":"failed"}"#,
                Status::Failed,
            ),
        ] {
            let mut r = Roster::default();
            let two = [agent(1, "progress", &begun("a4")), agent(2, "start", "")];
            tell(&mut r, &news("task_progress", "", &two));
            assert!(r.running());
            let over = format!(r#"{{"type":"system","subtype":"{kind}","task_id":"w1"{end}}}"#);
            tell(&mut r, &over);
            assert!(r.rows.iter().all(|a| a.status == status), "{kind}{end}");
            assert!(!r.running());
        }
    }
    #[test]
    fn one_that_the_next_message_left_behind_does_not_come_back() {
        let mut r = Roster::default();
        let first = [
            agent(1, "done", &begun("a4")),
            agent(2, "progress", &begun("b7")),
        ];
        tell(&mut r, &news("task_progress", "", &first));
        r.move_on();
        tell(&mut r, &news("task_progress", "", &first));
        assert_eq!(seen(&r), [("iş 2", Status::Running, None)]);
        // Also when none of them worked at that moment.
        let both = [agent(1, "done", ""), agent(2, "done", "")];
        tell(&mut r, &news("task_progress", "", &both));
        r.move_on();
        let third = [&both[..], &[agent(3, "start", &begun("c1"))]].concat();
        tell(&mut r, &news("task_progress", "", &third));
        assert_eq!(seen(&r), [("iş 3", Status::Running, None)]);
    }
    #[test]
    fn one_that_failed_can_begin_again() {
        let mut r = Roster::default();
        let states = [
            ("error", Status::Failed),
            ("start", Status::Running),
            ("done", Status::Complete),
        ];
        for (state, status) in states {
            let row = [agent(1, state, &begun("a4"))];
            tell(&mut r, &news("task_progress", "", &row));
            assert_eq!((r.rows.len(), r.rows[0].status), (1, status), "{state}");
        }
    }
    #[test]
    fn a_long_workflow_pushes_no_working_agent_out() {
        let mut r = Roster::default();
        let many: Vec<_> = (1..=MAX as u64 + 8)
            .map(|i| match i {
                1 => agent(i, "progress", &begun("a4")),
                _ => agent(i, "done", &begun(&format!("d{i}"))),
            })
            .collect();
        for _ in 0..2 {
            tell(&mut r, &news("task_progress", "", &many));
            assert_eq!(r.rows.len(), MAX);
            assert!(r.contains("w1#1") && r.running());
        }
    }
    #[test]
    fn one_that_found_no_room_comes_when_another_is_over() {
        let mut r = Roster::default();
        let last = MAX as u64 + 3;
        let list = |done: u64| -> Vec<_> {
            (1..=last)
                .map(|i| match i <= done {
                    true => agent(i, "done", ""),
                    false => agent(i, "start", ""),
                })
                .collect()
        };
        tell(&mut r, &news("task_progress", "", &list(0)));
        assert_eq!(r.rows.len(), MAX);
        // The first list only makes room, and the next one fills it.
        for _ in 0..2 {
            tell(&mut r, &news("task_progress", "", &list(MAX as u64)))
        }
        assert!(r.running() && r.contains(&format!("w1#{last}")));
        tell(&mut r, &news("task_progress", "", &list(last)));
        assert!(!r.running());
    }
    #[test]
    fn a_line_after_the_end_starts_nothing_again() {
        let mut r = Roster::default();
        let two = [
            agent(1, "done", &begun("a4")),
            agent(2, "progress", &begun("b7")),
        ];
        tell(&mut r, &news("task_progress", "", &two));
        let over = r#"{"type":"system","subtype":"task_updated","task_id":"w1","patch":{"status":"killed"}}"#;
        tell(&mut r, over);
        tell(&mut r, &news("task_progress", "", &two));
        assert_eq!(r.rows[1].status, Status::Stopped);
        r.move_on();
        let end = r#","status":"stopped""#;
        tell(&mut r, &news("task_notification", end, &two));
        assert!(r.rows.is_empty(), "{:?}", seen(&r));
    }
    #[test]
    fn an_agent_of_a_workflow_cannot_be_ended_alone() {
        let mut r = Roster::default();
        tell(
            &mut r,
            &news("task_progress", "", &[agent(1, "progress", &begun("a4"))]),
        );
        assert!(!r.works("a4"));
        let wire = r.rows[0].encode();
        let there = Agent::decode(&parse(wire.as_bytes()).unwrap()).unwrap();
        assert!(!there.flow().is_empty() && there.flow() != "w1", "{wire}");
        assert_eq!(there.flow(), crate::chores::alias("w1"));
    }
}
