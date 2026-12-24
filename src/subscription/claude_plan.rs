//! The to-do list of Claude Code as the plan of the chat. Older versions send all
//! of it with TodoWrite. Newer ones create and update single tasks by id, and the
//! list stays with the session, so it lives longer than one turn.
use super::claude_steps::{details, words};
use crate::{json::Value, progress::plan_row, stream::detail::head};
use std::collections::HashMap;

/// Calls that only keep the list. They are no steps of their own.
pub(super) const TOOLS: [&str; 4] = ["TodoWrite", "TaskCreate", "TaskUpdate", "TaskList"];
const ROWS: usize = 64;
const CALLS: usize = 256;

struct Row {
    id: String,
    status: String,
    text: String,
}
impl Row {
    fn new(id: &str, status: &str, text: &str) -> Option<Self> {
        (id.len() <= 160 && !text.trim().is_empty()).then(|| Self {
            id: id.into(),
            status: head(status, 40).into(),
            text: head(text.trim(), 1280).into(),
        })
    }
}
enum Call {
    Todos(Vec<Row>),
    Create(String),
    Update(String, String, String),
    List,
}
#[derive(Default)]
pub(crate) struct Plan {
    rows: Vec<Row>,
    /// A call changes the list only when its result says that it worked.
    calls: HashMap<String, Call>,
}
impl Plan {
    /// A finished list belongs to the turn that finished it.
    pub(crate) fn begin(&mut self) {
        if self.rows.iter().all(|r| r.status == "completed") {
            self.rows.clear()
        }
    }
    /// Follows one line of the session. Gives the whole list when it changed.
    pub(crate) fn observe(&mut self, line: &Value<'_>) -> Option<Vec<String>> {
        let nested = !line["parent_tool_use_id"].text().is_empty();
        let mut changed = false;
        for part in line["message"]["content"].items() {
            match part["type"].text() {
                "tool_use" => self.call(part, nested),
                "tool_result" => changed |= self.result(line, part).is_some(),
                _ => {}
            }
        }
        let rows = || {
            self.rows
                .iter()
                .filter_map(|r| plan_row(&r.status, &r.text))
        };
        changed.then(|| rows().collect())
    }
    fn call(&mut self, part: &Value<'_>, nested: bool) {
        let (id, args) = (part["id"].text(), &part["input"]);
        let text = |key: &str| head(args[key].text().trim(), 1280).to_owned();
        let call = match part["name"].text() {
            // Sub-agents share the tasks of the session, but not this older list.
            "TodoWrite" if !nested => {
                let row = |t: &Value<'_>| Row::new("", t["status"].text(), t["content"].text());
                let rows = args["todos"].items().iter().filter_map(row);
                Call::Todos(rows.take(ROWS).collect())
            }
            "TaskCreate" => Call::Create(text("subject")),
            "TaskUpdate" => Call::Update(text("taskId"), text("status"), text("subject")),
            "TaskList" => Call::List,
            _ => return,
        };
        if !id.is_empty() && id.len() <= 160 && self.calls.len() < CALLS {
            self.calls.insert(id.into(), call);
        }
    }
    /// None when the list stays as it was.
    fn result(&mut self, line: &Value<'_>, part: &Value<'_>) -> Option<()> {
        let id = part["tool_use_id"].text();
        let call = self.calls.remove(id)?;
        let skipped = |m: &Value<'_>| m["id"].text() == id && m["non_execution_kind"].exists();
        if part["is_error"].yes() || line["tool_result_meta"].items().iter().any(skipped) {
            return None;
        }
        let (details, words) = (details(line), words(&part["content"]));
        match call {
            Call::Todos(rows) => self.rows = rows,
            Call::Create(subject) => self.create(&details["task"], words, &subject)?,
            Call::Update(id, status, subject) => {
                let worked = match &details["success"] {
                    // Results of sub-agents have no structure, only this sentence.
                    Value::Null => words.starts_with("Updated task #"),
                    success => success.yes(),
                };
                if !worked {
                    return None;
                }
                self.update(&id, &status, &subject)?
            }
            Call::List => {
                let Value::Array(tasks) = &details["tasks"] else {
                    return None;
                };
                let row = |t: &Value<'_>| {
                    Row::new(t["id"].text(), t["status"].text(), t["subject"].text())
                };
                self.rows = tasks.iter().filter_map(row).take(ROWS).collect()
            }
        }
        Some(())
    }
    fn create(&mut self, task: &Value<'_>, words: &str, asked: &str) -> Option<()> {
        let told = words.strip_prefix("Task #");
        let told = told.and_then(|s| s.split_once(" created successfully: "));
        let (id, subject) = match task["id"].text() {
            "" => told?,
            id => (id, task["subject"].text()),
        };
        let subject = if subject.trim().is_empty() {
            asked
        } else {
            subject
        };
        let row = Row::new(id, "pending", subject)?;
        if self.rows.len() >= ROWS {
            // Make room with the oldest finished task, if there is one.
            let done = self.rows.iter().position(|r| r.status == "completed")?;
            self.rows.remove(done);
        }
        self.rows.push(row);
        Some(())
    }
    fn update(&mut self, id: &str, status: &str, subject: &str) -> Option<()> {
        let i = self
            .rows
            .iter()
            .position(|r| !id.is_empty() && r.id == id)?;
        if status == "deleted" {
            self.rows.remove(i);
            return Some(());
        }
        let row = &mut self.rows[i];
        if matches!(status, "pending" | "in_progress" | "completed") {
            row.status = status.into()
        }
        if !subject.is_empty() {
            row.text = subject.into()
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{parse, quote};

    /// One call with its result. `more` goes beside the message of the result.
    fn run(plan: &mut Plan, name: &str, input: &str, more: &str) -> Option<Vec<String>> {
        let text = quote("Task tool finished.");
        exchange(plan, name, input, &format!(r#""content":{text}"#), more)
    }
    fn exchange(
        plan: &mut Plan,
        name: &str,
        input: &str,
        block: &str,
        more: &str,
    ) -> Option<Vec<String>> {
        let call = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t","name":"{name}","input":{input}}}]}},{more}}}"#
        );
        let result = format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t",{block}}}]}},{more}}}"#
        );
        assert_eq!(plan.observe(&parse(call.as_bytes()).expect(&call)), None);
        plan.observe(&parse(result.as_bytes()).expect(&result))
    }
    fn create(plan: &mut Plan, id: &str, subject: &str) -> Vec<String> {
        let more = format!(r#""tool_use_result":{{"task":{{"id":"{id}","subject":"{subject}"}}}}"#);
        run(
            plan,
            "TaskCreate",
            r#"{"subject":"-","description":"-"}"#,
            &more,
        )
        .unwrap()
    }
    const DONE: &str = r#""tool_use_result":{"success":true}"#;

    #[test]
    fn a_written_list_replaces_the_plan_once_it_worked() {
        let mut plan = Plan::default();
        let input = r#"{"todos":[{"content":"Oku","status":"completed","activeForm":"Okunuyor"},
            {"content":"Yaz","status":"in_progress"},{"content":"Dene","status":"pending"},{"content":" "}]}"#;
        let failed = exchange(
            &mut plan,
            "TodoWrite",
            input,
            r#""is_error":true"#,
            r#""x":0"#,
        );
        assert_eq!(failed, None);
        assert_eq!(
            run(&mut plan, "TodoWrite", input, r#""x":0"#).unwrap(),
            ["Tamamlandı · Oku", "Sürüyor · Yaz", "Bekliyor · Dene"]
        );
        // The list of a sub-agent is its own.
        let nested = r#""parent_tool_use_id":"ajan""#;
        assert_eq!(run(&mut plan, "TodoWrite", r#"{"todos":[]}"#, nested), None);
        assert_eq!(
            run(&mut plan, "TodoWrite", r#"{"todos":[]}"#, r#""x":0"#),
            Some(vec![])
        );
    }

    #[test]
    fn single_tasks_are_created_and_updated_by_id() {
        let mut plan = Plan::default();
        create(&mut plan, "1", "İncele");
        assert_eq!(
            create(&mut plan, "2", "Uygula"),
            ["Bekliyor · İncele", "Bekliyor · Uygula"]
        );
        let mut update = |input: &str, more: &str| run(&mut plan, "TaskUpdate", input, more);
        assert_eq!(
            update(r#"{"taskId":"2","status":"in_progress"}"#, DONE).unwrap(),
            ["Bekliyor · İncele", "Sürüyor · Uygula"]
        );
        for (input, more) in [
            (r#"{"taskId":"9","status":"completed"}"#, DONE),
            (r#"{"status":"completed"}"#, DONE),
            (
                r#"{"taskId":"1","status":"completed"}"#,
                r#""tool_use_result":{"success":false,"error":"-"}"#,
            ),
            // Without a structure and without the known sentence nothing is certain.
            (r#"{"taskId":"1","status":"completed"}"#, r#""x":0"#),
            (
                r#"{"taskId":"1","status":"completed"}"#,
                r#""tool_use_result":{"success":true},"tool_result_meta":[{"id":"t","non_execution_kind":"cancelled"}]"#,
            ),
        ] {
            assert_eq!(update(input, more), None, "{input} {more}");
        }
        assert_eq!(
            update(r#"{"taskId":"1","subject":"Ölç"}"#, DONE).unwrap(),
            ["Bekliyor · Ölç", "Sürüyor · Uygula"]
        );
        assert_eq!(
            update(r#"{"taskId":"1","status":"deleted"}"#, DONE).unwrap(),
            ["Sürüyor · Uygula"]
        );
    }

    #[test]
    fn sub_agents_change_the_shared_tasks_with_sentences() {
        let mut plan = Plan::default();
        create(&mut plan, "1", "İncele");
        let nested = r#""parent_tool_use_id":"ajan""#;
        let made = r#""content":"Task #2 created successfully: Dene: iki kez""#;
        assert_eq!(
            exchange(&mut plan, "TaskCreate", "{}", made, nested).unwrap(),
            ["Bekliyor · İncele", "Bekliyor · Dene: iki kez"]
        );
        let done = r#""content":[{"type":"text","text":"Updated task #1 status"}]"#;
        let input = r#"{"taskId":"1","status":"completed"}"#;
        assert_eq!(
            exchange(&mut plan, "TaskUpdate", input, done, nested).unwrap(),
            ["Tamamlandı · İncele", "Bekliyor · Dene: iki kez"]
        );
        let lost = r#""content":"Task not found""#;
        assert_eq!(exchange(&mut plan, "TaskCreate", "{}", lost, nested), None);
    }

    #[test]
    fn a_listing_is_the_whole_truth() {
        let mut plan = Plan::default();
        create(&mut plan, "1", "Eski");
        let more = r#""tool_use_result":{"tasks":[{"id":"4","subject":"Yeni","status":"in_progress","blockedBy":[]}]}"#;
        assert_eq!(
            run(&mut plan, "TaskList", "{}", more).unwrap(),
            ["Sürüyor · Yeni"]
        );
        assert_eq!(run(&mut plan, "TaskList", "{}", r#""x":0"#), None);
    }

    #[test]
    fn a_finished_list_does_not_return_in_the_next_turn() {
        let mut plan = Plan::default();
        create(&mut plan, "1", "Bir");
        plan.begin();
        assert_eq!(create(&mut plan, "2", "İki").len(), 2);
        for id in ["1", "2"] {
            let input = format!(r#"{{"taskId":"{id}","status":"completed"}}"#);
            run(&mut plan, "TaskUpdate", &input, DONE).unwrap();
        }
        plan.begin();
        assert_eq!(create(&mut plan, "3", "Üç"), ["Bekliyor · Üç"]);
    }

    #[test]
    fn the_list_stays_small() {
        let mut plan = Plan::default();
        for n in 0..ROWS {
            create(&mut plan, &n.to_string(), "Görev");
        }
        let input = r#"{"subject":"Fazla"}"#;
        let more = r#""tool_use_result":{"task":{"id":"x","subject":"Fazla"}}"#;
        assert_eq!(run(&mut plan, "TaskCreate", input, more), None);
        let done = r#"{"taskId":"3","status":"completed"}"#;
        run(&mut plan, "TaskUpdate", done, DONE).unwrap();
        let rows = run(&mut plan, "TaskCreate", input, more).unwrap();
        assert_eq!(
            (rows.len(), rows.last().unwrap().as_str()),
            (ROWS, "Bekliyor · Fazla")
        );
        let long = "ş".repeat(9000);
        run(
            &mut plan,
            "TodoWrite",
            &format!(r#"{{"todos":[{{"content":"{long}"}}]}}"#),
            DONE,
        );
        assert!(plan.rows[0].text.len() <= 1280);
    }
}
