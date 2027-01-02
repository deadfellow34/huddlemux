//! What the open chat has used: tokens, their price, tools and time. The core adds it up
//! from the log of the assistant, here or on the computer that the chat runs on. Each answer
//! gets its share, which stands under it; the details show the whole.
use crate::{
    app::{App, Doc, Msg, Page, Tab, blocking},
    panel,
};
use huddlemux_core::{
    archive::ledger::{Ledger, Turn},
    index::Stats,
};
use iced::{Subscription, Task};
use std::{
    sync::PoisonError,
    time::{Duration, Instant},
};
pub(crate) mod kept;
pub(crate) mod past;
#[cfg(test)]
mod tests;

/// Until then the last lines of an answer are on the disk.
const SETTLED: Duration = Duration::from_millis(700);
/// How often the numbers move while an answer is written and somebody can see them.
const LIVE: Duration = Duration::from_secs(5);
/// A long log is read in parts, so that the first numbers come soon.
const PART: Duration = Duration::from_secs(3);
const PULSE: Duration = Duration::from_millis(500);
/// An answer that does not come is not waited for any longer.
const LOST: Duration = Duration::from_secs(60);
/// So far apart the same question can be told by the log and by this window: one that was
/// read from the log, and one that was sent from here.
const NEAR: i64 = 2;
const SENT: i64 = 90;

#[derive(Clone, Debug)]
pub enum Act {
    Pulse,
    Seek(u64, i64),
    /// The log of a chat was read, for the tab with this number.
    Told(u64, String, Option<Box<Ledger>>),
    /// The same for one that the chat has left, by its key.
    Before(u64, String, past::Told),
    /// Shows all that was asked at this time, or puts it away again.
    Words(i64),
    /// Shows the numbers of this assistant alone, or those of all again.
    Pick(huddlemux_core::connection::Connection),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Ledger(act)
    }
}
/// What one answer used.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spent {
    pub stats: Stats,
    pub tools: u64,
}
/// What is known of a chat.
#[derive(Default)]
pub struct Book {
    pub(crate) told: Option<Box<Ledger>>,
    /// The logs of the assistants before this one, the newest first.
    pub(crate) before: Vec<past::Before>,
    chain: Option<past::Stamp>,
    pub(crate) picked: Option<huddlemux_core::connection::Connection>,
    /// The time of the question whose words are in view in the panel.
    pub(crate) unfolded: Option<i64>,
    seek: Option<(i64, usize)>,
    /// The chat that it is about, whether an answer was written, and how many messages
    /// there were when that was looked at last.
    seen: Option<(String, bool, usize)>,
    due: Option<Instant>,
    asked: Option<Instant>,
    waits: bool,
    /// What a chat without a log had used when its answer began.
    base: Option<Stats>,
}

/// Match the question by time, never its index within the loaded page.
/// A tie is safer to leave unresolved than to navigate to a different request.
pub(crate) fn hotspot_doc(docs: &[Doc], at: i64) -> Option<&Doc> {
    let mut best = None;
    let mut distance = u64::MAX;
    for doc in docs.iter().filter(|d| d.asked()) {
        let Some(when) = doc.at else { continue };
        let delta = when.abs_diff(at);
        if delta > NEAR as u64 && !(doc.sent_here() && delta <= SENT as u64) {
            continue;
        }
        if delta < distance {
            best = Some(doc);
            distance = delta;
        } else if delta == distance {
            best = None;
        }
    }
    best
}

impl Book {
    /// Another log is read from now on. What came before it stays.
    fn anew(&mut self) -> Self {
        let mut old = std::mem::take(self);
        self.before = std::mem::take(&mut old.before);
        self.chain = old.chain.take();
        self.picked = old.picked;
        old
    }
}

/// Adds what was used on top.
fn join(sum: &mut Stats, more: &Stats) {
    sum.tokens += more.tokens;
    sum.sub = sum.sub.saturating_add(more.sub);
    sum.count += more.count;
    sum.usd += more.usd;
    sum.unpriced |= more.unpriced
}
/// Find the first closest entry, including when several turns share a timestamp.
/// Clock changes can leave the log out of order.
fn nearest_turn(turns: &[Turn], sorted: bool, at: i64) -> Option<usize> {
    if !sorted {
        return (0..turns.len()).min_by_key(|&i| turns[i].at.abs_diff(at));
    }
    let right = turns.partition_point(|turn| turn.at < at);
    if let Some(left) = right.checked_sub(1) {
        let before = turns[left].at;
        if turns
            .get(right)
            .is_none_or(|later| before.abs_diff(at) <= later.at.abs_diff(at))
        {
            return Some(turns[..right].partition_point(|turn| turn.at < before));
        }
    }
    (right < turns.len()).then_some(right)
}

/// Gives each answer what was used between its question and the next one. It stands at the
/// last message of the answer. The first `kept` messages came from another assistant: what is
/// known of them stays when their turn is not found.
pub(crate) fn share(docs: &mut [Doc], turns: &[Turn], live: bool, kept: usize) {
    let asked: Vec<usize> = (0..docs.len()).filter(|&i| docs[i].asked()).collect();
    let sorted = turns.is_sorted_by_key(|t| t.at);
    let place = |i: usize| {
        let at = docs[i].at?;
        let candidate = nearest_turn(turns, sorted, at)?;
        let limit = if docs[i].sent_here() { SENT } else { NEAR };
        (turns[candidate].at.abs_diff(at) <= limit as u64).then_some(candidate)
    };
    let places: Vec<_> = asked.iter().map(|&i| place(i)).collect();
    let own = docs.iter_mut().skip(kept);
    own.for_each(|doc| doc.spent = None);
    for (n, (&i, from)) in asked.iter().zip(&places).enumerate() {
        let end = asked.get(n + 1).copied().unwrap_or(docs.len());
        // Of the running answer nothing is said before it has ended.
        let (Some(from), false) = (*from, live && end == docs.len()) else {
            continue;
        };
        let next = match places.get(n + 1) {
            // Where the next question stands is not known, so this answer would take more
            // than its own.
            Some(None) => continue,
            Some(Some(next)) => *next,
            None => turns.len(),
        };
        let mut spent = Spent::default();
        for turn in turns.get(from..next).unwrap_or_default() {
            join(&mut spent.stats, &turn.stats);
            spent.tools += turn.tools
        }
        let last = (i + 1..end).rev().find(|&j| !docs[j].user);
        if let Some(last) = last.filter(|_| spent.stats.tokens.total > 0) {
            docs[last].spent = Some(Box::new(spent))
        }
    }
}
impl Tab {
    /// An assistant whose program keeps a log of the chat.
    fn keeps_book(&self) -> bool {
        let agy = self.chat.connection
            == huddlemux_core::connection::Connection::LocalAcp(
                huddlemux_core::connection::Profile::Antigravity,
            );
        (self.chat.connection.subscription() || agy)
            && self
                .chat
                .id
                .as_deref()
                .or(self.chat.remote.as_deref())
                .is_some_and(|id| !id.is_empty())
    }
    fn shares(&mut self) {
        let live = self.live().is_some();
        let kept = self.continuation.as_ref().map_or(0, |c| c.through);
        let turns = self.book.turns();
        if self.book.told.is_some() {
            share(&mut self.docs, &turns, live, kept)
        } else if !turns.is_empty() {
            // The own log is not read yet, or there is none. What its answers used stands
            // already, or nobody knows it, and the earlier logs do not know it either.
            let earlier = kept.min(self.docs.len());
            share(&mut self.docs[..earlier], &turns, false, earlier)
        }
    }
    /// Looks whether something has happened that changes the numbers.
    pub(crate) fn turns_page(&mut self, seen: bool) {
        let live = self.live().is_some();
        if !self.keeps_book() {
            return self.counts(live);
        }
        let id = self.chat.id.clone().unwrap_or_default();
        let now = (id, live, self.docs.len());
        if self.book.seen.as_ref() != Some(&now) {
            let other = self.book.seen.as_ref().is_none_or(|seen| seen.0 != now.0);
            if other {
                self.book.anew();
            }
            self.book.seen = Some(now);
            self.shares();
            let wait = if other { Duration::ZERO } else { SETTLED };
            self.book.due = Some(Instant::now() + wait)
        }
        let rested = self.book.asked.is_none_or(|at| at.elapsed() >= LIVE);
        if live && seen && self.book.due.is_none() && rested {
            self.book.due = Some(Instant::now())
        }
    }
    /// No log tells what an answer used, but its assistant may say so while it writes.
    fn counts(&mut self, live: bool) {
        let now = self.state.stats;
        let base = match live {
            true => Some(self.book.base.unwrap_or(now)),
            false => None,
        };
        let before = self.book.anew();
        (self.book.base, self.book.seek) = (base, before.seek);
        self.book.unfolded = before.unfolded;
        let Some(from) = before.base.filter(|_| !live) else {
            return;
        };
        let stats = Stats {
            tokens: now.tokens.delta(from.tokens),
            sub: 0,
            count: now.count.saturating_sub(from.count),
            usd: (now.usd - from.usd).max(0.),
            unpriced: now.unpriced,
        };
        let answer = self.docs.iter_mut().rfind(|doc| !doc.user);
        if let Some(answer) = answer.filter(|_| stats.tokens.total > 0) {
            let tools = answer.attempt.as_ref().map_or(0, |a| a.steps.len() as u64);
            answer.spent = Some(Box::new(Spent { stats, tools }))
        }
    }
    pub(crate) fn book_asked(&mut self) -> bool {
        let book = &mut self.book;
        let late = book.asked.is_none_or(|at| at.elapsed() >= LOST);
        let due = book.due.is_some_and(|at| at <= Instant::now());
        if !due || book.waits && !late {
            return false;
        }
        (book.due, book.asked, book.waits) = (None, Some(Instant::now()), true);
        true
    }
    /// None when nothing could be read. What was known stays.
    pub(crate) fn book_told(&mut self, told: Option<Box<Ledger>>, whole: bool) {
        self.book.waits = false;
        if !whole {
            self.book.due.get_or_insert(Instant::now() + PULSE);
        }
        if told.is_some() {
            self.book.told = told;
            self.shares()
        }
    }
}
impl App {
    pub(crate) fn ledger_act(&mut self, act: Act) -> Task<Msg> {
        let act = match act {
            Act::Before(id, key, told) => return self.past_told(id, &key, told),
            Act::Words(at) => {
                let open = &mut self.tab().book.unfolded;
                *open = (*open != Some(at)).then_some(at);
                return Task::none();
            }
            Act::Pick(conn) => {
                self.picks_spender(conn);
                return Task::none();
            }
            act => act,
        };
        if let Act::Seek(tab, at) = act
            && self.current().id == tab
        {
            self.tab().book.seek = Some((at, usize::MAX));
        }
        if let Act::Told(id, chat, told) = act
            && let Some(t) = self.tabs.iter_mut().find(|t| t.id == id)
            && t.chat.id.as_deref() == Some(&*chat)
        {
            let whole = told.as_ref().is_none_or(|told| told.whole);
            t.book_told(told, whole)
        }
        Task::none()
    }
    fn picks_spender(&mut self, conn: huddlemux_core::connection::Connection) {
        let book = &mut self.tab().book;
        book.picked = (book.picked != Some(conn)).then_some(conn)
    }
    fn seek_hotspot(&mut self) -> Task<Msg> {
        let t = self.current();
        let Some((at, previous)) = t.book.seek else {
            return Task::none();
        };
        if t.reads_older() || t.settles_older() {
            return Task::none();
        }
        if let Some(doc) = hotspot_doc(&t.docs, at) {
            let go = crate::walk::Act::To(t.id, doc.key);
            self.tab().book.seek = None;
            return self.walk(go);
        }
        let count = t.docs.len();
        if !t.busy
            && t.has_older()
            && count != previous
            && t.docs
                .iter()
                .filter(|d| d.asked())
                .find_map(|d| d.at)
                .is_none_or(|first| first > at)
        {
            self.tab().book.seek = Some((at, count));
            return self.load(false);
        }
        self.tab().book.seek = None;
        self.toast(crate::toast::Toast::error(
            "Bu turun mesajı kesin olarak eşleştirilemedi.",
        ))
    }
    fn book_shown(&self) -> bool {
        self.page == Page::Chat && self.panel_shows(panel::Tab::Details)
    }
    /// After every message: asks for the numbers of the chat in view when they have moved,
    /// and for those of the chats that another device looks at.
    pub(crate) fn ledger_follows(&mut self) -> Task<Msg> {
        let hub = self.remote.live.hub.as_ref();
        let mut watched = hub.map_or(vec![], |hub| hub.watched());
        let own = self.current().id;
        let seen = self.book_shown() || watched.contains(&own);
        watched.retain(|id| *id != own);
        self.tab().turns_page(seen);
        let mut tasks = vec![
            self.seek_hotspot(),
            self.past_follows(),
            match self.current().ssh {
                Some(_) => self.ssh_ledger(),
                None => self.reads_book(self.active),
            },
        ];
        for id in watched {
            let there = |t: &Tab| t.id == id && t.ssh.is_none();
            if let Some(at) = self.tabs.iter().position(there) {
                self.tabs[at].turns_page(true);
                tasks.push(self.reads_book(at))
            }
        }
        Task::batch(tasks)
    }
    fn reads_book(&mut self, at: usize) -> Task<Msg> {
        let t = &mut self.tabs[at];
        if !t.keeps_book() || !t.book_asked() {
            return Task::none();
        }
        let (id, chat, ledgers) = (t.id, t.chat.clone(), self.ledgers.clone());
        let name = chat.id.clone().unwrap_or_default();
        blocking(
            move || {
                let mut ledgers = ledgers.lock().unwrap_or_else(PoisonError::into_inner);
                ledgers.look(&chat, PART).map(Box::new)
            },
            move |told| Act::Told(id, name.clone(), told).into(),
        )
    }
    /// Numbers of a long chat, for the pictures.
    #[cfg(feature = "visual-test")]
    pub(crate) fn sample_ledger(&mut self) {
        let stats = |input, read, output, usd| Stats {
            tokens: huddlemux_core::model::Tokens {
                input: input + read,
                output,
                read,
                write: 0,
                total: input + read + output,
                hour: 0,
            },
            sub: read / 3,
            count: 40,
            usd,
            unpriced: false,
        };
        let t = self.tab();
        t.chat.id.get_or_insert_with(|| "ornek".into());
        let tools = [
            ("Bash", 1648),
            ("Read", 339),
            ("Edit", 76),
            ("ToolSearch", 48),
            ("WebSearch", 35),
            ("Agent", 24),
            ("TaskStop", 2),
        ];
        let name = t.chat.id.clone().unwrap_or_default();
        t.book = Book {
            told: Some(Box::new(Ledger {
                stats: stats(26_000, 306_390_000, 2_380_000, 230.88),
                tools: tools.map(|(name, n)| (name.to_owned(), n)).into(),
                agents: 26,
                seconds: 140_137,
                whole: true,
                ..Default::default()
            })),
            seen: Some((name, false, t.docs.len())),
            ..Book::default()
        };
        if let Some(doc) = t.docs.iter_mut().rfind(|doc| !doc.user) {
            doc.spent = Some(Box::new(Spent {
                stats: stats(2_100, 1_190_000, 8_000, 0.42),
                tools: 14,
            }))
        }
    }
    pub(crate) fn ledger_pulse(&self) -> Option<Subscription<Msg>> {
        let t = self.current();
        let live = t.keeps_book() && t.live().is_some() && self.book_shown();
        let waits = t.book.due.is_some();
        let pulse = (live || waits).then_some(PULSE).or(t.book.looks_back());
        pulse.map(|pulse| iced::time::every(pulse).map(|_| Act::Pulse.into()))
    }
}
