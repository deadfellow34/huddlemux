//! What changed in the folder of a chat while a turn ran. The files are recorded
//! before and after it, so their lines can be shown and the change can be taken
//! back. Somebody else may have written there too: nothing here says that it was
//! the assistant.
mod back;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    app::{App, Msg, Tab, blocking, focus},
    diff::{self, File},
    git::sheet,
    turn::Attempt,
};
pub use back::Ask;
use huddlemux_core::{
    chat::Chat,
    git::snapshot::{self, FileChange, Restore, Skip, Snapshot, Store},
    system,
};
use iced::Task;
#[cfg(feature = "visual-test")]
pub(crate) use scenes::{SCENES, live};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
};

/// Why nothing is known about a folder outside of any repository. The Git page can
/// begin one there.
pub(crate) const BARE: &str =
    "Bu klasörde Git deposu yok, bu yüzden değişen dosyalar gösterilemiyor.";
/// Turns of a chat whose files stay recorded. An older one keeps the names.
const KEPT: usize = 20;

/// Where the files of all chats of this window are recorded.
#[derive(Clone, Debug, Default)]
pub struct Records(Arc<RwLock<Place>>);
#[derive(Debug, Default)]
enum Place {
    #[default]
    New,
    Open(Store),
    Closed,
}
impl Records {
    /// Runs Git and waits for it, so this is nothing for the thread of the window.
    pub(super) fn with<T>(
        &self,
        work: impl FnOnce(&Store) -> Result<T, String>,
    ) -> Result<T, String> {
        let read = || self.0.read().unwrap_or_else(PoisonError::into_inner);
        if matches!(*read(), Place::New) {
            let mut place = self.0.write().unwrap_or_else(PoisonError::into_inner);
            if matches!(*place, Place::New) {
                *place = Place::Open(Store::open(&system::own()?.join("turns"))?)
            }
        }
        match &*read() {
            Place::Open(store) => work(store),
            _ => Err("Huddlemux kapanıyor.".into()),
        }
    }
    fn shot(&self, dir: &Path) -> Result<Snapshot, String> {
        self.with(|store| match store.attempt(dir)? {
            snapshot::Attempt::Taken(shot) => Ok(shot),
            snapshot::Attempt::Skipped(Skip::NoRepository) => Err(BARE.into()),
            snapshot::Attempt::Skipped(why) => Err(why.message().into()),
        })
    }
    /// Deletes what was recorded. If somebody still reads it, the next start does.
    pub fn close(&self) {
        if let Ok(mut place) = self.0.try_write() {
            *place = Place::Closed
        }
    }
    #[cfg(any(test, feature = "visual-test"))]
    pub fn at(base: &Path) -> Self {
        let store = Store::open(base).expect("a folder for the records");
        Self(Arc::new(RwLock::new(Place::Open(store))))
    }
}

/// The folder of a chat around one turn.
pub struct Watch {
    records: Records,
    dir: PathBuf,
    before: Result<Snapshot, String>,
    after: Result<Snapshot, String>,
}
impl Watch {
    /// Records the folder before a turn. A direct API has no tools that write.
    pub fn begin(records: &Records, chat: &Chat) -> Option<Self> {
        if chat.connection.api() {
            return None;
        }
        Some(Self {
            before: records.shot(&chat.cwd),
            records: records.clone(),
            dir: chat.cwd.clone(),
            after: Err(String::new()),
        })
    }
    /// The turn has ended. Nothing may write between this and the next turn.
    pub fn end(&mut self) {
        if self.before.is_ok() {
            self.after = self.records.shot(&self.dir)
        }
    }
    pub fn compare(self) -> Touched {
        let pair = self.before.and_then(|before| Ok((before, self.after?)));
        let found = pair.and_then(|(before, after)| {
            let files = self.records.with(|store| {
                let files = store.changes(&before, &after)?;
                // The archive reports errors on its status page. A failed save
                // must not disable in-session diff, undo or redo.
                let _ = store.archive_turn(&self.dir, &before, &after, files.len());
                Ok(files)
            })?;
            Ok((files, (before, after)))
        });
        match found {
            Ok((files, pair)) => Touched {
                kept: (!files.is_empty()).then_some(pair),
                files,
                dir: self.dir,
                ..Touched::default()
            },
            Err(why) => Touched {
                unknown: Some(why),
                ..Touched::default()
            },
        }
    }
}

/// The files that one turn left different.
#[derive(Clone, Debug, Default)]
pub struct Touched {
    pub files: Vec<FileChange>,
    /// Why nobody knows what changed.
    pub unknown: Option<String>,
    dir: PathBuf,
    /// The folder before the turn and after it.
    kept: Option<(Snapshot, Snapshot)>,
    /// Files whose change was taken back, by their path.
    back: BTreeSet<String>,
    /// All rows of the card are shown.
    whole: bool,
    /// Files are being put back, or it is looked at which ones can be.
    busy: bool,
}
/// Added and removed lines. Those of some files cannot be counted.
fn counted<'a>(files: impl Iterator<Item = &'a FileChange>) -> (u32, u32) {
    files.fold((0, 0), |(added, removed), f| {
        let some = |n: Option<usize>| n.unwrap_or(0) as u32;
        (added + some(f.added), removed + some(f.removed))
    })
}
impl Touched {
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
    Ready(At, bool, Result<Box<Restore>, String>),
    Answer(bool),
    Ended(
        At,
        bool,
        Vec<String>,
        Result<(usize, Option<PathBuf>), String>,
    ),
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
        for old in known.filter(|t| t.kept.is_some()).skip(KEPT) {
            old.kept = None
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
            Act::Ended(at, again, paths, result) => {
                return self.back_ended(at, again, paths, result);
            }
        }
        Task::none()
    }
    fn show_lines(&mut self, at: At, path: String) -> Task<Msg> {
        let records = self.records.clone();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == at.tab) else {
            return Task::none();
        };
        let Some((before, after)) = tab.touched(at.turn).and_then(|t| t.kept.clone()) else {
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
                let patch = records.with(|store| store.patch(&before, &after, Some(&what)))?;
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
