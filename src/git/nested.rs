//! Repositories in the folders below one that is in none itself: somebody opens a folder with
//! notes, tools and the project in it. Only names are read for that. Git does not run in a
//! repository that nobody has chosen, because settings in it can start a program.
mod shell;

use super::{Component, Path, PathBuf, mine::Act};
use crate::{archive::named::whole, json::Value, json::quote, model::clean};
use std::{
    collections::VecDeque,
    fs,
    io::Read,
    time::{Duration, Instant, UNIX_EPOCH},
};

/// Folders between the project and a repository, with the one of the repository.
const DEPTH: usize = 4;
const TIME: Duration = Duration::from_secs(3);
/// Folders that are looked at.
const FOLDERS: usize = 20_000;
/// So many are told. The ones near the project are found first.
const MOST: usize = 100;
/// Letters of a path and of a branch that come from another computer.
const LONG: usize = 1024;
/// Programs fill these, and what they bring is not the work of the user.
const FILLED: [&str; 8] = [
    "node_modules",
    "target",
    "__pycache__",
    "venv",
    ".venv",
    ".git",
    "$RECYCLE.BIN",
    "System Volume Information",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nested {
    /// From the project on, with `/` between the names. Empty for the project itself.
    pub path: String,
    /// Empty when no branch is open there.
    pub branch: String,
    /// When something was last committed or opened in it, in seconds. 0: not known.
    pub at: i64,
    /// When the chat that asks has last worked in it. 0: never.
    pub own: i64,
}
impl Nested {
    /// Its own name, and the folders before it.
    pub fn name(&self) -> (&str, &str) {
        let (before, name) = self.path.rsplit_once('/').unwrap_or(("", &self.path));
        (name, before)
    }
    /// Something in a folder that hides itself is a tool or a copy more often than a project.
    fn hidden(&self) -> bool {
        self.path.split('/').any(|name| name.starts_with('.'))
    }
    pub fn write(&self) -> String {
        format!(
            r#"{{"path":{},"branch":{},"at":{},"own":{}}}"#,
            quote(&self.path),
            quote(&self.branch),
            self.at,
            self.own
        )
    }
    /// One that another computer tells. None for what is no place below a project.
    pub fn read(v: &Value<'_>) -> Option<Self> {
        let text = |key: &str| Some(v[key].text()).filter(|text| text.len() <= LONG);
        let path = text("path").filter(|_| v["path"].exists())?;
        if !path.is_empty() {
            below(path)?;
        }
        Some(Self {
            path: path.into(),
            branch: text("branch").map(clean).unwrap_or_default(),
            at: v["at"].number().unwrap_or_default(),
            own: v["own"].number().unwrap_or_default(),
        })
    }
}

/// The repositories below this folder. Those in which the chat with these acts has worked come
/// first, then the ones that are not hidden, the nearest and the newest. Before all of them
/// stands the project itself when it is a repository as well.
pub fn nested(dir: &Path, acts: &[Act]) -> Vec<Nested> {
    let mut found = search(dir, Instant::now() + TIME);
    if !found.is_empty() {
        let places = places(dir, acts);
        for one in &mut found {
            one.own = worked(&one.path, &places)
        }
    }
    sort(&mut found);
    if let Some((branch, at)) = head(dir) {
        let own = Nested {
            branch,
            at,
            ..Nested::default()
        };
        found.insert(0, own)
    }
    found
}
fn sort(found: &mut [Nested]) {
    let deep = |one: &Nested| one.path.matches('/').count();
    found.sort_by(|a, b| {
        (b.own.cmp(&a.own))
            .then(a.hidden().cmp(&b.hidden()))
            .then(deep(a).cmp(&deep(b)))
            .then(b.at.cmp(&a.at))
            .then(a.path.cmp(&b.path))
    })
}
/// The folder of a repository that `nested` has told. None when it is no longer there, or when
/// the name leads out of the project.
pub fn place(dir: &Path, name: &str) -> Option<PathBuf> {
    let place = dir.join(below(name)?);
    let real = |path: &Path| path.canonicalize().ok();
    let inside = real(&place)?.starts_with(real(dir)?);
    (inside && head(&place).is_some()).then_some(place)
}
/// The path in the form of this computer, when it is one that stays below a folder.
pub fn below(name: &str) -> Option<PathBuf> {
    let own = |part: &str| {
        let mut parts = Path::new(part).components();
        let one = matches!(parts.next(), Some(Component::Normal(name)) if name == part);
        one && parts.next().is_none() && !part.eq_ignore_ascii_case(".git")
    };
    let mut names = name.split('/');
    names.all(own).then(|| name.split('/').collect())
}

fn search(dir: &Path, over: Instant) -> Vec<Nested> {
    let mut found = Vec::new();
    let mut folders = VecDeque::from([(dir.to_owned(), String::new(), 0)]);
    let mut left = FOLDERS;
    while let Some((folder, path, depth)) = folders.pop_front() {
        for item in fs::read_dir(&folder).into_iter().flatten().flatten() {
            if left == 0 || found.len() >= MOST || Instant::now() >= over {
                return found;
            }
            // A link can lead anywhere, also back.
            if !item.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            // Another name would not find the folder again.
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            if FILLED
                .iter()
                .any(|filled| name.eq_ignore_ascii_case(filled))
            {
                continue;
            }
            left -= 1;
            let place = folder.join(&name);
            let path = match path.as_str() {
                "" => name,
                before => format!("{before}/{name}"),
            };
            match head(&place) {
                // What is inside of a repository belongs to it.
                Some((branch, at)) => found.push(Nested {
                    path,
                    branch,
                    at,
                    own: 0,
                }),
                None if depth + 1 < DEPTH => folders.push_back((place, path, depth + 1)),
                None => {}
            }
        }
    }
    found
}
/// The open branch of the repository whose folder this is, and when that last moved. None when
/// the folder is the one of no repository.
fn head(dir: &Path) -> Option<(String, i64)> {
    let git = dir.join(".git");
    let about = fs::symlink_metadata(&git).ok()?;
    let git = if about.is_dir() {
        git
    } else if about.is_file() {
        // A further work tree, or a part of another repository.
        let text = first(&git)?;
        let path = text.strip_prefix("gitdir:")?.trim();
        // The text may name a server, and Windows would sign in there.
        let slash = |c: char| c == '/' || c == '\\';
        match whole(path) {
            Some(path) => path,
            None if path.starts_with(slash) => return None,
            None => dir.join(path),
        }
    } else {
        return None;
    };
    let head = first(&git.join("HEAD"))?;
    let branch = head.trim().strip_prefix("ref: refs/heads/").map(clean);
    // With tables for the branches the file names none.
    let branch = branch.filter(|name| name != ".invalid").unwrap_or_default();
    let moved = [git.join("logs").join("HEAD"), git.join("HEAD")];
    let moved = moved.iter().find_map(|file| {
        let at = fs::symlink_metadata(file).ok()?.modified().ok()?;
        Some(at.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
    });
    Some((branch, moved.unwrap_or_default()))
}
/// The start of a small file, which is no link.
fn first(file: &Path) -> Option<String> {
    let mut text = String::new();
    if !fs::symlink_metadata(file).ok()?.is_file() {
        return None;
    }
    let file = fs::File::open(file).ok()?;
    file.take(4096).read_to_string(&mut text).ok()?;
    Some(text)
}

/// The places below the project with which these acts had to do, and when: the files that they
/// wrote and the folders in which a command ran Git.
fn places(dir: &Path, acts: &[Act]) -> Vec<(String, i64)> {
    let real = dir.canonicalize().unwrap_or_default();
    let named = [dir, &*real].map(|dir| plain(&dir.to_string_lossy()));
    let named = named.map(|dir| dir.trim_end_matches('/').to_owned());
    let projects: Vec<_> = named.into_iter().filter(|dir| !dir.is_empty()).collect();
    let below = |file: &String| {
        let file = plain(file);
        let inside = |dir: &String| file.strip_prefix(&**dir)?.strip_prefix('/');
        let own = projects.iter().find_map(inside);
        let own = own.or_else(|| file.strip_prefix("./"));
        own.map_or(file.clone(), str::to_owned)
    };
    let of = |act: &Act| {
        let mut all: Vec<_> = act.files.iter().map(below).collect();
        all.extend(shell::ran(&act.words, &act.dir, &projects, &plain));
        let at = act.to.unwrap_or(act.from);
        all.into_iter().map(move |place| (place, at))
    };
    // What waits for a yes, or got a no, was no work.
    acts.iter().filter(|act| act.ran).flat_map(of).collect()
}
/// When one of these places last was in the repository.
fn worked(path: &str, places: &[(String, i64)]) -> i64 {
    let own = plain(path);
    let within = |place: &str| {
        let rest = place.strip_prefix(&own);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let times = places.iter().filter(|(place, _)| within(place));
    times.map(|(_, at)| *at).max().unwrap_or_default()
}
/// A path in one way of writing: the disk of Windows and of macOS does not tell capital
/// letters apart, and a shell from Linux writes `C:\` as `/c/` on Windows.
fn plain(path: &str) -> String {
    let path = crate::editors::plain(path).replace('\\', "/");
    if !cfg!(any(windows, target_os = "macos")) {
        return path;
    }
    let path = path.to_lowercase();
    let mounted = ["/mnt/", "/cygdrive/", "/"].iter().find_map(|before| {
        let (disk, rest) = path.strip_prefix(before)?.split_at_checked(1)?;
        let sound = disk.as_bytes()[0].is_ascii_lowercase();
        (sound && (rest.is_empty() || rest.starts_with('/'))).then(|| format!("{disk}:{rest}"))
    });
    mounted.filter(|_| cfg!(windows)).unwrap_or(path)
}

#[cfg(test)]
mod tests;
