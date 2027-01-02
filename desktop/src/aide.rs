//! A sheet with what one sub-agent did: its task, its steps and its answer. They come
//! from the log that the assistant keeps of it, not over the connection of the chat. The
//! sheet goes on while the sub-agent works, and that one can be stopped from here.
use crate::{
    app::{App, Doc, Msg, Tab},
    data,
    elsewhere::moment,
    pictures::old,
    story::past,
    toast::Toast,
    turn::{Attempt, past as number},
};
use huddlemux_core::{
    agents::{Agent, Status},
    archive::{
        aide::{self, Look},
        story::{Entry, Part},
    },
    chat::Chat,
    model::Provider,
    subscription::codex_crew,
};
use iced::{
    Subscription, Task,
    futures::{Stream, stream},
    widget::{operation, scrollable::AbsoluteOffset},
};
use std::{
    borrow::Cow,
    hash::{Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

mod roster;
use roster::RosterView;
pub(crate) use roster::chips;

/// How often the length of the log is asked for, and how often one that is not there yet.
const PULSE: Duration = Duration::from_millis(500);
const AGAIN: Duration = Duration::from_secs(2);
/// How long an assistant may take to end a sub-agent.
const ENDS: Duration = Duration::from_secs(10);
/// Parts that are shown from the end on. As many more come with each press.
const SHOWN: usize = 80;
/// The last part counts as in view this close to the end.
const NEAR: f32 = 40.;
/// The name of the part that scrolls.
pub(crate) const LIST: &str = "aide";
pub(crate) const ROSTER: &str = "aide-roster";

const UNKEPT: &str =
    "Bu asistan alt ajanlarının ne yaptığını ayrıca kaydetmiyor. Bildirdikleri bunlar:";
const LOST: &str = "Bu alt ajanın kaydı bulunamadı. Asistanın bildirdikleri bunlar:";
pub(crate) const EARLIER: &str =
    "Uzaktaki Huddlemux yalnızca son mesajın alt ajanlarını okur. Asistanın bildirdikleri bunlar:";
/// The order in the palette, and why it does nothing.
pub(crate) const ORDER: &str = "Alt ajanın yaptıklarını göster";
pub(crate) const NONE: &str = "Bu sohbette alt ajan çalışmadı";

#[derive(Clone, Debug)]
pub enum Act {
    /// Opens the sheet of this sub-agent of a turn.
    Open(u64, u64),
    /// The one that works, or else the last one.
    Last,
    /// On to the next one of the same turn, or back to the one before.
    Go(bool),
    /// Show the turn's roster instead of the log on a narrow screen.
    Roster,
    Pin,
    Search(String),
    /// Only those whose row says this word, or all of them again.
    Filter(&'static str),
    /// Shows the ones of a turn that are done, or puts them into one line again.
    Done(u64),
    /// Shows those of an assistant that the chat has left, or puts them away.
    Former(huddlemux_core::connection::Connection),
    Branch(u64),
    Compare(u64),
    /// The row is already visible. Keep the list still under the pointer.
    Pick(u64, u64),
    /// What was read for a sheet: the tab, the number of the sheet, and the news.
    Told(u64, u64, Arc<Seen>),
    /// Time goes by for one that works.
    Beat,
    Scrolled(f32),
    /// Shows a long message to it as a whole, or in part again.
    Whole(usize),
    /// Expand or fold the assignment supplied outside the child transcript.
    Assignment,
    More,
    Code(usize, usize),
    Copy,
    Stop,
    /// The time to end this one is over.
    Late(u64, String),
    Leave,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Aide(act)
    }
}
/// Takes it out, or puts it in.
fn flip<T: PartialEq>(all: &mut Vec<T>, one: T) {
    match all.iter().position(|known| *known == one) {
        Some(at) => drop(all.remove(at)),
        None => all.push(one),
    }
}
/// What a look at the log has found.
#[derive(Debug)]
pub enum Seen {
    /// There is none, or not yet.
    Nothing,
    News {
        /// What was read before does not count.
        anew: bool,
        entries: Vec<Entry>,
        cut: bool,
        sealed: bool,
    },
}

/// Where the story of a sheet comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Source {
    /// It is being looked for.
    Waits,
    /// The assistant has not begun to write it.
    Yet,
    Log,
    /// There is none, and why.
    None(&'static str),
}
pub(crate) struct Sheet {
    /// Tells its log from that of the sheet before.
    serial: u64,
    pub turn: u64,
    /// The row as it was last told.
    pub row: Agent,
    pub source: Source,
    pub docs: Vec<Doc>,
    /// The middle of a long log was left out.
    pub cut: bool,
    /// The child transcript did not include a readable assignment.
    pub sealed: bool,
    pub remote_task: Option<String>,
    /// The task as the sub-agent told it itself with its first words.
    pub own_task: Option<String>,
    /// It has said something already.
    spoke: bool,
    pub task_open: bool,
    /// The end is in view and stays there.
    pub follow: bool,
    pub offset: f32,
    pub shown: usize,
    pub choosing: bool,
    /// How far the other computer was asked for it.
    pub(crate) far: crate::ssh::Asked,
}
/// One that the user has told to stop.
struct Ending {
    /// What it is called where it runs, or its number on another computer.
    id: String,
    title: String,
    at: Instant,
}
/// What a tab knows of its sub-agents beside their rows.
#[derive(Default)]
pub(crate) struct Aides {
    pub open: Option<Box<Sheet>>,
    pub pinned: bool,
    pub roster: RosterView,
    /// The turns whose sub-agents that are done stand in the list.
    pub done: Vec<u64>,
    /// The assistants before this one whose sub-agents are in view.
    pub former: Vec<huddlemux_core::connection::Connection>,
    pub compare: Option<u64>,
    endings: Vec<Ending>,
    /// The name that a new chat got in this turn. The chat itself has it at the end.
    pub named: Option<(u64, String)>,
}
impl Aides {
    /// These rows, each with the turn it stood in, stand in this one now.
    pub(crate) fn moved(&mut self, rows: &[(u64, u64)], to: u64) {
        let sheet = self.open.as_mut();
        let sheet = sheet.filter(|s| rows.contains(&(s.turn, s.row.number)));
        if let Some(sheet) = sheet {
            sheet.turn = to
        }
    }
}

impl Sheet {
    pub(crate) fn new(turn: u64, row: Agent, source: Source) -> Self {
        Self {
            serial: number(),
            turn,
            row,
            source,
            docs: Vec::new(),
            cut: false,
            sealed: false,
            remote_task: None,
            own_task: None,
            spoke: false,
            task_open: false,
            follow: true,
            offset: 0.,
            shown: SHOWN,
            choosing: false,
            far: Default::default(),
        }
    }
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }
    pub(crate) fn assignment(&self) -> Option<&str> {
        self.row.assignment().or(self.remote_task.as_deref())
    }
    /// When the original task was withheld the first visible user entry
    /// may already be a follow-up. Match an explicit copy before deduplicating.
    pub(crate) fn recorded_assignment(&self) -> bool {
        self.docs.first().is_some_and(|d| {
            d.user
                && (!self.sealed
                    || self
                        .assignment()
                        .is_some_and(|task| task.trim() == d.raw.trim()))
        })
    }
    /// It is the one of this row. A row may learn its name only later.
    fn is(&self, turn: u64, row: &Agent) -> bool {
        match (self.row.id(), row.id()) {
            ("", _) | (_, "") => self.turn == turn && self.row.number == row.number,
            (own, id) => own == id,
        }
    }
    pub(crate) fn hear(&mut self, seen: &Seen, chat: &Chat) {
        let Seen::News {
            anew,
            entries,
            cut,
            sealed,
        } = seen
        else {
            self.source = match (self.source, self.row.status.live()) {
                (Source::Waits | Source::Yet, true) => Source::Yet,
                (Source::Waits | Source::Yet, false) => Source::None(LOST),
                (known, _) => known,
            };
            return;
        };
        if *anew {
            self.anew()
        }
        (self.source, self.cut, self.sealed) = (Source::Log, *cut, *sealed);
        for entry in entries {
            if entry.user {
                self.over();
                self.docs.extend(past::message(entry.clone()))
            } else if let Some(part) = self.without_task(&entry.part) {
                self.answer(chat, entry.at).told(&part, moment(entry.at))
            }
        }
        self.settle()
    }
    /// Forgets the story, before it is told once more.
    pub(crate) fn anew(&mut self) {
        self.docs.clear();
        (self.own_task, self.spoke) = (None, false)
    }
    /// Takes the task out of the first words of one whose task nobody can read. What is left
    /// belongs to the story.
    fn without_task<'a>(&mut self, part: &'a Part) -> Option<Cow<'a, Part>> {
        let (Part::Text(words) | Part::Remark(words)) = part else {
            return Some(Cow::Borrowed(part));
        };
        let first = !std::mem::replace(&mut self.spoke, true);
        let Some((task, rest)) = codex_crew::task(words).filter(|_| first && self.sealed) else {
            return Some(Cow::Borrowed(part));
        };
        self.own_task = Some(task.to_owned());
        let rest = (!rest.is_empty()).then(|| rest.to_owned())?;
        Some(Cow::Owned(match part {
            Part::Text(_) => Part::Text(rest),
            _ => Part::Remark(rest),
        }))
    }
    /// The answer that is being written.
    fn answer(&mut self, chat: &Chat, at: Option<i64>) -> &mut Doc {
        if self.docs.last().is_none_or(|d| d.user) {
            let id = number();
            let none = String::new();
            let mut turn = Attempt::queued(id, id, chat.connection, none, at, None);
            turn.start = moment(at);
            let mut doc = Doc::new(false, String::new());
            doc.attempt = Some(Box::new(turn));
            self.docs.push(doc)
        }
        self.docs.last_mut().expect("just pushed")
    }
    /// A step that has no result now gets none.
    fn over(&mut self) {
        let last = self.docs.last_mut().and_then(|d| d.attempt.as_mut());
        if let Some(turn) = last {
            turn.finish(false, false, false)
        }
    }
    fn settle(&mut self) {
        if !self.row.status.live() {
            self.over()
        }
    }
    /// What it said last, for the clipboard.
    fn said(&self) -> String {
        let mut answers = self.docs.iter().rev().filter(|d| !d.user);
        answers.next().map_or(String::new(), |d| d.ending())
    }
}

/// Reads the log of one sub-agent beside the window, for as long as the sheet is open.
struct Asked {
    store: data::Store,
    chat: Chat,
    id: String,
    tab: u64,
    serial: u64,
}
impl Hash for Asked {
    fn hash<H: Hasher>(&self, h: &mut H) {
        (self.tab, self.serial, &self.id, &self.chat.id).hash(h)
    }
}
struct Reading {
    asked: Arc<Asked>,
    log: Option<aide::Aide>,
    /// Something was told already.
    told: bool,
    anew: bool,
}
impl Reading {
    fn find(&self) -> Option<aide::Aide> {
        let asked = &self.asked;
        let guard = asked.store.lock().ok()?;
        let path = aide::find(guard.as_ref()?, &asked.chat, &asked.id);
        drop(guard);
        aide::Aide::open(&path?, &asked.chat).ok()
    }
    /// None when there is nothing to tell.
    fn look(&mut self) -> Option<Seen> {
        if self.log.is_none() {
            self.log = self.find()
        }
        let first = !std::mem::replace(&mut self.told, true);
        let Some(log) = &mut self.log else {
            return Some(Seen::Nothing);
        };
        // The log may be moved just now. The next look will tell.
        let mut entries = match log.read().unwrap_or(Look::Same) {
            Look::Same => return first.then_some(Seen::Nothing),
            Look::News(entries) => entries,
            Look::Anew => {
                (self.log, self.anew) = (None, true);
                return None;
            }
        };
        for entry in &mut entries {
            old::unpack(&mut entry.sent)
        }
        Some(Seen::News {
            anew: std::mem::take(&mut self.anew),
            entries,
            cut: log.cut(),
            sealed: log.sealed(),
        })
    }
}
fn told(asked: &Arc<Asked>) -> impl Stream<Item = Msg> + use<> {
    let reading = Reading {
        asked: asked.clone(),
        log: None,
        told: false,
        // The sheet may show what was read before the chat had its name.
        anew: true,
    };
    stream::unfold(reading, |mut reading| async move {
        loop {
            if reading.told {
                let there = reading.log.is_some();
                tokio::time::sleep(if there { PULSE } else { AGAIN }).await
            }
            let look = move || {
                let seen = reading.look();
                (reading, seen)
            };
            let seen;
            (reading, seen) = tokio::task::spawn_blocking(look).await.ok()?;
            if let Some(seen) = seen {
                let asked = &reading.asked;
                let told = Act::Told(asked.tab, asked.serial, Arc::new(seen));
                return Some((told.into(), reading));
            }
        }
    })
}

impl Tab {
    /// The part that was pressed stays under the pointer: in the sheet, if one is open.
    pub(crate) fn stand(&mut self) {
        match &mut self.aides.open {
            Some(sheet) => sheet.follow = false,
            None => self.follow = false,
        }
    }
    fn aide(&self, turn: u64, number: u64) -> Option<&Agent> {
        let mut turns = self.docs.iter().filter_map(|d| d.attempt.as_deref());
        let turn = turns.find(|a| a.id == turn)?;
        turn.agents.iter().find(|a| a.number == number)
    }
    /// The turn with the row of the sheet, and which of its rows that is.
    pub(crate) fn beside_aide(&self) -> Option<(&Attempt, usize)> {
        let sheet = self.aides.open.as_ref()?;
        let mut turns = self.docs.iter().rev().filter_map(|d| d.attempt.as_deref());
        turns.find_map(|a| Some((a, a.agents.iter().position(|row| sheet.is(a.id, row))?)))
    }
    pub(crate) fn has_aides(&self) -> bool {
        self.last_aide().is_some()
    }
    fn last_aide(&self) -> Option<(u64, u64)> {
        let turns = self.docs.iter().rev().filter_map(|d| d.attempt.as_deref());
        let a = turns.into_iter().find(|a| !a.agents.is_empty())?;
        let works = a.agents.iter().find(|row| row.status == Status::Running);
        let row = works.or(a.agents.last())?;
        Some((a.id, row.number))
    }
    /// The assistant of this window runs it, and can be told to end only this one.
    pub(crate) fn may_stop(&self, turn: u64, row: &Agent) -> bool {
        let ours = match &self.ssh {
            Some(s) => {
                let told = self.busy && turn == self.turn;
                s.hears && !s.lost && (told || s.keeps_crew())
            }
            None => self.worker.is_some() && !row.handle().is_empty(),
        };
        let ours = ours && !self.shows_crew(turn);
        // One of a workflow ends with the whole of it.
        let alone = row.flow().is_empty();
        ours && alone && self.chat.connection.subscription() && row.bound()
    }
    /// The other computer does not say what it calls its sub-agents.
    fn name_of(&self, row: &Agent) -> String {
        match self.ssh {
            Some(_) => format!("#{}", row.number),
            None => row.handle().to_owned(),
        }
    }
    pub(crate) fn stopping(&self, row: &Agent) -> bool {
        let name = self.name_of(row);
        self.aides.endings.iter().any(|e| e.id == name)
    }
    /// The chat for the search of a log, by the name it has got in the turn that runs.
    fn named_chat(&self) -> Chat {
        let mut chat = self.chat.clone();
        let now = |named: &&(u64, String)| self.busy && named.0 == self.turn;
        if let Some((_, id)) = self.aides.named.as_ref().filter(now) {
            chat.id = Some(id.clone())
        }
        chat
    }
    /// Whose log is to be read here, and for which sheet.
    fn reads_aide(&self, store: &data::Store) -> Option<Asked> {
        let sheet = self.aides.open.as_ref().filter(|_| self.ssh.is_none())?;
        let waits = !matches!(sheet.source, Source::None(_)) && !sheet.row.id().is_empty();
        waits.then(|| Asked {
            store: store.clone(),
            chat: aide::kept_by(&self.named_chat(), sheet.row.by),
            id: sheet.row.id().to_owned(),
            tab: self.id,
            serial: sheet.serial,
        })
    }
    /// Takes over how the rows stand now. Gives what is to be said of those that the user
    /// has stopped, and whether it is bad news.
    fn follow_aides(&mut self) -> Vec<(bool, String)> {
        if let Some((a, i)) = self.beside_aide() {
            let (turn, row) = (a.id, a.agents[i].clone());
            if let Some(sheet) = &mut self.aides.open {
                (sheet.turn, sheet.row) = (turn, row);
                sheet.settle()
            }
        }
        let mut told = Vec::new();
        let turns = self.docs.iter().rev().filter_map(|d| d.attempt.as_deref());
        let rows = || turns.clone().flat_map(|a| &a.agents);
        self.aides.endings.retain(|e| {
            // Of a chat that shows other messages now there is nothing to say.
            let there = e.id.strip_prefix('#').and_then(|n| n.parse::<u64>().ok());
            let named = |row: &&Agent| match there {
                Some(n) => row.number == n,
                None => row.id() == e.id,
            };
            let Some(row) = rows().find(named) else {
                return false;
            };
            let words = match row.status {
                status if status.live() => return true,
                Status::Stopped => "Durduruldu",
                Status::Lost => "Asistanın bağlantısı kapandı, alt ajan da onunla bitti",
                _ => "Durdurmadan önce kendisi bitmişti",
            };
            let words = format!("{words}: {}", e.title);
            told.push((row.status == Status::Lost, words));
            false
        });
        told
    }
}

impl App {
    /// A press on a row opens the sheet. An older Ortak on the other computer cannot tell
    /// what goes into it: there the row unfolds as before.
    pub(crate) fn reads_aides(&self) -> bool {
        match &self.current().ssh {
            None => true,
            Some(_) => self.ssh_link().is_some_and(|l| l.knows(aide_op())),
        }
    }
    pub(crate) fn aide_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(turn, number) => return self.open_aide(turn, number, true),
            Act::Pick(turn, number) => return self.open_aide(turn, number, false),
            Act::Last => match self.current().last_aide() {
                Some((turn, number)) if self.reads_aides() => {
                    self.show_chat();
                    return self.open_aide(turn, number, true);
                }
                Some(_) => return self.update(Msg::AgentList(0)),
                None => return self.toast(Toast::new(format!("{NONE}."))),
            },
            Act::Compare(id) => {
                let t = self.tab();
                t.follow = false;
                t.aides.compare = (t.aides.compare != Some(id)).then_some(id);
            }
            Act::Pin => {
                let aides = &mut self.tab().aides;
                aides.pinned = !aides.pinned;
                if let Some(sheet) = &mut aides.open {
                    sheet.choosing = false;
                    return operation::scroll_to(
                        LIST,
                        AbsoluteOffset {
                            x: 0.,
                            y: sheet.offset,
                        },
                    );
                }
            }
            Act::Branch(number) => self.tab().aides.roster.toggle(number),
            Act::Search(query) => {
                self.tab().aides.roster.query = query;
                return operation::snap_to(ROSTER, operation::RelativeOffset { x: 0., y: 0. });
            }
            Act::Filter(filter) => {
                let mut roster = std::mem::take(&mut self.tab().aides.roster);
                if let Some((turn, _)) = self.current().beside_aide() {
                    roster.select(&turn.agents, filter);
                }
                self.tab().aides.roster = roster;
                return operation::snap_to(ROSTER, operation::RelativeOffset { x: 0., y: 0. });
            }
            Act::Done(turn) => flip(&mut self.tab().aides.done, turn),
            Act::Former(conn) => flip(&mut self.tab().aides.former, conn),
            Act::Roster => {
                self.on_sheet(|sheet| sheet.choosing = !sheet.choosing);
                if self
                    .current()
                    .aides
                    .open
                    .as_ref()
                    .is_some_and(|s| s.choosing)
                {
                    return self.position_roster();
                }
            }
            Act::Go(on) => {
                let next = self.current().beside_aide().and_then(|(a, i)| {
                    let next = if on { i + 1 } else { i.checked_sub(1)? };
                    Some((a.id, a.agents.get(next)?.number))
                });
                if let Some((turn, number)) = next {
                    return self.open_aide(turn, number, true);
                }
            }
            Act::Told(tab, serial, seen) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab)
                    && let Some(sheet) = t.aides.open.as_mut().filter(|s| s.serial == serial)
                {
                    sheet.hear(&seen, &t.chat)
                }
            }
            Act::Beat => {}
            Act::Scrolled(left) => self.on_sheet(|sheet| {
                sheet.follow = left <= NEAR;
                sheet.offset = left;
            }),
            Act::Assignment => {
                self.tab().stand();
                self.on_sheet(|sheet| sheet.task_open = !sheet.task_open)
            }
            Act::Whole(i) => {
                self.tab().stand();
                self.on_sheet(|sheet| {
                    if let Some(d) = sheet.docs.get_mut(i) {
                        d.open = !d.open
                    }
                })
            }
            Act::More => {
                self.tab().stand();
                self.on_sheet(|sheet| sheet.shown += SHOWN)
            }
            Act::Code(i, j) => {
                let sheet = self.current().aides.open.as_ref();
                let code = sheet.and_then(|s| Some(s.docs.get(i)?.code(j)?.1.to_owned()));
                return code.map_or(Task::none(), |code| self.update(Msg::CopyText(code)));
            }
            Act::Copy => {
                let said = self.current().aides.open.as_ref().map(|s| s.said());
                return said.map_or(Task::none(), |said| self.update(Msg::CopyText(said)));
            }
            Act::Stop => return self.stop_aide(),
            Act::Late(tab, id) => {
                let t = self.tabs.iter_mut().find(|t| t.id == tab);
                let late = |e: &Ending| e.id == id && e.at.elapsed() >= ENDS;
                let ending = t.and_then(|t| {
                    let all = &mut t.aides.endings;
                    all.iter().position(late).map(|i| all.remove(i))
                });
                if let Some(e) = ending {
                    let words = format!("Durdurulamadı, çalışmaya devam ediyor: {}", e.title);
                    return self.toast(Toast::error(words));
                }
            }
            Act::Leave => self.tab().aides.open = None,
        }
        Task::none()
    }
    fn on_sheet(&mut self, change: impl FnOnce(&mut Sheet)) {
        if let Some(sheet) = &mut self.tab().aides.open {
            change(sheet)
        }
    }
    fn position_roster(&self) -> Task<Msg> {
        let Some((turn, i)) = self
            .current()
            .beside_aide()
            .filter(|(turn, _)| turn.agents.len() > 1)
        else {
            return Task::none();
        };
        let aides = &self.current().aides;
        let open = aides.done.contains(&turn.id);
        let (rows, _) = aides.roster.list(&turn.agents, i, open);
        let index = rows.iter().position(|&(index, _)| index == i).unwrap_or(0);
        let at = operation::RelativeOffset {
            x: 0.,
            y: index as f32 / rows.len().saturating_sub(1).max(1) as f32,
        };
        operation::snap_to(ROSTER, at)
    }
    fn open_aide(&mut self, turn: u64, number: u64, reveal: bool) -> Task<Msg> {
        let t = self.current();
        let Some(row) = t.aide(turn, number).cloned() else {
            return Task::none();
        };
        if t.aides
            .open
            .as_ref()
            .is_some_and(|sheet| sheet.is(turn, &row))
        {
            self.on_sheet(|s| s.choosing = false);
            return Task::none();
        }
        let keeps = t.chat.connection.subscription()
            && !matches!(t.chat.connection.provider(), Provider::Acp(_));
        let source = match &t.ssh {
            Some(_) if !t.tells_aides(turn) && row.alias().is_none() => Source::None(EARLIER),
            _ if !keeps => Source::None(UNKEPT),
            None if row.id().is_empty() && !row.status.live() => Source::None(LOST),
            None if row.id().is_empty() => Source::Yet,
            _ => Source::Waits,
        };
        if t.aides.open.as_ref().is_none_or(|sheet| sheet.turn != turn) {
            self.tab().aides.roster = Default::default();
        }
        self.tab().aides.open = Some(Box::new(Sheet::new(turn, row, source)));
        // The one before may have been scrolled. Counted from the end, this is the end.
        let end = AbsoluteOffset { x: 0., y: 0. };
        let reset = operation::scroll_to(LIST, end);
        if reveal {
            Task::batch([reset, self.position_roster()])
        } else {
            reset
        }
    }
    fn stop_aide(&mut self) -> Task<Msg> {
        let t = self.tab();
        let Some(sheet) = &t.aides.open else {
            return Task::none();
        };
        if !t.may_stop(sheet.turn, &sheet.row) || t.stopping(&sheet.row) {
            return Task::none();
        }
        let (tab, id, number) = (t.id, t.name_of(&sheet.row), sheet.row.number);
        let title = sheet.row.name().into_owned();
        if let Some(worker) = &t.worker {
            worker.end(id.clone())
        }
        let far = t.ssh.is_some();
        t.aides.endings.push(Ending {
            id: id.clone(),
            title,
            at: Instant::now(),
        });
        let late = move |()| Act::Late(tab, id.clone()).into();
        let late = Task::perform(async { tokio::time::sleep(ENDS).await }, late);
        match far {
            true => Task::batch([self.far_ends_agent(tab, number), late]),
            false => late,
        }
    }
    /// The rows of the chats go on; the sheets go with them.
    pub(crate) fn follow_aides(&mut self) -> Task<Msg> {
        let told = self.tabs.iter_mut().flat_map(Tab::follow_aides);
        let (bad, words): (Vec<_>, Vec<_>) = told.unzip();
        if words.is_empty() {
            return Task::none();
        }
        // Several can end in the same moment, and only one message is shown at a time.
        let words = words.join("\n");
        self.toast(match bad.contains(&true) {
            true => Toast::error(words),
            false => Toast::new(words),
        })
    }
    /// The logs of the sheets that are open.
    pub(crate) fn aides(&self) -> Subscription<Msg> {
        let logs = self.tabs.iter().filter_map(|t| t.reads_aide(&self.store));
        let logs = logs.map(|asked| Subscription::run_with(Arc::new(asked), told));
        let open = self.current().aides.open.as_ref();
        let beat = open
            .filter(|s| s.row.status.live())
            .map(|_| iced::time::every(Duration::from_secs(1)).map(|_| Act::Beat.into()));
        Subscription::batch(logs.chain(beat))
    }
}
/// The operation of the bridge that this needs.
fn aide_op() -> &'static str {
    huddlemux_core::remote::bridge::aide::FEATURE
}

#[cfg(test)]
mod tests;
