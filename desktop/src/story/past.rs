//! The turns of a closed chat, with the steps that its log tells of. They are read beside
//! the window, one page at a time.
use crate::{
    app::{Doc, Tab},
    pictures::old,
    turn::{Attempt, past},
};
use huddlemux_core::{
    archive::story::{Entry, Part, story},
    chat::{Chat, Message},
    connection::Connection,
    handoff,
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
        if let Some(doc) = recorded(entry, |m| restored(&mut docs, m)) {
            docs.push(doc)
        }
    }
    end(&mut docs, answer, connection);
    docs
}
/// Message-only pages from an older SSH host or its cache.
pub(crate) fn messages(rows: Vec<Message>) -> Vec<Doc> {
    let mut docs = Vec::with_capacity(rows.len());
    for row in rows {
        let doc = restored(&mut docs, row);
        docs.push(doc)
    }
    docs
}
/// A chat that went on from another assistant, or came back from one, has what was said there
/// before the words of the user. That stands over the message as quotes. A retry can carry the
/// same ones again, and they are not shown twice.
fn restored(docs: &mut Vec<Doc>, mut row: Message) -> Doc {
    if row.user
        && let Some((quotes, words)) = handoff::unpack(&row.text)
    {
        row.text = words.to_owned();
        let mut doc = Doc::from_message(row);
        if !same_context(docs, &quotes) {
            quote(docs, quotes);
            doc.continued = true
        }
        return doc;
    }
    Doc::from_message(row)
}
/// A message of a log that is followed while it grows, below these docs. What it carries over
/// from another assistant comes before it, unless that stands there already.
pub(crate) fn asked(docs: &[Doc], entry: Entry) -> Option<(Vec<Doc>, Doc)> {
    let mut quotes = Vec::new();
    let mut doc = recorded(entry, |m| restored(&mut quotes, m))?;
    let told: Vec<_> = quotes.iter().map(|d| (d.user, d.raw.clone())).collect();
    if doc.continued && same_context(docs, &told) {
        quotes.clear();
        doc.continued = false
    }
    Some((quotes, doc))
}
/// The last message that carried something had the same quotes.
fn same_context(docs: &[Doc], quotes: &[(bool, String)]) -> bool {
    let quotes = quotes.iter().map(|(user, text)| (*user, text.as_str()));
    let last = docs.iter().rposition(|d| d.continued);
    last.is_some_and(|i| {
        let told = docs[..i].iter().rev().take_while(|d| d.quote);
        told.map(|d| (d.user, d.raw.as_str())).eq(quotes.rev())
    })
}
/// A retry may start a later page. Keep its real message, never a second
/// synthetic copy of the same history when the earlier page is prepended.
pub(crate) fn reconcile(before: &[Doc], later: &mut Vec<Doc>) {
    let told = later.iter().take_while(|d| d.quote);
    let told: Vec<_> = told.map(|d| (d.user, d.raw.clone())).collect();
    let n = told.len();
    if n > 0 && later.get(n).is_some_and(|d| d.continued) && same_context(before, &told) {
        later.drain(..n);
        later[0].continued = false;
    }
}
fn quote(docs: &mut Vec<Doc>, quotes: Vec<(bool, String)>) {
    let quotes = quotes.into_iter();
    docs.extend(quotes.map(|(user, text)| Doc::quote(user, text)))
}
impl Tab {
    /// ACP may replay one question in several chunks. Wait for a complete
    /// handoff, then let further chunks join the question as usual.
    pub(crate) fn replay(&mut self, user: bool, text: &str) {
        self.delta(text, user);
        if user
            && let Some(doc) = self.docs.last().filter(|d| !d.continued)
            && let Some((quotes, words)) = handoff::unpack(&doc.raw)
        {
            let mut question = Doc::new(true, words.to_owned());
            self.docs.pop();
            if !same_context(&self.docs, &quotes) {
                quote(&mut self.docs, quotes);
                question.continued = true
            }
            self.docs.push(question);
            self.reflow()
        }
    }
}
/// None for an entry that is no message.
pub(crate) fn message(entry: Entry) -> Option<Doc> {
    recorded(entry, Doc::from_message)
}
fn recorded(entry: Entry, make: impl FnOnce(Message) -> Doc) -> Option<Doc> {
    let Part::Text(text) = entry.part else {
        return None;
    };
    let shots = old::shots(&entry.sent);
    let mut doc = make(Message {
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
    // Each trimmed part has one more line than newlines. A blank line
    // separates consecutive parts just as in Doc::said.
    let shown = doc
        .spoken(false)
        .map(|text| memchr::memchr_iter(b'\n', text.as_bytes()).count() + 2)
        .sum::<usize>()
        .saturating_sub(1) as f32;
    doc.height += 28. + shown * 21.;
    docs.push(doc)
}

#[cfg(test)]
mod tests;
