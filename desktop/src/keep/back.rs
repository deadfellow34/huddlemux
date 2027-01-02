//! Brings back what was kept: the chats that were open, and what was written
//! in those that were closed. Nothing is sent, and nobody is connected to.
use super::{
    Event, Keep, Mark, TITLE, entry,
    file::{Entry, Kept, Waiting, Words, bounded},
    number, words,
};
use crate::{
    app::{App, Msg, Tab, blocking, focus},
    pictures,
    platform::tilde,
    ssh::{Target, moved},
    toast::Toast,
    worker::{Message, Output},
};
use huddlemux_core::{chat::Chat, system, time};
use iced::{
    Task,
    widget::text_editor::{Action, Content, Motion},
};
use std::{path::PathBuf, time::Instant};

const HELD: &str =
    "Bu sohbet başka bir Huddlemux penceresinde de açık. Buradan yazarsan burada sürer.";
const GONE: &str =
    "Bu sohbetin kaydı bulunamadı. Yazdıkların burada, gönderirsen yeni bir sohbet başlar.";
const UNREAD: &str =
    "Bu sohbetin kaydı şu an okunamıyor, sonraki açılışta yeniden denenecek. Yazdıkların silinmez.";
const LEFT: &str = "Burada açık olan sohbetin kaydı bulunamadı, yerine yeni bir sohbet açıldı.";
const ALONE: &str = "Son mesajın yanıtsız kaldı ve burada duruyor. İstersen yeniden gönder.";
const ASTRAY: &str = "Son mesajın yanıtsız kaldı. Yeniden göndermeden önce soldaki listeye bak, sohbet orada olabilir.";
const CUT: &str = "Metnin 96 KiB sınırını aştığı için sonu saklanamadı.";
const SHORT: &str =
    "Göndermediğin yazılar 2 MiB sınırını aştığı için bu sohbettekilerin bir kısmı saklanamadı.";
const CARRIED: &str = "Aktardığın geçmiş saklanmadı. Gerekiyorsa eski sohbetten yeniden aktar.";
const UNCHANGED: &str =
    "Asistan değişikliği saklanmadı, sohbet önceki asistanla açıldı. İstersen yeniden değiştir.";
const PAUSED: &str = "Sıra duraklatıldı, sen sürdürene kadar gönderilmez.";
const CHANGED: &str =
    "Uzak sıra değişti. Eşleşmeyen mesaj ve ekleri taslağa döndü. Göndermeden önce kontrol et.";
const FULL: &str = "Taslakta yer yok. Taslağı boşaltıp sohbeti yeniden açınca kalan mesaj ve ekleri kurtarabilirsin.";

/// Seconds between the end of a turn here and the last line of its log.
const ELSEWHERE: i64 = 60;

/// What is looked up before the history of a chat is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The folder of the chat is there.
    pub folder: bool,
    /// Another Ortak writes in it.
    pub held: bool,
}
fn look(chat: &Chat) -> Look {
    let name = chat.remote.as_ref().or(chat.id.as_ref());
    // Chats with an API are locked in their own way, and tell it when sending.
    let name = name.filter(|_| crate::platform::keeps() && !chat.connection.api());
    Look {
        folder: chat.cwd.is_dir(),
        held: name.is_some_and(|id| system::session_lock(chat.connection, id).is_err()),
    }
}
/// A chat that was closed and never sent. Its toast can undo that.
pub(super) struct Stash {
    tab: Box<Tab>,
    place: usize,
    told: bool,
}

/// A model and an effort.
pub(super) type Picks = (Option<String>, Option<String>);
fn pick(t: &mut Tab, (model, effort): Picks) {
    let old = &mut t.chat;
    old.model = model.or(old.model.take());
    old.effort = effort.or(old.effort.take())
}
/// Puts words where they were written, and returns what is different now.
fn give(t: &mut Tab, words: Words) -> String {
    let mut text = words.text;
    let mut shots = words.pictures;
    for held in words.held {
        t.recover_held(Message {
            text: held.text,
            pictures: pictures::restore(held.pictures),
        });
    }
    if words.staged && t.ssh.is_some() && t.followups.queue.rows().is_empty() {
        let f = &mut t.followups;
        for row in words.remote.into_iter().rev() {
            if f.queue.rows().iter().any(|entry| entry.id == row.id)
                || huddlemux_core::queue::validate(&row.message.text).is_err()
            {
                text = crate::follow::before(&row.message.text, &text);
                shots.splice(0..0, row.message.pictures);
                continue;
            }
            f.put_back(
                huddlemux_core::queue::Entry {
                    id: row.id,
                    turn: row.turn,
                    text: row.message.text,
                    expected_files: Some(row.message.pictures.len()),
                    file_revision: row.file_revision,
                },
                pictures::restore(row.message.pictures),
            );
            if let Some(edit) = row.edit {
                f.editing = Some((row.id, Content::with_text(&edit.text)));
                f.edit_pictures = pictures::restore(edit.pictures);
            }
        }
        f.staged = !f.queue.rows().is_empty();
    }
    for Waiting {
        text: more,
        pictures,
    } in words.queue
    {
        let message = Message {
            text: more.clone(),
            pictures: pictures::restore(pictures.clone()),
        };
        // Earlier versions stored an unanswered SSH message as a local row.
        // Giving it a host row number would lose it on the next queue read.
        if t.ssh.is_some() {
            t.recover_held(message);
        } else if t.followups.admit(message, t.turn).is_err() {
            text = format!("{more}\n\n{text}");
            shots.splice(0..0, pictures);
        }
    }
    t.pictures = pictures::restore(shots);
    let (text, talks) = crate::along::talk::apart(&text);
    t.along = words.along;
    t.along.take_in(talks);
    t.followups.halt();
    t.followups.ready = false;
    if !t.followups.queue.rows().is_empty() {
        t.followups.show = true;
        t.notice = PAUSED.into()
    }
    t.draft = Content::with_text(&text);
    t.draft.perform(Action::Move(Motion::DocumentEnd));
    // Queue recovery and excerpt parsing above can both change the prefix.
    // Reuse the restored shots so later removals still invalidate the group.
    if let Some(prefix) = words.restored
        && let Some(held) = &mut t.held
        && prefix.matches(&text, &pictures::selections(&t.pictures))
    {
        held.restored = Some(Message {
            text: text[..prefix.bytes].to_owned(),
            pictures: t.pictures[..prefix.files].to_vec(),
        });
    }
    // Only a chat without a name can have begun somewhere else.
    let astray = t.chat.id.is_none() && !t.chat.connection.api();
    let told = [
        (words.sent && !astray).then_some(ALONE),
        (words.sent && astray).then_some(ASTRAY),
        words.cut.then_some(CUT),
        words.short.then_some(SHORT),
        words.carried.then_some(CARRIED),
        words.unchanged.then_some(UNCHANGED),
    ];
    told.into_iter().flatten().collect::<Vec<_>>().join(" ")
}
impl Entry {
    /// The chat as it stood in the list, and what is different now. Its history
    /// comes when it is shown.
    fn tab(self, id: u64) -> Option<(Tab, String)> {
        let mut chat = Chat::at(self.connection, self.dir, self.model).ok()?;
        chat.effort = self.effort;
        chat.account = self.account;
        chat.id = self.id;
        let title = if self.title.is_empty() {
            TITLE.into()
        } else {
            self.title
        };
        let mut tab = Tab::new(id, chat, title);
        (tab.agent_limit, tab.hands) = (self.agent_limit, self.hands);
        // One with a name finds its size under that.
        let unsent = tab.chat.id.is_none();
        tab.size = crate::size::State::of(self.context_size.filter(|_| unsent));
        tab.named = self.named && tab.chat.id.is_none();
        tab.place = self.place;
        let told = give(&mut tab, self.words);
        Some((tab, told))
    }
    /// Whether this chat is meant. One that was never sent has no name: on
    /// another computer the next new chat there gets its words.
    fn is(&self, t: &Tab) -> bool {
        let far = t.ssh.as_ref().map(|s| &s.space);
        self.space.as_ref() == far
            && match (&self.id, &t.chat.id) {
                (Some(a), Some(b)) => a == b && self.connection == t.chat.connection,
                (None, None) => {
                    far.is_some()
                        && t.docs.is_empty()
                        && (!self.words.staged || self.connection == t.chat.connection)
                }
                _ => false,
            }
    }
}
/// Nobody has touched this chat.
pub(super) fn blank(t: &Tab) -> bool {
    t.docs.is_empty()
        && blank_words(t)
        && t.chat.id.is_none()
        && t.worker.is_none()
        && !t.busy
        && !t.waiting()
}

impl Keep {
    pub(crate) fn defer_queue_edits(
        &mut self,
        t: &Tab,
        edits: Vec<(huddlemux_core::queue::Entry, Message)>,
    ) {
        if edits.is_empty() {
            return;
        }
        let remote = edits
            .into_iter()
            .map(|(row, draft)| super::file::Attached {
                id: row.id,
                turn: row.turn,
                file_revision: row.file_revision,
                delivery: String::new(),
                message: Waiting {
                    text: row.text,
                    pictures: Vec::new(),
                },
                edit: Some(Waiting {
                    text: draft.text,
                    pictures: pictures::selections(&draft.pictures),
                }),
            })
            .collect();
        let words = Words {
            remote,
            ..Words::default()
        };
        if let Some(e) = entry(t, words, time::now(), false) {
            self.shelf.push(e);
        }
    }
    pub(crate) fn queue_read(&mut self, tab: u64) {
        self.queue_read = Some(tab);
    }
    /// This chat came back, and the archive has not said yet how old it is.
    pub(crate) fn dateless(&self, id: u64) -> bool {
        !self.library && self.asleep.contains(&id)
    }
    /// A chat that never had a folder takes the last project. One that has lost
    /// its own waits until the user chooses.
    pub(crate) fn unplaced(&self, t: &Tab) -> bool {
        let lost = self.marks.get(&t.id).map(|m| m.lost.as_os_str());
        t.chat.cwd.as_os_str().is_empty() && lost.is_none_or(|dir| dir.is_empty())
    }
    /// The words above the message box are about what came back.
    pub(crate) fn told(&self, t: &Tab) -> bool {
        let mark = self.marks.get(&t.id);
        !t.error.is_empty() && mark.is_some_and(|m| m.said == t.error)
    }
    /// One more sentence there.
    pub(super) fn say(&mut self, t: &mut Tab, words: &str) {
        if words.is_empty() {
            return;
        }
        if !t.error.is_empty() {
            t.error.push(' ')
        }
        t.error.push_str(words);
        let mark = self.marks.entry(t.id).or_default();
        mark.said.clone_from(&t.error)
    }
}
impl App {
    /// Builds the chats that were open, before the first frame.
    pub(super) fn come_back(&mut self, kept: Kept) -> Task<Msg> {
        self.keep.frame = kept.frame;
        let returns = |e: &Entry| e.space.is_none() && (e.open || e.id.is_none());
        let (open, closed): (Vec<_>, Vec<_>) = kept.chats.into_iter().partition(returns);
        self.keep.shelf = closed;
        self.keep.shelf.retain(Entry::has_saved_content);
        let mut tabs = Vec::new();
        let mut front = None;
        let mut homes = Vec::new();
        for e in open {
            self.serial += 1;
            let id = self.serial;
            let (at, active, dir) = (e.at, e.active, e.dir.clone());
            let print = number(&e.words);
            let Some((mut tab, told)) = e.tab(id) else {
                continue;
            };
            tab.chat.thinking = self.prefs.detail;
            self.begin_mode(&mut tab);
            let mark = Mark {
                print,
                at,
                ..Mark::default()
            };
            self.keep.marks.insert(id, mark);
            self.keep.say(&mut tab, &told);
            if tab.chat.id.is_some() {
                self.keep.asleep.insert(id);
            } else if !dir.as_os_str().is_empty() {
                homes.push((id, dir))
            }
            if active {
                front = Some(tabs.len())
            }
            tabs.push(tab)
        }
        if let Some(i) = front {
            self.tabs = tabs;
            self.active = i
        } else {
            // A new chat stood in front. Every start brings one.
            tabs.append(&mut self.tabs);
            self.tabs = tabs;
            self.active = self.tabs.len() - 1
        }
        self.arrange();
        let looks = Task::batch(self.tabs.iter().map(Tab::read_pictures));
        Task::batch([self.wake(), missing(homes), looks])
    }
    /// The archive was read for the first time: the chats that came back get
    /// their records.
    pub(super) fn meet_archive(&mut self) {
        let mut lost = Vec::new();
        for t in &mut self.tabs {
            if !self.keep.asleep.contains(&t.id) {
                continue;
            }
            if t.busy || !t.docs.is_empty() {
                // It was used without its history, after a try that failed.
                self.keep.asleep.remove(&t.id);
                continue;
            }
            let rows = &mut self.library.rows.iter().chain(&self.library.silent);
            let same = |chat: &Chat| chat.id == t.chat.id && chat.connection == t.chat.connection;
            let Some(row) = rows.find(|r| same(&r.chat)) else {
                if self.library.warning.is_empty() {
                    lost.push(t.id)
                } else {
                    // Some logs could not be read, and this may be one.
                    self.keep.say(t, UNREAD)
                }
                continue;
            };
            let detail = t.chat.thinking;
            let picks = (t.chat.model.take(), t.chat.effort.take());
            t.chat = row.chat.clone();
            t.chat.thinking = detail;
            t.title.clone_from(&row.title);
            let mark = self.keep.marks.entry(t.id).or_default();
            // It may have gone on in another program, which then knows better.
            if row.last <= mark.at + ELSEWHERE {
                mark.other = picks.0.is_some() && picks.0 != t.chat.model;
                pick(t, picks);
                mark.picked = true
            }
        }
        for id in lost {
            self.orphan(id)
        }
        self.filter()
    }
    /// What is picked in a chat that came back, when the history arrives that
    /// was ordered last.
    pub(super) fn picks(&self, id: u64, order: u64) -> Option<(u64, Picks)> {
        self.keep.marks.get(&id).filter(|m| m.picked)?;
        let mut tabs = self.tabs.iter();
        let t = tabs.find(|t| t.id == id && t.history_gen == order)?;
        Some((id, (t.chat.model.clone(), t.chat.effort.clone())))
    }
    /// The history has brought the last ones of the log. The user has picked
    /// since then.
    pub(super) fn pick_again(&mut self, id: u64, picks: Picks) {
        let mark = self.keep.marks.entry(id).or_default();
        mark.picked = false;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
            if mark.other {
                t.chat.effort = None
            }
            pick(t, picks)
        }
    }
    /// The log of a chat is gone. What was written in it goes into a new one.
    fn orphan(&mut self, id: u64) {
        self.keep.asleep.remove(&id);
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let written = !blank_words(&self.tabs[i]);
        if !written && i != self.active {
            self.tabs.remove(i);
            self.active -= usize::from(i < self.active);
            return;
        }
        let t = &mut self.tabs[i];
        t.loading = false;
        t.chat.id = None;
        t.chat.source = None;
        t.title = TITLE.into();
        self.keep.say(t, if written { GONE } else { LEFT })
    }
    /// The chat in view came back asleep: now its history is read.
    pub(super) fn wake(&mut self) -> Task<Msg> {
        let id = self.current().id;
        // Whoever looks at a shared chat has no other way to see its messages.
        let shares = self.remote.live.chooses();
        let all: Vec<u64> = self
            .tabs
            .iter()
            .map(|t| t.id)
            .filter(|t| (shares || *t == id) && self.keep.asleep.contains(t))
            .collect();
        let mut tasks = Vec::new();
        for id in all {
            if self.keep.library {
                self.keep.asleep.remove(&id);
            }
            let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
                continue;
            };
            t.loading = self.keep.library || self.scanning;
            if self.keep.library {
                let chat = t.chat.clone();
                let told = move |look| Event::Looked(id, look).into();
                tasks.push(blocking(move || look(&chat), told))
            }
        }
        Task::batch(tasks)
    }
    pub(super) fn woken(&mut self, id: u64, look: Look) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id && !t.busy) else {
            return Task::none();
        };
        t.loading = false;
        let mark = self.keep.marks.entry(id).or_default();
        if t.docs.iter().any(crate::app::Doc::sent_here)
            || !t.docs.is_empty() && mark.gone.is_empty()
        {
            // It was used meanwhile, and the history would take that away.
            return Task::none();
        }
        let gone = std::mem::take(&mut mark.gone);
        if !gone.is_empty() {
            if !look.folder {
                // Nothing new, and the note may have been closed.
                mark.gone = gone;
                return Task::none();
            }
            t.error = t.error.replace(&gone, "").trim().into();
            mark.said.clone_from(&t.error)
        }
        if look.held && !t.error.contains(HELD) {
            self.keep.say(t, HELD)
        }
        if look.folder {
            return Self::load_history(t, true);
        }
        let dir = tilde(&t.chat.cwd);
        let words = format!(
            "Bu sohbetin klasörü bulunamadı: {dir}. Klasörü geri koy ve sohbeti yeniden aç."
        );
        self.keep.say(t, &words);
        self.keep.marks.entry(id).or_default().gone = words;
        // What was said in it can be read all the same.
        Self::load_history(t, true)
    }
    /// The folder of the chat in view was gone. The user was somewhere else and
    /// may have put it back. Nothing moves until it is found.
    pub(super) fn seek_folder(&mut self) -> Task<Msg> {
        let t = self.current();
        let mark = self.keep.marks.get(&t.id);
        let gone = mark.is_some_and(|m| !m.gone.is_empty());
        // Whoever writes in it nevertheless sees what became of that.
        if !gone || t.busy || t.docs.iter().any(crate::app::Doc::sent_here) {
            return Task::none();
        }
        let (id, chat) = (t.id, t.chat.clone());
        let told = move |look| Event::Looked(id, look).into();
        blocking(move || look(&chat), told)
    }
    /// Chats that were never sent can go on in another folder.
    pub(super) fn homeless(&mut self, chats: &[u64]) {
        let new = |t: &&mut Tab| chats.contains(&t.id) && t.chat.id.is_none() && !t.busy;
        for t in self.tabs.iter_mut().filter(new) {
            let dir = std::mem::take(&mut t.chat.cwd);
            let words = format!(
                "Bu sohbetin klasörü bulunamadı: {}. Yeni bir klasör seç, yazdıkların duruyor.",
                tilde(&dir)
            );
            self.keep.say(t, &words);
            self.keep.marks.entry(t.id).or_default().lost = dir
        }
    }

    /// The folder of a chat without one is chosen: another chat takes its
    /// place, and what waits has to go along.
    pub(super) fn move_queue(&mut self, msg: &Msg) -> Option<Task<Msg>> {
        let t = self.tab();
        let homeless = t.ssh.is_none() && t.chat.cwd.as_os_str().is_empty();
        if !matches!(msg, Msg::Project(Some(_))) || !homeless || t.followups.queue.rows().is_empty()
        {
            return None;
        }
        let waiting = std::mem::take(&mut t.followups);
        let task = self.update(msg.clone());
        self.tab().followups = waiting;
        Some(task)
    }
    /// The words of a closed chat return when the chat is shown again.
    pub(super) fn give_back(&mut self) -> Task<Msg> {
        let t = &self.tabs[self.active];
        let same = |(id, name): &(u64, Option<String>)| *id == t.id && *name == t.chat.id;
        if self.keep.seen.as_ref().is_some_and(same) {
            return Task::none();
        }
        self.keep.seen = Some((t.id, t.chat.id.clone()));
        if t.busy || !blank_words(t) {
            return Task::none();
        }
        let shelf = &mut self.keep.shelf;
        // The assistant may be another one where a chat has no name yet.
        let own = shelf
            .iter()
            .position(|e| e.is(t) && e.connection == t.chat.connection)
            .or_else(|| shelf.iter().position(|e| e.is(t)));
        let Some(i) = own else {
            return Task::none();
        };
        // The chat may open before the first SSH queue reply. Restore the
        // draft now, but leave attachments on the shelf until that reply.
        let mut e = shelf.remove(i);
        let t = &mut self.tabs[self.active];
        if t.chat.connection == e.connection && t.agent_limit.is_none() {
            t.agent_limit = e.agent_limit.take();
        }
        if t.chat.connection == e.connection && t.hands.is_none() {
            t.hands = e.hands.take()
        }
        if t.chat.connection == e.connection && t.chat.id.is_none() && t.size.picked().is_none() {
            t.size = crate::size::State::of(e.context_size.take());
        }
        if e.words.is_empty() && !e.words.short {
            return Task::none();
        }
        let mut words = std::mem::take(&mut e.words);
        if !words.staged && !words.remote.is_empty() {
            e.words.remote = std::mem::take(&mut words.remote);
            shelf.push(e);
            if words.is_empty() && !words.short {
                return Task::none();
            }
        }
        let t = &mut self.tabs[self.active];
        let told = give(t, words);
        self.keep.say(t, &told);
        t.read_pictures()
    }
    /// Only a fresh host reply can confirm the identity of each row. Never
    /// add a queue entry here, even when the host removed one while offline.
    pub(super) fn restore_queue_files(&mut self) -> Task<Msg> {
        let Some(id) = self.keep.queue_read.take() else {
            return Task::none();
        };
        let Some(t) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == id && t.ssh.is_some() && t.chat.id.is_some())
        else {
            return Task::none();
        };
        let mut saved = Vec::new();
        self.keep.shelf.retain_mut(|e| {
            if e.is(t)
                && !e.words.remote.is_empty()
                && (!e.words.staged || !t.followups.queue.rows().is_empty())
            {
                saved.append(&mut e.words.remote);
                !e.words.is_empty()
            } else {
                true
            }
        });
        if saved.is_empty() {
            return Task::none();
        }
        t.followups.halt();
        t.followups.ready = false;
        t.followups.show = !t.followups.queue.rows().is_empty();
        let mut changed = false;
        let mut deferred = Vec::new();
        for a in saved.iter().rev() {
            // Another desktop can send the same row without these files.
            // Only a receipt for our own upload can retire the saved copy.
            if a.edit.is_none()
                && t.ssh
                    .as_ref()
                    .is_some_and(|s| s.delivery.accepted_upload(a.id, &a.delivery))
            {
                continue;
            }
            let matches = t.followups.queue.rows().iter().any(|row| {
                row.id == a.id
                    && row.turn == a.turn
                    && row.file_revision == a.file_revision
                    && row.text == a.message.text
                    && (a.message.pictures.is_empty()
                        || row
                            .expected_files
                            .is_none_or(|n| n == a.message.pictures.len()))
            });
            let unique = saved.iter().all(|other| other.id != a.id || other == a);
            let current = t.followups.pictures(a.id);
            if matches
                && unique
                && (a.edit.is_none() || t.followups.editing.is_none())
                && (current.is_empty() || pictures::selections(current) == a.message.pictures)
            {
                if current.is_empty() {
                    t.ssh
                        .as_mut()
                        .unwrap()
                        .delivery
                        .restore_upload(a.id, &a.delivery);
                    t.followups
                        .insert_pictures(a.id, pictures::restore(a.message.pictures.clone()));
                }
                if let Some(edit) = &a.edit {
                    let mut text = Content::with_text(&edit.text);
                    text.perform(Action::Move(Motion::DocumentEnd));
                    t.followups.editing = Some((a.id, text));
                    t.followups.edit_pictures = pictures::restore(edit.pictures.clone());
                }
                continue;
            }
            let draft = a.edit.as_ref().unwrap_or(&a.message);
            if !t.fits_recovered_draft(&draft.text, draft.pictures.len()) {
                deferred.push(a.clone());
                continue;
            }
            changed = true;
            t.comes_back(Message {
                text: draft.text.clone(),
                pictures: pictures::restore(draft.pictures.clone()),
            });
        }
        if !deferred.is_empty() {
            deferred.reverse();
            let later = Words {
                remote: deferred,
                ..Words::default()
            };
            if let Some(e) = entry(t, later, time::now(), false) {
                self.keep.shelf.push(e);
            }
            self.keep.say(t, FULL);
        } else if changed {
            self.keep.say(t, CHANGED);
        }
        t.read_pictures()
    }
    /// This chat is about to be closed.
    pub(super) fn put_by(&mut self, id: u64) {
        let Some(place) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let t = &self.tabs[place];
        let answer = self.keep.marks.get(&id).and_then(|m| m.answer);
        let words = words(t, answer);
        if words.is_empty() && (t.chat.id.is_none() || t.agent_limit.is_none() && t.hands.is_none())
        {
            return;
        }
        if t.chat.id.is_some() {
            let kept = entry(t, words, time::now(), false);
            let closed = |e| (id, Entry { open: false, ..e });
            self.keep.parting = kept.map(closed);
            return;
        }
        // Without a name there is no way back to it, so the chat itself is
        // kept. An empty one is closed in its place.
        let mut empty = Tab::new(id, t.chat.clone(), t.title.clone());
        empty.ssh = t.ssh.as_ref().map(|s| Target {
            space: s.space.clone(),
            key: s.key,
            revision: s.revision,
            ..Target::default()
        });
        let mut tab = std::mem::replace(&mut self.tabs[place], empty);
        tab.worker = None;
        // Its copy and its files are given up. Whoever brings it back sends it again.
        tab.making = None;
        if let Some((entry, pictures)) = tab
            .ssh
            .as_mut()
            .and_then(crate::ssh::Target::cancel_bringing)
        {
            tab.followups.put_back(entry, pictures);
        }
        if tab.busy {
            // Nobody is left who could tell the end of it.
            tab.cancelled = true;
            tab.apply_output(Output::Done(Box::new(tab.chat.clone()), Err(String::new())))
        }
        self.keep.stash.push(Stash {
            tab: Box::new(tab),
            place,
            told: false,
        })
    }
    /// What was put by stays so if the chat is really gone.
    pub(super) fn settle_closed(&mut self) {
        let open = |id: u64| self.tabs.iter().position(|t| t.id == id);
        if let Some((id, entry)) = self.keep.parting.take()
            && open(id).is_none()
        {
            self.shelve(entry)
        }
        for mut s in std::mem::take(&mut self.keep.stash) {
            let id = s.tab.id;
            if s.told {
                if self.offers_back(id) {
                    self.keep.stash.push(s)
                }
                continue;
            }
            if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                self.tabs[i] = *s.tab;
                continue;
            }
            s.told = true;
            let words = if s.tab.docs.is_empty() {
                "Gönderilmemiş sohbet kapatıldı."
            } else {
                "Yanıtsız kalan sohbet kapatıldı."
            };
            self.keep.stash.push(s);
            let toast = Toast::new(words).action("Geri al", Event::Back(id).into());
            let _ = self.toast(toast);
        }
    }
    /// A message over the page, or one that waits for its turn there, can bring this chat back.
    fn offers_back(&self, id: u64) -> bool {
        let mut all = self.toast.iter().chain(&self.waiting_toasts);
        all.any(|t| matches!(t.does(), Some(Msg::Keep(Event::Back(i))) if *i == id))
    }
    /// The computer `old` is called `id` now. What was written in its chats goes along.
    pub(crate) fn keep_follows(&mut self, old: &str, id: &str) -> Task<Msg> {
        let keep = &mut self.keep;
        let shelf = keep.shelf.iter_mut().filter_map(|e| e.space.as_mut());
        let closed = keep.stash.iter_mut().filter_map(|s| s.tab.ssh.as_mut());
        for space in shelf.chain(closed.map(|s| &mut s.space)) {
            if let Some(new) = moved(space, old, id) {
                *space = new
            }
        }
        self.remember(Instant::now())
    }
    pub(super) fn shelve(&mut self, mut new: Entry) {
        let shelf = &mut self.keep.shelf;
        if let Some(i) = shelf.iter().position(|e| e.same_chat(&new)) {
            new.words = new.words.join(shelf.remove(i).words)
        }
        shelf.push(new);
        *shelf = bounded(std::mem::take(shelf))
    }
    pub(super) fn bring_back(&mut self, id: u64) -> Task<Msg> {
        let Some(i) = self.keep.stash.iter().position(|s| s.tab.id == id) else {
            return focus();
        };
        let Stash { tab, place, .. } = self.keep.stash.remove(i);
        let far = |t: &Tab| t.ssh.as_ref().map(|s| s.space.clone());
        let t = self.current();
        if blank(t) && far(t) == far(&tab) {
            let i = self.active;
            self.tabs[i] = *tab
        } else {
            let i = place.min(self.tabs.len());
            self.tabs.insert(i, *tab);
            self.active = i
        }
        self.activate()
    }
}
fn blank_words(t: &Tab) -> bool {
    t.draft.is_empty() && !t.laden() && t.held.is_none() && t.followups.queue.rows().is_empty()
}
/// Tells which of the chats have lost their folder.
fn missing(homes: Vec<(u64, PathBuf)>) -> Task<Msg> {
    if homes.is_empty() {
        return Task::none();
    }
    let gone = move || {
        let gone = homes.into_iter().filter(|(_, dir)| !dir.is_dir());
        gone.map(|(id, _)| id).collect::<Vec<u64>>()
    };
    blocking(gone, |gone| Event::Homeless(gone).into())
}
