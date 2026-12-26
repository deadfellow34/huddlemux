//! Looks for words in the messages of every chat of this computer, the last
//! used chat first. Workers go through the logs in short rounds, so what was
//! found is shown while they go on.
use super::{End, Go, Item, Level, Move, Sign};
use crate::{
    app::{App, Msg, blocking},
    data::Library,
    find::{Ask, raw::Raw, words::Words},
    prose,
    sidebar::order::folder_name,
    theme::Ink,
};
use huddlemux_core::{
    archive::Archive,
    chat::{Chat, Message},
};
use iced::Task;
use std::{
    cmp::Reverse,
    collections::HashSet,
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub const HEAD: &str = "Mesajlarda";
/// Fewer letters stand in nearly every chat.
const LETTERS: usize = 2;
/// The words may still be typed, so the logs wait this long.
const PAUSE: Duration = Duration::from_millis(250);
/// A round takes no new chat after this time.
const ROUND: Duration = Duration::from_millis(150);
/// More of them would only wait for the disk.
const WORKERS: usize = 4;
/// Nobody reads more rows than this. More letters bring them down.
const MOST: usize = 60;
/// Letters of a message that are kept before and after the words.
const BEFORE: usize = 32;
const AFTER: usize = 160;

/// A line of a message with the words in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub text: String,
    /// Where the words are.
    pub at: Range<usize>,
}
impl Quote {
    fn cut(text: &str, at: Range<usize>, mine: bool) -> Self {
        let before = &text[..at.start];
        let start = before.char_indices().rev().nth(BEFORE);
        let start = start.map(|(i, _)| {
            // A whole word is better than the end of one.
            let blank = before[i..].find(char::is_whitespace);
            i + blank.unwrap_or(0)
        });
        let mut line = String::new();
        if mine {
            line.push_str(&crate::lang::say("Sen: "))
        }
        if start.is_some() {
            line.push('…')
        }
        flat(&before[start.unwrap_or(0)..], &mut line);
        let from = line.len();
        flat(&text[at.clone()], &mut line);
        let to = line.len();
        let after = &text[at.end..];
        let end = after.char_indices().nth(AFTER).map(|(i, _)| i);
        flat(&after[..end.unwrap_or(after.len())], &mut line);
        if end.is_some() {
            line.push('…')
        }
        Self {
            text: line,
            at: from..to,
        }
    }
}
/// Adds a text with every row of blanks as a single one.
fn flat(text: &str, line: &mut String) {
    for c in text.chars() {
        if !c.is_whitespace() {
            line.push(c)
        } else if !line.is_empty() && !line.ends_with([' ', '…']) {
            line.push(' ')
        }
    }
}

/// A chat with the words, and the last message that has them.
#[derive(Clone, Debug)]
struct Hit {
    key: String,
    at: Option<i64>,
    quote: Quote,
}
/// What the workers of one round found.
#[derive(Clone, Debug, Default)]
pub struct Round {
    hits: Vec<Hit>,
    without: Vec<String>,
    /// Where the next round begins. None: every chat was looked through.
    next: Option<usize>,
}
/// What every round needs.
struct Job {
    words: Words,
    library: Arc<Library>,
    /// Rows of the library, the last used chat first.
    order: Vec<usize>,
    /// Chats that are known not to have the words.
    without: HashSet<String>,
    /// Nobody waits for the result any more.
    over: AtomicBool,
}
pub struct Hunt {
    job: Arc<Job>,
    hits: Vec<Hit>,
    without: Vec<String>,
    /// Chats are left to be looked through.
    pub on: bool,
}
impl Drop for Hunt {
    fn drop(&mut self) {
        self.job.over.store(true, Ordering::Relaxed)
    }
}

impl Job {
    fn wanted(&self) -> bool {
        !self.over.load(Ordering::Relaxed)
    }
    fn round(&self, from: usize) -> Round {
        let began = Instant::now();
        let raw = Raw::new(&self.words);
        let next = AtomicUsize::new(from);
        let found = Mutex::new(Vec::new());
        let work = || {
            while self.wanted() && began.elapsed() < ROUND {
                let n = next.fetch_add(1, Ordering::Relaxed);
                let Some(&row) = self.order.get(n) else {
                    break;
                };
                let row = &self.library.rows[row];
                let known = self.without.contains(&row.key);
                let last = (!known).then(|| self.last(&row.chat, &raw)).flatten();
                let hit = last.ok_or_else(|| row.key.clone());
                let hit = hit.map(|(at, quote)| Hit {
                    key: row.key.clone(),
                    at,
                    quote,
                });
                found.lock().expect("a worker failed").push((n, hit))
            }
        };
        thread::scope(|s| {
            for _ in 0..WORKERS {
                s.spawn(work);
            }
        });
        let mut found = found.into_inner().expect("a worker failed");
        found.sort_by_key(|(n, _)| *n);
        let mut round = Round {
            next: Some(next.into_inner()).filter(|n| *n < self.order.len()),
            ..Default::default()
        };
        for (_, hit) in found {
            match hit {
                Ok(hit) => round.hits.push(hit),
                Err(key) => round.without.push(key),
            }
        }
        round
    }
    /// The last message of a chat that has the words.
    fn last(&self, chat: &Chat, raw: &Raw) -> Option<(Option<i64>, Quote)> {
        let path = chat.source.as_deref()?;
        let mut found = None;
        let last = |lines: &[u8]| raw.last(lines);
        let mut each = |m: Message| {
            let at = m.at;
            found = quote(m, &self.words).map(|quote| (at, quote));
            found.is_none()
        };
        // A log that cannot be read has nothing to show.
        Archive::sift(path, chat, &last, &|| self.wanted(), &mut each).ok()?;
        found
    }
}
/// The last place with the words, in the text as it is drawn.
fn quote(message: Message, words: &Words) -> Option<Quote> {
    if message.user && !huddlemux_core::chat::recap(&message.text) {
        // What went along of another chat is found there.
        let own = huddlemux_core::handoff::own(&message.text);
        let at = words.find(own).pop()?;
        return Some(Quote::cut(own, at, true));
    }
    let page = iced::widget::markdown::Content::parse(&crate::paths::kept("", &message.text));
    let spots = prose::read(page.items(), Ink::new(true));
    spots.iter().rev().find_map(|spot| {
        let at = words.find(spot.text()).pop()?;
        Some(Quote::cut(spot.text(), at, false))
    })
}

impl App {
    /// Whether words like these can be looked for in messages.
    pub(super) fn can_hunt(&self, typed: &str) -> bool {
        let long = typed.trim().chars().nth(LETTERS - 1).is_some();
        let kept = || self.library.rows.iter().any(|r| r.chat.source.is_some());
        long && self.current().ssh.is_none() && kept()
    }
    /// Starts to look for what is in the field, unless that is already done.
    pub(super) fn hunt(&mut self) -> Task<Msg> {
        let typed = self.palette.typed.clone();
        if self.palette.level != Level::Chats || !self.can_hunt(&typed) {
            self.palette.hunt = None;
            return Task::none();
        }
        let words = Words::new(&typed);
        let old = self.palette.hunt.take();
        if old.as_ref().is_some_and(|old| old.job.words == words) {
            self.palette.hunt = old;
            return Task::none();
        }
        // Chats without "lim" have no "liman" either.
        let longer = |old: &Hunt| words.text().contains(old.job.words.text());
        let without = old.filter(longer).map(|old| {
            let known = old.job.without.iter().chain(&old.without);
            known.cloned().collect()
        });
        let library = self.library.clone();
        let mut order: Vec<_> = (0..library.rows.len()).collect();
        order.sort_by_key(|&i| Reverse(library.rows[i].last));
        let job = Arc::new(Job {
            words,
            library,
            order,
            without: without.unwrap_or_default(),
            over: AtomicBool::new(false),
        });
        self.palette.hunt = Some(Hunt {
            job: job.clone(),
            hits: Vec::new(),
            without: Vec::new(),
            on: true,
        });
        go_on(job, 0, PAUSE)
    }
    /// Takes what a round has found.
    pub(super) fn hunted(&mut self, job: &Trail, round: Round) -> Task<Msg> {
        let Some(hunt) = &mut self.palette.hunt else {
            return Task::none();
        };
        if !Arc::ptr_eq(&hunt.job, &job.0) {
            return Task::none();
        }
        hunt.hits.extend(round.hits);
        hunt.without.extend(round.without);
        let next = round.next.filter(|_| hunt.hits.len() < MOST);
        hunt.on = next.is_some();
        let job = hunt.job.clone();
        self.refill();
        next.map_or_else(Task::none, |next| go_on(job, next, Duration::ZERO))
    }
    /// The rows of the chats that were found.
    pub(super) fn hits(&self) -> Vec<Item> {
        let Some(hunt) = &self.palette.hunt else {
            return Vec::new();
        };
        let item = |hit: &Hit| {
            let row = self.library.rows.iter().find(|r| r.key == hit.key)?;
            let tab = self.tabs.iter().find(|t| t.matches(&row.chat));
            let end = if self.notes.away(&row.key, row.last) {
                End::Text("Arşivde".into())
            } else {
                End::Chat(tab.map(|t| t.id), hit.at.unwrap_or(row.last))
            };
            let ask = Ask::In(row.key.clone(), self.palette.typed.trim().into());
            Some(Item {
                id: format!("in:{}", row.key),
                head: HEAD,
                note: folder_name(self.home_of(&row.chat.cwd)),
                end,
                quote: Some(hit.quote.clone()),
                ..Item::new(
                    Sign::Mark(row.chat.connection.provider()),
                    tab.map_or(&row.title, |t| &t.title).clone(),
                    Go::Say(Box::new(ask.into())),
                )
            })
        };
        hunt.hits.iter().take(MOST).filter_map(item).collect()
    }
}
/// Shows these messages of these rows of the library, as if a search had
/// found them.
#[cfg(feature = "visual-test")]
pub fn sample(app: &mut App, typed: &str, said: &[(usize, bool, &str)], on: bool) -> Task<Msg> {
    let words = Words::new(typed);
    let rows = &app.library.rows;
    let hit = |&(row, user, text): &(usize, bool, &str)| Hit {
        key: rows[row].key.clone(),
        at: None,
        quote: quote(
            Message {
                user,
                text: text.into(),
                ..Default::default()
            },
            &words,
        )
        .expect("a message with the words"),
    };
    let hits = said.iter().map(hit).collect();
    app.palette.typed = typed.into();
    app.palette.hunt = Some(Hunt {
        job: Arc::new(Job {
            words,
            library: app.library.clone(),
            order: Vec::new(),
            without: HashSet::new(),
            over: AtomicBool::new(false),
        }),
        hits,
        without: Vec::new(),
        on,
    });
    app.refill();
    app.palette_reveal()
}
fn go_on(job: Arc<Job>, from: usize, pause: Duration) -> Task<Msg> {
    let trail = Trail(job.clone());
    blocking(
        move || {
            thread::sleep(pause);
            job.round(from)
        },
        move |round| Move::Hunted(trail.clone(), round).into(),
    )
}
/// Tells to which search a round belongs.
#[derive(Clone)]
pub struct Trail(Arc<Job>);
impl std::fmt::Debug for Trail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Trail").field(&self.0.words).finish()
    }
}

#[cfg(test)]
mod tests;
