//! Events and finished items of a Codex log as items of the live protocol. They
//! say the same in the words of another layer, and in older logs less.
use super::{super::millis, edits};
use crate::{
    json::Value,
    stream::{Tool, detail::Tail},
    subscription::codex_steps,
};
use std::{borrow::Cow, path::Path};

pub(super) type Fields<'v> = Vec<(Cow<'v, str>, Value<'v>)>;

pub(super) fn text<'v>(s: impl Into<Cow<'v, str>>) -> Value<'v> {
    Value::String(s.into())
}
/// Moves a value out of a record. Outputs are long, so they are not copied.
pub(super) fn take<'v>(from: &mut Value<'v>, key: &str) -> Value<'v> {
    let Value::Object(fields) = from else {
        return Value::Null;
    };
    let field = fields.iter_mut().rev().find(|(k, _)| k == key);
    field.map_or(Value::Null, |(_, v)| std::mem::replace(v, Value::Null))
}

/// The live name of what a record is about, and whether it tells the end.
pub(in crate::archive) fn kind(p: &Value<'_>) -> Option<(&'static str, bool)> {
    Some(match p["type"].text() {
        "exec_command_begin" => ("commandExecution", false),
        "exec_command_end" | "CommandExecution" => ("commandExecution", true),
        "patch_apply_begin" => ("fileChange", false),
        "patch_apply_end" | "FileChange" => ("fileChange", true),
        "mcp_tool_call_begin" => ("mcpToolCall", false),
        "mcp_tool_call_end" | "McpToolCall" => ("mcpToolCall", true),
        "dynamic_tool_call_request" => ("dynamicToolCall", false),
        "dynamic_tool_call_response" | "DynamicToolCall" => ("dynamicToolCall", true),
        "web_search_end" | "WebSearch" => ("webSearch", true),
        "view_image_tool_call" | "ImageView" => ("imageView", true),
        "image_generation_end" | "ImageGeneration" => ("imageGeneration", true),
        "Extension" => match p["kind"].text() {
            "web.search" => ("webSearch", true),
            "image_gen.generation" => ("imageGeneration", true),
            _ => return None,
        },
        _ => return None,
    })
}
pub(super) fn step(cwd: &Path, kind: &'static str, done: bool, mut p: Value<'_>) -> Option<Tool> {
    let changes = take(&mut p, "changes");
    let edits = edits::recorded(&changes);
    let (out, err) = (take(&mut p, "stdout"), take(&mut p, "stderr"));
    let took = took(&p["duration"]);
    let mut item = live(kind, p);
    item.push(("changes".into(), edits::named(&edits)));
    let mut tool = codex_steps::step(cwd, done, &Value::Object(item))?;
    tool.duration = tool.duration.or(took);
    match kind {
        "fileChange" => tool.patch = edits::patch(cwd, edits),
        // Older events have the two streams only apart.
        "commandExecution" if tool.output.is_empty() => {
            let mut all = Tail::default();
            all.part(out.text());
            all.part(err.text());
            tool.output = all.text()
        }
        _ => {}
    }
    Some(tool)
}
/// Of two fields with one name the last counts: what the record says itself
/// over what is concluded here, and the kind over both.
fn live<'v>(kind: &'static str, mut p: Value<'v>) -> Fields<'v> {
    let mut item: Fields<'v> = vec![];
    if kind == "mcpToolCall" {
        mcp(&mut p, &mut item)
    }
    if p["success"].exists() && !p["success"].yes() {
        item.push(("status".into(), text("failed")))
    }
    let Value::Object(fields) = p else {
        return item;
    };
    for (key, value) in fields.into_iter().filter(|(_, v)| v.exists()) {
        let key = match key.as_ref() {
            "call_id" | "callId" => "id".into(),
            "aggregated_output" => "aggregatedOutput".into(),
            "exit_code" => "exitCode".into(),
            "content_items" => "contentItems".into(),
            "revised_prompt" => "revisedPrompt".into(),
            "saved_path" => "savedPath".into(),
            _ => key,
        };
        let value = match (key.as_ref(), value) {
            ("command", Value::Array(words)) => text(line(&words)),
            ("action", action) => camel(action),
            (_, value) => value,
        };
        item.push((key, value))
    }
    item.push(("type".into(), text(kind)));
    item
}
/// Events put the call into `invocation`, and the result into `Ok` or `Err`.
fn mcp<'v>(p: &mut Value<'v>, item: &mut Fields<'v>) {
    if let Value::Object(call) = take(p, "invocation") {
        item.extend(call)
    }
    let mut result = take(p, "result");
    let error = take(&mut result, "Err");
    let ok = take(&mut result, "Ok");
    let result = if ok.exists() { ok } else { result };
    if error.exists() || result["isError"].yes() {
        item.push(("status".into(), text("failed")))
    }
    if error.exists() {
        let error = Value::Object(vec![("message".into(), error)]);
        item.push(("error".into(), error))
    }
    item.push(("result".into(), result))
}
fn camel(mut action: Value<'_>) -> Value<'_> {
    let name = match action["type"].text() {
        "open_page" => "openPage",
        "find_in_page" => "findInPage",
        _ => return action,
    };
    if let Value::Object(fields) = &mut action {
        fields.push(("type".into(), text(name)))
    }
    action
}
/// The words of a command as one line for a shell, as Codex sends it live.
pub(super) fn line(words: &[Value<'_>]) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    let quoted = words.iter().map(|word| match word.text() {
        word if !word.is_empty() && word.chars().all(plain) => word.to_owned(),
        word => format!("'{}'", word.replace('\'', r"'\''")),
    });
    quoted.collect::<Vec<_>>().join(" ")
}
fn took(duration: &Value<'_>) -> Option<u64> {
    let nanos = duration["nanos"].number::<f64>().unwrap_or(0.);
    millis(duration["secs"].number::<f64>()? + nanos / 1e9)
}
