//! What a Codex log tells between the messages. Its generations keep different
//! records: the raw calls of the model with the answers it got, events about
//! what ran, and finished items. One step can stand in several of them, so all
//! are read as items of the live protocol and joined by their id.
use super::{Draft, Part, RUNNING};
use crate::{
    cache::hash,
    chat::{self, logged},
    json::{self, Value},
    model::Provider,
    progress,
    stream::{Tool, detail::Tail},
};
use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
    path::Path,
};

mod calls;
mod edits;
mod items;
mod report;
use calls::Call;
pub(in crate::archive) use items::kind as tool_kind;

/// Where the step of a call stands.
struct Place {
    entry: usize,
    /// Only the raw call and its answer tell of it. In a log that keeps finished
    /// items it would have one if it had been a step in the window.
    raw: bool,
}
/// Where the reader writes, and when the record at hand was logged.
struct Sheet<'a> {
    draft: &'a mut Draft,
    cwd: &'a Path,
    at: Option<i64>,
}
impl Sheet<'_> {
    fn note(&mut self, part: fn(String) -> Part, text: &str) {
        self.draft.note(part, text, self.at)
    }
    fn plan(&mut self, rows: Vec<String>) {
        self.draft.plan(rows, self.at)
    }
}

#[derive(Default)]
pub(super) struct Reader {
    /// The step of every call by its id.
    places: HashMap<String, Place>,
    /// Calls that ask a command for more output, with its terminal session.
    polls: HashMap<String, String>,
    /// The step that began a terminal session.
    sessions: HashMap<String, String>,
    twins: Twins,
    /// An abort must belong to a visible question, never an earlier finished turn.
    pub(super) asked: bool,
    turn_id: String,
    /// The log keeps finished items.
    itemized: bool,
    /// The log goes on in front of what was read.
    pub(super) cut: bool,
    /// Entries that are not shown.
    pub(super) unseen: HashSet<usize>,
}
impl Reader {
    /// The first record says how the rest is kept. A page alone may not show it:
    /// a fork begins with raw records of its parent.
    pub(super) fn head(&mut self, line: &[u8]) {
        let head = json::parse(line);
        let mode = head.as_ref().map(|v| v["payload"]["history_mode"].text());
        self.itemized = mode == Some("paginated")
    }
    pub(super) fn row(&mut self, draft: &mut Draft, cwd: &Path, mut row: Value<'_>) {
        if super::super::codex_boundary(&row) {
            draft.previous = None;
        }
        chat::message(&row, false, Provider::Codex, |user, text, at| {
            if draft.say(user, text, at) && user {
                self.asked = true;
                if self.turn_id.is_empty() {
                    self.turn_id = row["payload"]["turn_id"].text().into();
                }
            }
        });
        let at = logged(&row);
        let sheet = &mut Sheet { draft, cwd, at };
        let p = items::take(&mut row, "payload");
        match row["type"].text() {
            "event_msg" => self.event(sheet, p),
            "response_item" => self.record(sheet, p),
            _ => {}
        }
    }
    /// A page begins or ends here. In a log with items, a call that only raw
    /// records tell of so far is not shown. Its item can still come behind the
    /// border, and then the step stands there.
    pub(super) fn border(&mut self) {
        let raw = self.raw().collect::<Vec<_>>();
        self.unseen.extend(raw)
    }
    /// Entries that a log with items has not made steps of.
    pub(super) fn raw(&self) -> impl Iterator<Item = usize> {
        let raw = self.places.values().filter(|p| self.itemized && p.raw);
        raw.map(|p| p.entry)
    }
    pub(super) fn matches_turn(&self, id: &str) -> bool {
        id.is_empty() || self.turn_id.is_empty() || id == self.turn_id
    }
    fn event(&mut self, sheet: &mut Sheet<'_>, mut p: Value<'_>) {
        match p["type"].text() {
            "task_started" | "turn_started" => {
                self.turn_id = p["turn_id"].text().into();
                self.asked = false;
            }
            "turn_aborted" | "task_complete" | "turn_complete" => {
                let id = p["turn_id"].text();
                if !self.matches_turn(id) {
                    return;
                }
                if self.asked && p["type"].text() == "turn_aborted" {
                    sheet.draft.add(false, Part::Stopped, sheet.at);
                }
                self.asked = false;
                self.turn_id.clear();
            }
            "agent_message" => {
                let shown = p["phase"].text() != "commentary";
                self.said(sheet, Twin::Event, p["message"].text(), shown)
            }
            "agent_reasoning" => self.thought(sheet, Twin::Event, &[&p["text"]]),
            "plan_update" => sheet.plan(progress::plan(p["plan"].items(), "step")),
            "item_completed" => self.item(sheet, items::take(&mut p, "item")),
            _ => self.run(sheet, p),
        }
    }
    fn item(&mut self, sheet: &mut Sheet<'_>, item: Value<'_>) {
        // Older logs keep this one item too, so it says nothing about them.
        if item["type"].text() == "Plan" {
            return sheet.note(Part::Remark, item["text"].text());
        }
        self.itemized = true;
        match item["type"].text() {
            "UserMessage" => {}
            "AgentMessage" => {
                let texts = item["content"].items().iter().map(|c| c["text"].text());
                let shown = item["phase"].text() == "final_answer";
                self.said(sheet, Twin::Item, &texts.collect::<String>(), shown)
            }
            "Reasoning" => {
                let texts = item["summary_text"].items().iter().collect::<Vec<_>>();
                self.thought(sheet, Twin::Item, &texts)
            }
            _ => self.run(sheet, item),
        }
    }
    fn record(&mut self, sheet: &mut Sheet<'_>, p: Value<'_>) {
        match p["type"].text() {
            "function_call" | "custom_tool_call" | "local_shell_call" => self.called(sheet, &p),
            "function_call_output" | "custom_tool_call_output" => {
                self.answered(sheet, p["call_id"].text(), &p["output"])
            }
            "web_search_call" => self.hosted(sheet, "webSearch", p),
            "image_generation_call" => self.hosted(sheet, "imageGeneration", p),
            // The rest of this record is the raw or the encrypted reasoning. In a
            // log with items, one that has none was copied from another chat.
            "reasoning" if !self.itemized => {
                let texts = p["summary"].items().iter().map(|s| &s["text"]);
                self.thought(sheet, Twin::Record, &texts.collect::<Vec<_>>())
            }
            _ => {}
        }
    }
    /// What the assistant said is a remark unless `chat::message` has shown it.
    fn said(&mut self, sheet: &mut Sheet<'_>, twin: Twin, text: &str, shown: bool) {
        if self.twins.first(twin, ("said", text.trim())) && !shown {
            sheet.note(Part::Remark, text)
        }
    }
    fn thought(&mut self, sheet: &mut Sheet<'_>, twin: Twin, texts: &[&Value<'_>]) {
        let texts = texts.iter().map(|t| t.text().trim());
        let new = texts.filter(|t| !t.is_empty() && self.twins.first(twin, ("thought", t)));
        let new = new.collect::<Vec<_>>().join("\n\n");
        sheet.note(Part::Thought, &new)
    }
    fn place(&mut self, sheet: &mut Sheet<'_>, tool: Tool, raw: bool) {
        // Real ids are short. A longer one would be kept twice for nothing.
        if tool.id.len() <= 512 {
            let id = tool.id.clone();
            let entry = sheet.draft.step(tool, sheet.at);
            self.places.insert(id, Place { entry, raw });
        }
    }
    /// An event or an item. It knows best what ran and what came of it.
    fn run(&mut self, sheet: &mut Sheet<'_>, p: Value<'_>) {
        // A look at a command that has its own step.
        if p["source"].text() == "unified_exec_interaction" {
            return;
        }
        let Some((kind, done)) = items::kind(&p) else {
            return;
        };
        let Some(tool) = items::step(sheet.cwd, kind, done, p) else {
            return;
        };
        let place = self.places.get_mut(&tool.id);
        let Some(place) = place.filter(|p| !self.unseen.contains(&p.entry)) else {
            if self.begins(&tool) {
                self.place(sheet, tool, false)
            }
            return;
        };
        let Some(step) = sheet.draft.tool(place.entry) else {
            return;
        };
        place.raw = false;
        for (old, new) in [
            (&mut step.kind, tool.kind),
            (&mut step.name, tool.name),
            (&mut step.detail, tool.detail),
            (&mut step.input, tool.input),
            (&mut step.patch, tool.patch),
            (&mut step.output, tool.output),
        ] {
            if !new.is_empty() {
                *old = new
            }
        }
        if done {
            step.status = tool.status;
            step.exit = tool.exit.or(step.exit);
            step.duration = tool.duration.or(step.duration)
        }
    }
    /// Whether an event or an item without a place is a step of its own.
    fn begins(&mut self, tool: &Tool) -> bool {
        // The model gives its calls such ids. When the record of one is neither
        // here nor in the window before, it stands on an older page, and that page
        // has looked ahead for its end.
        let asked = tool.id.starts_with("call_") && !self.places.contains_key(&tool.id);
        // In a log with items only these calls are shown without one.
        let steps = ["commandExecution", "fileChange", "imageView", "mcpToolCall"];
        if self.cut && asked && (!self.itemized || steps.contains(&tool.kind.as_str())) {
            return false;
        }
        // An item always has its id. An event can tell of the same search as a
        // record that has none.
        self.itemized || self.twins.search(Twin::Event, tool)
    }
    fn called(&mut self, sheet: &mut Sheet<'_>, p: &Value<'_>) {
        let (tool, raw) = match calls::read(sheet.cwd, p) {
            // Without an answer it was cut off, and so was its item.
            Call::Step(tool) => (tool, false),
            Call::Other(tool) => (tool, true),
            Call::Plan(rows) => return sheet.plan(rows),
            Call::Poll(session) => {
                self.polls.insert(p["call_id"].text().into(), session);
                return;
            }
            Call::Nothing => return,
        };
        if !self.places.contains_key(&tool.id) {
            self.place(sheet, tool, raw)
        }
    }
    /// A call that ran at the provider. Its record is all there is, and in many
    /// logs it has no id, although an event tells of the same call.
    fn hosted(&mut self, sheet: &mut Sheet<'_>, kind: &'static str, mut p: Value<'_>) {
        let named = !p["id"].text().is_empty();
        if let Value::Object(fields) = &mut p
            && !named
        {
            fields.push(("id".into(), items::text(kind)))
        }
        let Some(mut tool) = items::step(sheet.cwd, kind, true, p) else {
            return;
        };
        if !named {
            let place = (sheet.at, sheet.draft.entries.len(), &tool.input);
            tool.id = format!("{kind} {:016x}", hash(place))
        }
        if !self.places.contains_key(&tool.id) && self.twins.search(Twin::Record, &tool) {
            self.place(sheet, tool, true)
        }
    }
    fn answered(&mut self, sheet: &mut Sheet<'_>, id: &str, output: &Value<'_>) {
        if let Some(session) = self.polls.remove(id) {
            return self.polled(sheet, &session, output);
        }
        let Some(place) = self.places.get_mut(id) else {
            return;
        };
        let step = sheet.draft.tool(place.entry);
        let Some(step) = step.filter(|step| step.status == RUNNING) else {
            return;
        };
        let answer = report::read(&step.kind, output);
        step.output = answer.output;
        step.exit = answer.exit;
        if answer.session.is_empty() {
            step.status = answer.status.into();
            step.duration = answer.took;
            place.raw = true
        } else {
            // It goes on in a terminal. A later call asks for the rest.
            self.sessions.insert(answer.session, id.into());
        }
    }
    fn polled(&mut self, sheet: &mut Sheet<'_>, session: &str, output: &Value<'_>) {
        let id = self.sessions.get(session);
        let Some(place) = id.and_then(|id| self.places.get_mut(id)) else {
            return;
        };
        let step = sheet.draft.tool(place.entry);
        let Some(step) = step.filter(|step| step.status == RUNNING) else {
            return;
        };
        let answer = report::read(&step.kind, output);
        let mut all = Tail::default();
        all.part(&step.output);
        if answer.exit.is_some() || !answer.session.is_empty() {
            all.part(&answer.output)
        }
        step.output = all.text();
        if answer.exit.is_some() {
            step.exit = answer.exit;
            step.status = answer.status.into();
            place.raw = true
        }
    }
}

/// The forms in which one thing is logged without an id that says so.
#[derive(Clone, Copy)]
enum Twin {
    Event,
    Item,
    Record,
}
/// Every form lists all of them in the same order. So the second thought in one
/// form is new only when no other form had two of them.
#[derive(Default)]
struct Twins(HashMap<u64, [u32; 3]>);
impl Twins {
    /// Whether no other form has brought this one yet.
    fn first(&mut self, form: Twin, what: impl Hash) -> bool {
        let seen = self.0.entry(hash(what)).or_default();
        let most = seen.iter().copied().max();
        let own = &mut seen[form as usize];
        *own += 1;
        Some(*own) > most
    }
    /// Of all steps only searches lack a common id.
    fn search(&mut self, form: Twin, tool: &Tool) -> bool {
        tool.kind != "webSearch" || self.first(form, ("search", &tool.input))
    }
}

#[cfg(test)]
mod tests;
