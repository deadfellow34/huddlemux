//! What an assistant finds in the files of a project and of the user: instructions, skills,
//! sub-agents, commands, servers, plugins and what it may do without a question. Files are
//! only read, no program is asked, and no value of a setting that could be a key leaves here.
use super::{rules, shown, toml};
use crate::{
    json::{self, Value},
    model::Provider,
};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};
mod claude;
mod codex;
#[cfg(test)]
mod tests;

/// Settings, and the file in which Claude Code notes every project.
const SETTINGS: u64 = 2 * 1024 * 1024;
const NOTES: u64 = 32 * 1024 * 1024;
/// The beginning of a file says its name and what it is for.
const HEAD: u64 = 16 * 1024;
/// Entries of a folder that are looked at, folders in folders, and rows of one kind.
const ENTRIES: usize = 500;
const DEEP: usize = 4;
const ROWS: usize = 300;
const NAME: usize = 80;
const ABOUT: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Instructions,
    Skills,
    Agents,
    Commands,
    Servers,
    Plugins,
    Rules,
}
impl Kind {
    pub const ALL: [Self; 7] = [
        Self::Instructions,
        Self::Skills,
        Self::Agents,
        Self::Commands,
        Self::Servers,
        Self::Plugins,
        Self::Rules,
    ];
}
/// Whose it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Project,
    /// A folder above the one of the project.
    Above,
    User,
    /// Whoever manages this computer.
    Computer,
    /// It came with the assistant.
    Assistant,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: Kind,
    pub name: String,
    pub about: String,
    pub origin: Origin,
    /// The file that says it.
    pub path: PathBuf,
    /// It is there and switched off.
    pub off: bool,
    /// The file could not be read; the name is the one of the file.
    pub trouble: Option<&'static str>,
}
/// What one assistant finds.
#[derive(Clone, Debug, PartialEq)]
pub struct Tools {
    pub of: Provider,
    pub rows: Vec<Row>,
    /// There is more than was read.
    pub cut: bool,
}
impl Tools {
    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(move |row| row.kind == kind)
    }
}
/// Where to look. Without a project only what belongs to the user is found.
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub home: Option<PathBuf>,
    pub project: Option<PathBuf>,
}
impl Places {
    pub fn here(index: &crate::index::Index, project: Option<PathBuf>) -> Self {
        Self {
            claude: index.home(Provider::Claude).to_owned(),
            codex: index.home(Provider::Codex).to_owned(),
            home: crate::model::home().map(PathBuf::from),
            project,
        }
    }
    /// The folder of the project and those above it, the nearest one last: up to the one
    /// with the repository, or all of them.
    fn folders(&self, all: bool) -> Vec<(&Path, Origin)> {
        let project = self.project.as_deref().filter(|dir| dir.is_absolute());
        let Some(project) = project else {
            return Vec::new();
        };
        let inside = project.ancestors().any(|dir| dir.join(".git").exists());
        let mut found = Vec::new();
        for (n, dir) in project.ancestors().enumerate() {
            found.push((
                dir,
                if n == 0 {
                    Origin::Project
                } else {
                    Origin::Above
                },
            ));
            // Without a repository the project is this folder alone.
            if !all && (!inside || dir.join(".git").exists()) {
                break;
            }
        }
        found.reverse();
        found
    }
}
/// What this assistant finds. The others are not known here.
pub fn read(of: Provider, places: &Places) -> Option<Tools> {
    let mut found = Found::default();
    match of {
        Provider::Claude => claude::read(places, &mut found),
        Provider::Codex => codex::read(places, &mut found),
        Provider::Acp(_) => return None,
    }
    Some(Tools {
        of,
        rows: found.rows,
        cut: found.cut,
    })
}

#[derive(Default)]
struct Found {
    rows: Vec<Row>,
    /// Files that are listed, whatever name they were found by.
    seen: HashSet<(Kind, PathBuf)>,
    /// Servers of the project that the user does not want, by name.
    refused: HashSet<String>,
    cut: bool,
}
/// A file with settings, or why it is not known.
enum Text {
    Missing,
    Bad(&'static str),
    Whole(String),
}
const UNREAD: &str = "Okunamadı. İznini denetle.";
const LARGE: &str = "Dosya çok büyük, okunmadı.";
const WORDS: &str = "Okunamadı, dosya düz metin değil.";
const JSON: &str = "JSON olarak okunamadı.";
const TOML: &str = "TOML olarak okunamadı.";

/// Only of a file: reading a pipe or a device would not end.
fn open(path: &Path) -> Result<Option<File>, &'static str> {
    match fs::metadata(path) {
        Ok(about) if about.is_file() => File::open(path).map(Some).map_err(|_| UNREAD),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Err(UNREAD),
        _ => Ok(None),
    }
}
fn whole(path: &Path, most: u64) -> Text {
    let file = match open(path) {
        Ok(Some(file)) => file,
        Ok(None) => return Text::Missing,
        Err(why) => return Text::Bad(why),
    };
    let mut bytes = Vec::new();
    match file.take(most + 1).read_to_end(&mut bytes) {
        Err(_) => Text::Bad(UNREAD),
        Ok(n) if n as u64 > most => Text::Bad(LARGE),
        Ok(_) => String::from_utf8(bytes).map_or(Text::Bad(WORDS), Text::Whole),
    }
}
/// The name and the sentence at the top of a file, between two lines of dashes.
fn heading(text: &str) -> (String, String) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    let (mut name, mut about) = (String::new(), String::new());
    if lines.next().map(str::trim_end) != Some("---") {
        return (name, about);
    }
    let mut lines = lines.take_while(|line| line.trim_end() != "---").peekable();
    while let Some(line) = lines.next() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let into = match key {
            "name" => &mut name,
            "description" => &mut about,
            _ => continue,
        };
        let value = value.trim();
        let mut value = match value {
            // The text begins in the next line.
            _ if value.starts_with(['|', '>']) => String::new(),
            _ => value.trim_matches(['"', '\'']).to_owned(),
        };
        // It goes on as long as the lines are moved in.
        while let Some(more) = lines.next_if(|line| line.starts_with([' ', '\t'])) {
            value.push(' ');
            value.push_str(more.trim())
        }
        *into = value
    }
    (name, about)
}
impl Found {
    /// None when there are too many of them already.
    fn push(&mut self, row: Row) -> Option<&mut Row> {
        let same = self.rows.iter().filter(|r| r.kind == row.kind).count();
        if same >= ROWS {
            self.cut = true;
            return None;
        }
        self.rows.push(row);
        self.rows.last_mut()
    }
    /// Whether this file was not there yet, also under another name.
    fn first(&mut self, kind: Kind, path: &Path) -> bool {
        let real = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        self.seen.insert((kind, real))
    }
    fn bad(&mut self, kind: Kind, origin: Origin, path: &Path, why: &'static str) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.push(Row {
            kind,
            name: shown::short(&name, NAME),
            about: String::new(),
            origin,
            path: path.to_owned(),
            off: false,
            trouble: Some(why),
        });
    }
    /// One thing that is there, by a name from a file.
    fn told(
        &mut self,
        kind: Kind,
        origin: Origin,
        path: &Path,
        name: &str,
        about: String,
    ) -> Option<&mut Row> {
        let name = match shown::words(name, NAME) {
            name if name.is_empty() => "(adı gösterilmiyor)".into(),
            name => name,
        };
        self.push(Row {
            kind,
            name,
            about,
            origin,
            path: path.to_owned(),
            off: false,
            trouble: None,
        })
    }
    /// The text of a file with settings. A file that cannot be read gets a row that says so.
    fn text(&mut self, kind: Kind, origin: Origin, path: &Path, most: u64) -> Option<String> {
        match whole(path, most) {
            Text::Missing => None,
            Text::Whole(text) => Some(text),
            Text::Bad(why) => {
                self.bad(kind, origin, path, why);
                None
            }
        }
    }
    /// A file with instructions. An empty one says nothing to anybody.
    fn instructions(&mut self, origin: Origin, path: &Path) -> bool {
        match fs::metadata(path) {
            Ok(about) if about.is_file() && about.len() > 0 => {}
            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                self.bad(Kind::Instructions, origin, path, UNREAD);
                return true;
            }
            _ => return false,
        }
        if !self.first(Kind::Instructions, path) {
            return true;
        }
        if File::open(path).is_err() {
            self.bad(Kind::Instructions, origin, path, UNREAD)
        } else {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            self.told(Kind::Instructions, origin, path, &name, String::new());
        }
        true
    }
    /// A file that begins with its name and what it is for. `name` is the one it has without.
    fn described(&mut self, kind: Kind, origin: Origin, path: &Path, name: &str) {
        if !self.first(kind, path) {
            return;
        }
        let mut bytes = Vec::new();
        let read = open(path).and_then(|file| match file {
            None => Ok(false),
            Some(file) => {
                let read = file.take(HEAD).read_to_end(&mut bytes);
                read.map(|_| true).map_err(|_| UNREAD)
            }
        });
        match read {
            Ok(false) => {}
            Err(why) => self.bad(kind, origin, path, why),
            Ok(true) => {
                let (own, about) = heading(&String::from_utf8_lossy(&bytes));
                // A command is called by the name of its file.
                let own = if kind == Kind::Commands { "" } else { &own };
                let name = if own.trim().is_empty() { name } else { own };
                self.told(kind, origin, path, name, shown::words(&about, ABOUT));
            }
        }
    }
    /// What is in a folder, by name. None of them can be too many.
    fn entries(&mut self, dir: &Path) -> Vec<PathBuf> {
        let Ok(all) = fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut all = all.filter_map(|entry| Some(entry.ok()?.path()));
        let mut some: Vec<_> = all.by_ref().take(ENTRIES).collect();
        self.cut |= all.next().is_some();
        some.sort();
        some
    }
    /// Skills are folders with a file of this name in them.
    fn skills(&mut self, origin: Origin, dir: &Path) {
        for dir in self.entries(dir) {
            let name = dir.file_name().unwrap_or_default().to_string_lossy();
            self.described(Kind::Skills, origin, &dir.join("SKILL.md"), &name)
        }
    }
    /// The files with this ending in a folder and those in it. A file in a folder is called
    /// after both, with `between` in the middle.
    fn files(&mut self, dir: &Path, ending: &str, between: &str) -> Vec<(String, PathBuf)> {
        let mut found = Vec::new();
        let mut open = vec![(dir.to_owned(), String::new(), 0)];
        let mut folders = 0;
        while let Some((dir, before, deep)) = open.pop() {
            for path in self.entries(&dir) {
                let part = |name: Option<&std::ffi::OsStr>| {
                    name.unwrap_or_default().to_string_lossy().into_owned()
                };
                if path.is_dir() {
                    let name = format!("{before}{}{between}", part(path.file_name()));
                    if deep < DEEP && folders < ENTRIES {
                        folders += 1;
                        open.push((path, name, deep + 1))
                    } else {
                        self.cut = true
                    }
                } else if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ending))
                {
                    if found.len() == ENTRIES {
                        self.cut = true;
                        return found;
                    }
                    found.push((format!("{before}{}", part(path.file_stem())), path))
                }
            }
        }
        found.sort();
        found
    }
    fn server(&mut self, origin: Origin, path: &Path, name: &str, way: (&str, &str), off: bool) {
        let about = match way {
            ("", "") => String::new(),
            ("", url) => format!("Adres · {}", shown::host(url)),
            (command, _) => format!("Program · {}", shown::program(command)),
        };
        if let Some(row) = self.told(Kind::Servers, origin, path, name, about) {
            row.off = off
        }
    }
    fn refuses(&mut self, names: &Value<'_>) {
        let names = names.items().iter().map(|name| name.text().to_owned());
        self.refused.extend(names)
    }
    fn plugin(&mut self, origin: Origin, path: &Path, name: &str, off: bool) {
        if let Some(row) = self.told(Kind::Plugins, origin, path, name, String::new()) {
            row.off = off
        }
    }
    fn rule(&mut self, origin: Origin, path: &Path, rule: &str) {
        let (name, hidden) = shown::rule(rule);
        let about = match hidden {
            true => "Gizli olabilecek bir değer içeriyor, tamamı dosyada.",
            false => "",
        };
        self.push(Row {
            kind: Kind::Rules,
            name,
            about: about.into(),
            origin,
            path: path.to_owned(),
            off: false,
            trouble: None,
        });
    }
}
fn object<'a, 'b>(value: &'a Value<'b>) -> &'a [(std::borrow::Cow<'b, str>, Value<'b>)] {
    match value {
        Value::Object(all) => all,
        _ => &[],
    }
}
