//! Codex items as tool steps, with the output of the commands still running.
use super::codex_ask;
use crate::{
    json::Value,
    model::clean,
    progress::{file_hint, safe_command},
    stream::{
        Tool,
        detail::{self, PACE, Tail},
        diff::Diff,
        visible,
    },
};
use std::{borrow::Cow, collections::HashMap, path::Path, time::Instant};

/// Steps followed at the same time. More are shown, but without live output.
const RUNNING: usize = 256;
/// Bytes of the lines of a new or of a deleted file.
const LIMIT: usize = 256 * 1024;

#[derive(Default)]
struct Run {
    kind: String,
    /// An MCP call as it is shown. Its permission request does not name the step.
    call: String,
    output: Tail,
    fresh: bool,
    refused: bool,
}
pub(super) struct Steps<'a> {
    cwd: &'a Path,
    running: HashMap<String, Run>,
    fresh: bool,
    sent: Option<Instant>,
}
impl<'a> Steps<'a> {
    pub(super) fn new(cwd: &'a Path) -> Self {
        Self {
            cwd,
            running: HashMap::new(),
            fresh: false,
            sent: None,
        }
    }
    /// The step an item stands for, if it is one the window shows.
    pub(super) fn item(&mut self, done: bool, item: &Value<'_>) -> Option<Tool> {
        let mut tool = step(self.cwd, done, item)?;
        if done {
            if let Some(run) = self.running.remove(&tool.id)
                && tool.output.is_empty()
            {
                tool.output = run.output.text()
            }
        } else if self.running.len() < RUNNING {
            let mcp = tool.kind == "mcpToolCall";
            let run = Run {
                kind: tool.kind.clone(),
                call: if mcp {
                    tool.input.clone()
                } else {
                    String::new()
                },
                ..Run::default()
            };
            self.running.insert(tool.id.clone(), run);
        }
        Some(tool)
    }
    /// Why a request got no card. It belongs to a step that is running, or it is
    /// one of the requests that come without a step and would leave no trace.
    pub(super) fn refused(&mut self, request: &Value<'_>, why: &str) -> Option<Tool> {
        let params = &request["params"];
        let step = if let Some((id, run)) = self.asking(params) {
            run.refused = true;
            // Sent later, it would make the step look like running again.
            run.fresh = false;
            Tool {
                id: id.clone(),
                kind: run.kind.clone(),
                output: run.output.text(),
                ..Default::default()
            }
        } else {
            let (kind, input) = unattached(request["method"].text(), params)?;
            let id = match params["itemId"].text() {
                "" => format!("request {}", request["id"].encode()),
                id => id.into(),
            };
            Tool {
                id,
                kind: kind.into(),
                input,
                ..Default::default()
            }
        };
        Some(Tool {
            status: "Reddedildi".into(),
            reason: why.into(),
            ..step
        })
    }
    /// The running step that a request is about.
    fn asking(&mut self, params: &Value<'_>) -> Option<(&String, &mut Run)> {
        let id = params["itemId"].text();
        let (server, meta) = (params["serverName"].text(), &params["_meta"]);
        let name = meta["tool_name"].text();
        let named = detail::call(server, name, &Value::Null);
        let whole = detail::call(server, name, &meta["tool_params"]);
        let fits = |(key, run): &(&String, &mut Run)| {
            let tool = run.call.split('\n').next();
            *key == id || id.is_empty() && !name.is_empty() && !run.refused && tool == Some(&named)
        };
        // Calls of one tool can run side by side. Only their arguments differ.
        let asking = self.running.iter_mut().filter(fits);
        asking.max_by_key(|(_, run)| run.call == whole)
    }
    pub(super) fn delta(&mut self, params: &Value<'_>) {
        if let Some(run) = self.running.get_mut(params["itemId"].text()) {
            run.output.push(params["delta"].text());
            run.fresh = true;
            self.fresh = true
        }
    }
    /// Steps whose new output is due in the window, or all of them at the end.
    pub(super) fn due(&mut self, all: bool) -> Vec<Tool> {
        if !self.fresh || (!all && self.sent.is_some_and(|at| at.elapsed() < PACE)) {
            return vec![];
        }
        self.fresh = false;
        self.sent = Some(Instant::now());
        let fresh = |(id, run): (&String, &mut Run)| {
            std::mem::take(&mut run.fresh).then(|| Tool {
                id: id.clone(),
                kind: run.kind.clone(),
                status: "Çalışıyor".into(),
                output: run.output.text(),
                ..Default::default()
            })
        };
        self.running.iter_mut().filter_map(fresh).collect()
    }
}

/// An item as a step, whether it comes from a running turn or from a log.
pub(crate) fn step(cwd: &Path, done: bool, item: &Value<'_>) -> Option<Tool> {
    let id = item["id"].text();
    let kind = item["type"].text();
    let name = match kind {
        _ if id.is_empty() => return None,
        "commandExecution" => "Komut",
        "fileChange" => "Dosya değişikliği",
        "webSearch" => "Arama",
        "mcpToolCall" => "MCP aracı",
        "dynamicToolCall" => "Araç",
        "imageView" => "Görsel inceleme",
        "imageGeneration" => "Görsel oluşturma",
        _ => return None,
    };
    Some(Tool {
        id: id.into(),
        kind: kind.into(),
        name: name.into(),
        detail: hint(cwd, item),
        patch: patch(cwd, item),
        status: status(done, item).into(),
        input: asked(item),
        output: result(item),
        exit: item["exitCode"].number(),
        duration: item["durationMs"].number(),
        ..Default::default()
    })
}
fn hint(cwd: &Path, item: &Value<'_>) -> String {
    if item["type"].text() == "commandExecution" {
        safe_command(&script(item["command"].text()))
    } else if let [f] = item["changes"].items() {
        file_hint(f["path"].text(), cwd)
    } else {
        String::new()
    }
}
/// What was asked by a request that no running step stands for.
fn unattached(method: &str, params: &Value<'_>) -> Option<(&'static str, String)> {
    Some(match method {
        "item/tool/requestUserInput" => {
            let questions = params["questions"].items();
            ("requestUserInput", detail::questions(questions))
        }
        "item/permissions/requestApproval" => {
            let asked = detail::json(&params["permissions"]);
            let text = format!("{}\n{asked}", params["reason"].text());
            ("permissions", detail::input(&text))
        }
        // For access to a host Codex names the host, not the command that wants it.
        "item/commandExecution/requestApproval" if params["networkApprovalContext"].exists() => {
            let to = &params["networkApprovalContext"];
            let parts = ["host", "protocol"].map(|key| to[key].text());
            let parts = parts.into_iter().filter(|p| !p.is_empty());
            let text = parts.collect::<Vec<_>>().join(" · ");
            ("permissions", detail::input(&text))
        }
        "mcpServer/elicitation/request" if codex_ask::mcp_tool(params) => {
            let (server, meta) = (params["serverName"].text(), &params["_meta"]);
            let call = detail::call(server, meta["tool_name"].text(), &meta["tool_params"]);
            ("permissions", call)
        }
        "mcpServer/elicitation/request" => {
            let keys = ["serverName", "title", "description", "message", "url"];
            let lines = keys.iter().map(|k| params[k].text());
            let lines = lines.filter(|l| !l.is_empty()).collect::<Vec<_>>();
            ("elicitation", detail::input(&lines.join("\n")))
        }
        _ => return None,
    })
}
fn status(done: bool, item: &Value<'_>) -> &'static str {
    match item["status"].text() {
        "failed" => "Hata",
        "declined" => "Reddedildi",
        "cancelled" | "canceled" => "Durduruldu",
        _ if item["exitCode"].number::<i64>().is_some_and(|n| n != 0) => "Hata",
        _ if done => "Tamamlandı",
        _ => "Çalışıyor",
    }
}
fn patch(cwd: &Path, item: &Value<'_>) -> String {
    if item["type"].text() != "fileChange" {
        return String::new();
    }
    let part = |f: &Value<'_>| {
        let (path, text) = (f["path"].text(), f["diff"].text());
        let rows = |sign: char| text.lines().map(|line| (sign, line)).collect();
        // Of a new and of a deleted file it is the bare text.
        match f["kind"]["type"].text() {
            "add" => {
                let mut diff = Diff::new(cwd, None, Some(path), LIMIT);
                diff.hunk(0, 1, rows('+'));
                diff.named()
            }
            "delete" => {
                let mut diff = Diff::new(cwd, Some(path), None, LIMIT);
                diff.hunk(1, 0, rows('-'));
                diff.named()
            }
            _ => format!("{}\n{}", clean(path), visible(text)),
        }
    };
    let parts = item["changes"].items().iter().map(part);
    parts.collect::<Vec<_>>().join("\n")
}
fn asked(item: &Value<'_>) -> String {
    let text = match item["type"].text() {
        "commandExecution" => script(item["command"].text()),
        "fileChange" => {
            let path = |f: &Value<'_>| match f["kind"]["move_path"].text() {
                "" => f["path"].text().to_owned(),
                to => format!("{} → {to}", f["path"].text()),
            };
            let paths = item["changes"].items().iter().map(path);
            paths.collect::<Vec<_>>().join("\n").into()
        }
        "webSearch" => search(item),
        "imageView" => item["path"].text().into(),
        "imageGeneration" => item["revisedPrompt"].text().into(),
        "mcpToolCall" => {
            return detail::call(
                item["server"].text(),
                item["tool"].text(),
                &item["arguments"],
            );
        }
        _ => {
            return detail::call(
                item["namespace"].text(),
                item["tool"].text(),
                &item["arguments"],
            );
        }
    };
    detail::input(&text)
}
fn search<'v>(item: &'v Value<'_>) -> Cow<'v, str> {
    let action = &item["action"];
    let lines = match action["type"].text() {
        "findInPage" => vec![action["pattern"].text(), action["url"].text()],
        "openPage" => vec![action["url"].text()],
        _ if !action["queries"].items().is_empty() => {
            action["queries"].items().iter().map(Value::text).collect()
        }
        _ => vec![action["query"].text()],
    };
    let text = lines.join("\n");
    if text.trim().is_empty() {
        // The action can arrive later than the query, or stay without details.
        return item["query"].text().into();
    }
    text.into()
}
fn result(item: &Value<'_>) -> String {
    let mut out = Tail::default();
    match item["type"].text() {
        "commandExecution" => return detail::output(item["aggregatedOutput"].text()),
        "webSearch" => out.blocks(item["results"].items()),
        "dynamicToolCall" => out.blocks(item["contentItems"].items()),
        "imageGeneration" => return detail::output(item["savedPath"].text()),
        "mcpToolCall" => {
            out.part(item["error"]["message"].text());
            out.blocks(item["result"]["content"].items());
            if out.is_empty() && item["result"]["structuredContent"].exists() {
                out.push(&detail::json(&item["result"]["structuredContent"]))
            }
        }
        _ => {}
    }
    out.text()
}

/// Codex reports one shell-quoted line. The script inside `sh -lc '…'` is what
/// was asked. Only the lines Codex itself builds are taken apart: any other option
/// can make the shell run something else than the last word.
pub(crate) fn script(command: &str) -> Cow<'_, str> {
    let raw = Cow::Borrowed(command);
    let Some(words) = words(command) else {
        return raw;
    };
    let words = words.iter().map(String::as_str).collect::<Vec<_>>();
    let [path, options @ .., script] = words.as_slice() else {
        return raw;
    };
    let whole = match shell(path).as_str() {
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" => matches!(options, ["-lc" | "-c"]),
        "pwsh" | "powershell" => {
            matches!(options, ["-Command" | "-c"] | ["-NoProfile", "-Command"])
        }
        "cmd" => matches!(options, ["/c"]),
        _ => false,
    };
    if whole && !script.trim().is_empty() {
        return (*script).to_owned().into();
    }
    raw
}
/// The name of a shell, or nothing when it lies where any program could be put.
fn shell(path: &str) -> String {
    let path = path.to_ascii_lowercase();
    let (dir, name) = path.rsplit_once(['/', '\\']).unwrap_or(("", &path));
    let installed = match dir {
        "" | "/bin" | "/usr/bin" | "/usr/local/bin" => true,
        "/opt/homebrew/bin" | "/run/current-system/sw/bin" => true,
        _ => {
            let windows = [r"c:\windows\", r"c:\program files\"];
            windows.iter().any(|w| path.starts_with(w))
                && !path.contains('/')
                && !path.contains("..")
        }
    };
    if !installed {
        return String::new();
    }
    name.strip_suffix(".exe").unwrap_or(name).into()
}
/// The words of a POSIX-quoted line, while they are few and read cleanly.
fn words(line: &str) -> Option<Vec<String>> {
    let mut words = vec![];
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '\'' | '"') => {
                word.get_or_insert_default();
                quote = Some(c)
            }
            (None, ' ' | '\t' | '\n') => {
                words.extend(word.take());
                if words.len() > 8 {
                    return None;
                }
            }
            (None | Some('"'), '\\') => {
                let next = chars.next()?;
                let word = word.get_or_insert_default();
                if quote.is_some() && !matches!(next, '"' | '\\' | '$' | '`' | '\n') {
                    word.push('\\')
                }
                if next != '\n' {
                    word.push(next)
                }
            }
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

#[cfg(test)]
mod tests;
