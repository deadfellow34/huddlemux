//! A chat that went on with another assistant is still one chat. Each of its assistants has
//! a log of its own, so what they have used is read log by log and added up here: for the
//! whole chat, and for each assistant. No log counts twice, however often the chat went to
//! and fro.
use super::{Act, Book, LOST, PULSE, join, kept};
use crate::app::{App, Msg, Tab, blocking};
use huddlemux_core::{
    archive::ledger::{Ledger, Turn},
    chat::Chat,
    connection::Connection,
    index::Stats,
};
use iced::Task;
use std::{
    borrow::Cow,
    sync::{Arc, PoisonError},
    time::{Duration, Instant},
};

/// No chat goes through more logs. Old notes may be longer.
const MOST: usize = 12;
/// The list of chats or the connection is not there yet. After some time nobody hurries.
const LATER: Duration = Duration::from_secs(2);
const SLOW: Duration = Duration::from_secs(15);
/// So often a reader is asked that tells nothing, the first times quickly.
const TRIES: u8 = 60;
const QUICK: u8 = 10;

/// One log that the chat has left.
pub(crate) struct Before {
    /// How the notes call it.
    key: String,
    pub(crate) conn: Connection,
    pub(crate) told: Option<Arc<Ledger>>,
    /// All its turns are known, not only the last known sums.
    pub(super) fresh: bool,
    due: Option<Instant>,
    asked: Option<Instant>,
    tries: u8,
}
impl Before {
    fn waits(&self) -> bool {
        self.due.is_some() || self.asked.is_some()
    }
    /// Nobody can tell any more what was used there.
    fn gone(&self) -> bool {
        self.told.is_none() && !self.waits()
    }
}
/// The state from which the list of logs was made.
#[derive(Clone, PartialEq)]
pub(super) struct Stamp {
    own: Option<String>,
    source: Option<String>,
    notes: u64,
    line: Option<u64>,
}
/// How to come by the numbers of a log.
pub(crate) enum Way {
    Read(Box<dyn FnOnce() -> Told + Send>),
    /// Not now.
    Later,
    Never,
}
/// What was read, and whether that was all.
pub(crate) type Told = (Option<Box<Ledger>>, bool);

/// What an assistant has used in the chat, in all of its logs.
#[derive(Clone, Default)]
pub(crate) struct Sum {
    pub(crate) stats: Stats,
    pub(crate) agents: u64,
    pub(crate) seconds: u64,
    /// Not all logs could be found, or one is gone.
    pub(crate) partial: bool,
    /// More is about to be known.
    pub(crate) reads: bool,
}
impl Sum {
    fn take(&mut self, told: &Ledger) {
        join(&mut self.stats, &told.stats);
        self.agents = self.agents.saturating_add(told.agents);
        self.seconds = self.seconds.saturating_add(told.seconds);
        self.partial |= told.partial_coverage;
        self.reads |= !told.whole
    }
    fn add(&mut self, more: &Self) {
        join(&mut self.stats, &more.stats);
        self.agents = self.agents.saturating_add(more.agents);
        self.seconds = self.seconds.saturating_add(more.seconds);
        self.partial |= more.partial;
        self.reads |= more.reads
    }
}
/// One assistant of the chat.
pub(crate) struct Share {
    pub(crate) conn: Connection,
    /// The chat is with it now.
    pub(crate) now: bool,
    /// Its log is gone, and nobody knows what it has used.
    pub(crate) gone: bool,
    pub(crate) sum: Sum,
}
/// A question that made much work, whichever assistant had it.
pub(crate) struct Heavy<'a> {
    pub(crate) conn: Connection,
    pub(crate) turn: &'a Turn,
    pub(crate) words: Option<&'a str>,
}

/// The assistant that a note is about: "ali@10.0.0.1:22/Claude:a1".
fn of(key: &str) -> Option<Connection> {
    let (label, _) = key.rsplit('/').next()?.split_once(':')?;
    Connection::ALL.iter().copied().find(|c| c.label() == label)
}

impl Book {
    /// The ledgers of the chat, that of the present assistant first.
    fn ledgers(&self, now: Connection) -> impl Iterator<Item = (Connection, &Ledger)> {
        let own = self.told.as_deref().map(|told| (now, told));
        let before = self.before.iter();
        own.into_iter()
            .chain(before.filter_map(|b| Some((b.conn, b.told.as_deref()?))))
    }
    /// All turns whose places in the chat are known, in the order of their times.
    pub(super) fn turns(&self) -> Cow<'_, [Turn]> {
        let own = self.told.as_ref().map_or(&[][..], |told| &told.turns);
        let before = self.before.iter().filter(|b| b.fresh);
        let mut before = before.filter_map(|b| b.told.as_ref()).peekable();
        if before.peek().is_none() {
            return own.into();
        }
        let before = before.flat_map(|told| &told.turns);
        let mut all: Vec<Turn> = own.iter().chain(before).copied().collect();
        all.sort_by_key(|turn| turn.at);
        all.into()
    }
    /// How often to look whether an earlier assistant is to be asked about.
    pub(super) fn looks_back(&self) -> Option<Duration> {
        let waits = self.before.iter().filter(|b| b.due.is_some());
        let pulse = waits.map(|b| if b.tries < QUICK { PULSE } else { b.pause() });
        pulse.min()
    }
    /// What was used before the present assistant, at the prices of the API.
    pub(crate) fn earlier_usd(&self) -> f64 {
        let told = self.before.iter().filter_map(|b| b.told.as_ref());
        told.map(|told| told.stats.usd).sum()
    }
}
impl Tab {
    /// What each assistant has used here, in the order in which they came. The present one is
    /// always the last.
    pub(crate) fn spending(&self) -> Vec<Share> {
        let conn = self.chat.connection;
        let mut own = Sum::default();
        match &self.book.told {
            Some(told) => own.take(told),
            None => own.stats = self.state.stats,
        }
        let share = |conn, sum| Share {
            conn,
            now: false,
            gone: false,
            sum,
        };
        let mut all: Vec<Share> = Vec::new();
        for b in self.book.before.iter().rev() {
            let at = all.iter().position(|s| s.conn == b.conn);
            let at = at.unwrap_or_else(|| {
                all.push(share(b.conn, Sum::default()));
                all.len() - 1
            });
            let known = &mut all[at];
            known.gone |= b.gone();
            known.sum.reads |= b.told.is_none() && b.waits();
            if let Some(told) = &b.told {
                known.sum.take(told)
            }
        }
        // It may have been here before.
        if let Some(at) = all.iter().position(|s| s.conn == conn) {
            let earlier = all.remove(at);
            own.add(&earlier.sum);
            // What an earlier log had is missing in it.
            own.partial |= earlier.gone
        }
        let now = Share {
            now: true,
            ..share(conn, own)
        };
        all.push(now);
        for one in &mut all {
            let used = one.sum.stats.tokens.total > 0;
            one.sum.partial |= one.gone && used;
            one.gone &= !used
        }
        all
    }
    /// The same for the whole chat, or for the one that was picked.
    pub(crate) fn spent_by(all: &[Share], picked: Option<Connection>) -> Sum {
        let shares = all
            .iter()
            .filter(|s| picked.is_none_or(|conn| conn == s.conn));
        shares.fold(Sum::default(), |mut sum, share| {
            sum.add(&share.sum);
            sum
        })
    }
    /// The assistant whose numbers are shown alone.
    pub(crate) fn spender(&self) -> Option<Connection> {
        let here = |conn: &Connection| {
            *conn == self.chat.connection || self.book.before.iter().any(|b| b.conn == *conn)
        };
        self.book.picked.filter(here)
    }
    /// The tools of the whole chat, the most used first.
    pub(crate) fn tools_used(&self) -> Vec<(String, u64)> {
        let mut all: Vec<(String, u64)> = Vec::new();
        for (_, told) in self.book.ledgers(self.chat.connection) {
            for (name, count) in &told.tools {
                match all.iter_mut().find(|(known, _)| known == name) {
                    Some((_, sum)) => *sum = sum.saturating_add(*count),
                    None => all.push((name.clone(), *count)),
                }
            }
        }
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all
    }
    /// How many questions the chat had, and those that used the most.
    pub(crate) fn heaviest(&self) -> (usize, Vec<Heavy<'_>>) {
        use huddlemux_core::archive::ledger::{HEAVY, heaviest};
        let mut count = 0;
        let mut all = Vec::new();
        for (conn, told) in self.book.ledgers(self.chat.connection) {
            count += told.skipped_turns.saturating_add(told.turns.len());
            all.extend(heaviest(&told.turns, HEAVY).into_iter().map(|i| {
                let turn = &told.turns[i];
                let words = told.words.iter().find(|(at, _)| *at == turn.at);
                let words = words.map(|(_, words)| words.as_str());
                Heavy { conn, turn, words }
            }))
        }
        all.sort_by_key(|heavy| std::cmp::Reverse(heavy.turn.stats.tokens.total));
        all.truncate(HEAVY);
        (count, all)
    }
    /// So many sub-agents an assistant had here before.
    pub(crate) fn earlier_agents(&self) -> Vec<(Connection, u64)> {
        let mut all: Vec<(Connection, u64)> = Vec::new();
        for b in self.book.before.iter().rev() {
            let n = b.told.as_ref().map_or(0, |told| told.agents);
            match all.iter_mut().find(|(conn, _)| *conn == b.conn) {
                Some((_, sum)) => *sum += n,
                None => all.push((b.conn, n)),
            }
        }
        all
    }
}

impl App {
    /// The logs that a chat has left, the newest first. Each one stands here once.
    fn chain(&self, t: &Tab, own: Option<&str>) -> Vec<String> {
        let change = t.continuation.as_ref();
        let source = change.and_then(|change| change.source.clone());
        let noted = own.and_then(|key| self.notes.previous(key));
        let starts = source.into_iter().chain(noted.map(str::to_owned));
        let mut keys: Vec<String> = Vec::new();
        for start in starts.chain(change.iter().flat_map(|change| change.keys())) {
            let mut next = Some(start);
            while let Some(key) = next.take()
                && own != Some(&*key)
                && !keys.contains(&key)
                && keys.len() < MOST
            {
                next = self.notes.previous(&key).map(str::to_owned);
                keys.push(key)
            }
        }
        keys
    }
    /// What the earlier assistants of a chat have cost. One that was never in view has not read
    /// their logs, and then the list of chats knows it.
    pub(crate) fn earlier_usd(&self, t: &Tab) -> f64 {
        if t.book.chain.is_some() {
            return t.book.earlier_usd();
        }
        let keys = self.chain(t, self.chat_key(t).as_deref());
        let known = keys.iter().filter_map(|key| self.library.spent.get(key));
        known.sum()
    }
    /// The chat has another assistant than it had, or another chat is open.
    fn chain_again(&mut self) {
        let t = self.current();
        let stamp = Stamp {
            own: self.chat_key(t),
            source: t.continuation.as_ref().and_then(|c| c.source.clone()),
            notes: self.notes.revision(),
            line: self.ssh_link().map(|link| link.generation),
        };
        if t.book.chain.as_ref() == Some(&stamp) {
            return;
        }
        let keys = self.chain(t, stamp.own.as_deref());
        let mut old = std::mem::take(&mut self.tab().book.before);
        let mut before = Vec::with_capacity(keys.len());
        for key in keys {
            let Some(conn) = of(&key) else { continue };
            let known = old.iter().position(|b| b.key == key);
            let mut one = match known.map(|at| old.remove(at)) {
                Some(one) => one,
                None => {
                    let known = self.past.get(&key);
                    // The last lines of a log that was left just now are still being written.
                    let wait = if known.is_some() {
                        super::SETTLED
                    } else {
                        Duration::ZERO
                    };
                    Before {
                        key,
                        conn,
                        fresh: known.as_ref().is_some_and(|known| known.fresh),
                        told: known.map(|known| known.told),
                        due: Some(Instant::now() + wait),
                        asked: None,
                        tries: 0,
                    }
                }
            };
            // Another connection may reach what the last one did not.
            if !one.fresh && !one.waits() {
                (one.due, one.tries) = (Some(Instant::now()), 0)
            }
            before.push(one)
        }
        let t = self.tab();
        (t.book.before, t.book.chain) = (before, Some(stamp));
        t.shares()
    }
    /// After every message: reads the logs before this one, one after the other.
    pub(super) fn past_follows(&mut self) -> Task<Msg> {
        self.chain_again();
        let now = Instant::now();
        let t = self.current();
        let busy = |b: &Before| b.asked.is_some_and(|at| at.elapsed() < LOST);
        if t.book.before.iter().any(busy) {
            return Task::none();
        }
        let due = |b: &Before| b.asked.is_some() || b.due.is_some_and(|at| at <= now);
        let Some(i) = t.book.before.iter().position(due) else {
            return Task::none();
        };
        let (id, key) = (t.id, t.book.before[i].key.clone());
        let way = match t.ssh.is_some() {
            true => self.past_there(&key),
            false => self.past_here(&key),
        };
        let one = &mut self.tab().book.before[i];
        (one.asked, one.due) = (None, None);
        match way {
            Way::Read(read) => {
                one.asked = Some(now);
                blocking(read, move |told| Act::Before(id, key.clone(), told).into())
            }
            Way::Later => {
                one.later();
                Task::none()
            }
            Way::Never => Task::none(),
        }
    }
    fn past_here(&self, key: &str) -> Way {
        let rows = self.library.rows.iter().chain(&self.library.silent);
        let row = rows.clone().find(|row| row.key == key).map(|row| &row.chat);
        let change = self.current().continuation.as_ref();
        let chat = row.or_else(|| change.and_then(|change| change.chat(key)));
        let Some(chat) = chat.cloned() else {
            return match self.scanning || rows.count() == 0 {
                true => Way::Later,
                false => Way::Never,
            };
        };
        let ledgers = self.ledgers.clone();
        Way::Read(Box::new(move || {
            let mut ledgers = ledgers.lock().unwrap_or_else(PoisonError::into_inner);
            let told = ledgers.look(&chat, super::PART).map(Box::new);
            let whole = told.as_ref().is_none_or(|told| told.whole);
            (told, whole)
        }))
    }
    pub(super) fn past_told(&mut self, id: u64, key: &str, (told, whole): Told) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(one) = t.book.before.iter_mut().find(|b| b.key == key) else {
            return Task::none();
        };
        one.asked = None;
        if told.is_some() {
            one.tries = 0
        }
        if !whole {
            one.again()
        }
        let Some(told) = told.map(|told| Arc::new(*told)) else {
            return Task::none();
        };
        // A part of it is less than what was known already.
        let known = one.told.as_ref().map_or(0, |old| old.stats.tokens.total);
        if !whole && told.stats.tokens.total < known {
            return Task::none();
        }
        (one.told, one.fresh) = (Some(told.clone()), whole);
        t.shares();
        match whole && self.past.put(key, told) {
            true => blocking(kept::save, Msg::Saved),
            false => Task::none(),
        }
    }
    /// The chat is about to leave this log. Its numbers are at hand until it is read again.
    pub(crate) fn past_begins(&mut self, key: &str) -> Task<Msg> {
        let Some(told) = self.current().book.told.clone() else {
            return Task::none();
        };
        // A part of it is less than what was known before.
        let known = self
            .past
            .get(key)
            .map(|known| known.told.stats.tokens.total);
        if !told.whole && known.is_some_and(|known| known > told.stats.tokens.total) {
            return Task::none();
        }
        match self.past.put(key, Arc::new(*told)) {
            true => blocking(kept::save, Msg::Saved),
            false => Task::none(),
        }
    }
}
impl Before {
    fn pause(&self) -> Duration {
        match self.tries {
            ..QUICK => PULSE,
            QUICK..TRIES => LATER,
            _ => SLOW,
        }
    }
    /// The reader told nothing, or not all. Some time it is given up.
    fn again(&mut self) {
        let wait = self.pause();
        self.tries += 1;
        self.due = (self.tries < TRIES).then(|| Instant::now() + wait)
    }
    /// It could not be asked yet, which does not mean that it knows nothing.
    fn later(&mut self) {
        self.tries = self.tries.saturating_add(1);
        self.due = Some(Instant::now() + self.pause().max(LATER))
    }
}
impl crate::transfer::Continuation {
    /// The chat of this computer that the tab remembers under this key.
    fn chat(&self, key: &str) -> Option<&Chat> {
        let mut all = self.chats();
        all.find(|chat| crate::notes::key(chat).as_deref() == Some(key))
    }
}

#[cfg(feature = "visual-test")]
impl App {
    /// The chat was with Claude before, for the pictures.
    pub(crate) fn sample_past(&mut self) {
        let key = crate::notes::key_of(Connection::Claude, "ornek-once");
        if let Some(own) = self.chat_key(self.current()) {
            self.notes.link(&own, &key)
        }
        let mut told = Ledger {
            tools: vec![("Bash".into(), 212), ("Read".into(), 96)],
            agents: 8,
            seconds: 5_460,
            whole: true,
            ..Ledger::default()
        };
        told.stats.usd = 18.92;
        told.stats.tokens.total = 12_400_000;
        told.stats.tokens.input = 12_100_000;
        told.stats.tokens.read = 11_300_000;
        told.stats.tokens.output = 300_000;
        self.tab().book.before = vec![Before {
            key,
            conn: Connection::Claude,
            told: Some(Arc::new(told)),
            fresh: true,
            due: None,
            asked: None,
            tries: 0,
        }]
    }
}

#[cfg(test)]
mod tests;
