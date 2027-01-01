//! Pictures that go with a message: from a dialog, dropped on the window or
//! out of the clipboard. They stand in the message box and later over the
//! message they went with.
use crate::{
    app::{App, Msg, Page, Tab, blocking, focus},
    worker::{Command, Message},
};
use huddlemux_core::picture::{self, Picture};
use iced::{
    Task,
    futures::{StreamExt, stream},
    widget::text_editor::{Action, Edit},
};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
pub(crate) mod old;
pub(crate) mod paste;
mod read;
#[cfg(feature = "visual-test")]
mod scenes;
pub(crate) mod snip;
mod swap;
#[cfg(test)]
mod tests;
mod view;

pub(crate) use paste::{store, sweep};
pub(crate) use read::{sized, sized_in, whole};
#[cfg(feature = "visual-test")]
pub(crate) use scenes::{SCENES, boxed, live};
pub(crate) use swap::again;
pub(crate) use view::{band, edit_attachment_row, height, line};

/// What stands in the box when only pictures are sent.
const ONE: &str = "Ekteki görsele bak.";
const MANY: &str = "Ekteki görsellere bak.";
/// The same when one of them is another file.
const FILE: &str = "Ekteki dosyaya bak.";
const FILES: &str = "Ekteki dosyalara bak.";

/// A picture of a message, and how it looks once that was read.
#[derive(Clone, Debug)]
pub struct Shot {
    /// Rises in the order in which they were chosen.
    key: u64,
    pub file: Picture,
    look: Arc<Look>,
}
type Look = OnceLock<Option<read::Small>>;

/// Group only pending reads from this reload. A later drop of the same path
/// must see any changes to the file. A closed tab should not keep reads alive.
struct Preview {
    path: PathBuf,
    targets: Vec<Weak<Look>>,
}
impl Preview {
    fn read(self) {
        let mut targets = self.targets.into_iter().filter_map(|look| look.upgrade());
        let Some(first) = targets.find(|look| look.get().is_none()) else {
            return;
        };
        let seen = first.get_or_init(|| read::small(&self.path));
        for look in targets {
            // Cloning a handle shares both the RGBA bytes and the texture id.
            let _ = look.set(seen.clone());
        }
    }
}
impl PartialEq for Shot {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
impl Shot {
    /// Keep the validated phone source and the exact file version sent for this turn.
    pub(crate) fn from_upload(file: Picture) -> Self {
        Self::new(next(), file)
    }
    fn new(key: u64, file: Picture) -> Self {
        Self {
            key,
            file,
            look: Default::default(),
        }
    }
    pub(crate) fn verify_selection(&self) -> Result<(), String> {
        let metadata = self.file.path.metadata().map_err(|_| {
            format!(
                "{} okunamadı. Taşınmış ya da silinmiş olabilir.",
                self.file.name()
            )
        })?;
        self.file.verify_selection(&metadata)
    }
    /// Reads it small, beside the window.
    fn look(&self) -> Task<Msg> {
        let (path, look) = (self.file.path.clone(), Arc::downgrade(&self.look));
        let read = move || {
            if let Some(look) = look.upgrade() {
                look.get_or_init(|| read::small(&path));
            }
        };
        blocking(read, |()| Act::Seen.into())
    }
    /// None while it is read. A picture that cannot be drawn has no look.
    fn seen(&self) -> Option<Option<&read::Small>> {
        self.look.get().map(Option::as_ref)
    }
    pub(crate) fn key(&self) -> u64 {
        self.key
    }
    /// A file of another kind, as a chat on another computer takes it.
    pub(crate) fn plain(&self) -> bool {
        !named(&self.file.path) && self.seen().flatten().is_none()
    }
    #[cfg(any(test, feature = "visual-test"))]
    pub(crate) fn drawn(&self) -> bool {
        self.seen().flatten().is_some()
    }
    fn name(&self) -> String {
        if paste::own(&self.file.path) {
            "Yapıştırılan görsel".into()
        } else if old::own(&self.file.path) {
            "Gönderilen görsel".into()
        } else {
            self.file.name()
        }
    }
}
/// The pictures of a message in the whole window, one at a time.
#[derive(Debug)]
pub struct Viewer {
    shots: Vec<Shot>,
    at: usize,
    /// The one in view, larger than it stands in the chat.
    large: Arc<OnceLock<Option<iced::widget::image::Handle>>>,
}
/// Reads for this tab's composer. Each drop may finish in a different order.
#[derive(Default)]
pub(crate) struct Opening {
    batches: Vec<u64>,
    send: Option<Box<Submission>>,
}
impl Opening {
    pub(crate) fn delayed(&self) -> bool {
        self.send.is_some()
    }
    pub(crate) fn cancel_send(&mut self) {
        self.send = None;
    }
    pub(crate) fn pending(&self) -> bool {
        !self.batches.is_empty() || self.send.is_some()
    }
    /// For the box in another chat. An Enter does not go along with it.
    pub(crate) fn moved(&mut self) -> Self {
        Self {
            batches: std::mem::take(&mut self.batches),
            send: None,
        }
    }
}
struct Submission {
    msg: Msg,
    turn: u64,
    text: String,
}
/// The clipboard is being read for this chat.
pub struct Pasting {
    tab: u64,
    /// A late answer must not finish a newer read of the same chat.
    key: u64,
    since: Instant,
    /// Pasted meanwhile: the chat, and whether the text goes into the box as it is.
    next: VecDeque<(u64, bool)>,
}
impl Pasting {
    /// The program that owns the clipboard may never answer. Nothing waits for it
    /// longer than this.
    fn lasts(&self) -> bool {
        self.since.elapsed() < Duration::from_secs(4)
    }
    fn serves(&self, tab: u64) -> bool {
        self.lasts() && self.includes(tab)
    }
    fn includes(&self, tab: u64) -> bool {
        self.tab == tab || self.next.iter().any(|next| next.0 == tab)
    }
}
/// Where the pictures of a viewer come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// The message box.
    Box,
    /// A message of the chat.
    Doc(usize),
}
#[derive(Clone, Debug)]
pub enum Act {
    /// Looks at the clipboard, which can hold text, files or a picture.
    Paste,
    Clipboard(u64, Box<Act>),
    Pasted(u64, Result<paste::Found, String>),
    Text(u64, Option<String>),
    /// The text of the clipboard goes into the box, however long it is.
    Plain,
    Typed(u64, Option<String>),
    /// Picker for the main message box, separate from a drop on the window.
    Picked(u64, Vec<PathBuf>),
    /// Chosen files, each with its place among them.
    Opened(u64, Vec<(u64, Result<Picture, String>)>),
    /// Another file for a picture of this chat: the read it belongs to, the picture, the file.
    Swapped(u64, u64, u64, Result<Picture, String>),
    /// A part of the screen for a chat, once it was chosen.
    Snapped(u64, PathBuf),
    /// Something can be drawn now.
    Seen,
    CancelSend(u64),
    Remove(u64),
    Show(Source, usize),
    /// The next picture, or the one before.
    Step(bool),
    Close,
    /// The picture in the program that the system has for it.
    Open,
    /// Files are held over the window.
    Over(bool),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Msg::Picture(act)
    }
}

/// Whether a name is that of a picture. Reading tells for sure.
pub(crate) fn named(path: &Path) -> bool {
    let kind = path.extension().and_then(|e| e.to_str());
    kind.is_some_and(|e| KINDS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}
const KINDS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// A draft retains the identity of each selection, even when two queued
/// messages refer to different versions of the same path.
#[derive(Clone, Debug, Hash, PartialEq)]
pub(crate) struct Selection {
    pub path: PathBuf,
    pub version: Option<String>,
}

#[cfg(test)]
impl PartialEq<PathBuf> for Selection {
    fn eq(&self, path: &PathBuf) -> bool {
        &self.path == path
    }
}

pub(crate) fn selections(shots: &[Shot]) -> Vec<Selection> {
    shots
        .iter()
        .map(|s| Selection {
            path: s.file.path.clone(),
            version: s.file.selection().map(str::to_owned),
        })
        .collect()
}

pub(crate) fn restore(selections: Vec<Selection>) -> Vec<Shot> {
    selections
        .into_iter()
        .map(|s| Shot::new(next(), Picture::restore_selection(s.path, s.version)))
        .collect()
}

/// The pictures of a message that was written in an earlier run. Sending tells
/// when one of the files is gone.
pub(crate) fn kept(paths: Vec<PathBuf>) -> Vec<Shot> {
    let shot = |path| Shot::new(next(), Picture::kept(path));
    paths.into_iter().map(shot).collect()
}
pub(crate) fn paths(shots: &[Shot]) -> Vec<PathBuf> {
    shots.iter().map(|s| s.file.path.clone()).collect()
}

pub(crate) fn caption(shots: &[Shot]) -> String {
    let words = match (shots.len(), shots.iter().any(Shot::plain)) {
        (0, _) => return String::new(),
        (1, false) => ONE,
        (1, true) => FILE,
        (_, false) => MANY,
        (_, true) => FILES,
    };
    crate::lang::say(words).into()
}

pub(crate) async fn pick(dir: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dialog =
        rfd::AsyncFileDialog::new().set_title(crate::lang::say("Fotoğraf veya dosya ekle"));
    if let Some(dir) = dir {
        dialog = dialog.set_directory(dir)
    }
    let files = dialog.pick_files().await;
    let files = files.unwrap_or_default();
    files.iter().map(|f| f.path().to_owned()).collect()
}

fn numbered(paths: Vec<PathBuf>) -> Vec<(u64, PathBuf)> {
    paths.into_iter().map(|p| (next(), p)).collect()
}

pub(crate) fn open_files(paths: Vec<PathBuf>, remote: bool) -> Vec<(u64, Result<Picture, String>)> {
    read_files(numbered(paths), remote)
}

fn read_files(paths: Vec<(u64, PathBuf)>, remote: bool) -> Vec<(u64, Result<Picture, String>)> {
    let look = if remote {
        crate::ssh::files::open
    } else {
        Picture::open
    };
    paths
        .into_iter()
        .map(|(key, path)| (key, look(&path)))
        .collect()
}

/// Check the whole attachment set before adding a file, in either editor.
pub(crate) fn admit(
    shots: &mut Vec<Shot>,
    key: u64,
    file: Picture,
    remote: bool,
) -> Result<Task<Msg>, String> {
    if shots.iter().any(|s| s.file.path == file.path) {
        return Ok(Task::none());
    }
    if remote && shots.len() >= picture::MOST {
        let most = picture::MOST;
        return Err(format!("Bir mesaja en çok {most} dosya eklenebilir."));
    }
    let mut all: Vec<_> = shots.iter().map(|s| s.file.clone()).collect();
    all.push(file.clone());
    picture::fit(&all)?;
    let shot = Shot::new(key, file);
    let task = if shot.file.known() {
        shot.look()
    } else {
        let _ = shot.look.set(None);
        Task::none()
    };
    let at = shots.partition_point(|s| s.key < key);
    shots.insert(at, shot);
    Ok(task)
}

// Upper bound for decoded history thumbnails per tab. Draft and zoomed
// pictures have their own lifetimes and must survive scrolling.
const PREVIEW_BUDGET: usize = 32 * 1024 * 1024;
const PREVIEW_COUNT: usize = PREVIEW_BUDGET / (read::SMALL as usize * read::SMALL as usize * 4);
const MARGIN: usize = 8;
impl Tab {
    fn preview_bounds(&self) -> (usize, usize) {
        let len = self.docs.len();
        if len <= PREVIEW_COUNT {
            return (0, len);
        }
        if self.heights.len() != len {
            return (len.saturating_sub(PREVIEW_COUNT), len);
        }
        let (a, b, _, _) = self.visible(self.viewport.max(800.));
        (a.min(len), b.min(len))
    }
    fn nearby(&self) -> impl Iterator<Item = usize> {
        let (a, b) = self.preview_bounds();
        (a..b)
            .rev()
            .chain(b..(b + MARGIN).min(self.docs.len()))
            .chain((a.saturating_sub(MARGIN)..a).rev())
    }
    pub(crate) fn update_previews(&mut self) -> Task<Msg> {
        let (a, b) = self.preview_bounds();
        let len = self.docs.len();
        if self.preview_window == Some((len, a, b)) {
            return Task::none();
        }
        let prev = self.preview_window.replace((len, a, b));
        if let Some((n, first, last)) = prev {
            let shift = len.saturating_sub(n);
            let ranges = [
                first.saturating_sub(MARGIN)..(last + MARGIN).min(len),
                first.saturating_sub(MARGIN) + shift..(last + MARGIN + shift).min(len),
            ];
            let previous = || {
                ranges
                    .iter()
                    .take(if shift == 0 { 1 } else { 2 })
                    .cloned()
                    .flatten()
            };
            if !previous().any(|i| !self.docs[i].pictures.is_empty()) {
                if self.nearby().any(|i| !self.docs[i].pictures.is_empty()) {
                    return self.read_pictures();
                }
                return Task::none();
            }
            let mut remaining = PREVIEW_COUNT;
            let keep: std::collections::HashMap<_, _> = self
                .nearby()
                .map(|i| {
                    let count = remaining.min(self.docs[i].pictures.len());
                    remaining -= count;
                    (i, count)
                })
                .collect();
            // A new history page can shift all old indices by its length.
            for i in previous() {
                for shot in self.docs[i]
                    .pictures
                    .iter_mut()
                    .skip(*keep.get(&i).unwrap_or(&0))
                {
                    if shot.look.get().is_some() || Arc::weak_count(&shot.look) > 0 {
                        shot.look = Default::default();
                    }
                }
            }
        }
        if self.nearby().any(|i| !self.docs[i].pictures.is_empty()) {
            return self.read_pictures();
        }
        Task::none()
    }
    /// Reads how the pictures look that nobody has seen yet.
    pub(crate) fn read_pictures(&self) -> Task<Msg> {
        let sent = self
            .nearby()
            .flat_map(|i| &self.docs[i].pictures)
            .take(PREVIEW_COUNT);
        let shots = self.pictures.iter().chain(self.followups.shots());
        let mut reads = Vec::new();
        let mut index = HashMap::new();
        for shot in shots.chain(sent).filter(|s| s.seen().is_none()) {
            let path = shot.file.path.as_os_str();
            let i = index.entry(path).or_insert_with(|| {
                reads.push(Preview {
                    path: shot.file.path.clone(),
                    targets: Vec::new(),
                });
                reads.len() - 1
            });
            reads[*i].targets.push(Arc::downgrade(&shot.look));
        }
        if reads.is_empty() {
            return Task::none();
        }
        // The decoder already runs one at a time. Queue the next file only
        // after it returns, leaving blocking workers available for chat and SSH.
        let reads = stream::iter(reads).filter_map(|preview| async move {
            if preview.targets.iter().all(|t| t.strong_count() == 0) {
                return None;
            }
            Some(tokio::task::spawn_blocking(move || preview.read()).await)
        });
        Task::run(reads, |result| match result {
            Ok(()) => Act::Seen.into(),
            Err(e) => Msg::Saved(Err(e.to_string())),
        })
    }
    /// What stands in the box, as it goes out.
    pub(crate) fn written(&self) -> Message {
        let text = self.draft.text();
        let text = if !self.pictures.is_empty() && text.trim().is_empty() && self.along.is_empty() {
            caption(&self.pictures)
        } else {
            text
        };
        Message {
            text: self.along.spoken(crate::composer::spoken(text)),
            pictures: self.pictures.clone(),
        }
    }
}
impl App {
    /// Why no picture can go with a message of this chat. On another computer this is
    /// about every file.
    pub(crate) fn no_pictures(&self) -> Option<String> {
        let t = self.current();
        let conn = t.chat.connection;
        if t.ssh.is_some() {
            self.ssh_link().and_then(|link| link.lacks.clone())
        } else if conn.api() {
            Some("Doğrudan API sohbetleri yalnızca yazı taşır, dosya veya görsel eklenemez.".into())
        } else {
            (t.sees == Some(false)).then(|| format!("{} görsel kabul etmiyor.", conn.label()))
        }
    }
    /// Sends what stands in the box. It stays there when nothing was begun.
    pub(crate) fn send_written(&mut self) -> Task<Msg> {
        let t = self.tab();
        let (message, turn) = (t.written(), t.turn);
        let task = self.dispatch(Command::Send(message), None);
        let t = self.tab();
        if t.turn != turn {
            t.unload();
        }
        task
    }
    pub(crate) fn picture_act(&mut self, act: Act) -> Task<Msg> {
        if let Act::Pasted(tab, _) | Act::Text(tab, _) | Act::Typed(tab, _) = &act {
            if self.expire_paste() {
                return Task::none();
            }
            self.check_paste(*tab);
        }
        match act {
            Act::Clipboard(key, result) => {
                if self.pasting.as_ref().is_some_and(|p| p.key == key) {
                    return self.picture_act(*result);
                }
            }
            Act::Paste => return self.paste(false),
            Act::Pasted(tab, found) => return self.pasted(tab, found),
            Act::Plain => return self.paste(true),
            Act::Text(tab, Some(text)) => match self.set_beside(tab, &text) {
                Ok(false) => return self.picture_act(Act::Typed(tab, Some(text))),
                Ok(true) => return self.paste_done(),
                Err(why) => {
                    return Task::batch([self.not_pasted(why), self.paste_failed()]);
                }
            },
            Act::Text(_, None) | Act::Typed(_, None) => return self.paste_failed(),
            Act::Typed(tab, Some(text)) => {
                let edit = Action::Edit(Edit::Paste(Arc::new(text)));
                let typed = if self.current().id == tab {
                    self.apply(Msg::Edit(edit))
                } else {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                        t.draft.perform(edit)
                    }
                    Task::none()
                };
                return Task::batch([typed, self.paste_done()]);
            }
            Act::Picked(tab, paths) => {
                if self.current().id == tab && self.takes_files() {
                    return self.drop_files(&paths);
                }
            }
            Act::Opened(tab, found) => return self.opened(tab, found),
            Act::Swapped(tab, read, key, file) => return self.swapped(tab, read, key, file),
            Act::Snapped(tab, path) => return self.snapped(tab, path),
            Act::Seen => {}
            Act::CancelSend(id) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                    t.opening.send = None;
                }
            }
            Act::Remove(key) => {
                let t = self.tab();
                if let Some(at) = t.pictures.iter().position(|s| s.key == key) {
                    t.pictures.remove(at);
                    t.opening.cancel_send();
                }
                return focus();
            }
            Act::Show(source, at) => {
                let t = self.tab();
                let shots = match source {
                    Source::Box => &t.pictures,
                    Source::Doc(i) => match t.docs.get(i) {
                        Some(d) => &d.pictures,
                        None => return Task::none(),
                    },
                };
                // Only pictures are shown here.
                let before = shots.iter().take(at).filter(|s| !s.plain()).count();
                if shots.get(at).is_some_and(|s| !s.plain()) {
                    t.viewer = Some(Viewer {
                        shots: shots.iter().filter(|s| !s.plain()).cloned().collect(),
                        at: before,
                        large: Default::default(),
                    });
                    return self.enlarge();
                }
            }
            Act::Step(forward) => {
                if let Some(v) = &mut self.tab().viewer {
                    let to = v.at.checked_add_signed(if forward { 1 } else { -1 });
                    if let Some(to) = to.filter(|to| *to < v.shots.len()) {
                        (v.at, v.large) = (to, Default::default());
                        return self.enlarge();
                    }
                }
            }
            Act::Close => {
                self.tab().viewer = None;
                return focus();
            }
            Act::Open => {
                if let Some(v) = &self.current().viewer {
                    let path = v.shots[v.at].file.path.clone().into_os_string();
                    return blocking(move || crate::platform::open_target(path), Msg::Saved);
                }
            }
            Act::Over(over) => {
                self.load.moves(over);
                self.held = over && self.takes_files()
            }
        }
        Task::none()
    }
    /// Files can be dropped on what is in view.
    pub(crate) fn takes_files(&self) -> bool {
        let asked = self.asks_stop() || self.arriving() || self.current().makes();
        self.page == Page::Chat && !self.settings_open() && !self.sheet() && !asked
    }
    /// Reads the picture in view as large as the window can use it.
    fn enlarge(&mut self) -> Task<Msg> {
        let Some(v) = &self.current().viewer else {
            return Task::none();
        };
        let (path, large) = (v.shots[v.at].file.path.clone(), Arc::downgrade(&v.large));
        let read = move || {
            if let Some(large) = large.upgrade() {
                large.get_or_init(|| read::large(&path));
            }
        };
        blocking(read, |()| Act::Seen.into())
    }
    /// A new selection changes the draft even when the typed text stays the same.
    pub(crate) fn add_pictures(&mut self, paths: Vec<PathBuf>) -> Task<Msg> {
        if !paths.is_empty() {
            self.tab().opening.cancel_send();
        }
        self.read_for_box(paths)
    }
    /// Continue an existing drop or paste. Enter may already be waiting for it.
    pub(crate) fn read_for_box(&mut self, paths: Vec<PathBuf>) -> Task<Msg> {
        if paths.is_empty() {
            return Task::none();
        }
        if let Some(why) = self.no_pictures() {
            self.tab().error = why;
            self.tab().opening.send = None;
            return Task::none();
        }
        let tab = self.current().id;
        let remote = self.current().ssh.is_some();
        // Reserve positions before starting a read. Another drop can finish first.
        let paths = numbered(paths);
        let key = paths[0].0;
        self.tab().opening.batches.push(key);
        let read = async move {
            let task = tokio::task::spawn_blocking(move || read_files(paths, remote));
            // A stalled drive or a failed reader must not lock the composer.
            match tokio::time::timeout(Duration::from_secs(15), task).await {
                Ok(Ok(files)) => files,
                _ => vec![(key, Err("Dosyalar okunamadı.".into()))],
            }
        };
        Task::perform(read, move |found| Act::Opened(tab, found).into())
    }
    /// Both send shortcuts wait for the same draft, including all clipboard and file reads.
    pub(crate) fn waits_for_files(&mut self, msg: &Msg) -> bool {
        use crate::follow::Action as Queue;
        if !matches!(
            msg,
            Msg::Send
                | Msg::Queue(
                    Queue::Now
                        | Queue::Add
                        | Queue::AddLive
                        | Queue::Interrupt(_, _, None)
                        | Queue::Steer
                        | Queue::SteerHere(..)
                )
        ) {
            return false;
        }
        self.expire_paste();
        let paste = self.pastes();
        let t = self.tab();
        if !paste && t.opening.batches.is_empty() {
            t.opening.send = None;
            return false;
        }
        t.opening.send = Some(Box::new(Submission {
            msg: msg.clone(),
            turn: t.turn,
            text: t.draft.text(),
        }));
        true
    }
    fn opened(&mut self, tab: u64, found: Vec<(u64, Result<Picture, String>)>) -> Task<Msg> {
        let Some((key, _)) = found.first() else {
            return Task::none();
        };
        // The box may have moved to another folder, and has another chat there.
        let tab = self.waiting_for(*key).unwrap_or(tab);
        let front = self.takes_enter(tab);
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else {
            return Task::none();
        };
        let batches = &mut t.opening.batches;
        let Some(at) = batches.iter().position(|batch| batch == key) else {
            return Task::none();
        };
        batches.swap_remove(at);
        let mut looks = Vec::new();
        let remote = t.ssh.is_some();
        for (key, file) in found {
            match file.and_then(|file| admit(&mut t.pictures, key, file, remote)) {
                Ok(task) => looks.push(task),
                Err(why) => {
                    t.error = why;
                    t.opening.send = None;
                }
            }
        }
        if front && t.followups.editing.is_none() {
            looks.push(focus());
        }
        self.sends_after(tab, front, looks)
    }
    /// Reads the clipboard for the chat in view. A second paste waits for the first.
    fn paste(&mut self, plain: bool) -> Task<Msg> {
        self.expire_paste();
        let new = (self.current().id, plain);
        // A paste after Enter belongs to a new edit of the draft.
        self.tab().opening.send = None;
        if let Some(p) = &mut self.pasting {
            p.next.push_back(new);
            return Task::none();
        }
        self.paste_next([new].into())
    }
    /// The clipboard may have changed. Retire the read key and any queued reads
    /// before accepting a new send, so a late reply cannot change that draft.
    fn expire_paste(&mut self) -> bool {
        let Some(p) = self.pasting.take_if(|p| !p.lasts()) else {
            return false;
        };
        for t in self.tabs.iter_mut().filter(|t| p.includes(t.id)) {
            if t.opening.delayed() {
                t.opening.cancel_send();
                t.error = "Mesajın gönderilmedi. Yazdıkların duruyor.".into();
            }
        }
        true
    }
    fn paste_next(&mut self, mut next: VecDeque<(u64, bool)>) -> Task<Msg> {
        let Some((tab, plain)) = next.pop_front() else {
            return Task::none();
        };
        let key = self::next();
        self.pasting = Some(Pasting {
            tab,
            key,
            since: Instant::now(),
            next,
        });
        if plain {
            return iced::clipboard::read()
                .map(move |text| Act::Clipboard(key, Box::new(Act::Typed(tab, text))).into());
        }
        blocking(paste::find, move |found| {
            Act::Clipboard(key, Box::new(Act::Pasted(tab, found))).into()
        })
    }
    fn pasted(&mut self, tab: u64, found: Result<paste::Found, String>) -> Task<Msg> {
        let at = self.tabs.iter().position(|t| t.id == tab);
        let added = match (found, at) {
            // The window reads text itself, as in every other field.
            (Ok(paste::Found::Text), _) => {
                let Some(key) = self.pasting.as_ref().map(|p| p.key) else {
                    return Task::none();
                };
                return iced::clipboard::read()
                    .map(move |text| Act::Clipboard(key, Box::new(Act::Text(tab, text))).into());
            }
            (Err(why), at) => {
                if let Some(at) = at {
                    self.tabs[at].error = why
                }
                return self.paste_failed();
            }
            (Ok(found), Some(at)) => {
                // It belongs to the chat it was pasted in, also when another one is in view.
                let open = std::mem::replace(&mut self.active, at);
                let added = match found {
                    paste::Found::Files(paths) => self.take_files(&paths),
                    paste::Found::Picture(path) => self.read_for_box(vec![path]),
                    paste::Found::Text => Task::none(),
                };
                self.active = open;
                added
            }
            (Ok(_), None) => Task::none(),
        };
        // A deferred Send now waits for the file reads in this tab.
        Task::batch([added, self.paste_done()])
    }
    /// Compare before inserting the clipboard contents, so only that insertion can
    /// become part of a send requested earlier.
    fn check_paste(&mut self, tab: u64) {
        if self.pasting.as_ref().is_none_or(|p| p.tab != tab) {
            return;
        }
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else {
            return;
        };
        if let Some(send) = &t.opening.send
            && (send.turn != t.turn || send.text != t.draft.text())
        {
            t.opening.send = None;
            t.error = "Mesajın gönderilmedi. Yazdıkların duruyor.".into();
        }
    }
    pub(crate) fn pastes(&self) -> bool {
        let tab = self.current().id;
        self.pasting.as_ref().is_some_and(|p| p.serves(tab))
    }
    fn paste_failed(&mut self) -> Task<Msg> {
        if let Some(p) = &self.pasting
            && let Some(t) = self.tabs.iter_mut().find(|t| t.id == p.tab)
        {
            t.opening.send = None
        }
        self.paste_done()
    }
    /// Then comes what was pasted meanwhile, and Enter after the last of its chat.
    fn paste_done(&mut self) -> Task<Msg> {
        let Some(p) = self.pasting.take() else {
            return Task::none();
        };
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == p.tab)
            && let Some(send) = &mut t.opening.send
        {
            send.text = t.draft.text();
        }
        let next = self.paste_next(p.next);
        self.sends_after(p.tab, self.takes_enter(p.tab), vec![next])
    }
    /// The arrows go through the pictures in view.
    pub(crate) fn walks_pictures(&self) -> bool {
        let t = self.current();
        t.viewer.as_ref().is_some_and(|v| v.shots.len() > 1)
    }
}
