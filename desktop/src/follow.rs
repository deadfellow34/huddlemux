//! Messages written during a turn: they wait for its end, or go into it when
//! the provider takes directions.
use crate::{
    along::Along,
    app::{App, Msg, Page, Tab, focus},
    composer::{Later, Line},
    pictures::Shot,
    worker::{Command, Message},
};
use iced::{
    Task,
    widget::{operation, text_editor},
};
use std::collections::HashMap;
#[derive(Default)]
pub struct State {
    pub show: bool,
    pub queue: huddlemux_core::queue::Queue,
    /// What goes with the messages that wait, by their number.
    pictures: HashMap<u64, Vec<Shot>>,
    /// Attached files for a remote queue addition that is still in flight.
    pub(crate) pending_pictures: Vec<Shot>,
    pub ready: bool,
    /// What goes out after an answer about Git.
    pub(crate) later: Option<Later>,
    pub can_steer: bool,
    /// On its way into the answer, until the assistant has read it.
    pub direction: Option<String>,
    /// The waiting message that it was. Without one it came from the box.
    from: Option<u64>,
    /// The words as they stood in the box, and the notes that are part of the direction.
    load: Option<(String, Along)>,
    pub(crate) pending: Option<Action>,
    pub(crate) submitted: String,
    /// What was typed of it, without the notes and texts beside the box.
    pub(crate) typing: String,
    pub(crate) editing: Option<(u64, text_editor::Content)>,
    /// The queue ran before an edit held it, and goes on after it.
    pub(crate) held: bool,
}
impl State {
    /// Nothing is sent until the user says so.
    pub(crate) fn halt(&mut self) {
        self.queue.pause();
        self.held = false
    }
    /// The queued entry id currently being steered into the running turn, if any.
    pub(crate) fn steered_id(&self) -> Option<u64> {
        self.from
    }
    /// The assistant has read the direction, so it waits no longer.
    pub(crate) fn taken(&mut self) {
        if let Some(id) = self.from.take() {
            self.queue.remove(id)
        }
    }
    /// The words from the box that are on their way into the answer.
    pub(crate) fn sent(&self) -> Option<&str> {
        let text = self.direction.as_deref();
        text.filter(|_| self.from.is_none())
    }
    /// The same as it can go back into the box.
    pub(crate) fn typed(&self) -> Option<(&str, Along)> {
        let text = self.sent()?;
        Some(match &self.load {
            Some((typed, along)) => (typed, along.clone()),
            None => (text, Along::default()),
        })
    }
    /// Whether this waiting message is on its way. Nothing can change it by then.
    pub(crate) fn goes(&self, id: u64) -> bool {
        self.direction.is_some() && self.from == Some(id)
    }
    /// What goes with a message that waits.
    pub(crate) fn pictures(&self, id: u64) -> &[Shot] {
        self.pictures.get(&id).map_or(&[], Vec::as_slice)
    }
    /// Whether a waiting message can go into an answer: it is no command and has
    /// no pictures.
    pub(crate) fn goes_in(&self, entry: &huddlemux_core::queue::Entry) -> bool {
        self.pictures(entry.id).is_empty() && !entry.text.trim_start().starts_with('/')
    }
    /// The pictures of all of them.
    pub(crate) fn shots(&self) -> impl Iterator<Item = &Shot> {
        self.pictures.values().flatten()
    }
    /// Keeps files attached to a queued message.
    pub(crate) fn insert_pictures(&mut self, id: u64, shots: Vec<Shot>) {
        if !shots.is_empty() {
            self.pictures.insert(id, shots);
        }
    }
    /// Drops pictures for entries that are no longer in the queue.
    pub(crate) fn retain_pictures(&mut self) {
        self.pictures
            .retain(|id, _| self.queue.rows().iter().any(|e| e.id == *id));
    }
    /// Restores a dequeued entry with its attached files and pauses the queue.
    pub(crate) fn put_back(&mut self, entry: huddlemux_core::queue::Entry, shots: Vec<Shot>) {
        if !shots.is_empty() {
            self.pictures.insert(entry.id, shots);
        }
        self.queue.restore(entry);
    }
    /// Lets a message wait, with its pictures.
    pub(crate) fn admit(&mut self, message: Message, turn: u64) -> Result<(), String> {
        let Message { text, pictures } = message;
        self.queue.admit(text, turn)?;
        if let Some(e) = self.queue.rows().last().filter(|_| !pictures.is_empty()) {
            self.pictures.insert(e.id, pictures);
        }
        Ok(())
    }
    /// The text of the open edit if it begins with another word than before.
    fn changed(&self) -> Option<String> {
        let (id, draft) = self.editing.as_ref()?;
        let text = draft.text();
        let was = self.queue.rows().iter().find(|e| e.id == *id)?;
        let word = |s: &str| s.split_whitespace().next().map(str::to_owned);
        (word(&was.text) != word(&text)).then_some(text)
    }
    /// Closes the open edit and lets the queue go on if only the edit held it.
    pub(crate) fn leave(&mut self, busy: bool) {
        self.editing = None;
        if std::mem::take(&mut self.held) {
            self.queue.paused = false;
            self.ready = !busy
        }
    }
}
#[derive(Debug, Clone)]
pub enum Action {
    Show,
    Add,
    /// The way that sending does not take: into the running turn, or into the queue.
    /// Without an answer that takes directions it waits either way.
    Now,
    Steer,
    /// A waiting message goes into the running turn.
    Into(u64),
    Toggle,
    Earlier(u64),
    Later(u64),
    Remove(u64),
    Edit(u64),
    Text(text_editor::Action),
    Save,
    Leave,
}
impl Tab {
    /// Hands a waiting message to the answer that runs.
    fn go_in(&mut self, id: u64) {
        let f = &self.followups;
        let mut rows = f.queue.rows().iter();
        let row = rows.find(|e| e.id == id && f.goes_in(e));
        let text = row.map(|e| e.text.clone());
        if let Some(text) = text.filter(|_| self.steers()) {
            self.direct(text, Some(id))
        }
    }
    /// Hands a text to the assistant while it answers. `from` is the waiting message
    /// it was, which stays until the assistant has taken it.
    fn direct(&mut self, text: String, from: Option<u64>) {
        if let Err(e) = huddlemux_core::queue::validate(&text) {
            self.error = e;
            return;
        }
        let worker = self.worker.as_ref();
        if worker.is_some_and(|w| w.steer(self.turn, text.clone())) {
            self.on_way(text, from)
        } else {
            self.error = "Yönlendirme gönderilemedi.".into()
        }
    }
    /// The box is free for the next message while the assistant has not read this one.
    pub(crate) fn on_way(&mut self, text: String, from: Option<u64>) {
        self.followups.load = None;
        if from.is_none() {
            if !self.along.is_empty() {
                let typed = self.draft.text();
                self.followups.load = Some((typed, self.unload().1))
            }
            self.draft = Default::default();
            self.error.clear()
        }
        self.followups.direction = Some(text);
        self.followups.from = from
    }
    /// Nobody can say whether the assistant has the direction, so it goes back to where
    /// it came from. What to tell the user, None when nothing was on its way.
    pub(crate) fn unsure(&mut self) -> Option<&'static str> {
        let typed = self.followups.typed();
        let typed = typed.map(|(text, along)| (before(text, &self.draft.text()), along));
        self.followups.direction.take()?;
        self.followups.from = None;
        let Some((text, along)) = typed else {
            return Some("Yönlendirme doğrulanamadı. Mesaj sırada duruyor.");
        };
        self.along = along.join(std::mem::take(&mut self.along));
        self.draft = text_editor::Content::with_text(&text);
        let end = text_editor::Action::Move(text_editor::Motion::DocumentEnd);
        self.draft.perform(end);
        Some("Yönlendirme doğrulanamadı. Taslağı kontrol et.")
    }
}
/// Words that come back to the box, and what was written there since.
pub(crate) fn before(back: &str, written: &str) -> String {
    let (back, written) = (back.trim_end(), written.trim_end());
    match written.trim().is_empty() {
        true => back.into(),
        false => format!("{back}\n\n{written}"),
    }
}
impl App {
    pub fn queue_action(&mut self, action: Action) -> Task<Msg> {
        let t = self.current();
        let sends = matches!(action, Action::Now | Action::Add | Action::Steer);
        let early = sends && t.along.reads();
        if self.page != Page::Chat || t.approval.is_some() || early {
            return Task::none();
        }
        // What begins with "/" is looked at first, and never goes into a turn.
        let text = t.draft.text();
        let slash =
            text.trim_start().starts_with('/') || crate::composer::commands::shell(&text).is_some();
        let action = match action {
            Action::Now if !t.busy || slash => return self.update(Msg::Send),
            // Pictures go with a message of its own.
            Action::Now if !self.prefs.direct && t.steers_draft() => Action::Steer,
            Action::Now => Action::Add,
            other => other,
        };
        let here = matches!(
            action,
            Action::Show | Action::Edit(_) | Action::Text(_) | Action::Leave
        );
        let closes = matches!(action, Action::Save | Action::Leave);
        if let Action::Remove(id) | Action::Edit(id) | Action::Earlier(id) | Action::Later(id) =
            action
            && t.followups.goes(id)
        {
            return Task::none();
        }
        if t.ssh.is_some() && !here {
            let sent = self.ssh_follow(action);
            return if closes {
                Task::batch([sent, focus()])
            } else {
                sent
            };
        }
        if let Action::Into(id) = action {
            self.tab().go_in(id);
            return Task::none();
        }
        // A waiting message cannot be made into a command of ours.
        let changed = self.current().followups.changed();
        let edited = changed.is_some_and(|text| self.judge(&text) != Line::Message);
        let t = self.tab();
        let written = t.written();
        let f = &mut t.followups;
        match action {
            Action::Show => f.show = !f.show,
            Action::Steer
                if t.busy
                    && !t.cancelled
                    && t.response.is_some()
                    && t.ssh.is_none()
                    && t.pictures.is_empty()
                    && f.can_steer
                    && f.direction.is_none() =>
            {
                t.direct(written.text, None)
            }
            // One that is on its way does not hold up the next one.
            Action::Add if t.busy && t.response.is_some() && !t.cancelled => {
                match t.followups.admit(written, t.turn) {
                    Ok(()) => {
                        t.followups.show = true;
                        t.draft = Default::default();
                        t.unload();
                        t.error.clear()
                    }
                    Err(e) => t.error = e,
                }
            }
            Action::Toggle => {
                f.held = false;
                f.queue.paused = !f.queue.paused;
                f.ready = !f.queue.paused && !t.busy
            }
            Action::Earlier(id) => f.queue.earlier(id),
            Action::Later(id) => f.queue.later(id),
            Action::Remove(id) => {
                f.queue.remove(id);
                f.pictures.remove(&id);
            }
            Action::Edit(id) => {
                if let Some(e) = f.queue.rows().iter().find(|e| e.id == id).cloned() {
                    f.held |= !f.queue.paused;
                    f.queue.pause();
                    let mut text = text_editor::Content::with_text(&e.text);
                    text.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                    f.editing = Some((id, text));
                    return operation::focus(crate::composer::queue::EDITOR);
                }
            }
            Action::Text(a) => {
                if let Some((_, c)) = &mut f.editing {
                    c.perform(a)
                }
            }
            Action::Save => {
                if let Some((id, c)) = &f.editing {
                    let text = c.text();
                    let saved = if edited {
                        f.queue.edit(*id, text)
                    } else {
                        f.queue.rewrite(*id, text)
                    };
                    match saved {
                        Ok(()) => f.leave(t.busy),
                        Err(e) => t.error = e,
                    }
                }
            }
            Action::Leave => f.leave(t.busy),
            _ => (),
        }
        if closes && t.followups.editing.is_none() {
            return focus();
        }
        Task::none()
    }
    pub fn dequeue(&mut self) -> Task<Msg> {
        let t = self.tab();
        t.followups.ready = false;
        if t.busy || t.brings() || t.followups.queue.rows().is_empty() {
            return Task::none();
        }
        if t.runs_there() {
            // `go_on` asks again until the answer in the terminal is over.
            t.followups.ready = true;
            return Task::none();
        }
        if t.waiting()
            || t.loading
            || t.transfer.is_some()
            || t.carry.is_some()
            || t.cancelled
            || t.followups.editing.is_some()
        {
            // An open edit lets the queue go on when it closes.
            let held = t.followups.held && t.followups.editing.is_some();
            t.followups.halt();
            t.followups.held = held;
            return Task::none();
        }
        let Some(entry) = t.followups.queue.next_after(true) else {
            return Task::none();
        };
        if let Some(s) = &mut t.ssh {
            s.claim = Some(entry.id);
        }
        let draft = std::mem::take(&mut t.draft);
        let turn = t.turn;
        let pictures = t.followups.pictures.remove(&entry.id).unwrap_or_default();
        let message = Message {
            text: entry.text.clone(),
            pictures: pictures.clone(),
        };
        let task = self.dispatch(Command::Send(message), None);
        let t = self.tab();
        t.draft = draft;
        if let Some(s) = &mut t.ssh {
            s.claim = None;
        }
        if t.brings() {
            if let Some(s) = &mut t.ssh {
                s.bring_entry(entry);
            }
        } else if turn == t.turn {
            t.followups.put_back(entry, pictures);
        } else if !t.busy {
            t.followups.queue.pause()
        }
        if t.followups.queue.rows().is_empty() {
            t.followups.show = false
        }
        task
    }
}
