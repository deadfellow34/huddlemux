//! "@" in the message box lists the files of the project, and below them earlier chats.
//! The name of a file goes into the text the way the assistants understand it. A chat
//! goes beside the text (along/talk.rs).
use super::menu::{Choice, Sign, under};
use crate::{
    along::talk,
    app::{App, Msg, Page, Tab, blocking, focus},
    palette::{Item, Level, Move},
    pictures,
    shortcuts::{Do, spelled},
};
use huddlemux_core::files::{self, Files};
use iced::{
    Task,
    widget::text_editor::{Action, Content, Cursor, Edit, Position},
};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// Rows offered at once. With chats under them there are fewer files, so that the
/// chats are in view: more letters bring down the others.
const MOST: usize = 40;
const BESIDE: usize = 8;
const FIRST: usize = 6;
/// A list this old is read again when the next "@" is typed.
const AGE: Duration = Duration::from_secs(10);

/// The files of one project.
#[derive(Default)]
pub struct Listing {
    dir: PathBuf,
    files: Arc<Files>,
    read: Option<Instant>,
    /// The folder that is being read now.
    reading: Option<PathBuf>,
    error: String,
    /// What another computer calls this list, when it is one of there.
    stamp: String,
    /// The lists of the projects before, the last one first.
    kept: Vec<Kept>,
}
/// The files of a project that was in view before.
struct Kept {
    dir: PathBuf,
    files: Arc<Files>,
    read: Option<Instant>,
    stamp: String,
}
/// So many of them stay at hand.
const KEPT: usize = 5;
impl Listing {
    /// Turns to another project, with what was read of it before.
    fn turn_to(&mut self, dir: PathBuf) {
        let mut last = std::mem::take(self);
        if last.read.is_some() && !last.files.paths.is_empty() {
            let kept = Kept {
                dir: last.dir,
                files: last.files,
                read: last.read,
                stamp: last.stamp,
            };
            last.kept.insert(0, kept)
        }
        let known = last.kept.iter().position(|kept| kept.dir == dir);
        if let Some(known) = known.map(|at| last.kept.remove(at)) {
            (self.files, self.read, self.stamp) = (known.files, known.read, known.stamp)
        }
        last.kept.truncate(KEPT);
        (self.dir, self.kept) = (dir, last.kept)
    }
}
#[cfg(any(test, feature = "visual-test"))]
impl Listing {
    /// As if this folder had just been read.
    pub fn of(dir: PathBuf, paths: &[&str]) -> Self {
        let paths = paths.iter().map(|p| (*p).to_owned()).collect();
        let files = Files {
            paths,
            truncated: false,
        };
        Self {
            dir,
            files: Arc::new(files),
            read: Some(Instant::now()),
            ..Default::default()
        }
    }
}
/// A name that is being typed.
#[derive(Clone, Debug)]
pub struct Mention {
    line: usize,
    /// The bytes from "@" to the pointer.
    at: Range<usize>,
    query: String,
    hits: Vec<String>,
    talks: Vec<Item>,
}

/// The mention that ends at `column` of a line. It begins where a word does,
/// so an address like "ali@ornek.com" is none.
fn typed(line: &str, column: usize) -> Option<(Range<usize>, String)> {
    let before = line.get(..column)?;
    let begins = |i: usize| {
        let last = before[..i].chars().next_back();
        last.is_none_or(|c| c.is_whitespace() || "([{\"'“‘".contains(c))
    };
    let from = before
        .rmatch_indices('@')
        .map(|(i, _)| i)
        .find(|&i| begins(i))?;
    let name = &before[from + 1..];
    // A quote lets the name have blanks, until the next quote.
    let query = match name.strip_prefix('"') {
        Some(rest) if rest.contains('"') => return None,
        Some(rest) => rest,
        None if name.contains(char::is_whitespace) => return None,
        None => name,
    };
    Some((from..column, query.to_owned()))
}
fn folder(path: &str) -> bool {
    path.ends_with('/')
}
/// The name of a file, and the folders over it.
fn split(path: &str) -> (&str, &str) {
    let whole = path.trim_end_matches('/');
    match whole.rfind('/') {
        Some(i) => (&path[i + 1..], &path[..i]),
        None => (path, ""),
    }
}
/// Puts `text` in place of a part of a line.
fn replace(draft: &mut Content, line: usize, at: Range<usize>, text: String) {
    let place = |column| Position { line, column };
    draft.move_to(Cursor {
        position: place(at.end),
        selection: Some(place(at.start)),
    });
    draft.perform(Action::Edit(Edit::Paste(Arc::new(text))))
}

impl Tab {
    fn mention(&self) -> Option<(usize, Range<usize>, String)> {
        let Cursor {
            position,
            selection: None,
        } = self.draft.cursor()
        else {
            return None;
        };
        let line = self.draft.line(position.line)?;
        let (at, query) = typed(&line.text, position.column)?;
        Some((position.line, at, query))
    }
}
impl App {
    /// Follows the pointer in the draft. Only typing opens the list; moving
    /// out of the name closes it.
    pub(crate) fn follow_mention(&mut self, edited: bool) -> Task<Msg> {
        let t = self.current();
        let far = t.ssh.is_some();
        // The files of the project can be offered. A chat over there may have others only.
        let names = match far {
            true => self.names_files(),
            false => !t.chat.cwd.as_os_str().is_empty(),
        };
        let can_talk_far = far && self.no_talk().is_none();
        let now = t.mention().filter(|_| names || can_talk_far);
        let was = self.mention.take();
        let Some((line, at, query)) = now else {
            return Task::none();
        };
        let same = was.is_some_and(|m| m.line == line && m.at.start == at.start);
        if !edited && !same {
            return Task::none();
        }
        let talks = self.talks_called(&query);
        if !names && talks.is_empty() {
            return Task::none();
        }
        self.mention = Some(Mention {
            line,
            at,
            talks,
            query,
            hits: Vec::new(),
        });
        if !names {
            return Task::none();
        }
        let read = self.read_files(false);
        self.find_files();
        read
    }
    /// Reads the files of the project unless that has just been done, or although it has:
    /// `now` says that somebody waits for new ones.
    pub(crate) fn read_files(&mut self, now: bool) -> Task<Msg> {
        let Some(dir) = self.ground() else {
            return Task::none();
        };
        let far = self.current().ssh.is_some();
        let list = &mut self.files;
        if list.dir != dir {
            list.turn_to(dir.clone())
        }
        let fresh = list.read.is_some_and(|at| at.elapsed() < AGE) && !now;
        if fresh || list.reading.as_ref() == Some(&dir) {
            return Task::none();
        }
        list.reading = Some(dir.clone());
        if far {
            let known = (list.stamp.clone(), list.files.clone());
            return self.far_list(dir, Some(known).filter(|(stamp, _)| !stamp.is_empty()));
        }
        blocking(
            move || (files::list(&dir).map(Arc::new), dir),
            |(found, dir)| Msg::Files(dir, found),
        )
    }
    pub(crate) fn files_read(&mut self, dir: PathBuf, found: Result<Arc<Files>, String>) {
        let list = &mut self.files;
        if list.reading.as_ref() == Some(&dir) {
            list.reading = None
        }
        if list.dir != dir {
            return;
        }
        list.read = Some(Instant::now());
        match found {
            Ok(files) => (list.files, list.error) = (files, String::new()),
            Err(e) => list.error = e,
        }
        self.find_files();
        self.reader_listed()
    }
    /// The list of an earlier run, until the other computer has answered.
    pub(crate) fn files_kept(&mut self, dir: PathBuf, found: Option<(String, Arc<Files>)>) {
        let list = &mut self.files;
        let Some((stamp, files)) = found.filter(|_| list.dir == dir && list.read.is_none()) else {
            return;
        };
        let old = Instant::now().checked_sub(AGE);
        (list.files, list.stamp) = (files, stamp);
        list.read = old.or_else(|| Some(Instant::now()));
        self.find_files();
        self.reader_listed()
    }
    /// The files on another computer were read, or not.
    pub(crate) fn files_listed(
        &mut self,
        dir: PathBuf,
        found: Result<(String, Arc<Files>), String>,
    ) {
        if let Ok((stamp, _)) = &found
            && self.files.dir == dir
        {
            self.files.stamp.clone_from(stamp)
        }
        self.files_read(dir, found.map(|(_, files)| files))
    }
    /// The files of the project in view, once they were read.
    pub(crate) fn project_files(&self) -> Option<&Files> {
        let list = &self.files;
        let known = list.read.is_some() && (list.error.is_empty() || !list.files.paths.is_empty());
        let here = self.ground().is_some_and(|dir| dir == list.dir);
        (known && here).then_some(&*list.files)
    }
    /// Why there are none.
    pub(crate) fn files_trouble(&self) -> &str {
        match self.files.reading {
            Some(_) => "",
            None => &self.files.error,
        }
    }
    fn find_files(&mut self) {
        if let Some(m) = &mut self.mention {
            let most = match (m.talks.is_empty(), m.query.is_empty()) {
                (true, _) => MOST,
                (_, true) => FIRST,
                _ => BESIDE,
            };
            let found = files::search(&self.files.files, &m.query, most);
            m.hits = found.into_iter().map(|hit| hit.path.to_owned()).collect()
        }
    }
    /// The rows under a typed "@".
    pub(super) fn mentions(&self) -> Option<Vec<Choice>> {
        let m = self.mention.as_ref()?;
        let row = |path: &String| {
            let (name, over) = split(path);
            let sign = if folder(path) { "folder" } else { "file" };
            Choice::new(name, Msg::Mention(path.clone()))
                .note(over)
                .sign(Sign::Icon(sign))
        };
        let mut rows: Vec<_> = m.hits.iter().map(row).collect();
        let list = &self.files;
        let trouble = match (list.reading.is_some(), list.error.is_empty()) {
            (true, _) if list.read.is_none() => "Proje dosyaları okunuyor…",
            (false, false) => &list.error,
            _ => "",
        };
        if rows.is_empty() && !trouble.is_empty() {
            let row = Choice::new(trouble, Msg::Escape).off(true);
            rows.push(row.sign(Sign::Icon("folder")))
        }
        let talks = m.talks.iter().map(|item| self.talk_row(item));
        rows.extend(under("Sohbetler", talks.collect()));
        // Nothing has this name: it is only text.
        (!rows.is_empty()).then_some(rows)
    }
    /// Enter is meant for the list under "@" although the row takes nothing: the files are
    /// still being read, or something else in it can be chosen.
    pub(crate) fn mention_holds(&self) -> bool {
        let reading = self.files.reading.is_some() && self.files.read.is_none();
        let rows = self.mentions().unwrap_or_default();
        rows.iter().any(|row| row.off) && (reading || rows.iter().any(|row| !row.off))
    }
    /// A project too large to list all of it.
    pub(super) fn some_files_missing(&self) -> bool {
        self.mention.is_some() && self.files.files.truncated
    }
    /// Takes back what was typed: a chat does not stand in the text.
    pub(crate) fn leave_mention(&mut self) {
        self.cursor = None;
        if let Some(m) = self.mention.take() {
            replace(&mut self.tab().draft, m.line, m.at, String::new())
        }
    }
    /// Writes the chosen file in place of what was typed.
    pub(crate) fn mention_file(&mut self, path: &str) -> Task<Msg> {
        self.cursor = None;
        if let Some(m) = self.mention.take() {
            let text = format!("{} ", files::mention(path));
            let draft = &mut self.tab().draft;
            // A blank that stands there already is enough.
            let line = draft.line(m.line).map(|l| l.text.into_owned());
            let next = line.and_then(|l| l.get(m.at.end..)?.chars().next());
            let blank = next.filter(|c| c.is_whitespace()).map_or(0, char::len_utf8);
            replace(draft, m.line, m.at.start..m.at.end + blank, text)
        }
        focus()
    }
    /// What the "+" of the message box adds. The first row stands also where nothing
    /// can be added: the box says why.
    pub(super) fn additions(&self) -> Vec<Choice> {
        let any = Choice::new("Fotoğraf veya dosya ekle…", Msg::Attach(false))
            .about("Yapıştırabilir ya da pencereye bırakabilirsin.")
            .sign(Sign::Icon("image"));
        let snip = self.no_pictures().is_none().then(|| {
            Choice::new(pictures::snip::TITLE, Msg::Do(Do::Snip))
                .hint(spelled(Do::Snip.combo()))
                .sign(Sign::Icon("camera"))
        });
        let own = self.names_files().then(|| {
            Choice::new("Projeden dosya seç…", Msg::Attach(true))
                .hint("@")
                .sign(Sign::Icon("file"))
        });
        let talk = self.no_talk().is_none().then(|| {
            let open = Move::Open(Level::Talks, String::new());
            Choice::new(talk::TITLE, open.into())
                .hint("@")
                .sign(Sign::Icon("chat"))
        });
        let inspect = (!self.current().draft.is_empty() || self.current().laden()).then(|| {
            Choice::new(
                crate::suite::DialogKind::Xray.title(),
                crate::suite::Act::Open(crate::suite::DialogKind::Xray).into(),
            )
            .hint("/xray")
            .sign(Sign::Icon("eye"))
        });
        std::iter::once(any)
            .chain(snip.filter(|_| cfg!(windows)))
            .chain(own)
            .chain(talk)
            .chain([Choice::new(
                crate::suite::DialogKind::Context.title(),
                crate::suite::Act::Open(crate::suite::DialogKind::Context).into(),
            )
            .hint("/context")
            .sign(Sign::Icon("list"))])
            .chain(inspect)
            .collect()
    }
    /// The assistant of this chat reads the files of this computer.
    pub(crate) fn reads_files(&self) -> bool {
        let t = self.current();
        t.ssh.is_none() && !t.chat.cwd.as_os_str().is_empty() && !t.chat.connection.api()
    }
    pub(crate) fn attach(&mut self, own: bool) -> Task<Msg> {
        self.menu = None;
        if own {
            let blank = self.before_pointer();
            let typed = Edit::Paste(Arc::new(format!("{blank}@")));
            return Task::batch([focus(), self.update(Msg::Edit(Action::Edit(typed)))]);
        }
        let t = self.current();
        if let Some(why) = self.no_pictures().filter(|_| !self.reads_files()) {
            self.tab().error = why;
            return focus();
        }
        // A folder of another computer is none of this one.
        let dir = t.ssh.is_none().then(|| t.chat.cwd.clone());
        let tab = t.id;
        Task::perform(pictures::pick(dir), move |paths| {
            pictures::Act::Picked(tab, paths).into()
        })
    }
    /// The blank that a word at the pointer needs in front of it.
    fn before_pointer(&self) -> &'static str {
        let draft = &self.current().draft;
        let place = draft.cursor().position;
        let line = draft.line(place.line).map(|l| l.text.into_owned());
        let before = line.and_then(|l| l.get(..place.column)?.chars().next_back());
        if before.is_none_or(char::is_whitespace) {
            ""
        } else {
            " "
        }
    }
    /// Files that were dropped on the window go with the message: pictures as
    /// they are, others by their name.
    pub(crate) fn drop_files(&mut self, paths: &[PathBuf]) -> Task<Msg> {
        self.held = false;
        let behind = self.settings_open() || self.sheet();
        if behind || self.page != Page::Chat || paths.is_empty() {
            return focus();
        }
        self.tab().opening.cancel_send();
        self.take_files(paths)
    }
    /// The same for files that belong to the message whatever is in view.
    pub(crate) fn take_files(&mut self, paths: &[PathBuf]) -> Task<Msg> {
        if self.current().ssh.is_some() {
            return self.read_for_box(paths.to_vec());
        }
        // An agent that takes no pictures can still read the file.
        let blind = self.no_pictures().is_some() && self.reads_files();
        let shown = |p: &&PathBuf| pictures::named(p) && !blind;
        let (shots, paths): (Vec<_>, Vec<_>) = paths.iter().partition(shown);
        let added = self.read_for_box(shots.into_iter().cloned().collect());
        if paths.is_empty() {
            return Task::batch([focus(), added]);
        }
        if let Some(why) = self.no_files() {
            self.tab().error = why;
            self.tab().opening.cancel_send();
            return added;
        }
        self.name_files(paths);
        Task::batch([focus(), added])
    }
    /// Why a file that is no picture cannot go with a message of this computer.
    pub(crate) fn no_files(&self) -> Option<String> {
        if self.reads_files() {
            return None;
        }
        let api = self.current().chat.connection.api();
        let why = self.no_pictures().filter(|_| api);
        Some(why.unwrap_or_else(|| "Dosya eklemek için önce proje klasörünü seç.".into()))
    }
    /// Writes the names of these files into the message.
    pub(crate) fn name_files<'a>(&mut self, paths: impl IntoIterator<Item = &'a PathBuf>) {
        for path in paths {
            self.write_mention(&named(path, &self.current().chat.cwd))
        }
    }
    /// The same project-relative, quoted mention in a queued message.
    pub(crate) fn file_mention(path: &Path, project: &Path) -> String {
        files::mention(&named(path, project))
    }
    /// Writes the name of a file at the pointer.
    pub(crate) fn write_mention(&mut self, name: &str) {
        let text = format!("{}{} ", self.before_pointer(), files::mention(name));
        let paste = Action::Edit(Edit::Paste(Arc::new(text)));
        self.tab().draft.perform(paste)
    }
}
/// The name of a file in a message: inside the project from its folder on.
fn named(path: &Path, project: &Path) -> String {
    let inside = path.strip_prefix(project).ok();
    let inside = inside.filter(|p| !p.as_os_str().is_empty());
    let mut name = inside.unwrap_or(path).to_string_lossy().into_owned();
    if cfg!(windows) && inside.is_some() {
        name = name.replace('\\', "/")
    }
    if path.is_dir() {
        let back = cfg!(windows) && inside.is_none();
        name.push(if back { '\\' } else { '/' })
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Menu;

    const ANY: &str = "Fotoğraf veya dosya ekle…";

    #[test]
    fn a_mention_begins_where_a_word_does() {
        let at = |line: &str| typed(line, line.len()).map(|(at, query)| (at.start, query));
        assert_eq!(at("@"), Some((0, String::new())));
        assert_eq!(at("şunu düzelt @src/a"), Some((14, "src/a".into())));
        assert_eq!(at("(@a.rs"), Some((1, "a.rs".into())));
        assert_eq!(at("ali@ornek.com"), None);
        assert_eq!(at("@src/a.rs dosyası"), None);
        assert_eq!(
            at("@\"Proje Notları/iş"),
            Some((0, "Proje Notları/iş".into()))
        );
        assert_eq!(at("@\"a b\" ve"), None);
        // Only what stands before the pointer counts.
        assert_eq!(typed("@src/a.rs", 4), Some((0..4, "src".into())));
        assert_eq!(typed("ğ@", 1), None, "inside a letter");
    }

    fn app(paths: &[&str]) -> App {
        let (mut a, _) = App::new();
        a.tab().chat.cwd = "/proje".into();
        a.files = Listing::of("/proje".into(), paths);
        a
    }
    fn write(a: &mut App, text: &str) {
        let paste = Edit::Paste(Arc::new(text.into()));
        let _ = a.update(Msg::Edit(Action::Edit(paste)));
    }
    fn rows(a: &App) -> Vec<String> {
        let rows = a.picker().unwrap_or_default();
        rows.iter().map(|r| r.title.clone()).collect()
    }

    #[test]
    fn the_chosen_file_stands_in_place_of_what_was_typed() {
        let mut a = app(&["src/", "src/ana.rs", "src/yardım notu.md"]);
        write(&mut a, "Şunu düzelt: @an");
        assert_eq!(rows(&a)[0], "ana.rs");
        let _ = a.update(Msg::Send);
        assert_eq!(a.current().draft.text(), "Şunu düzelt: @src/ana.rs ");
        assert!(a.picker().is_none(), "the list closes");
        write(&mut a, "ve @yard");
        let _ = a.update(Msg::Send);
        let text = "Şunu düzelt: @src/ana.rs ve @\"src/yardım notu.md\" ";
        assert_eq!(a.current().draft.text(), text);
        assert!(!a.current().busy, "nothing was sent");
    }

    #[test]
    fn a_name_in_the_middle_of_a_text_keeps_the_rest() {
        let mut a = app(&["ana.rs"]);
        write(&mut a, "önce  sonra");
        a.tab().draft.move_to(Cursor {
            position: Position { line: 0, column: 6 },
            selection: None,
        });
        write(&mut a, "@an");
        let _ = a.update(Msg::MenuEnter);
        let _ = a.update(Msg::Send);
        assert_eq!(a.current().draft.text(), "önce @ana.rs sonra");
    }

    #[test]
    fn a_name_nothing_has_is_only_text() {
        let mut a = app(&["ana.rs"]);
        write(&mut a, "@herkese");
        assert!(a.picker().is_none());
        let mut a = app(&["ana.rs"]);
        write(&mut a, "@");
        assert_eq!(rows(&a), ["ana.rs"]);
        let _ = a.update(Msg::Escape);
        assert!(a.picker().is_none(), "Escape closes the list");
        assert_eq!(a.current().draft.text(), "@");
        write(&mut a, "a");
        assert_eq!(rows(&a), ["ana.rs"], "and typing opens it again");
    }

    #[test]
    fn moving_the_pointer_does_not_open_the_list() {
        use iced::widget::text_editor::Motion;
        let mut a = app(&["ana.rs"]);
        write(&mut a, "@ana.rs sonra");
        assert!(a.picker().is_none());
        for _ in 0..8 {
            let _ = a.update(Msg::Edit(Action::Move(Motion::Left)));
        }
        assert!(a.picker().is_none());
        let _ = a.update(Msg::Edit(Action::Edit(Edit::Backspace)));
        assert_eq!(rows(&a), ["ana.rs"]);
        let _ = a.update(Msg::Edit(Action::Move(Motion::Home)));
        assert!(a.picker().is_none(), "out of the name");
    }

    #[test]
    fn a_folder_is_read_once_at_a_time() {
        let mut a = app(&[]);
        a.files = Listing::default();
        write(&mut a, "@");
        assert_eq!(a.files.reading.as_deref(), Some(Path::new("/proje")));
        assert_eq!(rows(&a), ["Proje dosyaları okunuyor…"]);
        assert!(a.chosen().is_none(), "a note cannot be chosen");
        let found = Files {
            paths: vec!["b.rs".into()],
            truncated: true,
        };
        // An answer for a folder that was left says nothing.
        a.files_read("/eski".into(), Ok(Arc::new(found.clone())));
        assert_eq!(rows(&a), ["Proje dosyaları okunuyor…"]);
        a.files_read("/proje".into(), Ok(Arc::new(found)));
        assert_eq!(rows(&a), ["b.rs"]);
        assert!(a.files.reading.is_none() && a.some_files_missing());
    }

    #[test]
    fn a_dropped_file_is_named_from_the_project() {
        let mut a = app(&[]);
        write(&mut a, "Bak:");
        let paths = ["/proje/src/ana.rs", "/tmp/iş planı.md"];
        let _ = a.update(Msg::Dropped(paths.map(PathBuf::from).to_vec()));
        let text = "Bak: @src/ana.rs @\"/tmp/iş planı.md\" ";
        assert_eq!(a.current().draft.text(), text);
        a.page = Page::Settings;
        let _ = a.update(Msg::Dropped(vec!["/proje/b.rs".into()]));
        assert_eq!(a.current().draft.text(), text);
    }

    #[test]
    fn files_need_a_project_on_this_computer() {
        let mut a = app(&["ana.rs"]);
        let _ = a.update(Msg::Menu(Menu::Add));
        assert_eq!(
            rows(&a),
            [
                ANY,
                #[cfg(windows)]
                pictures::snip::TITLE,
                "Projeden dosya seç…",
                talk::TITLE,
                "Bağlam boyutu ve alıntılar"
            ]
        );
        a.tab().chat.cwd = PathBuf::new();
        // A picture is read here, wherever it lies.
        assert_eq!(
            rows(&a),
            [
                ANY,
                #[cfg(windows)]
                pictures::snip::TITLE,
                talk::TITLE,
                "Bağlam boyutu ve alıntılar"
            ]
        );
        let _ = a.update(Msg::Dropped(vec!["/proje/b.rs".into()]));
        assert!(a.current().draft.is_empty() && !a.current().error.is_empty());
    }

    #[test]
    fn plus_leads_to_files_and_the_other_button_to_commands() {
        let mut a = app(&["ana.rs"]);
        let mut w = crate::testing::Window::new();
        // Both are reached with the keyboard.
        let stops = w.stops(&a);
        for menu in [Menu::Add, Menu::Commands] {
            let opens = |m: &Msg| matches!(m, Msg::Menu(to) if *to == menu);
            assert_eq!(stops.iter().filter(|m| opens(m)).count(), 1, "{menu:?}");
        }
        write(&mut a, "Bak:");
        let _ = a.update(Msg::Menu(Menu::Commands));
        assert!(rows(&a).iter().all(|title| title.starts_with('/')));
        let _ = a.update(Msg::Menu(Menu::Add));
        assert_eq!(rows(&a)[0], ANY);
        let _ = a.update(Msg::Navigate(true));
        #[cfg(windows)]
        {
            assert!(matches!(a.chosen(), Some(Msg::Do(Do::Snip))));
            let _ = a.update(Msg::Navigate(true));
        }
        assert!(matches!(a.chosen(), Some(Msg::Attach(true))));
        let _ = a.update(Msg::Send);
        assert_eq!(a.current().draft.text(), "Bak: @");
        assert_eq!(rows(&a), ["ana.rs"]);
    }

    #[test]
    fn a_chat_that_can_take_no_file_says_why() {
        let mut a = app(&[]);
        a.tab().chat.connection = huddlemux_core::connection::Connection::Anthropic;
        let ways = [
            Msg::Attach(false),
            Msg::Dropped(vec!["/proje/b.rs".into()]),
            Msg::Dropped(vec!["/proje/b.png".into()]),
        ];
        for way in ways {
            a.tab().error.clear();
            let _ = a.update(way);
            let t = a.current();
            assert!(t.error.contains("yalnızca yazı taşır"), "{}", t.error);
            assert!(t.draft.is_empty() && t.pictures.is_empty());
        }
    }
}
