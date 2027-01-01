//! The chats that stay, whatever the limit says: open, running, pinned or used lately. It is
//! asked again right before a chat goes. What cannot be read counts as a reason to stay.
use super::{FRESH, HOLDS, KEPT, Places, SEEN, place::chat_id};
use crate::{connection::Connection, json, marks::Marks, system};
use std::{
    collections::HashSet,
    fs, io,
    path::Path,
    time::{Duration, SystemTime},
};

/// Larger than any file that is read here.
const LARGE: u64 = 32 * 1024 * 1024;
/// So long after its last change an unreadable note of Claude Code still counts.
const NOTE: Duration = FRESH;

pub(super) struct Safe<'a> {
    ids: HashSet<String>,
    marks: Marks,
    /// Something could not be read that may name a chat. Then every chat stays.
    pub blind: bool,
    own: &'a Path,
    since: SystemTime,
}
impl<'a> Safe<'a> {
    /// `keep` are those that are open in a window or pinned there.
    pub fn new(places: &'a Places, keep: &HashSet<String>) -> Self {
        let mut ids = keep.clone();
        let running = running(&places.claude.join("sessions"), &mut ids);
        let windows = windows(&places.own, &mut ids);
        let marks = Marks::for_cleanup();
        Self {
            ids,
            blind: running.is_err() || windows.is_err() || marks.is_none(),
            marks: marks.unwrap_or_default(),
            own: &places.own,
            since: SystemTime::now() - FRESH,
        }
    }
    pub fn holds(&self, id: &str, last: SystemTime) -> bool {
        let noted = |dir: &str, since: SystemTime| {
            let note = fs::metadata(self.own.join(dir).join(id));
            note.and_then(|m| m.modified()).is_ok_and(|at| at >= since)
        };
        self.blind
            || last >= self.since
            || noted(SEEN, self.since)
            || noted(KEPT, SystemTime::now() - HOLDS)
            || self.ids.contains(id)
            || self.marks.of(Connection::Claude, id).pin
    }
}
/// Notes the chats that a window keeps, for whoever clears up next, and forgets old notes.
pub(super) fn remember(own: &Path, keep: &HashSet<String>) -> io::Result<()> {
    let dir = own.join(KEPT);
    if !keep.is_empty() {
        system::private(&dir)?
    }
    for id in keep.iter().filter(|id| chat_id(id)) {
        fs::write(dir.join(id), "")?
    }
    for dir in [dir, own.join(SEEN)] {
        for note in fs::read_dir(dir).into_iter().flatten().flatten() {
            let at = note.metadata().and_then(|m| m.modified())?;
            if at < SystemTime::now() - 2 * HOLDS {
                fs::remove_file(note.path())?
            }
        }
    }
    Ok(())
}
fn listed(dir: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        items => items?.collect(),
    }
}
fn read(path: &Path) -> io::Result<Vec<u8>> {
    match fs::metadata(path) {
        Ok(meta) if meta.len() > LARGE => Err(io::ErrorKind::FileTooLarge.into()),
        Ok(_) => fs::read(path),
        Err(e) => Err(e),
    }
}
/// A program that ends takes its file away, also at this moment.
fn gone<T: Default>(read: io::Result<T>) -> io::Result<T> {
    match read {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        read => read,
    }
}
/// The chats that Claude Code itself has open: it notes each in a small file.
fn running(dir: &Path, ids: &mut HashSet<String>) -> io::Result<()> {
    for item in listed(dir)? {
        let path = item.path();
        if path.extension().is_none_or(|end| end != "json") {
            continue;
        }
        let data = gone(read(&path))?;
        match json::parse(&data) {
            Some(v) if !v["sessionId"].text().is_empty() => {
                ids.extend(Some(v["sessionId"].text().to_owned()))
            }
            None if data.is_empty() && !path.exists() => {}
            _ => {
                // Half written, or left over from a crash long ago. Or Claude Code calls the
                // chat something else by now, and then nobody knows which ones it has open.
                let at = gone(path.metadata().and_then(|m| m.modified()).map(Some))?;
                if at.is_some_and(|at| at >= SystemTime::now() - NOTE) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
        }
    }
    Ok(())
}
/// The chats that a window of this computer has pinned or open, also one that was closed or
/// has not told it yet. Whatever its files look like: a chat that is named there stays.
fn windows(own: &Path, ids: &mut HashSet<String>) -> io::Result<()> {
    for item in listed(own)? {
        let name = item.file_name();
        let name = name.to_string_lossy();
        let theirs = name == "desktop.json" || name.starts_with("desktop-keep");
        if theirs && name.ends_with(".json") {
            match gone(read(&item.path())) {
                Ok(data) => ids.extend(named(&data)),
                // A window has put it away as unreadable and began a new one.
                Err(_) if name.starts_with("desktop-keep-aside") => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}
fn named(data: &[u8]) -> impl Iterator<Item = String> + '_ {
    let id = |part: &[u8]| {
        std::str::from_utf8(part)
            .ok()
            .filter(|id| chat_id(id))
            .map(str::to_owned)
    };
    // Looking at the first dash first makes it quick.
    data.windows(36)
        .filter(|part| part[8] == b'-')
        .filter_map(id)
}
