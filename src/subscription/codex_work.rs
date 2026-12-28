//! What Codex does just now, so that a request for a permission can be shown whole:
//! the request itself names no more than the step.
use super::codex_ask;
use crate::{
    json::Value,
    stream::{ROOM, Tool, detail},
};
use std::collections::{HashMap, HashSet};

/// Changes that wait to be asked about, by their step.
pub(super) type Patches = HashMap<String, String>;

/// Keeps the change of a step when all of it is known and fits on a card.
pub(super) fn keep(patches: &mut Patches, p: &Value<'_>) {
    let (key, changes) = if p["item"]["type"].text() == "fileChange" {
        (p["item"]["id"].text(), &p["item"]["changes"])
    } else {
        (p["itemId"].text(), &p["changes"])
    };
    if key.is_empty() {
        return;
    }
    patches.remove(key);
    if !changes.items().is_empty() && patches.len() < 64 && changes.items().iter().all(told) {
        let diff = changes.encode();
        if diff.len() <= ROOM {
            patches.insert(key.to_owned(), diff);
        }
    }
}
/// An empty file has no text to show when it comes or goes.
fn told(change: &Value<'_>) -> bool {
    let empty = matches!(change["kind"]["type"].text(), "add" | "delete")
        && matches!(change["diff"], Value::String(_));
    !change["path"].text().is_empty() && (empty || !change["diff"].text().is_empty())
}

/// A refused request of a sub-agent as a step. Its own steps are not among those of the
/// turn, and the user would not hear of it.
pub(super) fn refused(request: &Value<'_>, why: &str) -> Option<Tool> {
    let params = &request["params"];
    let kind = match request["method"].text() {
        "item/commandExecution/requestApproval" => "commandExecution",
        "item/fileChange/requestApproval" => "fileChange",
        _ => return None,
    };
    Some(Tool {
        id: params["itemId"].text().into(),
        kind: kind.into(),
        input: detail::input(params["command"].text()),
        status: "Reddedildi".into(),
        reason: why.into(),
        ..Default::default()
    })
}

/// The steps of the sub-agents. Each works in a thread and a turn of its own, and
/// asks the user through the connection of the chat.
#[derive(Default)]
pub(super) struct Crew(HashMap<String, Work>);

#[derive(Default)]
struct Work {
    commands: HashSet<String>,
    patches: Patches,
}

impl Crew {
    /// Follows a line about one of them.
    pub(super) fn see(&mut self, method: &str, p: &Value<'_>) {
        let (thread, item) = (p["threadId"].text(), &p["item"]);
        if method == "turn/completed" {
            self.0.remove(thread);
            return;
        }
        let (id, kind) = (item["id"].text(), item["type"].text());
        let begins = matches!(method, "item/started" | "item/fileChange/patchUpdated");
        if !begins && method != "item/completed" {
            return;
        }
        // Only so many at once. Those that are known go on being followed.
        if self.0.len() >= 64 && !self.0.contains_key(thread) {
            return;
        }
        let work = self.0.entry(thread.to_owned()).or_default();
        match kind {
            "commandExecution" if begins && work.commands.len() < 256 => {
                work.commands.insert(id.to_owned());
            }
            "commandExecution" => {
                work.commands.remove(id);
            }
            "fileChange" if !begins => {
                work.patches.remove(id);
            }
            _ if begins => keep(&mut work.patches, p),
            _ => {}
        }
    }
    /// Whether the user may answer a request of a sub-agent.
    pub(super) fn asks(&self, event: &Value<'_>) -> bool {
        let p = &event["params"];
        let none = HashSet::new();
        let work = self.0.get(p["threadId"].text());
        let running = work.map_or(&none, |work| &work.commands);
        codex_ask::ours(event, p["threadId"].text(), p["turnId"].text(), running)
    }
    pub(super) fn patch(&self, p: &Value<'_>) -> Option<&str> {
        let work = self.0.get(p["threadId"].text())?;
        work.patches.get(p["itemId"].text()).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn the_changes_of_a_known_agent_are_followed_however_many_work() {
        let mut crew = Crew::default();
        let change = |thread: usize, text: &str| {
            format!(
                r#"{{"threadId":"t{thread}","item":{{"id":"i","type":"fileChange","changes":[{{"path":"a","kind":{{"type":"update"}},"diff":"{text}"}}]}}}}"#
            )
        };
        let mut see = |thread, text: &str| {
            crew.see(
                "item/started",
                &parse(change(thread, text).as_bytes()).unwrap(),
            );
            let asked = format!(r#"{{"threadId":"t{thread}","itemId":"i"}}"#);
            let patch = crew.patch(&parse(asked.as_bytes()).unwrap());
            patch.map(|patch| patch.contains(text))
        };
        for thread in 0..64 {
            assert_eq!(see(thread, "first"), Some(true));
        }
        assert_eq!(
            see(3, "second"),
            Some(true),
            "the card would show the older one"
        );
        assert_eq!(see(64, "first"), None);
    }
}
