//! What the log of Claude Code tells between the messages. Every block of an
//! answer is a record of its own there. A result is a record of the user and
//! names only its call.
use super::{Draft, Part, RUNNING, millis};
use crate::{
    chat::{content, logged, narration, recap, sent_along, speaker, stopped, told},
    json::Value,
    progress::summarized_model,
    stream::Tool,
    subscription::{
        claude_plan::Plan,
        claude_steps::{Steps, details},
    },
};
use std::{collections::HashMap, path::Path};

pub(in crate::archive) use crate::chat::injected;

#[derive(Default)]
pub(super) struct Reader {
    steps: Steps,
    plan: Plan,
    /// Where the step of a call stands.
    places: HashMap<String, usize>,
}
impl Reader {
    pub(super) fn row(&mut self, draft: &mut Draft, cwd: &Path, row: &Value<'_>) {
        // Requests and attachments carry messages too, and sub-agents have a
        // conversation of their own.
        let kind = row["type"].text();
        let along = kind == "attachment" && sent_along(row);
        if !(along || matches!(kind, "user" | "assistant")) || row["isSidechain"].yes() {
            return;
        }
        let at = logged(row);
        if let Some(rows) = self.plan.observe(row) {
            draft.plan(rows, at)
        }
        let content = content(row);
        self.say(draft, row, content.text());
        for part in content.items() {
            match part["type"].text() {
                "text" => self.say(draft, row, part["text"].text()),
                "thinking" => match narration::logged(row, part) {
                    Some(text) => self.say(draft, row, text),
                    None => draft.note(Part::Thought, summary(row, part), at),
                },
                _ => {
                    if let Some(tool) = self.steps.part(cwd, row, part) {
                        self.step(draft, tool, took(details(row)), at)
                    }
                }
            }
        }
    }
    fn say(&mut self, draft: &mut Draft, row: &Value<'_>, text: &str) {
        let Some(user) = speaker(row) else {
            return;
        };
        if injected(row) {
            // The summary is shown, but nobody asked for something with it.
            if !recap(text) || !draft.say(user, text, logged(row)) {
                draft.skip(user, text)
            }
        } else if user && stopped(text) {
            draft.add(false, Part::Stopped, logged(row))
        } else if let Some((user, text)) = told(user, text)
            && draft.say(user, &text, logged(row))
            && user
        {
            self.plan.begin()
        }
    }
    fn step(&mut self, draft: &mut Draft, tool: Tool, took: Option<u64>, at: Option<i64>) {
        let place = self.places.get(&tool.id).copied();
        if tool.status == RUNNING {
            // Sub-agents have a list of their own, so their calls have no kind.
            if place.is_none() && !tool.kind.is_empty() {
                let id = tool.id.clone();
                self.places.insert(id, draft.step(tool, at));
            }
            return;
        }
        let step = place.and_then(|place| draft.tool(place));
        let Some(step) = step.filter(|step| step.status == RUNNING) else {
            return;
        };
        step.status = tool.status;
        step.patch = tool.patch;
        step.output = tool.output;
        step.exit = tool.exit.or(step.exit);
        step.duration = tool.duration.or(took).or(step.duration)
    }
}
/// The readable thinking of a record. Only these models hand it over as a
/// summary, and the record may name another form.
fn summary<'v>(row: &'v Value<'v>, part: &'v Value<'v>) -> &'v str {
    let told = matches!(row["thinkingDisplay"].text(), "" | "summarized");
    if told && summarized_model(row["message"]["model"].text()) {
        return part["thinking"].text();
    }
    ""
}
/// How long a tool says it took. Most of them do not.
fn took(details: &Value<'_>) -> Option<u64> {
    let ms = details["durationMs"].number::<f64>().map(|n| n / 1000.);
    millis(ms.or(details["durationSeconds"].number())?)
}

#[cfg(test)]
mod tests;
