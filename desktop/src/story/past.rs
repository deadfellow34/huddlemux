//! The turns of a closed chat, with the steps that its log tells of. They are read beside
//! the window, one page at a time.
use crate::{
    app::Doc,
    pictures::old,
    turn::{Attempt, past},
};
use huddlemux_core::{
    archive::story::{Entry, Part, story},
    chat::{Chat, Message},
    connection::Connection,
};
use std::{
    fmt, io, mem,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// A page of the log can begin in the middle of a turn. So much is read on to find where
/// that one began.
const WHOLE: u64 = 12 * 1024 * 1024;

/// Messages on their way into the window.
#[derive(Clone, Default)]
pub struct Page(Arc<Mutex<Vec<Doc>>>);
impl Page {
    pub(crate) fn new(docs: Vec<Doc>) -> Self {
        Self(Arc::new(Mutex::new(docs)))
    }
    pub(crate) fn take(&self) -> Vec<Doc> {
        mem::take(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}
impl fmt::Debug for Page {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Page")
    }
}

/// The turns up to `end`, and where those before them end.
pub(crate) fn read(
    path: &Path,
    chat: &Chat,
    end: Option<u64>,
) -> io::Result<(Vec<Doc>, Option<u64>)> {
    let mut page = story(path, chat, end)?;
    let top = page.older.unwrap_or_default();
    while let Some(older) = page.older
        && page.entries.first().is_some_and(|e| !e.user)
        && top - older < WHOLE
    {
        let mut before = story(path, chat, Some(older))?;
        before.entries.append(&mut page.entries);
        page = before
    }
    for entry in &mut page.entries {
        old::unpack(&mut entry.sent)
    }
    Ok((turns(page.entries, chat.connection), page.older))
}
/// The turns that a log, or another computer, tells of.
pub(crate) fn turns(entries: Vec<Entry>, connection: Connection) -> Vec<Doc> {
    let mut docs: Vec<Doc> = Vec::new();
    let mut answer = Vec::new();
    for entry in entries {
        if !entry.user {
            answer.push(entry);
            continue;
        }
        end(&mut docs, mem::take(&mut answer), connection);
        docs.extend(message(entry))
    }
    end(&mut docs, answer, connection);
    docs
}
/// None for an entry that is no message.
pub(crate) fn message(entry: Entry) -> Option<Doc> {
    let Part::Text(text) = entry.part else {
        return None;
    };
    let shots = old::shots(&entry.sent);
    let mut doc = Doc::from_message(Message {
        user: entry.user,
        text,
        at: entry.at,
        pictures: entry.pictures.saturating_sub(shots.len()),
        mark: entry.mark,
    });
    if !shots.is_empty() {
        doc.hold(shots)
    }
    Some(doc)
}
/// Puts what came after the last question behind it: one turn, or only messages when
/// nothing else is known of it.
fn end(docs: &mut Vec<Doc>, answer: Vec<Entry>, connection: Connection) {
    if answer.iter().all(|e| matches!(e.part, Part::Text(_))) {
        return docs.extend(answer.into_iter().filter_map(message));
    }
    let id = past();
    let asked = docs.last_mut().filter(|d| d.user);
    let sent = asked.and_then(|d| {
        d.input = Some(id);
        d.at
    });
    let mut turn = Attempt::queued(id, id, connection, String::new(), sent, None);
    // An instant from before the start of the computer cannot be told, but the way from
    // one to the next can.
    let start = Instant::now();
    turn.start = start;
    let from = sent.or_else(|| answer.iter().find_map(|e| e.at));
    let moment = |at: Option<i64>| {
        let past = at.zip(from).map_or(0, |(at, from)| at.saturating_sub(from));
        start + Duration::from_secs(past.try_into().unwrap_or(0))
    };
    let last = answer.iter().rev().find_map(|e| e.at);
    let mut doc = Doc::new(false, String::new());
    doc.attempt = Some(Box::new(turn));
    for entry in &answer {
        doc.told(&entry.part, moment(entry.at));
        doc.reaches(entry)
    }
    if let Some(turn) = &mut doc.attempt {
        turn.finish(false, false, false);
        (turn.end, turn.ended) = (Some(moment(last)), last)
    }
    let shown = doc.said(false).lines().count() as f32;
    doc.height += 28. + shown * 21.;
    docs.push(doc)
}

#[cfg(test)]
mod tests;
