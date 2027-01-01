//! Messages written during a turn: they wait for its end, or go into it when
//! the provider takes directions.
use crate::{
    along::Along,
    app::{App, Msg, Page, Popup, Tab, focus},
    composer::{Later, Line},
    pictures::{self, Shot, paste::Found},
    suite::SendRoute,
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
pub(crate) const MISSING_FILES: &str =
    "Sıradaki mesajın ekleri eksik. Düzenleyip yeniden ekle veya yalnızca metni kaydet.";

/// Local selections that a newer version of the remote queue cannot inherit.
#[derive(Default)]
pub(crate) struct Displaced {
    pub files: Vec<(Option<huddlemux_core::queue::Entry>, Message)>,
    /// A selected direction disappeared or a waiting row was replaced.
    pub changed: bool,
}

#[derive(Default)]
pub struct State {
    pub show: bool,
    /// This SSH queue lives in the local draft until the new session confirms
    /// a complete, paused import.
    pub(crate) staged: bool,
    pub queue: huddlemux_core::queue::Queue,
    /// What goes with the messages that wait, by their number.
    pictures: HashMap<u64, Vec<Shot>>,
    /// The host stores text and the attachment count. Check them before
    /// reattaching local files after a reconnect.
    reconnecting: Option<huddlemux_core::queue::Queue>,
    /// The host may have applied this edit before its acknowledgement was lost.
    unconfirmed_edit: Option<(u64, Message, u64)>,
    /// An explicit removal must not be undone when the reply is lost.
    pub(crate) removing: Option<u64>,
    /// Attached files for a remote queue addition that is still in flight.
    pub(crate) pending_pictures: Vec<Shot>,
    pub ready: bool,
    /// The exact turn and queue head explicitly selected for a restart.
    /// Never persisted or carried through a reconnect.
    pub(crate) interrupt: Option<(u64, u64)>,
    /// On SSH a draft must first become a confirmed queue entry.
    pub(crate) interrupt_add: bool,
    /// What goes out after an answer about Git.
    pub(crate) later: Option<Later>,
    pub can_steer: bool,
    /// The current Codex turn and its transport both accept native images.
    pub(crate) can_steer_images: bool,
    pub(crate) live_upload: Option<crate::ssh::files::LiveUpload>,
    /// On its way into the answer, until the assistant has read it.
    pub direction: Option<String>,
    /// Explicit live requests, in click order, distinct from normal follow-ups.
    live: Vec<u64>,
    // Only a request made *after* pausing can bypass the pause.
    paused_live: Vec<u64>,
    pub(crate) sent_at: Option<Instant>,
    /// The waiting message that it was. Without one it came from the box.
    from: Option<u64>,
    /// The words as they stood in the box, and the notes that are part of the direction.
    load: Option<(String, Along)>,
    pub(crate) pending: Option<Action>,
    /// A local stop overrides an outstanding SSH resume or add.
    pub(crate) halted_pending: bool,
    pub(crate) submitted: String,
    /// It was on its way to the queue of another computer when the connection broke.
    pub unsure: String,
    /// What was typed of it, without the notes and texts beside the box.
    pub(crate) typing: String,
    /// It was written in the panel, so the box of the chat never had it.
    pub(crate) beside: bool,
    /// Enter came before the other computer could take the message.
    pub(crate) entered: Option<crate::ssh::entered::Entered>,
    /// A previous, unconfirmed draft restored ahead of an SSH queue addition.
    pub(crate) restored: String,
    pub(crate) editing: Option<(u64, text_editor::Content)>,
    /// Staged separately so a cancellation or failed SSH write leaves the row intact.
    pub(crate) edit_pictures: Vec<Shot>,
    /// Tied to this edit, even if the same row is closed and reopened mid-read.
    pub(crate) reading: Vec<u64>,
    read_sources: HashMap<u64, Attachment>,
    pub(crate) retry_read: Option<Attachment>,
    /// The queue ran before an edit held it, and goes on after it.
    pub(crate) held: bool,
}
impl State {
    /// Nothing is sent until the user says so.
    pub(crate) fn halt(&mut self) {
        self.interrupt = None;
        self.interrupt_add = false;
        self.halted_pending = self.pending.is_some();
        self.live.clear();
        self.paused_live.clear();
        self.queue.pause();
        self.held = false
    }
    /// Something is on its way into the running answer, or waits for that.
    pub(crate) fn directs(&self) -> bool {
        self.direction.is_some() || !self.live.is_empty()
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
            if self.queue.paused {
                self.paused_live.push(id);
            }
            self.live.push(id);
        }
    }
    pub(crate) fn unmark(&mut self, id: u64) {
        self.paused_live.retain(|i| *i != id);
        self.live.retain(|i| *i != id)
    }
    /// Nothing that waits is meant for the running answer any more.
    pub(crate) fn unmark_all(&mut self) {
        self.paused_live.clear();
        self.live.clear()
    }
    pub(crate) fn next_steer(&self) -> Option<u64> {
        // Pausing automatic follow-ups still allows explicit live requests.
        // A stop issued after the request clears these IDs in halt().
        if self.editing.is_some()
            || self.queue.paused
                && !self
                    .live
                    .first()
                    .is_some_and(|id| self.paused_live.contains(id))
        {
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
        self.can_steer_images = false;
        self.live_upload = None;
        if !self.live.is_empty() {
            self.halt();
        }
    }
    /// The direction has not left the queue after all, so its message waits there as before.
    pub(crate) fn stays(&mut self) {
        (self.direction, self.live_upload) = (None, None);
        (self.sent_at, self.load, self.from) = (None, None, None)
    }
    /// It goes into the answer before the others that were marked for it.
    pub(crate) fn steers_first(&mut self, id: u64) {
        self.unmark(id);
        self.request_steer(id);
        if self.live.last() == Some(&id) {
            self.live.rotate_right(1)
        }
    }
    /// The queued entry id currently being steered into the running turn, if any.
    pub(crate) fn steered_id(&self) -> Option<u64> {
        self.from
    }
    /// The assistant has read the direction, so it waits no longer.
    pub(crate) fn taken(&mut self) -> Vec<Shot> {
        self.live_upload = None;
        self.sent_at = None;
        self.load = None;
        if let Some(id) = self.from.take() {
            self.queue.remove(id);
            return self.pictures.remove(&id).unwrap_or_default();
        }
        Vec::new()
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
    pub(crate) fn submitting_edit(&mut self, id: u64, text: &str, revision: u64) {
        self.unconfirmed_edit = Some((
            id,
            Message {
                text: text.to_owned(),
                pictures: self.edit_pictures.clone(),
            },
            revision,
        ));
    }
    /// Sending a new turn may include files even when live steering cannot.
    pub(crate) fn ordinary(text: &str) -> bool {
        (!text.trim_start().starts_with('/') || huddlemux_core::queue::path_message(text))
            && crate::composer::commands::shell(text).is_none()
    }
    pub(crate) fn steers_files(&self, files: &[Shot]) -> bool {
        files.is_empty()
            || self.can_steer_images
                && files
                    .iter()
                    .all(|s| s.file.known() || pictures::named(&s.file.path))
    }
    pub(crate) fn goes_in(&self, entry: &huddlemux_core::queue::Entry) -> bool {
        !self.missing_files(entry)
            && Self::ordinary(&entry.text)
            && self.steers_files(self.pictures(entry.id))
    }
    pub(crate) fn missing_files(&self, entry: &huddlemux_core::queue::Entry) -> bool {
        !self.staged
            && entry
                .expected_files
                .is_some_and(|n| n != self.pictures(entry.id).len())
    }
    pub(crate) fn edit_missing(&self) -> Option<u64> {
        let (id, _) = self.editing.as_ref()?;
        self.queue
            .rows()
            .iter()
            .find(|r| r.id == *id && self.missing_files(r))
            .map(|r| r.id)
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
    /// A rejected write cannot be confirmed later by a coincidental text match.
    /// The editor and its staged files still belong to the user.
    pub(crate) fn rejected_write(&mut self) {
        self.unconfirmed_edit = None;
        self.removing = None;
    }
    /// Files and requests to steer belong to the exact message that was selected.
    /// A change confirmed for this window already has its own handling.
    pub(crate) fn displaced(
        &mut self,
        remote: &huddlemux_core::queue::Queue,
        action: Option<&Action>,
    ) -> Displaced {
        let removed = match action {
            Some(Action::Remove(id) | Action::Resolve(_, id, _, false)) => Some(*id),
            _ => None,
        };
        // Saving confirms the edited contents, but never a change of position.
        let own = match action {
            Some(Action::Save) => self.editing.as_ref().map(|(id, _)| *id),
            _ => removed,
        };
        // Appending rows is safe. A replacement or reorder must not change
        // what goes next. Account for a requested move and the host's
        // promotion of the direction that is already on its way.
        let moved = match action {
            Some(Action::Earlier(id) | Action::Later(id) | Action::End(id)) => Some(*id),
            _ => None,
        };
        let waiting = |e: &&huddlemux_core::queue::Entry| {
            Some(e.id) != removed && Some(e.id) != moved && !self.goes(e.id)
        };
        let mut incoming = remote.rows().iter().filter(waiting);
        let changed = self
            .queue
            .rows()
            .iter()
            .filter(waiting)
            .any(|row| incoming.next().is_none_or(|new| new.id != row.id));
        let mut displaced = Displaced {
            changed,
            ..Displaced::default()
        };
        for row in self.queue.rows() {
            if Some(row.id) == own {
                continue;
            }
            let current = remote.rows().iter().find(|new| new.id == row.id);
            if current.is_some_and(|new| same_row(row, new)) {
                continue;
            }
            // A successful retry can also reveal another window's edit.
            // Plain text rows can be sent automatically just like files.
            displaced.changed |= current.is_some() || self.wants_steer(row.id);
            if let Some(pictures) = self.pictures.remove(&row.id) {
                let text = row.text.clone();
                displaced
                    .files
                    .push((Some(row.clone()), Message { text, pictures }));
            }
        }
        displaced
    }
    pub(crate) fn reconcile(
        &mut self,
        remote: &huddlemux_core::queue::Queue,
        recover_text: impl Fn(u64) -> bool,
    ) -> Displaced {
        let previous = self.reconnecting.take();
        let old = previous.as_ref().unwrap_or(&self.queue);
        let pair = |id| {
            let before = old.rows().iter().find(|e| e.id == id);
            let now = remote.rows().iter().find(|e| e.id == id);
            before.zip(now).filter(|(a, b)| a.turn == b.turn)
        };
        let same = |id| pair(id).is_some_and(|(a, b)| same_row(a, b));
        let confirmed = self
            .unconfirmed_edit
            .take()
            .filter(|(id, submitted, revision)| {
                pair(*id).is_some_and(|(_, now)| {
                    now.text == submitted.text
                        && *revision == now.file_revision
                        && now
                            .expected_files
                            .is_none_or(|n| n == submitted.pictures.len())
                })
            });
        let removing = self.removing.take();
        let mut recovered = Displaced::default();
        for row in old.rows() {
            if same(row.id) {
                continue;
            }
            recovered.changed |= self.wants_steer(row.id);
            // Host-only changes cannot carry our files to a different message.
            // An open edit below already has the user's latest set of files.
            let pictures = self.pictures.remove(&row.id);
            if (pictures.is_some() || recover_text(row.id))
                && self.editing.as_ref().is_none_or(|(id, _)| *id != row.id)
                && confirmed.as_ref().is_none_or(|(id, _, _)| *id != row.id)
                && (removing != Some(row.id) || remote.rows().iter().any(|e| e.id == row.id))
            {
                recovered.files.push((
                    Some(row.clone()),
                    Message {
                        text: row.text.clone(),
                        pictures: pictures.unwrap_or_default(),
                    },
                ));
            }
        }
        if let Some((id, submitted, _)) = confirmed {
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
                recovered.files.push((original, edit));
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
        self.read_sources.clear();
        self.retry_read = None;
        if std::mem::take(&mut self.held) {
            self.queue.paused = false;
            self.ready = !busy
        }
    }
}
fn same_row(a: &huddlemux_core::queue::Entry, b: &huddlemux_core::queue::Entry) -> bool {
    a.id == b.id
        && a.turn == b.turn
        && a.text == b.text
        && a.file_revision == b.file_revision
        && b.expected_files
            .is_none_or(|n| a.expected_files.is_none_or(|old| n == old))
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
        let job = tokio::task::spawn_blocking(move || {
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
        });
        tokio::time::timeout(Duration::from_secs(15), job)
            .await
            .map_err(|_| "Dosya okuma zaman aşımına uğradı.")?
            .map_err(|_| "Dosyalar okunamadı.")?
    }
}
const QUOTES_WAIT: &str =
    "Önceki konuşma ilk mesajınla birlikte gidecek. Komut bitince gönder, yazdığın kutuda duruyor.";
#[derive(Debug, Clone)]
pub enum Action {
    /// Internal ownership markers. Only the handoff form starts these writes.
    Handoff,
    Import,
    /// Prepare the first message without starting an assistant or a session.
    DraftHead(u64, u64),
    Resolve(u64, u64, String, bool),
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
    /// Stop this answer, then send the queue head (or first enqueue the draft).
    Interrupt(u64, u64, Option<u64>),
    /// A waiting message goes into the running turn.
    Into(u64),
    /// Leave a staged direction in the ordinary queue.
    Keep(u64),
    Toggle,
    Earlier(u64),
    Later(u64),
    End(u64),
    Remove(u64),
    Edit(u64),
    Text(text_editor::Action),
    Attach(Attachment),
    CancelRead(u64),
    Opened(u64, Result<Opened, String>),
    RemovePicture(usize),
    Save,
    /// Explicitly discard an attachment expectation on this version only.
    SaveText(u64, u64, String),
    Leave,
}
impl Action {
    /// What can be done while the first message of the queue is being read there.
    fn leaves_alone(&self, first: u64) -> bool {
        match self {
            Self::Add | Self::AddLive | Self::Now | Self::Steer | Self::SteerHere(..) => true,
            Self::Toggle => true,
            Self::Into(id) | Self::Keep(id) | Self::Remove(id) => *id != first,
            _ => false,
        }
    }
}
impl Tab {
    pub(crate) fn has_ssh_agent_limit(&self, prefs: &crate::platform::Prefs) -> bool {
        self.agent_limit.is_some() || prefs.agent_limits.get(self.chat.connection, true).is_some()
    }
    /// The session under which the chat lists have this chat. During a first answer
    /// it is not the identity of the chat yet, only the row that belongs to it.
    pub(crate) fn listed_id(&self) -> Option<&str> {
        self.chat.id.as_deref().or_else(|| {
            let named = match &self.ssh {
                Some(s) => &s.live_session,
                None => &self.aides.named,
            };
            let (turn, id) = named.as_ref()?;
            (self.busy && *turn == self.turn).then_some(id.as_str())
        })
    }
    pub(crate) fn interrupt_session(&self) -> Option<&str> {
        self.chat.id.as_deref().or_else(|| {
            self.aides
                .named
                .as_ref()
                .filter(|(turn, _)| *turn == self.turn)
                .map(|(_, id)| id.as_str())
        })
    }
    pub(crate) fn can_interrupt(&self) -> bool {
        let f = &self.followups;
        self.busy
            && !self.cancelled
            && self.response.is_some()
            && !self.waiting()
            && !self.loading
            && !self.makes()
            && !self.brings()
            && !self.runs_there()
            && self.transfer.is_none()
            && self.carry.is_none()
            && self.picks.is_empty()
            && f.direction.is_none()
            && f.live.is_empty()
            && f.pending.is_none()
            && f.editing.is_none()
            && !f.queue.paused
            && f.interrupt.is_none()
            && self.interrupt_session().is_some()
    }
    pub(crate) fn interrupt_head(&mut self) {
        let Some(row) = self.followups.queue.rows().first() else {
            return;
        };
        self.followups.interrupt = Some((self.turn, row.id));
        self.followups.ready = false;
        self.cancelled = true;
        self.notice = crate::app::STOPPING.into();
    }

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
    pub(crate) fn direct(&mut self, text: String, from: Option<u64>) {
        if let Err(e) = huddlemux_core::queue::validate(&text) {
            if from.is_some() {
                self.followups.halt();
            }
            self.error = e;
            return;
        }
        if let Some(id) = from
            && let Err(why) = self
                .followups
                .pictures(id)
                .iter()
                .try_for_each(Shot::verify_selection)
        {
            self.followups.halt();
            self.error = why;
            return;
        }
        let worker = self.worker.as_ref();
        let pictures = from
            .into_iter()
            .flat_map(|id| self.followups.pictures(id))
            .map(|shot| shot.file.clone())
            .collect();
        if worker.is_some_and(|w| w.steer(self.turn, text.clone(), pictures)) {
            self.on_way(text, from)
        } else {
            if from.is_some() {
                self.followups.halt();
            }
            self.error = "Mesaj yanıta iletilemedi. Yeniden dene.".into()
        }
    }
    /// The box is free for the next message while the assistant has not read this one.
    pub(crate) fn on_way(&mut self, text: String, from: Option<u64>) {
        self.followups.sent_at = Some(Instant::now());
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
        self.followups.live_upload = None;
        self.followups.sent_at = None;
        self.followups.load = None;
        self.followups.halt();
        self.followups.from = None;
        let Some((text, along)) = typed else {
            return Some("Asistanın mesajı okuyup okumadığı bilinmiyor. Mesaj sırada duruyor.");
        };
        if matches!(self.followups.pending, Some(Action::Add | Action::AddLive)) {
            self.followups.restored = text.trim_end().to_owned();
        }
        let text = before(&text, &self.draft.text());
        self.along = along.join(std::mem::take(&mut self.along));
        self.draft = text_editor::Content::with_text(&text);
        let end = text_editor::Action::Move(text_editor::Motion::DocumentEnd);
        self.draft.perform(end);
        Some("Asistanın mesajı okuyup okumadığı bilinmiyor. Yazdıkların kutuda.")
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
        let f = &mut self.tab().followups;
        f.retry_read = None;
        f.read_sources.insert(key, source.clone());
        f.reading.push(key);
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
        let source = f.read_sources.remove(&key);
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
                f.retry_read = source;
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
                Err(reason) => {
                    f.retry_read.clone_from(&source);
                    t.error = reason;
                }
            }
        }
        Task::batch(tasks)
    }
    pub(crate) fn offers_interrupt(&self) -> bool {
        let t = self.current();
        t.can_interrupt()
            && match &t.ssh {
                None => t.worker.is_some(),
                Some(s) => {
                    !s.starting
                        && !s.uncertain
                        && !s.asks()
                        && s.key != 0
                        && self.ssh_writable()
                        && self.no_copy_there().is_none()
                        && self.ssh_link().is_some_and(|l| {
                            l.queue
                                && (!t.has_ssh_agent_limit(&self.prefs)
                                    || l.knows(huddlemux_core::remote::bridge::SUBAGENT_LIMIT))
                        })
                }
            }
    }
    fn interrupt_send(&mut self, tab: u64, turn: u64, id: Option<u64>) -> Task<Msg> {
        let t = self.current();
        let head = t.followups.queue.rows().first();
        if self.page != Page::Chat
            || (t.id, t.turn) != (tab, turn)
            || !self.offers_interrupt()
            || head.map(|e| e.id) != id
        {
            return Task::none();
        }
        let (text, files) = if let Some(row) = head {
            if t.followups.missing_files(row) || !State::ordinary(&row.text) {
                return Task::none();
            }
            (row.text.clone(), t.followups.pictures(row.id))
        } else {
            if !self.writes() || self.drafted() != Line::Message {
                return Task::none();
            }
            (t.written().text, t.pictures.as_slice())
        };
        // Do not stop useful work for a message we already know cannot go.
        if !files.is_empty() {
            if let Some(why) = self.no_pictures() {
                self.tab().error = why;
                return Task::none();
            }
            let checked = files
                .iter()
                .map(|s| {
                    s.verify_selection()?;
                    if t.ssh.is_some() {
                        crate::ssh::files::open(&s.file.path)
                    } else {
                        huddlemux_core::picture::Picture::open(&s.file.path)
                    }
                })
                .collect::<Result<Vec<_>, _>>();
            if let Err(why) = checked.and_then(|p| huddlemux_core::picture::fit(&p)) {
                self.tab().error = why;
                return Task::none();
            }
        }
        if let Err(why) = huddlemux_core::queue::validate(&text) {
            self.tab().error = why;
            return Task::none();
        }
        if self.suite_check_secrets(SendRoute::Interrupt(id)) {
            return Task::none();
        }
        if id.is_none() {
            let add = self.queue_checked(Action::Add, true);
            let t = self.tab();
            if t.ssh.is_some() {
                t.followups.interrupt_add = matches!(t.followups.pending, Some(Action::Add));
                return add;
            }
            if t.followups.queue.rows().is_empty() {
                return add;
            }
        }
        let t = self.tab();
        t.interrupt_head();
        if t.ssh.is_some() {
            return self.ssh_interrupt(tab);
        }
        if let Some(worker) = &t.worker {
            worker.cancel();
        }
        Task::none()
    }
    pub fn queue_action(&mut self, action: Action) -> Task<Msg> {
        if matches!(self.popup, Some(Popup::Waiting(_))) {
            self.close_popup()
        }
        let on_way = self.current().followups.direction.is_some();
        let task = self.queue_checked(action, false);
        let t = self.tab();
        if on_way || t.followups.direction.is_none() {
            return task;
        }
        // It stands at the end of the chat now, like every message that was just sent.
        (t.follow, t.scroll) = (true, 0.);
        Task::batch([task, crate::app::bottom()])
    }
    fn queue_checked(&mut self, action: Action, interrupt_checked: bool) -> Task<Msg> {
        // A read belongs to its edit, even when a different tab is locked.
        if let Action::Opened(key, result) = action {
            return self.queue_opened(key, result);
        }
        let t = self.current();
        if t.transfer.is_some()
            || matches!(action, Action::Handoff | Action::Import)
            || matches!(t.followups.pending, Some(Action::Handoff | Action::Import))
        {
            return Task::none();
        }
        if self.pastes()
            && matches!(
                action,
                Action::Interrupt(_, _, None)
                    | Action::SteerHere(..)
                    | Action::Steer
                    | Action::Now
                    | Action::AddLive
            )
        {
            return Task::none();
        }
        // During a queued upload the host still has the head. Replacing the
        // local queue before its claim completes would restore it twice.
        // The message that began the turn stays as it is until somebody has read it.
        let first = t.watched_first();
        let alone = |first| t.busy && action.leaves_alone(first);
        if (t.uploading_head() || first.is_some_and(|first| !alone(first)))
            && !matches!(action, Action::Show)
        {
            return Task::none();
        }
        let action = match action {
            Action::Resolve(..) => return self.ssh_follow(action),
            Action::SaveText(tab, id, version)
                if tab == t.id
                    && t.followups.edit_missing() == Some(id)
                    && t.followups.edit_pictures.is_empty()
                    && t.ssh.as_ref().is_some_and(|s| s.queue_version == version) =>
            {
                Action::Save
            }
            Action::SaveText(..) => return Task::none(),
            Action::Save
                if t.followups.edit_missing().is_some() && t.followups.edit_pictures.is_empty() =>
            {
                self.tab().error = MISSING_FILES.into();
                return Task::none();
            }
            Action::DraftHead(tab, id) => {
                let f = &t.followups;
                if t.id != tab
                    || self.page != Page::Chat
                    || self.pastes()
                    || t.occupied()
                    || t.brings()
                    || t.along.reads()
                    || f.editing.is_some()
                    || !f.queue.paused
                    || f.queue.rows().first().is_none_or(|row| row.id != id)
                    || !(t.detached_queue() || t.ssh.is_none() && t.carry.is_some())
                {
                    return Task::none();
                }
                if !t.draft.text().trim().is_empty() || t.laden() {
                    self.tab().error =
                        "Önce taslağını gönder veya temizle. Sıra duraklatıldı.".into();
                    return Task::none();
                }
                let t = self.tab();
                let f = &mut t.followups;
                let text = f.queue.rows()[0].text.clone();
                f.queue.remove(id);
                if f.queue.rows().is_empty() {
                    f.staged = false;
                    f.show = false;
                }
                t.pictures = f.pictures.remove(&id).unwrap_or_default();
                t.take_back(&text);
                return focus();
            }
            Action::Interrupt(tab, turn, id) => return self.interrupt_send(tab, turn, id),
            Action::Toggle if t.followups.interrupt.is_some() => {
                self.tab().followups.halt();
                return Task::none();
            }
            _ if t.followups.interrupt.is_some() && !matches!(action, Action::Show) => {
                return Task::none();
            }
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
            Action::CancelRead(key) => {
                if f.reading.contains(&key) {
                    let f = &mut self.tab().followups;
                    f.retry_read = f.read_sources.remove(&key);
                    f.reading.retain(|id| *id != key);
                }
                return operation::focus(crate::composer::queue::EDITOR);
            }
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
        let text = t.draft.text();
        let slash = !State::ordinary(&text);
        let action = match action {
            Action::Now if !t.busy || slash => return self.update(Msg::Send),
            Action::Now if !self.prefs.direct && t.steers_draft() => Action::Steer,
            Action::Now => Action::Add,
            other => other,
        };
        // The quotes wait for the first message. Whatever goes into the running command, or
        // into the queue of the other computer, would go there without them.
        let waits = t.busy && t.quotes_wait();
        let action = match action {
            Action::Add if waits && t.ssh.is_none() => Action::Add,
            Action::Steer | Action::AddLive if waits && t.ssh.is_none() => Action::Add,
            Action::Add | Action::Steer | Action::AddLive | Action::Into(_) if waits => {
                self.tab().error = QUOTES_WAIT.into();
                return Task::none();
            }
            other => other,
        };
        if f.staged {
            match action {
                Action::Toggle
                    if t.chat.id.is_some()
                        && !t.detached_queue()
                        && !t.busy
                        && !t.loading
                        && self.ssh_writable()
                        && self.ssh_link().is_some_and(|l| {
                            l.queue
                                && l.knows(crate::transfer::QUEUE_HANDOFF)
                                && (f.shots().next().is_none()
                                    || l.knows(huddlemux_core::remote::bridge::QUEUE_FILES))
                        }) =>
                {
                    let id = t.id;
                    let req = self.tab().import_queue();
                    return self.ssh_request(id, crate::ssh::Op::Queue, req);
                }
                Action::Toggle
                | Action::Into(_)
                | Action::AddLive
                | Action::Add
                | Action::Steer => {
                    self.tab().error = "Aktarılan sıra ilk yanıttan sonra uzak sohbete kaydedilir. Mesajın gönderilmedi.".into();
                    return Task::none();
                }
                Action::Save => {
                    if let Some((_, text)) = f.edit_text()
                        && let Err(why) = huddlemux_core::queue::validate(&text)
                    {
                        self.tab().error = why;
                        return Task::none();
                    }
                }
                _ => {}
            }
        }
        let route = match action {
            Action::Add if !interrupt_checked => Some(SendRoute::Add),
            Action::AddLive => Some(SendRoute::Live),
            Action::Steer => Some(SendRoute::Steer),
            Action::Into(id) => Some(SendRoute::Into(id)),
            Action::Save => f.editing.as_ref().map(|(id, _)| SendRoute::Edit(*id)),
            _ => None,
        };
        if route.is_some_and(|route| self.suite_check_secrets(route)) {
            return Task::none();
        }
        if matches!(action, Action::Toggle) {
            self.tab().followups.paused_live.clear();
        }
        let t = self.current();
        let (tab, f) = (t.id, &t.followups);
        let waiting = f.directs();
        // Over SSH nothing goes in either while nobody has read the message that began the
        // turn, or while the queue there is being changed.
        let held = waiting || t.first_unread() || t.ssh.is_some() && f.pending.is_some();
        // After a break that message still is the first one of the queue there.
        let queued = waiting || t.watched_first().is_some();
        let action = match action {
            Action::Steer | Action::AddLive if !t.steers_draft() => return Task::none(),
            // Stage pictures with a row ID before handing them off. Until the
            // provider acknowledges that exact row the files remain recoverable.
            Action::Steer if queued || !t.pictures.is_empty() => Action::AddLive,
            Action::Keep(id) => {
                self.tab().followups.unmark(id);
                return Task::none();
            }
            Action::Into(id) if t.accepts_directions() && held => {
                self.tab().followups.request_steer(id);
                return self.ssh_steers(tab);
            }
            other => other,
        };
        let here = f.staged
            || matches!(
                action,
                Action::Show | Action::Edit(_) | Action::Text(_) | Action::Leave
            );
        let closes = matches!(action, Action::Save | Action::Leave);
        if let Action::Remove(id)
        | Action::Edit(id)
        | Action::Earlier(id)
        | Action::Later(id)
        | Action::End(id) = action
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
            Action::End(id) => f.queue.to_end(id),
            Action::Remove(id) => {
                f.unmark(id);
                f.queue.remove(id);
                f.pictures.remove(&id);
                if f.queue.rows().is_empty() {
                    f.staged = false;
                }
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
        let restart = t.followups.interrupt.take();
        let front = t.followups.queue.rows().first().map(|e| (t.turn, e.id));
        if restart.is_some() && restart != front {
            t.followups.halt();
            return Task::none();
        }
        if t.busy || t.brings() || t.followups.staged || t.followups.queue.rows().is_empty() {
            return Task::none();
        }
        // What waits is no answer to a question that is still open, so it goes after that.
        let asks = t.asks_openly() && restart.is_none();
        if t.runs_there() || asks || t.watched_first().is_some() {
            // `go_on` asks again until the answer in the terminal is over, or until it is
            // known that somebody has read the message before.
            t.followups.ready = true;
            return Task::none();
        }
        if t.waiting()
            || t.loading
            || t.transfer.is_some()
            // Only behind a command nobody has to look at the quotes once more.
            || t.carry.is_some() && !(t.quotes_wait() && t.ssh.is_none())
            || t.cancelled && restart.is_none()
            || t.followups.editing.is_some()
        {
            // An open edit lets the queue go on when it closes.
            let held = t.followups.held && t.followups.editing.is_some();
            t.followups.halt();
            t.followups.held = held;
            return Task::none();
        }
        if t.ssh.is_some()
            && t.followups
                .queue
                .rows()
                .first()
                .is_some_and(|r| t.followups.missing_files(r))
        {
            t.followups.halt();
            t.followups.show = true;
            t.error = MISSING_FILES.into();
            return Task::none();
        }
        if t.ssh.is_none()
            && !t.followups.queue.paused
            && let Some(head) = t.followups.queue.rows().first()
            && let Err(why) = t
                .followups
                .pictures(head.id)
                .iter()
                .try_for_each(Shot::verify_selection)
        {
            t.followups.halt();
            t.followups.show = true;
            t.error = why;
            return Task::none();
        }
        let Some(entry) = t.followups.queue.next_after(true) else {
            return Task::none();
        };
        if restart.is_some() {
            // The stopped turn is complete. The new upload is independently
            // cancellable and may be resumed if the connection fails.
            t.cancelled = false;
        }
        if let Some(s) = &mut t.ssh {
            s.claim = Some(entry.clone());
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
