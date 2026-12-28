//! A chat that goes on in a terminal of the other computer. The program there looks
//! into the log and is asked now and then what came to it. Nothing is written.
use super::*;
use crate::elsewhere::Log;
use huddlemux_core::{
    agents::{self, Agent},
    archive::{
        follow::{News, State as Turn},
        story::{Entry, Part},
    },
    chat::Message,
    time,
};
use std::time::Duration;

pub(super) const FEATURE: &str = "follow";
/// Which answer of the host it was. Every read makes the host tell a turn that runs from its
/// beginning again, and the window may take two answers in another order than they were given.
pub(super) const PLACE: &str = "_place";
/// How often a chat in view is asked for. It is seldom when nothing has happened for so
/// many times, or when the chat is not in view.
const PULSE: Duration = Duration::from_millis(900);
const CALM: u32 = 60;
const SLOW: Duration = Duration::from_secs(5);
/// How many consecutive transient errors are tolerated before pausing live follow
/// until the user focuses the tab or window again.
const MAX_MISSES: u8 = 12;
/// Until then the last rows of a turn of Ortak are on the disk.
const SETTLED: Duration = Duration::from_secs(2);
/// A chat that was quiet for so long does not go on now.
const RECENT: i64 = 30 * 60;
const OLD: &str = "Bu sohbet orada sürüyorsa yeni mesajlar buraya kendiliğinden gelmez. Canlı izlemek için o bilgisayardaki Huddlemux’u güncelle.";

/// Whether the program on the other side can do this.
#[derive(Clone, Copy, PartialEq)]
pub enum There {
    Follows,
    /// It is too old, and the user was told so or not yet.
    Old(bool),
}
impl There {
    pub(super) fn of(hello: &Value) -> Self {
        let known = items(&hello["features"]).iter().any(|v| v == FEATURE);
        if known {
            Self::Follows
        } else {
            Self::Old(false)
        }
    }
}
/// How far the log of a chat was asked for.
#[derive(Default)]
pub struct Watch {
    on: bool,
    /// Ortak has worked on the chat since, and shows that itself.
    behind: bool,
    waits: bool,
    asked: Option<Instant>,
    calm: u32,
    /// Consecutive transient errors while polling the remote log.
    misses: u8,
    /// Something was heard of it since it was read.
    heard: bool,
    /// An answer that came while something else was on its way for the chat.
    news: Option<Value>,
    /// The answer with which the chat was read last (`PLACE`).
    read: u64,
}
fn place(v: &Value) -> u64 {
    v[PLACE].as_u64().unwrap_or_default()
}
impl Watch {
    pub(crate) fn status(&self) -> &'static str {
        if self.misses >= MAX_MISSES {
            "İzleme durdu"
        } else if self.misses > 0 {
            "Yeniden deneniyor"
        } else if !self.on {
            "İzleme kapalı"
        } else if self.news.is_some() {
            "Yeni mesajlar alındı"
        } else if self.heard {
            "Canlı izleme"
        } else {
            "Güncellemeler bekleniyor"
        }
    }

    /// After a turn of this window the log is followed from its end on.
    pub(super) fn step_back(&mut self) {
        *self = Self {
            on: true,
            behind: true,
            ..Default::default()
        }
    }
    /// What was heard of it may no longer be so.
    pub(super) fn unsure(&mut self) {
        self.heard = false
    }
    /// It is known what a terminal does over there, or nobody can tell.
    pub(crate) fn told(&self) -> bool {
        self.heard || !self.on
    }
    fn due(&self, seen: bool) -> bool {
        let pause = if seen && self.calm < CALM {
            PULSE
        } else {
            SLOW
        };
        let rested = |at: Instant| at.elapsed() >= pause;
        self.on && !self.waits && self.news.is_none() && self.asked.is_none_or(rested)
    }
}
/// The sub-agents of an answer. None when it says nothing about them.
pub(super) fn crew(v: &Value) -> Option<Vec<Agent>> {
    let row = |row: &Value| {
        let row = row.to_string();
        Agent::decode(&huddlemux_core::json::parse(row.as_bytes())?)
    };
    let rows = v["agents"].as_array()?.iter().take(agents::MAX);
    Some(rows.filter_map(row).collect())
}
/// What came to the log, with times of the clock of this computer.
fn news(v: &Value) -> Option<News> {
    let reply = super::events::reply(v.get("reply")?).ok()?;
    let state = match v["state"].as_str()? {
        "runs" => Turn::Runs,
        "done" => Turn::Done,
        "stopped" => Turn::Stopped,
        _ => Turn::Lost,
    };
    let clock = steps::Clock::of(v);
    let entry = |m: Message| Entry {
        user: m.user,
        part: Part::Text(m.text),
        at: m.at.and_then(|at| clock.here(&json!(at))),
        pictures: m.pictures,
        // Only how many there were is told by the other computer.
        sent: Vec::new(),
        mark: m.mark,
    };
    let said = || reply.messages.into_iter().map(entry).collect();
    Some(News {
        // A host that was asked for the steps tells the messages among them.
        fresh: steps::entries(v).unwrap_or_else(said),
        state,
        last: clock.here(&v["last"]),
    })
}

impl Tab {
    /// The chat is read from the beginning. What its page does not hold, such as the turn
    /// that runs, is told again when it is followed.
    pub(super) fn begin_far(&mut self, v: &Value) {
        if v["follow"] == true && v["page"] == true {
            self.docs.clear();
            self.response = None
        }
    }
    /// The history of the chat was read: from now on it is followed, if the program there
    /// can do that.
    pub(super) fn follow_far(&mut self, v: &Value, there: &mut There) {
        let on = v["follow"] == true;
        self.log = on.then(Log::default);
        let Some(s) = &mut self.ssh else { return };
        s.sync.chat = Some(Instant::now());
        // What the host has told before the read it tells again. What it has told since then it
        // does not.
        let (read, news) = (place(v), s.follow.news.take());
        s.follow = Watch {
            on,
            read,
            news: news.filter(|news| on && place(news) > read),
            ..Default::default()
        };
        let last = self.docs.last().map(|d| d.at);
        let recent = |at: Option<i64>| at.is_none_or(|at| time::now() - at < RECENT);
        if *there == There::Old(false)
            && self.notice.is_empty()
            && s.terminal.is_empty()
            && last.is_some_and(recent)
        {
            *there = There::Old(true);
            self.notice = OLD.into()
        }
    }
    pub(super) fn can_wake(&self, link: &Link) -> bool {
        let Some(s) = &self.ssh else { return false };
        (!self.docs.is_empty() || self.log.is_some() || s.follow.on)
            && !link.pipe.closed()
            && link.follow == There::Follows
            && !s.lost
            && s.key != 0
            && self.chat.id.is_some()
    }

    pub(super) fn can_refresh_log(&self, link: &Link) -> bool {
        self.can_wake(link)
            && self.rests()
            && self
                .ssh
                .as_ref()
                .is_some_and(|s| !s.follow.waits && s.follow.news.is_none())
            && Arc::strong_count(&link.pipe) == 1
    }

    /// Nothing of its own keeps the chat busy, and its last rows are on the disk. A new
    /// turn would make the answer to an open question void.
    pub(super) fn rests(&self) -> bool {
        let Some(s) = &self.ssh else { return false };
        let turns = self.own_chain().filter(|_| s.follow.behind);
        let over = |a: &crate::turn::Attempt| {
            let settled = a.end.is_none_or(|at| at.elapsed() >= SETTLED);
            settled && !a.agents.iter().any(|a| a.status.live())
        };
        // The host tells what goes on beside the chat, and its log would tell that again.
        let beside = s.beside != own::Beside::Nothing;
        let idle = !self.busy && !self.loading && !s.polling && !s.working && !s.lost && !beside;
        idle && self.approval.is_none()
            && s.key != 0
            && s.terminal.is_empty()
            && turns.into_iter().all(over)
    }
}

impl App {
    /// The questions for which it is time: one for each computer, about the chat in view
    /// before all others. They wait while anything else is asked of that computer.
    pub(super) fn ssh_due(&mut self) -> Vec<(u64, Op, Value)> {
        let mut order: Vec<_> = (0..self.tabs.len()).collect();
        order.sort_by_key(|&i| i != self.active);
        let (mut asked, mut spaces) = (Vec::new(), Vec::new());
        for i in order {
            let space = self.tabs[i].ssh.as_ref().map(|s| s.space.clone());
            if !spaces.contains(&space)
                && let Some(question) = self.ssh_ask(i)
            {
                asked.push(question);
                spaces.push(space)
            }
        }
        asked
    }
    fn ssh_ask(&mut self, i: usize) -> Option<(u64, Op, Value)> {
        let seen = i == self.active && self.page == Page::Chat;
        let t = &mut self.tabs[i];
        let s = t.ssh.as_ref()?;
        let link = self.ssh.links.get(&s.space)?;
        let idle = Arc::strong_count(&link.pipe) == 1 && !link.pipe.closed();
        let follows = link.follow == There::Follows;
        if !s.terminal.is_empty() && t.log.is_some() {
            // An Ortak there tells the answer while it is written, which its log does not.
            t.leave_terminal();
        }
        // The list says of a chat that it works until somebody has seen its end.
        let wanted = seen || t.runs_there() || t.crew_works() || t.held.is_some();
        if !follows || !wanted || !idle || !t.rests() {
            return None;
        }
        let watch = &mut t.ssh.as_mut()?.follow;
        if !watch.due(seen) {
            return None;
        }
        (watch.waits, watch.asked) = (true, Some(Instant::now()));
        let behind = watch.behind;
        Some((t.id, Op::Follow, json!({"op":FEATURE,"behind":behind})))
    }
    pub(super) fn ssh_seen(&mut self, id: u64, answer: Result<Value, String>) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(s) = &mut t.ssh else {
            return Task::none();
        };
        // The chat was read since then, and all of this is told again.
        if answer
            .as_ref()
            .is_ok_and(|v| (1..s.follow.read).contains(&place(v)))
        {
            return Task::none();
        }
        let space = s.space.clone();
        s.follow.waits = false;
        match answer {
            // The log is not on the disk yet, or something still works there that is told
            // apart from it: `behind` stays, and it is asked again after a while.
            Ok(v) if v["pending"] == true || v["beside"].is_string() => {
                s.follow.calm = CALM;
                s.follow.misses = 0;
            }
            Ok(v) => {
                // A turn of Ortak, or a request that failed, has let go of it.
                t.log.get_or_insert_with(Log::default);
                s.follow.behind = false;
                s.follow.misses = 0;
                s.follow.news = Some(v)
            }
            // Do not permanently disable live follow on a single transient error
            // (e.g. log creation race or brief hiccup): back off to `SLOW` and retry.
            Err(_) => {
                let closed = self.ssh.links.get(&space).is_none_or(|l| l.pipe.closed());
                s.follow.misses = s.follow.misses.saturating_add(1);
                s.follow.calm = CALM;
                if closed || s.follow.misses >= MAX_MISSES {
                    s.follow.on = false;
                }
                t.held_asks();
                t.leave_terminal();
            }
        }
        let shown = self.ssh_take(id);
        let next = self.ssh_due().into_iter();
        let next = next.map(|(id, op, req)| self.ssh_request(id, op, req));
        Task::batch(std::iter::once(shown).chain(next))
    }
    /// Immediately wakes live follow on an already-loaded SSH tab (e.g. when returning
    /// to the window or switching tabs) so messages written from another PC appear right away.
    pub(crate) fn ssh_wake_tab(&mut self, id: u64) -> Task<Msg> {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return Task::none();
        };
        let can_wake = {
            let t = &self.tabs[i];
            let Some(s) = &t.ssh else {
                return Task::none();
            };
            self.ssh
                .links
                .get(&s.space)
                .is_some_and(|link| t.can_wake(link))
        };
        if !can_wake {
            return Task::none();
        }
        let t = &mut self.tabs[i];
        if t.log.is_none() {
            t.log = Some(Log::default());
        }
        if let Some(s) = &mut t.ssh {
            s.follow.on = true;
            s.follow.misses = 0;
            s.follow.calm = 0;
            if !s.follow.waits {
                s.follow.asked = None;
            }
        }
        match self.ssh_ask(i) {
            Some((tab_id, op, req)) => self.ssh_request(tab_id, op, req),
            None => Task::none(),
        }
    }
    /// Shows what had to wait.
    pub(super) fn ssh_late(&mut self) -> Task<Msg> {
        let late = |t: &&Tab| t.ssh.as_ref().is_some_and(|s| s.follow.news.is_some());
        let late: Vec<_> = self.tabs.iter().filter(late).map(|t| t.id).collect();
        Task::batch(late.into_iter().map(|id| self.ssh_take(id)))
    }
    /// Shows what came. That can begin a new turn, and what is on its way for the old
    /// one would be lost then.
    fn ssh_take(&mut self, id: u64) -> Task<Msg> {
        let front = self.tabs[self.active].id == id;
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(s) = &t.ssh else { return Task::none() };
        let idle = |l: &Link| Arc::strong_count(&l.pipe) == 1;
        if !self.ssh.links.get(&s.space).is_some_and(idle) || !t.rests() {
            return Task::none();
        }
        let watch = &mut t.ssh.as_mut().unwrap().follow;
        let Some(v) = watch.news.take() else {
            return Task::none();
        };
        if v["anew"] == true {
            return self.ssh_read(id, false);
        }
        watch.heard = true;
        let (news, rows) = (news(&v), crew(&v));
        if let Some(s) = &mut t.ssh {
            if news.is_some() {
                s.sync.chat = Some(Instant::now());
            }
            if rows.is_some() {
                s.sync.agents = Some(Instant::now());
            }
        }
        if news.is_none() && rows.is_none() {
            let watch = &mut t.ssh.as_mut().unwrap().follow;
            watch.calm = watch.calm.saturating_add(1);
            return Task::none();
        }
        let watch = &mut t.ssh.as_mut().unwrap().follow;
        watch.calm = 0;
        if v["more"] == true {
            watch.asked = None
        }
        if let Some(news) = &news {
            if !news.fresh.is_empty()
                && let Some(s) = &mut t.ssh
            {
                s.cached_stamp.clear();
            }
            t.hear(news)
        }
        if rows.as_ref().is_some_and(|r| !r.is_empty())
            && let Some(s) = t.ssh.as_mut()
        {
            s.previous_agents.clear();
        }
        t.crew(rows);
        let down = match front && t.follow && self.page == Page::Chat {
            true => crate::app::bottom(),
            false => Task::none(),
        };
        Task::batch([down, self.let_go()])
    }
}

#[cfg(feature = "visual-test")]
mod scene;
#[cfg(test)]
pub(super) mod tests;
