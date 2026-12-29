//! Chats that run in a terminal. Their logs are followed while they are open
//! here, so a turn is seen while it runs, and a new chat enters the list by
//! itself. Nothing here writes to them.
use crate::{
    app::{ARCHIVE_AGE, App, Doc, Msg, Page, Tab, blocking, bottom},
    data,
    kit::tip,
    pictures::old,
    story::past,
    theme::Ink,
    turn::Phase,
    view::{El, glyph, small},
    worker::{Message, Output},
};
use huddlemux_core::{
    agents::Agent,
    archive::{
        follow::{Follow, Look, News, State},
        story::{Entry, Part},
    },
    chat::Chat,
    index::{Grown, Pulse},
    stream::Event as Notice,
    time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Subscription, Task,
    futures::{Stream, stream},
    widget::{container, row, tooltip::Position},
};
use std::{
    fmt,
    hash::{Hash, Hasher},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
mod crew;

/// How often the length of the log of an open chat is asked for.
const PULSE: Duration = Duration::from_millis(500);
/// How often it is looked whether a terminal has begun a new chat.
const LIST: Duration = Duration::from_secs(5);
/// Until then the last rows of a turn of Ortak are on the disk.
const SETTLED: Duration = Duration::from_secs(2);

const THERE: &str = "Terminalde çalışıyor. Yazdığın mesaj yanıt bitince gider.";
const SECTIONS: &str = "Claude Code ve Codex bir metni ancak bitince diske yazar. Bu yüzden yanıt harf harf değil, bölüm bölüm görünür. Harf harf görmek için mesajı Huddlemux’tan gönder.";

#[derive(Clone, Debug)]
pub enum Event {
    /// Something came to the log of this chat.
    Told(u64, Source, Arc<Seen>),
    /// This turn of Ortak is over, and its log can be followed again.
    Settled(u64, u64, Option<Source>),
    /// Some log has grown.
    Grew(Pulse),
    /// Nothing has, or nobody could look.
    Same,
}
impl Event {
    /// Comes often and changes nothing that is kept.
    pub fn quiet(&self) -> bool {
        match self {
            Self::Told(_, _, seen) => match &seen.look {
                Look::News(news) => news.state == State::Runs,
                Look::Same | Look::Anew => true,
            },
            Self::Settled(..) | Self::Grew(_) | Self::Same => true,
        }
    }
}
/// What a look at the logs of a chat has found.
#[derive(Debug)]
pub struct Seen {
    look: Look,
    /// Its sub-agents, when there is news of one. They have logs of their own.
    crew: Option<Vec<Agent>>,
}
impl Seen {
    fn nothing(&self) -> bool {
        self.look == Look::Same && self.crew.is_none()
    }
}
impl From<Event> for Msg {
    fn from(event: Event) -> Self {
        Self::Elsewhere(event)
    }
}

fn followable(c: huddlemux_core::connection::Connection) -> bool {
    c.subscription()
        || c == huddlemux_core::connection::Connection::LocalAcp(
            huddlemux_core::connection::Profile::Antigravity,
        )
}

/// A log and what was read of it. Whoever begins to listen later goes on where
/// it stands, so nothing comes twice.
#[derive(Clone)]
pub struct Source(Arc<Mutex<Follow>>);
impl Source {
    fn new(follow: Follow) -> Self {
        Self(Arc::new(Mutex::new(follow)))
    }
    /// None for a chat that no other program writes to.
    pub fn open(path: &Path, chat: &Chat) -> Option<Self> {
        let follow = followable(chat.connection).then(|| Follow::open(path, chat));
        follow?.ok().map(Self::new)
    }
    /// Where the page of the finished turns ends.
    pub fn at(&self) -> u64 {
        self.0.lock().map_or(0, |follow| follow.at())
    }
    fn runs(&self) -> bool {
        self.0.lock().is_ok_and(|follow| follow.runs())
    }
    fn look(&self) -> Seen {
        let seen = self.0.lock().map(|mut follow| Seen {
            // The log may be moved just now. The next look will tell.
            look: follow.read().unwrap_or(Look::Same),
            crew: follow.crew(),
        });
        let mut seen = seen.unwrap_or(Seen {
            look: Look::Same,
            crew: None,
        });
        if let Look::News(news) = &mut seen.look {
            for entry in &mut news.fresh {
                old::unpack(&mut entry.sent)
            }
        }
        seen
    }
}
impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Source({:p})", Arc::as_ptr(&self.0))
    }
}
impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Hash for Source {
    fn hash<H: Hasher>(&self, h: &mut H) {
        Arc::as_ptr(&self.0).hash(h)
    }
}
/// The log of a tab, and whether a turn runs as far as the tab knows.
#[derive(Default)]
pub struct Log {
    /// None for a chat of another computer. That one looks into it there.
    source: Option<Source>,
    runs: bool,
    /// The user sends a message although a turn runs there.
    insists: bool,
    crew: crew::Crew,
}
impl From<Source> for Log {
    fn from(source: Source) -> Self {
        Self {
            runs: source.runs(),
            source: Some(source),
            ..Default::default()
        }
    }
}
/// Speaks only when something came. It does not depend on the focus: whoever
/// writes in a terminal has that in front.
fn told((id, source): &(u64, Source)) -> impl Stream<Item = Msg> + use<> {
    stream::unfold(
        (*id, source.clone(), true),
        |(id, source, first)| async move {
            if !first {
                tokio::time::sleep(PULSE).await
            }
            loop {
                let log = source.clone();
                let seen = tokio::task::spawn_blocking(move || log.look()).await;
                let seen = seen.ok()?;
                if seen.nothing() {
                    tokio::time::sleep(PULSE).await;
                    continue;
                }
                let event = Event::Told(id, source.clone(), Arc::new(seen));
                return Some((event.into(), (id, source, false)));
            }
        },
    )
}
struct Logs(data::Store);
impl Hash for Logs {
    fn hash<H: Hasher>(&self, h: &mut H) {
        Arc::as_ptr(&self.0).hash(h)
    }
}
fn grown(logs: &Logs) -> impl Stream<Item = Msg> + use<> {
    stream::unfold(logs.0.clone(), |store| async move {
        loop {
            tokio::time::sleep(LIST).await;
            let logs = store.clone();
            let look = tokio::task::spawn_blocking(move || data::pulse(&logs)).await;
            if let Some(grown) = look.ok()? {
                return Some((Event::Grew(grown).into(), store));
            }
        }
    })
}
/// The moment of a time in a log. A computer that has just started may not
/// know it.
pub(crate) fn moment(at: Option<i64>) -> Instant {
    let now = Instant::now();
    let past = at.map_or(0, |at| (time::now() - at).max(0));
    let then = now.checked_sub(Duration::from_secs(past.unsigned_abs()));
    then.unwrap_or(now)
}

impl Tab {
    /// Its log is read on from here.
    pub(crate) fn follows(&mut self, source: Source) {
        let mut log = Log::from(source);
        // Then it is the assistant of this window that has gone on.
        log.runs &= !self.worker.as_ref().is_some_and(|w| w.attends());
        self.log = Some(log)
    }
    /// Its log says that somebody works on it outside of Ortak.
    pub(crate) fn runs_there(&self) -> bool {
        let runs = |log: &Log| log.runs && !log.insists;
        self.log.as_ref().is_some_and(runs)
    }
    /// Ortak itself goes on with the chat now. True if a terminal does as well.
    pub(crate) fn leave_terminal(&mut self) -> bool {
        self.leave_crew();
        let both = self.log.take().is_some_and(|log| log.runs);
        if both {
            self.held_asks();
            self.over_there(State::Lost, None)
        }
        both
    }
    pub(crate) fn insist(&mut self, on: bool) {
        if let Some(log) = &mut self.log {
            log.insists = on
        }
    }
    pub(crate) fn hear(&mut self, news: &News) {
        self.outgrown |= !news.fresh.is_empty();
        let mut last = None;
        for entry in &news.fresh {
            if entry.user {
                self.asked_there(entry, last)
            } else {
                self.told_there(entry)
            }
            last = entry.at.or(last)
        }
        let runs = news.state == State::Runs;
        // A message-only host can report both the question and its interruption
        // in one poll, without an answer or an earlier running state.
        let stopped = news.state == State::Stopped && news.fresh.last().is_some_and(|e| e.user);
        if (runs || stopped) && self.open_attempt().is_none() {
            // How long it has been running is only known from its question.
            self.begin_there(None)
        }
        if let Some(a) = self.attempt() {
            a.last_event = Some(moment(news.last))
        }
        if !runs {
            self.over_there(news.state, news.last)
        }
        if let Some(log) = &mut self.log {
            log.runs = runs
        }
        self.held_hears(news.state)
    }
    fn asked_there(&mut self, entry: &Entry, last: Option<i64>) {
        let Some((quotes, mut asked)) = past::asked(&self.docs, entry.clone()) else {
            return;
        };
        // Codex says that a turn has begun before it says with what.
        let blank = |d: &Doc| {
            let begun = d.attempt.as_ref().is_some_and(|a| a.steps.is_empty());
            begun && d.pieces.is_empty()
        };
        if self.open_attempt().is_some() && self.docs.last().is_some_and(blank) {
            self.docs.pop();
            self.response = None;
            self.reflow()
        }
        // No copy can end at a message that came into a running answer. The answer goes on
        // after it, so what it did until then is not folded away.
        let on = self.response.filter(|_| entry.mark.is_none());
        self.over_there(State::Done, last);
        let part = on.and_then(|i| self.docs.get_mut(i)?.attempt.as_mut());
        if let Some(a) = part {
            a.held = true
        }
        self.turn += 1;
        asked.input = Some(self.turn);
        for quote in quotes {
            self.add_doc(quote)
        }
        self.add_doc(asked)
    }
    /// Shows a turn that runs. Its question stands there already, if it has one.
    fn begin_there(&mut self, at: Option<i64>) {
        let asked = self.docs.last().filter(|d| d.input == Some(self.turn));
        let asked = asked.filter(|d| d.user).map(|d| d.at);
        if asked.is_none() {
            self.turn += 1
        }
        let sent = asked.unwrap_or(at);
        self.begin_turn(Message::default(), Some(self.turn), sent);
        if let Some(a) = self.attempt() {
            a.observed = true;
            a.start = moment(sent);
            a.status = Phase::Running;
            a.phase = "Yanıt bekleniyor".into()
        }
    }
    fn told_there(&mut self, entry: &Entry) {
        if self.open_attempt().is_none() {
            if matches!(entry.part, Part::Stopped) && self.docs.last().is_none_or(|d| !d.user) {
                return;
            }
            self.begin_there(entry.at)
        }
        // A retry may follow immediately, with a different final state for the batch.
        if matches!(entry.part, Part::Stopped) {
            return self.over_there(State::Stopped, entry.at);
        }
        if let Part::Step(tool) = &entry.part {
            let known = self.attempt().map_or(0, |a| a.steps.len());
            self.apply_output(Output::Notice(Notice::Tool((**tool).clone())));
            let steps = self.attempt().map(|a| &mut a.steps);
            let new = steps.filter(|s| s.len() > known).and_then(|s| s.last_mut());
            if let Some(step) = new {
                step.start = moment(entry.at)
            }
            return;
        }
        if let Some(d) = self.reply() {
            d.told(&entry.part, Instant::now());
            d.reaches(entry)
        }
    }
    /// No note and no mark in the list: whoever wrote there has seen the answer.
    fn over_there(&mut self, state: State, last: Option<i64>) {
        let held = !self.follow;
        if let Some(a) = self.attempt() {
            let stopped = state == State::Stopped;
            a.finish(stopped, false, stopped);
            a.end = Some(moment(last).max(a.start));
            a.ended = last;
            a.held = held;
            if state == State::Lost {
                a.status = Phase::Interrupted;
                a.ended = None
            }
            self.response = None
        }
    }
    /// The line above the message box while a terminal is at work.
    pub(crate) fn there(&self, c: Ink) -> Option<El<'_>> {
        self.runs_there().then(|| {
            let tone = c.provider(self.chat.connection.provider());
            let words = container(small(THERE, c.muted)).width(Fill);
            let line = row![glyph("eye", tone, 15.), words].spacing(10);
            tip(line.align_y(Center), SECTIONS, Position::Top)
        })
    }
}

impl App {
    /// The logs of the chats that are open.
    pub(crate) fn logs(&self) -> Subscription<Msg> {
        let logs = self
            .tabs
            .iter()
            .filter_map(|t| Some((t.id, t.log.as_ref()?.source.clone()?)));
        let each = logs.map(|log| Subscription::run_with(log, told));
        Subscription::batch(each)
    }
    pub(crate) fn new_logs(&self) -> Subscription<Msg> {
        // The usage page reads the logs whole. A short look would undo that.
        if self.page == Page::Usage || self.is_far() {
            return Subscription::none();
        }
        Subscription::run_with(Logs(self.store.clone()), grown)
    }
    pub(crate) fn look_for_logs(&self) -> Task<Msg> {
        if self.scanning || self.page == Page::Usage || self.is_far() {
            return Task::none();
        }
        let store = self.store.clone();
        let look = move || data::pulse(&store).map_or(Event::Same, Event::Grew);
        blocking(look, Msg::from)
    }
    pub(crate) fn terminal_event(&mut self, event: Event) -> Task<Msg> {
        match event {
            Event::Told(id, source, seen) => {
                let here = self.current().id == id;
                let own = |t: &&mut Tab| {
                    let known = t.log.as_ref().and_then(|log| log.source.as_ref());
                    t.id == id && known == Some(&source)
                };
                let Some(t) = self.tabs.iter_mut().find(own) else {
                    return Task::none();
                };
                match &seen.look {
                    Look::Same => {}
                    Look::Anew => {
                        t.outgrown = true;
                        return Self::load_history(t, true);
                    }
                    Look::News(news) if t.wrote_itself(news) => {}
                    Look::News(news) => t.hear(news),
                }
                t.crew(seen.crew.clone());
                let looks = t.read_pictures();
                let down = here && t.follow;
                let sent = self.let_go();
                let down = if down { bottom() } else { Task::none() };
                return Task::batch([looks, down, sent]);
            }
            Event::Settled(id, turn, source) => {
                let idle = |t: &&mut Tab| t.id == id && t.turn == turn && !t.busy;
                if let Some(t) = self.tabs.iter_mut().find(idle) {
                    t.log = None;
                    if let Some(source) = source {
                        t.follows(source)
                    }
                }
            }
            Event::Grew(Pulse { grown, lively }) => {
                let old = self.scanned.elapsed() > ARCHIVE_AGE;
                let heard = lively.map_or(Task::none(), |all| self.hear_logs(all));
                if !self.scanning && (grown == Some(Grown::New) || grown.is_some() && old) {
                    return Task::batch([heard, self.scan(false)]);
                }
                return heard;
            }
            Event::Same => {}
        }
        Task::none()
    }
    /// After a turn of Ortak the user may go on with the chat in a terminal.
    pub(crate) fn follow_again(&self, id: u64) -> Task<Msg> {
        let tab = self.tabs.iter().find(|t| t.id == id && t.ssh.is_none());
        let Some(t) = tab.filter(|t| followable(t.chat.connection)) else {
            return Task::none();
        };
        let (store, chat, turn) = (self.store.clone(), t.chat.clone(), t.turn);
        let look = move || {
            // One of the archive of old chats went back to its place for this turn.
            let known = chat.source.as_deref();
            let known = known.and_then(|path| huddlemux_core::storage::ready(path).ok());
            let path = known.or_else(|| data::log(&store, &chat))?;
            Follow::behind(&path, &chat).ok().map(Source::new)
        };
        // Waiting on a thread would hold up the end of the program.
        let later = async move {
            tokio::time::sleep(SETTLED).await;
            let source = tokio::task::spawn_blocking(look).await;
            Event::Settled(id, turn, source.ok().flatten()).into()
        };
        Task::perform(later, |msg| msg)
    }
}

#[cfg(test)]
pub(crate) mod tests;
