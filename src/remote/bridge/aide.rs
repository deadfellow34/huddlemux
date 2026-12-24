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
    json::Value,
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
        if v["first"].yes() || !known {
            self.aide = Opened::new(&self.named(), agent.id())
        }
        let row = agent.encode();
        let Some(open) = &mut self.aide else {
            return Ok(format!(r#"{{"agent":{row},"none":true}}"#));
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
            r#"{{"agent":{row},"entries":[{}],"more":{},"cut":{},"sealed":{},"now":{}}}"#,
            entries.join(","),
            !open.left.is_empty(),
            open.log.cut(),
            open.log.sealed(),
            time::now()
        ))
    }
}
