//! Which command of Claude Code stands behind the name of a task. The list of what runs has
//! only a few words about each. The command stands in the call, and the name of the task and
//! the file with its output in the result of that call.
use super::{Chores, Log, MAX, whole};
use crate::json::Value;
use std::{collections::VecDeque, path::PathBuf};

/// Calls whose results are awaited. Each command of a turn is one.
const CALLS: usize = 128;

#[derive(Debug, Default)]
pub(super) struct Details {
    calls: VecDeque<(String, String)>,
    known: VecDeque<Known>,
}
#[derive(Debug)]
struct Known {
    task: String,
    command: String,
    log: Log,
}
impl Details {
    pub(super) fn of(&self, task: &str) -> (String, Log) {
        let known = self.known.iter().find(|k| k.task == task);
        known.map_or_else(Default::default, |k| (k.command.clone(), k.log.clone()))
    }
    fn asks(&mut self, part: &Value<'_>) {
        let (id, command) = (part["id"].text(), part["input"]["command"].text());
        if id.is_empty() || id.len() > 256 || command.is_empty() {
            return;
        }
        if self.calls.iter().any(|(call, _)| call == id) {
            return;
        }
        if self.calls.len() >= CALLS {
            self.calls.pop_front();
        }
        self.calls.push_back((id.into(), whole(command)))
    }
    /// The task that this result has begun.
    fn hears(&mut self, part: &Value<'_>, told: &Value<'_>) -> Option<String> {
        let id = part["tool_use_id"].text();
        let at = self.calls.iter().position(|(call, _)| call == id)?;
        let (_, command) = self.calls.remove(at)?;
        let task = ["backgroundTaskId", "taskId"].map(|key| told[key].text());
        let task = task.into_iter().find(|task| !task.is_empty())?;
        let path = PathBuf::from(told["backgroundOutputPath"].text());
        let log = match path.is_absolute() {
            true => Log::File(path),
            false => Log::None,
        };
        self.known.retain(|k| k.task != task);
        if self.known.len() >= 2 * MAX {
            self.known.pop_front();
        }
        self.known.push_back(Known {
            task: task.into(),
            command,
            log,
        });
        Some(task.into())
    }
}
impl Chores {
    /// One line of an answer, also of a sub-agent. True when a command of the list became
    /// known by it.
    pub(crate) fn details(&mut self, v: &Value<'_>) -> bool {
        let mut new = false;
        for part in v["message"]["content"].items() {
            match part["type"].text() {
                "tool_use" => self.details.asks(part),
                "tool_result" => {
                    let task = self.details.hears(part, &v["tool_use_result"]);
                    let row = task.and_then(|task| self.rows.iter_mut().find(|c| c.id == task));
                    if let Some(row) = row {
                        (row.command, row.log) = self.details.of(&row.id);
                        new = true
                    }
                }
                _ => (),
            }
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn sees(chores: &mut Chores, line: &str) -> bool {
        let v = json::parse(line.as_bytes()).unwrap();
        chores.details(&v) | chores.claude(&v)
    }
    const CALL: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"cd web\nnpm run dev","description":"Sunucu","run_in_background":true}}]}}"#;
    const LIST: &str = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_bash","description":"Sunucu"}]}"#;
    #[cfg(unix)]
    const PATH: &str = "/tmp/claude/tasks/b1.output";
    #[cfg(windows)]
    const PATH: &str = "C:/claude/tasks/b1.output";

    fn result(told: &str) -> String {
        format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"toolu_1","content":"x"}}]}},"tool_use_result":{told}}}"#
        )
    }
    #[test]
    fn a_command_is_known_as_a_whole_and_with_its_output() {
        let told = format!(r#"{{"backgroundTaskId":"b1","backgroundOutputPath":"{PATH}"}}"#);
        // The list comes before the result, or after it.
        for first in [true, false] {
            let mut chores = Chores::default();
            assert!(!sees(&mut chores, CALL));
            if first {
                assert!(sees(&mut chores, LIST));
                assert!(chores.rows()[0].command.is_empty());
                assert!(sees(&mut chores, &result(&told)));
            } else {
                assert!(!sees(&mut chores, &result(&told)));
                assert!(sees(&mut chores, LIST));
            }
            let row = &chores.rows()[0];
            assert_eq!(row.title, "Sunucu");
            assert_eq!(row.command, "cd web\nnpm run dev");
            assert_eq!(row.log, Log::File(PATH.into()));
            assert!(!sees(&mut chores, LIST), "nothing is new");
        }
    }
    #[test]
    fn a_command_that_ran_at_once_leaves_nothing() {
        let mut chores = Chores::default();
        sees(&mut chores, CALL);
        assert!(!sees(&mut chores, &result(r#"{"stdout":"ok"}"#)));
        assert!(chores.details.calls.is_empty() && chores.details.known.is_empty());
    }
    #[test]
    fn a_path_that_is_none_is_not_read() {
        let mut chores = Chores::default();
        sees(&mut chores, CALL);
        sees(&mut chores, LIST);
        let told = r#"{"backgroundTaskId":"b1","backgroundOutputPath":"b1.output"}"#;
        assert!(sees(&mut chores, &result(told)));
        assert_eq!(chores.rows()[0].log, Log::None);
    }
}
