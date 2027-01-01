//! The archive of old chats: each one packed in a file of its own beside a card that tells
//! what the list shows of it. For reading, a pack is opened into a copy. When the chat goes
//! on, it is put back to where Claude Code looks for it.
use super::{
    card::Card,
    gzip::Gzip,
    inflate::Gunzip,
    mend::{Waiting, begins, broken, busy},
    place::{self, File, Files, Spot, chat_id},
    tar::{Reader, Writer},
};
use crate::{model::Provider, parse, system, time};
use std::{
    fs,
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const DIR: &str = "old-chats";
/// In a reading copy: which pack it is of. Its time tells when somebody last looked.
const USED: &str = "used";
/// A copy that nobody has read for so long goes, the pack stays.
const IDLE: Duration = Duration::from_secs(2 * 86_400);
const PART: usize = 128 * 1024;

pub struct Vault(PathBuf);
impl Vault {
    /// The archive in this data folder for the chats of this folder of Claude Code.
    pub fn of(own: &Path, claude: &Path) -> Self {
        Self(own.join(format!("{DIR}{}", super::mark(claude))))
    }
    fn packs(&self) -> PathBuf {
        self.0.join("packs")
    }
    fn file(&self, id: &str, kind: &str) -> PathBuf {
        self.packs().join(format!("{id}.{kind}"))
    }
    pub fn pack_file(&self, id: &str) -> PathBuf {
        self.file(id, "tar.gz")
    }
    /// What each call has cost, as `cache` keeps it.
    pub fn calls_file(&self, id: &str) -> PathBuf {
        self.file(id, "idx")
    }
    fn copies(&self) -> PathBuf {
        self.0.join("open")
    }
    fn copy(&self, id: &str) -> PathBuf {
        self.copies().join(id)
    }
    /// Where the log of a chat stands when it is open for reading.
    pub fn log(&self, id: &str) -> PathBuf {
        self.copy(id).join(format!("{id}.jsonl"))
    }
    /// The chat to which a path of a reading copy belongs.
    pub fn chat<'a>(&self, path: &'a Path) -> Option<&'a str> {
        let mut parts = path.strip_prefix(self.copies()).ok()?.iter();
        parts.next()?.to_str().filter(|id| chat_id(id))
    }
    /// Who holds this may change packs, or take chats out of their place.
    pub fn lock(&self) -> io::Result<system::Lock> {
        system::private(&self.packs())?;
        system::lock(&self.0.join("lock"), true).map_err(io::Error::other)
    }
    /// Every card, with the file it stands in.
    pub fn list(&self) -> Vec<(String, fs::Metadata)> {
        let items = fs::read_dir(self.packs()).into_iter().flatten().flatten();
        let cards = items.filter_map(|item| {
            let name = item.file_name();
            let id = name.to_str()?.strip_suffix(".json")?;
            let meta = item.metadata().ok().filter(fs::Metadata::is_file)?;
            chat_id(id).then(|| (id.to_owned(), meta))
        });
        cards.collect()
    }
    /// Whether a chat is in the archive.
    pub fn has(&self, id: &str) -> bool {
        chat_id(id) && self.file(id, "json").is_file() && self.pack_file(id).is_file()
    }
    pub fn card(&self, id: &str) -> Option<Card> {
        if !chat_id(id) {
            return None;
        }
        let card = Card::parse(&fs::read(self.file(id, "json")).ok()?)?;
        // Without its pack it only says that there was one.
        (card.id == id && self.pack_file(id).is_file()).then_some(card)
    }

    /// Restoring the pack uses the sizes from its card. A successful
    /// comparison against the live files alone cannot validate those sizes.
    fn matches_card(&self, card: &Card, project: &str, files: &Files) -> bool {
        card.project == project
            && card.bytes == files.bytes()
            && card.log == files.log().map_or(0, |log| log.len)
            && card.stamp == stamp(files)
            && fs::symlink_metadata(self.pack_file(&card.id))
                .is_ok_and(|m| m.is_file() && m.len() == card.packed)
    }

    /// Recheck the published pack under the vault lock before relying on it as
    /// the only copy. Its size and modification time can survive corruption.
    pub(super) fn covers(&self, card: &Card, project: &str, spot: &Spot, files: &Files) -> bool {
        self.matches_card(card, project, files)
            && same(spot, files, &self.pack_file(&card.id)).is_ok()
    }

    /// Packs a chat, reads the pack again and compares it with every file. The chat itself
    /// stays where it is. Whoever calls this has the lock of the session. A pack that is
    /// there already is compared again if the chat is to go after this.
    pub fn pack(
        &self,
        spot: &Spot,
        project: &str,
        id: &str,
        goes: bool,
    ) -> io::Result<(Card, Files)> {
        let mut files = spot.files()?;
        if let Some(old) = self.card(id) {
            if old.project != project || old.stamp != stamp(&files) {
                files = self.merged(spot, project, &old)?
            }
            if old.stamp == stamp(&files) && self.has(id) {
                let sound = match goes {
                    true => same(spot, &files, &self.pack_file(id)),
                    false => Ok(()),
                };
                match sound {
                    Err(e) if broken(&e) => self.aside(id)?,
                    Ok(()) if !self.matches_card(&old, project, &files) => {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    sound => return sound.map(|()| (old, files)),
                }
            }
        } else if regular(&self.pack_file(id))?.is_some() {
            // Try to restore a missing card without replacing the pack.
            let card = self.write(spot, project, id, &files, None)?;
            return Ok((card, files));
        }
        system::private(&self.packs())?;
        let new = self.file(id, &fresh("tar.gz"));
        let done = self.write(spot, project, id, &files, Some(&new));
        if done.is_err() {
            let _ = fs::remove_file(&new);
        }
        done.map(|card| (card, files))
    }
    fn write(
        &self,
        spot: &Spot,
        project: &str,
        id: &str,
        files: &Files,
        new: Option<&Path>,
    ) -> io::Result<Card> {
        if let Some(new) = new {
            packed(spot, files, new)?;
            same(spot, files, new)?;
        }
        let logs = super::card::logs(spot, id, files)?;
        let _lock = self.lock()?;
        let pack = self.pack_file(id);
        let info = self.file(id, "json");
        let previous = regular(&pack)?;
        let size = match (new, &previous) {
            // An orphan may be the last copy of a different chat. Only an
            // exact match can replace a missing card, never an unreadable one.
            (None, Some(meta)) if regular(&info)?.is_none() => {
                same(spot, files, &pack)?;
                meta.len()
            }
            (Some(path), None) => path.metadata()?.len(),
            (Some(path), Some(_)) if self.card(id).is_some_and(|c| c.project == project) => {
                path.metadata()?.len()
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        // Somebody may have gone on with it meanwhile.
        if spot.files()? != *files {
            return Err(busy("Sohbet bu sırada değişti."));
        }
        // The stamp covers names, sizes and times. Different contents may
        // keep it. Leave open readers their files but retire the old mark
        // before publishing the pack or a recovered card.
        let copy = self.copy(id);
        if copy.is_symlink() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        gone(fs::remove_file(copy.join(USED)))?;
        let card = Card::new(&logs, project, files, stamp(files), size);
        let calls = self.calls_file(id);
        match crate::cache::save(&calls, (0..).zip(&logs)) {
            // Without it only the numbers of the chat are missing.
            Err(_) if calls.exists() => fs::remove_file(&calls)?,
            _ => {}
        }
        // On first publication the card alone cannot open a chat. Writing
        // it first prevents a failed card write from leaving an orphan.
        if let Some(new) = new
            && previous.is_some()
        {
            fs::rename(new, &pack)?;
        }
        system::atomic(&info, card.encode().as_bytes())?;
        if let Some(new) = new
            && previous.is_none()
        {
            fs::rename(new, &pack)?;
        }
        settled(&self.packs())?;
        if !self
            .card(id)
            .is_some_and(|saved| self.matches_card(&saved, project, files))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(card)
    }

    /// Takes a pack away with all that belongs to it. The card goes first: a pack without
    /// one is no chat, a card without a pack would be a chat that cannot be opened.
    pub fn forget(&self, id: &str) -> io::Result<()> {
        if !chat_id(id) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        for kind in ["json", "idx", "tar.gz"] {
            gone(fs::remove_file(self.file(id, kind)))?
        }
        gone(fs::remove_dir_all(self.copy(id)))
    }

    /// The log of a chat of the archive, opened for reading with all that lay beside it.
    pub fn open(&self, id: &str) -> io::Result<PathBuf> {
        let card = self.card(id).ok_or(io::ErrorKind::NotFound)?;
        let (copy, log) = (self.copy(id), self.log(id));
        let mark = copy.join(USED);
        let cached = |stamp: &str| {
            log.is_file() && fs::read_to_string(&mark).is_ok_and(|text| text == stamp)
        };
        if cached(&card.stamp.to_string()) {
            // Not at every look: a page of the chat may be read many times in a second.
            let old = mark.metadata().and_then(|m| m.modified()).ok();
            let old = old.and_then(|at| at.elapsed().ok());
            if old.is_some_and(|age| age.as_secs() <= 3600) {
                return Ok(log);
            }
        }
        // A refresh or extraction of the old pack must not put its mark
        // back after a replacement. Recheck both files after waiting.
        let _lock = self.lock()?;
        let card = self.card(id).ok_or(io::ErrorKind::NotFound)?;
        let stamp = card.stamp.to_string();
        if cached(&stamp) {
            fs::write(&mark, &stamp)?;
            return Ok(log);
        }
        system::private(&self.copies())?;
        let new = self.copies().join(fresh(id));
        system::private(&new)?;
        let done = unpack(&self.pack_file(id), card.bytes, &mut |item, from| {
            let to = place::inside(&new, id, &item.name).ok_or_else(foreign)?;
            system::private(to.parent().unwrap_or(&new))?;
            put(&to, item.at, from).map(drop)
        });
        let done = done.and_then(|()| {
            fs::write(new.join(USED), &stamp)?;
            gone(fs::remove_dir_all(&copy))?;
            fs::rename(&new, &copy)
        });
        if let Err(e) = done {
            let _ = fs::remove_dir_all(&new);
            return Err(e);
        }
        Ok(log)
    }

    /// The log of a chat of the archive as it is packed. None for one that is not in it, or
    /// that is open already.
    fn packed_log(&self, path: &Path) -> io::Result<Option<impl Read>> {
        let id = self.chat(path).filter(|id| path == self.log(id));
        let Some(id) = id.filter(|id| !path.is_file() && self.has(id)) else {
            return Ok(None);
        };
        let file = BufReader::with_capacity(PART, fs::File::open(self.pack_file(id))?);
        let mut tar = Reader::new(Gunzip::new(file));
        // The log stands first.
        let name = tar.file()?.map(|item| item.name);
        let own = name.is_some_and(|name| name == format!("{id}.jsonl"));
        Ok(own.then_some(tar))
    }
    /// The lines of a log at which `points` points, in their order, without opening a copy
    /// for it. True if these are all: only the last ones are kept.
    pub fn lines(
        &self,
        path: &Path,
        points: super::lines::Points<'_>,
        wanted: &dyn Fn() -> bool,
    ) -> io::Result<Option<(Vec<Vec<u8>>, bool)>> {
        let log = self.packed_log(path)?;
        log.map(|mut log| super::lines::pointed(&mut log, points, wanted))
            .transpose()
    }
    /// The last of these lines that `fits`, where the last ones alone did not have it.
    pub fn line(
        &self,
        path: &Path,
        points: super::lines::Points<'_>,
        wanted: &dyn Fn() -> bool,
        fits: &mut dyn FnMut(&[u8]) -> bool,
    ) -> io::Result<Option<Vec<u8>>> {
        let Some(mut log) = self.packed_log(path)? else {
            return Ok(None);
        };
        super::lines::fitting(&mut log, points, wanted, fits)
    }
    /// Puts a chat back to where Claude Code looks for it, and gives its log. None when it
    /// is not in the archive. What stands there already is never written over.
    pub fn back(&self, projects: &Path, id: &str) -> io::Result<Option<PathBuf>> {
        if self.card(id).is_none() {
            return Ok(None);
        }
        let _lock = self.lock()?;
        let Some(card) = self.card(id) else {
            return Ok(None);
        };
        if place::one_name(&card.project) {
            fs::create_dir_all(projects.join(&card.project))?
        }
        let spot = Spot::new(projects, &card.project, id).ok_or_else(foreign)?;
        spot.sweep_up(LEFT)?;
        let log = spot.log();
        if there(&log) {
            // It was packed before its time, and goes on in its place. As long as something
            // is only in the pack, that stays too.
            if self.merge(&spot, &card).is_ok() {
                self.forget(id)?
            }
            return Ok(Some(log));
        }
        let now = time::seconds(SystemTime::now()).max(0) as u64;
        // First all of it under other names. Only a pack that is sound to its end counts.
        let mut waiting = Waiting::default();
        let (ending, mut all) = (fresh("back"), true);
        let done = unpack(&self.pack_file(id), card.bytes, &mut |item, from| {
            let to = spot.at(&item.name).ok_or_else(foreign)?;
            if there(&to) {
                all &= begins(&to, from)?;
                return io::copy(from, &mut io::sink()).map(drop);
            }
            spot.way(&to)?;
            // As if it was used today, or Claude Code would delete it at its next start.
            waiting.add(to, &ending, now, from)
        });
        let done = done.and_then(|()| waiting.has(&log).then_some(()).ok_or_else(foreign));
        // The log comes last: with it the chat is there again.
        waiting.settle(done, &log)?;
        settled(spot.dir())?;
        // A file that stood there and is another one is in the pack only.
        if all {
            self.forget(id)?
        }
        Ok(Some(log))
    }

    /// Removes copies that nobody reads any more, and what an interrupted run has left.
    pub fn tidy(&self) {
        let old = |path: &Path| {
            let at = path.metadata().and_then(|m| m.modified()).ok();
            at.and_then(|at| at.elapsed().ok())
                .is_some_and(|a| a > IDLE)
        };
        for item in fs::read_dir(self.copies()).into_iter().flatten().flatten() {
            let path = item.path();
            let mark = path.join(USED);
            if old(if mark.is_file() { &mark } else { &path }) {
                let _ = fs::remove_dir_all(path);
            }
        }
        for item in fs::read_dir(self.packs()).into_iter().flatten().flatten() {
            let name = item.file_name();
            let left = name.to_str().is_some_and(|name| name.contains(".tmp-"));
            if left && old(&item.path()) {
                let _ = fs::remove_file(item.path());
            }
        }
    }
}

/// Only a missing path is safe to treat as absent when publishing a backup.
fn regular(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta)),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
/// Whether something has this name, a broken link too.
pub(super) fn there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}
pub(super) fn foreign() -> io::Error {
    io::Error::other("Arşivdeki bir dosya bu sohbete ait değil.")
}
fn gone(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}
pub(super) fn fresh(name: &str) -> String {
    let nth = crate::cache::hash((SystemTime::now(), std::process::id(), name));
    format!("{name}.tmp-{nth:x}")
}
/// The names in a folder are safe from a power cut, too. Windows does that by itself.
fn settled(dir: &Path) -> io::Result<()> {
    if cfg!(unix) {
        fs::File::open(dir)?.sync_all()?
    }
    Ok(())
}
/// In the name of a file that waits to be put back.
const LEFT: &str = ".back.tmp-";
pub(super) fn stamp(files: &Files) -> u64 {
    let all = files.0.iter().map(|f| (&f.name, f.len, f.at));
    crate::cache::hash(all.collect::<Vec<_>>())
}
fn packed(spot: &Spot, files: &Files, to: &Path) -> io::Result<()> {
    let mut new = fs::OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let mut tar = Writer::new(Gzip::new(BufWriter::new(new.open(to)?))?);
    // The log first: a search needs nothing else of the pack.
    for file in files.0.iter().rev() {
        let mut from = opened(spot, file)?;
        let at = time::seconds(file.at).max(0) as u64;
        tar.add(&file.name, file.len, at, &mut from)?
    }
    let out = tar.finish()?.finish()?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()
}
fn opened(spot: &Spot, file: &File) -> io::Result<fs::File> {
    fs::File::open(spot.at(&file.name).ok_or_else(foreign)?)
}
/// Whether the pack gives back every byte of every file, and no others.
fn same(spot: &Spot, files: &Files, pack: &Path) -> io::Result<()> {
    let wrong = || {
        let why = "Arşiv dosyası sohbetle aynı çıkmadı.";
        io::Error::new(io::ErrorKind::InvalidData, why)
    };
    let mut left = files.0.iter().rev();
    unpack(pack, files.bytes(), &mut |item, from| {
        let file = left.next().ok_or_else(wrong)?;
        if (item.name.as_str(), item.len) != (file.name.as_str(), file.len) {
            return Err(wrong());
        }
        let mut live = opened(spot, file)?;
        let (mut a, mut b) = (vec![0; PART], vec![0; PART]);
        loop {
            let n = from.read(&mut a)?;
            if n == 0 {
                return Ok(());
            }
            live.read_exact(&mut b[..n])?;
            if a[..n] != b[..n] {
                return Err(wrong());
            }
        }
    })?;
    left.next().map_or(Ok(()), |_| Err(wrong()))
}
type Visit<'a> = dyn FnMut(&super::tar::Item, &mut dyn Read) -> io::Result<()> + 'a;
/// Goes through a pack to its end, where its sum is compared. It holds no more than `most`
/// bytes, or it is not what its card says.
pub(super) fn unpack(pack: &Path, most: u64, visit: &mut Visit<'_>) -> io::Result<()> {
    let mut left = most;
    let file = BufReader::with_capacity(PART, fs::File::open(pack)?);
    let mut tar = Reader::new(Gunzip::new(file));
    while let Some(item) = tar.file()? {
        let rest = left.checked_sub(item.len);
        left = rest.ok_or(io::ErrorKind::InvalidData)?;
        visit(&item, &mut tar)?
    }
    Ok(())
}
pub(super) fn put(to: &Path, at: u64, from: &mut dyn Read) -> io::Result<fs::File> {
    let mut new = fs::OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let mut out = BufWriter::new(new.open(to)?);
    io::copy(from, &mut out)?;
    out.flush()?;
    let file = out.into_inner().map_err(|e| e.into_error())?;
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(at))?;
    Ok(file)
}
/// The provider whose chats are kept here.
pub const OF: Provider = Provider::Claude;
/// Reads the log of a chat or of one of its sub-agents for the card.
pub(super) fn log(path: &Path, at: SystemTime, of: Option<&str>) -> io::Result<crate::model::Log> {
    parse::read(path, OF, time::seconds(at), of, None, false)
}
