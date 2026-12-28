//! Commands that an assistant left running and went on without, such as a server. They
//! belong to its process and end with it. The list is what the assistant tells, never a
//! look at the processes of the computer.
use crate::{
    json::{Value, quote},
    model::clean,
    subscription::codex_steps::script,
};
use std::time::Instant;

pub(crate) mod agy;
mod does;
mod planned;
mod shown;
pub use does::does;
pub use shown::Shown;

/// Nobody reads a longer list.
pub const MAX: usize = 32;
const TITLE: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chore {
    /// The name by which it can be ended.
    pub id: String,
    /// The command, or what the assistant says that it does.
    pub title: String,
    pub since: Instant,
    /// It can be ended by itself.
    pub ends: bool,
}
/// A command of Codex. It is a chore from the end of its turn on.
#[derive(Debug)]
struct Command {
    chore: Chore,
    thread: String,
    turn: String,
    process: String,
    left: bool,
}
/// How an assistant is asked to end a command.
#[derive(Debug, PartialEq)]
pub(crate) enum End {
    /// A whole message to Codex.
    Line(String),
    /// What Claude Code is asked in a message of its own form.
    Request(String),
}
impl End {
    /// A command or a sub-agent of Claude Code.
    pub(crate) fn task(id: &str) -> Self {
        let id = quote(id);
        Self::Request(format!(r#"{{"subtype":"stop_task","task_id":{id}}}"#))
    }
}
#[derive(Debug, Default)]
pub(crate) struct Chores {
    rows: Vec<Chore>,
    commands: Vec<Command>,
    asked: agy::Asked,
    planned: planned::Planned,
    workflow: bool,
}
/// A command in one line, without what only prepares it.
pub fn title(text: &str) -> String {
    let text = does(text).split_whitespace().collect::<Vec<_>>().join(" ");
    clean(&text).chars().take(TITLE).collect()
}
impl Chores {
    pub(crate) fn rows(&self) -> &[Chore] {
        &self.rows
    }
    /// A workflow of Claude Code runs. It comes to an end, and nobody knows that of a command.
    pub(crate) fn workflow(&self) -> bool {
        self.workflow
    }
    pub(crate) fn clear(&mut self) {
        *self = Self::default()
    }
    fn set(&mut self, rows: Vec<Chore>) -> bool {
        let new = rows != self.rows;
        self.rows = rows;
        new
    }
    /// Claude Code tells the whole list each time. True when it is another one.
    pub(crate) fn claude(&mut self, v: &Value<'_>) -> bool {
        if v["type"].text() != "system" || v["subtype"].text() != "background_tasks_changed" {
            return false;
        }
        // Agents have a list of their own. The one of a workflow does not name them, so it
        // stands here as a whole.
        let command = |t: &&Value<'_>| {
            let kind = t["task_type"].text();
            let known = matches!(kind, "local_bash" | "local_workflow");
            !t["ambient"].yes() && (known || kind.starts_with("monitor"))
        };
        let row = |t: &Value<'_>| {
            let id = t["task_id"].text();
            let known = self.rows.iter().find(|c| c.id == id);
            (!id.is_empty() && id.len() <= 256).then(|| Chore {
                id: id.into(),
                title: title(t["description"].text()),
                since: known.map_or_else(Instant::now, |c| c.since),
                ends: true,
            })
        };
        let workflow = |t: &Value<'_>| t["task_type"].text() == "local_workflow";
        self.workflow = v["tasks"].items().iter().any(workflow);
        let tasks = v["tasks"].items().iter().filter(command);
        let mut rows: Vec<_> = tasks.filter_map(row).take(MAX).collect();
        rows.extend(self.planned.chores());
        self.set(rows)
    }
    /// Codex tells of each command when it starts and when it has ended. What still runs
    /// at the end of its turn was left on purpose.
    pub(crate) fn codex(&mut self, v: &Value<'_>) -> bool {
        let p = &v["params"];
        let item = &p["item"];
        match v["method"].text() {
            "item/started" if item["type"].text() == "commandExecution" => {
                if self.commands.len() < 256 {
                    let process = item["processId"].text();
                    self.commands.push(Command {
                        chore: Chore {
                            id: item["id"].text().into(),
                            title: title(&script(item["command"].text())),
                            since: Instant::now(),
                            ends: !process.is_empty(),
                        },
                        thread: p["threadId"].text().into(),
                        turn: p["turnId"].text().into(),
                        process: process.into(),
                        left: false,
                    })
                }
                return false;
            }
            "item/completed" => self.commands.retain(|c| c.chore.id != item["id"].text()),
            "turn/completed" => {
                let turn = p["turn"]["id"].text();
                let ended = self.commands.iter_mut().filter(|c| c.turn == turn);
                ended.for_each(|c| c.left = true)
            }
            _ => return false,
        }
        let left = self.commands.iter().filter(|c| c.left);
        let rows = left.map(|c| c.chore.clone()).take(MAX).collect();
        self.set(rows)
    }
    /// What ends one.
    pub(crate) fn end(&self, id: &str) -> Option<End> {
        self.rows.iter().find(|c| c.id == id && c.ends)?;
        let Some(c) = self.commands.iter().find(|c| c.chore.id == id) else {
            return Some(End::task(id));
        };
        Some(End::Line(format!(
            r#"{{"method":"thread/backgroundTerminals/terminate","id":"huddlemux-end","params":{{"threadId":{},"processId":{}}}}}"#,
            quote(&c.thread),
            quote(&c.process)
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn titles(c: &Chores) -> Vec<&str> {
        c.rows().iter().map(|c| c.title.as_str()).collect()
    }
    #[test]
    fn claude_code_tells_the_whole_list() {
        let mut chores = Chores::default();
        let mut see = |tasks: &str| {
            let line = format!(
                r#"{{"type":"system","subtype":"background_tasks_changed","tasks":[{tasks}]}}"#
            );
            let new = chores.claude(&json::parse(line.as_bytes()).unwrap());
            (new, titles(&chores).join("|"))
        };
        let server = r#"{"task_id":"b1","task_type":"local_bash","description":"npm run\n dev"}"#;
        let agent = r#"{"task_id":"a1","task_type":"local_agent","description":"Ara"}"#;
        let own = r#"{"task_id":"b2","task_type":"local_bash","description":"iç","ambient":true}"#;
        assert_eq!(
            see(&format!("{server},{agent},{own}")),
            (true, "npm run dev".into())
        );
        assert_eq!(see(server), (false, "npm run dev".into()));
        assert_eq!(see(""), (true, String::new()));
        let v = json::parse(br#"{"type":"system","subtype":"init","tasks":[]}"#).unwrap();
        assert!(!chores.claude(&v));
    }
    #[test]
    fn a_workflow_runs_in_the_background_like_a_command() {
        let line = br#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"w1f0hc80v","run_id":"0my787tfm-050c7f0f","task_type":"local_workflow","description":"iki ajan","start_time":1798459274434}]}"#;
        let mut chores = Chores::default();
        assert!(chores.claude(&json::parse(line).unwrap()));
        assert_eq!(titles(&chores), ["iki ajan"]);
        let request = r#"{"subtype":"stop_task","task_id":"w1f0hc80v"}"#;
        assert_eq!(chores.end("w1f0hc80v"), Some(End::Request(request.into())));
    }
    #[test]
    fn a_name_begins_with_the_command_and_not_with_what_prepares_it() {
        for (text, name) in [
            (
                "export PATH=/opt/bin:$PATH\n\n# hızlı\nset -e\nnpm  test\nls",
                "npm test ls",
            ),
            ("export A=1", "export A=1"),
            ("export A=1 && make\nls", "make ls"),
            ("d=\"/var/T/x\"; npm\ttest", "npm test"),
            ("", ""),
        ] {
            assert_eq!(title(text), name)
        }
    }
    #[test]
    fn a_command_of_codex_is_named_without_the_shell_that_runs_it() {
        let mut chores = Chores::default();
        let begun = r#"{"method":"item/started","params":{"threadId":"t","turnId":"u","item":{"type":"commandExecution","id":"a","processId":"7","command":"/bin/zsh -lc 'd=\"/var/T/x\"; npm run dev'"}}}"#;
        let over = r#"{"method":"turn/completed","params":{"turn":{"id":"u"}}}"#;
        for line in [begun, over] {
            chores.codex(&json::parse(line.as_bytes()).unwrap());
        }
        assert_eq!(titles(&chores), ["npm run dev"]);
    }
    #[test]
    fn a_command_of_codex_is_a_chore_after_its_turn() {
        let mut chores = Chores::default();
        let mut see = |line: &str| {
            let new = chores.codex(&json::parse(line.as_bytes()).unwrap());
            (new, titles(&chores).join("|"))
        };
        let begun = |id: &str, process: &str| {
            format!(
                r#"{{"method":"item/started","params":{{"threadId":"t","turnId":"u","item":{{"type":"commandExecution","id":"{id}","processId":"{process}","command":"komut {id}"}}}}}}"#
            )
        };
        let ended = |id: &str| {
            format!(r#"{{"method":"item/completed","params":{{"item":{{"id":"{id}"}}}}}}"#)
        };
        assert_eq!(see(&begun("a", "7")), (false, String::new()));
        assert_eq!(see(&begun("b", "")), (false, String::new()));
        assert_eq!(see(&begun("c", "9")), (false, String::new()));
        assert_eq!(see(&ended("a")), (false, String::new()));
        let over = r#"{"method":"turn/completed","params":{"turn":{"id":"u"}}}"#;
        assert_eq!(see(over), (true, "komut b|komut c".into()));
        assert_eq!(chores.end("b"), None, "it cannot be told apart");
        let Some(End::Line(end)) = chores.end("c") else {
            panic!("no way to end it")
        };
        assert!(end.contains(r#""threadId":"t","processId":"9""#), "{end}");
        let v = ended("c");
        assert!(chores.codex(&json::parse(v.as_bytes()).unwrap()));
        assert_eq!((titles(&chores), chores.end("c")), (vec!["komut b"], None));
    }
    #[test]
    fn a_command_of_claude_code_is_ended_by_its_name() {
        let line = br#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b\"1","task_type":"local_bash","description":"x"}]}"#;
        let mut chores = Chores::default();
        chores.claude(&json::parse(line).unwrap());
        let request = r#"{"subtype":"stop_task","task_id":"b\"1"}"#;
        assert_eq!(chores.end("b\"1"), Some(End::Request(request.into())));
        assert_eq!(chores.end("b2"), None);
    }
}
