//! The raw calls of the model in a Codex log. Older logs have nothing else
//! about a step but this call and its answer.
use super::{
    edits,
    items::{Fields, line, take, text},
};
use crate::{
    json::{self, Value},
    progress,
    stream::{Tool, detail},
    subscription::codex_steps,
};
use std::path::Path;

pub(super) enum Call {
    Step(Tool),
    /// A tool without a step in a running turn. In a log that has only raw
    /// calls it is still the only trace of what was done.
    Other(Tool),
    Plan(Vec<String>),
    /// Asks a command for more output, by its terminal session.
    Poll(String),
    Nothing,
}

/// They talk to sub-agents or to the user, or they wait.
const QUIET: [&str; 17] = [
    "assign_task",
    "close_agent",
    "followup_task",
    "interrupt_agent",
    "list_agents",
    "report_agent_job_result",
    "request_user_input",
    "request_user_input_async",
    "resume_agent",
    "send_input",
    "send_message",
    "send_message_to_user_async",
    "sleep",
    "spawn_agent",
    "spawn_agents_on_csv",
    "wait",
    "wait_agent",
];

pub(super) fn read(cwd: &Path, p: &Value<'_>) -> Call {
    let id = match p["call_id"].text() {
        "" => p["id"].text(),
        id => id,
    };
    let raw = Raw { cwd, id };
    if p["type"].text() == "local_shell_call" {
        return raw.command(&p["action"]["command"]);
    }
    // A custom tool gets free text, any other an object as JSON.
    let (free, given) = (p["input"].text(), p["arguments"].text());
    let args = json::parse(given.as_bytes()).unwrap_or(Value::Null);
    let mut call = raw.call(p["namespace"].text(), p["name"].text(), free, args);
    if let Call::Step(tool) = &mut call
        && tool.input.is_empty()
    {
        // The model wrote something else. The answer says why it did not run.
        tool.input = detail::input(if free.is_empty() { given } else { free })
    }
    call
}

struct Raw<'a> {
    cwd: &'a Path,
    id: &'a str,
}
impl Raw<'_> {
    fn call(&self, space: &str, name: &str, free: &str, mut args: Value<'_>) -> Call {
        match name {
            "shell" | "container.exec" | "shell_command" | "exec_command" | "unified_exec" => {
                let keys = ["command", "cmd", "input"].iter();
                let mut commands = keys.map(|key| &args[*key]).filter(|v| v.exists());
                self.command(commands.next().unwrap_or(&Value::Null))
            }
            "apply_patch" if free.is_empty() => self.patch(args["input"].text()),
            "apply_patch" => self.patch(free),
            "view_image" => {
                let path = take(&mut args, "path");
                self.step("imageView", vec![("path".into(), path)])
            }
            "update_plan" => Call::Plan(progress::plan(args["plan"].items(), "step")),
            "write_stdin" => Call::Poll(plain(&args["session_id"]).into()),
            name if QUIET.contains(&name) => Call::Nothing,
            name => match mcp(space, name) {
                Some((server, tool)) => {
                    let fields = vec![
                        ("server".into(), text(server)),
                        ("tool".into(), text(tool)),
                        ("arguments".into(), args),
                    ];
                    self.step("mcpToolCall", fields)
                }
                None => self.other(space, name, free, args),
            },
        }
    }
    fn tool(&self, kind: &'static str, mut fields: Fields<'_>) -> Option<Tool> {
        fields.push(("id".into(), Value::String(self.id.to_owned().into())));
        fields.push(("type".into(), text(kind)));
        codex_steps::step(self.cwd, false, &Value::Object(fields))
    }
    fn step(&self, kind: &'static str, fields: Fields<'_>) -> Call {
        self.tool(kind, fields).map_or(Call::Nothing, Call::Step)
    }
    fn command(&self, command: &Value<'_>) -> Call {
        if let Some(patch) = edits::called(command) {
            return self.patch(patch);
        }
        let command = match command {
            Value::Array(words) => text(line(words)),
            line => text(line.text()),
        };
        self.step("commandExecution", vec![("command".into(), command)])
    }
    fn patch(&self, patch: &str) -> Call {
        let edits = edits::written(patch);
        let fields = vec![("changes".into(), edits::named(&edits))];
        let Some(mut tool) = self.tool("fileChange", fields) else {
            return Call::Nothing;
        };
        tool.patch = edits::patch(self.cwd, edits);
        Call::Step(tool)
    }
    fn other(&self, space: &str, name: &str, free: &str, args: Value<'_>) -> Call {
        let fields = vec![
            ("namespace".into(), text(space)),
            ("tool".into(), text(name)),
            ("arguments".into(), args),
        ];
        let Some(mut tool) = self.tool("dynamicToolCall", fields) else {
            return Call::Nothing;
        };
        if !free.is_empty() {
            tool.input = detail::input(&format!("{}\n{free}", tool.input))
        }
        Call::Other(tool)
    }
}
/// Numbers and texts alike.
fn plain<'v>(v: &'v Value<'v>) -> &'v str {
    if let Value::Number(n) = v {
        n
    } else {
        v.text()
    }
}
/// Server and tool. The name holds both, or the namespace holds the server.
fn mcp<'v>(space: &'v str, name: &'v str) -> Option<(&'v str, &'v str)> {
    if let Some(server) = space.strip_prefix("mcp__") {
        return Some((server.trim_end_matches('_'), name));
    }
    name.strip_prefix("mcp__")?.split_once("__")
}
