//! Old chats: for how long Claude Code keeps them, how much room they may take, and an
//! archive for those that go. Nothing here happens unless the user has asked for it. Only
//! `place::Spot` deletes a chat, and only one that was listed as such a moment before.
use crate::{
    accounts::{self, Account, Shelf},
    model::Provider,
    system,
};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

mod ask;
mod card;
mod carry;
mod gzip;
mod inflate;
mod lines;
mod mend;
pub(crate) mod place;
mod policy;
mod run;
mod safe;
pub mod settings;
mod state;
mod sweep;
mod tar;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod vault;
pub use ask::{Ask, answer, plan};
pub(crate) use carry::carry;
pub(crate) use policy::file as choices;
pub use policy::{Change, GB, Policy, apply, apply_checked};
pub use run::{Seen, begin, due, look, state, step};
pub use state::{Busy, Plan, State, amount};
pub use sweep::{Done, sweep};
pub use vault::Vault;

/// The abilities of this module, as a computer tells them to a window.
pub const FEATURE: &str = "storage-v1";
const DAY: u64 = 86_400;
/// A chat that was used in this time is never packed for room, nor deleted.
pub const FRESH: Duration = Duration::from_secs(7 * DAY);
/// Chats that were opened for reading. A limit that is set later has to know it, too.
const SEEN: &str = "old-chats/seen";
/// Chats that a window has open or pinned, noted whenever it clears up. Another window or
/// the terminal knows nothing of them, and must not delete them either.
const KEPT: &str = "old-chats/kept";
/// So long such a note counts after the window was here last.
const HOLDS: Duration = Duration::from_secs(30 * DAY);

/// The folders that belong together: those of Claude Code and those of Huddlemux.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    pub claude: PathBuf,
    pub own: PathBuf,
    pub managed: Vec<PathBuf>,
}
impl Places {
    pub fn here() -> Result<Self, String> {
        let claude = accounts::ordinary(Provider::Claude);
        let claude = claude.ok_or("HOME veya CLAUDE_CONFIG_DIR ayarlanmalı.")?;
        Ok(Self {
            managed: settings::managed(&claude),
            own: system::own()?,
            claude,
        })
    }
    /// The same for an account of Claude Code. Each has its own folder, archive and choices.
    pub fn of(&self, account: Account) -> Option<Self> {
        let all = self.each().into_iter();
        all.into_iter()
            .find_map(|(id, places)| (id == account).then_some(places))
    }
    /// The places of every account, these first.
    pub fn each(&self) -> Vec<(Account, Self)> {
        let shelf = Shelf {
            own: self.own.clone(),
            claude: Some(self.claude.clone()),
            codex: None,
        };
        let further = shelf.homes(Provider::Claude).into_iter();
        let further = further.map(|(id, claude)| {
            let own = self.own.clone();
            let managed = self.managed.clone();
            (
                id,
                Self {
                    claude,
                    own,
                    managed,
                },
            )
        });
        std::iter::once((Account::default(), self.clone()))
            .chain(further)
            .collect()
    }
    pub fn projects(&self) -> PathBuf {
        self.claude.join(place::PROJECTS)
    }
    pub fn vault(&self) -> Vault {
        Vault::of(&self.own, &self.claude)
    }
    pub fn period(&self) -> settings::Period {
        settings::read(&self.claude, &self.managed)
    }
}

/// Tests see no archive of the user, only one that they have made.
#[cfg(test)]
fn places() -> Result<Places, String> {
    tests::PLACES
        .with(|places| places.borrow().clone())
        .ok_or_else(|| "Bu testte arşiv yok.".into())
}
#[cfg(not(test))]
fn places() -> Result<Places, String> {
    Places::here()
}
fn everywhere() -> Vec<Places> {
    let all = places().map(|places| places.each()).unwrap_or_default();
    all.into_iter().map(|(_, places)| places).collect()
}

/// What tells the files here for one folder of Claude Code from those for another. A choice
/// for one of them must never delete in the other. The usual one has no such mark.
fn mark(claude: &Path) -> String {
    if let Some(account) = accounts::whose(Provider::Claude, claude) {
        return format!("-{account}");
    }
    let home = crate::model::home().filter(|_| !cfg!(test));
    home.map_or_else(String::new, |home| mark_of(claude, Path::new(&home)))
}
fn mark_of(claude: &Path, home: &Path) -> String {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let claude = real(claude);
    if claude == real(&home.join(".claude")) {
        return String::new();
    }
    // It stands in names of files, so it has to stay the same for years.
    let bytes = claude.to_string_lossy();
    let sum = bytes.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |sum, b| {
        (sum ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    format!("-{sum:016x}")
}

/// The log of a chat, ready to be read: one of the archive is opened for that, and a chat
/// that has moved between the archive and its place meanwhile is found where it is now.
/// Whoever reads a chat this way uses it.
pub fn ready(path: &Path) -> io::Result<PathBuf> {
    let found = found(path)?;
    if let Ok(places) = places()
        && let Some(id) = found.file_stem().and_then(|s| s.to_str())
    {
        note(&places.own, id)
    }
    Ok(found)
}
/// The same for somebody who only looks through many chats.
pub(crate) fn found(path: &Path) -> io::Result<PathBuf> {
    let known = path.to_owned();
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let log = place::chat_id(stem);
    // Nearly every chat is where it says, and costs one look.
    let there = path.is_file();
    if !log && there {
        return Ok(known);
    }
    let mut all = everywhere().into_iter();
    all.find_map(|places| found_in(&places, path, log, there))
        .unwrap_or(Ok(known))
}
/// None when these places have nothing to do with it.
fn found_in(places: &Places, path: &Path, log: bool, there: bool) -> Option<io::Result<PathBuf>> {
    let vault = places.vault();
    let Some(id) = vault.chat(path) else {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        return (!there && log && vault.has(stem)).then(|| vault.open(stem));
    };
    if vault.has(id) {
        let own = vault.open(id);
        return Some(own.map(|own| if log { own } else { path.to_owned() }));
    }
    // It was put back since the list was made.
    let live = live(&places.projects(), id).filter(|_| log);
    Some(live.ok_or_else(|| io::ErrorKind::NotFound.into()))
}
/// The lines of the log of a chat in the archive at which `points` points, without opening
/// a copy: a search goes through hundreds of them. See `Vault::lines`.
pub(crate) fn lines(
    path: &Path,
    points: lines::Points<'_>,
    wanted: &dyn Fn() -> bool,
) -> io::Result<Option<(Vec<Vec<u8>>, bool)>> {
    if path.is_file() {
        return Ok(None);
    }
    for places in everywhere() {
        let found = places.vault().lines(path, points, wanted)?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}
/// The last of all these lines that `fits`. See `Vault::line`.
pub(crate) fn line(
    path: &Path,
    points: lines::Points<'_>,
    wanted: &dyn Fn() -> bool,
    fits: &mut dyn FnMut(&[u8]) -> bool,
) -> io::Result<Option<Vec<u8>>> {
    for places in everywhere() {
        let found = places.vault().line(path, points, wanted, fits)?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}
/// Whether there is such a log, as it is or in the archive.
pub fn there(path: &Path) -> bool {
    if path.is_file() {
        return true;
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let packed = |places: &Places| {
        let vault = places.vault();
        vault.has(stem) || vault.chat(path).is_some() && live(&places.projects(), stem).is_some()
    };
    place::chat_id(stem) && everywhere().iter().any(packed)
}
/// The log of a chat in one of the folders of Claude Code.
pub(crate) fn live(projects: &Path, id: &str) -> Option<PathBuf> {
    if !place::chat_id(id) {
        return None;
    }
    let name = format!("{id}.jsonl");
    let folders = fs::read_dir(projects).ok()?.flatten();
    folders
        .map(|dir| dir.path().join(&name))
        .find(|log| fs::symlink_metadata(log).is_ok_and(|meta| meta.file_type().is_file()))
}
/// Puts a chat of the archive back before Claude Code goes on with it. Most chats are not
/// there, and nothing happens. It goes back to the account that it is of.
pub fn back(account: Account, id: &str) -> Result<(), String> {
    let Some(places) = places().ok().and_then(|places| places.of(account)) else {
        return Ok(());
    };
    let done = places.vault().back(&places.projects(), id);
    done.map(drop).map_err(|e| {
        format!(
            "Sıkıştırılmış sohbet yerine konamadı, sıkıştırılmış hali duruyor. {}",
            told(&e)
        )
    })
}
/// An error for the user. The words of the system are only for those it has no own ones for.
fn told(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::StorageFull => "Diskte yer kalmamış.".into(),
        io::ErrorKind::PermissionDenied => "Klasöre yazma izni yok.".into(),
        io::ErrorKind::NotFound => "Dosya bulunamadı.".into(),
        io::ErrorKind::InvalidData => "Sıkıştırılmış dosya bozuk.".into(),
        _ => e.to_string(),
    }
}

/// Notes that a chat was opened for reading. That counts as used, and a page of a chat is
/// read again and again, so one note in an hour is enough.
fn note(own: &Path, id: &str) {
    static NOTED: Mutex<Option<HashMap<PathBuf, Instant>>> = Mutex::new(None);
    if !place::chat_id(id) {
        return;
    }
    let dir = own.join(SEEN);
    let path = dir.join(id);
    let mut noted = NOTED.lock().unwrap_or_else(PoisonError::into_inner);
    let noted = noted.get_or_insert_default();
    let hour = |at: &Instant| at.elapsed() < Duration::from_secs(3600);
    if noted.get(&path).is_some_and(hour) {
        return;
    }
    if !noted.is_empty() && noted.len().is_multiple_of(1024) {
        noted.retain(|_, at| hour(at));
    }
    // Without the note the chat still counts by its last message.
    if system::private(&dir).is_ok() && fs::write(&path, "").is_ok() {
        noted.insert(path, Instant::now());
    }
}
