//! A chat goes on with another assistant. Session IDs of a provider never cross to
//! another one, only what the user picked from the messages.
mod files;
mod form;
mod former;
mod queue;
pub(crate) use former::Former;
pub(crate) use queue::FEATURE as QUEUE_HANDOFF;

use crate::{
    app::{App, Doc, Msg, Tab, focus},
    branch::Start,
};
use huddlemux_core::{
    accounts::Account,
    agents::Agent,
    chat::Chat,
    connection::Connection,
    handoff::{Topic, Transfer},
};
use iced::Task;
use std::{borrow::Cow, path::PathBuf};

/// Who goes on with a chat. Without an account it is the one that this assistant had in the
/// chat last, or that a new chat with it gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Aim {
    pub to: Connection,
    pub account: Option<Account>,
}
impl From<Connection> for Aim {
    fn from(to: Connection) -> Self {
        Self { to, account: None }
    }
}
impl Aim {
    /// Whether this chat is one of theirs.
    pub(crate) fn has(&self, chat: &Chat) -> bool {
        chat.connection == self.to && self.account.is_none_or(|account| account == chat.account)
    }
}

/// The source is a local notes key, never part of the text sent to the model.
pub(crate) struct Continuation {
    pub(crate) from: Connection,
    /// The account of the assistant that was left.
    pub(crate) account: Account,
    pub(crate) source: Option<String>,
    pub(crate) through: usize,
    /// Only previously shared quotes may travel again. The full prior transcript
    /// remains visible, even if some of its rows were excluded during review.
    pub(crate) shared: Vec<huddlemux_core::handoff::Excerpt>,
    sessions: Vec<Resume>,
    delta: Option<Delta>,
    /// Messages offered in full from this tab. An excerpt inherited from another handoff
    /// never grants access to the rest of its source message.
    offered: Keys,
    /// See `Tab::changed_files`.
    files: Vec<String>,
}
type Keys = std::collections::HashSet<u64>;

impl Continuation {
    #[cfg(test)]
    pub(crate) fn blank(from: Connection, source: &str, through: usize) -> Self {
        Self {
            from,
            account: Account::USUAL,
            source: Some(source.into()),
            through,
            shared: Vec::new(),
            sessions: Vec::new(),
            delta: None,
            offered: Keys::new(),
            files: Vec::new(),
        }
    }
    fn is_from(&self, aim: Aim) -> bool {
        self.from == aim.to && aim.account.is_none_or(|account| account == self.account)
    }
    pub(crate) fn moves(&mut self, to: impl Fn(usize) -> usize) {
        self.through = to(self.through);
        for r in &mut self.sessions {
            r.through = to(r.through)
        }
    }
    #[cfg(test)]
    pub(crate) fn places(&self) -> impl Iterator<Item = usize> {
        let sessions = self.sessions.iter().map(|r| r.through);
        std::iter::once(self.through).chain(sessions)
    }
    /// The sessions whose messages stand in this tab, as the notes call them.
    pub(crate) fn keys(&self) -> impl Iterator<Item = String> {
        self.sessions.iter().filter_map(|r| match &r.remote {
            Some(s) => {
                let id = r.chat.id.as_deref()?;
                crate::ssh::list::note_key(&s.space, r.chat.connection, id)
            }
            None => crate::notes::key(&r.chat),
        })
    }
    /// The number by which this connection to `space` knows the chat under `key`.
    pub(crate) fn number(&self, key: &str, space: &str, generation: u64) -> Option<u64> {
        let live = |r: &&Resume| r.generation == Some(generation);
        self.sessions.iter().filter(live).find_map(|r| {
            let s = r
                .remote
                .as_ref()
                .filter(|s| s.space == space && s.key != 0)?;
            let own = crate::ssh::list::note_key(space, r.chat.connection, r.chat.id.as_deref()?);
            (own.as_deref() == Some(key)).then_some(s.key)
        })
    }
    /// The other computer has another address now, so its chats have other names.
    pub(crate) fn relocate(&mut self, old: &str, new: &str) {
        if let Some(source) = &mut self.source
            && let Some(chat) = source
                .strip_prefix(old)
                .filter(|rest| rest.starts_with('/'))
        {
            *source = format!("{new}{chat}")
        }
        for s in self.sessions.iter_mut().filter_map(|r| r.remote.as_mut()) {
            if let Some(space) = crate::ssh::moved::moved(&s.space, old, new) {
                s.space = space
            }
        }
    }
    /// The sessions of this computer among them.
    pub(crate) fn chats(&self) -> impl Iterator<Item = &Chat> {
        let here = self.sessions.iter().filter(|r| r.remote.is_none());
        here.map(|r| &r.chat)
    }
}

impl Tab {
    /// The chat of this computer that was here before another assistant was picked, as long as
    /// that one has heard nothing of it.
    pub(crate) fn before_change(&self) -> Option<&Chat> {
        let change = self.continuation.as_ref()?;
        let source = change.source.as_deref()?;
        let unheard = !self.busy && self.docs.len() == change.through;
        let mut before = change.sessions.iter().filter(|r| r.remote.is_none());
        before
            .find(|r| unheard && crate::notes::key(&r.chat).as_deref() == Some(source))
            .map(|r| &r.chat)
    }
}

/// One native session per assistant in this tab. Never send a provider
/// another provider's ID or use a handle on a different SSH connection.
struct Resume {
    chat: Chat,
    through: usize,
    generation: Option<u64>,
    remote: Option<Box<crate::ssh::Target>>,
}

impl Resume {
    fn remember(t: &Tab, generation: Option<u64>) -> Self {
        let mut chat = t.chat.clone();
        // A permission decision belongs to the active assistant.
        chat.mode = Default::default();
        chat.plan = false;
        let remote = t.ssh.as_ref().map(|s| {
            Box::new(crate::ssh::Target {
                space: s.space.clone(),
                key: s.key,
                revision: s.revision,
                queue_version: s.queue_version.clone(),
                steer_serial: s.steer_serial,
                terminal: s.terminal.clone(),
                uncertain: s.uncertain,
                modes: s.modes,
                frees: s.frees,
                ..Default::default()
            })
        });
        // It has not read what still waits to go along with its next message.
        let waits = t.carry.iter().flat_map(|p| &p.excerpts);
        let waits = waits.filter(|e| e.selected).filter_map(|e| e.source);
        let waits: std::collections::HashSet<_> = waits.collect();
        let unread = t.docs.iter().position(|d| waits.contains(&d.key));
        Self {
            chat,
            through: unread.unwrap_or(t.docs.len()),
            generation,
            remote,
        }
    }

    fn available(&mut self, app: &App, aim: Aim) -> bool {
        let (here, to) = (app.current(), aim.to);
        let space = self.remote.as_ref().map(|s| &s.space);
        if !aim.has(&self.chat)
            || self.chat.cwd != here.chat.cwd
            || space != here.ssh.as_ref().map(|s| &s.space)
            || app.tabs.iter().any(|t| {
                t.chat.connection == to
                    && t.chat.id == self.chat.id
                    && t.ssh.as_ref().map(|s| &s.space) == space
            })
        {
            return false;
        }
        let Some(s) = &mut self.remote else {
            return true;
        };
        let Some(link) = app.ssh_link() else {
            return false;
        };
        if self.generation != Some(link.generation) {
            // Handles may have been reassigned. Resolve only the original provider and ID.
            let row = link.rows.iter().find(|r| {
                r["provider"] == to.provider().bin()
                    && r["session"].as_str() == self.chat.id.as_deref()
            });
            **s = crate::ssh::Target {
                uncertain: s.uncertain,
                modes: link.knows("modes"),
                frees: link.knows(huddlemux_core::mode::AGENTS),
                ..crate::ssh::Target::listed(&s.space, row)
            };
        }
        s.key != 0
    }
}

/// What the form shows before a chat goes on with another assistant.
pub struct Change {
    pub plan: Transfer,
    /// See `Aim`.
    pub(crate) account: Option<Account>,
    /// See `Continuation`.
    offered: Keys,
    delta: Option<Delta>,
    /// Edit the outgoing selection without replacing the current session.
    review: bool,
    /// The new chat works in this folder, because the old one is gone.
    pub(crate) dir: Option<PathBuf>,
    /// The exact text that is added, instead of the messages.
    exact: bool,
    /// The new chat begins at an earlier message, with the same assistant (branch.rs).
    start: Option<Start>,
    /// The form has put the message that failed into the box.
    brought: bool,
    /// The picker awaits a separate decision about unsent follow-ups.
    waiting: Option<queue::Waiting>,
}
/// What happened since the last change of the assistant, for the form.
#[derive(Default, Clone)]
struct Delta {
    fresh: usize,
    repeated: usize,
    files: std::collections::BTreeSet<String>,
}
impl Delta {
    fn record_files(&mut self, d: &Doc) {
        self.files.extend(files::of(d).map(String::from))
    }
}
impl Change {
    /// The new chat takes the place of the open one.
    pub(crate) fn begins_instead(&self) -> bool {
        self.start.as_ref().is_some_and(|s| s.instead)
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Act {
    Continue(Connection),
    MoveQueue,
    LeaveQueue,
    Review,
    Source,
    /// Takes one message along, or leaves it.
    Toggle(usize),
    Group(Topic),
    Inspect(u64),
    All(bool),
    Exact(bool),
    /// Goes to the other assistant, with the messages or without.
    Go(bool),
}

impl Doc {
    /// What another assistant gets to read of a message.
    pub(crate) fn handed(&self) -> Cow<'_, str> {
        match self.proposal() {
            None => Cow::Borrowed(&self.raw),
            Some(plan) if self.raw.is_empty() => Cow::Borrowed(&plan.text),
            Some(plan) => Cow::Owned(format!("{}\n\n{}", self.raw, plan.text)),
        }
    }
}
/// How many of them have words. Nobody misses the others.
fn said<'a>(docs: impl Iterator<Item = &'a Doc>) -> usize {
    docs.filter(|d| !d.handed().trim().is_empty()).count()
}
impl Tab {
    /// Only an unanswered final quota failure is a draft. A partial response or a
    /// draft the user is editing takes precedence over the failed request.
    fn prepare_transcript(&mut self) -> (Delta, Vec<String>) {
        // Even a quota failure with no prose may already have changed files.
        // Keep their names before removing failed requests and tool events.
        let files = self.changed_files(self.docs.len());
        let mut delta = Delta::default();
        if let Some(previous) = &self.continuation {
            for d in self.docs.iter().skip(previous.through) {
                delta.record_files(d);
            }
        }
        let quota = self.docs.last().and_then(|d| {
            let a = d.attempt.as_ref()?;
            let failure = a.failure.as_ref()?;
            (failure.kind == huddlemux_core::failure::Kind::Quota && !d.answered())
                .then_some(a.input)
        });
        if let Some(input) = quota
            && !self.laden()
            && self.draft.text().trim().is_empty()
            && let Some(i) = self
                .docs
                .iter()
                .rposition(|d| d.user && d.input == Some(input))
            && self.docs[i..].iter().skip(1).all(|d| {
                !d.user
                    && !d.answered()
                    && !d.pieces.iter().any(|p| {
                        matches!(p.kind, crate::story::Kind::Word | crate::story::Kind::Reply)
                    })
            })
        {
            let words = self.docs[i].raw.clone();
            self.take_back(&words);
            self.pictures = crate::pictures::again(&self.docs[i].pictures);
            self.docs.truncate(i);
        }
        let mut rows = Vec::with_capacity(self.docs.len());
        for d in self.docs.drain(..) {
            d.into_transcript(&mut rows);
        }
        self.docs = rows;
        (delta, files)
    }

    /// The assistant has read them. Another one after it may be told them again.
    pub(crate) fn quotes_told(&mut self, sent: Transfer) {
        if let Some(previous) = &mut self.continuation {
            let told = sent.excerpts.into_iter().filter(|e| e.selected);
            previous.shared.extend(told)
        }
    }

    /// The quotes go out with a message, or stay while a command goes out `alone`.
    pub(crate) fn quotes_leave(&mut self, alone: bool) {
        self.ahead = alone && self.carry.is_some();
        self.spent = self.carry.take_if(|_| !alone);
        self.laid_aside = None
    }
    /// A command went out, and the quotes wait for the first message.
    pub(crate) fn quotes_wait(&self) -> bool {
        self.ahead && self.carry.is_some()
    }

    pub(crate) fn live_helpers(&self) -> bool {
        !self.chores().is_empty()
            || self.docs.iter().any(|d| {
                d.attempt
                    .as_ref()
                    .is_some_and(|a| a.agents.iter().any(Agent::bound))
            })
    }

    /// Closes the form and leaves the chat as it was. False when there was none.
    pub(crate) fn leave_transfer(&mut self) -> bool {
        if self.handoff_pending() {
            return true;
        }
        let Some(change) = self.transfer.take() else {
            return false;
        };
        if change.brought {
            self.draft = Default::default();
            self.unload();
        }
        true
    }
}
impl App {
    /// Only collapse predecessors of chats still present in this view. `listed` tells when each
    /// was used last: an earlier one that somebody went on with by itself stands in the list.
    pub(crate) fn handoff_sources<'a>(
        &'a self,
        listed: impl Iterator<Item = (&'a str, i64)>,
    ) -> std::collections::HashSet<&'a str> {
        // The assistant may still have written its last lines after the change.
        const SLACK: i64 = 60;
        let listed: std::collections::HashMap<_, _> = listed.collect();
        let open = self
            .tabs
            .iter()
            .filter_map(|t| t.continuation.as_ref()?.source.as_deref());
        listed
            .iter()
            .filter_map(|(key, last)| Some((self.notes.previous(key)?, *last)))
            .filter(|(before, last)| {
                let used = listed.get(before).copied().unwrap_or(0);
                used <= last.saturating_add(SLACK)
            })
            .map(|(before, _)| before)
            .chain(open)
            .collect()
    }

    /// Different sessions can have the same title and folder after a handoff.
    /// Identify the route on the existing secondary line, without a second title.
    pub(crate) fn handoff_label(
        &self,
        tab: Option<&Tab>,
        key: Option<&str>,
        to: Connection,
    ) -> Option<String> {
        // After a change that was taken back the chat still goes on from the one before.
        let from = tab
            .and_then(|t| t.continuation.as_ref().map(|p| p.from))
            .filter(|from| *from != to)
            .or_else(|| {
                let previous = self.notes.previous(key?)?;
                let (label, _) = previous.rsplit('/').next()?.split_once(':')?;
                Connection::ALL.iter().copied().find(|c| c.label() == label)
            })?;
        if from == to {
            return None;
        }
        Some(format!(
            "{} → {}",
            crate::view::short_name(from),
            crate::view::short_name(to)
        ))
    }

    pub(crate) fn previous_chat(&self) -> Option<&str> {
        let t = self.current();
        t.continuation
            .as_ref()
            .and_then(|p| p.source.as_deref())
            .or_else(|| self.notes.previous(&self.chat_key(t)?))
    }

    /// Switching assistants is a local preparation. The first explicit send is still
    /// the only place where selected text can cross the provider boundary.
    pub(crate) fn continue_with(&mut self, aim: impl Into<Aim>) -> Task<Msg> {
        self.menu = None;
        let aim = aim.into();
        let (t, to) = (self.current(), aim.to);
        if aim.has(&t.chat) {
            return focus();
        }
        if t.ssh.is_some() && !self.ssh_installed(to) {
            self.tab().error = "Bu asistan uzak bilgisayarda kullanılamıyor.".into();
            return Task::none();
        }
        if let Some(reason) = self.switch_blocker() {
            self.tab().error = reason.into();
            return Task::none();
        }
        if !t.followups.saved_rows().is_empty() {
            let waiting = queue::Waiting::snapshot(self);
            let task = self.offer(aim, None, None, None, None);
            if let Some(change) = &mut self.tab().transfer {
                change.waiting = Some(waiting);
            }
            return task;
        }
        self.continue_now(aim)
    }

    pub(crate) fn switch_blocker(&self) -> Option<&'static str> {
        if self.current().transfer.is_some() {
            return Some("Asistan aktarımı bekliyor.");
        }
        self.continuation_blocker()
    }

    fn cannot_continue(&self) -> bool {
        self.continuation_blocker().is_some()
    }

    fn continuation_blocker(&self) -> Option<&'static str> {
        let t = self.current();
        let f = &t.followups;
        Some(match () {
            _ if t.opening.pending() || !f.reading.is_empty() => "Dosyalar okunuyor…",
            _ if t.along.reads() => "Alıntılar okunuyor…",
            _ if self.pastes() => "Pano okunuyor…",
            _ if t.brings() => "Dosya aktarımı sürüyor.",
            _ if f.editing.is_some() => "Sıradaki mesajı kaydet veya düzenlemeden çık.",
            _ if f.pending.is_some() || f.saved_rows().len() != f.queue.rows().len() => {
                "Uzak sıra kaydediliyor…"
            }
            _ if f.direction.is_some() => "Asistan son mesajını henüz okumadı.",
            _ if f.interrupt.is_some() || f.later.is_some() || t.held.is_some() => {
                "Bekleyen bir gönderim var."
            }
            _ if t.makes() => "Çalışma kopyası hazırlanıyor.",
            _ if t.loading => "Geçmiş yükleniyor…",
            _ if t.waiting() => "Önce bekleyen isteği yanıtla.",
            _ if t.runs_there() => "Terminaldeki işlem sürüyor.",
            _ if t.live_helpers() => "Alt ajanlar çalışıyor.",
            _ if t.rounds.is_some() => "Otomatik turlar sürüyor.",
            _ if t.ssh.as_ref().is_some_and(|s| {
                s.asks() || s.delivery.awaiting_receipt() || s.delivery.queue_pending()
            }) =>
            {
                "Uzak bilgisayardan onay bekleniyor."
            }
            _ if t.busy => "Asistanı değiştirmek için önce yanıtın bitmesini bekle veya durdur.",
            _ => return None,
        })
    }

    fn continue_now(&mut self, aim: Aim) -> Task<Msg> {
        let dir = self.chat_dir();
        self.tab().remembers(&dir);
        let (recorded, files) = self.tab().prepare_transcript();
        let known = self.known_there(aim);
        let task = self.offer(aim, None, None, None, known);
        let Some(change) = self.tab().transfer.as_mut() else {
            return task;
        };
        if let Some(delta) = &mut change.delta {
            delta.files = recorded.files;
        }
        change.plan.files = files;
        change.plan.rebuild();
        let include = change.plan.count > 0;
        self.finish_transfer(include, true)
    }

    /// How many messages an assistant knows that can go on with its own session.
    fn known_there(&mut self, aim: Aim) -> Option<usize> {
        let mut previous = self.tab().continuation.take()?;
        let mut sessions = previous.sessions.iter_mut().rev();
        let known = sessions.find_map(|r| r.available(self, aim).then_some(r.through));
        self.tab().continuation = Some(previous);
        known
    }

    pub fn switch_provider(&mut self, to: Connection) -> Task<Msg> {
        self.menu = None;
        if to == self.current().chat.connection {
            return focus();
        }
        self.hand_on(to, None)
    }
    /// The same after a message that got no answer. It waits in the box over there, so it
    /// is not among the messages that were already said.
    pub(crate) fn relieve(
        &mut self,
        to: Connection,
        dir: Option<PathBuf>,
        input: u64,
    ) -> Task<Msg> {
        let t = self.tab();
        let asked = t.docs.iter().position(|d| d.user && d.input == Some(input));
        let left = asked.filter(|i| {
            let answer = t.docs.get(i + 1);
            answer.is_none_or(|d| d.raw.trim().is_empty() && d.proposal().is_none())
        });
        let empty = t.draft.text().trim().is_empty() && !t.laden();
        let left = left.filter(|_| empty && !t.busy && !t.loading && !t.waiting());
        if let Some(i) = left {
            let raw = t.docs[i].raw.clone();
            t.take_back(&raw);
            t.pictures = crate::pictures::again(&t.docs[i].pictures)
        }
        self.menu = None;
        self.offer(to, dir, left, None, None)
    }
    /// Offers a new chat that goes on with this one, with another assistant or in another
    /// folder.
    pub(crate) fn hand_on(&mut self, to: Connection, dir: Option<PathBuf>) -> Task<Msg> {
        self.offer(to, dir, None, None, None)
    }
    /// What the same assistant gets to read of this chat where it cannot open it.
    pub(crate) fn quotes(&mut self) -> Option<Change> {
        if self.current().docs.is_empty() {
            return None;
        }
        let _ = self.offer(self.current().chat.connection, None, None, None, None);
        self.tab().transfer.take()
    }
    /// Offers the messages before a point of this chat to a new one.
    pub(crate) fn quote_before(&mut self, start: Start) -> Task<Msg> {
        self.offer(
            self.current().chat.connection,
            None,
            None,
            Some(start),
            None,
        )
    }
    /// Says yes to that offer, with as many quotes as there are.
    pub(crate) fn takes_quotes(&mut self) -> Task<Msg> {
        let offer = self.current().transfer.as_ref();
        match offer.filter(|change| change.start.is_some()) {
            Some(change) => self.apply_transfer(change.plan.count > 0),
            None => Task::none(),
        }
    }
    /// `left` is a message that does not go along. An assistant that comes back knows the
    /// first `known` messages itself: they must not take the room of the others.
    fn offer(
        &mut self,
        aim: impl Into<Aim>,
        dir: Option<PathBuf>,
        left: Option<usize>,
        start: Option<Start>,
        known: Option<usize>,
    ) -> Task<Msg> {
        let aim = aim.into();
        let (t, to) = (self.current(), aim.to);
        if t.busy || t.loading || t.waiting() {
            self.tab().error =
                "Asistanı değiştirmek için önce yanıtın bitmesini bekle veya durdur.".into();
            return Task::none();
        }
        // Without a name the provider picks its own model.
        let (model, capacity) = if t.ssh.is_some() {
            let provider = self
                .ssh_link()
                .and_then(|l| l.providers.as_array())
                .and_then(|rows| rows.iter().find(|v| v["bin"] == to.provider().bin()));
            (
                provider
                    .and_then(|p| p["default"].as_str())
                    .unwrap_or_default()
                    .to_owned(),
                provider
                    .and_then(|p| p["window"].as_u64())
                    .filter(|n| *n > 0),
            )
        } else {
            let target = self.fresh_chat(to, t.chat.cwd.clone());
            let choice = self.library.catalog.current(&target);
            let known = to.profile().is_none() && choice.id != "otomatik" && start.is_none();
            (if known { choice.id } else { String::new() }, choice.window)
        };
        let t = self.tab();
        let most = start.as_ref().map_or(t.docs.len(), |s| s.count);
        let mut texts = Vec::new();
        // A new worktree or branch also starts an independent session. The previous
        // assistant's full transcript is still visible but only reviewed quotes may go.
        let previous = t.continuation.as_ref();
        let changing = previous.filter(|_| start.is_none() && !aim.has(&t.chat));
        // The second one was never asked, so a third one takes its place: it gets what has room
        // with it, and not just what had room with the other. What the user left out stays out.
        let unasked = changing
            .filter(|p| known.is_none() && p.shared.is_empty() && p.through == t.docs.len())
            .and(t.carry.as_ref());
        let again: Option<Keys> = previous.zip(unasked).map(|(previous, plan)| {
            let out = plan.excerpts.iter().filter(|e| !e.selected);
            let out: Keys = out.filter_map(|e| e.source).collect();
            previous.offered.difference(&out).copied().collect()
        });
        if let Some(plan) = unasked {
            // The messages themselves follow below.
            let others = plan.excerpts.iter().filter(|e| e.selected);
            let others = others.filter(|e| e.source.is_none());
            texts.extend(others.map(|e| (e.user, Cow::Borrowed(e.text.as_str()), None)));
        } else if let Some(previous) = previous {
            // An earlier branch must also leave out quotes beyond its cut.
            let from = known.or_else(|| (most < previous.through).then_some(0));
            let missing = from.map(|n| t.docs.iter().take(most).skip(n).map(|d| d.key).collect());
            let misses = |e: &&huddlemux_core::handoff::Excerpt| {
                let keys: Option<&std::collections::HashSet<_>> = missing.as_ref();
                keys.is_none_or(|keys| e.source.is_some_and(|key| keys.contains(&key)))
            };
            let along = t.carry.iter().flat_map(|p| &p.excerpts);
            let shared = previous.shared.iter().chain(along);
            texts.extend(
                shared
                    .filter(|e| e.selected)
                    .filter(misses)
                    .map(|e| (e.user, Cow::Borrowed(e.text.as_str()), e.source)),
            );
        }
        let through = previous.map_or(0, |p| p.through);
        let skip = if unasked.is_some() { 0 } else { through };
        // What only stands here to be read stays here. This assistant was told a part of
        // it, and just that goes on. Whoever starts from such a message means the messages.
        let own =
            previous.is_some() && unasked.is_none() || t.docs.iter().take(most).any(|d| !d.lent);
        let told = t.quoted.iter().filter(|_| previous.is_none() && own);
        let told = |with: Option<u64>| {
            let told = told.clone().filter(move |q| q.with == with);
            told.map(|q| (q.user, Cow::Borrowed(q.text.as_str()), None))
        };
        texts.extend(told(None));
        // The first request, when only the end of a long chat is open.
        let goal = t.began().filter(|_| previous.is_none());
        texts.splice(0..0, goal.map(|text| (true, Cow::Borrowed(text), None)));
        let mut delta = changing.map(|_| Delta::default());
        let carried = texts.len();
        let mut offered = Keys::new();
        for (i, d) in t.docs.iter().take(most).enumerate().skip(skip) {
            texts.extend(told(Some(d.key)));
            if left == Some(i) || own && d.lent {
                continue;
            }
            if let Some(plan) = unasked
                && again.as_ref().is_some_and(|keys| !keys.contains(&d.key))
            {
                // Several summary parts share one key. A partial selection can travel
                // again, but rebuilding it from the original would revive omitted parts.
                let parts = plan
                    .excerpts
                    .iter()
                    .filter(|e| e.selected && e.source == Some(d.key));
                texts.extend(parts.map(|e| (e.user, Cow::Borrowed(e.text.as_str()), e.source)));
                continue;
            }
            if let Some(summary) = delta.as_mut().filter(|_| i >= through) {
                summary.record_files(d);
                if !d.raw.trim().is_empty() {
                    summary.fresh += 1;
                }
            }
            offered.insert(d.key);
            texts.push((d.user, d.handed(), Some(d.key)));
        }
        let next = t.docs.get(most).into_iter();
        texts.extend(next.flat_map(|d| told(Some(d.key))));
        // Keep the newer occurrence, even for a short repeated correction.
        if let Some(summary) = delta.as_mut() {
            let (old, new) = texts.split_at(carried);
            let recent: std::collections::HashSet<_> = new
                .iter()
                .rev()
                .take(48)
                .map(|(user, text, _)| (*user, text.as_ref()))
                .collect();
            let remove: Vec<_> = old
                .iter()
                .enumerate()
                .filter_map(|(i, (user, text, _))| {
                    recent.contains(&(*user, text.as_ref())).then_some(i)
                })
                .collect();
            summary.repeated = remove.len();
            for i in remove.into_iter().rev() {
                texts.remove(i);
            }
        }
        let written = start.as_ref().map(Start::written);
        let own = t.draft.text().len();
        let draft = written.unwrap_or_else(|| own + t.along.size(own));
        let files = start.as_ref().map_or(t.pictures.len(), Start::attachments);
        let draft = draft.saturating_add(Transfer::reserve(files));
        let mut plan = Transfer::preview(to, model, capacity, draft, texts.len(), |i| {
            (texts[i].0, texts[i].1.as_ref())
        });
        for excerpt in &mut plan.excerpts {
            excerpt.source = texts[excerpt.index].2;
        }
        // What an earlier assistant was not told stays out as well.
        let all = t.docs.iter().take(most).enumerate();
        let all = all.filter(|(i, _)| left != Some(*i)).map(|(_, d)| d);
        let all = said(all) + usize::from(goal.is_some());
        plan.missed = plan.omitted.max(all.saturating_sub(plan.messages()));
        plan.older = t.end.is_some() || t.lacks_earlier();
        plan.files = t.changed_files(most);
        plan.rebuild();
        t.transfer = Some(Change {
            plan,
            account: aim.account,
            offered,
            delta,
            review: false,
            dir,
            exact: false,
            start,
            brought: left.is_some(),
            waiting: None,
        });
        if t.chat.id.is_none()
            && t.docs.is_empty()
            && t.continuation.is_none()
            && t.followups.saved_rows().is_empty()
        {
            return self.apply_transfer(false);
        }
        Task::none()
    }
    /// `id` is the chat the form was open for.
    pub(crate) fn transfer_act(&mut self, id: u64, act: Act) -> Task<Msg> {
        if self.current().id != id {
            return Task::none();
        }
        if self
            .current()
            .transfer
            .as_ref()
            .is_some_and(|change| change.waiting.is_some())
        {
            return self.queue_choice(act);
        }
        match act {
            Act::LeaveQueue | Act::MoveQueue => return Task::none(),
            Act::Continue(to) => return self.continue_with(to),
            Act::Inspect(key) => {
                let t = self.tab();
                if t.transfer.as_ref().is_some_and(|c| {
                    c.review && c.plan.excerpts.iter().any(|e| e.source == Some(key))
                }) && t.docs.iter().any(|d| d.key == key)
                {
                    let change = t.transfer.take().unwrap();
                    if change.plan.count > 0 {
                        t.carry = Some(change.plan);
                    } else {
                        return self.update(Msg::RemoveContext);
                    }
                    return self.update(crate::walk::Act::To(id, key).into());
                }
                return Task::none();
            }
            Act::Source => {
                if let Some(open) = self.previous_chat().and_then(|key| self.opens_key(key)) {
                    return self.update(open);
                }
                return self.toast(crate::toast::Toast::error(
                    "Önceki sohbet bu cihazda bulunamadı.",
                ));
            }
            Act::Review => {
                let t = self.tab();
                if !t.occupied()
                    && t.continuation.is_some()
                    && let Some(plan) = t.carry.clone()
                {
                    t.transfer = Some(Change {
                        plan,
                        account: None,
                        offered: Keys::new(),
                        delta: t.continuation.as_ref().and_then(|prev| prev.delta.clone()),
                        review: true,
                        dir: None,
                        exact: false,
                        start: None,
                        brought: false,
                        waiting: None,
                    });
                }
                return Task::none();
            }
            Act::Go(include) => return self.apply_transfer(include),
            _ => {}
        }
        if let Some(change) = &mut self.tab().transfer {
            let rows = &mut change.plan.excerpts;
            match act {
                Act::Toggle(i) => {
                    if let Some(row) = rows.get_mut(i) {
                        row.selected ^= true
                    }
                }
                Act::All(on) => rows.iter_mut().for_each(|row| row.selected = on),
                Act::Group(kind) => {
                    let on = rows.iter().any(|e| e.topic == kind && !e.selected);
                    for e in rows.iter_mut().filter(|e| e.topic == kind) {
                        e.selected = on;
                    }
                }
                Act::Exact(on) => change.exact = on,
                Act::Go(_)
                | Act::Inspect(_)
                | Act::Review
                | Act::Continue(_)
                | Act::Source
                | Act::LeaveQueue
                | Act::MoveQueue => unreachable!(),
            }
            change.plan.rebuild()
        }
        Task::none()
    }
    fn apply_transfer(&mut self, include: bool) -> Task<Msg> {
        self.finish_transfer(include, false)
    }
    fn finish_transfer(&mut self, include: bool, automatic: bool) -> Task<Msg> {
        let source = self.chat_key(self.current());
        let generation = self.ssh_link().map(|l| l.generation);
        let old = self.tab();
        if old.busy || old.loading || old.waiting() {
            return Task::none();
        }
        let ready = |change: &mut Change| !include || change.plan.count > 0;
        let Some(change) = old.transfer.take_if(ready) else {
            return Task::none();
        };
        if change.review {
            if include {
                old.carry = Some(change.plan);
                return focus();
            }
            return self.update(Msg::RemoveContext);
        }
        if let Some(start) = change.start {
            return self.branch_quoted(start, include.then_some(change.plan));
        }
        // The other assistant takes over what waited for the quota.
        old.due = None;
        let unbegun = old.welcome().then(|| old.picked_mode());
        let dir = change.dir.unwrap_or_else(|| old.chat.cwd.clone());
        let (delta, offered) = (change.delta, change.offered);
        let aim = Aim {
            to: change.plan.to,
            account: change.account,
        };
        let mut change = change.plan;
        let (far, thinking) = (old.ssh.is_some(), old.chat.thinking);
        let release = if automatic && old.ssh.as_ref().is_some_and(|s| s.key != 0) {
            let id = old.id;
            self.ssh_request(
                id,
                crate::ssh::Op::Release,
                serde_json::json!({"op":"release"}),
            )
        } else {
            Task::none()
        };
        let earlier = if automatic {
            self.hands_earlier_on(source.as_deref())
        } else {
            Default::default()
        };
        // What was used so far still counts, in the panel and for the limits.
        let used = source.as_deref().filter(|_| automatic);
        let used = used.map(|key| self.past_begins(key));
        let left = self.current().id;
        let mut prior = if automatic {
            self.tab().continuation.take()
        } else {
            None
        };
        let mut sessions = prior
            .as_mut()
            .map(|p| std::mem::take(&mut p.sessions))
            .unwrap_or_default();
        // Keep the recency order used by known_there, including after a return.
        let returning = sessions
            .iter_mut()
            .rposition(|r| r.available(self, aim))
            .map(|i| sessions.remove(i));
        let resumed = returning.is_some();
        let back = resumed && source.is_none() && prior.as_ref().is_some_and(|p| p.is_from(aim));
        // A message that the other one never answered has reached nobody.
        let since = returning.as_ref().map_or(0, |r| r.through);
        let undo = back && said(self.current().docs.iter().skip(since)) == 0;
        let mut kept = Vec::new();
        let (mut chat, remote) = match returning {
            Some(r) => {
                // Filter the reviewed selection, never rebuild it from unshared text.
                let docs = self.current().docs.iter().skip(r.through);
                let recent: std::collections::HashSet<_> = docs.clone().map(|d| d.key).collect();
                // Not for this one, but for a third one after it. The one that is left may
                // not have read its quotes either.
                let told = prior.iter_mut().flat_map(|p| std::mem::take(&mut p.shared));
                let waits = self.current().carry.iter().flat_map(|p| &p.excerpts);
                kept.extend(
                    told.chain(waits.cloned()).filter(|e| {
                        e.selected && e.source.is_none_or(|key| !recent.contains(&key))
                    }),
                );
                change
                    .excerpts
                    .retain(|e| e.source.is_some_and(|k| recent.contains(&k)));
                // It knows itself what was said before.
                change.missed = said(docs).saturating_sub(change.messages());
                change.omitted = change.omitted.min(change.missed);
                change.guarded = change.guarded.min(change.missed);
                change.older = false;
                change.rebuild();
                (r.chat, r.remote.map(|s| *s))
            }
            None if far => (Chat::at(change.to, dir, None).expect("new chat"), None),
            None => (self.fresh_chat(change.to, dir), None),
        };
        if let Some(account) = aim.account {
            chat.account = account;
            // Only the account is another one now.
            let now = &self.current().chat;
            if now.connection == change.to && chat.id.is_none() {
                (chat.model, chat.effort) = (now.model.clone(), now.effort.clone())
            }
        }
        chat.thinking = thinking;
        self.serial += 1;
        let mut next = Tab::new(self.serial, chat, "Yeni sohbet".into());
        let space = self.current().ssh.as_ref().map(|s| s.space.as_str());
        if let Some(options) = self.cached_acp_options(change.to, space, next.chat.model.as_deref())
        {
            next.options = options;
        }
        let old = self.tab();
        next.ssh = remote.or_else(|| {
            old.ssh.as_ref().map(|s| crate::ssh::Target {
                space: s.space.clone(),
                modes: s.modes,
                frees: s.frees,
                ..Default::default()
            })
        });
        std::mem::swap(&mut next.draft, &mut old.draft);
        (next.pictures, next.along) = old.unload();
        std::mem::swap(&mut next.git, &mut old.git);
        std::mem::swap(&mut next.patch, &mut old.patch);
        next.show_hud = old.show_hud;
        next.wrap = old.wrap;
        if old.welcome() {
            next.place = old.place
        }
        if automatic {
            next.title = old.title.clone();
            next.named = true;
            if source.is_some() {
                let same = |r: &Resume| {
                    (r.chat.connection, r.chat.account) == (old.chat.connection, old.chat.account)
                };
                sessions.retain(|r| !same(r));
                sessions.push(Resume::remember(old, generation));
                prior = None;
            }
            let from = prior.as_ref().filter(|_| undo || !back);
            let from = from.map(|p| (p.from, p.account));
            let (from, account) = from.unwrap_or((old.chat.connection, old.chat.account));
            next.continuation = Some(Continuation {
                from,
                account,
                source: source
                    .or_else(|| prior.and_then(|p| p.source))
                    .filter(|_| !back),
                through: old.docs.len(),
                shared: kept,
                sessions,
                delta,
                offered,
                files: change.files.clone(),
            });
            next.earlier = earlier;
            next.former = std::mem::take(&mut old.former);
            next.turn = old.turn;
            next.follow = old.follow;
            next.scroll = old.scroll;
            next.docs = std::mem::take(&mut old.docs);
            next.reflow();
            if include && change.count > 0 {
                next.carry = Some(change);
            } else if !resumed {
                next.notice = "Aktarılabilecek metin yok. Sohbet geçmişi burada kalır.".into();
            }
        } else if include {
            // The first message starts with the carried text, so the title the
            // assistant derives from it would say nothing.
            next.title = old.title.clone();
            next.named = true;
            for e in change.excerpts.iter().filter(|e| e.selected) {
                next.add_doc(Doc::quote(e.user, e.text.clone()));
            }
            next.carry = Some(change);
        }
        if automatic {
            self.capped.goes_on(left, next.id)
        }
        let old = self.tab();
        // What still runs for the old chat would end with it.
        if old.followups.saved_rows().is_empty() && !old.live_helpers() {
            *old = next;
        } else {
            old.followups.queue.pause();
            self.active = self.tabs.len();
            self.tabs.push(next)
        }
        if let Some(picked) = unbegun {
            self.begin_far();
            self.begin_over(picked)
        }
        let used = used.unwrap_or_else(Task::none);
        Task::batch([release, used, self.activate()])
    }
}

#[cfg(test)]
mod tests;
