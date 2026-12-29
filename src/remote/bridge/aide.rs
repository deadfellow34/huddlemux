//! What one sub-agent did, for a window on another computer. The window names a row of
//! the list that it was sent, never a log or a path. Nothing here writes to the log.
use super::{
    BAD, STALE,
    story::{Room, Steps, encode},
    worker::Slot,
};
use crate::{
    agents::Agent,
    archive::{
        aide::{self, Aide, Look},
        story::Entry,
    },
    chat::Chat,
    index::Index,
    json::{Value, quote},
    time,
};
use std::collections::VecDeque;

/// What the hello of a host names that has this operation.
pub const FEATURE: &str = "aide";
/// The log of a sub-agent, and what of it still has to be told.
pub(super) struct Opened {
    name: String,
    log: Aide,
    left: VecDeque<Entry>,
}
impl Opened {
    fn new(chat: &Chat, name: &str) -> Option<Self> {
        let path = aide::find(&Index::new().ok()?, chat, name)?;
        Some(Self {
            name: name.to_owned(),
            log: Aide::open(&path, chat).ok()?,
            left: VecDeque::new(),
        })
    }
    fn next(&mut self, steps: Option<Steps>) -> Vec<String> {
        let (mut rows, mut room) = (Vec::new(), Room::of(steps));
        while let Some(entry) = self.left.front() {
            let row = encode(entry, steps);
            if !room.takes(row.len()) {
                break;
            }
            rows.push(row);
            self.left.pop_front();
        }
        rows
    }
}

impl Slot {
    /// A row of the list that the window shows: of a chat that a terminal goes on with,
    /// or of the last turn from here.
    fn row(&self, number: u64, there: bool) -> Option<Agent> {
        if there {
            return self.follow.as_ref()?.member(number).cloned();
        }
        let state = self.progress.lock().ok()?;
        state.agents.iter().find(|a| a.number == number).cloned()
    }
    /// The chat, by the name it has got even if its first turn still runs.
    pub(super) fn named(&self) -> Chat {
        let state = self.progress.lock().ok();
        let (chat, id) = state.map_or((None, None), |s| (s.chat.clone(), s.session.clone()));
        let mut chat = chat.unwrap_or_else(|| self.chat.clone());
        chat.id = id.or(chat.id);
        chat
    }
    /// What is new of it, and all of it at the first question.
    pub(super) fn tell_aide(&mut self, v: &Value<'_>) -> Result<String, String> {
        let number = v["agent"].number::<u64>().ok_or(BAD)?;
        let agent = self.row(number, v["there"].yes()).ok_or(STALE)?;
        let known = self.aide.as_ref().is_some_and(|o| o.name == agent.id());
        if !known && self.aide.is_some() && matches!(v["first"], Value::Bool(false)) {
            return Ok(r#"{"anew":true}"#.into());
        }
        if v["first"].yes() || !known {
            let chat = aide::kept_by(&self.named(), agent.by);
            self.aide = Opened::new(&chat, agent.id())
        }
        let row = agent.encode();
        // Keep the assignment on the private, on-demand detail channel.
        let task = agent
            .assignment()
            .filter(|_| v["task"].yes())
            .map(|task| format!(r#","task":{}"#, quote(task)))
            .unwrap_or_default();
        let Some(open) = &mut self.aide else {
            return Ok(format!(r#"{{"agent":{row}{task},"none":true}}"#));
        };
        // The log may be moved just now. The next look will tell.
        match open.log.read().unwrap_or(Look::Same) {
            Look::Same => {}
            Look::News(news) => open.left.extend(news),
            Look::Anew => {
                self.aide = None;
                return Ok(format!(r#"{{"agent":{row},"anew":true}}"#));
            }
        }
        let entries = open.next(Steps::asked(v));
        Ok(format!(
            r#"{{"agent":{row}{task},"entries":[{}],"more":{},"cut":{},"sealed":{},"now":{}}}"#,
            entries.join(","),
            !open.left.is_empty(),
            open.log.cut(),
            open.log.sealed(),
            time::now()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agents::Roster, json::parse, model::Provider};

    #[test]
    fn only_the_requested_agent_detail_includes_its_assignment() {
        let mut roster = Roster::default();
        let start = br#"{"threadId":"root","item":{"type":"subAgentActivity","kind":"started","agentThreadId":"child","task":"Check \"files\""}} "#;
        roster.codex("root", &parse(start).unwrap());
        // A provider without a local agent log exercises the none response.
        let mut slot = Slot::new(Chat::new(Provider::Claude, None).unwrap());
        slot.progress.lock().unwrap().agents = roster.rows;
        let ask = |slot: &mut Slot, request: &[u8]| slot.tell_aide(&parse(request).unwrap());
        assert!(ask(&mut slot, br#"{"agent":2,"task":true}"#).is_err());
        let old = ask(&mut slot, br#"{"agent":1}"#).unwrap();
        assert!(!old.contains("files"));
        let wire = ask(&mut slot, br#"{"agent":1,"task":true}"#).unwrap();
        let page = parse(wire.as_bytes()).unwrap();
        assert!(page["none"].yes());
        assert_eq!(page["task"].text(), r#"Check "files""#);
        assert!(!page["agent"]["task"].exists());
        let path = std::env::temp_dir().join(super::super::random_code().unwrap());
        std::fs::write(&path, b"{}\n").unwrap();
        slot.aide = Some(Opened {
            name: "other".into(),
            log: Aide::open(&path, &slot.named()).unwrap(),
            left: VecDeque::new(),
        });
        let wire = ask(&mut slot, br#"{"agent":1,"first":false}"#).unwrap();
        assert!(parse(wire.as_bytes()).unwrap()["anew"].yes());
        std::fs::remove_file(path).unwrap();
    }
}
