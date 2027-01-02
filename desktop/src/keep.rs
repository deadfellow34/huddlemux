//! Keeps between two runs what no chat log holds: what the user wrote and has
//! not sent, the open chats in their order, and the size of the window. It
//! also asks before something that runs would be stopped.
//!
//! file.rs is the format and store.rs the place, back.rs brings everything
//! back, frame.rs knows the window, ask.rs asks.
mod ask;
mod back;
mod file;
mod frame;
mod over;
#[cfg(target_os = "macos")]
mod quit;
#[cfg(feature = "visual-test")]
mod scenes;
mod store;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) fn saved_app() -> (App, impl Drop) {
    let home = store::tests::Home::new("transfer");
    (tests::start(&home), home)
}

use crate::{
    app::{App, Doc, Msg, Tab, blocking},
    kit::{setting, switch},
    pictures,
    preferences::Set,
    ssh::Op,
    theme::Ink,
    toast::Toast,
    turn::Phase,
    view::{El, small},
    worker::Output,
};
use file::{Entry, Frame, Kept, Waiting, Words};
use huddlemux_core::{chat::Chat, connection::Connection, system, time};
use iced::{Point, Size, Task, widget::column};
pub(crate) use over::{Parcel, find_over};
#[cfg(target_os = "macos")]
pub(crate) use quit::listen;
#[cfg(feature = "visual-test")]
pub use scenes::SCENES;
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use store::Store;
pub(crate) use store::texts;

/// A pause in typing. The longest wait is for someone who makes none.
const REST: Duration = Duration::from_millis(300);
const LONGEST: Duration = Duration::from_secs(3);
/// So long the end waits for a disk that does not answer.
const FAREWELL: Duration = Duration::from_secs(2);
const TITLE: &str = "Yeni sohbet";
const UNSAVED: &str =
    "Taslakların kaydedilemiyor. Diskte yer aç ve Huddlemux klasörünün iznini denetle.";

#[derive(Clone, Debug)]
pub enum Event {
    /// The pause after a change is over.
    Due,
    Written(u64, Result<(), String>),
    /// The files of someone who wants nothing kept are gone.
    Cleared(Result<(), String>),
    Window(frame::Sight),
    /// What was found out about a chat that is shown again.
    Looked(u64, back::Look),
    /// These chats came back without their folder.
    Homeless(Vec<u64>),
    /// Undoes the closing of this chat, which was never sent.
    Back(u64),
    /// Windows that were there for one chat have left something.
    Left(over::Left),
    /// The cross of the window, or the key that does the same.
    Cross,
    /// The answer to the question of ask.rs.
    Answer(bool),
    /// Another one: the window goes out of sight, and everything goes on.
    Stay,
}
impl From<Event> for Msg {
    fn from(event: Event) -> Self {
        Self::Keep(event)
    }
}

/// Changes that wait for a pause.
#[derive(Default)]
struct Pause {
    /// The first and the last of them.
    since: Option<(Instant, Instant)>,
    /// A timer is running.
    timer: bool,
}
impl Pause {
    fn touch(&mut self, now: Instant) {
        let first = self.since.map_or(now, |(first, _)| first);
        self.since = Some((first, now))
    }
    /// How long to wait from now on. None when nothing has changed.
    fn left(&self, now: Instant) -> Option<Duration> {
        let (first, last) = self.since?;
        let until = (last + REST).min(first + LONGEST);
        Some(until.saturating_duration_since(now))
    }
}
/// What is known of an open chat besides what it says itself.
#[derive(Clone, Debug, Default)]
struct Mark {
    /// Its words as a number, and since when they are the same.
    print: u64,
    at: i64,
    /// What was typed into the message box as an answer to the assistant.
    answer: Option<u64>,
    /// The folder that was gone at the start. The next one may find it again.
    lost: PathBuf,
    /// What was said about the folder of a chat that has a log. The next visit
    /// may find it again.
    gone: String,
    /// The chat came back with a model and an effort. Its history, which is
    /// still to come, would bring those of the log.
    picked: bool,
    /// It is another model than that of the log, whose effort does not go with it.
    other: bool,
    /// What was said when the chat came back.
    said: String,
}
#[derive(Default)]
pub(crate) struct Keep {
    /// None keeps nothing beyond this run, as in tests and pictures.
    store: Option<Arc<Mutex<Store>>>,
    /// Why nothing can be saved.
    pub trouble: String,
    /// The last snapshot read or scheduled. Only its own save result can invalidate it.
    written: Option<Arc<Kept>>,
    ticket: u64,
    pause: Pause,
    marks: HashMap<u64, Mark>,
    /// Words of chats that are not open.
    shelf: Vec<Entry>,
    /// A fresh remote queue arrived during this update.
    queue_read: Option<u64>,
    /// Chats that came back and were not shown yet.
    asleep: HashSet<u64>,
    /// The archive was read, so their records can be found.
    library: bool,
    /// The chat that was shown last.
    seen: Option<(u64, Option<String>)>,
    parting: Option<(u64, Entry)>,
    /// Chats that no other window has yet, although they left this one.
    leaving: Vec<over::Leaving>,
    /// How often it was looked for what other windows have left.
    search: u64,
    /// Chats that were closed and never sent, each as long as its message can undo that.
    stash: Vec<back::Stash>,
    frame: Option<Frame>,
    /// The size of the window when the system was asked about it.
    sized: Option<Size>,
    /// Where it stood while it filled the screen.
    corner: Option<Point>,
    wish: Option<ask::Wish>,
    /// It is a setup that wants the end, and not the user of this window.
    leaves: bool,
    /// When the question came, and when the cross was used last.
    asked: Option<Instant>,
    crossed: Option<Instant>,
    /// This chat may be closed while it works.
    sure: Option<u64>,
    /// What is done with chats of other computers when their work has stopped.
    ending: Vec<ask::Wish>,
    /// Huddlemux ends, and after that everything was said.
    over: bool,
    said: bool,
}
/// What `main` finds before the window opens.
#[derive(Default)]
pub(crate) struct Start {
    found: Option<store::Found>,
    trouble: String,
    /// Another window gave it, so it comes even when nothing is kept.
    given: bool,
}
/// What a message may change, as seen before it does.
pub(crate) struct Before {
    touched: bool,
    sized: bool,
    archive: bool,
    /// The user comes to the window or to a chat.
    visit: bool,
    /// The chat whose history has come, with its model and effort.
    loaded: Option<(u64, back::Picks)>,
}

/// Tests and pictures keep nothing. `HUDDLEMUX_KEEP` tries it in a test build.
pub(crate) fn real() -> bool {
    !cfg!(any(test, feature = "visual-test"))
        || std::env::var_os("HUDDLEMUX_KEEP").is_some()
        || std::env::var_os("ORTAK_KEEP").is_some()
}
pub(crate) fn find(resume: bool) -> Start {
    over::tidy();
    start(resume, |home| Store::open(home, time::now()))
}
/// The same for the window of the other computer with this id, which had others before.
pub(crate) fn find_far(id: &str, before: &[String], resume: bool) -> Start {
    start(resume, |home| Store::far(home, id, before, time::now()))
}
#[cfg(test)]
pub(crate) fn find_in(home: &Path, id: &str, before: &[String]) -> Start {
    Start {
        found: Some(Store::far(home, id, before, time::now()).unwrap()),
        ..Start::default()
    }
}
/// The computer `old` is called `id` now. When no window has what is kept for it, that goes
/// along at once. Otherwise the next window for the new address takes it over.
pub(crate) fn bring(old: &str, id: &str) {
    if let Ok(home) = system::own()
        && real()
    {
        // When it cannot be written, everything stays where it is, and that window says so.
        let _ = store::bring(&home, old, id, time::now());
    }
}
fn start(resume: bool, open: impl FnOnce(&Path) -> Result<store::Found, String>) -> Start {
    if !real() {
        return Start::default();
    }
    let open = || -> Result<store::Found, String> {
        let home = system::own()?;
        if !resume {
            store::forget(&home)?
        }
        open(&home)
    };
    match open() {
        Ok(found) => Start {
            found: Some(found),
            ..Start::default()
        },
        Err(trouble) => Start {
            trouble,
            ..Start::default()
        },
    }
}
impl Start {
    /// The size to open the window with, and whether it fills the screen.
    pub fn window(&self, zoom: f32) -> (Size, bool) {
        let kept = self.found.as_ref().and_then(|f| f.kept.as_ref());
        let frame = kept.and_then(|k| k.frame);
        frame.map_or((frame::FIRST, false), |f| (f.opening(zoom), f.maximized))
    }
}

fn number(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}
/// Comes often and changes nothing that is kept.
fn quiet(msg: &Msg) -> bool {
    use crate::ssh::Ui;
    match msg {
        Msg::Wire(w) => !matches!(w.value, Output::Done(..) | Output::Steering(_)),
        Msg::Ssh(event) => match event.as_ref() {
            Ui::Pulse => true,
            Ui::Result(_, _, _, _, op, _) => !matches!(
                op,
                Op::Run | Op::Queue | Op::Steer(_) | Op::Receipt | Op::PriorReceipt
            ),
            _ => false,
        },
        Msg::Elsewhere(event) => event.quiet(),
        Msg::Keep(event) => !matches!(event, Event::Back(_) | Event::Homeless(_)),
        Msg::Extra(crate::extra::Act::Console(act)) => act.quiet(),
        Msg::Tick
        | Msg::Minute
        | Msg::Ledger(_)
        | Msg::Above(_)
        | Msg::Placed(..)
        | Msg::Measure(..)
        | Msg::Scrolled(..)
        | Msg::ArchiveScroll(_)
        | Msg::Viewport(..)
        | Msg::ComposerSize(..)
        | Msg::Over(_)
        | Msg::Move(_)
        | Msg::Updated(_)
        | Msg::ToastTime
        | Msg::HoldToast(_)
        | Msg::QuotaTime
        | Msg::Renewed(crate::renewed::Act::Look)
        | Msg::Graphics(_)
        | Msg::System(_)
        | Msg::Veil(_)
        | Msg::Peer(_)
        | Msg::Others(_)
        | Msg::Saved(_) => true,
        #[cfg(feature = "visual-test")]
        Msg::Visual(_) => true,
        _ => false,
    }
}
/// Nobody has the message yet: the assistant is still being started.
fn connecting(phase: &str) -> bool {
    matches!(phase, "" | "Bağlanıyor")
}
/// The last message, when no log may hold it: the chat has no name yet, its
/// log is written with the answer, or the assistant was not reached.
fn unheard(t: &Tab) -> Option<&Doc> {
    let a = t.docs.last()?.attempt.as_deref()?;
    let logged = match &t.ssh {
        // Tracked sends use their own receipt-bound copies below.
        Some(far) => {
            far.delivery.tracked()
                || far.delivery.claimed_row().is_some()
                || !(far.starting || far.unsure)
        }
        None => t.chat.id.is_some() && !t.chat.connection.api() && !connecting(&a.phase),
    };
    // It would have gone out by itself later. The next run asks.
    let logged = logged && t.due().is_none();
    if a.status == Phase::Complete || logged {
        return None;
    }
    let sent = t.docs.iter().rev().filter(|d| d.user);
    let mut sent = sent.filter(|d| d.input == Some(a.input));
    sent.next()
}
/// What the user wrote in a chat and no log holds. `answer` is what is an
/// answer to the assistant and no message.
fn words(t: &Tab, answer: Option<u64>) -> Words {
    let f = &t.followups;
    // The other computer keeps the messages that wait there.
    let rows = if t.ssh.is_none() { f.queue.rows() } else { &[] };
    let mut editing = f.edit_text().filter(|(_, text)| !text.trim().is_empty());
    let queue = rows.iter().map(|e| {
        // Recover a valid edit as a whole. An empty edit would be rejected,
        // so keep the original attachment list together with its wording.
        let (text, files) = match &editing {
            Some((id, edit)) if *id == e.id && edit.len() <= file::TEXT && !edit.contains('\0') => {
                (edit, f.pictures_during_edit(e.id))
            }
            _ => (&e.text, f.pictures(e.id)),
        };
        Waiting {
            text: text.clone(),
            pictures: pictures::selections(files),
        }
    });
    let mut words = Words {
        cut: t.ssh.is_none()
            && editing
                .as_ref()
                .is_some_and(|(_, edit)| edit.len() > file::TEXT),
        pictures: pictures::selections(&t.pictures),
        along: t.along.clone(),
        queue: queue.collect(),
        carried: t.carry.is_some() || t.chat.fork.is_some(),
        ..Words::default()
    };
    if let Some(target) = &t.ssh
        && (t.chat.id.is_some() || f.staged)
    {
        words.staged = f.staged;
        let queued = f.saved_rows().iter().map(|row| (row, f.pictures(row.id)));
        for (row, shots) in target
            .uploading_row()
            .into_iter()
            .chain(target.delivery.claimed_row())
            .chain(queued)
        {
            let pictures = pictures::selections(shots);
            let edit = editing
                .take_if(|(id, _)| *id == row.id)
                .map(|(_, text)| Waiting {
                    text,
                    pictures: pictures::selections(&f.edit_pictures),
                })
                .filter(|draft| draft.text != row.text || draft.pictures != pictures);
            if f.staged || !pictures.is_empty() || edit.is_some() {
                words.remote.push(file::Attached {
                    id: row.id,
                    turn: row.turn,
                    file_revision: row.file_revision,
                    delivery: target.delivery.upload_ticket(row.id).to_owned(),
                    edit,
                    message: Waiting {
                        text: row.text.clone(),
                        pictures,
                    },
                });
            }
        }
    }
    let text = t.draft.text();
    if !t.answering() && answer != Some(number(text.trim_end())) {
        words.text = text
    }
    // A live hold can share the draft. Recovered cards always need a click.
    let mut cards = Vec::new();
    if let Some(held) = &t.held {
        let combined = crate::follow::before(&held.message.text, &words.text);
        let inline = !t.held_recovered()
            && combined.len() <= file::TEXT
            && held.message.pictures.len() + words.pictures.len() <= huddlemux_core::picture::MOST;
        if inline {
            words.text = combined;
            words
                .pictures
                .splice(0..0, pictures::selections(&held.message.pictures));
        }
        cards.extend(held.cards().skip(usize::from(inline)));
    }
    // If no named queue owns this edit, recover what fits as an unsent
    // draft. A normal SSH edit is kept separately above.
    if let (Some(_), Some((id, edit))) = (&t.ssh, editing) {
        let row = f.saved_rows().iter().find(|e| e.id == id);
        if row.is_none_or(|e| e.text.trim() != edit.trim()) || f.edit_pictures != f.pictures(id) {
            words.text = crate::follow::before(&edit, &words.text);
            words
                .pictures
                .splice(0..0, pictures::selections(&f.edit_pictures));
        }
    }
    // It may never be read.
    if let Some((sent, along)) = f.typed() {
        words.text = crate::follow::before(sent, &words.text);
        words.along = along.join(std::mem::take(&mut words.along))
    }
    // These deliveries may still succeed on the host. Keep them available
    // for manual review, never as rows that can be sent automatically.
    if let Some(s) = &t.ssh {
        for pending in s.delivery.outstanding() {
            words.sent = true;
            cards.push(pending);
        }
        // A newer receipt may have failed before an older one arrived.
        // Preserve equal entries, including cards from previous runs.
        cards.sort_by_key(|&(turn, _)| turn);
    }
    let returned = cards.first().and_then(|&(turn, _)| t.returned_before(turn));
    let clicked = t.held.as_ref().and_then(|held| held.restored.as_ref());
    if let Some(prefix) = clicked.or(returned.as_ref())
        && t.still_has_prefix_files(prefix)
    {
        words.restored = Some(file::Prefix::new(
            prefix.text.trim_end(),
            &pictures::selections(&prefix.pictures),
        ));
    }
    words
        .held
        .extend(cards.into_iter().map(|(_, message)| Waiting {
            text: message.text.clone(),
            pictures: pictures::selections(&message.pictures),
        }));
    // An earlier chat of a message that came back stands beside the box again.
    let boxed = words.along.spoken(words.text.clone());
    if let Some(last) = unheard(t) {
        let last = Waiting {
            text: last.raw.clone(),
            pictures: pictures::selections(&last.pictures),
        };
        if last.text.trim() == boxed.trim() && last.pictures == words.pictures {
            return words.bounded();
        }
        words.sent = true;
        let free = words.pictures.is_empty() && words.along.is_empty();
        if words.text.trim().is_empty() && free {
            (words.text, words.pictures) = (last.text, last.pictures)
        } else if t.ssh.is_none() && words.queue.len() < file::WAITING {
            words.queue.insert(0, last)
        } else {
            // A host refresh replaces the SSH queue. An unanswered message
            // has no host row, and must not displace a full local queue either.
            words.held.push(last)
        }
    }
    words.bounded()
}
#[cfg(test)]
pub(crate) fn written(t: &Tab) -> String {
    words(t, None).text
}
/// How a chat is kept. None when there is nothing in it to come back to.
fn entry(t: &Tab, words: Words, at: i64, active: bool) -> Option<Entry> {
    let chat = &t.chat;
    let carried = t.carry.is_some() || t.chat.fork.is_some();
    // An empty chat in front is only what every start begins with.
    let begun = !words.is_empty()
        || carried
        || chat.model.is_some()
        || chat.effort.is_some()
        || t.agent_limit.is_some()
        || t.hands.is_some()
        || t.size.picked().is_some()
        || !chat.account.usual()
        || t.place.is_some()
        || t.named
        || active && chat.connection != Connection::Codex;
    let space = t.ssh.as_ref().map(|s| s.space.clone());
    let kept = match (&space, &chat.id) {
        (Some(_), id) => {
            !words.is_empty() || id.is_some() && (t.agent_limit.is_some() || t.hands.is_some())
        }
        (None, id) => id.is_some() || begun,
    };
    kept.then(|| Entry {
        connection: chat.connection,
        account: chat.account,
        id: chat.id.clone(),
        dir: chat.cwd.clone(),
        model: chat.model.clone(),
        effort: chat.effort.clone(),
        agent_limit: t.agent_limit,
        hands: t.hands,
        context_size: t.size.picked(),
        // The title came with what was taken from another chat, which stays behind.
        title: if carried { TITLE } else { &t.title }.to_owned(),
        named: t.named && !carried,
        place: t.place,
        words,
        // Nothing connects to another computer by itself.
        open: space.is_none(),
        active: active && space.is_none(),
        space,
        at: t.last_used().map_or(at, |used| used.max(at)),
    })
}
/// The next assistant was picked and has heard nothing yet. The history stands only in the log
/// of the one before, so the chat comes back with that one.
fn unchanged(t: &Tab, chat: &Chat, words: Words, at: i64, active: bool) -> Entry {
    Entry {
        connection: chat.connection,
        account: chat.account,
        id: chat.id.clone(),
        dir: chat.cwd.clone(),
        space: None,
        model: chat.model.clone(),
        effort: chat.effort.clone(),
        agent_limit: t.agent_limit,
        hands: t.hands,
        context_size: t.size.picked(),
        title: t.title.clone(),
        named: false,
        words: Words {
            carried: false,
            unchanged: true,
            ..words
        },
        place: None,
        open: true,
        active,
        at: t.last_used().map_or(at, |used| used.max(at)),
    }
}
fn write(store: &Mutex<Store>, kept: &Kept, ticket: u64) -> Result<(), String> {
    let mut store = store.lock().map_err(|_| "Taslaklar kaydedilemedi.")?;
    store.write(kept, ticket)
}
/// Finishes a save or an explicit clear without holding up shutdown indefinitely.
fn write_last(store: Arc<Mutex<Store>>, kept: Option<Arc<Kept>>, ticket: u64) {
    let (done, over) = mpsc::channel();
    let work = move || {
        if let Ok(mut store) = store.lock() {
            let _ = match kept {
                Some(kept) => store.write(&kept, ticket),
                None => store.clear(ticket),
            };
        }
        let _ = done.send(());
    };
    if thread::Builder::new().spawn(work).is_ok() {
        let _ = over.recv_timeout(FAREWELL);
    }
}

impl App {
    /// Takes over what `find` found, before the first frame.
    pub(crate) fn keep_from(&mut self, start: Start) -> Task<Msg> {
        self.keep.trouble = start.trouble;
        let Some(found) = start.found else {
            if self.prefs.resume && !self.keep.trouble.is_empty() {
                return self.toast(Toast::error(UNSAVED));
            }
            return Task::none();
        };
        let mut store = found.store;
        let forgets = !self.prefs.resume;
        if forgets && start.given {
            store.forget_taken()
        }
        self.keep.store = Some(Arc::new(Mutex::new(store)));
        if forgets {
            let given = found.kept.filter(|_| start.given);
            return given.map_or_else(Task::none, |kept| self.come_with(kept, true));
        }
        let told = if let Some(file) = found.aside.first() {
            let dir = file.parent().map(PathBuf::from).unwrap_or_default();
            let words = "Son oturumdan saklananlar okunamadı. Dosya silinmedi, kenara ayrıldı.";
            let show = crate::sidebar::act::Act::Folder(dir).into();
            self.toast(Toast::error(words).action("Klasörü göster", show))
        } else {
            Task::none()
        };
        let back = found.kept.map(|kept| {
            if !found.stale {
                self.keep.written = Some(Arc::new(kept.clone()))
            }
            self.come_with(kept, start.given)
        });
        let saved = if found.stale {
            self.remember(Instant::now())
        } else {
            Task::none()
        };
        Task::batch([told, back.unwrap_or_else(Task::none), saved])
    }
    /// Looks at a message before it changes anything.
    pub(crate) fn keep_watch(&mut self, msg: &Msg) -> Before {
        for t in &self.tabs {
            if t.answering() {
                let answer = number(t.draft.text().trim_end());
                self.keep.marks.entry(t.id).or_default().answer = Some(answer)
            } else if t.draft.is_empty()
                && let Some(mark) = self.keep.marks.get_mut(&t.id)
            {
                mark.answer = None
            }
        }
        Before {
            touched: !quiet(msg) || self.reaches(msg),
            sized: matches!(msg, Msg::Size(_)),
            archive: self.scanning && matches!(msg, Msg::Indexed(_, Ok(_))),
            visit: matches!(msg, Msg::Window(true) | Msg::Focus(_)),
            loaded: match msg {
                Msg::Loaded(id, order, Ok(_)) => self.picks(*id, *order),
                _ => None,
            },
        }
    }
    /// From now on the log of the chat has the last message.
    fn reaches(&self, msg: &Msg) -> bool {
        // SSH confirms delivery on a later poll, not the steer RPC itself.
        if let Msg::Ssh(event) = msg
            && let crate::ssh::Ui::Result(_, space, id, turn, Op::Poll, result) = event.as_ref()
        {
            let changed = match result {
                Ok((_, v)) => {
                    matches!(v["steering"].as_str(), Some("accepted" | "unknown"))
                        || v["reply"]["active"] == false
                }
                Err(_) => true,
            };
            return self.tabs.iter().any(|t| {
                t.id == *id
                    && t.turn == *turn
                    && t.ssh.as_ref().is_some_and(|s| {
                        s.space == *space
                            && (changed && t.followups.direction.is_some()
                                || result
                                    .as_ref()
                                    .is_ok_and(|(_, v)| s.delivery.poll_changes_draft(v)))
                    })
            });
        }
        let Msg::Wire(w) = msg else {
            return false;
        };
        let Output::Hud(next) = &w.value else {
            return false;
        };
        let mut tabs = self.tabs.iter();
        let t = tabs.find(|t| t.id == w.id && t.turn == w.turn);
        let a = t.and_then(|t| t.docs.last()?.attempt.as_deref());
        !connecting(&next.phase) && a.is_some_and(|a| connecting(&a.phase))
    }
    /// What has to happen after a message.
    pub(crate) fn keep_up(&mut self, before: Before) -> Task<Msg> {
        self.settle_closed();
        if before.archive && !self.scanning && !self.keep.library {
            self.keep.library = true;
            self.meet_archive()
        }
        if let Some((id, picks)) = before.loaded {
            self.pick_again(id, picks)
        }
        let back = self.give_back();
        let files = self.restore_queue_files();
        #[cfg(target_os = "macos")]
        quit::tell(self.holds());
        let mut tasks = vec![back, files, self.wake(), self.settle_wish()];
        if before.sized && self.keep.sized.is_none() && self.saves() {
            // The window has just opened. It may be too big for the screen.
            tasks.push(self.look_at_window())
        }
        if before.visit {
            tasks.push(self.seek_folder())
        }
        if before.touched {
            tasks.push(self.remember(Instant::now()))
        }
        Task::batch(tasks)
    }
    pub(crate) fn keep_event(&mut self, event: Event) -> Task<Msg> {
        match event {
            Event::Due => return self.due(Instant::now()),
            // A late result says nothing about a more recent save or clear.
            Event::Written(ticket, _) if ticket != self.keep.ticket => {}
            Event::Written(_, Ok(())) => self.keep.trouble.clear(),
            Event::Written(_, Err(e)) => return self.not_written(e),
            Event::Cleared(Ok(())) => {}
            Event::Cleared(Err(_)) => {
                let words = "Saklanan yazıların silinemedi. Huddlemux klasörünün iznini denetle ve ayarı yeniden kapat.";
                return self.toast(Toast::error(words));
            }
            Event::Window(sight) => return self.window_seen(sight),
            Event::Looked(id, look) => return self.woken(id, look),
            Event::Homeless(chats) => self.homeless(&chats),
            Event::Back(id) => return self.bring_back(id),
            Event::Left(left) => return self.take_left(left),
            Event::Cross => return self.leave(Instant::now()),
            Event::Answer(yes) => return self.clicked(yes, Instant::now()),
            Event::Stay => return self.stay(Instant::now()),
        }
        Task::none()
    }
    /// The computer of this window has another address now. What is kept goes along.
    pub(crate) fn keep_moves(&mut self, id: &str) -> Task<Msg> {
        let keep = &mut self.keep;
        store::settle(&mut keep.shelf, id);
        if let Some(Ok(mut store)) = keep.store.as_ref().map(|store| store.lock()) {
            keep.shelf.extend(store.moves(id, time::now()))
        }
        // The file at the new place says nothing yet.
        keep.written = None;
        self.remember(Instant::now())
    }
    fn saves(&self) -> bool {
        self.prefs.resume && self.keep.store.is_some() && !self.keep.over
    }
    /// Something changed: it is saved when the user pauses.
    fn remember(&mut self, now: Instant) -> Task<Msg> {
        if !self.saves() {
            return Task::none();
        }
        self.keep.pause.touch(now);
        self.wait(now)
    }
    /// One timer is enough. It looks again when there was no pause.
    fn wait(&mut self, now: Instant) -> Task<Msg> {
        let pause = &mut self.keep.pause;
        match pause.left(now) {
            Some(left) if !pause.timer => {
                pause.timer = true;
                // The clock of the runtime is asked for where the task runs.
                let rest = async move { tokio::time::sleep(left).await };
                Task::perform(rest, |()| Event::Due.into())
            }
            _ => Task::none(),
        }
    }
    fn due(&mut self, now: Instant) -> Task<Msg> {
        self.keep.pause.timer = false;
        match self.keep.pause.left(now) {
            Some(left) if left.is_zero() => {
                self.keep.pause.since = None;
                self.save_kept()
            }
            _ => self.wait(now),
        }
    }
    /// An SSH detach can remove the only remote copy before the normal draft
    /// debounce fires. Save the complete, still source-bound queue first.
    pub(crate) fn queue_checkpoint(
        &mut self,
    ) -> impl FnOnce() -> Result<(), String> + Send + 'static + use<> {
        let t = self.current();
        let count = t.followups.queue.rows().len();
        let source = entry(t, words(t, None), time::now(), true).filter(|e| {
            e.id.is_some() && e.words.staged && count > 0 && e.words.remote.len() == count
        });
        let save = if self.saves() && source.is_some() {
            // A previous write of the same state may itself still be in flight.
            self.keep.written = None;
            self.next_write()
        } else {
            None
        };
        move || {
            let Some((source, (store, kept, ticket))) = source.zip(save) else {
                return Err(UNSAVED.into());
            };
            // Check the actual restore format, including file size limits
            // and the validation of each attachment path.
            let (saved, _) = Kept::decode(kept.encode().as_bytes()).map_err(|_| UNSAVED)?;
            if !saved.chats.iter().any(|e| {
                e.same_chat(&source) && e.words.staged && e.words.remote == source.words.remote
            }) {
                return Err(UNSAVED.into());
            }
            let mut store = store.lock().map_err(|_| UNSAVED)?;
            store.checkpoint(&kept, ticket)
        }
    }
    fn save_kept(&mut self) -> Task<Msg> {
        if !self.saves() {
            return Task::none();
        }
        let look = self.look_at_window();
        let Some((store, kept, ticket)) = self.next_write() else {
            return look;
        };
        let save = blocking(
            move || write(&store, &kept, ticket),
            move |done| Event::Written(ticket, done).into(),
        );
        Task::batch([look, save])
    }
    /// The state to write. None when an identical save was already scheduled.
    fn next_write(&mut self) -> Option<(Arc<Mutex<Store>>, Arc<Kept>, u64)> {
        let store = self.keep.store.clone().filter(|_| self.prefs.resume)?;
        let kept = Arc::new(self.kept());
        let same = |old: &Arc<Kept>| old.frame == kept.frame && old.chats == kept.chats;
        if self.keep.written.as_ref().is_some_and(same) {
            return None;
        }
        self.keep.ticket += 1;
        self.keep.written = Some(kept.clone());
        Some((store, kept, self.keep.ticket))
    }
    /// What there is to keep now.
    fn kept(&mut self) -> Kept {
        let now = time::now();
        let front = self.current().id;
        let mut marks = HashMap::new();
        let mut chats = Vec::new();
        for t in &self.tabs {
            let mut mark = self.keep.marks.remove(&t.id).unwrap_or_default();
            let words = words(t, mark.answer);
            let print = number(&words);
            if mark.at == 0 || mark.print != print {
                (mark.print, mark.at) = (print, now)
            }
            let open = |c: &Chat| {
                let mut chats = self.tabs.iter().map(|t| &t.chat);
                chats.any(|o| o.id == c.id && o.connection == c.connection)
            };
            let mut entry = match t.before_change().filter(|c| !open(c)) {
                Some(chat) => Some(unchanged(t, chat, words, mark.at, t.id == front)),
                None => entry(t, words, mark.at, t.id == front),
            };
            if let Some(e) = entry.as_mut().filter(|e| e.dir.as_os_str().is_empty()) {
                e.dir.clone_from(&mark.lost)
            }
            chats.extend(entry);
            marks.insert(t.id, mark);
        }
        self.keep.marks = marks;
        chats.extend(self.keep.shelf.iter().cloned());
        let leaving = self.keep.leaving.iter().filter(|one| !one.gone());
        chats.extend(leaving.map(|one| one.entry.clone()));
        Kept {
            at: now,
            frame: self.keep.frame,
            chats,
            rights: None,
        }
    }
    fn not_written(&mut self, why: String) -> Task<Msg> {
        // The next change tries again.
        self.keep.written = None;
        let told = !std::mem::replace(&mut self.keep.trouble, why).is_empty();
        if told {
            return Task::none();
        }
        self.toast(Toast::error(UNSAVED))
    }
    /// The switch in the settings was changed.
    pub(crate) fn keep_switched(&mut self) -> Task<Msg> {
        self.keep.written = None;
        if self.prefs.resume {
            return self.save_kept();
        }
        self.keep.pause.since = None;
        let Some(store) = self.keep.store.clone() else {
            return Task::none();
        };
        self.keep.ticket += 1;
        let ticket = self.keep.ticket;
        blocking(
            move || {
                let mut store = store.lock().map_err(|_| "Taslaklar silinemedi.")?;
                store.clear(ticket)
            },
            |done| Event::Cleared(done).into(),
        )
    }
    /// The switch on the page of the general settings.
    pub(crate) fn keep_setting(&self, c: Ink) -> El<'_> {
        let on = self.prefs.resume;
        let hint = if on {
            "Açık sohbetlerin, göndermediğin yazılar ve görseller, sırada bekleyen mesajlar ve pencerenin boyutu sonraki açılışta geri gelir."
        } else {
            "Huddlemux her açılışta yeni bir sohbetle başlar. Göndermediğin yazılar çıkınca silinir."
        };
        let flip = switch(on, Set::Resume(!on).into(), c);
        let trouble = (on && !self.keep.trouble.is_empty()).then(|| {
            let words = format!("Şu an kaydedilemiyor: {}", self.keep.trouble);
            small(words, c.gold)
        });
        column![setting("Kaldığım yerden devam et", hint, flip, c), trouble]
            .spacing(10)
            .into()
    }
    /// Huddlemux ends: the last saving, which waits a bounded time.
    pub(crate) fn keep_last(&mut self) -> impl FnOnce() + Send + 'static {
        self.keep.over = true;
        // A task scheduled just before exit may never run. Reuse its ticket
        // so a completed operation is skipped under the same store lock.
        let last = self
            .next_write()
            .map(|(store, kept, ticket)| (store, Some(kept), ticket))
            .or_else(|| {
                let ticket = self.keep.ticket;
                let store = self.keep.store.clone().filter(|_| ticket > 0)?;
                let kept = if self.prefs.resume {
                    Some(self.keep.written.clone()?)
                } else {
                    None
                };
                Some((store, kept, ticket))
            });
        move || {
            if let Some((store, kept, ticket)) = last {
                write_last(store, kept, ticket)
            }
        }
    }
    /// Messages that would stop something or lose words are looked at first.
    pub(crate) fn keep_route(&mut self, msg: &Msg) -> Option<Task<Msg>> {
        if self.keep.over {
            return self.last_words(msg);
        }
        let asked = self.ask_route(msg).or_else(|| self.ask_first(msg));
        asked.or_else(|| self.move_queue(msg))
    }
    /// What the workers still say while Huddlemux ends: a chat may only now learn
    /// its name, and what it had been sent stands in a log then.
    fn last_words(&mut self, msg: &Msg) -> Option<Task<Msg>> {
        match msg {
            Msg::Wire(w) if matches!(w.value, Output::Done(..) | Output::Hud(_)) => {
                let t = self.tabs.iter_mut().find(|t| t.id == w.id)?;
                t.receive(w.clone());
                None
            }
            // Only once, whatever comes in the meantime.
            Msg::Closed if !std::mem::replace(&mut self.keep.said, true) => {
                let (store, kept, ticket) = self.next_write()?;
                let last = move || write_last(store, Some(kept), ticket);
                Some(blocking(last, |()| Msg::Closed))
            }
            _ => None,
        }
    }
}
