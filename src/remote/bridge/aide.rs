//! What one sub-agent did, for a window on another computer. The window names a row of
//! the list that it was sent, never a log or a path. For one of an earlier turn, which is
//! not in the list any more, it says the alias that the row had. Nothing here writes to the
//! log.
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
    chores,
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
    fn earlier(index: &Index, chat: &Chat, alias: &str) -> Option<Self> {
        let (name, path) = aide::find_alias(index, chat, alias)?;
        Some(Self {
            name,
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

/// The question is for one of an earlier turn.
fn asks_earlier(v: &Value<'_>) -> bool {
    v["alias"].exists()
}
/// Only the process that has the last turn can answer. For one of a terminal and for one of
/// an earlier turn the logs are enough.
#[cfg(any(unix, test))]
pub(super) fn needs_owner(v: &Value<'_>) -> bool {
    !v["there"].yes() && !asks_earlier(v)
}
/// The row, and its assignment if that is asked for.
fn about(agent: &Agent, v: &Value<'_>) -> String {
    // Keep the assignment on the private, on-demand detail channel.
    let task = agent
        .assignment()
        .filter(|_| v["task"].yes())
        .map(|task| format!(r#""task":{},"#, quote(task)))
        .unwrap_or_default();
    format!(r#""agent":{},{task}"#, agent.encode())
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
        if asks_earlier(v) {
            return self.tell_earlier(Index::new, v);
        }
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
        self.page(&about(&agent, v), v)
    }
    /// The same for one that the list of the last turn may not have any more. Its log is
    /// looked for among those of this chat alone, so nothing has to be kept for it here.
    fn tell_earlier(
        &mut self,
        index: impl FnOnce() -> Result<Index, String>,
        v: &Value<'_>,
    ) -> Result<String, String> {
        let alias = v["alias"].text();
        if !chores::is_alias(alias) {
            return Err(BAD.into());
        }
        let open = self.aide.as_ref();
        let known = open.is_some_and(|o| chores::alias(&o.name) == alias);
        if !known && matches!(v["first"], Value::Bool(false)) {
            return Ok(r#"{"anew":true}"#.into());
        }
        if v["first"].yes() || !known {
            let index = index()?;
            self.aide = Opened::earlier(&index, &self.named(), alias)
        }
        // Another turn may give the number of this row to another one.
        let number = v["agent"].number::<u64>();
        let state = self.progress.lock().map_err(|_| STALE)?;
        let same = |a: &&Agent| Some(a.number) == number && a.alias().as_deref() == Some(alias);
        let about = state.agents.iter().find(same).map(|a| about(a, v));
        drop(state);
        self.page(&about.unwrap_or_default(), v)
    }
    /// What is new in the log that is open, behind what is told `about` the sub-agent itself.
    fn page(&mut self, about: &str, v: &Value<'_>) -> Result<String, String> {
        let Some(open) = &mut self.aide else {
            return Ok(format!(r#"{{{about}"none":true}}"#));
        };
        // The log may be moved just now. The next look will tell.
        match open.log.read().unwrap_or(Look::Same) {
            Look::Same => {}
            Look::News(news) => open.left.extend(news),
            Look::Anew => {
                self.aide = None;
                return Ok(format!(r#"{{{about}"anew":true}}"#));
            }
        }
        let entries = open.next(Steps::asked(v));
        Ok(format!(
            r#"{{{about}"entries":[{}],"more":{},"cut":{},"sealed":{},"now":{}}}"#,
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
    fn one_of_an_earlier_turn_is_read_by_the_alias_that_its_row_had() {
        let dir = std::env::temp_dir().join(super::super::random_code().unwrap());
        let logs = dir.join("projects/p/s1/subagents");
        std::fs::create_dir_all(&logs).unwrap();
        for id in ["s1", "s2"] {
            let row = format!("{{\"sessionId\":\"{id}\",\"cwd\":{dir:?}}}\n");
            std::fs::write(dir.join(format!("projects/p/{id}.jsonl")), row).unwrap();
        }
        let log = logs.join("agent-a1.jsonl");
        let task = r#"{"type":"user","isSidechain":true,"message":{"content":"Kargoya bak"}}"#;
        let says = r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"Kargo temiz"}],"stop_reason":"end_turn"}}"#;
        std::fs::write(&log, format!("{task}\n")).unwrap();
        let slot = |id: &str| {
            let connection = crate::connection::Connection::Claude;
            let mut chat = Chat::at(connection, dir.clone(), None).unwrap();
            chat.id = Some(id.into());
            Slot::new(chat)
        };
        let ask = |slot: &mut Slot, alias: &str, first: bool| {
            let index = || {
                let mut index = Index::of(vec![]);
                index.at(&dir);
                Ok(index)
            };
            let v = format!(r#"{{"agent":1,"alias":"{alias}","first":{first},"steps":"full"}}"#);
            slot.tell_earlier(index, &parse(v.as_bytes()).unwrap())
        };
        let mut own = slot("s1");
        // The list of the last turn has another one under this number.
        let mut last = Agent::new(1);
        last.call("z9");
        own.progress.lock().unwrap().agents = vec![last];
        let alias = chores::alias("a1");
        assert_eq!(ask(&mut own, &alias, false).unwrap(), r#"{"anew":true}"#);
        let page = ask(&mut own, &alias, true).unwrap();
        assert!(page.contains("Kargoya bak"), "{page}");
        assert!(!page.contains(r#""agent""#), "{page}");
        std::fs::write(&log, format!("{task}\n{says}\n")).unwrap();
        let page = ask(&mut own, &alias, false).unwrap();
        assert!(page.contains("Kargo temiz") && !page.contains("Kargoya bak"));
        let none = r#"{"none":true}"#;
        assert_eq!(ask(&mut own, &chores::alias("b2"), true).unwrap(), none);
        assert_eq!(ask(&mut slot("s2"), &alias, true).unwrap(), none);
        let v = format!(r#"{{"agent":1,"alias":"{alias}","there":false}}"#);
        assert!(!needs_owner(&parse(v.as_bytes()).unwrap()));
        assert!(needs_owner(
            &parse(br#"{"agent":1,"there":false}"#).unwrap()
        ));
        for bad in ["a1", "../agent-a1", ""] {
            assert!(ask(&mut own, bad, true).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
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
