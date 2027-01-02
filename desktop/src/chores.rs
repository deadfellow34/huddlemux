//! Commands that the assistant of a chat runs in the background, such as a server: a part of
//! the panel at the right and a line over the message box, also while it goes on with its
//! answer. They end with the assistant's process, so with the chat. Some assistants go on by
//! themselves when one is done. The assistant can be on another computer (`ssh::own`).
use crate::{
    app::{App, Doc, Msg, Tab},
    details, server,
    story::{hint::named, pressed},
    theme::Ink,
    turn::{Attempt, Phase},
    view::{El, glyph, small},
    worker::{Command, Input, Message},
};
use huddlemux_core::{
    agents::Agent, archive::follow::News, catalog::Catalog, chores::Chore, connection::Connection,
    time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{Column, column, container, row},
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
mod end;
mod line;
pub(crate) mod look;
mod pages;
#[cfg(test)]
mod tests;

/// How long the button says that the command is being ended.
const ENDS: Duration = Duration::from_secs(10);
const WHY: &str = "Asistan bu komutları arkada çalıştırıyor. Sohbet kapanınca durur.";
const THERE: &str = "Asistan bu komutları diğer bilgisayarda, arkada çalıştırıyor.";
/// Over an answer that nobody has asked for.
const OWN: &str = "Arkadaki iş bitince asistan kendisi devam etti";
/// Codex begins such an answer only as long as it works on a goal.
const GOAL: &str = "Asistan hedefi için kendisi devam etti";
fn why_own(connection: Connection) -> &'static str {
    match connection {
        Connection::Codex => GOAL,
        _ => OWN,
    }
}
/// The same over a turn in which only a sub-agent asked for something.
const ASKED: &str = "Arkada çalışan alt ajan izin istedi";
/// What stands over a turn that nobody has asked for.
pub(crate) fn begun_by(d: &Doc, a: &Attempt) -> Option<&'static str> {
    let silent = d.raw.is_empty() && a.steps.iter().all(|s| s.status == "Reddedildi");
    // Before the end words may still come. It can also end before anything has come at all.
    let refused = a.end.is_some() && !a.steps.is_empty();
    let asked = silent && (refused || a.status == Phase::Approval);
    match asked {
        _ if !a.own => None,
        true => Some(ASKED),
        false => Some(why_own(a.connection)),
    }
}

#[derive(Clone, Debug)]
pub enum Act {
    /// Ends this one, or asks first.
    End(String),
    EndNow(String),
    /// It was not meant to end.
    Keep,
    /// Opens the panel at the part that lists them.
    Show,
    /// The page that this one shows, by its chat.
    Page(u64, String, String),
    /// All of this one, and what it prints.
    Look(String),
    /// What was read for the window with this number.
    Seen(u64, u64, Arc<look::Seen>),
    CopyCommand,
    CopyOutput,
    Leave,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Chore(act)
    }
}
#[derive(Default)]
pub(crate) struct Chores {
    rows: Vec<Chore>,
    /// The user has just ended this one.
    ending: Option<(String, Instant)>,
    /// The one that the user looks at.
    look: Option<Box<look::Open>>,
    /// The one that the user was asked about, before it ends.
    asks: Option<String>,
    /// The pages that servers among them show.
    pages: HashMap<String, String>,
}
/// Another sign than the one of the tasks of a project.
pub(crate) const SIGN: &str = "pulse";
fn since(at: Instant) -> String {
    match at.elapsed().as_secs() / 60 {
        0 => "yeni başladı".into(),
        n @ 1..60 => format!("{n} dakikadır"),
        n => format!("{} saattir", n / 60),
    }
}
pub(crate) fn many(n: usize) -> String {
    format!("{n} komut arkada çalışıyor")
}

/// The sub-agents that a new message takes along, and how their list was shown.
#[derive(Default)]
pub(crate) struct Leaving {
    rows: Vec<Agent>,
    shown: Option<(bool, Option<u64>)>,
}
impl Leaving {
    /// They stand in the turn of that message from now on.
    pub(crate) fn join(self, doc: &mut Doc) {
        if self.rows.is_empty() {
            return;
        }
        doc.agents(self.rows);
        if let (Some(a), Some(shown)) = (&mut doc.attempt, self.shown) {
            (a.roster_open, a.selected) = shown
        }
    }
}

impl Tab {
    /// Without a worker, here or there, nobody is left who would run them.
    pub(crate) fn chores(&self) -> &[Chore] {
        let runs = match &self.ssh {
            Some(s) => s.tells_of_commands(self.busy),
            None => self.worker.is_some(),
        };
        if runs { &self.chores.rows } else { &[] }
    }
    pub(crate) fn left_running(&mut self, rows: Vec<Chore>) {
        let runs = |id: &String| rows.iter().any(|c| c.id == *id);
        self.chores.ending = self.chores.ending.take().filter(|(id, _)| runs(id));
        self.chores.asks = self.chores.asks.take().filter(runs);
        self.chores.pages.retain(|id, _| runs(id));
        if let Some(look) = &mut self.chores.look {
            look.follow(&rows)
        }
        self.chores.rows = rows
    }
    /// The last turn, and those before it back to the one that the user asked for. All
    /// share one list of sub-agents.
    pub(crate) fn own_chain(&self) -> impl Iterator<Item = &Attempt> {
        let mut over = false;
        let all = self.docs.iter().rev().take_while(|d| !d.user);
        let all = all.filter_map(|d| d.attempt.as_deref());
        all.take_while(move |a| !std::mem::replace(&mut over, !a.own))
    }
    pub(crate) fn crews(&mut self) -> impl Iterator<Item = &mut Attempt> {
        let mut over = false;
        let all = self.docs.iter_mut().rev().take_while(|d| !d.user);
        let all = all.filter_map(|d| d.attempt.as_deref_mut());
        all.take_while(move |a| !std::mem::replace(&mut over, !a.own))
    }
    /// A new message begins. What still works for this window goes on beside it; of what
    /// works anywhere else nobody will hear any more.
    pub(crate) fn crew_leaves(&mut self) -> Leaving {
        let ours = match &self.ssh {
            Some(s) => s.keeps_crew(),
            None => self.worker.is_some(),
        };
        let ours = ours && self.log.is_none();
        let (mut leaving, mut moved) = (Leaving::default(), Vec::new());
        for a in self.crews() {
            if !ours {
                // What a command has started goes on, and is found again for this message.
                a.agents.retain(|row| !(row.outside && row.status.live()));
                a.agents.iter_mut().for_each(Agent::lost);
                continue;
            }
            let all = std::mem::take(&mut a.agents).into_iter();
            let (live, over): (Vec<_>, _) = all.partition(|row| row.status.live());
            a.agents = over;
            if !live.is_empty() {
                leaving.shown.get_or_insert((a.roster_open, a.selected));
                moved.extend(live.iter().map(|row| (a.id, row.number)));
                leaving.rows.extend(live)
            }
        }
        leaving.rows.sort_by_key(|row| row.number);
        self.aides.moved(&moved, self.turn);
        leaving
    }
    /// The worker did not know yet that a new message took some of these rows along. One
    /// that had ended by then stays in the turn before.
    fn stayed(&mut self, after: usize, rows: &mut Vec<Agent>) {
        let later = self.docs[after + 1..].iter();
        let mut turns = later.filter_map(|d| Some(d.attempt.as_ref()?.id));
        // A terminal counts its sub-agents by itself.
        let there = turns.find(|turn| self.shows_crew(*turn));
        let later = self.docs[after + 1..].iter_mut();
        let turns = later.filter_map(|d| d.attempt.as_mut());
        for a in turns.filter(|a| Some(a.id) != there) {
            rows.retain(|row| {
                let same = |a: &Agent| a.number == row.number && ["", row.id()].contains(&a.id());
                let Some(k) = a.agents.iter().position(same) else {
                    return true;
                };
                match row.status.live() {
                    true => a.agents[k] = row.clone(),
                    false => drop(a.agents.remove(k)),
                }
                !row.status.live()
            })
        }
    }
    /// The list of sub-agents. Each stays with the turn that has begun it, until a message
    /// takes it along.
    pub(crate) fn crewed(&mut self, turn: u64, rows: Vec<Agent>) {
        self.share_crew(turn, rows);
        if let Some(a) = self.turn(turn).filter(|a| a.end.is_none()) {
            a.heard();
        }
    }
    /// The same without a sign of life of the turn.
    pub(crate) fn share_crew(&mut self, turn: u64, mut rows: Vec<Agent>) {
        let of = |d: &Doc| d.attempt.as_ref().is_some_and(|a| a.id == turn);
        let found = self.docs.iter().rposition(of);
        // Nothing stayed of the last turn when only a permission was asked for in it.
        let left_out = || {
            let before = |d: &Doc| d.attempt.as_ref().is_some_and(|a| a.id < turn);
            let last = self.docs.iter().rposition(before);
            last.filter(|_| turn == self.turn)
        };
        let Some(last) = found.or_else(left_out) else {
            return;
        };
        self.stayed(last, &mut rows);
        let mut first = last;
        while first > 0
            && let Some(a) = &self.docs[first].attempt
            && a.own
            && self.docs[first - 1].attempt.is_some()
        {
            first -= 1
        }
        for d in &mut self.docs[first..last] {
            let known = d.attempt.as_ref().map_or(&[][..], |a| &a.agents);
            let known: Vec<_> = known.iter().map(|a| a.number).collect();
            let (own, rest) = rows.into_iter().partition(|r| known.contains(&r.number));
            rows = rest;
            if !known.is_empty() {
                d.agents(own)
            }
        }
        self.docs[last].agents(rows)
    }
    /// What came to the log is from the assistant of this window, which goes on by itself.
    /// Whoever writes in a terminal begins with a message.
    pub(crate) fn wrote_itself(&self, news: &News) -> bool {
        let ours = self.worker.as_ref().is_some_and(|w| w.attends());
        ours && !self.outgrown && !self.runs_there() && !news.fresh.iter().any(|e| e.user)
    }
    /// The assistant has begun to answer without a message. That is shown as a turn. False
    /// when it has to wait; the worker tells again.
    pub(crate) fn listen(&mut self, catalog: &Arc<Catalog>) -> bool {
        if self.own_waits() || self.outgrown || self.worker.is_none() {
            return false;
        }
        self.leave_terminal();
        self.begin_own();
        self.arm_own();
        let input = Input {
            chat: self.chat.clone(),
            turn: self.turn,
            cmd: Command::Listen,
            outgrown: false,
            catalog: catalog.clone(),
        };
        let asked = self.worker.as_ref().map(|worker| worker.run(input));
        if !matches!(asked, Some(Ok(()))) {
            self.busy = false;
            self.start = None;
            if let Some(a) = self.attempt() {
                a.finish(true, false, false)
            }
            self.response = None
        }
        true
    }
    /// What the assistant says by itself has to wait for something else in the chat.
    pub(crate) fn own_waits(&self) -> bool {
        self.busy || self.loading || self.transfer.is_some() || self.approval.is_some()
    }
    /// A turn that nobody has asked for begins.
    pub(crate) fn begin_own(&mut self) {
        // Its sub-agents go on, and stay where they stand.
        let crews: Vec<_> = self
            .crews()
            .map(|a| std::mem::take(&mut a.agents))
            .collect();
        self.turn += 1;
        self.busy = true;
        self.streaming = false;
        self.start = Some(Instant::now());
        self.notice.clear();
        self.begin_turn(Message::default(), Some(self.turn), Some(time::now()));
        if let Some(a) = self.attempt() {
            a.own = true
        }
        let before = self.crews().skip(1);
        before.zip(crews).for_each(|(a, rows)| a.agents = rows);
    }
    /// The turn has ended well, but in it a sub-agent only asked for a permission and nothing
    /// was said. No empty answer stays of that. True when it was such a turn.
    pub(crate) fn leave_silent_out(&mut self) -> bool {
        let silent = |d: &Doc| {
            let a = d.attempt.as_ref();
            a.is_some_and(|a| {
                let ours = a.own && a.id == self.turn;
                let well = a.failure.is_none() && a.refusal.is_none();
                ours && well && a.steps.is_empty() && a.plan.is_empty()
            }) && d.raw.is_empty()
                && d.pieces.is_empty()
        };
        if self.cancelled || self.response.is_none() || !self.docs.last().is_some_and(silent) {
            return false;
        }
        let agents = self.docs.pop().and_then(|d| d.attempt).map(|a| a.agents);
        if let Some(a) = self.crews().next() {
            a.agents.extend(agents.unwrap_or_default())
        }
        self.reflow();
        self.response = None;
        // What waits in the queue may go. The worker of this window counts on, the host does
        // not know these numbers.
        self.followups.ready = true;
        self.turn -= u64::from(self.ssh.is_some());
        true
    }
    /// There was nothing to hear: the chat is as it was before `begin_own`.
    pub(crate) fn take_own_back(&mut self) {
        let empty = |d: &Doc| {
            let a = d.attempt.as_ref();
            a.is_some_and(|a| a.own && a.id == self.turn) && d.raw.is_empty()
        };
        if !self.busy || !self.docs.last().is_some_and(empty) {
            return;
        }
        self.docs.pop();
        self.reflow();
        self.turn -= 1;
        (self.busy, self.start, self.response) = (false, None, None);
        // A stop that was asked for meanwhile has nothing left to end.
        if std::mem::take(&mut self.cancelled) {
            self.notice.clear();
            self.state.phase.clear()
        }
    }
}

impl App {
    pub(crate) fn chore_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::End(id) => self.chore_end(id),
            Act::EndNow(id) => self.chore_ends(id),
            Act::Keep => {
                self.tab().chores.asks = None;
                Task::none()
            }
            Act::Show => {
                let open = self.detail_act(details::Act::Open);
                Task::batch([open, self.reveal_part("chores")])
            }
            Act::Page(tab, id, url) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                    t.shows_page(id, url)
                }
                Task::none()
            }
            Act::Look(id) => self.look_at_chore(&id),
            Act::Seen(tab, serial, seen) => {
                self.chore_seen(tab, serial, &seen);
                Task::none()
            }
            Act::CopyCommand => self.chore_copy(false),
            Act::CopyOutput => self.chore_copy(true),
            Act::Leave => {
                self.tab().leaves_chore();
                Task::none()
            }
        }
    }
    /// The part of the panel.
    pub(crate) fn chores_part(&self, c: Ink) -> Option<El<'_>> {
        let all = self.current().chores();
        if all.is_empty() {
            return None;
        }
        let dir = self.chat_dir();
        let rows = all.iter().map(|chore| {
            let title: El = match chore.title.is_empty() {
                true => small(many(1), c.fg),
                false => crate::fit::own(named(&chore.title, &dir))
                    .size(13.)
                    .color(c.fg)
                    .width(Fill)
                    .into(),
            };
            let state = self.current().flow_state(chore);
            let words = column![
                title,
                small(since(chore.since), c.muted),
                state.map(|state| small(state, c.muted))
            ];
            let arrow = glyph("next", c.muted, 12.);
            let words = row![words.spacing(2).width(Fill), arrow].align_y(Center);
            let words = pressed(words, 4., Act::Look(chore.id.clone()).into());
            let row = row![container(words).width(Fill), self.end_button(chore, false)];
            let page = self.current().page_of(chore);
            let page = page.map(|url| server::button(&chore.id, url, true));
            let asks = self.end_question(chore, true, c);
            column![row.spacing(10).align_y(Center), page, asks]
                .spacing(6)
                .into()
        });
        let rows = Column::with_children(rows).spacing(4);
        let count = small(all.len().to_string(), c.muted);
        let why = if self.current().ssh.is_some() {
            THERE
        } else {
            WHY
        };
        let body = column![rows, small(why, c.muted)].spacing(10);
        self.details_section("chores", "Arkada çalışanlar", Some(count), body, c)
    }
}
