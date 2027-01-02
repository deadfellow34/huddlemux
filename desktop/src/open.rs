//! The project and its files in an editor of the user, on this computer or
//! through a link to the one a chat runs on.
use crate::lang::text;
use crate::{
    app::{App, Msg, Popup, blocking},
    fit,
    layer::focusable,
    layout::ROW,
    navigation::{entry, tool},
    paths, platform,
    shortcuts::{Do, spelled},
    sidebar::act::Act,
    ssh::fetch::Target,
    theme::{Ink, control, surface, weight},
    toast::Toast,
    view::{El, glyph, icon, line, small},
};
use huddlemux_core::{
    archive::{deeds::log_of, named},
    chat::Chat,
    editors::{self, Editor},
    files,
    remote::bridge::fetch::FEATURE as FETCH,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, button, container, row, space, tooltip},
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// An update can move an editor, so a list this old is looked up again.
const AGE: Duration = Duration::from_secs(60);
const BUTTON_H: f32 = 28.;
pub const MENU_W: f32 = 250.;

/// The editors on this computer.
#[derive(Default)]
pub struct Editors {
    pub(crate) list: Vec<Editor>,
    read: Option<Instant>,
    reading: bool,
}
#[cfg(any(test, feature = "visual-test"))]
impl Editors {
    /// As if these had just been found.
    pub fn of(ids: &[&str]) -> Self {
        Self {
            list: ids.iter().filter_map(|id| Editor::sample(id)).collect(),
            read: Some(Instant::now()),
            reading: false,
        }
    }
}
#[derive(Clone, Debug)]
pub enum Open {
    /// Shows which editors there are.
    Menu,
    Found(Vec<Editor>),
    /// Looks for them once more.
    Look,
    /// The project, in the editor that is in use.
    Project,
    /// The same in this one, which is in use from now on.
    With(&'static str),
    /// A file of the project, maybe at a line.
    File(String, Option<u32>),
    /// What an answer links to: a file of the project, or something else.
    Link(String),
    /// More than one file has this name. The user picks one.
    Many(Many),
    /// A report clicked in a chat, or its completed local download.
    Reveal(PathBuf),
    /// A file on this computer that Ortak has found itself.
    Own(PathBuf),
    /// What became of a file outside of the project.
    There(String, Result<There, String>),
    /// The copy of a file from another computer, and what became of it.
    Copy(PathBuf, Option<u32>),
    Copied(PathBuf, Result<There, String>),
}
/// A name that more than one file of the project has, as the chat `tab` has it.
#[derive(Clone, Debug)]
pub struct Many {
    pub(crate) tab: u64,
    pub(crate) name: String,
    pub(crate) line: Option<u32>,
    /// What is said where the files cannot be offered.
    pub(crate) why: String,
}
/// Where a file is that an answer names with its whole path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum There {
    /// On this computer, and it is open now.
    Here,
    /// It is a PDF, which Ortak shows by itself.
    Pdf,
    /// It is there, but only its folder was opened.
    Shown,
    Missing,
}
impl From<Open> for Msg {
    fn from(what: Open) -> Self {
        Msg::Editor(what)
    }
}

/// The button beside the name of a file.
pub fn file_button<'a>(path: &str, line: Option<u32>, c: Ink) -> El<'a> {
    let msg = Open::File(path.to_owned(), line).into();
    tool("external", "Düzenleyicide aç", msg, c)
}
/// The line that "L12", "L12-L20" and "L12C5" behind a "#" mean.
fn marked_line(mark: &str) -> Option<u32> {
    let place = |text: &str| {
        let (line, column) = text.split_once(['C', 'c']).unwrap_or((text, "0"));
        let number = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
        (number(line) && number(column) && !column.is_empty()).then(|| line.parse().ok())?
    };
    let (from, to) = mark.strip_prefix(['L', 'l'])?.split_once('-').unzip();
    let from = from.unwrap_or(&mark[1..]);
    if let Some(to) = to {
        let _: u32 = place(to.strip_prefix(['L', 'l']).unwrap_or(to))?;
    }
    place(from)
}
/// "a.rs:12", "a.rs:12:5", "a.rs:12-20" and "a.rs#L12" name a line.
pub(crate) fn split_line(text: &str) -> (&str, Option<u32>) {
    // The name of a folder or a file can have the sign in it as well: "C#", "notes#1.md".
    if let Some((path, mark)) = text.rsplit_once('#') {
        if let Some(line) = marked_line(mark) {
            return (path, Some(line));
        }
        // A heading of a page, or a bare number: only behind what is a file already.
        let file = Path::new(path);
        let file = path.is_empty() || [KNOWN, NOTES, SHOWN].iter().any(|all| ends(file, all));
        if file && !mark.is_empty() && !mark.contains(['/', '\\', '.']) {
            return (path, mark.parse().ok());
        }
    }
    let (mut path, mut line) = (text, None);
    for _ in 0..2 {
        let Some((before, tail)) = path.rsplit_once(':') else {
            break;
        };
        let number = tail.split('-').next().and_then(|n| n.parse().ok());
        if number.is_none() || tail.contains(|c: char| !c.is_ascii_digit() && c != '-') {
            break;
        }
        (path, line) = (before, number)
    }
    (path, line)
}
/// "%20" and its like. None when that makes no text.
fn decoded(link: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(link.len());
    let mut rest = link.as_bytes();
    while let [first, tail @ ..] = rest {
        let code = tail.get(..2).and_then(|two| std::str::from_utf8(two).ok());
        let code = code.filter(|two| two.bytes().all(|b| b.is_ascii_hexdigit()));
        match (first, code.and_then(|two| u8::from_str_radix(two, 16).ok())) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                rest = &tail[2..]
            }
            _ => {
                bytes.push(*first);
                rest = tail
            }
        }
    }
    String::from_utf8(bytes).ok()
}
/// The file of the project in `root` that a link in an answer means. Answers
/// are not ours, so nothing outside of the project is touched, not even to see
/// whether it is there: on Windows that alone can sign in to a stranger's
/// server.
pub fn file_of(link: &str, root: &str) -> Option<(String, Option<u32>)> {
    let link = decoded(link.strip_prefix("file://").unwrap_or(link))?;
    if link.contains(char::is_control) {
        return None;
    }
    let (path, line) = split_line(&link);
    let windows = root.contains('\\') || root.as_bytes().get(1) == Some(&b':');
    let slashes = |path: &str| match windows {
        true => path.replace('\\', "/"),
        false => path.to_owned(),
    };
    let (path, root) = (slashes(path), slashes(root));
    let root = root.trim_end_matches('/');
    // "file:///C:/iş" leaves "/C:/iş".
    let drive = path
        .strip_prefix('/')
        .filter(|p| p.as_bytes().get(1) == Some(&b':'));
    let path = drive.filter(|_| windows).unwrap_or(&path);
    let starts = path.get(..root.len()).is_some_and(|start| {
        !root.is_empty() && (start == root || windows && start.eq_ignore_ascii_case(root))
    });
    let own = match path.get(root.len()..) {
        Some(rest) if starts && rest.starts_with('/') => rest.trim_start_matches('/'),
        _ => path,
    };
    let own = own.strip_prefix("./").unwrap_or(own);
    let strange = own.starts_with(['/', '\\', '~']) || own.contains(':');
    let leaves = own.split('/').any(|part| part == "..");
    (!own.is_empty() && !strange && !leaves).then(|| (own.to_owned(), line))
}
/// A whole path on some computer, which a link in an answer means. Never one
/// on a share of the network, not even in disguise.
fn elsewhere(link: &str) -> Option<(String, Option<u32>)> {
    let link = decoded(link.strip_prefix("file://").unwrap_or(link))?;
    if link.contains(char::is_control) {
        return None;
    }
    let (path, line) = split_line(&link);
    // "file:///C:/iş" leaves "/C:/iş".
    let path = match path.strip_prefix('/') {
        Some(rest) if paths::drive(rest) => rest,
        _ => path,
    };
    let rest = if paths::drive(path) {
        &path[2..]
    } else {
        path.strip_prefix('~').unwrap_or(path)
    };
    let plain = rest.starts_with(['/', '\\']) && !paths::share(rest) && !rest.contains(':');
    let known = paths::drive(path) || path.starts_with(['/', '~']);
    (plain && known).then(|| (path.to_owned(), line))
}
/// These open in the program that Windows has for them, as with two clicks in
/// the Explorer. None of them can run anything.
const SHOWN: &[&str] = &[
    "avi", "avif", "bmp", "docx", "gif", "heic", "ico", "jpeg", "jpg", "mkv", "mov", "mp3", "mp4",
    "odt", "pdf", "png", "pptx", "tif", "tiff", "wav", "webm", "webp", "xlsx",
];
/// No text, and some of them would run: the Explorer shows where they are.
const SHUT: &[&str] = &[
    "7z", "com", "db", "dll", "doc", "exe", "gz", "jar", "lnk", "msi", "ppt", "rar", "scr",
    "sqlite", "tar", "url", "xls", "zip",
];
fn ends(path: &Path, with: &[&str]) -> bool {
    let ending = path.extension().and_then(|e| e.to_str());
    ending.is_some_and(|e| with.contains(&&*e.to_ascii_lowercase()))
}
fn html(path: &str) -> bool {
    ends(Path::new(path), &["html", "htm"])
}
/// "~" stands for the folder of the user.
fn whole(path: &str) -> Result<PathBuf, String> {
    Ok(match path.strip_prefix('~') {
        Some(rest) => {
            let home = platform::home().ok_or("Kullanıcı klasörün bulunamadı.")?;
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        None => PathBuf::from(path),
    })
}
/// Ortak can show the pages of it.
fn shows(path: &Path) -> bool {
    crate::pdf::ABLE && ends(path, &["pdf"])
}
/// Runs on a worker: opens the file if this computer has it.
fn visit(
    editor: Option<&Editor>,
    project: &Path,
    path: &str,
    line: Option<u32>,
) -> Result<There, String> {
    let path = whole(path)?;
    // A path of another system is none here, and Windows would look for "/a"
    // on the drive that Ortak runs on.
    if !path.is_absolute() || !path.exists() {
        return Ok(There::Missing);
    }
    let path: PathBuf = path.components().collect();
    if path.is_dir() {
        platform::reveal(path)?
    } else if shows(&path) {
        return Ok(There::Pdf);
    } else if ends(&path, SHOWN) {
        platform::open_file(&path)?
    } else if let Some(editor) = editor.filter(|_| !ends(&path, SHUT)) {
        editors::open_alone(editor, project, &path, line)?
    } else if ends(&path, KNOWN) || ends(&path, NOTES) {
        platform::read_text(&path)?
    } else {
        // The system would run some files instead of showing them.
        platform::point_at(&path)?;
        return Ok(There::Shown);
    }
    Ok(There::Here)
}
/// What happens to a copy from another computer. Only what is surely a text goes to an
/// editor: some of them take other files for a project and start what it names.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    Shown,
    Edited,
    Read,
    Kept,
}
fn fate(path: &Path) -> Fate {
    const PROJECTS: [&str; 6] = [
        "build.gradle",
        "cargo.toml",
        "cmakelists.txt",
        "package.json",
        "pom.xml",
        "settings.gradle",
    ];
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    if ends(path, SHOWN) {
        Fate::Shown
    } else if PROJECTS.contains(&&*name) {
        Fate::Read
    } else if ends(path, KNOWN) || ends(path, NOTES) || !name.contains('.') {
        Fate::Edited
    } else {
        Fate::Kept
    }
}
/// Runs on a worker: opens such a copy.
fn show(editor: Option<&Editor>, path: &Path, line: Option<u32>) -> Result<There, String> {
    match (fate(path), editor) {
        _ if shows(path) => return Ok(There::Pdf),
        (Fate::Shown, _) => platform::open_file(path)?,
        (Fate::Edited, Some(editor)) => editors::open_alone(editor, Path::new(""), path, line)?,
        (Fate::Edited | Fate::Read, _) => platform::read_text(path)?,
        (Fate::Kept, _) => {
            platform::point_at(path)?;
            return Ok(There::Shown);
        }
    }
    Ok(There::Here)
}
/// Endings of names that are files also without a folder in front.
const KNOWN: &[&str] = &[
    "bat", "c", "cc", "cfg", "conf", "cpp", "cs", "css", "csv", "dart", "ex", "exs", "go",
    "gradle", "h", "hpp", "htm", "html", "ini", "java", "js", "json", "jsx", "kt", "less", "lock",
    "lua", "m", "md", "mjs", "php", "proto", "ps1", "py", "rb", "rs", "sass", "scss", "sh", "sql",
    "svelte", "svg", "swift", "toml", "ts", "tsx", "txt", "vue", "xml", "yaml", "yml", "zig",
];
/// These are texts too, but no names that stand in a sentence by themselves.
const NOTES: &[&str] = &["env", "jsonl", "log", "markdown", "rtf", "tsv"];
/// Whether code in a sentence is the name of a file, such as `src/a.rs:12`.
pub fn names_file(code: &str) -> bool {
    let fits = |c: char| c.is_alphanumeric() || "/\\._-+@()[]#:".contains(c);
    if code.len() > 260 || !code.chars().all(fits) || code.contains("://") {
        return false;
    }
    let (path, line) = split_line(code);
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let Some((stem, end)) = name.rsplit_once('.') else {
        return false;
    };
    let ending = (1..=10).contains(&end.len())
        && end.chars().all(char::is_alphanumeric)
        && end.contains(char::is_alphabetic);
    let folder = path.len() > name.len() && !path.starts_with("//");
    // `a.b.c` is more likely a field than a file of C.
    let field = end.len() == 1 && stem.contains('.');
    let known =
        !stem.is_empty() && !field && (line.is_some() || KNOWN.contains(&end) || html(name));
    ending && !path.contains(':') && (folder || known)
}
/// Answers often leave out the first folders. The file they mean, if there is
/// only one with such an end.
fn find(root: &Path, name: &str) -> Result<PathBuf, String> {
    let whole = root.join(name);
    if whole.exists() {
        return Ok(whole);
    }
    let found = files::list(root)?;
    let end = format!("/{name}");
    let mut same = found.paths.iter().filter(|path| path.ends_with(&end));
    match (same.next(), same.next()) {
        (Some(only), None) => Ok(root.join(only)),
        (Some(first), Some(second)) => Err(format!(
            "{name} adında birden çok dosya var: {first}, {second}."
        )),
        _ => Err(format!("{name} projede bulunamadı.")),
    }
}
/// Resolve a local report without opening its HTML in a browser or text editor.
fn report_path(project: Option<&Chat>, name: &str) -> Result<PathBuf, String> {
    match project {
        Some(chat) => find(&chat.cwd, name).or_else(|why| {
            log_of(chat)
                .and_then(|log| named::find(&log, name))
                .ok_or(why)
        }),
        None => whole(name),
    }
}
/// Runs on a worker. A folder is shown, a file is opened in the editor.
fn start(
    editor: Option<&Editor>,
    chat: &Chat,
    file: Option<(&str, Option<u32>)>,
) -> Result<Option<PathBuf>, String> {
    let root = &*chat.cwd;
    let place = match file {
        None => None,
        Some((name, line)) => match find(root, name) {
            Ok(path) => Some((path, line)),
            // The chat may have said before where it is, also outside of the project.
            Err(why) => {
                let named = log_of(chat).and_then(|log| named::find(&log, name));
                let path = named.ok_or(why)?;
                let there = visit(editor, root, &path.to_string_lossy(), line)?;
                return Ok((there == There::Pdf).then_some(path));
            }
        },
    };
    match (editor, place) {
        (_, Some((path, _))) if path.is_dir() => platform::reveal(path),
        (_, Some((path, _))) if shows(&path) => return Ok(Some(path)),
        (Some(editor), place) => {
            let file = place.as_ref().map(|(path, line)| (path.as_path(), *line));
            editors::open(editor, root, file)
        }
        (None, Some((path, line))) => visit(None, root, &path.to_string_lossy(), line).map(|_| ()),
        (None, None) => platform::reveal(root.to_owned()),
    }
    .map(|()| None)
}

impl App {
    /// The editors that can open the project of this chat.
    pub(crate) fn editors(&self) -> impl Iterator<Item = &Editor> {
        let far = self.current().ssh.is_some();
        let list = self.editors.list.iter();
        list.filter(move |editor| !far || self.far_link(editor, None).is_some())
    }
    /// The one in use: the chosen one, else the first.
    pub(crate) fn editor(&self) -> Option<&Editor> {
        let chosen = self.editors().find(|e| e.id == self.prefs.editor);
        chosen.or_else(|| self.editors().next())
    }
    /// The link that opens the project on the computer it is on.
    fn far_link(&self, editor: &Editor, file: Option<(&str, Option<u32>)>) -> Option<String> {
        let link = self.ssh_link()?;
        let p = &link.profile;
        let host = format!("{}@{}", p.user, p.host);
        editors::remote_link(editor, &host, Some(&p.port), &link.dir, file)
    }
    /// Looks up the editors unless that has just been done.
    pub(crate) fn find_editors(&mut self) -> Task<Msg> {
        let state = &mut self.editors;
        if state.reading || state.read.is_some_and(|at| at.elapsed() < AGE) {
            return Task::none();
        }
        state.reading = true;
        blocking(editors::installed, |list| Open::Found(list).into())
    }
    pub(crate) fn open(&mut self, what: Open) -> Task<Msg> {
        match what {
            Open::Menu => {
                let open = self.popup == Some(Popup::Editors);
                self.popup = (!open).then_some(Popup::Editors);
                self.find_editors()
            }
            Open::Look => {
                self.editors.read = None;
                self.find_editors()
            }
            Open::Found(list) => {
                self.editors = Editors {
                    list,
                    read: Some(Instant::now()),
                    reading: false,
                };
                self.filter();
                Task::none()
            }
            Open::Project => self.launch(None),
            Open::With(id) => {
                self.close_popup();
                self.prefs.editor = id.into();
                Task::batch([self.save(), self.launch(None)])
            }
            // An assistant named it. Only looking whether it is there can sign
            // in to a stranger's server on Windows.
            Open::File(path, _) if paths::share(&path) => {
                self.toast(Toast::error("Ağ paylaşımındaki dosya buradan açılmıyor."))
            }
            Open::File(path, line) => self.launch(Some((path, line))),
            Open::Link(link) => {
                let dir = match self.ssh_link() {
                    Some(l) => l.dir.clone(),
                    None => self.current().chat.cwd.display().to_string(),
                };
                let project = file_of(&link, &dir).filter(|_| !dir.is_empty());
                let inside = project.is_some();
                let Some((path, line)) = project.or_else(|| elsewhere(&link)) else {
                    return self.update(Msg::CopyLink(link));
                };
                let remote = inside || self.far_name(&path).is_some();
                // A line number indicates source navigation. The explicit
                // editor command (Open::File) also keeps its usual behavior.
                if line.is_none() && html(&path) {
                    if remote && self.current().ssh.is_some() {
                        return if self.fetches() {
                            self.fetch(path, Target::Download)
                        } else {
                            self.toast(Toast::error(self.far_behind()))
                        };
                    }
                    let chat = inside.then(|| self.current().chat.clone());
                    let (tab, name) = (self.current().id, path.clone());
                    return blocking(
                        move || report_path(chat.as_ref(), &path),
                        move |found| match found {
                            Ok(path) => Open::Reveal(path).into(),
                            Err(why) if named::many(&why) => {
                                let (name, line) = (name.clone(), None);
                                Open::Many(Many {
                                    tab,
                                    name,
                                    line,
                                    why,
                                })
                                .into()
                            }
                            Err(why) => Msg::Say(Toast::error(why)),
                        },
                    );
                }
                if remote && self.fetches() {
                    self.fetch(path, Target::Open(line))
                } else if inside {
                    self.launch(Some((path, line)))
                } else {
                    self.visit(path, line)
                }
            }
            Open::Many(many) => {
                // Another chat may have been opened meanwhile. An older host has no list.
                let here = self.current();
                if many.tab == here.id && (here.ssh.is_none() || self.names_files()) {
                    return self.picks_file(many.name, many.line);
                }
                let copy = Msg::CopyLink(many.name);
                self.toast(Toast::error(many.why).action("Yolu kopyala", copy))
            }
            Open::Reveal(path) => {
                let name = path.display().to_string();
                blocking(
                    move || {
                        if !path.is_absolute() || !path.exists() {
                            return Ok(There::Missing);
                        }
                        platform::point_at(&path)?;
                        Ok(There::Shown)
                    },
                    move |shown| match shown {
                        Ok(There::Shown) => Msg::Seen,
                        other => Open::There(name.clone(), other).into(),
                    },
                )
            }
            Open::Own(path) => self.visit(path.display().to_string(), None),
            Open::There(path, there) => {
                let toast = match there {
                    Ok(There::Pdf) => {
                        return match whole(&path) {
                            Ok(path) => self.update(crate::pdf::Act::Open(path).into()),
                            Err(e) => self.toast(Toast::error(e)),
                        };
                    }
                    Ok(There::Here | There::Shown) => return self.here_too(&path),
                    Ok(There::Missing) => Toast::error(self.not_here(&path)),
                    Err(e) => Toast::error(e),
                };
                self.toast(toast.action("Yolu kopyala", Msg::CopyLink(path)))
            }
            Open::Copy(path, line) => {
                let (copy, editor) = (path.clone(), self.any_editor());
                blocking(
                    move || show(editor.as_ref(), &path, line),
                    move |there| Open::Copied(copy.clone(), there).into(),
                )
            }
            Open::Copied(path, there) => self.copied(&path, there),
        }
    }
    /// The editor for a file of this computer, also while the chat is on another one.
    fn any_editor(&self) -> Option<Editor> {
        let list = &self.editors.list;
        let chosen = list.iter().find(|e| e.id == self.prefs.editor);
        chosen.or(list.first()).cloned()
    }
    /// The computer of the open chat can send its files here.
    fn fetches(&self) -> bool {
        self.ssh_link().is_some_and(|link| link.knows(FETCH))
    }
    /// The copy of a file from the computer of a chat is open now, or not.
    fn copied(&mut self, path: &Path, there: Result<There, String>) -> Task<Msg> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let words = match there {
            Ok(There::Here) => {
                format!("{name} açıldı. Bu bir kopya, uzak bilgisayardaki dosya değişmez.")
            }
            Ok(There::Pdf) => return self.update(crate::pdf::Act::Open(path.to_owned()).into()),
            Ok(There::Shown) => return self.toast(Toast::new(format!("{name} getirildi."))),
            Ok(There::Missing) => return self.toast(Toast::error(format!("{name} açılamadı."))),
            Err(e) => return self.toast(Toast::error(e)),
        };
        let folder = path.parent().unwrap_or(path).to_owned();
        self.toast(Toast::new(words).action("Klasörü aç", Act::Folder(folder).into()))
    }
    /// Opens a file by its whole path, if this computer has it.
    fn visit(&self, path: String, line: Option<u32>) -> Task<Msg> {
        let project = self.current().chat.cwd.clone();
        let editor = self.any_editor();
        let name = path.clone();
        blocking(
            move || visit(editor.as_ref(), &project, &path, line),
            move |there| Open::There(name.clone(), there).into(),
        )
    }
    /// The computer that the chat runs on, if a path is written the way of it.
    fn far_name(&self, path: &str) -> Option<&str> {
        let link = self.ssh_link()?;
        let same = paths::drive(path) == paths::drive(&link.dir) || path.starts_with('~');
        same.then_some(link.profile.name.as_str())
    }
    fn not_here(&self, path: &str) -> String {
        match self.far_name(path) {
            Some(_) if !self.fetches() => self.far_behind(),
            Some(name) => format!("Bu dosya uzak bilgisayarda: {name}. Bu bilgisayarda yok."),
            None => "Bu dosya bu bilgisayarda bulunamadı. Taşınmış, silinmiş veya başka bir bilgisayarda olabilir.".into(),
        }
    }
    /// An older Ortak there keeps its files.
    fn far_behind(&self) -> String {
        let link = self.ssh_link();
        link.map_or_else(String::new, |l| l.behind("dosya gönderemiyor"))
    }
    /// The other computer can have a file of the same name.
    fn here_too(&mut self, path: &str) -> Task<Msg> {
        let Some(name) = self.far_name(path).map(str::to_owned) else {
            return Task::none();
        };
        let words = format!("Bu bilgisayardaki dosya açıldı. Sohbet {name} üzerinde çalışıyor.");
        self.toast(Toast::new(words))
    }
    fn launch(&mut self, file: Option<(String, Option<u32>)>) -> Task<Msg> {
        let editor = self.editor().cloned();
        let done = |done: Result<(), String>| match done {
            Ok(()) => Msg::Seen,
            Err(e) => Msg::Say(Toast::error(e)),
        };
        if self.current().ssh.is_some() {
            let place = file.as_ref().map(|(path, line)| (path.as_str(), *line));
            let link = editor.as_ref().and_then(|e| self.far_link(e, place));
            if let Some(link) = link {
                return blocking(move || platform::open_target(link.into()), done);
            }
            let words = match (file, editor) {
                (Some((path, line)), _) if self.fetches() => {
                    return self.fetch(path, Target::Open(line));
                }
                (Some(_), _) => self.far_behind(),
                (None, Some(e)) => format!("{} uzak projeyi bağlantıyla açamıyor.", e.name),
                (None, None) => "Uzak projeyi açabilen bir düzenleyici bulunamadı.".into(),
            };
            return self.toast(Toast::error(words));
        }
        let chat = self.current().chat.clone();
        if chat.cwd.as_os_str().is_empty() {
            return self.toast(Toast::error("Önce proje klasörünü seç."));
        }
        let (tab, named) = (self.current().id, file.clone());
        blocking(
            move || {
                let file = file.as_ref().map(|(path, line)| (path.as_str(), *line));
                start(editor.as_ref(), &chat, file)
            },
            move |started| match started {
                Ok(Some(pdf)) => crate::pdf::Act::Open(pdf).into(),
                Err(why) if named::many(&why) => match named.clone() {
                    Some((name, line)) => Open::Many(Many {
                        tab,
                        name,
                        line,
                        why,
                    })
                    .into(),
                    None => done(Err(why)),
                },
                started => done(started.map(|_| ())),
            },
        )
    }

    /// The editor in use, and the others behind the arrow beside it.
    pub(crate) fn open_button(&self, words: bool, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        if t.ssh.is_none() && t.chat.cwd.as_os_str().is_empty() {
            return None;
        }
        let editor = self.editor()?;
        let face = |content: El<'static>, msg: Msg, hint: String| {
            let b = button(container(content).center_y(Fill))
                .padding([0, 8])
                .height(BUTTON_H - 2.)
                .style(|t, s| control(t, s, false))
                .on_press(msg.clone());
            crate::kit::tip(focusable(b.into(), msg), hint, tooltip::Position::Bottom)
        };
        let name = words.then(|| {
            text(editor.name)
                .size(13)
                .color(c.fg)
                .font(weight(Weight::Medium))
                .wrapping(text::Wrapping::None)
        });
        let body = row![glyph("external", c.muted, 14.), name]
            .spacing(7)
            .align_y(Center);
        let hint = Do::Open.hint(&format!("Projeyi {} ile aç", editor.name));
        let edge = container(space())
            .width(1)
            .height(BUTTON_H - 2.)
            .style(move |_| surface(c.edge, Color::TRANSPARENT, 0.));
        let more = face(
            glyph("down", c.muted, 14.),
            Open::Menu.into(),
            "Başka düzenleyici".into(),
        );
        let both = row![face(body.into(), Open::Project.into(), hint), edge, more].align_y(Center);
        let frame = container(both)
            .padding(1)
            .style(move |_| surface(Color::TRANSPARENT, c.edge, 8.));
        Some(frame.into())
    }
    /// What the arrow opens.
    pub(crate) fn editor_menu(&self, c: Ink) -> Column<'_, Msg> {
        let used = self.editor().map(|e| e.id);
        let mut list = Column::new().spacing(2);
        for editor in self.editors() {
            let on = used == Some(editor.id);
            let msg = Msg::from(Open::With(editor.id));
            let keys = on.then(|| small(spelled(Do::Open.combo()), c.muted));
            let body = row![
                icon("external", c.muted),
                fit::own(editor.name).width(Fill).font(weight(if on {
                    Weight::Medium
                } else {
                    Weight::Normal
                })),
                keys,
                on.then(|| icon("check", c.fg))
            ]
            .spacing(10)
            .align_y(Center)
            .height(Fill);
            let b = button(body)
                .width(Fill)
                .height(ROW)
                .padding([0, 10])
                .style(move |t, s| control(t, s, on))
                .on_press(msg.clone());
            list = list.push(focusable(b.into(), msg))
        }
        let t = self.current();
        let terminal = crate::terminal::offered().then(|| {
            let act = crate::terminal::Act::Here.into();
            entry("shell", crate::terminal::HERE, act, false, c)
        });
        if t.ssh.is_some() {
            return list
                .push(terminal.is_some().then(|| line(c)))
                .push(terminal);
        }
        let show = Act::Folder(t.chat.cwd.clone()).into();
        list.push(line(c))
            .push(entry("folder", "Klasörü göster", show, false, c))
            .push(terminal)
    }
}

#[cfg(test)]
mod tests;
