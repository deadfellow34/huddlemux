//! A chat that a terminal of this computer writes to, for a window on another one:
//! what came to its log since the last question. Nothing here writes to it.
use super::{
    Project, STALE,
    story::{Room, Steps, encode},
};
use crate::{
    agents::{self, Agent},
    archive::{
        follow::{Follow, Look, News, State},
        story::{Entry, Part},
    },
    chat::Message,
    index::Index,
    json::Value,
    remote::Reply,
    time,
};
use std::{collections::VecDeque, path::PathBuf};

/// What the hello of a host names that has this operation.
pub const FEATURE: &str = "follow";
/// The log of a chat, and what of it still has to be told.
pub(super) struct Watched {
    log: Follow,
    left: VecDeque<Entry>,
    state: State,
    /// When the last row was logged.
    last: Option<i64>,
}
impl Watched {
    fn new(log: Follow) -> Self {
        Self {
            log,
            left: VecDeque::new(),
            state: State::Done,
            last: None,
        }
    }
    /// One of its sub-agents.
    pub(super) fn member(&self, number: u64) -> Option<&Agent> {
        self.log.member(number)
    }
    /// The folders in which something works that a command of the chat has started.
    pub(super) fn places_apart(&self) -> Vec<PathBuf> {
        self.log.places_apart()
    }
    fn hear(&mut self, news: News) {
        self.left.extend(news.fresh);
        (self.state, self.last) = (news.state, news.last)
    }
    /// The next messages, and what was done between them if the window asks for that. Also
    /// how the turn stands after them.
    fn tell(&mut self, revision: u64, steps: Option<Steps>) -> String {
        if steps.is_none() {
            self.left.retain(|e| said(e).is_some())
        }
        let (mut messages, mut rows) = (Vec::new(), Vec::new());
        let (mut room, mut at) = (Room::of(steps), None);
        while let Some(entry) = self.left.front() {
            let row = steps.map(|_| encode(entry, steps));
            let size = row.as_deref().or(said(entry)).map_or(0, str::len);
            if !room.takes(size) {
                break;
            }
            at = entry.at;
            let entry = self.left.pop_front();
            match row {
                Some(row) => rows.push(row),
                None => messages.extend(entry.and_then(message)),
            }
        }
        let (state, last) = match self.left.front() {
            None => (self.state, self.last),
            // A question ends the turn before it. A message without a mark came into it.
            Some(next) if next.user && next.mark.is_some() => (State::Done, at),
            Some(_) => (State::Runs, at),
        };
        let more = !self.left.is_empty();
        let reply = Reply {
            messages,
            revision,
            active: state == State::Runs,
            ..Default::default()
        };
        let state = match state {
            State::Runs => "runs",
            State::Done => "done",
            State::Stopped => "stopped",
            State::Lost => "lost",
        };
        // The clocks of two computers differ.
        let last = last.map_or("null".into(), |at| at.to_string());
        let (now, reply) = (time::now(), reply.encode());
        let rows = steps.map(|_| format!(r#""entries":[{}],"#, rows.join(",")));
        let rows = rows.unwrap_or_default();
        format!(
            r#"{rows}"reply":{reply},"state":"{state}","last":{last},"now":{now},"more":{more}"#
        )
    }
}

/// The words of a message.
fn said(entry: &Entry) -> Option<&str> {
    match &entry.part {
        Part::Text(text) => Some(text),
        _ => None,
    }
}
fn message(entry: Entry) -> Option<Message> {
    let Part::Text(text) = entry.part else {
        return None;
    };
    Some(Message {
        user: entry.user,
        text,
        at: entry.at,
        pictures: entry.pictures,
        mark: entry.mark,
    })
}

impl Project {
    /// The log of a chat. One that began here may not be in the list yet.
    fn log(&self, key: u64) -> Option<PathBuf> {
        let slot = self.slots.get(&key)?;
        if let Some(source) = slot
            .record
            .and_then(|record| self.board.snapshot(record))
            .and_then(|chat| chat.source)
            .and_then(|p| crate::storage::ready(&p).ok())
            .filter(|p| p.is_file())
        {
            return Some(source);
        }
        let source = slot.chat.source.as_ref();
        let source = source.and_then(|p| crate::storage::ready(p).ok());
        if let Some(source) = source.filter(|p| p.is_file()) {
            return Some(source);
        }
        let chat = &slot.chat;
        if chat.connection
            == crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity)
            && let Some(remote) = chat.remote.as_deref()
            && let Some(path) = crate::chat::antigravity_transcript(remote)
        {
            return Some(path);
        }
        let id = chat.id.as_deref()?;
        let index = Index::new().ok()?;
        index.transcript(chat.connection.provider(), id, &chat.cwd)
    }
    /// Follows it from now on, and gives the place where its finished turns end.
    pub(super) fn begin_to_follow(&mut self, key: u64) -> Option<String> {
        let log = self.log(key)?;
        let slot = self.slots.get_mut(&key).filter(|s| !s.active())?;
        slot.follow = Follow::open(&log, &slot.chat).ok().map(Watched::new);
        Some(format!("{}.0", slot.follow.as_ref()?.log.at()))
    }
    /// Finds the page of a chat that began here, or whose run was joined: it was not in the
    /// list, or stands there under another key.
    #[cfg(unix)]
    fn lists(&mut self, key: u64) -> Result<(), String> {
        let slot = self.slots.get(&key).ok_or(STALE)?;
        if slot.record.is_some() {
            return Ok(());
        }
        let chat = slot.chat.clone();
        self.sessions("")?;
        let mut same = self.slots.values().filter(|s| s.matches(&chat));
        let record = same.find_map(|s| s.record);
        if let Some(slot) = self.slots.get_mut(&key) {
            slot.record = record
        }
        Ok(())
    }
    /// What is new. With "behind" only what comes after a turn of Ortak itself.
    pub(super) fn follow(&mut self, key: u64, v: &Value<'_>) -> Result<String, String> {
        let behind = v["behind"].yes();
        let needs_log = behind || self.slots.get(&key).is_some_and(|s| s.follow.is_none());
        let resolved = needs_log.then(|| self.log(key)).flatten();
        let slot = self.slots.get_mut(&key).ok_or(STALE)?;
        // Its own answer is not the last one there any more. What came since stands in the log
        // already, before the place where a look from now on would begin. Helpers may still work
        // for it, which keeps the slot active.
        #[cfg(unix)]
        if needs_log && super::persistent::went_on(slot) {
            self.lists(key)?;
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.detached = None
            }
            return Ok(r#"{"anew":true}"#.into());
        }
        if slot.active() {
            // The end of that turn is not in the log yet.
            return Ok(if behind { r#"{"pending":true}"# } else { "{}" }.into());
        }
        // What the assistant itself still does and says is told by "poll". The log would tell
        // the same a second time.
        if let Some(word) = slot.beside().word().filter(|_| slot.hears()) {
            let pending = if behind { r#""pending":true,"# } else { "" };
            return Ok(format!(r#"{{{pending}"beside":"{word}"}}"#));
        }
        if behind {
            if let Some(log) = resolved {
                slot.follow = Follow::behind(&log, &slot.chat).ok().map(Watched::new);
            } else {
                slot.follow = None;
                return Ok(r#"{"pending":true}"#.into());
            }
        } else if slot.follow.is_none() {
            if let Some(log) = resolved {
                slot.follow = Follow::open(&log, &slot.chat).ok().map(Watched::new);
            } else {
                return Ok(r#"{"pending":true}"#.into());
            }
        }
        let (revision, steps) = (slot.revision, Steps::asked(v));
        let Some(watched) = slot.follow.as_mut() else {
            return Ok(r#"{"pending":true}"#.into());
        };
        let mut told = Vec::new();
        // The log may be moved just now. The next look will tell.
        match watched.log.read().unwrap_or(Look::Same) {
            Look::Same if watched.left.is_empty() => {}
            Look::Same => told.push(watched.tell(revision, steps)),
            Look::Anew => return Ok(r#"{"anew":true}"#.into()),
            Look::News(news) => {
                watched.hear(news);
                told.push(watched.tell(revision, steps))
            }
        }
        // They belong to the last turn, which may still have to be told.
        if watched.left.is_empty()
            && let Some(rows) = watched.log.crew()
        {
            told.push(format!(r#""agents":[{}]"#, agents::encode(&rows)))
        }
        Ok(format!("{{{}}}", told.join(",")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{chat::Chat, connection::Connection};

    #[test]
    fn a_page_that_ends_before_a_message_does_not_end_the_turn_it_came_into() {
        let folder = std::env::temp_dir();
        let chat = Chat::at(Connection::Claude, folder.clone(), None).unwrap();
        let asks = r#"{"type":"user","uuid":"u-1","message":{"content":"Uzun iş"}}"#;
        let says = r#"{"type":"assistant","message":{"stop_reason":"tool_use","content":[{"type":"text","text":"Bakıyorum: @"}]}}"#;
        let along = r#"{"type":"attachment","uuid":"u-2","attachment":{"type":"queued_command","prompt":"Bir de bunu","commandMode":"prompt","origin":{"kind":"human"}}}"#;
        for (n, (next, state)) in [(along, "runs"), (asks, "done")].into_iter().enumerate() {
            let path = folder.join(format!("ortak-page-{}-{n}.jsonl", std::process::id()));
            // The first page takes a hundred messages.
            let mut rows = vec![asks.to_owned()];
            rows.extend((1..100).map(|n| says.replace('@', &n.to_string())));
            std::fs::write(&path, rows.join("\n") + "\n").unwrap();
            let mut watched = Watched::new(Follow::open(&path, &chat).unwrap());
            rows.extend([next.to_owned(), says.to_owned()]);
            std::fs::write(&path, rows.join("\n") + "\n").unwrap();
            let Look::News(news) = watched.log.read().unwrap() else {
                panic!("{state}: news")
            };
            watched.hear(news);
            assert_eq!(watched.left.len(), 102, "{state}");
            let told = watched.tell(0, None);
            let _ = std::fs::remove_file(&path);
            assert!(told.contains(&format!(r#""state":"{state}""#)), "{told}");
            assert!(told.contains(r#""more":true"#));
        }
    }

    #[test]
    fn antigravity_follow_streams_new_turns_written_from_another_pc() {
        let folder = std::env::temp_dir();
        let path = folder.join(format!("huddlemux-agy-follow-{}.jsonl", std::process::id()));
        let mut chat = Chat::at(
            Connection::LocalAcp(crate::connection::Profile::Antigravity),
            folder.clone(),
            None,
        )
        .unwrap();
        chat.source = Some(path.clone());
        let first = concat!(
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"content\":\"<USER_REQUEST>\\nSelam\\n</USER_REQUEST>\"}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"content\":\"Merhaba!\"}\n"
        );
        std::fs::write(&path, first).unwrap();
        let mut watched = Watched::new(Follow::open(&path, &chat).unwrap());
        assert_eq!(watched.log.read().unwrap(), Look::Same);

        // Another PC sends a new turn while tool call runs (omit old timestamp so mtime = now).
        let running = format!(
            "{first}{}",
            concat!(
                "{\"step_index\":2,\"type\":\"USER_INPUT\",\"content\":\"<USER_REQUEST>\\nKontrol et\\n</USER_REQUEST>\"}\n",
                "{\"step_index\":3,\"type\":\"PLANNER_RESPONSE\",\"tool_calls\":[{\"name\":\"read_file\",\"args\":{\"Path\":\"\\\"/tmp/a.rs\\\"\"}}]}\n"
            )
        );
        std::fs::write(&path, &running).unwrap();
        let end_run = crate::archive::follow::End::of(
            &path,
            crate::model::Provider::Acp(crate::connection::Profile::Antigravity),
            None,
        )
        .unwrap();
        assert!(end_run.runs);
        let Look::News(news) = watched.log.read().unwrap() else {
            panic!("expected running news");
        };
        assert_eq!(news.state, State::Runs);
        watched.hear(news);
        let told = watched.tell(0, None);
        assert!(
            told.contains("Kontrol et") && told.contains(r#""state":"runs""#),
            "{told}"
        );

        // The other PC's turn finishes.
        let done = format!(
            "{running}{}",
            "{\"step_index\":4,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-25T10:01:10Z\",\"content\":\"Tamamdır!\"}\n"
        );
        std::fs::write(&path, &done).unwrap();
        let end_done = crate::archive::follow::End::of(
            &path,
            crate::model::Provider::Acp(crate::connection::Profile::Antigravity),
            None,
        )
        .unwrap();
        assert!(!end_done.runs && end_done.answered.is_some());
        let Look::News(news) = watched.log.read().unwrap() else {
            panic!("expected done news");
        };
        assert_eq!(news.state, State::Done);
        watched.hear(news);
        let told = watched.tell(0, None);
        let _ = std::fs::remove_file(&path);
        assert!(
            told.contains("Tamamdır!") && told.contains(r#""state":"done""#),
            "{told}"
        );
    }
}
