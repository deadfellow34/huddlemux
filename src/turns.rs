//! What the turns of the assistants changed, for a while after their program has ended. A chat
//! over SSH needs it: the program that ran the turn goes soon after it, and the connection can
//! break at any time. A window finds the turn again by its name, shows its lines and takes it
//! back with the same checks as one of its own.
//!
//! The old and the new content of the changed files lies in a folder that only the user can
//! open. It goes when it is old, or when there is too much of it.
use crate::{
    git::snapshot::{Attempt, FileChange, Kind, Link, Snapshot, Store, history},
    json::{self, Value, quote},
    model::safe_id,
    remote::random_code,
    system, time,
};
mod back;
pub use back::{Done, Plan, Row, Shown, Stay};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, Weak},
    time::SystemTime,
};

const DAY: i64 = 86_400;
/// How long a turn stays, how many of them, and the bytes of all together.
const DAYS: i64 = 14;
const TURNS: usize = if cfg!(test) { 6 } else { 400 };
const BYTES: u64 = 512 * 1024 * 1024;
/// As many files of a turn are written down. One with more is never kept to be taken back.
const ROWS: usize = 5_000;
const ABOUT: &str = "turn.json";
const FILES: &str = "files";
/// Stands in the place of a number of lines that nobody knows.
const UNKNOWN: &str = "null";
const GONE: &str = "Bu turun değişiklik kaydı artık yok. Eski kayıtlar bir süre sonra silinir.";
fn unwritten(e: impl std::fmt::Display) -> String {
    format!("Değişiklik kaydı yazılamadı. Disk alanını denetle. {e}")
}

/// One turn of a chat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub id: String,
    /// The folder of the chat.
    pub dir: PathBuf,
    /// The program of the assistant and its name for the chat. Empty for a return.
    pub provider: String,
    pub session: String,
    pub began: i64,
    pub ended: i64,
    pub files: Vec<FileChange>,
    /// Why nobody knows what changed.
    pub unknown: String,
    /// The content is there, so it can be shown and taken back.
    pub kept: bool,
    /// Files whose change was taken back, by their path.
    pub back: BTreeSet<String>,
    /// A return took these files of these turns back. Undoing it brings them back again.
    pub of: Vec<(String, Vec<String>)>,
}
pub fn letter(kind: Kind) -> &'static str {
    match kind {
        Kind::Created => "C",
        Kind::Modified => "M",
        Kind::Deleted => "D",
        Kind::Renamed => "R",
    }
}
pub fn kind(letter: &str) -> Option<Kind> {
    Some(match letter {
        "C" => Kind::Created,
        "M" => Kind::Modified,
        "D" => Kind::Deleted,
        "R" => Kind::Renamed,
        _ => return None,
    })
}
fn names(all: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let all = all.into_iter().map(|name| quote(name.as_ref()));
    format!("[{}]", all.collect::<Vec<_>>().join(","))
}
fn texts(v: &Value<'_>) -> Vec<String> {
    v.items().iter().map(|v| v.text().to_owned()).collect()
}
/// A file in a list: its kind, its path, the old one, and the lines that came and went.
pub fn write_file(f: &FileChange) -> String {
    let lines = |n: Option<usize>| n.map_or(UNKNOWN.to_owned(), |n| n.to_string());
    format!(
        r#"["{}",{},{},{},{}]"#,
        letter(f.kind),
        quote(&f.path),
        quote(f.from.as_deref().unwrap_or_default()),
        lines(f.added),
        lines(f.removed)
    )
}
pub fn read_file(v: &Value<'_>) -> Option<FileChange> {
    let [k, path, from, added, removed] = v.items() else {
        return None;
    };
    Some(FileChange {
        kind: kind(k.text())?,
        path: path.text().to_owned(),
        from: Some(from.text().to_owned()).filter(|from| !from.is_empty()),
        added: added.number(),
        removed: removed.number(),
    })
}
impl Turn {
    /// `most`: so many files at most. A window hears how many there are.
    pub fn encode(&self, most: usize) -> String {
        let files = self.files.iter().take(most).map(write_file);
        let of = self
            .of
            .iter()
            .map(|(id, paths)| format!("[{},{}]", quote(id), names(paths)));
        format!(
            r#"{{"id":{},"dir":{},"provider":{},"session":{},"began":{},"ended":{},"unknown":{},"kept":{},"count":{},"files":[{}],"back":{},"of":[{}]}}"#,
            quote(&self.id),
            quote(&self.dir.to_string_lossy()),
            quote(&self.provider),
            quote(&self.session),
            self.began,
            self.ended,
            quote(&self.unknown),
            self.kept,
            self.files.len(),
            files.collect::<Vec<_>>().join(","),
            names(&self.back),
            of.collect::<Vec<_>>().join(",")
        )
    }
    pub fn read(v: &Value<'_>) -> Option<Self> {
        let files = v["files"].items().iter().map(read_file);
        let of = v["of"].items().iter().filter_map(|one| {
            let [id, paths] = one.items() else {
                return None;
            };
            Some((id.text().to_owned(), texts(paths)))
        });
        Some(Self {
            id: v["id"].text().to_owned(),
            dir: v["dir"].text().into(),
            provider: v["provider"].text().to_owned(),
            session: v["session"].text().to_owned(),
            began: v["began"].number()?,
            ended: v["ended"].number()?,
            files: files.collect::<Option<_>>()?,
            unknown: v["unknown"].text().to_owned(),
            kept: v["kept"].yes(),
            back: texts(&v["back"]).into_iter().collect(),
            of: of.collect(),
        })
    }
    /// The change of these files was taken back, or made again.
    pub fn mark(&mut self, paths: &BTreeSet<String>, again: bool) {
        for path in paths {
            if again {
                self.back.remove(path);
            } else if self.files.iter().any(|f| f.path == *path) {
                self.back.insert(path.clone());
            }
        }
    }
    /// The names that a file of the turn has or had, for those whose change is back.
    pub fn names_back(&self) -> BTreeSet<String> {
        let back = self.files.iter().filter(|f| self.back.contains(&f.path));
        let both = back.flat_map(|f| f.from.iter().chain([&f.path]));
        both.cloned().collect()
    }
}

/// The records of this process. It is one for all chats, and goes with the last one who has it.
pub fn store() -> Result<Arc<Store>, String> {
    static STORE: Mutex<Weak<Store>> = Mutex::new(Weak::new());
    let mut known = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(store) = known.upgrade() {
        return Ok(store);
    }
    let store = Arc::new(Store::open(&system::own()?.join("turns"))?);
    *known = Arc::downgrade(&store);
    Ok(store)
}

/// Where the turns lie, each in a folder of its own.
#[derive(Clone, Debug)]
pub struct Shelf(PathBuf);
impl Shelf {
    pub fn own() -> Result<Self, String> {
        Ok(Self::of(&system::own()?))
    }
    /// In the folder of the program, or in one like it.
    pub fn of(home: &Path) -> Self {
        Self(home.join("turns-kept"))
    }
    fn place(&self, id: &str) -> Option<PathBuf> {
        safe_id(id).then(|| self.0.join(id))
    }
    fn read(place: &Path) -> Option<Turn> {
        let data = fs::read(place.join(ABOUT)).ok()?;
        let turn = Turn::read(&json::parse(&data)?)?;
        let own = place.file_name()?.to_str()? == turn.id;
        own.then_some(turn)
    }
    /// Whether a turn has come to the shelf.
    pub fn has(&self, id: &str) -> bool {
        self.place(id)
            .is_some_and(|place| place.join(ABOUT).is_file())
    }
    /// A turn of the project in `dir`, by its name.
    pub fn find(&self, id: &str, dir: &Path) -> Result<Turn, String> {
        let turn = self.place(id).and_then(|place| Self::read(&place));
        turn.filter(|turn| turn.dir == dir)
            .ok_or_else(|| GONE.into())
    }
    /// The folders of all turns, the newest first: the name begins with the time.
    fn places(&self) -> Vec<PathBuf> {
        let all = fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut all: Vec<_> = all.map(|one| one.path()).filter(|p| p.is_dir()).collect();
        all.sort_unstable_by(|a, b| b.cmp(a));
        all
    }
    /// The last turns of a chat, the newest first.
    pub fn list(&self, dir: &Path, (provider, session): (&str, &str), most: usize) -> Vec<Turn> {
        let own = |t: &Turn| t.dir == dir && t.provider == provider && t.session == session;
        let all = self
            .places()
            .into_iter()
            .filter_map(|place| Self::read(&place));
        all.filter(own).take(most).collect()
    }
    /// Both ends of a turn again.
    pub fn recall(&self, store: &Store, turn: &Turn) -> Result<(Snapshot, Snapshot), String> {
        let place = self.place(&turn.id).filter(|_| turn.kept).ok_or(GONE)?;
        store.recall(&place.join(FILES), &turn.dir)
    }
    /// Puts the content of a turn on the shelf.
    pub fn keep(
        &self,
        store: &Store,
        turn: &Turn,
        ends: (&Snapshot, &Snapshot),
    ) -> Result<(), String> {
        let place = self.place(&turn.id).ok_or(GONE)?;
        system::private(&place).map_err(unwritten)?;
        store.keep(ends.0, ends.1, &place.join(FILES))
    }
    /// Writes down what is known about a turn. Its content is there already.
    pub fn write(&self, turn: &Turn) -> Result<(), String> {
        let place = self.place(&turn.id).ok_or(GONE)?;
        system::private(&place).map_err(unwritten)?;
        let text = turn.encode(ROWS);
        system::atomic(&place.join(ABOUT), text.as_bytes()).map_err(unwritten)
    }
    /// The same as [`Turn::mark`] for a turn on the shelf. One that is gone by now needs no mark,
    /// and one without it is no danger: a look at it finds that the files are not as it left them.
    pub fn mark(&self, id: &str, dir: &Path, paths: &BTreeSet<String>, again: bool) {
        if let Ok(mut turn) = self.find(id, dir) {
            turn.mark(paths, again);
            let _ = self.write(&turn);
        }
    }
    /// Takes the old ones away, and what is too much.
    fn tidy(&self, now: i64) {
        let mut bytes = 0;
        for (n, place) in self.places().into_iter().enumerate() {
            let name = place.file_name().unwrap_or_default().to_string_lossy();
            let began = name.split('-').next().unwrap_or_default();
            let began = i64::from_str_radix(began, 16).unwrap_or(0) / 1000;
            bytes += size(&place);
            if n >= TURNS || began < now - DAYS * DAY || bytes > BYTES && n > 0 {
                let _ = fs::remove_dir_all(&place);
            }
        }
    }
}
fn size(place: &Path) -> u64 {
    let rows = fs::read_dir(place).into_iter().flatten().flatten();
    let sizes = rows.map(|row| match row.metadata() {
        Ok(meta) if meta.is_dir() => size(&row.path()),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    });
    sizes.sum()
}

/// The folder of a chat around one turn.
pub struct Watch {
    shelf: Shelf,
    store: Option<Arc<Store>>,
    before: Result<Snapshot, String>,
    after: Option<Result<Snapshot, String>>,
    turn: Turn,
}
/// The files as they are now, or why they cannot be recorded.
fn shot(store: &Store, dir: &Path) -> Result<Snapshot, String> {
    match store.attempt(dir)? {
        Attempt::Taken(shot) => Ok(shot),
        Attempt::Skipped(why) => Err(why.message().into()),
    }
}
/// A name for a turn that begins now. The time in front, in milliseconds, puts them in order.
fn name() -> Result<String, String> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let now = now.map_err(|e| e.to_string())?.as_millis();
    Ok(format!("{now:012x}-{}", random_code()?))
}
impl Watch {
    /// Records the folder before a turn. This runs Git and waits for it. None when this
    /// computer cannot keep anything.
    pub fn begin(dir: &Path) -> Option<Self> {
        Self::with(Shelf::own().ok()?, store(), dir)
    }
    pub fn with(shelf: Shelf, store: Result<Arc<Store>, String>, dir: &Path) -> Option<Self> {
        let began = time::now();
        let before = store.as_ref().map_err(String::clone);
        Some(Self {
            before: before.and_then(|store| shot(store, dir)),
            store: store.ok(),
            shelf,
            after: None,
            turn: Turn {
                id: name().ok()?,
                dir: dir.to_owned(),
                began,
                ..Turn::default()
            },
        })
    }
    /// How the turn will be found on the shelf, some time after its end.
    pub fn id(&self) -> &str {
        &self.turn.id
    }
    /// The turn has ended. Nothing may write between this and the next turn.
    pub fn stop(&mut self) {
        self.turn.ended = time::now();
        if let (Ok(_), Some(store)) = (&self.before, &self.store) {
            self.after = Some(shot(store, &self.turn.dir))
        }
    }
    /// For the history that the user keeps of the project, if any. A window looks at that as
    /// soon as the answer is there.
    pub fn archive(&self) -> Result<(), String> {
        let dir = &self.turn.dir;
        let (Ok(before), Some(Ok(after)), Some(store)) = (&self.before, &self.after, &self.store)
        else {
            return Ok(());
        };
        if !history::enabled(dir).unwrap_or(false) {
            return Ok(());
        }
        let count = store.changes(before, after)?.len();
        store.archive_turn(dir, before, after, count)
    }
    /// Puts the turn on the shelf. Gives it, and both ends of it if they are known.
    pub fn end(mut self, provider: &str, session: &str) -> (Turn, Option<(Snapshot, Snapshot)>) {
        if self.after.is_none() {
            self.stop()
        }
        let mut turn = self.turn;
        provider.clone_into(&mut turn.provider);
        session.clone_into(&mut turn.session);
        let after = self.before.and_then(|before| {
            let store = self.store.as_deref().ok_or(GONE)?;
            let after = self.after.ok_or(GONE)??;
            Ok((store.changes(&before, &after)?, store, before, after))
        });
        let mut ends = None;
        match after {
            Err(why) => turn.unknown = why,
            Ok((files, store, before, after)) => {
                turn.files = files;
                turn.kept = !turn.files.is_empty()
                    && self.shelf.keep(store, &turn, (&before, &after)).is_ok();
                ends = Some((before, after))
            }
        }
        // Whoever waits for it hears after a while that there is none.
        let _ = self.shelf.write(&turn);
        self.shelf.tidy(turn.ended);
        (turn, ends)
    }
}

#[cfg(test)]
mod tests;
