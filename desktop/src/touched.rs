//! What changed in the folder of a chat while a turn ran. The files are recorded
//! before and after it, so their lines can be shown and the change can be taken
//! back. Somebody else may have written there too: nothing here says that it was
//! the assistant.
mod back;
mod far;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
mod since;
#[cfg(test)]
mod tests;
mod view;
mod way;

use crate::{
    app::{App, Msg, Tab, blocking, focus},
    diff::{self, File},
    git::sheet,
    turn::Attempt,
};
pub use back::Ask;
pub(crate) use back::{ANEW, leftover, staying};
pub(crate) use huddlemux_core::turns::Shown;
use huddlemux_core::{
    chat::Chat,
    git::snapshot::{FileChange, Skip, Snapshot, Store},
    system,
    turns::{self, Done, Shelf, Turn},
};
use iced::Task;
#[cfg(feature = "visual-test")]
pub(crate) use scenes::{SCENES, live};
pub(crate) use since::Later;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
};
pub(crate) use way::{Proposal, There, read};

/// Why nothing is known about a folder outside of any repository. The Git page can
/// begin one there.
pub(crate) const BARE: &str =
    "Bu klasörde Git deposu yok, bu yüzden değişen dosyalar gösterilemiyor.";
/// Turns of a chat whose files stay in the records of this window. Those of an older one are
/// on the disk.
const KEPT: usize = 20;

/// Where the files of all chats of this window are recorded. The second is the folder that
/// they are kept in for a while, if that is not the one of the program.
#[derive(Clone, Debug, Default)]
pub struct Records(Arc<RwLock<Place>>, Option<PathBuf>);
#[derive(Debug, Default)]
enum Place {
    #[default]
    New,
    Open(Arc<Store>),
    Closed,
}
impl Records {
    fn store(&self) -> Result<Arc<Store>, String> {
        let read = || self.0.read().unwrap_or_else(PoisonError::into_inner);
        if matches!(*read(), Place::New) {
            let mut place = self.0.write().unwrap_or_else(PoisonError::into_inner);
            if matches!(*place, Place::New) {
                *place = Place::Open(Arc::new(Store::open(&system::own()?.join("turns"))?))
            }
        }
        match &*read() {
            Place::Open(store) => Ok(store.clone()),
            _ => Err("Huddlemux kapanıyor.".into()),
        }
    }
    /// Runs Git and waits for it, so this is nothing for the thread of the window.
    pub(super) fn with<T>(
        &self,
        work: impl FnOnce(&Store) -> Result<T, String>,
    ) -> Result<T, String> {
        work(&*self.store()?)
    }
    /// Where the turns stay when the window is closed.
    pub(crate) fn shelf(&self) -> Result<Shelf, String> {
        match &self.1 {
            Some(home) => Ok(Shelf::of(home)),
            None => Shelf::own(),
        }
    }
    /// The folder of the program, where the snapshots lie as well.
    pub(crate) fn home(&self) -> Result<PathBuf, String> {
        self.1.clone().map_or_else(system::own, Ok)
    }
    /// Deletes what was recorded. If somebody still reads it, the next start does.
    pub fn close(&self) {
        if let Ok(mut place) = self.0.try_write() {
            *place = Place::Closed
        }
    }
    #[cfg(any(test, feature = "visual-test"))]
    pub fn at(base: &std::path::Path) -> Self {
        let store = Store::open(base).expect("a folder for the records");
        let place = Place::Open(Arc::new(store));
        Self(
            Arc::new(RwLock::new(place)),
            Some(base.with_extension("ev")),
        )
    }
}

/// The folder of a chat around one turn.
pub struct Watch(turns::Watch);
impl Watch {
    /// Records the folder before a turn. A direct API has no tools that write.
    pub fn begin(records: &Records, chat: &Chat) -> Option<Self> {
        if chat.connection.api() {
            return None;
        }
        let shelf = records.shelf().ok()?;
        turns::Watch::with(shelf, records.store(), &chat.cwd).map(Self)
    }
    /// The turn has ended. Nothing may write between this and the next turn.
    pub fn end(&mut self) {
        self.0.stop()
    }
    pub fn compare(self, chat: &Chat) -> Touched {
        // The archive reports errors on its status page. A failed save
        // must not disable in-session diff, undo or redo.
        let _ = self.0.archive();
        let session = chat.id.as_deref().unwrap_or_default();
        let (turn, ends) = self.0.end(chat.connection.provider().bin(), session);
        let ends = ends.filter(|_| !turn.files.is_empty());
        Touched::of(turn, ends.map(|(before, after)| Kept::Here(before, after)))
    }
}

/// Where the content of a turn is, as it was before and after it.
#[derive(Clone, Debug)]
enum Kept {
    Here(Snapshot, Snapshot),
    /// On the disk of this computer.
    Shelf,
    /// With the program on the computer of the chat.
    There,
}
/// The files that one turn left different.
#[derive(Clone, Debug, Default)]
pub struct Touched {
    pub files: Vec<FileChange>,
    /// Why nobody knows what changed.
    pub unknown: Option<String>,
    /// Its name on the shelf of the computer that it ran on.
    id: String,
    /// The folder of the chat, or what stands for it (reader/far.rs).
    dir: PathBuf,
    kept: Option<Kept>,
    /// The disk has it as well. One that is very large it does not have.
    stays: bool,
    /// Files whose change was taken back, by their path.
    back: BTreeSet<String>,
    /// All rows of the card are shown.
    whole: bool,
    /// Files are being put back, or it is looked at which ones can be.
    busy: bool,
}
impl Touched {
    fn of(turn: Turn, kept: Option<Kept>) -> Self {
        let bare = turn.unknown == Skip::NoRepository.message();
        let unknown = if bare { BARE.into() } else { turn.unknown };
        Self {
            files: turn.files,
            unknown: Some(unknown).filter(|why| !why.is_empty()),
            id: turn.id,
            dir: turn.dir,
            kept,
            stays: turn.kept,
            back: turn.back,
            ..Self::default()
        }
    }
    /// The same for whoever works on the files.
    fn turn(&self) -> Turn {
        Turn {
            id: self.id.clone(),
            dir: self.dir.clone(),
            files: self.files.clone(),
            back: self.back.clone(),
            ..Turn::default()
        }
    }
}
/// Added and removed lines. Those of some files cannot be counted.
fn counted<'a>(files: impl Iterator<Item = &'a FileChange>) -> (u32, u32) {
    files.fold((0, 0), |(added, removed), f| {
        let some = |n: Option<usize>| n.unwrap_or(0) as u32;
        (added + some(f.added), removed + some(f.removed))
    })
}
impl Touched {
    /// The one file that the turn has changed, if it is in this folder.
    pub(crate) fn only(&self, dir: &Path) -> Option<&str> {
        match &self.files[..] {
            [one] if self.dir == dir => Some(&one.path),
            _ => None,
        }
    }
    /// The files whose change is still there.
    fn still(&self) -> impl Iterator<Item = &FileChange> {
        self.files.iter().filter(|f| !self.back.contains(&f.path))
    }
    pub(crate) fn all_back(&self) -> bool {
        self.still().next().is_none()
    }
}

/// The window with the lines of a turn.
pub struct Lines {
    turn: u64,
    path: String,
    /// None while it is read.
    file: Option<Result<Arc<File>, String>>,
    /// At most this many lines are drawn.
    shown: u32,
    /// How far its list is scrolled, and the height in view.
    offset: f32,
    height: f32,
}

/// A turn of a chat of this window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub tab: u64,
    pub turn: u64,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// All rows of a turn's card, or only the first ones.
    Whole(At),
    /// Shows a file among the changes beside the chat, as long as it is not committed.
    /// After that its lines of this turn.
    Beside(At, String),
    /// Shows the lines of a file, by its path.
    Show(At, String),
    Read(At, String, Result<Arc<File>, String>),
    /// The next file of the list, or the one before.
    Next(bool),
    More,
    Scrolled(f32, f32),
    /// A block of the file goes into the message.
    Quote(usize),
    Close,
    /// Takes the change of one file or of all files back.
    Undo(At, Option<String>),
    /// Makes it again.
    Redo(At, Option<String>),
    Ready(At, bool, Result<Box<Proposal>, String>),
    Answer(bool),
    Ended(At, bool, Result<Box<Done>, String>),
    /// What the computer of a chat over SSH tells of a turn that has just ended.
    Told(At, Result<Box<Turn>, String>),
    /// The turns of a chat that was opened again, as far as they are still kept.
    Known(u64, Vec<Turn>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Touched(act)
    }
}

impl Tab {
    /// What a turn changed has become known.
    pub(crate) fn learn(&mut self, turn: u64, touched: Touched) {
        if let Some(a) = self.turn(turn) {
            a.touched = Some(Box::new(touched))
        }
        let known = self.docs.iter_mut().rev();
        let known = known.filter_map(|d| d.attempt.as_mut()?.touched.as_mut());
        let here = known.filter(|t| matches!(t.kept, Some(Kept::Here(..))));
        for old in here.skip(KEPT) {
            // It is read from the disk again when somebody wants it.
            old.kept = old.stays.then_some(Kept::Shelf)
        }
    }
    fn touched(&mut self, turn: u64) -> Option<&mut Touched> {
        self.turn(turn)?.touched.as_deref_mut()
    }
    /// The turn whose lines are open.
    fn opened(&self) -> Option<(&Lines, &Attempt, &Touched)> {
        let lines = self.lines.as_ref()?;
        let mut turns = self.docs.iter().rev().filter_map(|d| d.attempt.as_deref());
        let a = turns.find(|a| a.id == lines.turn)?;
        Some((lines, a, a.touched.as_deref()?))
    }
}
impl App {
    fn touched_at(&mut self, at: At) -> Option<&mut Touched> {
        let tab = self.tabs.iter_mut().find(|t| t.id == at.tab)?;
        tab.touched(at.turn)
    }
    pub(crate) fn touched_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Whole(at) => {
                if let Some(t) = self.touched_at(at) {
                    t.whole = !t.whole
                }
            }
            Act::Beside(at, path) => {
                let own = self.touched_at(at).is_some_and(|t| !t.back.contains(&path));
                return match own && self.changed_file(&path).is_some() {
                    true => self.show_changed(path),
                    false => self.show_lines(at, path),
                };
            }
            Act::Show(at, path) => return self.show_lines(at, path),
            Act::Read(at, path, file) => {
                let tab = self.tabs.iter_mut().find(|t| t.id == at.tab);
                let lines = tab.and_then(|t| t.lines.as_mut());
                if let Some(l) = lines.filter(|l| l.turn == at.turn && l.path == path) {
                    l.file = Some(file)
                }
            }
            Act::Next(forward) => {
                let Some((lines, _, touched)) = self.current().opened() else {
                    return Task::none();
                };
                let at = At {
                    tab: self.current().id,
                    turn: lines.turn,
                };
                let now = touched.files.iter().position(|f| f.path == lines.path);
                let next = match (now, forward) {
                    (Some(i), true) => i + 1,
                    (Some(i), false) => i.wrapping_sub(1),
                    (None, _) => 0,
                };
                if let Some(path) = touched.files.get(next).map(|f| f.path.clone()) {
                    return self.show_lines(at, path);
                }
            }
            Act::More => {
                if let Some(l) = &mut self.tab().lines {
                    l.shown = l.shown.saturating_add(sheet::LINES)
                }
            }
            Act::Scrolled(offset, height) => {
                if let Some(l) = &mut self.tab().lines {
                    (l.offset, l.height) = (offset, height)
                }
            }
            Act::Quote(block) => {
                let lines = self.current().lines.as_ref();
                let file = lines.and_then(|l| Some((l.file.as_ref()?.as_ref().ok()?, &l.path)));
                let words = file.and_then(|(file, path)| sheet::quote(file, path, block));
                if let Some(words) = words {
                    self.tab().lines = None;
                    return self.add_to_message(&words);
                }
            }
            Act::Close => {
                self.tab().lines = None;
                return focus();
            }
            Act::Undo(at, path) => return self.ask_back(at, path, false),
            Act::Redo(at, path) => return self.ask_back(at, path, true),
            Act::Ready(at, again, plan) => self.back_asked(at, again, plan),
            Act::Answer(yes) => return self.back_answer(yes),
            Act::Ended(at, again, result) => return self.back_ended(at, again, result),
            Act::Told(at, turn) => return self.told_there(at, turn),
            Act::Known(tab, turns) => self.turns_known(tab, turns),
        }
        Task::none()
    }
    fn show_lines(&mut self, at: At, path: String) -> Task<Msg> {
        let way = self.way_to(at);
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == at.tab) else {
            return Task::none();
        };
        let turn = tab.touched(at.turn).filter(|t| t.kept.is_some());
        let Some(turn) = turn.map(|t| t.turn()) else {
            return Task::none();
        };
        let list = tab.lines.take().filter(|l| l.turn == at.turn);
        let (offset, height) = list.map_or((0., 0.), |l| (l.offset, l.height));
        tab.lines = Some(Lines {
            turn: at.turn,
            path: path.clone(),
            file: None,
            shown: sheet::LINES,
            offset,
            height,
        });
        let what = path.clone();
        let read = blocking(
            move || {
                let patch = way?.patch(&turn, &what)?;
                let file = diff::read(&patch).0.into_iter().next();
                let mut file = file.ok_or("Bu dosyanın satırları okunamadı.")?;
                // The patch may write the name with escapes.
                file.path = what;
                file.prepare(sheet::LINES);
                Ok(Arc::new(file))
            },
            move |file| Act::Read(at, path.clone(), file).into(),
        );
        Task::batch([read, sheet::to(0.)])
    }
    /// The arrow keys go through the files: nothing stands over the window.
    pub(crate) fn lines_walk(&self) -> bool {
        let t = self.current();
        let covered = self.popup.is_some() || self.settings_open() || t.restore.is_some();
        t.lines.is_some() && !covered
    }
}
