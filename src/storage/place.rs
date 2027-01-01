//! Where Claude Code keeps its chats, and the only way in which one of them is deleted.
//! A chat is named by its project and its id, never by a path, and only files that were
//! listed as its own go. Notes, settings and all that has another name stay as they are.
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

/// Folders of a chat that lie in each other. Claude Code uses three.
const DEEP: usize = 12;
/// A chat with more files than this is left alone.
const FILES: usize = 100_000;
/// The folder of the user in which Claude Code keeps its chats.
pub const PROJECTS: &str = "projects";

/// Claude Code calls every chat by a UUID, and nothing else beside them.
pub fn chat_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}
/// The name of one folder, and no way to another one.
pub fn one_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    let one = matches!(parts.next(), Some(Component::Normal(part)) if part == name);
    one && parts.next().is_none() && !name.contains(['/', '\\', ':', '\0'])
}

/// Where a file of this chat stands below a folder. None for a name that is not of the chat.
pub fn inside(dir: &Path, id: &str, name: &str) -> Option<PathBuf> {
    let own = match name.split_once('/') {
        Some((first, _)) => first == id,
        None => name.strip_suffix(".jsonl") == Some(id),
    };
    (own && name.split('/').all(one_name)).then(|| {
        name.split('/')
            .fold(dir.to_owned(), |dir, part| dir.join(part))
    })
}

/// A file of a chat as it was seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Below the folder of the project, with slashes.
    pub name: String,
    pub len: u64,
    pub at: SystemTime,
}
/// All of a chat: its log last, after what lies beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files(pub Vec<File>);
impl Files {
    pub fn bytes(&self) -> u64 {
        self.0.iter().map(|f| f.len).sum()
    }
    pub fn log(&self) -> Option<&File> {
        self.0.last()
    }
    /// When anything of the chat was written last.
    pub fn last(&self) -> SystemTime {
        let all = self.0.iter().map(|f| f.at);
        all.max().unwrap_or(SystemTime::UNIX_EPOCH)
    }
}

/// The place of one chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    /// The folder of its project, with every link before it resolved.
    dir: PathBuf,
    id: String,
}
impl Spot {
    /// None where the names lead out of the folder of the chats, or a link does.
    pub fn new(projects: &Path, project: &str, id: &str) -> Option<Self> {
        if !one_name(project) || !chat_id(id) {
            return None;
        }
        let dir = projects.canonicalize().ok()?.join(project);
        let real = fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_dir());
        let same = real && dir.canonicalize().is_ok_and(|to| to == dir);
        same.then(|| Self {
            dir,
            id: id.to_owned(),
        })
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn log(&self) -> PathBuf {
        self.dir.join(format!("{}.jsonl", self.id))
    }
    /// Where a name of `File` stands. None for one that is not of this chat.
    pub fn at(&self, name: &str) -> Option<PathBuf> {
        inside(&self.dir, &self.id, name)
    }
    /// Makes the folders for a file of the chat. None of them may be a link to another place.
    pub fn way(&self, to: &Path) -> io::Result<()> {
        let below = to.parent().and_then(|dir| dir.strip_prefix(&self.dir).ok());
        let mut dir = self.dir.clone();
        for part in below.ok_or_else(strange)? {
            dir.push(part);
            match fs::create_dir(&dir) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                Err(_) if !fs::symlink_metadata(&dir)?.file_type().is_dir() => {
                    return Err(strange());
                }
                _ => {}
            }
        }
        Ok(())
    }
    /// Removes the files of the chat with this in the name, which an interrupted run has left.
    pub fn sweep_up(&self, word: &str) -> io::Result<()> {
        let left = |item: &fs::DirEntry| {
            let name = item.file_name();
            let usual = item.file_type().is_ok_and(|kind| kind.is_file());
            usual && name.to_str().is_some_and(|name| name.contains(word))
        };
        let own = format!("{}.jsonl{word}", self.id);
        for item in items(&self.dir).filter(left) {
            if item
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(&own))
            {
                fs::remove_file(item.path())?
            }
        }
        let mut folders = vec![(self.dir.join(&self.id), DEEP)];
        while let Some((dir, deep)) = folders.pop() {
            if !fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_dir()) || deep == 0 {
                continue;
            }
            for item in items(&dir) {
                match left(&item) {
                    true => fs::remove_file(item.path())?,
                    false => folders.push((item.path(), deep - 1)),
                }
            }
        }
        Ok(())
    }
    /// Every file of the chat. An error where something is no usual file: such a chat is
    /// neither packed nor deleted.
    pub fn files(&self) -> io::Result<Files> {
        let mut files = Vec::new();
        let beside = self.dir.join(&self.id);
        match fs::symlink_metadata(&beside) {
            Ok(meta) if meta.file_type().is_dir() => {
                below(&beside, &self.id, DEEP, &mut files)?;
            }
            Ok(_) => return Err(strange()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        files.sort_by(|a: &File, b| a.name.cmp(&b.name));
        files.push(file(&self.log(), format!("{}.jsonl", self.id))?);
        Ok(Files(files))
    }
    /// Deletes the files that `known` names, and nothing else. What has changed since, or
    /// was added, ends it at once. The log goes last: as long as it stands, the chat is
    /// whole or can be deleted again.
    pub fn delete(&self, known: &Files) -> io::Result<()> {
        if self.files()? != *known {
            return Err(io::Error::other("Sohbet bu sırada değişti."));
        }
        let mut folders = vec![self.dir.join(&self.id)];
        for file in &known.0 {
            let path = self.at(&file.name).ok_or_else(strange)?;
            let log = path == self.log();
            if log {
                self.clear(&folders)?
            }
            let meta = fs::symlink_metadata(&path)?;
            if !meta.file_type().is_file() || meta.len() != file.len {
                return Err(strange());
            }
            fs::remove_file(&path)?;
            let mut above = path.parent();
            while let Some(dir) = above.filter(|dir| !log && *dir != self.dir) {
                if !folders.iter().any(|known| known == dir) {
                    folders.push(dir.to_owned())
                }
                above = dir.parent()
            }
        }
        Ok(())
    }
    /// Takes the folders of the chat away. Only empty ones go this way.
    fn clear(&self, folders: &[PathBuf]) -> io::Result<()> {
        let mut folders: Vec<_> = folders.iter().collect();
        folders.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
        // Folders without a file stand in no list.
        empty(&self.dir.join(&self.id), DEEP)?;
        for dir in folders {
            match fs::remove_dir(dir) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}
fn strange() -> io::Error {
    io::Error::other("Sohbetin klasöründe beklenmeyen bir dosya var.")
}
fn file(path: &Path, name: String) -> io::Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(strange());
    }
    Ok(File {
        name,
        len: meta.len(),
        at: meta.modified()?,
    })
}
fn below(dir: &Path, name: &str, deep: usize, files: &mut Vec<File>) -> io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let own = item.file_name();
        let own = own.to_str().ok_or_else(strange)?;
        let name = format!("{name}/{own}");
        let kind = item.file_type()?;
        if files.len() >= FILES || deep == 0 || !super::tar::plain(&name) {
            return Err(strange());
        }
        match () {
            () if kind.is_dir() => below(&item.path(), &name, deep - 1, files)?,
            () => files.push(file(&item.path(), name)?),
        }
    }
    Ok(())
}
/// Removes the empty folders below this one.
fn empty(dir: &Path, deep: usize) -> io::Result<()> {
    let items = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        items => items?,
    };
    for item in items {
        let item = item?;
        if deep > 0 && item.file_type()?.is_dir() {
            empty(&item.path(), deep - 1)?;
            fs::remove_dir(item.path())?
        }
    }
    Ok(())
}

/// A chat in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub project: String,
    pub id: String,
    /// When its log was written last. Claude Code goes by this.
    pub log: SystemTime,
    /// When anything of it was written last.
    pub last: SystemTime,
    pub bytes: u64,
}
/// What the folder holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Everything in it, also what belongs to no chat.
    pub bytes: u64,
    /// The one that was used last comes last.
    pub chats: Vec<Held>,
    incomplete: bool,
}
impl Look {
    pub(super) fn complete(&self) -> Result<(), &'static str> {
        if self.incomplete {
            return Err("Sohbet klasörlerinin tümü okunamadı. İzinleri denetleyip yeniden dene.");
        }
        Ok(())
    }
}
/// Only a whole listing can determine which chats are at risk.
pub fn look(projects: &Path) -> Look {
    scan(projects, None).unwrap_or_else(|_| Look {
        incomplete: true,
        ..Look::default()
    })
}
/// A fresh lower bound is enough to decide whether deletion is still necessary.
pub(super) fn over_limit(projects: &Path, limit: u64) -> io::Result<bool> {
    Ok(scan(projects, Some(limit))?.bytes > limit)
}
fn scan(projects: &Path, limit: Option<u64>) -> io::Result<Look> {
    let mut look = Look::default();
    #[cfg(test)]
    if projects.with_file_name("quota-padding").exists() {
        look.bytes = super::GB;
    }
    let projects = match fs::read_dir(projects) {
        // A new account may not have any chats yet. A disconnected link is different.
        Err(e) if e.kind() == io::ErrorKind::NotFound && !projects.is_symlink() => return Ok(look),
        entries => entries?,
    };
    for project in projects {
        let project = project?;
        if !project.file_type()?.is_dir() {
            look.bytes += size(&project.path(), DEEP).0;
            continue;
        }
        let name = project.file_name();
        for item in fs::read_dir(project.path())? {
            let item = item?;
            if let Some(limit) = limit {
                look.bytes = look.bytes.saturating_add(size(&item.path(), DEEP).0);
                if look.bytes > limit {
                    return Ok(look);
                }
                continue;
            }
            let own = item.file_name();
            let id = own.to_str().and_then(|own| own.strip_suffix(".jsonl"));
            let usual = item.file_type()?.is_file();
            let Some(id) = id.filter(|id| usual && chat_id(id)) else {
                look.bytes += size(&item.path(), DEEP).0;
                continue;
            };
            let project = name.to_str().ok_or_else(strange)?;
            let meta = item.metadata()?;
            let (bytes, last) = (meta.len(), meta.modified()?);
            look.bytes += bytes;
            let (beside, newer) = size(&item.path().with_extension(""), DEEP);
            look.chats.push(Held {
                project: project.to_owned(),
                id: id.to_owned(),
                log: last,
                last: last.max(newer),
                bytes: bytes + beside,
            })
        }
    }
    look.chats
        .sort_by(|a, b| (a.last, &a.id).cmp(&(b.last, &b.id)));
    Ok(look)
}
fn items(dir: &Path) -> impl Iterator<Item = fs::DirEntry> + use<> {
    fs::read_dir(dir).into_iter().flatten().flatten()
}
/// The bytes below a path, and when the newest file of it was written.
pub fn size(path: &Path, deep: usize) -> (u64, SystemTime) {
    let none = (0, SystemTime::UNIX_EPOCH);
    let Ok(meta) = fs::symlink_metadata(path) else {
        return none;
    };
    if meta.file_type().is_file() {
        return (meta.len(), meta.modified().unwrap_or(none.1));
    }
    if !meta.file_type().is_dir() || deep == 0 {
        return none;
    }
    items(path).fold(none, |(bytes, last), item| {
        let (more, at) = size(&item.path(), deep - 1);
        (bytes + more, last.max(at))
    })
}
