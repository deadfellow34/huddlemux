//! Reads Antigravity CLI's on-disk `transcript.jsonl` into Huddlemux story entries
//! (user turns, thinking summaries, tool calls, and assistant replies).
use super::{Draft, Part, RUNNING};
use crate::{
    archive::given::Given,
    chat::{antigravity_summary, antigravity_user_text, logged},
    chores::agy::{begun, message},
    json::Value,
    lang::pick,
    progress::plan_row,
    stream::{
        Tool,
        detail::{self, output},
        diff::Diff,
    },
};
use std::{collections::HashMap, path::Path};

const DONE: &str = "Tamamlandı";
const STOPPED: &str = "Durduruldu";
/// Stands in the place of a change. The window translates nothing in the output of a step.
const PART: (&str, &str) = (
    "Değişiklik uzun, kayıtta yalnızca bir kısmı var.",
    "The change is long, and the log has only a part of it.",
);
/// Bytes kept of the change of one file.
const PATCH: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct Reader {
    /// Where the steps without a result stand, by the number that its row will have: the
    /// results follow the calls in their order.
    places: HashMap<u64, usize>,
    /// The commands that went on in the background, by the names of their tasks.
    tasks: HashMap<String, usize>,
}

impl Reader {
    pub(super) fn row(&mut self, draft: &mut Draft, cwd: &Path, row: &Value<'_>) {
        let at = logged(row);
        // The same words again are said again: agy writes nothing twice.
        draft.previous = None;
        match row["type"].text() {
            "USER_INPUT" => {
                let text = antigravity_user_text(row["content"].text());
                if !text.is_empty() {
                    draft.say(true, text, at);
                }
            }
            "CHECKPOINT" => {
                // Shown, but nobody asked for something with it.
                if let Some(text) = antigravity_summary(row["content"].text()) {
                    draft.say(true, &text, at);
                }
            }
            "PLANNER_RESPONSE" => {
                self.went_on(draft);
                let thinking = row["thinking"].text().trim();
                if !thinking.is_empty() {
                    draft.note(Part::Thought, thinking, at);
                }
                // It speaks before it calls.
                let text = row["content"].text().trim();
                if !text.is_empty() {
                    draft.say(false, text, at);
                }
                self.calls(draft, cwd, row, at)
            }
            "SYSTEM_MESSAGE" => self.ends(draft, row["content"].text()),
            "GENERIC" => self.result(draft, row),
            _ => {}
        }
    }
    fn calls(&mut self, draft: &mut Draft, cwd: &Path, row: &Value<'_>, at: Option<i64>) {
        let step = row["step_index"].number::<u64>().unwrap_or(0);
        for (i, call) in row["tool_calls"].items().iter().enumerate() {
            if call["name"].text() == "update_steps" {
                draft.plan(steps(&Given::to(call)), at)
            } else if call["name"].text() == "ask_question" {
                // It says them as a text and ends its turn, but the log has no such text.
                draft.say(false, &questions(&Given::to(call)), at);
            } else if let Some(mut tool) = parse_call(call, step, i) {
                match patch(cwd, call) {
                    Some(patch) => tool.patch = patch,
                    None => tool.output = pick(PART.0, PART.1).into(),
                }
                let place = draft.step(tool, at);
                self.places.insert(step + 1 + i as u64, place);
            }
        }
    }
    /// It would not go on before its steps are over, also when nothing tells how they ended.
    fn went_on(&mut self, draft: &mut Draft) {
        for (_, place) in self.places.drain() {
            if let Some(tool) = draft.tool(place) {
                tool.status = DONE.into()
            }
        }
    }
    fn result(&mut self, draft: &mut Draft, row: &Value<'_>) {
        let step = row["step_index"].number::<u64>();
        let place = step.and_then(|n| self.places.remove(&n));
        let Some((place, tool)) = place.and_then(|n| Some((n, draft.tool(n)?))) else {
            return;
        };
        let content = row["content"].text();
        if row["status"].text() == "RUNNING"
            && let Some((task, _)) = begun(content)
        {
            // Its message tells the rest, which may come days later.
            tool.status = DONE.into();
            self.tasks.insert(task.into(), place);
            return;
        }
        tool.status = match row["status"].text() {
            "ERROR" => "Hata",
            "CANCELED" => STOPPED,
            _ => DONE,
        }
        .into();
        if tool.status != DONE {
            // Nothing was written.
            tool.patch.clear();
            tool.output.clear()
        } else if let Some(line) = line(content) {
            tool.patch = placed(&tool.patch, line)
        }
        tool.exit = row["exit_code"].number();
        if tool.patch.is_empty() {
            let said = Some(bare(content)).filter(|s| !s.trim().is_empty());
            let said = output(said.unwrap_or(row["error"].text()));
            if !tool.output.is_empty() {
                tool.output.push('\n')
            }
            tool.output.push_str(&said)
        }
    }
    /// The program tells the assistant that a command in the background is over.
    fn ends(&mut self, draft: &mut Draft, content: &str) {
        let Some((task, said)) = message(content) else {
            return;
        };
        let own = said
            .strip_prefix("Task id \"")
            .and_then(|said| said.strip_prefix(task)?.strip_prefix("\" "));
        let Some((said, place)) = own.and_then(|said| Some((said, self.tasks.remove(task)?)))
        else {
            return;
        };
        let Some(tool) = draft.tool(place) else {
            return;
        };
        if said.starts_with("was canceled") {
            tool.status = STOPPED.into()
        }
        let result = said
            .split_once("with result:\n")
            .map_or("", |(_, rest)| rest);
        let result = result
            .rsplit_once("\nLog: ")
            .map_or(result, |(text, _)| text);
        let mut lines = result.lines().take(3);
        tool.exit = lines.find_map(|line| {
            let code = line.strip_prefix("Command exited with code ")?;
            code.trim_end_matches('.').parse().ok()
        });
        tool.output = output(result)
    }
}

/// A result without the two times above it.
fn bare(content: &str) -> &str {
    let mut text = content;
    for name in ["Created At: ", "Completed At: "] {
        if text.starts_with(name) {
            text = text.split_once('\n').map_or("", |(_, rest)| rest)
        }
    }
    text
}
fn steps(given: &Given<'_>) -> Vec<String> {
    let mut rows = Vec::new();
    given.read("steps", |list| {
        let row = |v: &Value<'_>| {
            let status = match v["status"].text() {
                "done" => "completed",
                other => other,
            };
            plan_row(status, v["title"].text())
        };
        rows = list.items().iter().take(64).filter_map(row).collect()
    });
    rows
}
/// Questions as agy writes them into its answer.
fn questions(given: &Given<'_>) -> String {
    let mut all = Vec::new();
    given.read("questions", |list| {
        for q in list.items().iter().take(8) {
            let options = q["options"].items().iter().take(16).enumerate();
            let rows = options.map(|(i, o)| {
                let name = Some(o.text()).filter(|name| !name.is_empty());
                format!("\n- [{}] {}", i + 1, name.unwrap_or(o["label"].text()))
            });
            all.push(q["question"].text().to_owned() + &rows.collect::<String>())
        }
    });
    all.join("\n\n")
}
/// What a call writes into a file. None when the log holds only a part of it.
fn patch(cwd: &Path, call: &Value<'_>) -> Option<String> {
    let given = Given::to(call);
    let path = given.text("Path");
    let new = call["name"].text() == "write_file";
    let mut diff = Diff::new(cwd, (!new).then_some(&path), Some(&path), PATCH);
    let whole = match call["name"].text() {
        "write_file" => given
            .whole("Content")
            .map(|text| diff.compare(0, "", &text))
            .is_some(),
        "edit_file" if given.has("Edits") => given.read("Edits", |list| {
            for v in list.items() {
                swap(&mut diff, v["Target"].text(), v["Replacement"].text())
            }
        }),
        "edit_file" => given
            .whole("Target")
            .zip(given.whole("Replacement"))
            .map(|(old, new)| swap(&mut diff, &old, &new))
            .is_some(),
        _ => return Some(String::new()),
    };
    whole.then(|| match (path.is_empty(), new) {
        (true, _) => String::new(),
        (_, true) => diff.named(),
        _ => diff.text(),
    })
}
/// Compares two passages of a file. They mostly end within a line or before its end, which
/// says nothing about the end of the file. When only one does, that is a part of the change.
fn swap(diff: &mut Diff, old: &str, new: &str) {
    let told = old.ends_with('\n') || new.ends_with('\n');
    let line = |text: &str| match told || text.is_empty() {
        true => text.to_owned(),
        false => format!("{text}\n"),
    };
    diff.compare(0, &line(old), &line(new))
}
/// The line that a single change begins with.
fn line(content: &str) -> Option<u64> {
    let (said, rest) = content.split_once(" starting at line ")?;
    let one = said.lines().last()?.starts_with("Made 1 replacement ");
    let digits = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse().ok().filter(|&n| one && n > 1)
}
/// The same change at its place in the file.
fn placed(patch: &str, line: u64) -> String {
    let (old, new) = ("\n@@ -1,", " +1,");
    match patch.split_once(old) {
        Some((head, rest)) if !rest.contains("\n@@ ") => {
            let rest = rest.replacen(new, &format!(" +{line},"), 1);
            format!("{head}\n@@ -{line},{rest}")
        }
        _ => patch.into(),
    }
}

fn parse_call(call: &Value<'_>, step_index: u64, idx: usize) -> Option<Tool> {
    let raw_name = call["name"].text();
    if raw_name.is_empty() {
        return None;
    }
    let given = Given::to(call);
    let (kind, name, detail, input) = match raw_name {
        "run_command" => {
            let cmd = given.text("CommandLine");
            let summary = given.text("toolSummary");
            let detail = if summary.is_empty() {
                first_line(&cmd)
            } else {
                summary
            };
            ("execute", "Komut", detail, cmd)
        }
        "read_file" => {
            let path = given.text("Path");
            ("read", "Oku", basename(&path), path)
        }
        "edit_file" => {
            let path = given.text("Path");
            ("edit", "Düzenle", basename(&path), path)
        }
        "write_file" => {
            let path = given.text("Path");
            ("write", "Yaz", basename(&path), path)
        }
        "search_web" => {
            let q = given.text("query");
            ("search", "Web arama", first_line(&q), q)
        }
        "invoke_subagent" => {
            let role = given.text("Role");
            let kind_name = given.text("TypeName");
            let detail = if !role.is_empty() { role } else { kind_name };
            let prompt = given.text("Prompt");
            ("agent", "Alt ajan", first_line(&detail), prompt)
        }
        "run_workflow" => {
            let desc = given.text("Description");
            ("agent", "İş akışı", first_line(&desc), desc)
        }
        "send_message" => {
            let msg = given.text("Message");
            ("agent", "Ajan mesajı", first_line(&msg), msg)
        }
        "manage_task" => {
            let act = given.text("Action");
            ("execute", "Görev", act, String::new())
        }
        other => ("execute", other, String::new(), String::new()),
    };
    Some(Tool {
        id: format!("agy-{step_index}-{idx}"),
        name: name.to_owned(),
        status: RUNNING.to_owned(),
        kind: kind.to_owned(),
        detail,
        input: detail::input(&input),
        ..Default::default()
    })
}

fn first_line(s: &str) -> String {
    let line = s.lines().next().unwrap_or("").trim();
    let mut out: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        out.push('…');
    }
    out
}

fn basename(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned())
}

#[cfg(test)]
mod tests;
