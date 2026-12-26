//! Messages written during a turn: they wait for its end, or go into it when
//! the provider takes directions.
use crate::{
    along::Along,
    app::{App, Msg, Page, Tab, focus},
    composer::{Later, Line},
    pictures::{self, Shot, paste::Found},
    worker::{Command, Message},
};
use iced::{
    Task,
    widget::{operation, text_editor},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
#[cfg(test)]
mod tests;
#[derive(Default)]
pub struct State {
    pub show: bool,
    pub queue: huddlemux_core::queue::Queue,
    /// What goes with the messages that wait, by their number.
    pictures: HashMap<u64, Vec<Shot>>,
    /// The host stores only text. Check it against this snapshot before
    /// reattaching local files after a reconnect.
    reconnecting: Option<huddlemux_core::queue::Queue>,
    /// The host may have applied this edit before its acknowledgement was lost.
    unconfirmed_edit: Option<(u64, Message)>,
    /// An explicit removal must not be undone when the reply is lost.
    pub(crate) removing: Option<u64>,
    /// Attached files for a remote queue addition that is still in flight.
    pub(crate) pending_pictures: Vec<Shot>,
    pub ready: bool,
    /// What goes out after an answer about Git.
    pub(crate) later: Option<Later>,
    pub can_steer: bool,
    /// On its way into the answer, until the assistant has read it.
    pub direction: Option<String>,
    /// Explicit live requests, in click order, distinct from normal follow-ups.
    live: Vec<u64>,
    pub(crate) sent_at: Option<Instant>,
    pub(crate) accepted_at: Option<Instant>,
    /// The waiting message that it was. Without one it came from the box.
    from: Option<u64>,
    /// The words as they stood in the box, and the notes that are part of the direction.
    load: Option<(String, Along)>,
    pub(crate) pending: Option<Action>,
    /// A local stop overrides an outstanding SSH resume or add.
    pub(crate) halted_pending: bool,
    pub(crate) submitted: String,
    /// What was typed of it, without the notes and texts beside the box.
    pub(crate) typing: String,
    /// A previous, unconfirmed draft restored ahead of an SSH queue addition.
    pub(crate) restored: String,
    pub(crate) editing: Option<(u64, text_editor::Content)>,
    /// Staged separately so a cancellation or failed SSH write leaves the row intact.
    pub(crate) edit_pictures: Vec<Shot>,
    /// Tied to this edit, even if the same row is closed and reopened mid-read.
    pub(crate) reading: Vec<u64>,
    /// The queue ran before an edit held it, and goes on after it.
    pub(crate) held: bool,
}
impl State {
    /// Nothing is sent until the user says so.
    pub(crate) fn halt(&mut self) {
        self.halted_pending = self.pending.is_some();
        self.live.clear();
        self.queue.pause();
        self.held = false
    }
    pub(crate) fn wants_steer(&self, id: u64) -> bool {
        self.live.contains(&id)
    }
    pub(crate) fn request_steer(&mut self, id: u64) {
        if !self.goes(id)
            && !self.wants_steer(id)
            && self
                .queue
                .rows()
                .iter()
                .any(|e| e.id == id && self.goes_in(e))
        {
            self.live.push(id);
        }
    }
    pub(crate) fn unmark(&mut self, id: u64) {
        self.live.retain(|i| *i != id)
    }
    pub(crate) fn next_steer(&self) -> Option<u64> {
        if self.queue.paused || self.editing.is_some() {
            return None;
        }
        self.live.iter().copied().find(|id| {
            self.queue
                .rows()
                .iter()
                .any(|e| e.id == *id && self.goes_in(e))
        })
    }
    /// Do not replay instructions meant for this turn in another one.
    pub(crate) fn finish_steering(&mut self) {
        self.can_steer = false;
        self.accepted_at = None;
        if !self.live.is_empty() {
            self.halt();
        }
    }
    /// The queued entry id currently being steered into the running turn, if any.
    pub(crate) fn steered_id(&self) -> Option<u64> {
        self.from
    }
    /// The assistant has read the direction, so it waits no longer.
    pub(crate) fn taken(&mut self) {
        self.accepted_at = Some(Instant::now());
        self.sent_at = None;
        self.load = None;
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
    pub(crate) fn pictures_during_edit(&self, id: u64) -> &[Shot] {
        match &self.editing {
            Some((n, _)) if id == *n => &self.edit_pictures,
            _ => self.pictures(id),
        }
    }
    pub(crate) fn edit_text(&self) -> Option<(u64, String)> {
        let (id, draft) = self.editing.as_ref()?;
        let mut text = draft.text();
        if text.trim().is_empty() && !self.edit_pictures.is_empty() {
            text = pictures::caption(&self.edit_pictures);
        }
        Some((*id, text))
    }
    pub(crate) fn commit_pictures(&mut self, id: u64) {
        self.unconfirmed_edit = None;
        let shots = std::mem::take(&mut self.edit_pictures);
        self.insert_pictures(id, shots);
    }
    pub(crate) fn submitting_edit(&mut self, id: u64, text: &str) {
        self.unconfirmed_edit = Some((
            id,
            Message {
                text: text.to_owned(),
                pictures: self.edit_pictures.clone(),
            },
        ));
    }
    /// Whether a waiting message can go into an answer: it is no command and has
    /// no pictures.
    pub(crate) fn goes_in(&self, entry: &huddlemux_core::queue::Entry) -> bool {
        self.pictures(entry.id).is_empty()
            && !entry.text.trim_start().starts_with('/')
            && crate::composer::commands::shell(&entry.text).is_none()
    }
    /// The pictures of all of them.
    pub(crate) fn shots(&self) -> impl Iterator<Item = &Shot> {
        self.pictures.values().flatten().chain(&self.edit_pictures)
    }
    /// Keeps files attached to a queued message.
    pub(crate) fn insert_pictures(&mut self, id: u64, shots: Vec<Shot>) {
        if shots.is_empty() {
            self.pictures.remove(&id);
        } else {
            self.pictures.insert(id, shots);
        }
    }
    /// Drops pictures for entries that are no longer in the queue.
    pub(crate) fn retain_pictures(&mut self) {
        self.pictures
            .retain(|id, _| self.queue.rows().iter().any(|e| e.id == *id));
    }
    /// While waiting for the first host reply the visible queue is empty.
    pub(crate) fn saved_rows(&self) -> &[huddlemux_core::queue::Entry] {
        self.reconnecting.as_ref().unwrap_or(&self.queue).rows()
    }
    pub(crate) fn rejoin(&mut self, same_space: bool) {
        let old = std::mem::take(self);
        self.reconnecting = old.reconnecting.or(Some(old.queue));
        self.editing = old.editing;
        if same_space {
            self.pictures = old.pictures;
            self.edit_pictures = old.edit_pictures;
            self.unconfirmed_edit = old.unconfirmed_edit;
            self.removing = old.removing;
        }
    }
    /// An edit that cannot be matched to a remote row returns to the local draft.
    pub(crate) fn take_edit(&mut self) -> Option<Message> {
        let (_, text) = self.edit_text()?;
        let pictures = std::mem::take(&mut self.edit_pictures);
        self.held = false;
        self.leave(false);
        (!text.trim().is_empty()).then_some(Message { text, pictures })
    }
    pub(crate) fn reconcile(
        &mut self,
        remote: &huddlemux_core::queue::Queue,
    ) -> Vec<(Option<huddlemux_core::queue::Entry>, Message)> {
        let previous = self.reconnecting.take();
        let old = previous.as_ref().unwrap_or(&self.queue);
        let pair = |id| {
            let before = old.rows().iter().find(|e| e.id == id);
            let now = remote.rows().iter().find(|e| e.id == id);
            before.zip(now).filter(|(a, b)| a.turn == b.turn)
        };
        let same = |id| pair(id).is_some_and(|(a, b)| a.text == b.text);
        let confirmed = self
            .unconfirmed_edit
            .take()
            .filter(|(id, submitted)| pair(*id).is_some_and(|(_, now)| now.text == submitted.text));
        let removing = self.removing.take();
        let mut recovered = Vec::new();
        for row in old.rows() {
            if same(row.id) {
                continue;
            }
            // Host-only changes cannot carry our files to a different message.
            // An open edit below already has the user's latest set of files.
            if let Some(pictures) = self.pictures.remove(&row.id)
                && self.editing.as_ref().is_none_or(|(id, _)| *id != row.id)
                && confirmed.as_ref().is_none_or(|(id, _)| *id != row.id)
                && (removing != Some(row.id) || remote.rows().iter().any(|e| e.id == row.id))
            {
                recovered.push((
                    Some(row.clone()),
                    Message {
                        text: row.text.clone(),
                        pictures,
                    },
                ));
            }
        }
        if let Some((id, submitted)) = confirmed {
            // Changes made after the disconnect still belong in the editor.
            if self
                .edit_text()
                .is_some_and(|(n, text)| n == id && text == submitted.text)
                && self.edit_pictures == submitted.pictures
            {
                self.held = false;
                self.leave(false);
            }
            self.insert_pictures(id, submitted.pictures);
        } else if let Some((id, _)) = &self.editing
            && !same(*id)
        {
            let original = old.rows().iter().find(|row| row.id == *id).cloned();
            if let Some(edit) = self.take_edit() {
                recovered.push((original, edit));
            }
        }
        recovered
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
        self.unconfirmed_edit = None;
        self.edit_pictures.clear();
        self.reading.clear();
        if std::mem::take(&mut self.held) {
            self.queue.paused = false;
            self.ready = !busy
        }
    }
}
#[derive(Debug, Clone)]
pub enum Attachment {
    Pick,
    Paste,
    Drop(Vec<PathBuf>),
}
#[derive(Debug, Clone)]
pub enum Opened {
    Files {
        files: Vec<(u64, Result<huddlemux_core::picture::Picture, String>)>,
        mentions: String,
    },
    Text(Option<String>),
}
impl Attachment {
    /// None means a regular text paste. All file reads stay off the UI thread.
    async fn read(
        self,
        dir: Option<PathBuf>,
        blind: Option<String>,
        names_disabled: Option<String>,
    ) -> Result<Option<Opened>, String> {
        let paths = match self {
            Self::Pick => pictures::pick(dir.clone()).await,
            Self::Drop(paths) => paths,
            Self::Paste => {
                let lookup = tokio::task::spawn_blocking(pictures::paste::find);
                let found = tokio::time::timeout(Duration::from_secs(4), lookup)
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .ok_or("Panodaki görsel okunamadı.")??;
                match found {
                    Found::Text => return Ok(None),
                    Found::Files(paths) => paths,
                    Found::Picture(path) => vec![path],
                }
            }
        };
        tokio::task::spawn_blocking(move || {
            let mut files = Vec::new();
            let mut mentions = String::new();
            for path in paths {
                if let Some(dir) = &dir
                    && (blind.is_some() || !pictures::named(&path))
                {
                    if let Some(reason) = names_disabled {
                        return Err(reason);
                    }
                    mentions.push_str(&App::file_mention(&path, dir));
                    mentions.push(' ');
                } else if let Some(reason) = blind {
                    return Err(reason);
                } else {
                    files.push(path);
                }
            }
            let files = pictures::open_files(files, dir.is_none());
            Ok(Some(Opened::Files { files, mentions }))
        })
        .await
        .map_err(|_| "Dosyalar okunamadı.")?
    }
}
#[derive(Debug, Clone)]
pub enum Action {
    Show,
    Add,
    /// A second live instruction waits for the previous receipt.
    AddLive,
    /// The way that sending does not take: into the running turn, or into the queue.
    /// Without an answer that takes directions it waits either way.
    Now,
    Steer,
    /// A button in this particular turn, never a request to start another one.
    SteerHere(u64, u64),
    /// A waiting message goes into the running turn.
    Into(u64),
    /// Leave a staged direction in the ordinary queue.
    Keep(u64),
    Toggle,
    Earlier(u64),
    Later(u64),
    Remove(u64),
    Edit(u64),
    Text(text_editor::Action),
    Attach(Attachment),
    Opened(u64, Result<Opened, String>),
    RemovePicture(usize),
    Save,
    Leave,
}
impl Tab {
    pub(crate) fn send_next_direction(&mut self) {
        if self.ssh.is_none()
            && self.steers()
            && let Some(id) = self.followups.next_steer()
        {
            self.go_in(id);
        }
    }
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
            if from.is_some() {
                self.followups.halt();
            }
            self.error = e;
            return;
        }
        let worker = self.worker.as_ref();
        if worker.is_some_and(|w| w.steer(self.turn, text.clone())) {
            self.on_way(text, from)
        } else {
            if from.is_some() {
                self.followups.halt();
            }
            self.error = "Yönlendirme gönderilemedi.".into()
        }
    }
    /// The box is free for the next message while the assistant has not read this one.
    pub(crate) fn on_way(&mut self, text: String, from: Option<u64>) {
        self.followups.sent_at = Some(Instant::now());
        self.followups.accepted_at = None;
        self.followups.load = None;
        if let Some(id) = from {
            self.followups.unmark(id);
        } else {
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
        let typed = self
            .followups
            .typed()
            .map(|(text, along)| (text.to_owned(), along));
        self.followups.direction.take()?;
        self.followups.sent_at = None;
        self.followups.load = None;
        self.followups.halt();
        self.followups.from = None;
        let Some((text, along)) = typed else {
            return Some("Yönlendirme doğrulanamadı. Mesaj sırada duruyor.");
        };
        if matches!(self.followups.pending, Some(Action::Add | Action::AddLive)) {
            self.followups.restored = text.trim_end().to_owned();
        }
        let text = before(&text, &self.draft.text());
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
impl Tab {
    /// Check the combined draft, including its separator, before prepending
    /// anything that would be truncated at the next save.
    pub(crate) fn fits_recovered_draft(&self, text: &str, files: usize) -> bool {
        self.pictures.len() + files <= huddlemux_core::picture::MOST
            && before(text, &self.draft.text()).len() <= crate::composer::MOST
    }
}
impl App {
    pub(crate) fn queue_files(&mut self, paths: Vec<PathBuf>) -> Task<Msg> {
        self.queue_action(Action::Attach(Attachment::Drop(paths)))
    }
    fn queue_attach(&mut self, source: Attachment) -> Task<Msg> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let t = self.current();
        if t.followups.editing.is_none()
            || !t.followups.reading.is_empty() && !matches!(source, Attachment::Drop(_))
        {
            return Task::none();
        }
        let dir = t.ssh.is_none().then(|| t.chat.cwd.clone());
        let blind = self.no_pictures();
        if !matches!(source, Attachment::Paste)
            && !self.reads_files()
            && let Some(reason) = &blind
        {
            self.tab().error.clone_from(reason);
            return Task::none();
        }
        let key = NEXT.fetch_add(1, Ordering::Relaxed);
        // Iced can deliver one event per file in a single drop.
        self.tab().followups.reading.push(key);
        Task::perform(source.read(dir, blind, self.no_files()), |r| r).then(move |r| match r {
            Ok(None) => iced::clipboard::read()
                .map(move |text| Msg::Queue(Action::Opened(key, Ok(Opened::Text(text))))),
            Ok(Some(found)) => Task::done(Msg::Queue(Action::Opened(key, Ok(found)))),
            Err(e) => Task::done(Msg::Queue(Action::Opened(key, Err(e)))),
        })
    }
    fn queue_opened(&mut self, key: u64, result: Result<Opened, String>) -> Task<Msg> {
        let front = self.current().followups.reading.contains(&key) && self.page == Page::Chat;
        let Some(t) = self
            .tabs
            .iter_mut()
            .find(|t| t.followups.reading.contains(&key))
        else {
            return Task::none();
        };
        let f = &mut t.followups;
        f.reading.retain(|k| *k != key);
        let Some((_, draft)) = &mut f.editing else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        if front {
            tasks.push(operation::focus(crate::composer::queue::EDITOR));
        }
        let (text, files) = match result {
            Ok(Opened::Text(text)) => (text, Vec::new()),
            Ok(Opened::Files {
                files,
                mut mentions,
            }) => {
                if !mentions.is_empty() {
                    let pos = draft.cursor().position;
                    if draft
                        .line(pos.line)
                        .and_then(|line| line.text.get(..pos.column)?.chars().next_back())
                        .is_some_and(|c| !c.is_whitespace())
                    {
                        mentions.insert(0, ' ');
                    }
                }
                ((!mentions.is_empty()).then_some(mentions), files)
            }
            Err(reason) => {
                t.error = reason;
                return Task::batch(tasks);
            }
        };
        if let Some(text) = text {
            draft.perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                Arc::new(text),
            )));
        }
        for (id, file) in files {
            match file
                .and_then(|file| pictures::admit(&mut f.edit_pictures, id, file, t.ssh.is_some()))
            {
                Ok(task) => tasks.push(task),
                Err(reason) => t.error = reason,
            }
        }
        Task::batch(tasks)
    }
    pub fn queue_action(&mut self, action: Action) -> Task<Msg> {
        let t = self.current();
        let action = match action {
            Action::Opened(key, result) => return self.queue_opened(key, result),
            Action::SteerHere(id, turn) if (id, turn) == (t.id, t.turn) => Action::Steer,
            Action::SteerHere(..) => return Task::none(),
            other => other,
        };
        let sends = matches!(
            action,
            Action::Now | Action::Add | Action::AddLive | Action::Steer
        );
        let early = sends && t.along.reads();
        if self.page != Page::Chat || t.approval.is_some() || early {
            return Task::none();
        }
        let f = &t.followups;
        // Keep the text and files sent to the SSH host immutable until its reply.
        if matches!(f.pending, Some(Action::Save))
            || f.pending.is_some() && matches!(action, Action::Edit(_))
            || f.editing.is_some()
                && matches!(
                    action,
                    Action::Edit(_) | Action::Toggle | Action::Into(_) | Action::Remove(_)
                )
        {
            return Task::none();
        }
        match action {
            Action::Attach(source) => return self.queue_attach(source),
            Action::RemovePicture(index) => {
                if f.editing.is_some() && index < f.edit_pictures.len() {
                    self.tab().followups.edit_pictures.remove(index);
                    return operation::focus(crate::composer::queue::EDITOR);
                }
                return Task::none();
            }
            Action::Save => {
                if f.editing.is_none() || !f.reading.is_empty() || f.pending.is_some() {
                    return Task::none();
                }
                if !f.edit_pictures.is_empty()
                    && let Some(reason) = self.no_pictures()
                {
                    self.tab().error = reason;
                    return Task::none();
                }
                // A waiting message cannot be made into a command of ours.
                if f.changed()
                    .is_some_and(|text| self.judge(&text) != Line::Message)
                {
                    self.tab().error = "Sıradaki mesaj komuta dönüştürülemez.".into();
                    return Task::none();
                }
            }
            _ => (),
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
        let waiting = t.followups.direction.is_some() || !t.followups.live.is_empty();
        let action = match action {
            Action::Steer | Action::AddLive if !t.steers_draft() => return Task::none(),
            Action::Steer if waiting => Action::AddLive,
            Action::Keep(id) => {
                self.tab().followups.unmark(id);
                return Task::none();
            }
            Action::Into(id) if t.accepts_directions() && waiting => {
                self.tab().followups.request_steer(id);
                return Task::none();
            }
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
        if let Action::Edit(id) = action {
            self.tab().followups.unmark(id);
        }
        if self.current().ssh.is_some() && !here {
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
        let t = self.tab();
        let written = t.written();
        let f = &mut t.followups;
        match action {
            Action::Show => f.show = !f.show,
            Action::Steer if f.direction.is_none() => t.direct(written.text, None),
            // One that is on its way does not hold up the next one.
            Action::Add | Action::AddLive if t.busy && t.response.is_some() && !t.cancelled => {
                match t.followups.admit(written, t.turn) {
                    Ok(()) => {
                        if matches!(action, Action::AddLive)
                            && let Some(id) = t.followups.queue.rows().last().map(|r| r.id)
                        {
                            t.followups.request_steer(id);
                        }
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
                f.unmark(id);
                f.queue.remove(id);
                f.pictures.remove(&id);
            }
            Action::Edit(id) => {
                if let Some(e) = f.queue.rows().iter().find(|e| e.id == id).cloned() {
                    f.held |= !f.queue.paused;
                    f.queue.pause();
                    let mut text = text_editor::Content::with_text(&e.text);
                    text.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                    f.edit_pictures = f.pictures(id).to_vec();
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
                if let Some((id, text)) = f.edit_text() {
                    match f.queue.rewrite(id, text) {
                        Ok(()) => {
                            f.commit_pictures(id);
                            f.leave(t.busy);
                        }
                        Err(e) => t.error = e,
                    }
                }
            }
            Action::Leave => f.leave(t.busy),
            _ => (),
        }
        t.send_next_direction();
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
