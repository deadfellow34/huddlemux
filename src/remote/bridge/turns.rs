//! What the turns of a chat changed, for a window: which files, their lines, and the way back.
//! The worker of the chat puts each turn on the shelf (`crate::turns`), so all of this works
//! as well when the turn ran in a process of its own, or over a connection that broke.
//!
//! A way back is looked at first. The window gets what would happen and a word for it, and
//! only with this word, the write permission and nobody at work the files are written.
use super::{BAD, READ_ONLY, Value, fetch, quote, random_code};
use crate::{
    checkpoint::{AT_WORK, COMING, Checkpoint},
    connection::Connection,
    git::snapshot::{FileChange, Snapshot, Store},
    model::safe_id,
    system, time,
    turns::{self, Done, Plan, Shelf, Turn},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// The operation, and the word in the answer to hello.
pub const FEATURE: &str = "turn-files-v1";
/// Files of a turn that are told, and all of a list together.
const FILES: usize = 2_000;
const ROWS: usize = 8_000;
/// Turns in a list, and those that go back at once.
const TURNS: usize = 60;
const SEVERAL: usize = 400;
/// Bytes of an answer with files. Its frame takes 4 MB with all signs.
const ROOM: usize = 3 * 1024 * 1024;
/// A file with more changed lines than this is nothing to read in a window.
const PATCH: usize = 1_500_000;
/// So long a window waits for the record of a turn that has just ended.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 60 });
/// So long the end of the program waits for files that are being written.
const LONGEST: Duration = Duration::from_secs(120);
const LATE: &str = "Bu turda değişen dosyalar kaydedilemedi.";
const OLD: &str = "Bu soru eskidi. Yeniden dene.";
const LONG: &str = "Bu dosyanın farkı çok uzun, burada gösterilemiyor.";
const HIDDEN: &str = "Anahtar dosyası olduğu için satırları gösterilmiyor.";

type Ends = (Snapshot, Snapshot);
type Work = Box<dyn FnOnce() -> Result<String, String> + Send>;
/// What one connection has looked at last.
#[derive(Default)]
struct Kept {
    /// Where the turns lie, if not in the folder of this program.
    home: Option<PathBuf>,
    store: Option<Arc<Store>>,
    ends: Option<(String, Ends)>,
    plan: Option<(String, Plan, bool)>,
}
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Kept>>);
#[derive(Default)]
pub struct Turns {
    kept: Shared,
    /// Files are being written now.
    writes: Arc<AtomicUsize>,
}
/// The program ends with the connection. It would leave half of the files as they were.
impl Drop for Turns {
    fn drop(&mut self) {
        let until = Instant::now() + LONGEST;
        while self.writes.load(Ordering::Acquire) > 0 && Instant::now() < until {
            thread::sleep(Duration::from_millis(20))
        }
    }
}
/// Counts as long as it is there.
struct Writes(Arc<AtomicUsize>);
impl Writes {
    fn begin(all: &Arc<AtomicUsize>) -> Self {
        all.fetch_add(1, Ordering::AcqRel);
        Self(all.clone())
    }
}
impl Drop for Writes {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn id(v: &Value<'_>) -> Result<String, String> {
    let id = v.text();
    let fits = id.len() <= 64 && safe_id(id);
    fits.then(|| id.to_owned()).ok_or_else(|| BAD.into())
}
/// A path as it stands in a turn. It is only compared with those of the turn.
fn path(v: &Value<'_>) -> Result<Option<String>, String> {
    match v.text() {
        path if path.len() > 4096 => Err(BAD.into()),
        path => Ok(Some(path.to_owned()).filter(|path| !path.is_empty())),
    }
}
/// The turn as soon as its worker has put it on the shelf.
fn show(shelf: &Shelf, dir: &Path, id: &str) -> Result<String, String> {
    let until = Instant::now() + PATIENCE;
    while !shelf.has(id) {
        if Instant::now() > until {
            return Err(LATE.into());
        }
        thread::sleep(Duration::from_millis(40))
    }
    Ok(shelf.find(id, dir)?.encode(FILES))
}
fn list(shelf: &Shelf, dir: &Path, chat: (&str, &str)) -> String {
    let (mut room, mut bytes) = (ROWS, 0);
    let mut all = Vec::new();
    for turn in shelf.list(dir, chat, TURNS) {
        let files = turn.files.len().min(FILES);
        if files > room {
            break;
        }
        room -= files;
        let turn = turn.encode(FILES);
        bytes += turn.len();
        if bytes > ROOM {
            break;
        }
        all.push(turn)
    }
    format!(r#"{{"now":{},"turns":[{}]}}"#, time::now(), all.join(","))
}
fn told(done: &Done) -> String {
    let rest = done.rest.as_ref().map(|rest| rest.to_string_lossy());
    let mut turn = done.turn.encode(FILES);
    if turn.len() > ROOM {
        // The files are written. The window still has to hear it, and how to take it back.
        let short = Turn {
            files: Vec::new(),
            back: Default::default(),
            of: Vec::new(),
            ..done.turn.clone()
        };
        turn = short.encode(0)
    }
    format!(
        r#"{{"count":{},"rest":{},"turn":{turn}}}"#,
        done.count,
        rest.map_or_else(|| "null".to_owned(), |rest| quote(&rest))
    )
}
impl Shared {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn home(&self) -> Result<PathBuf, String> {
        let own = self.kept().home.clone();
        own.map_or_else(system::own, Ok)
    }
    fn shelf(&self) -> Result<Shelf, String> {
        Ok(Shelf::of(&self.home()?))
    }
    fn store(&self) -> Result<Arc<Store>, String> {
        if let Some(store) = &self.kept().store {
            return Ok(store.clone());
        }
        let home = self.kept().home.clone();
        let store = match home {
            Some(home) => Arc::new(Store::open(&home.join("turns"))?),
            None => turns::store()?,
        };
        self.kept().store = Some(store.clone());
        Ok(store)
    }
    /// Both ends of a turn. Somebody who reads one file after the other needs them again.
    fn ends(&self, shelf: &Shelf, turn: &Turn) -> Result<Ends, String> {
        if let Some((_, ends)) = self.kept().ends.as_ref().filter(|(id, _)| *id == turn.id) {
            return Ok(ends.clone());
        }
        let ends = shelf.recall(&*self.store()?, turn)?;
        self.kept().ends = Some((turn.id.clone(), ends.clone()));
        Ok(ends)
    }
    fn patch(&self, dir: &Path, id: &str, path: &str) -> Result<String, String> {
        let shelf = self.shelf()?;
        let turn = shelf.find(id, dir)?;
        let file = turn.files.iter().find(|f| f.path == path).ok_or(BAD)?;
        // A deleted file has only its name to be judged by. Git takes the name of a folder for
        // all that is in it, and a file can have taken the place of a folder.
        let names = |f: &FileChange| f.from.iter().chain([&f.path]).cloned().collect::<Vec<_>>();
        let asked = names(file);
        let below = |name: &str| {
            let mut own = asked
                .iter()
                .filter_map(|own| name.strip_prefix(own.as_str()));
            own.any(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        let all = turn.files.iter().flat_map(names);
        all.filter(|name| below(name))
            .try_for_each(|name| fetch::plain(dir, &name))?;
        let (before, after) = self.ends(&shelf, &turn)?;
        let patch = self.store()?.patch(&before, &after, Some(path))?;
        if patch.len() > PATCH {
            return Err(LONG.into());
        }
        Ok(format!(r#"{{"patch":{}}}"#, quote(&patch)))
    }
    fn propose(&self, dir: &Path, mut plan: Plan, all: bool) -> Result<String, String> {
        for row in &mut plan.shown.files {
            if row.merge.is_some() && fetch::plain(dir, &row.file.path).is_err() {
                row.merge = Some(HIDDEN.into())
            }
        }
        let (token, shown) = (random_code()?, plan.shown.encode());
        let told = format!(r#"{{"token":{},"shown":{shown}}}"#, quote(&token));
        self.kept().plan = Some((token, plan, all));
        Ok(told)
    }
    fn look(
        &self,
        dir: &Path,
        id: &str,
        path: Option<&str>,
        again: bool,
    ) -> Result<String, String> {
        let shelf = self.shelf()?;
        let turn = shelf.find(id, dir)?;
        let ends = self.ends(&shelf, &turn)?;
        let plan = Plan::one(&*self.store()?, turn, &ends, path, again)?;
        self.propose(dir, plan, false)
    }
    /// A turn that is no more on the shelf is left out. The window knows how many it has asked
    /// for and says so.
    fn look_all(&self, dir: &Path, ids: &[String]) -> Result<String, String> {
        let shelf = self.shelf()?;
        let turns = ids
            .iter()
            .filter_map(|id| shelf.find(id, dir).ok())
            .collect();
        let plan = Plan::several(&shelf, &*self.store()?, dir, turns)?;
        self.propose(dir, plan, true)
    }
    /// The state before it becomes a checkpoint, so nothing is lost by it.
    fn run(&self, token: &str) -> Result<String, String> {
        let kept = self.kept().plan.take();
        let (_, plan, all) = kept.filter(|(own, ..)| own == token).ok_or(OLD)?;
        let (shelf, store) = (self.shelf()?, self.store()?);
        let done = plan.run_safe(&self.home()?, &shelf, &store, all);
        Ok(told(&done?))
    }
}
impl Turns {
    /// For a test or a picture, whose turns lie somewhere else.
    pub fn at(home: PathBuf) -> Self {
        let kept = Self::default();
        kept.kept.kept().home = Some(home);
        kept
    }
    /// Checks a request. What it gives runs Git and waits for it, so it is for another thread.
    pub(super) fn work(
        &self,
        v: &Value<'_>,
        root: &Path,
        write: bool,
        at_work: &dyn Fn() -> bool,
    ) -> Result<Work, String> {
        let (own, dir) = (self.kept.clone(), root.to_owned());
        let action = v["action"].text();
        if matches!(action, "look" | "run") && !write {
            return Err(READ_ONLY.into());
        }
        Ok(match action {
            "show" => {
                let id = id(&v["turn"])?;
                Box::new(move || show(&own.shelf()?, &dir, &id))
            }
            "list" => {
                let provider = v["provider"].text().to_owned();
                let session = id(&v["chat"])?;
                if !Connection::ALL
                    .iter()
                    .any(|c| c.provider().bin() == provider)
                {
                    return Err(BAD.into());
                }
                Box::new(move || Ok(list(&own.shelf()?, &dir, (&provider, &session))))
            }
            "patch" => {
                let (id, path) = (id(&v["turn"])?, path(&v["path"])?.ok_or(BAD)?);
                Box::new(move || own.patch(&dir, &id, &path))
            }
            "look" if v["turns"].exists() => {
                let ids = v["turns"].items();
                if ids.is_empty() || ids.len() > SEVERAL {
                    return Err(BAD.into());
                }
                let ids = ids.iter().map(id).collect::<Result<Vec<_>, _>>()?;
                Box::new(move || own.look_all(&dir, &ids))
            }
            "look" => {
                let (id, path, again) = (id(&v["turn"])?, path(&v["path"])?, v["again"].yes());
                Box::new(move || own.look(&dir, &id, path.as_deref(), again))
            }
            "run" => {
                let token = id(&v["token"])?;
                let home = own.home()?;
                if Checkpoint::is_taken(&home, &dir) {
                    return Err(COMING.into());
                }
                // A message that comes from now on waits until the files are written. One
                // that came before is at work.
                let coming = Checkpoint::coming_in(&home, &dir)?;
                if at_work() {
                    return Err(AT_WORK.into());
                }
                let writes = Writes::begin(&self.writes);
                Box::new(move || {
                    let _held = (coming, writes);
                    own.run(&token)
                })
            }
            _ => return Err(BAD.into()),
        })
    }
    #[cfg(test)]
    fn clone_of(&self) -> Self {
        Self {
            kept: self.kept.clone(),
            writes: self.writes.clone(),
        }
    }
    /// The answer at once, for a test or a picture whose other computer is this one.
    pub fn at_once(&self, v: &Value<'_>, root: &Path, write: bool) -> Result<String, String> {
        self.work(v, root, write, &|| false)?()
    }
}

#[cfg(test)]
mod tests;
