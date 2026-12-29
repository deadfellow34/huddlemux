//! Looks for words in the messages of every chat of the open folders, the last used one first
//! and those in the archive as well. Workers of its own go through the logs and the window
//! collects what they have found, so a stop or a permission never waits for a search.
use super::{BAD, DENIED, Root, chats::Look};
use crate::{
    archive::Archive,
    chat::{self, Chat, Message},
    handoff,
    json::{Value, quote},
    remote::random_code,
    seek::{Raw, Words},
};
use std::{
    collections::HashSet,
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// The name of the request, and what a host says about itself that knows it.
pub const FEATURE: &str = "hunt-v1";
/// So long are the words that can be looked for.
pub const LETTERS: std::ops::RangeInclusive<usize> = 2..=80;
/// Chats that are told at most. Whoever finds more has to say more.
pub const MOST: usize = 300;
/// So many go into one answer.
const PART: usize = 60;
/// More of them would only wait for the disk of a computer that has other work.
const WORKERS: usize = 3;
/// Letters of a message that go along before and after the words. The window cuts one less
/// and sees by that whether the text goes on.
const BEFORE: usize = 33;
const AFTER: usize = 161;

/// How long is looked, so that no search goes on by itself.
#[derive(Clone, Copy)]
struct Limits {
    /// For one chat, for all of them, and after nobody has asked for more.
    chat: Duration,
    all: Duration,
    idle: Duration,
}
const LIMITS: Limits = Limits {
    chat: Duration::from_secs(5),
    all: Duration::from_secs(180),
    idle: Duration::from_secs(15),
};

/// A chat that is looked through, with what the window needs to open it.
pub(super) struct Row {
    pub chat: Chat,
    /// The open folder, by its id.
    pub project: String,
    pub dir: String,
    pub title: String,
    pub last: i64,
}
struct Job {
    words: Words,
    /// The last used chat first.
    rows: Vec<Row>,
    limits: Limits,
    next: AtomicUsize,
    done: AtomicUsize,
    failed: AtomicUsize,
    found: AtomicUsize,
    /// Nobody waits for the result any more.
    over: AtomicBool,
    began: Instant,
    asked: Mutex<Instant>,
}
impl Job {
    fn wanted(&self) -> bool {
        let idle = || self.asked.lock().map_or(Duration::MAX, |at| at.elapsed());
        !self.over.load(Ordering::Relaxed)
            && self.began.elapsed() < self.limits.all
            && idle() < self.limits.idle
    }
    fn work(&self, tell: &mpsc::Sender<String>) {
        let raw = Raw::new(&self.words);
        while self.wanted() && self.found.load(Ordering::Relaxed) < MOST {
            let n = self.next.fetch_add(1, Ordering::Relaxed);
            let Some(row) = self.rows.get(n) else {
                return;
            };
            match self.last(&row.chat, &raw) {
                Ok(Some((at, user, text))) => {
                    self.found.fetch_add(1, Ordering::Relaxed);
                    if tell.send(encode(row, n, at, user, &text)).is_err() {
                        return;
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    self.failed.fetch_add(1, Ordering::Relaxed);
                }
            }
            self.done.fetch_add(1, Ordering::Relaxed);
        }
    }
    /// The last message of a chat that has the words, by the one who wrote it.
    fn last(&self, chat: &Chat, raw: &Raw) -> std::io::Result<Option<(Option<i64>, bool, String)>> {
        let Some(path) = chat.source.as_deref() else {
            return Ok(None);
        };
        let began = Instant::now();
        let late = || began.elapsed() >= self.limits.chat;
        let mut found = None;
        let mut each = |m: Message| {
            let at = m.at;
            found = excerpt(&m, &self.words).map(|(user, text)| (at, user, text));
            found.is_none()
        };
        let wanted = || self.wanted() && !late();
        Archive::sift(path, chat, &|lines| raw.last(lines), &wanted, &mut each)?;
        if found.is_none() && late() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(found)
    }
}
fn encode(row: &Row, n: usize, at: Option<i64>, user: bool, text: &str) -> String {
    format!(
        r#"{{"n":{n},"project":{},"dir":{},"provider":{},"session":{},"title":{},"last":{},"at":{},"user":{user},"text":{}}}"#,
        quote(&row.project),
        quote(&row.dir),
        quote(row.chat.connection.provider().bin()),
        quote(row.chat.id.as_deref().unwrap_or_default()),
        quote(&row.title),
        row.last,
        at.unwrap_or(row.last),
        quote(text)
    )
}
/// The last place of a message with the words, and whether the user has said it.
fn excerpt(m: &Message, words: &Words) -> Option<(bool, String)> {
    let part = |text: &str| Some(around(text, words.find(text).pop()?));
    if m.user && !chat::recap(&m.text) {
        // What went along of another chat is found there.
        let own = handoff::own(&m.text);
        // After a change of the assistant the messages before stand in front, as quotes.
        let (told, own) = handoff::unpack(own).unwrap_or((Vec::new(), own));
        let told = told.iter().rev().map(|(user, text)| (*user, text.as_str()));
        return std::iter::once((true, own))
            .chain(told)
            .find_map(|(user, text)| Some((user, part(text)?)));
    }
    // The marks of Markdown are not drawn, unless the words have one themselves.
    [&['*', '`', '~'][..], &[], &['*', '`', '~', '_']]
        .iter()
        .find_map(|marks| part(&m.text.replace(*marks, "")))
        .map(|text| (false, text))
}
fn around(text: &str, at: Range<usize>) -> String {
    let start = text[..at.start].char_indices().rev().nth(BEFORE - 1);
    let end = text[at.end..].char_indices().nth(AFTER);
    let start = start.map_or(0, |(i, _)| i);
    text[start..end.map_or(text.len(), |(i, _)| at.end + i)].to_owned()
}

struct Run {
    key: String,
    /// The open folders that the chats are from.
    homes: HashSet<String>,
    job: Arc<Job>,
    told: mpsc::Receiver<String>,
}
impl Drop for Run {
    fn drop(&mut self) {
        self.job.over.store(true, Ordering::Relaxed)
    }
}
/// The search of a connection. A new one ends the one before, and so does the end of the
/// connection.
#[derive(Default)]
pub(super) struct Search(Option<Run>);
impl Search {
    /// Begins with `query`, gives what was found since the last question with `hunt`, and ends
    /// with `stop`.
    pub fn answer(
        &mut self,
        v: &Value<'_>,
        look: &mut Look,
        roots: impl FnOnce() -> Result<Vec<Root>, String>,
    ) -> Result<String, String> {
        if !v["hunt"].exists() {
            let query = v["query"].text().trim();
            let words = Words::new(query);
            let plain = !query.chars().any(char::is_control);
            if !plain || !LETTERS.contains(&query.chars().count()) || words.none() {
                return Err(BAD.into());
            }
            self.0 = None;
            let rows = look.rows(roots()?)?;
            return self.begin(words, rows, LIMITS);
        }
        let own = |run: &&mut Run| run.key == v["hunt"].text();
        let run = self.0.as_mut().filter(own).ok_or(BAD)?;
        if v["stop"].yes() {
            self.0 = None;
            return Ok("{}".into());
        }
        // Somebody can close a folder for SSH while it is looked through.
        let open = roots()?;
        let shut = |id: &String| !open.iter().any(|root| root.id == *id && root.valid());
        if run.homes.iter().any(shut) {
            self.0 = None;
            return Err(DENIED.into());
        }
        Ok(run.more())
    }
    fn begin(&mut self, words: Words, rows: Vec<Row>, limits: Limits) -> Result<String, String> {
        let key = random_code()?;
        let began = format!(r#"{{"hunt":{},"total":{}}}"#, quote(&key), rows.len());
        let job = Arc::new(Job {
            words,
            rows,
            limits,
            next: AtomicUsize::new(0),
            done: AtomicUsize::new(0),
            failed: AtomicUsize::new(0),
            found: AtomicUsize::new(0),
            over: AtomicBool::new(false),
            began: Instant::now(),
            asked: Mutex::new(Instant::now()),
        });
        let (tell, told) = mpsc::channel();
        let run = Run {
            key,
            homes: job.rows.iter().map(|row| row.project.clone()).collect(),
            job: job.clone(),
            told,
        };
        for _ in 0..WORKERS {
            let (job, tell) = (job.clone(), tell.clone());
            let name = thread::Builder::new().name("search".into());
            let work = move || job.work(&tell);
            name.spawn(work).map_err(|e| e.to_string())?;
        }
        self.0 = Some(run);
        Ok(began)
    }
}
impl Run {
    fn more(&self) -> String {
        if let Ok(mut asked) = self.job.asked.lock() {
            *asked = Instant::now()
        }
        let mut hits = Vec::new();
        let mut more = true;
        while hits.len() < PART && more {
            match self.told.try_recv() {
                Ok(hit) => hits.push(hit),
                Err(mpsc::TryRecvError::Empty) => break,
                // Every worker has gone.
                Err(mpsc::TryRecvError::Disconnected) => more = false,
            }
        }
        let count = |n: &AtomicUsize| n.load(Ordering::Relaxed);
        format!(
            r#"{{"hits":[{}],"done":{},"failed":{},"more":{more}}}"#,
            hits.join(","),
            count(&self.job.done),
            count(&self.job.failed)
        )
    }
}

#[cfg(test)]
mod tests;
