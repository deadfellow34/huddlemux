//! Turns on their own. Of the files of a folder before and after a turn only those stay that
//! differ, with their old and their new content. Such a pair of snapshots shows the same
//! changes and goes the same way back as the whole one, so that
//!
//! - it can be kept on disk and read again by another process ([`Store::keep`],
//!   [`Store::recall`]): over SSH the program of a turn ends soon after it;
//! - several turns become one ([`Store::chain`]), to take all of them back at once.
use super::{
    Inner, MIB, Snapshot, Store,
    age::Moment,
    compare::{Entries, TIME},
    disk::Modes,
    index::{self, Entry},
    place::Place,
    record::Record,
    site::Site,
};
use crate::{
    json::{self, Value, quote},
    system,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

/// What the old and the new content of a turn on disk may take, and its files.
const MOST: u64 = if cfg!(test) { 4096 } else { 64 * MIB };
const FILES: usize = 5_000;
const ABOUT: &str = "about.json";
const LOST: &str = "Bu turun değişiklik kaydı okunamadı.";
const ELSEWHERE: &str = "Bu kayıt başka bir klasöre ait.";
const LARGE: &str = "Bu turda değişenler çok büyük olduğu için saklanmadı.";
fn unwritten(e: std::io::Error) -> String {
    format!("Değişiklik kaydı yazılamadı. Disk alanını denetle. {e}")
}

/// The changed files at one end of a turn.
#[derive(Clone, Debug)]
struct Side {
    at: Moment,
    files: Entries,
    /// See [`Record::opaque`].
    opaque: Entries,
    modes: Modes,
}
impl Side {
    fn of(record: &Record) -> Self {
        Self {
            at: record.at,
            files: Entries::new(),
            opaque: Entries::new(),
            modes: Modes::new(),
        }
    }
    /// Takes a file over from another end, or that there was none.
    fn take(&mut self, path: &[u8], from: &Side) {
        self.files.remove(path);
        self.opaque.remove(path);
        self.modes.remove(path);
        let own = |all: &Entries| Some((path.to_vec(), all.get(path)?.clone()));
        self.files.extend(own(&from.files));
        self.opaque.extend(own(&from.opaque));
        let mode = from.modes.get(path);
        self.modes.extend(mode.map(|mode| (path.to_vec(), *mode)));
    }
}
/// Only what a turn, or some of them, changed.
struct Slim {
    root: PathBuf,
    prefix: Vec<u8>,
    sha256: bool,
    old: Side,
    new: Side,
    /// Where the content of a file lies that the user's repository may not have.
    blobs: BTreeMap<String, PathBuf>,
}
impl Slim {
    fn paths(&self) -> BTreeSet<Vec<u8>> {
        let both = [&self.old, &self.new];
        both.iter().flat_map(|s| s.files.keys()).cloned().collect()
    }
    fn leave(&mut self, path: &[u8]) {
        for side in [&mut self.old, &mut self.new] {
            side.files.remove(path);
            side.opaque.remove(path);
            side.modes.remove(path);
        }
    }
    /// Goes on with the next turn. Gives the files that somebody changed between the two.
    fn then(&mut self, next: Slim) -> Vec<String> {
        let known = self.paths();
        let mut between = Vec::new();
        for path in next.paths() {
            if !known.contains(&path) {
                self.old.take(&path, &next.old)
            } else {
                let same = match (self.new.files.get(&path), next.old.files.get(&path)) {
                    (Some(a), Some(b)) => a.same(b),
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    between.push(String::from_utf8_lossy(&path).into_owned())
                }
            }
            self.new.take(&path, &next.new)
        }
        self.new.at = next.new.at;
        self.blobs.extend(next.blobs);
        between
    }
    fn write(&self, to: &Path) -> Result<(), String> {
        let root = self.root.to_str().ok_or(LOST)?;
        let prefix = std::str::from_utf8(&self.prefix).map_err(|_| LOST)?;
        let about = format!(
            r#"{{"v":1,"root":{},"prefix":{},"sha256":{},"old":{},"new":{}}}"#,
            quote(root),
            quote(prefix),
            self.sha256,
            self.old.at.write(),
            self.new.at.write()
        );
        system::private(&to.join("objects")).map_err(unwritten)?;
        for (name, side) in [("old", &self.old), ("new", &self.new)] {
            let modes = side.modes.iter();
            // A file that is there has an entry, and that carries the bits as well.
            let modes = modes.filter_map(|(path, mode)| {
                let entry = side.files.get(path)?.clone();
                Some((
                    path.clone(),
                    Entry {
                        mode: *mode,
                        ..entry
                    },
                ))
            });
            for (end, rows) in [
                ("files", &side.files),
                ("opaque", &side.opaque),
                ("modes", &modes.collect()),
            ] {
                let data = index::write(rows, self.sha256);
                fs::write(to.join(format!("{name}.{end}")), data).map_err(unwritten)?
            }
        }
        for (id, from) in &self.blobs {
            fs::copy(from, to.join("objects").join(id)).map_err(unwritten)?;
        }
        fs::write(to.join(ABOUT), about).map_err(unwritten)
    }
    fn read(from: &Path) -> Option<Self> {
        let data = fs::read(from.join(ABOUT)).ok()?;
        let v = json::parse(&data)?;
        if v["v"].number() != Some(1) {
            return None;
        }
        let sha256 = v["sha256"].yes();
        let rows = |name: &str| -> Option<Entries> {
            let data = fs::read(from.join(name)).ok()?;
            let rows = index::parse(&data, sha256)?.rows;
            Some(rows.into_iter().map(|row| (row.path, row.entry)).collect())
        };
        let side = |name: &str| {
            let modes = rows(&format!("{name}.modes"))?;
            Some(Side {
                at: Moment::read(&v[name])?,
                files: rows(&format!("{name}.files"))?,
                opaque: rows(&format!("{name}.opaque"))?,
                modes: modes.into_iter().map(|(p, e)| (p, e.mode)).collect(),
            })
        };
        let objects = fs::read_dir(from.join("objects")).ok()?.flatten();
        let blobs =
            objects.filter_map(|one| Some((one.file_name().into_string().ok()?, one.path())));
        Some(Self {
            root: v["root"].text().into(),
            prefix: v["prefix"].text().into(),
            sha256,
            old: side("old")?,
            new: side("new")?,
            blobs: blobs.filter(|(id, _)| named(id)).collect(),
        })
    }
}
/// The name of an object, which becomes that of a file.
fn named(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn loose(objects: &Path, id: &str) -> PathBuf {
    objects.join(&id[..2]).join(&id[2..])
}

impl Inner {
    fn slim(&self, before: &Snapshot, after: &Snapshot) -> Result<Slim, String> {
        let compared = self.compare(before, after)?;
        let (old, new) = self.pair(before, after)?;
        let mut slim = Slim {
            root: old.site.root.clone(),
            prefix: old.site.prefix.clone(),
            sha256: old.site.settings.sha256,
            old: Side::of(old),
            new: Side::of(new),
            blobs: BTreeMap::new(),
        };
        let places = [old.place.objects(), new.place.objects()];
        for (path, pair) in &compared.pairs {
            for (side, record, entry) in [
                (&mut slim.old, old, &pair.old),
                (&mut slim.new, new, &pair.new),
            ] {
                let Some(entry) = entry else { continue };
                let own = || (path.clone(), entry.clone());
                side.files.extend([own()]);
                if record.opaque.contains_key(path) {
                    side.opaque.extend([own()])
                }
                let mode = record.modes.get(path);
                side.modes.extend(mode.map(|mode| (path.clone(), *mode)));
                // What is not here is in the user's repository, or nowhere.
                let id = entry.id.to_string();
                let from = places.iter().map(|p| loose(p, &id)).find(|p| p.is_file());
                slim.blobs.extend(from.map(|from| (id, from)))
            }
        }
        Ok(slim)
    }
    /// A pair of snapshots in this store again.
    fn raise(&self, dir: &Path, slim: Slim) -> Result<(Snapshot, Snapshot), String> {
        let dir = std::path::absolute(dir).map_err(|_| ELSEWHERE)?;
        let site = Site::locate(&dir, &self.env, Instant::now() + TIME).map_err(|e| e.text())?;
        let same = site.root == slim.root && site.prefix == slim.prefix;
        if !same || site.settings.sha256 != slim.sha256 {
            return Err(ELSEWHERE.into());
        }
        let place = self.place(slim.sha256).map_err(|e| e.text())?;
        let ruled = place.copy_rules(&site, b"", self.number());
        ruled.map_err(|e| e.text())?;
        for (id, from) in &slim.blobs {
            let to = loose(&place.objects(), id);
            to.parent()
                .map(fs::create_dir_all)
                .transpose()
                .map_err(unwritten)?;
            place.grow(fs::copy(from, to).map_err(unwritten)?)
        }
        let old = self.record(slim.old, &place, &site)?;
        Ok((old, self.record(slim.new, &place, &site)?))
    }
    fn record(&self, side: Side, place: &Arc<Place>, site: &Site) -> Result<Snapshot, String> {
        let whole = |(path, entry)| ([&site.prefix[..], path].concat(), Entry::clone(entry));
        let rows: Entries = side
            .files
            .iter()
            .map(|(p, e)| whole((p.as_slice(), e)))
            .collect();
        let file = self.index(place);
        fs::write(&file.path, index::write(&rows, site.settings.sha256)).map_err(unwritten)?;
        Ok(Snapshot(Arc::new(Record::alone(
            (self.number(), self.id),
            (site.clone(), side.at),
            (place.clone(), file),
            (side.modes, side.opaque),
        ))))
    }
}

/// A turn for a [`Chain`], and the names of the files in it that do not count.
pub type Link = ((Snapshot, Snapshot), BTreeSet<String>);
/// Some turns as one.
pub struct Chain {
    pub before: Snapshot,
    pub after: Snapshot,
    /// Files that somebody changed between two of them. That goes too when all of them go.
    pub between: Vec<String>,
}
impl Store {
    /// Keeps what a turn changed in a new folder. Nothing stays when that fails.
    pub fn keep(&self, before: &Snapshot, after: &Snapshot, to: &Path) -> Result<(), String> {
        let slim = self.0.slim(before, after)?;
        let sizes = slim.blobs.values().filter_map(|from| from.metadata().ok());
        if sizes.map(|m| m.len()).sum::<u64>() > MOST || slim.paths().len() > FILES {
            return Err(LARGE.into());
        }
        system::private(to).map_err(unwritten)?;
        slim.write(to).inspect_err(|_| {
            let _ = fs::remove_dir_all(to);
        })
    }
    /// The turn in this folder again, for the project in `dir`.
    pub fn recall(&self, from: &Path, dir: &Path) -> Result<(Snapshot, Snapshot), String> {
        self.0.raise(dir, Slim::read(from).ok_or(LOST)?)
    }
    /// All of these turns as one, the first one first. They are of the same folder. With each of
    /// them come the files whose change was taken back already: that is none any more.
    pub fn chain(&self, dir: &Path, turns: &[Link]) -> Result<Chain, String> {
        let mut turns = turns.iter().map(|((before, after), back)| {
            let mut slim = self.0.slim(before, after)?;
            back.iter().for_each(|path| slim.leave(path.as_bytes()));
            Ok::<_, String>(slim)
        });
        let mut all = turns.next().ok_or(LOST)??;
        let mut between = BTreeSet::new();
        for next in turns {
            between.extend(all.then(next?))
        }
        let (before, after) = self.0.raise(dir, all)?;
        // One that the last turn put back as it was does not change any more.
        let changed = self.0.compare(&before, &after)?;
        between.retain(|path| changed.files.iter().any(|f| f.path == *path));
        Ok(Chain {
            before,
            after,
            between: between.into_iter().collect(),
        })
    }
}

impl Moment {
    fn write(&self) -> String {
        let since = self.time.duration_since(std::time::UNIX_EPOCH);
        let since = since.unwrap_or_default();
        let (disk, last) = self.numbers();
        // Numbers of files can be longer than a number in JSON.
        format!(
            r#"["{}","{}","{disk}","{last}"]"#,
            since.as_secs(),
            since.subsec_nanos()
        )
    }
    fn read(v: &Value<'_>) -> Option<Self> {
        let number = |i: usize| v.items().get(i)?.text().parse::<u64>().ok();
        let since = std::time::Duration::new(number(0)?, u32::try_from(number(1)?).ok()?);
        let time = std::time::UNIX_EPOCH.checked_add(since)?;
        Some(Self::with(time, (number(2)?, number(3)?)))
    }
}
