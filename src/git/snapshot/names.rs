//! A file system that ignores case finds one file under several spellings of its name, and most
//! know more of them than upper and lower case: "ß" and "ss", or a "ğ" in one part and in two.
//! Git knows ASCII letters only, and only if the repository is set up for it. In all other cases
//! it takes a new spelling for a second file, and undoing that would delete the only one.
use super::site::Site;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

/// The same for all spellings that differ in upper and lower case, "ß" and "ss" included. The
/// "ı" is no spelling of "i", although both have the same capital letter here.
pub(super) fn folded(path: &str) -> String {
    if path.is_ascii() {
        return path.to_ascii_lowercase();
    }
    let mut found = String::with_capacity(path.len());
    for c in path.to_lowercase().chars() {
        match c {
            'ı' => found.push(c),
            _ => found.extend(c.to_uppercase().flat_map(char::to_lowercase)),
        }
    }
    found
}

/// Tells a file from all others under every spelling of its name. None if that is not sure: a
/// file can also have several names that are really different ones.
#[cfg(unix)]
pub(super) type Node = (u64, u64);
#[cfg(unix)]
pub(super) fn node(path: &Path) -> Option<Node> {
    use std::os::unix::fs::MetadataExt;
    let meta = path.symlink_metadata().ok()?;
    (meta.is_dir() || meta.nlink() == 1).then(|| (meta.dev(), meta.ino()))
}
#[cfg(not(unix))]
pub(super) type Node = std::path::PathBuf;
#[cfg(not(unix))]
pub(super) fn node(path: &Path) -> Option<Node> {
    // For a link this would be the name of its target.
    let link = path.symlink_metadata().ok()?.is_symlink();
    (!link).then(|| path.canonicalize().ok()).flatten()
}
/// Whether two names are spellings of one.
pub(super) fn one(a: &Path, b: &Path) -> bool {
    node(a).is_some_and(|a| Some(a) == node(b))
}

/// Finds an entry of a folder that is not written there the way we ask for it.
#[cfg(unix)]
type Key = u64;
#[cfg(unix)]
fn key(entry: &fs::DirEntry, _: &str) -> Key {
    std::os::unix::fs::DirEntryExt::ino(entry)
}
#[cfg(unix)]
fn key_at(place: &Path, _: &str) -> Option<Key> {
    let meta = place.symlink_metadata().ok()?;
    Some(std::os::unix::fs::MetadataExt::ino(&meta))
}
#[cfg(not(unix))]
type Key = String;
#[cfg(not(unix))]
fn key(_: &fs::DirEntry, name: &str) -> Key {
    folded(name)
}
#[cfg(not(unix))]
fn key_at(place: &Path, name: &str) -> Option<Key> {
    place.symlink_metadata().ok().map(|_| folded(name))
}

impl Site {
    /// Without a `.git` in this place nothing is known, so spellings are compared.
    pub fn ignores_case(&self) -> bool {
        let found = |name| self.root.join(name).symlink_metadata().is_ok();
        found(".GIT") || !found(".git")
    }
}

struct Folder {
    /// As it is written on disk, with a slash at its end. Empty for the top.
    path: String,
    names: HashSet<String>,
    keys: HashMap<Key, Vec<String>>,
}
struct Tree<'a> {
    dir: &'a Path,
    folders: HashMap<String, Option<Folder>>,
}
impl Tree<'_> {
    /// How a path is written on disk. None if nothing is there.
    fn spelling(&mut self, path: &str) -> Option<String> {
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        if !self.folders.contains_key(parent) {
            let folder = self.open(parent);
            self.folders.insert(parent.into(), folder);
        }
        let folder = self.folders.get(parent)?.as_ref()?;
        let name = match folder.names.get(name) {
            Some(name) => name,
            None => {
                let place = self.dir.join(&folder.path).join(name);
                meant(folder.keys.get(&key_at(&place, name)?)?, name)?
            }
        };
        Some(format!("{}{name}", folder.path))
    }
    fn open(&mut self, path: &str) -> Option<Folder> {
        let path = match path {
            "" => String::new(),
            _ => self.spelling(path)? + "/",
        };
        let (mut names, mut keys) = (HashSet::new(), HashMap::<_, Vec<_>>::new());
        for row in fs::read_dir(self.dir.join(&path)).ok()?.flatten() {
            if let Ok(name) = row.file_name().into_string() {
                keys.entry(key(&row, &name)).or_default().push(name.clone());
                names.insert(name);
            }
        }
        Some(Folder { path, names, keys })
    }
}

/// Hard links give one file several names. Then the letters decide, if they can.
fn meant<'a>(names: &'a [String], wanted: &str) -> Option<&'a String> {
    if let [name] = names {
        return Some(name);
    }
    let mut same = names.iter().filter(|n| folded(n) == folded(wanted));
    same.next().filter(|_| same.next().is_none())
}

/// The ones of these files that exist, each with its name as it is written on disk.
pub(super) fn spellings<'a>(
    dir: &Path,
    files: impl Iterator<Item = &'a str>,
) -> Vec<(&'a str, String)> {
    let folders = HashMap::new();
    let mut tree = Tree { dir, folders };
    files
        .filter_map(|path| Some((path, tree.spelling(path)?)))
        .collect()
}

/// Reads the words that Git quoted for a shell.
pub(super) fn words(text: &str) -> Vec<String> {
    let mut words = Vec::<String>::new();
    let mut quoted = false;
    let mut chars = text.trim_end_matches('\n').chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => quoted = !quoted,
            ' ' if !quoted => words.push(String::new()),
            _ => {
                let c = if c == '\\' && !quoted {
                    chars.next()
                } else {
                    Some(c)
                };
                if let Some(word) = words.last_mut() {
                    word.extend(c);
                }
            }
        }
    }
    words
}
