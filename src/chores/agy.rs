//! Commands that Antigravity goes on running in the background. Each one that takes longer
//! than a few seconds becomes such a command: its step is over then, and the assistant waits
//! for it without a word. The log of the chat tells when one begins and when it ends.
use super::{Chore, Chores, Log, MAX, log, title, whole};
use crate::json::Value;

const BEGINS: &str = "Tool is running as a background task with task id: ";
const ASKED: &str = "Task Description: ";
const LOGS: &str = "\nTask logs are available at: ";
const RUN: &str = "run_command";
const TASKS: &str = "manage_task";

/// What the assistant asked last, to know what a row of the log answers.
#[derive(Debug, Default)]
pub(super) struct Asked {
    step: u64,
    calls: Vec<Call>,
    /// Commands that a turn does not wait for, such as a server.
    lasting: Vec<String>,
    /// It has said its word and asked for nothing.
    rests: bool,
}
#[derive(Debug)]
struct Call {
    command: bool,
    lasts: bool,
}
/// The words of the program itself. Everything behind them may be the output of a command.
pub(crate) fn begun(content: &str) -> Option<(&str, &str)> {
    let first = content.lines().next()?;
    let rest = match first.starts_with("Created At: ") {
        true => content[first.len()..].trim_start(),
        false => content,
    };
    let (id, rest) = rest.strip_prefix(BEGINS)?.split_once('\n')?;
    let id = Some(id.trim()).filter(|id| !id.is_empty() && id.len() <= 256)?;
    let command = rest.strip_prefix(ASKED)?;
    Some((id, command.split(LOGS).next().unwrap_or_default()))
}
/// Where it writes what the command prints.
fn log_of(content: &str) -> Log {
    let told = content.split_once(LOGS).map(|(_, rest)| rest);
    let path = told.and_then(|rest| log::path(rest.lines().next()?));
    path.map_or(Log::None, Log::File)
}
/// Who sends a message to the assistant, and what it says.
pub(crate) fn message(content: &str) -> Option<(&str, &str)> {
    let (_, mail) = content.split_once("[Message] ")?;
    let (head, said) = mail.split_once(" content=")?;
    let sender = head
        .split(' ')
        .find_map(|part| part.strip_prefix("sender="));
    Some((sender?, said))
}
/// An argument stands there as JSON of its own.
fn bare<'a>(v: &'a Value<'_>) -> &'a str {
    v.text().trim_matches('"')
}
impl Chores {
    /// One row of the log. True when the list is another one.
    pub(crate) fn agy(&mut self, row: &Value<'_>) -> bool {
        match row["type"].text() {
            "USER_INPUT" => {
                self.asked.rests = false;
                false
            }
            "PLANNER_RESPONSE" => self.asks(row),
            "SYSTEM_MESSAGE" => self.hears(row["content"].text()),
            _ if row["status"].text() == "RUNNING" => self.begins(row),
            _ => false,
        }
    }
    fn asks(&mut self, row: &Value<'_>) -> bool {
        let calls = row["tool_calls"].items();
        self.asked.step = row["step_index"].number().unwrap_or(u64::MAX);
        self.asked.rests = calls.is_empty();
        let lasts = |v: &Value<'_>| v.yes() || bare(v) == "true";
        let call = |v: &Value<'_>| Call {
            command: v["name"].text() == RUN,
            lasts: lasts(&v["args"]["IsDaemon"]),
        };
        self.asked.calls = calls.iter().take(64).map(call).collect();
        let mut new = false;
        for call in calls.iter().filter(|v| v["name"].text() == TASKS) {
            let args = &call["args"];
            if bare(&args["Action"]) == "kill" {
                new |= self.leaves(bare(&args["TaskId"]))
            }
        }
        new
    }
    fn begins(&mut self, row: &Value<'_>) -> bool {
        let Some((id, command)) = begun(row["content"].text()) else {
            return false;
        };
        let step = row["step_index"].number::<u64>();
        let place = step.and_then(|n| n.checked_sub(self.asked.step)?.checked_sub(1));
        let call = place.and_then(|n| self.asked.calls.get(n as usize));
        let known = self.rows.iter().any(|c| c.id == id);
        if known || self.rows.len() >= MAX || call.is_some_and(|c| !c.command) {
            return false;
        }
        if call.is_some_and(|c| c.lasts) {
            self.asked.lasting.push(id.into())
        }
        self.rows.push(Chore {
            command: whole(command),
            log: log_of(row["content"].text()),
            ..Chore::new(id, title(command))
        });
        true
    }
    fn hears(&mut self, content: &str) -> bool {
        let Some((sender, said)) = message(content) else {
            return false;
        };
        if sender == "system" {
            let all = ["", "subagents and "]
                .map(|more| format!("[Notice] All your {more}background tasks have been stopped"));
            let all = all.iter().any(|words| said.starts_with(words));
            return all && self.only(|_| false);
        }
        let own = said.strip_prefix("Task id \"");
        let own = own.and_then(|said| said.strip_prefix(sender));
        own.is_some_and(|said| said.starts_with("\" ")) && self.leaves(sender)
    }
    /// The one with this name, with or without that of the chat, is over.
    fn leaves(&mut self, name: &str) -> bool {
        !name.is_empty()
            && self.only(|id| id != name && id.rsplit('/').next().is_none_or(|n| n != name))
    }
    fn only(&mut self, stays: impl Fn(&str) -> bool) -> bool {
        let before = self.rows.len();
        self.rows.retain(|c| stays(&c.id));
        self.asked.lasting.retain(|id| stays(id));
        self.rows.len() != before
    }
    /// One of the commands keeps the turn open. A server does not.
    pub(crate) fn awaited(&self) -> bool {
        let lasts = |c: &Chore| self.asked.lasting.contains(&c.id);
        self.rows.iter().any(|c| !lasts(c))
    }
    /// The assistant does nothing but wait for a command.
    pub(crate) fn waits(&self) -> bool {
        self.asked.rests && self.awaited()
    }
    /// It got another message and has something to say again.
    pub(crate) fn told(&mut self) {
        self.asked.rests = false
    }
    /// The turn is over, and with it all that it waited for. True when the list is another
    /// one.
    pub(crate) fn turn_ends(&mut self) -> bool {
        self.asked.rests = false;
        let lasting = std::mem::take(&mut self.asked.lasting);
        let new = self.only(|id| lasting.iter().any(|l| l == id));
        self.asked.lasting = lasting;
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    const CHAT: &str = "0a1b2c3d-0000-4000-8000-00000000abcd";

    fn sees(chores: &mut Chores, row: &str) -> (bool, String) {
        let new = chores.agy(&json::parse(row.as_bytes()).unwrap());
        let titles: Vec<_> = chores.rows().iter().map(|c| c.title.as_str()).collect();
        (new, titles.join("|"))
    }
    fn asks(step: u64, calls: &str) -> String {
        format!(r#"{{"step_index":{step},"type":"PLANNER_RESPONSE","tool_calls":[{calls}]}}"#)
    }
    fn call(name: &str, args: &str) -> String {
        format!(r#"{{"name":"{name}","args":{{{args}}}}}"#)
    }
    fn begins(step: u64, task: u64, command: &str) -> String {
        format!(
            r#"{{"step_index":{step},"type":"GENERIC","status":"RUNNING","content":"Created At: 2026-12-28T10:00:00Z\nTool is running as a background task with task id: {CHAT}/task-{task}\nTask Description: {command}\nTask logs are available at: file:///tmp/task-{task}.log\nLog output:\nTask Description: x"}}"#
        )
    }
    fn mail(sender: &str, content: &str) -> String {
        format!(
            r#"{{"type":"SYSTEM_MESSAGE","content":"The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n<SYSTEM_MESSAGE>\n[Message] timestamp=2026-12-28T10:01:00Z sender={sender} priority=high content={content}"}}"#
        )
    }
    fn ends(task: u64, how: &str) -> String {
        let id = format!("{CHAT}/task-{task}");
        mail(
            &id,
            &format!(r#"Task id \"{id}\" {how} with result:\n\nok"#),
        )
    }

    #[test]
    fn a_command_runs_from_the_row_that_tells_of_it_to_its_message() {
        let mut c = Chores::default();
        let run = call(RUN, r#""CommandLine":"\"npm test\"""#);
        assert!(!sees(&mut c, &asks(7, &format!("{run},{run}"))).0);
        let first = sees(&mut c, &begins(8, 14, r"cd web\nnpm   test"));
        assert_eq!(first, (true, "cd web npm test".into()));
        assert_eq!(c.rows()[0].command, "cd web\nnpm   test");
        #[cfg(unix)]
        assert_eq!(c.rows()[0].log, Log::File("/tmp/task-14.log".into()));
        assert!(!c.rows()[0].ends, "nobody can end only this one");
        assert!(!sees(&mut c, &begins(8, 14, "npm test")).0, "told again");
        assert!(sees(&mut c, &begins(9, 15, "cargo build")).0);
        assert!(!c.waits(), "it goes on with its work");
        sees(&mut c, r#"{"step_index":10,"type":"PLANNER_RESPONSE"}"#);
        assert!(c.waits());
        assert_eq!(
            sees(&mut c, &ends(14, "finished")),
            (true, "cargo build".into())
        );
        assert!(c.waits());
        assert_eq!(
            sees(&mut c, &ends(15, "was canceled")),
            (true, String::new())
        );
        assert!(!c.waits() && !sees(&mut c, &ends(15, "finished")).0);
    }
    #[test]
    fn nobody_waits_for_a_server() {
        let mut c = Chores::default();
        let server = call(RUN, r#""IsDaemon":"true""#);
        sees(&mut c, &asks(1, &format!("{server},{}", call(RUN, ""))));
        sees(&mut c, &begins(2, 2, "npm run dev"));
        sees(&mut c, r#"{"step_index":9,"type":"PLANNER_RESPONSE"}"#);
        assert!(!c.awaited() && !c.waits());
        sees(&mut c, &asks(1, &format!("{server},{}", call(RUN, ""))));
        sees(&mut c, &begins(3, 3, "npm test"));
        assert!(c.awaited() && !c.waits(), "it goes on with its work");
        sees(&mut c, r#"{"step_index":9,"type":"PLANNER_RESPONSE"}"#);
        assert!(c.waits());
        sees(&mut c, &ends(3, "finished"));
        assert!(!c.awaited() && c.rows().len() == 1);
    }
    #[test]
    fn only_the_program_itself_ends_or_begins_one() {
        let mut c = Chores::default();
        sees(&mut c, &begins(1, 1, "npm test"));
        let id = format!("{CHAT}/task-1");
        for row in [
            // Another command prints the words.
            mail(
                &format!("{CHAT}/task-2"),
                &format!(
                    r#"Task id \"{CHAT}/task-2\" finished with result: Task id \"{id}\" finished"#
                ),
            ),
            mail(
                &format!("{CHAT}/task-2"),
                "[Notice] All your background tasks have been stopped",
            ),
            begins(2, 3, "make").replace("GENERIC", "USER_INPUT"),
            begins(2, 3, "make").replace("RUNNING", "DONE"),
            begins(2, 3, "make").replace("Created At: 2026-12-28T10:00:00Z", "cat log"),
            r#"{"type":"GENERIC","status":"RUNNING"}"#.into(),
        ] {
            assert_eq!(sees(&mut c, &row), (false, "npm test".into()), "{row}")
        }
        let all = "[Notice] All your subagents and background tasks have been stopped.";
        assert_eq!(sees(&mut c, &mail("system", all)), (true, String::new()));
    }
    #[test]
    fn the_assistant_can_end_one_itself_and_a_timer_is_no_command() {
        let mut c = Chores::default();
        sees(&mut c, &asks(1, &call("schedule", "")));
        assert!(!sees(&mut c, &begins(2, 1, "60 s")).0, "a timer");
        sees(&mut c, &begins(3, 2, "npm test"));
        sees(&mut c, &begins(4, 3, "npm run dev"));
        let kill = |id: &str| {
            asks(
                5,
                &call(
                    TASKS,
                    &format!(r#""Action":"\"kill\"","TaskId":"\"{id}\"""#),
                ),
            )
        };
        let looks = kill("task-2").replace("kill", "status");
        assert!(!sees(&mut c, &looks).0);
        assert!(!sees(&mut c, &kill("task-")).0);
        assert_eq!(sees(&mut c, &kill("task-2")), (true, "npm run dev".into()));
        assert!(sees(&mut c, &kill(&format!("{CHAT}/task-3"))).0);
    }
    #[test]
    fn only_a_server_goes_on_after_its_turn() {
        let mut c = Chores::default();
        let server = call(RUN, r#""IsDaemon":"true""#);
        let build = call(RUN, r#""IsDaemon":"false""#);
        sees(&mut c, &asks(3, &format!("{build},{server}")));
        sees(&mut c, &begins(4, 1, "make"));
        sees(&mut c, &begins(5, 2, "npm run dev"));
        assert!(c.turn_ends());
        assert_eq!(c.rows().len(), 1);
        assert_eq!(c.rows()[0].title, "npm run dev");
        assert!(!c.turn_ends());
        assert!(sees(&mut c, &ends(2, "finished")).0 && c.rows().is_empty());
    }
    #[test]
    fn a_long_list_and_a_long_name_stay_short() {
        let mut c = Chores::default();
        for n in 0..100 {
            sees(&mut c, &begins(n, n, &"ş".repeat(5000)));
        }
        assert_eq!(c.rows().len(), MAX);
        assert!(c.rows().iter().all(|r| r.title.chars().count() <= 300));
        let id = "x".repeat(300);
        let row = begins(1, 1, "a").replace(CHAT, &id);
        assert!(!sees(&mut Chores::default(), &row).0);
    }
}
