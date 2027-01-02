//! The files of the project beside its chat: the tree of them, and one file to read. Nothing
//! is written here, an editor of the user does that. The project of an SSH chat is on another
//! computer (far.rs), and all but the reading is the same.
mod far;
mod load;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;
mod tree;
mod view;

use crate::{
    app::{App, Doc, Msg, blocking},
    diff::{self, Chosen},
    git::sheet::fenced,
    palette::{End, Go, Item, Level, Sign},
    panel::{self, Tab},
    toast::Toast,
};
pub(crate) use far::{ground, space_of};
use huddlemux_core::{files, model::clean};
use iced::{
    Task,
    widget::{operation, scrollable},
};
pub(crate) use load::text;
use load::{Body, Page, Why};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};
use tree::Row;
pub(crate) use view::{PAGE, TREE};

/// How often the open file is looked at while an assistant works on the project.
const LIVE: Duration = Duration::from_secs(3);
/// Files of a project that are offered before anything is typed.
const RECENT: usize = 8;
/// Rows of the list to choose from.
const MOST: usize = 100;

#[derive(Clone, Debug)]
pub enum Act {
    /// Opens a file of the project, by its path in it.
    Open(String),
    /// Back to the tree.
    Close,
    /// None: it is as it was.
    Read(PathBuf, String, Option<Result<Arc<Page>, Why>>),
    /// The files of a project on another computer as they were the last time.
    Kept(PathBuf, Option<far::Listed>),
    /// The same as they are now.
    Listed(PathBuf, Result<far::Listed, String>),
    /// Opens or closes a folder of the tree.
    Fold(String),
    Scrolled(f32),
    /// Markdown as a page to read, or as it is written.
    Source,
    /// Asks which lines are chosen, and puts them into the message.
    Quote,
    Quoted(Option<Chosen>),
    /// Who wrote the first chosen line.
    Who,
    /// Puts the path on the clipboard.
    Copy,
    /// The same with a block of code on a page of Markdown.
    Code(usize),
    /// Reads the tree and the file again.
    Look,
    /// Reads the file again if it was written to.
    Pulse,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Reader(act)
    }
}
/// The file in view.
struct Open {
    path: String,
    reading: bool,
    /// None until it was read for the first time.
    page: Option<Result<Arc<Page>, Why>>,
    /// Its text as a page to read.
    prose: Option<Doc>,
}
/// What was open in one project.
#[derive(Default)]
struct Room {
    open: Option<Open>,
    recent: Vec<String>,
    unfolded: HashSet<String>,
}
#[derive(Default)]
pub struct Reader {
    rooms: HashMap<PathBuf, Room>,
    /// The tree of the project in view, and how far it is scrolled.
    rows: Vec<Row>,
    offset: f32,
    /// Markdown is shown as it is written.
    source: bool,
    /// Stops a file that is on its way from another computer.
    wanted: Arc<AtomicBool>,
}
fn to(list: &'static str, y: f32) -> Task<Msg> {
    operation::scroll_to(list, scrollable::AbsoluteOffset { x: 0., y })
}
/// Some lines of a file for a message, with the place they are at.
fn quoted(path: &str, lines: &Chosen) -> String {
    let place = match lines.from == lines.to {
        true => format!("{path}:{}", lines.from),
        false => format!("{path}:{}-{}", lines.from, lines.to),
    };
    let ending = Path::new(path).extension().and_then(|e| e.to_str());
    let plain = |e: &&str| e.chars().all(|c| c.is_ascii_alphanumeric());
    let language = ending.filter(plain).unwrap_or_default();
    format!("`{place}`\n{}\n", fenced(language, &lines.text))
}

impl App {
    fn unfolded_here(&self) -> Option<&HashSet<String>> {
        let room = self.reader.rooms.get(&self.ground()?)?;
        Some(&room.unfolded)
    }
    fn reads(&self) -> Option<&Open> {
        self.reader.rooms.get(&self.ground()?)?.open.as_ref()
    }
    fn reads_mut(&mut self) -> Option<&mut Open> {
        let dir = self.ground()?;
        self.reader.rooms.get_mut(&dir)?.open.as_mut()
    }
    /// How often the open file has to be looked at by itself.
    pub(crate) fn reader_pulse(&self) -> Option<Duration> {
        let shown = self.panel_shows(Tab::Files) && !self.away();
        (shown && self.reads().is_some() && self.ground_at_work()).then_some(LIVE)
    }
    /// The files of a project have come into view.
    pub(crate) fn reader_arrive(&mut self) -> Task<Msg> {
        self.reader.offset = 0.;
        self.plant();
        let list = self.read_files(false);
        Task::batch([list, self.read_open(), to(TREE, 0.)])
    }
    /// Something outside may have changed them.
    pub(crate) fn reader_glance(&mut self) -> Task<Msg> {
        if !self.panel_shows(Tab::Files) || self.ground().is_none() {
            return Task::none();
        }
        Task::batch([self.read_files(true), self.read_open()])
    }
    /// The tree is built once and not in every frame.
    fn plant(&mut self) {
        let none = HashSet::new();
        self.reader.rows = match (self.ground(), self.project_files()) {
            (Some(dir), Some(files)) => {
                let room = self.reader.rooms.get(&dir);
                tree::rows(&files.paths, room.map_or(&none, |room| &room.unfolded))
            }
            _ => Vec::new(),
        }
    }
    /// The files of the project were read.
    pub(crate) fn reader_listed(&mut self) {
        if self.panel_shows(Tab::Files) {
            self.plant()
        }
        if self.palette_open() && self.palette.level == Level::Files {
            self.refill()
        }
    }
    /// Why no file can be opened here.
    pub(crate) fn no_reader(&self) -> Option<&'static str> {
        match (&self.current().ssh, self.folder()) {
            (Some(_), _) => self.no_far_files(),
            (None, None) => Some("Önce klasör aç"),
            _ => None,
        }
    }

    pub(crate) fn reader_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(path) => self.read_file(path),
            Act::Close => {
                let Some(dir) = self.ground() else {
                    return Task::none();
                };
                let room = self.reader.rooms.get_mut(&dir);
                let Some(left) = room.and_then(|room| room.open.take()) else {
                    return Task::none();
                };
                self.reveal_file(&left.path)
            }
            Act::Read(dir, path, page) => self.file_read(&dir, &path, page),
            Act::Kept(at, found) => {
                self.files_kept(at, found);
                Task::none()
            }
            Act::Listed(at, found) => {
                self.files_listed(at, found);
                Task::none()
            }
            Act::Fold(path) => {
                if let Some(dir) = self.ground() {
                    let unfolded = &mut self.reader.rooms.entry(dir).or_default().unfolded;
                    if !unfolded.remove(&path) {
                        unfolded.insert(path);
                    }
                    self.plant()
                }
                Task::none()
            }
            Act::Scrolled(y) => {
                self.reader.offset = y;
                Task::none()
            }
            Act::Source => {
                self.reader.source = !self.reader.source;
                to(PAGE, 0.)
            }
            Act::Quote => diff::chosen(PAGE).map(|lines| Act::Quoted(lines).into()),
            Act::Quoted(lines) => self.quote_file(lines),
            Act::Who => match self.reads().map(|open| open.path.clone()) {
                Some(path) => diff::chosen(PAGE)
                    .map(move |lines| crate::author::Act::At(path.clone(), lines).into()),
                None => Task::none(),
            },
            Act::Copy => match self.reads().map(|open| self.whole_path(&open.path)) {
                Some(path) => {
                    self.update(crate::sidebar::act::Act::Copy("Dosya yolu", path).into())
                }
                None => Task::none(),
            },
            Act::Code(block) => {
                let doc = self.reads().and_then(|open| open.prose.as_ref());
                match doc.and_then(|doc| doc.code(block)) {
                    Some((_, code)) => iced::clipboard::write(code.to_owned()),
                    None => Task::none(),
                }
            }
            Act::Look => Task::batch([self.read_files(true), self.read_open()]),
            Act::Pulse => self.read_open(),
        }
    }
    fn read_file(&mut self, path: String) -> Task<Msg> {
        let Some(dir) = self.ground() else {
            return self.update(panel::Act::Show(Tab::Files).into());
        };
        let room = self.reader.rooms.entry(dir).or_default();
        room.recent.retain(|old| *old != path);
        room.recent.insert(0, path.clone());
        room.recent.truncate(RECENT);
        room.unfolded.extend(tree::around(&path).map(str::to_owned));
        let other = room.open.as_ref().is_none_or(|open| open.path != path);
        if other {
            room.open = Some(Open {
                path: path.clone(),
                reading: false,
                page: None,
                prose: None,
            })
        }
        let read = self.read_open();
        let show = match self.panel_shows(Tab::Files) && self.page == crate::app::Page::Chat {
            true => Task::none(),
            false => self.update(panel::Act::Show(Tab::Files).into()),
        };
        self.plant();
        let top = if other { to(PAGE, 0.) } else { Task::none() };
        Task::batch([show, read, top, self.reveal_file(&path)])
    }
    /// Scrolls the tree just as far as the row of a file needs.
    fn reveal_file(&mut self, path: &str) -> Task<Msg> {
        let room = self.tree_height();
        let files = self.project_files();
        let own = |row: &Row| files.is_some_and(|files| files.paths[row.at] == path);
        let at = self.reader.rows.iter().position(own);
        let y = at.and_then(|at| crate::git::into_view(at, self.reader.offset, room));
        self.reader.offset = y.unwrap_or(self.reader.offset);
        to(TREE, self.reader.offset)
    }
    fn read_open(&mut self) -> Task<Msg> {
        let Some(dir) = self.ground() else {
            return Task::none();
        };
        let far = self.current().ssh.is_some();
        let Some(open) = self.reads_mut().filter(|open| !open.reading) else {
            return Task::none();
        };
        open.reading = true;
        let known = match &open.page {
            Some(Ok(page)) => Some(page.stamp.clone()),
            _ => None,
        };
        let path = open.path.clone();
        if far {
            return self.read_there(dir, path, known);
        }
        let (at, name) = (dir.clone(), path.clone());
        blocking(
            move || load::page(&dir, &path, known.as_ref()).map(|page| page.map(Arc::new)),
            move |page| Act::Read(at.clone(), name.clone(), page).into(),
        )
    }
    fn file_read(
        &mut self,
        dir: &Path,
        path: &str,
        page: Option<Result<Arc<Page>, Why>>,
    ) -> Task<Msg> {
        let shown = self.ground().is_some_and(|ground| ground == dir);
        let room = self.reader.rooms.get_mut(dir);
        let open = room.and_then(|room| room.open.as_mut());
        let Some(open) = open.filter(|open| open.path == path) else {
            return Task::none();
        };
        open.reading = false;
        let Some(page) = page else {
            // Another file has stopped it, and this one is in view again.
            return match shown && open.page.is_none() {
                true => self.read_open(),
                false => Task::none(),
            };
        };
        open.prose = match &page {
            Ok(page) => match &page.body {
                Body::Text(text) => text.prose.clone().map(|text| Doc::new(false, text)),
                _ => None,
            },
            Err(_) => None,
        };
        open.page = Some(page);
        Task::none()
    }
    /// The chosen lines go into the message. Without any the name of the file does, where
    /// the assistant can read it.
    fn quote_file(&mut self, lines: Option<Chosen>) -> Task<Msg> {
        let Some(path) = self.reads().map(|open| open.path.clone()) else {
            return Task::none();
        };
        match lines {
            Some(lines) => self.add_to_message(&quoted(&path, &lines)),
            None if self.names_files() => {
                self.write_mention(&path);
                self.activate()
            }
            None => self.toast(Toast::new("Önce eklemek istediğin satırları seç.")),
        }
    }

    /// What the palette offers for some typed letters, as "@" in a message does.
    pub(crate) fn file_items(&self, typed: &str) -> (Vec<Item>, usize) {
        let Some(files) = self.project_files() else {
            return (Vec::new(), 0);
        };
        let room = self.ground().and_then(|dir| self.reader.rooms.get(&dir));
        // Another name may be typed there too. That one opens here, and not at this line.
        let last = |name: &str| name.rsplit(['/', '\\']).next().map(str::to_lowercase);
        let meant = self.palette.picks.as_ref();
        let meant = meant.map(|(name, line)| (last(name), *line));
        let row = |path: &str, head: &'static str| {
            let over = path.strip_suffix(tree::name(path)).unwrap_or_default();
            let meant = meant.as_ref().filter(|(name, _)| *name == last(path));
            let msg = match meant {
                None => Act::Open(path.to_owned()).into(),
                Some((_, line)) => {
                    let line = line.map_or_else(String::new, |line| format!(":{line}"));
                    let link = format!("{}{line}", path.replace('%', "%25"));
                    crate::open::Open::Link(link).into()
                }
            };
            let go = Go::Say(Box::new(msg));
            Item {
                id: path.to_owned(),
                head,
                note: clean(over.trim_end_matches('/')),
                end: End::Nothing,
                ..Item::new(Sign::Icon("file"), clean(tree::name(path)), go)
            }
        };
        let typed = typed.trim();
        let recent = room.map_or(&[][..], |room| &room.recent);
        let recent: Vec<_> = match typed {
            "" => recent
                .iter()
                .filter(|p| files.paths.binary_search(p).is_ok())
                .collect(),
            _ => Vec::new(),
        };
        let head = if recent.is_empty() {
            ""
        } else {
            "Projedeki dosyalar"
        };
        // Folders are found too. Twice as many leave enough files in most cases.
        let found = files::search(files, typed, MOST * 2);
        let found = found.iter().map(|hit| hit.path);
        let found = found.filter(|p| !tree::folder(p) && !recent.iter().any(|r| r == p));
        let mut found: Vec<_> = found.map(|path| row(path, head)).collect();
        let rest = found.len().saturating_sub(MOST);
        found.truncate(MOST);
        let first = recent.iter().map(|path| row(path, "Son açılanlar"));
        (first.chain(found).collect(), rest)
    }
}
