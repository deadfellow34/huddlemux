//! Claude Code tool calls and their results as steps of the main conversation.
//! A result names only its call, so the calls are remembered until it comes.
use super::{claude_patch, claude_plan};
use crate::{
    json::Value,
    model::clean,
    progress::{file_hint, safe_command, tool_name},
    stream::{
        Tool,
        detail::{self, Tail},
    },
};
use std::{collections::HashMap, path::Path};

/// Calls waiting for their result. A later one is shown without its diff.
const CALLS: usize = 256;

#[derive(Default)]
pub(crate) struct Steps {
    calls: HashMap<String, String>,
}
impl Steps {
    /// The step that one content block of the line starts or ends.
    pub(crate) fn part(&mut self, cwd: &Path, line: &Value<'_>, part: &Value<'_>) -> Option<Tool> {
        let usable = |id: &str| !id.is_empty() && id.len() <= 160;
        match part["type"].text() {
            "tool_use" | "server_tool_use" if usable(part["id"].text()) => self.call(cwd, part),
            "tool_result" | "web_search_tool_result" if usable(part["tool_use_id"].text()) => {
                self.result(cwd, line, part)
            }
            _ => None,
        }
    }
    /// Why a request got no card. Only for a call that the main chat made.
    pub(super) fn refused(&self, request: &Value<'_>, why: &str) -> Option<Tool> {
        let (id, tool) = (request["tool_use_id"].text(), request["tool_name"].text());
        let nested = !request["agent_id"].text().is_empty();
        let mut asking = self.calls.iter().filter(|(key, name)| match id {
            // A request that names no call can only mean the one of its tool.
            "" => *name == tool && !nested,
            id => *key == id,
        });
        let (id, name) = asking.next()?;
        if asking.next().is_some() || claude_plan::TOOLS.contains(&name.as_str()) {
            return None;
        }
        let mut step = Tool {
            id: id.clone(),
            status: "Reddedildi".into(),
            reason: why.into(),
            ..Default::default()
        };
        // Agents are listed apart, so no step has said yet what was asked.
        if !name.is_empty() && tool_name(name).is_empty() {
            step.kind = name.clone();
            step.name = "Araç".into();
            step.input = asked(name, &request["input"])
        }
        Some(step)
    }
    fn call(&mut self, cwd: &Path, part: &Value<'_>) -> Option<Tool> {
        let id = part["id"].text();
        let name = clean(detail::head(part["name"].text(), 200));
        let args = &part["input"];
        if self.calls.len() < CALLS {
            self.calls.insert(id.into(), name.clone());
        }
        if claude_plan::TOOLS.contains(&name.as_str()) {
            return None;
        }
        let kind = if name.is_empty() {
            ""
        } else {
            tool_name(&name)
        };
        Some(Tool {
            id: id.into(),
            kind: kind.into(),
            name: kind.into(),
            detail: match kind {
                "Bash" | "PowerShell" => safe_command(args["command"].text()),
                "Read" | "Write" | "Edit" => file_hint(args["file_path"].text(), cwd),
                _ => crate::hands::asked(&name, args).map_or_else(String::new, |(short, _)| short),
            },
            input: asked(&name, args),
            duration: part["duration_ms"].number(),
            exit: part["exit_code"].number(),
            status: "Çalışıyor".into(),
            ..Default::default()
        })
    }
    fn result(&mut self, cwd: &Path, line: &Value<'_>, part: &Value<'_>) -> Option<Tool> {
        let id = part["tool_use_id"].text();
        let name = self.calls.remove(id).unwrap_or_default();
        if claude_plan::TOOLS.contains(&name.as_str()) {
            return None;
        }
        let failed = part["is_error"].yes();
        let details = if failed { &Value::Null } else { details(line) };
        let patch = claude_patch::patch(cwd, &name, details);
        let content = &part["content"];
        let runs = matches!(&*name, "Bash" | "PowerShell");
        let (exit, output) = if !patch.is_empty() && !runs {
            // The diff says more than "The file has been updated".
            (None, String::new())
        } else if failed && content.items().len() <= 1 && !words(content).is_empty() {
            error(&name, words(content))
        } else {
            (None, returned(&name, content, details))
        };
        Some(Tool {
            id: id.into(),
            patch,
            output,
            duration: part["duration_ms"].number(),
            exit: part["exit_code"].number().or(exit),
            status: if failed { "Hata" } else { "Tamamlandı" }.into(),
            ..Default::default()
        })
    }
}

/// The structured result. It stands beside the message, so it has an owner only
/// when the message brings a single result.
pub(crate) fn details<'v>(line: &'v Value<'v>) -> &'v Value<'v> {
    let parts = line["message"]["content"].items().iter();
    if parts.filter(|p| p["tool_use_id"].exists()).count() != 1 {
        return &Value::Null;
    }
    match &line["tool_use_result"] {
        // The session log spells the name its own way.
        Value::Null => &line["toolUseResult"],
        details => details,
    }
}
/// The text of a result, which comes alone or as the first of several blocks.
pub(super) fn words<'v>(content: &'v Value<'v>) -> &'v str {
    match content.items().first() {
        Some(block) => block["text"].text(),
        None => content.text(),
    }
}

/// A request of a sub-agent that was refused without the user. The steps of the chat know
/// nothing of it.
pub(super) fn turned_down(request: &Value<'_>, why: &str) -> Tool {
    let name = clean(detail::head(request["tool_name"].text(), 200));
    Tool {
        id: request["tool_use_id"].text().into(),
        name: "Araç".into(),
        input: asked(&name, &request["input"]),
        kind: name,
        status: "Reddedildi".into(),
        reason: why.into(),
        ..Default::default()
    }
}

fn asked(name: &str, args: &Value<'_>) -> String {
    if let Some((_, long)) = crate::hands::asked(name, args) {
        return detail::input(&long);
    }
    let keys: &[&str] = match name {
        "Bash" | "PowerShell" => &["command"],
        "Read" | "Write" | "Edit" | "MultiEdit" => &["file_path"],
        "NotebookEdit" => &["notebook_path"],
        "Grep" | "Glob" => &["pattern", "path"],
        "WebFetch" => &["url"],
        "WebSearch" | "web_search" => &["query"],
        "ExitPlanMode" => &["plan"],
        "AskUserQuestion" => return detail::questions(args["questions"].items()),
        _ => &[],
    };
    let text = keys.iter().map(|k| args[k].text()).collect::<Vec<_>>();
    let text = detail::input(&text.join("\n"));
    if !text.is_empty() {
        return text;
    }
    let tool = name.strip_prefix("mcp__").and_then(|s| s.split_once("__"));
    let (server, tool) = tool.unwrap_or(("", name));
    detail::call(server, tool, args)
}
/// The text of an error, and the exit code that a failed command starts with.
fn error(name: &str, text: &str) -> (Option<i64>, String) {
    if matches!(name, "Bash" | "PowerShell") {
        let line = text.strip_prefix("Error: ").unwrap_or(text);
        if let Some(line) = line.strip_prefix("Exit code ")
            && let (code, rest) = line.split_once('\n').unwrap_or((line, ""))
            && let Ok(code) = code.trim_end().parse::<i32>()
        {
            return (Some(code.into()), detail::output(rest));
        }
    }
    let inner = text.trim().strip_prefix("<tool_use_error>");
    let inner = inner.and_then(|s| s.strip_suffix("</tool_use_error>"));
    (None, detail::output(inner.unwrap_or(text)))
}
fn returned(name: &str, content: &Value<'_>, details: &Value<'_>) -> String {
    let mut out = Tail::default();
    match name {
        // Pictures and commands in the background are only described in the content.
        "Bash" | "PowerShell"
            if details["stdout"].exists()
                && !details["isImage"].yes()
                && !details["backgroundTaskId"].exists() =>
        {
            out.part(details["stdout"].text());
            out.part(details["stderr"].text());
            return out.text();
        }
        // The content has line numbers in front of every line.
        "Read" => out.part(details["file"]["content"].text()),
        "WebSearch" => out.blocks(details["results"].items()),
        _ => {}
    }
    if out.is_empty() {
        out.part(content.text());
        out.blocks(content.items())
    }
    if out.is_empty() && details["structuredContent"].exists() {
        out.push(&detail::json(&details["structuredContent"]))
    }
    out.text()
}

#[cfg(test)]
mod tests;
