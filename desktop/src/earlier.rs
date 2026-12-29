//! A chat that went on with another assistant has a log with each of them, and each log only
//! has the messages of its own. The window shows them as one chat: what the logs before it
//! hold comes in by its time, page by page. That is over the first message of this log, or
//! between its messages when the chat came back to an assistant it had before.
use crate::{
    app::{App, Doc, Msg, Popup, Tab, blocking, bottom},
    story::past,
    toast::Toast,
};
use huddlemux_core::{chat::Chat, handoff};
use iced::Task;
use std::ops::Range;

/// What stands before the messages that are here, in the logs of other assistants.
#[derive(Default)]
pub(crate) enum Earlier {
    /// Not known yet, or there is nothing.
    #[default]
    Unknown,
    Next(Next),
    /// Everything is here.
    Done,
    /// It could not be read. It can still be opened as a chat of its own.
    Lost(Next),
}
impl Earlier {
    /// The computer is connected again: what could not be read may be there now.
    pub(crate) fn again(&mut self) {
        *self = match std::mem::take(self) {
            Self::Lost(mut next) | Self::Next(mut next) => {
                next.reading = None;
                next.soon |= !next.begun;
                next.then.again();
                Self::Next(next)
            }
            known => known,
        }
    }
}
#[derive(Default)]
pub(crate) struct Next {
    /// The chat to read, as the notes call it.
    key: String,
    /// Where to read on. Nothing is the end of its log.
    at: Option<String>,
    /// The chats whose messages are here. Old notes may hold a circle.
    seen: Vec<String>,
    /// A page of it was read.
    begun: bool,
    /// That was the first page of its log.
    over: bool,
    /// Its oldest message that is in the list. All others belong over it.
    first: Option<u64>,
    /// What was read and has no place yet, because messages of this log are missing.
    held: Vec<Doc>,
    /// The first message of the list when it was laid aside.
    under: Option<u64>,
    /// The next page is read without being asked for: the list would have a hole.
    soon: bool,
    /// The request that is under way.
    reading: Option<u64>,
    /// What was known before the rest of this log had to be read first.
    then: Box<Earlier>,
}
/// A page of an earlier chat, and where the one before it ends.
#[derive(Clone, Debug)]
pub struct Part {
    docs: past::Page,
    at: Option<String>,
}
impl Part {
    /// Only what was said comes along. Steps, marks and numbers belong to the other
    /// session and would lead to the wrong place in this one.
    pub(crate) fn new(docs: Vec<Doc>, at: Option<String>) -> Self {
        let mut rows = Vec::with_capacity(docs.len());
        for doc in docs {
            doc.into_transcript(&mut rows)
        }
        // What it was told when the chat came back to it stands in the logs of the others.
        let first = quotes(&rows);
        let mut place = 0..;
        rows.retain(|d| place.next().is_some_and(|i| i < first) || !d.quote);
        rows.iter_mut().for_each(|d| d.lent = true);
        Self {
            docs: past::Page::new(rows),
            at,
        }
    }
}
/// A quote that made room for the message itself. The next assistant may still hear of it.
pub(crate) struct Told {
    pub(crate) user: bool,
    pub(crate) text: String,
    /// The message that it went along with.
    pub(crate) with: Option<u64>,
}
/// The quotes a session begins with.
fn quotes(docs: &[Doc]) -> usize {
    docs.iter().take_while(|d| d.quote).count()
}
/// When each of them was said. One without a time goes with the one before it, and the
/// first ones with the next. None if no time is known at all.
fn times(docs: &[Doc]) -> Option<Vec<i64>> {
    let mut now = docs.iter().find_map(|d| d.at)?;
    let time = |d: &Doc| {
        now = now.max(d.at.unwrap_or(now));
        now
    };
    Some(docs.iter().map(time).collect())
}
fn same(a: &Doc, b: &Doc) -> bool {
    a.user && b.user && handoff::own(&a.raw).trim() == handoff::own(&b.raw).trim()
}

/// The assistant did not answer, its quota was used up. Claude Code writes that into its log
/// like an answer.
fn refused(d: &Doc) -> bool {
    const LINE: usize = 300;
    !d.user && d.raw.len() < LINE && huddlemux_core::failure::says_full(&d.raw)
}

/// What became of a page.
#[derive(Default)]
struct Placed {
    /// Something came in between messages, and what is before it is not known.
    amid: bool,
    /// The message at the top of the view, if something came in under it.
    reader: Option<u64>,
}
impl Tab {
    /// There are messages over the first one in the list, whoever has them.
    pub(crate) fn has_older(&self) -> bool {
        self.end.is_some() || matches!(self.earlier, Earlier::Next(_))
    }
    pub(crate) fn reads_older(&self) -> bool {
        let reads = |next: &Next| next.reading.is_some();
        self.loading || matches!(&self.earlier, Earlier::Next(next) if reads(next))
    }
    /// Older messages were read, and stand in the list after the next look at it.
    pub(crate) fn settles_older(&self) -> bool {
        let held = matches!(&self.earlier, Earlier::Next(next) if !next.held.is_empty());
        held && self.end.is_none()
    }
    /// The list does not have everything that was said before this assistant.
    pub(crate) fn lacks_earlier(&self) -> bool {
        matches!(self.earlier, Earlier::Next(_) | Earlier::Lost(_))
    }
    /// Puts what was read to the messages of its time.
    fn places(&mut self, next: &mut Next) -> Placed {
        let quoted = quotes(&self.docs);
        let own = &self.docs[quoted..];
        // What another log says after the last message here is no part of this chat.
        let (top, end) = match next.first {
            Some(key) => (own.iter().position(|d| d.key == key).unwrap_or(0), true),
            None => (own.len(), false),
        };
        let page = std::mem::take(&mut next.held);
        let mut groups: Vec<(usize, Vec<Doc>)> = Vec::new();
        let (here, there) = (times(own), times(&page));
        for (i, doc) in page.into_iter().enumerate() {
            let at = match (&here, &there) {
                (Some(here), Some(there)) => {
                    let later =
                        |k: &usize| here[*k] > there[i] || here[*k] == there[i] && own[*k].user;
                    match (0..top).filter(|k| !own[*k].quote).find(later) {
                        Some(k) => k,
                        None if end => top,
                        None => continue,
                    }
                }
                _ => 0,
            };
            match groups.last_mut().filter(|(k, _)| *k == at) {
                Some((_, docs)) => docs.push(doc),
                None => groups.push((at, vec![doc])),
            }
        }
        let amid = groups.first().is_none_or(|(at, _)| *at > 0);
        if let Some((_, docs)) = groups.first_mut().filter(|_| amid) {
            // The messages themselves stand there already.
            let told = quotes(docs);
            docs.drain(..told);
        } else if self.end.is_some() && !amid {
            next.held = groups.remove(0).1;
            next.under = self.docs.first().map(|d| d.key)
        }
        let mut reader = self.stands_at().map(|i| (i, self.docs[i].key));
        let mut under = false;
        for (at, mut docs) in groups.into_iter().rev() {
            let mut below = quoted + at;
            let told = self.docs[quoted..below].iter().rev();
            let told = told.take_while(|d| d.quote).count();
            if told > 0 {
                below -= told;
                self.unquote(below..below + told);
                reader = reader.map(|(i, key)| match i {
                    _ if i < below => (i, key),
                    _ if i < below + told => (below, self.docs[below].key),
                    _ => (i - told, key),
                })
            }
            let joins = self
                .docs
                .get(below)
                .is_some_and(|d| Some(d.key) != next.first);
            // The message that went on to the next assistant can stand in both logs.
            let asked = docs.iter().rposition(|d| !refused(d));
            if let Some(i) = asked.filter(|&i| joins && same(&docs[i], &self.docs[below])) {
                docs.truncate(i)
            }
            if at > 0 && docs.first().is_some_and(|d| same(d, &self.docs[below - 1])) {
                docs.remove(0);
            }
            let Some(first) = docs.first().map(|d| d.key) else {
                continue;
            };
            if joins && self.docs[below].user {
                self.docs[below].continued = true
            }
            next.first = Some(first);
            under |= reader.is_some_and(|(i, _)| below > i);
            if at > 0 {
                self.put_at(below, docs)
            } else {
                self.unquote(0..quoted);
                self.put_before(docs)
            }
        }
        Placed {
            amid,
            reader: reader.map(|(_, key)| key).filter(|_| under),
        }
    }
    /// The messages themselves come in the place of what was quoted from them.
    fn unquote(&mut self, places: Range<usize>) {
        if places.is_empty() {
            return;
        }
        let with = self.docs.get(places.end).map(|d| d.key);
        for d in self.docs.drain(places.clone()).filter(|d| !d.lent) {
            let (user, text) = (d.user, d.raw);
            self.quoted.push(Told { user, text, with })
        }
        self.moves(|i| i.min(places.start) + i.saturating_sub(places.end));
        self.reflow()
    }
}
impl App {
    /// What comes before the last chat of `seen`, whose messages are all here.
    fn what_was_before(&self, mut seen: Vec<String>, soon: bool) -> Earlier {
        let t = self.current();
        let kept = t.continuation.iter().flat_map(|c| c.keys());
        let here: Vec<String> = kept.chain(self.chat_key(t)).collect();
        loop {
            let prior = seen.last().and_then(|key| self.notes.previous(key));
            let Some(key) = prior.filter(|key| !seen.iter().any(|s| s == key)) else {
                return Earlier::Done;
            };
            let key = key.to_owned();
            // The chat went to and fro in this tab, so its messages came with it.
            if here.contains(&key) {
                seen.push(key);
                continue;
            }
            return Earlier::Next(Next {
                key,
                seen,
                soon,
                ..Next::default()
            });
        }
    }
    /// Takes along what was not loaded yet when another assistant takes the chat over.
    /// `source` is the chat of the tab that is left, with its messages still in it.
    pub(crate) fn hands_earlier_on(&mut self, source: Option<&str>) -> Earlier {
        let far = self.current().ssh.as_ref().map(|s| s.before.clone());
        let t = self.tab();
        let mut known = std::mem::take(&mut t.earlier);
        if let Earlier::Next(next) = &mut known {
            next.reading = None
        }
        match (known, t.end, source) {
            (known, Some(end), Some(source)) => Earlier::Next(Next {
                key: source.to_owned(),
                at: Some(far.unwrap_or_else(|| end.to_string())),
                begun: true,
                first: t.docs.first().map(|d| d.key),
                then: Box::new(known),
                ..Next::default()
            }),
            (Earlier::Unknown, None, Some(source)) => {
                self.what_was_before(vec![source.to_owned()], false)
            }
            (known, ..) => known,
        }
    }
    /// Finds out once whether the open chat went on from another one, shows the end of
    /// that at once, and puts to the messages what was read.
    pub(crate) fn looks_back(&mut self) -> Task<Msg> {
        let held = matches!(self.popup, Some(Popup::Message(_)));
        let t = self.current();
        let lost = t.ssh.as_ref().is_some_and(|s| s.lost);
        // Something still names a message by its place, or the list is about to change.
        if held || lost || t.busy || t.loading || t.transfer.is_some() || t.docs.is_empty() {
            return Task::none();
        }
        if matches!(t.earlier, Earlier::Unknown) && t.continuation.is_none() {
            let key = self.chat_key(t);
            let Some(key) = key.filter(|k| self.notes.previous(k).is_some()) else {
                return Task::none();
            };
            self.tab().earlier = self.what_was_before(vec![key], true)
        }
        let t = self.tab();
        let Earlier::Next(next) = &t.earlier else {
            return Task::none();
        };
        // What waits for older messages of this log is looked at again when they came.
        let waits = t.end.is_some() && next.under == Some(t.docs[0].key);
        let ready = if next.held.is_empty() {
            next.soon || next.over
        } else {
            !waits
        };
        if !ready || next.reading.is_some() {
            return Task::none();
        }
        let Earlier::Next(mut next) = std::mem::take(&mut t.earlier) else {
            unreachable!()
        };
        let mut tasks = Vec::new();
        if next.begun {
            let none = next.held.is_empty();
            let placed = t.places(&mut next);
            next.soon = next.held.is_empty() && (none || placed.amid);
            tasks.push(t.read_pictures());
            match placed.reader {
                Some(key) => {
                    let at = t.docs.iter().position(|d| d.key == key);
                    tasks.extend(at.map(|i| t.stand_at(i)))
                }
                None if t.follow => tasks.push(bottom()),
                None => (),
            }
        }
        let (soon, open) = (next.soon, !next.over || !next.held.is_empty());
        let known = if open {
            Earlier::Next(next)
        } else if matches!(*next.then, Earlier::Unknown) {
            next.seen.push(next.key);
            self.what_was_before(next.seen, soon)
        } else {
            *next.then
        };
        self.tab().earlier = known;
        if matches!(&self.current().earlier, Earlier::Next(next) if next.soon) {
            tasks.push(self.load_earlier())
        }
        let t = self.tab();
        if let Some(find) = t
            .find
            .as_mut()
            .filter(|_| !matches!(&t.earlier, Earlier::Next(n) if n.reading.is_some()))
        {
            find.told()
        }
        Task::batch(tasks)
    }
    /// Reads the next page of the earlier chat.
    pub(crate) fn load_earlier(&mut self) -> Task<Msg> {
        let t = self.current();
        let Earlier::Next(next) = &t.earlier else {
            return Task::none();
        };
        let lost = t.ssh.as_ref().is_some_and(|s| s.lost);
        let more = next.held.is_empty() && !next.over && next.reading.is_none();
        if t.busy || t.loading || lost || !more {
            return Task::none();
        }
        let id = t.id;
        let serial = self.serial + 1;
        let done = move |r| Msg::Earlier(id, serial, r);
        let task = if let Some(s) = &t.ssh {
            self.earlier_there(&s.space, &next.key, next.at.as_deref())
                .map(|read| blocking(read, done))
        } else {
            let row = self.library.rows.iter().find(|r| r.key == next.key);
            row.map(|r| (r.chat.clone(), next.at.clone()))
                .map(|(chat, at)| blocking(move || read(chat, at), done))
        };
        self.serial = serial;
        if let Earlier::Next(next) = &mut self.tab().earlier {
            (next.reading, next.soon) = (Some(serial), false)
        }
        // Its row can be gone from the list. The chat is shown as far as it is known.
        task.unwrap_or_else(|| self.earlier_came(id, serial, Err(String::new())))
    }
    pub(crate) fn earlier_came(
        &mut self,
        id: u64,
        serial: u64,
        r: Result<Part, String>,
    ) -> Task<Msg> {
        let asked = |t: &&mut Tab| {
            t.id == id && matches!(&t.earlier, Earlier::Next(next) if next.reading == Some(serial))
        };
        let Some(t) = self.tabs.iter_mut().find(asked) else {
            return Task::none();
        };
        let Earlier::Next(mut next) = std::mem::take(&mut t.earlier) else {
            unreachable!()
        };
        next.reading = None;
        let mut said = None;
        t.earlier = match r {
            // `looks_back` puts them to the others as soon as the list may change.
            Ok(part) => {
                next.held = part.docs.take();
                (next.begun, next.over, next.at) = (true, part.at.is_none(), part.at);
                Earlier::Next(next)
            }
            Err(why) => {
                if let Some(find) = &mut t.find {
                    find.told()
                }
                // There were only too many questions at once. The button stays for another try.
                if crate::ssh::crowded(&why) {
                    said = Some(why);
                    Earlier::Next(next)
                } else {
                    Earlier::Lost(next)
                }
            }
        };
        match said {
            Some(why) => self.toast(Toast::error(why)),
            None => Task::none(),
        }
    }
}
fn read(chat: Chat, at: Option<String>) -> Result<Part, String> {
    let chat = chat.restore()?;
    let path = chat.source.as_deref().ok_or("Geçmiş dosyası bulunamadı.")?;
    let end = at.and_then(|at| at.parse().ok());
    let (docs, older) = past::read(path, &chat, end).map_err(|e| e.to_string())?;
    Ok(Part::new(docs, older.map(|end| end.to_string())))
}

#[cfg(test)]
mod tests;
