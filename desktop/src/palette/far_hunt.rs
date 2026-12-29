//! Looks for words in the messages of every chat of the connected computer. That computer
//! goes through its logs itself. What it has found is asked for again and again, and in
//! between the connection is free for everything else.
use super::{End, Go, Item, Level, Move, Sign, hunt::HEAD};
use crate::{
    app::{App, Msg, blocking},
    find::words::Words,
    palette::hunt::Quote,
    remote::Channel,
    ssh::{Found, Pipe, crowded},
};
use huddlemux_core::{model::safe_id, remote::bridge::search};
use iced::Task;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// The words may still be typed, so the other computer waits this long.
const PAUSE: Duration = Duration::from_millis(350);
/// Between two questions for what was found.
const AGAIN: Duration = Duration::from_millis(250);
/// Chats that are revealed at a time.
const MOST: usize = 60;
const BROKEN: &str = "Uzak bilgisayarın yanıtı okunamadı.";

struct Job {
    words: Words,
    /// As it was typed.
    query: String,
    pipe: Weak<Pipe>,
    /// Nobody waits for the result any more.
    over: AtomicBool,
}
#[derive(Clone, Debug)]
struct Hit {
    found: Found,
    quote: Quote,
}
/// One answer of the other computer.
#[derive(Clone, Debug, Default)]
pub struct Round {
    /// The name of the search over there.
    key: String,
    total: Option<usize>,
    hits: Vec<Hit>,
    done: usize,
    failed: usize,
    more: bool,
}
pub(super) struct FarHunt {
    job: Arc<Job>,
    hits: Vec<Hit>,
    total: usize,
    done: usize,
    /// Logs that could not be read, and answers that made no sense.
    failed: usize,
    strange: usize,
    /// Chats are left to be looked through.
    pub on: bool,
    limit: usize,
    /// It broke off.
    broken: bool,
}
impl Drop for FarHunt {
    fn drop(&mut self) {
        self.job.over.store(true, Ordering::Relaxed)
    }
}
/// Tells to which search a round belongs.
#[derive(Clone)]
pub struct Trail(Arc<Job>);
impl std::fmt::Debug for Trail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Trail").field(&self.0.words).finish()
    }
}

fn count(v: &Value) -> usize {
    v.as_u64().unwrap_or(0).min(1_000_000) as usize
}
impl Job {
    fn begin(v: &Value) -> Result<Round, String> {
        let key = v["hunt"].as_str().filter(|key| safe_id(key));
        Ok(Round {
            key: key.ok_or(BROKEN)?.to_owned(),
            total: Some(count(&v["total"])),
            more: true,
            ..Default::default()
        })
    }
    fn read(&self, key: String, v: &Value) -> Result<(Round, usize), String> {
        let told = v["hits"].as_array().ok_or(BROKEN)?;
        let hit = |v: &Value| {
            let found = Found::read(v)?;
            let at = self.words.find(&found.text).pop()?;
            let quote = Quote::cut(&found.text, at, found.user);
            Some(Hit { found, quote })
        };
        let hits: Vec<_> = told.iter().take(search::MOST).filter_map(hit).collect();
        let strange = told.len() - hits.len();
        let round = Round {
            key,
            hits,
            done: count(&v["done"]),
            failed: count(&v["failed"]),
            more: v["more"] == true,
            ..Default::default()
        };
        Ok((round, strange))
    }
    /// The first question without a key begins the search over there.
    fn round(&self, key: Option<String>, pause: Duration) -> Result<(Round, usize), String> {
        thread::sleep(pause);
        let over = self.over.load(Ordering::Relaxed);
        let ask = match &key {
            None if over => return Ok(Default::default()),
            None => json!({"op":search::FEATURE,"query":self.query}),
            Some(key) if over => json!({"op":search::FEATURE,"hunt":key,"stop":true}),
            Some(key) => json!({"op":search::FEATURE,"hunt":key}),
        };
        let pipe = self.pipe.upgrade().ok_or(BROKEN)?;
        let v = answer(&pipe, ask)?;
        match key {
            _ if over => Ok(Default::default()),
            None => Self::begin(&v).map(|round| (round, 0)),
            Some(key) => self.read(key, &v),
        }
    }
}
fn answer(pipe: &Pipe, ask: Value) -> Result<Value, String> {
    let mut tries = 0;
    loop {
        match pipe.exchange(ask.clone()) {
            // Only too much was asked at the same time.
            Err(e) if crowded(&e) && tries < 10 => tries += 1,
            told => return told.map(|(_, v)| v),
        }
        thread::sleep(AGAIN)
    }
}
fn go_on(job: Arc<Job>, key: Option<String>, pause: Duration) -> Task<Msg> {
    let trail = Trail(job.clone());
    blocking(
        move || job.round(key, pause),
        move |round| Move::FarHunted(trail.clone(), round).into(),
    )
}

impl App {
    /// The connected computer can look through all its chats.
    pub(super) fn hunts_there(&self) -> bool {
        self.current().ssh.as_ref().is_some_and(|s| !s.lost)
            && self
                .ssh_link()
                .is_some_and(|l| !l.road().closed() && l.knows(search::FEATURE))
    }
    pub(super) fn can_hunt_there(&self, typed: &str) -> bool {
        let typed = typed.trim();
        self.hunts_there()
            && search::LETTERS.contains(&typed.chars().count())
            && !typed.chars().any(char::is_control)
    }
    /// Starts to look for what is in the field, unless that is already done.
    pub(super) fn far_hunt(&mut self) -> Task<Msg> {
        let typed = self.palette.typed.trim().to_owned();
        let link = self.ssh_link().filter(|_| self.can_hunt_there(&typed));
        let link = link.filter(|_| self.palette.level == Level::Chats);
        let Some(link) = link else {
            self.palette.far = None;
            return Task::none();
        };
        let words = Words::new(&typed);
        let known = self.palette.far.as_ref();
        if known.is_some_and(|far| far.job.words == words) {
            return Task::none();
        }
        let job = Arc::new(Job {
            words,
            query: typed,
            // The list of the chats is asked for only while nobody else holds the line.
            pipe: Arc::downgrade(&link.road()),
            over: AtomicBool::new(false),
        });
        self.palette.far = Some(FarHunt {
            job: job.clone(),
            hits: Vec::new(),
            total: 0,
            done: 0,
            failed: 0,
            strange: 0,
            on: true,
            limit: MOST,
            broken: false,
        });
        go_on(job, None, PAUSE)
    }
    /// Takes what the other computer has found.
    pub(super) fn far_hunted(
        &mut self,
        trail: Trail,
        told: Result<(Round, usize), String>,
    ) -> Task<Msg> {
        let open = self.palette_open();
        let far = self.palette.far.as_mut();
        let far = far.filter(|far| open && Arc::ptr_eq(&far.job, &trail.0));
        let Some(far) = far else {
            // Nobody looks at it any more. The other computer need not go on.
            trail.0.over.store(true, Ordering::Relaxed);
            let more = told.ok().filter(|(round, _)| round.more);
            return more.map_or_else(Task::none, |(round, _)| {
                go_on(trail.0, Some(round.key), Duration::ZERO)
            });
        };
        let next = match told {
            Err(_) => {
                (far.on, far.broken) = (false, true);
                None
            }
            Ok((round, strange)) => {
                far.total = round.total.unwrap_or(far.total);
                (far.done, far.failed) = (round.done, round.failed);
                far.strange += strange;
                let room = search::MOST * 2 - far.hits.len().min(search::MOST * 2);
                far.hits.extend(round.hits.into_iter().take(room));
                // Several logs are read at once, so an older one may come before a newer one.
                far.hits.sort_by_key(|hit| hit.found.n);
                far.on = round.more;
                round.more.then_some(round.key)
            }
        };
        let job = trail.0;
        self.refill();
        next.map_or_else(Task::none, |key| go_on(job, Some(key), AGAIN))
    }
    pub(super) fn more_far_hits(&mut self) -> Task<Msg> {
        if let Some(far) = &mut self.palette.far {
            far.limit += MOST
        }
        let at = self.palette.at;
        self.refill();
        self.palette.at = at.min(self.palette.items.len().saturating_sub(1));
        self.palette_reveal()
    }
    pub(super) fn far_scope(&self) -> Option<String> {
        let far = self.palette.far.as_ref()?;
        let device = &self.ssh_link()?.profile.name;
        Some(format!("{device} {}/{}", far.done, far.total.max(far.done)))
    }
    /// The rows of the chats that were found, like those of this computer.
    pub(super) fn far_hits(&self) -> Vec<Item> {
        let Some(far) = &self.palette.far else {
            return Vec::new();
        };
        let item = |hit: &Hit| {
            let shown = self.found_shown(&hit.found, &far.job.query)?;
            Some(Item {
                id: shown.id,
                head: HEAD,
                note: shown.folder,
                end: match shown.away {
                    true => End::Text("Arşivde".into()),
                    false => End::Chat(shown.tab, hit.found.at),
                },
                quote: Some(hit.quote.clone()),
                ..Item::say(Sign::Mark(shown.conn.provider()), shown.title, shown.open)
            })
        };
        let mut rows: Vec<_> = far.hits.iter().take(far.limit).filter_map(item).collect();
        let row = |id: &str, sign, title: &'static str, note: String, go| Item {
            id: id.into(),
            note,
            ..Item::new(Sign::Icon(sign), title, go)
        };
        let stay = |event: Move| Go::Stay(Box::new(event.into()));
        if far.hits.len() > far.limit {
            let go = stay(Move::MoreHits);
            rows.push(row("more-hits", "next", "Daha fazla", String::new(), go))
        }
        let failed = far.failed + far.strange;
        if far.broken || failed > 0 && !far.on {
            let note = match far.broken {
                true => crate::lang::say("Arama yarıda kaldı").into_owned(),
                false => format!(
                    "{failed} {}",
                    crate::lang::pick("günlük okunamadı", "unreadable logs")
                ),
            };
            let go = stay(Move::RetryHunt);
            rows.push(row("retry-hunt", "warn", "Yeniden dene", note, go))
        } else if !far.on && far.done < far.total {
            let go = Go::Not("Daha uzun bir söz yaz");
            let title = "Sohbetlerin hepsine bakılamadı";
            rows.push(row("cut-hunt", "warn", title, String::new(), go))
        }
        rows
    }
    /// Shows this answer of the other computer to a search for these words.
    #[cfg(feature = "visual-test")]
    pub(crate) fn far_found(&mut self, typed: &str, told: Value) -> Task<Msg> {
        // Nobody is asked, for nobody is there.
        let _ = self.palette_event(Move::Open(Level::Chats, typed.into()));
        let Some(job) = self.palette.far.as_ref().map(|far| far.job.clone()) else {
            return Task::none();
        };
        let round = job.read(String::new(), &told);
        self.far_hunted(Trail(job), round)
    }
    /// What an older Huddlemux over there cannot do yet.
    pub(super) fn hunt_behind(&self) -> Option<Item> {
        let link = self.ssh_link()?;
        let empty = self.palette.typed.trim().is_empty();
        if empty
            || self.palette.level != Level::Chats
            || link.road().closed()
            || link.knows(search::FEATURE)
        {
            return None;
        }
        Some(Item {
            id: "ssh-behind".into(),
            ..Item::new(
                Sign::Icon("server"),
                "Bütün klasörlerin mesajlarında ara",
                Go::Not("Uzak bilgisayardaki Huddlemux’u güncelle"),
            )
        })
    }
}

#[cfg(test)]
mod tests;
