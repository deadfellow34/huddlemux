//! What a raw answer in a Codex log says about its call. Written for the model,
//! it has the exit code and the time of a command in lines above the output, or
//! in older logs in a JSON object around it.
use super::super::{RUNNING, millis};
use crate::{
    json::{self, Value},
    stream::detail::Tail,
};

#[derive(Default)]
pub(super) struct Answer {
    pub status: &'static str,
    pub output: String,
    pub exit: Option<i64>,
    pub took: Option<u64>,
    /// The terminal in which the command goes on.
    pub session: String,
}
/// The lines above the output.
#[derive(Default)]
struct Head<'v> {
    exit: Option<i64>,
    took: Option<u64>,
    session: &'v str,
}

pub(super) fn read(kind: &str, output: &Value<'_>) -> Answer {
    let mut out = Tail::default();
    // Pictures and tool results come as blocks, the first of them with the head.
    let first = match output.items() {
        [] => output.text(),
        [first, ..] => first["text"].text(),
    };
    let wrapped = json::parse(first.as_bytes());
    let wrapped = wrapped.filter(|v| v["metadata"]["exit_code"].exists());
    let head = if let Some(v) = &wrapped {
        out.part(v["output"].text());
        let meta = &v["metadata"];
        Some(Head {
            exit: meta["exit_code"].number(),
            took: meta["duration_seconds"].number().and_then(millis),
            session: "",
        })
    } else if let Some((mut head, rest)) = head(first) {
        // Only a command has a terminal. A server could name the one of another.
        if kind != "commandExecution" {
            head.session = ""
        }
        part(kind, rest, &mut out);
        out.blocks(output.items().get(1..).unwrap_or_default());
        Some(head)
    } else {
        match output.items() {
            [] => part(kind, first, &mut out),
            blocks => out.blocks(blocks),
        }
        None
    };
    let status = status(kind, first, head.as_ref());
    let head = head.unwrap_or_default();
    let mut answer = Answer {
        status,
        session: head.session.into(),
        ..Default::default()
    };
    // Only what the live items of the kind carry as well.
    if kind == "commandExecution" {
        answer.exit = head.exit
    }
    if matches!(kind, "commandExecution" | "mcpToolCall" | "dynamicToolCall") {
        answer.took = head.took;
        if status != STOPPED {
            answer.output = out.text()
        }
    }
    answer
}
const STOPPED: &str = "Durduruldu";

fn status(kind: &str, text: &str, head: Option<&Head<'_>>) -> &'static str {
    let text = text.trim();
    let stopped = text == "aborted" || text.starts_with("aborted by user");
    if stopped || text.ends_with(" seconds\naborted by user") {
        return STOPPED;
    }
    if text.ends_with("rejected by user") && !text.contains('\n') {
        return "Reddedildi";
    }
    let failed = match head {
        Some(head) if !head.session.is_empty() => return RUNNING,
        Some(head) => head.exit.is_some_and(|n| n != 0),
        // A command that ran has a head. Without one the text is the reason
        // why it did not run.
        None if kind == "commandExecution" => !text.is_empty(),
        None if kind == "fileChange" => !text.is_empty() && !text.starts_with("Success."),
        None => {
            let starts = [
                "failed to parse function arguments",
                "tool call error",
                "unsupported ",
            ];
            starts.iter().any(|start| text.starts_with(start))
        }
    };
    if failed { "Hata" } else { "Tamamlandı" }
}
fn head(text: &str) -> Option<(Head<'_>, &str)> {
    let mut head = Head::default();
    let mut rest = text;
    loop {
        let (line, next) = rest.split_once('\n').unwrap_or((rest, ""));
        let after = |start: &str| line.strip_prefix(start).map(str::trim);
        if line == "Output:" {
            return Some((head, next));
        } else if let Some(n) = after("Exit code: ").or(after("Process exited with code ")) {
            head.exit = n.parse().ok()
        } else if let Some(n) = after("Wall time: ") {
            let seconds = n.split(' ').next().and_then(|n| n.parse().ok());
            head.took = seconds.and_then(millis)
        } else if let Some(n) = after("Process running with session ID ") {
            head.session = n
        } else {
            let known = [
                "Chunk ID: ",
                "Original token count: ",
                "Total output lines: ",
            ];
            known.iter().find_map(|start| after(start))?;
        }
        if next.is_empty() {
            return None;
        }
        rest = next
    }
}
/// The result of an MCP tool can be its blocks written as JSON.
fn part(kind: &str, text: &str, out: &mut Tail) {
    let blocks = json::parse(text.as_bytes()).filter(|_| kind == "mcpToolCall");
    match blocks {
        Some(Value::Array(blocks)) => out.blocks(&blocks),
        _ => out.part(text),
    }
}
