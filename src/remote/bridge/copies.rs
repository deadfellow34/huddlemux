//! Copies of the project for a window on another computer: folders of their own with a branch
//! of their own (worktrees of Git), made, listed and taken away by `crate::git::copy` as on
//! this computer.
//!
//! A new copy is opened as a project, so the window reaches it with a connection of its own.
//! Nobody else has asked for it: it goes again when the window does not say that it is there.
use super::{BAD, READ_ONLY, Value, quote, random_code, register_in, roots_in};
use crate::{
    chat::Chat,
    checkpoint::{Checkpoint, Coming},
    fork,
    git::copy::{self, Copy, Removal},
    model::safe_id,
    system,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub mod told;

/// The operation, and the word in the answer to hello.
pub const FEATURE: &str = "project-copies-v1";
/// Bytes of the words that tell what a copy is for, and local files that are picked.
const WORDS: usize = 200_000;
const PICKED: usize = 60;
/// Copies that are being made at once, or whose window may give them up again.
const AT_ONCE: usize = 8;
/// So long a list may take. What was not measured by then is told without a size.
const LOOKING: Duration = Duration::from_secs(90);
/// So long the end of the program waits for Git.
const LONGEST: Duration = Duration::from_secs(120);
const BUSY: &str =
    "Bu kopyada bir sohbet ya da başlattığı bir ajan çalışıyor. Bitmesini bekle veya onu durdur.";
const OLD: &str = "Bu soru eskidi. Yeniden dene.";
const STRANGE: &str = "Bu klasör projenin bir kopyası değil.";
const MANY: &str = "Aynı anda çok fazla kopya hazırlanıyor. Biraz bekle.";

type Result<T> = std::result::Result<T, String>;
type Work = Box<dyn FnOnce() -> Result<String> + Send>;
struct New {
    id: String,
    copy: Copy,
    /// The window has reached it.
    wanted: bool,
}
#[derive(Default)]
struct Kept {
    /// Where the projects are listed, if not in the folder of this program.
    home: Option<PathBuf>,
    making: HashMap<String, Arc<AtomicBool>>,
    made: Vec<New>,
    going: Option<(String, Removal)>,
    /// Whether somebody works in a folder, for a test that must not look at this computer.
    works: Option<fn(&Path) -> bool>,
}
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Kept>>);
#[derive(Default)]
pub struct Copies(Shared);
/// The window is gone. Half a copy, or one that it has never reached, helps nobody.
impl Drop for Copies {
    fn drop(&mut self) {
        let until = Instant::now() + LONGEST;
        for cancel in self.0.kept().making.values() {
            cancel.store(true, Ordering::Relaxed)
        }
        while !self.0.kept().making.is_empty() && Instant::now() < until {
            thread::sleep(Duration::from_millis(20))
        }
        let made = std::mem::take(&mut self.0.kept().made);
        for new in made.into_iter().filter(|new| !new.wanted) {
            // Whatever is in the way keeps the copy, and the list shows it.
            let top = new.copy.dir.clone();
            if let Ok(_held) = self.0.hold(&top)
                && !self.0.works(&top)
            {
                let _ = self.0.give_up(new.copy);
            }
        }
    }
}
/// A copy is on its way as long as this is there, also when the thread dies.
struct Making(Shared, String);
impl Drop for Making {
    fn drop(&mut self) {
        self.0.kept().making.remove(&self.1);
    }
}

fn id(v: &Value<'_>) -> Result<String> {
    let id = v.text();
    let fits = id.len() <= 64 && safe_id(id);
    fits.then(|| id.to_owned()).ok_or_else(|| BAD.into())
}
fn words(v: &Value<'_>) -> Result<String> {
    let words = v.text();
    let fits = words.len() <= WORDS;
    fits.then(|| words.to_owned()).ok_or_else(|| BAD.into())
}
/// Names only: `copy::make` compares them with the files that it would offer itself.
fn picked(v: &Value<'_>) -> Result<Vec<String>> {
    let all = v.items();
    if all.len() > PICKED || all.iter().any(|v| v.text().len() > 4096) {
        return Err(BAD.into());
    }
    Ok(all.iter().map(|v| v.text().to_owned()).collect())
}
fn place(dir: &Path, base: &Path) -> told::Place {
    let home = copy::home(dir);
    let real = home.as_ref().and_then(|dir| dir.canonicalize().ok());
    let mut all = roots_in(base).unwrap_or_default().into_iter();
    told::Place {
        under: dir.ancestors().any(|dir| dir.join(".git").exists()),
        project: all
            .find(|root| Some(&root.dir) == real.as_ref())
            .map(|r| r.id),
        home,
    }
}
/// The copy of this project that the window means. It can name no other folder.
fn own(root: &Path, dir: &Path) -> Result<PathBuf> {
    let (_, copies) = copy::copies(root, &Arc::default())?;
    let dir = dir.canonicalize().map_err(|_| STRANGE)?;
    let tops = copies.iter().filter_map(|c| c.dir.canonicalize().ok());
    let mut within = tops.filter(|top| dir.starts_with(top));
    within.next().map(|_| dir).ok_or_else(|| STRANGE.into())
}
/// The same, only where this very project stands in it: a part of a repository does not open
/// the rest.
fn same(root: &Path, dir: &Path) -> Result<PathBuf> {
    const NONE: &str = "Bu kopyada projenin klasörü yok.";
    let top = crate::git::top(root)?;
    let top = top.canonicalize().map_err(|_| STRANGE)?;
    let real = root.canonicalize().map_err(|_| STRANGE)?;
    let inner = real.strip_prefix(&top).map_err(|_| STRANGE)?.to_owned();
    let dir = own(root, dir)?;
    let (_, copies) = copy::copies(root, &Arc::default())?;
    let tops = copies.iter().filter_map(|c| crate::git::top(&c.dir).ok());
    let mut places = tops.filter_map(|top| top.join(&inner).canonicalize().ok());
    places
        .find(|place| *place == dir)
        .ok_or_else(|| NONE.into())
}
/// An assistant works in this folder or below it, in a chat of any window or in a terminal.
pub(super) fn busy(dir: &Path) -> bool {
    super::delivery::busy(dir) || super::live::works_in(dir)
}
fn list(root: &Path) -> Result<String> {
    let cancel = Arc::new(AtomicBool::new(false));
    let (home, copies) = copy::copies(root, &cancel)?;
    let until = Instant::now() + LOOKING;
    let row = |c: copy::Other| {
        let late = Instant::now() > until;
        told::Row {
            open: (!late)
                .then(|| copy::open_work(&c.dir, &cancel).ok())
                .flatten(),
            size: if late {
                (0, false)
            } else {
                copy::size(&c.dir, &cancel)
            },
            dir: c.dir,
            branch: c.branch,
        }
    };
    let all: Vec<_> = copies.into_iter().map(row).collect();
    Ok(told::rows(&home, &all))
}
fn look(dir: &Path, words: &str, chat: Option<&Chat>) -> Result<String> {
    let look = copy::look(dir, words)?;
    let whole = chat.is_some_and(|chat| fork::elsewhere(chat).is_some());
    Ok(told::look(&look, whole))
}

impl Shared {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn home(&self) -> Result<PathBuf> {
        let own = self.kept().home.clone();
        own.map_or_else(system::own, Ok)
    }
    fn works(&self, dir: &Path) -> bool {
        let works = self.kept().works.unwrap_or(busy);
        works(dir)
    }
    /// A message that comes from now on to a project in this folder waits.
    fn hold(&self, top: &Path) -> Result<Vec<Coming>> {
        let home = self.home()?;
        let real = top.canonicalize().unwrap_or_else(|_| top.to_owned());
        let roots = roots_in(&home)?.into_iter().map(|root| root.dir);
        let roots = roots.filter(|dir| dir.starts_with(&real) && *dir != real);
        let all = [real.clone()].into_iter().chain(roots);
        all.map(|dir| Checkpoint::coming_in(&home, &dir)).collect()
    }
    /// Opens a folder as a project, and tells its name.
    fn open(&self, dir: &Path) -> Result<String> {
        let home = self.home()?;
        let dir = register_in(&home, dir, true)?;
        let mut all = roots_in(&home)?.into_iter();
        Ok(all.find(|root| root.dir == dir).ok_or(STRANGE)?.id)
    }
    /// None of the folders below this one is a project any more.
    fn close(&self, top: &Path) -> Result<()> {
        let home = self.home()?;
        let all = roots_in(&home)?.into_iter();
        for root in all.filter(|root| root.dir.starts_with(top)) {
            register_in(&home, &root.dir, false)?;
        }
        Ok(())
    }
    fn give_up(&self, copy: Copy) -> Result<()> {
        let dir = copy.dir.canonicalize().unwrap_or_else(|_| copy.dir.clone());
        copy.undo()?;
        self.close(&dir)
    }
    /// Takes note of a copy on its way. The window has given it this name.
    fn begin(&self, id: &str) -> Result<(Making, Arc<AtomicBool>)> {
        let mut kept = self.kept();
        if kept.making.contains_key(id) || kept.made.iter().any(|new| new.id == id) {
            return Err(BAD.into());
        }
        let unkept = kept.made.iter().filter(|new| !new.wanted).count();
        if kept.making.len() + unkept >= AT_ONCE {
            return Err(MANY.into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        kept.making.insert(id.to_owned(), cancel.clone());
        Ok((Making(self.clone(), id.to_owned()), cancel))
    }
    fn make(&self, making: Making, cancel: &AtomicBool, wish: Wish) -> Result<String> {
        let mut copy = copy::make(&wish.dir, &wish.words, wish.main, &wish.picked, cancel)?;
        if wish.work {
            copy.bring_work(cancel)
        }
        let stopped = || cancel.load(Ordering::Relaxed);
        let project = match self.open(&copy.dir) {
            Ok(project) if !stopped() => project,
            told => {
                let _ = self.give_up(copy);
                return Err(told.err().unwrap_or_default());
            }
        };
        let lost = [&copy.along.trouble, &copy.trouble].into_iter();
        let made = told::Made {
            project,
            dir: copy.dir.clone(),
            branch: copy.branch.clone(),
            lost: lost.filter(|why| !why.is_empty()).cloned().collect(),
            left: copy.left.clone(),
        };
        let mut kept = self.kept();
        // The oldest one that was reached is not given up any more.
        if kept.made.len() >= AT_ONCE
            && let Some(old) = kept.made.iter().position(|new| new.wanted)
        {
            kept.made.remove(old);
        }
        kept.made.push(New {
            id: making.1.clone(),
            copy,
            wanted: false,
        });
        drop(kept);
        Ok(made.encode())
    }
    /// The window does not want this copy. It may be there already.
    fn unmake(&self, id: &str) -> Result<String> {
        let mut kept = self.kept();
        if let Some(cancel) = kept.making.get(id) {
            cancel.store(true, Ordering::Relaxed);
            return Ok("{}".into());
        }
        let at = kept.made.iter().position(|new| new.id == id);
        let new = at.map(|at| kept.made.remove(at));
        drop(kept);
        new.map_or(Ok(()), |new| self.give_up(new.copy))?;
        Ok("{}".into())
    }
    fn prepare(&self, root: &Path, dir: &Path) -> Result<String> {
        let removal = Removal::prepare(&own(root, dir)?)?;
        let token = random_code()?;
        let told = told::going(&token, &removal);
        self.kept().going = Some((token, removal));
        Ok(told)
    }
    fn clear(&self, removal: Removal) -> Result<String> {
        let top = removal.path().to_owned();
        let real = top.canonicalize().unwrap_or_else(|_| top.clone());
        let words = removal.apply()?;
        let gone = |dir: &Path| dir.starts_with(&real) || dir.starts_with(&top);
        self.kept().made.retain(|new| !gone(&new.copy.dir));
        self.close(&real)?;
        Ok(format!(r#"{{"words":{}}}"#, quote(&words)))
    }
}
struct Wish {
    dir: PathBuf,
    words: String,
    main: bool,
    work: bool,
    picked: Vec<String>,
}
impl Copies {
    /// For a test or a picture, whose projects are listed somewhere else.
    pub fn at(home: PathBuf) -> Self {
        let copies = Self::default();
        copies.0.kept().home = Some(home);
        copies.0.kept().works = Some(|_| false);
        copies
    }
    /// Checks a request. What it gives runs Git and waits for it, so it is for another thread.
    /// `chat` is the one that the request names, if it is a chat of this project.
    pub(super) fn work(
        &self,
        v: &Value<'_>,
        root: &Path,
        write: bool,
        chat: Option<Chat>,
        at_work: &dyn Fn(&Path) -> bool,
    ) -> Result<Work> {
        let (all, dir) = (self.0.clone(), root.to_owned());
        let action = v["action"].text();
        if matches!(
            action,
            "make" | "keep" | "drop" | "enter" | "prepare" | "clear"
        ) && !write
        {
            return Err(READ_ONLY.into());
        }
        Ok(match action {
            "place" => {
                let base = all.home()?;
                Box::new(move || Ok(place(&dir, &base).encode()))
            }
            "start" => Box::new(move || {
                let start = copy::start(&dir)?;
                // Without the local files the menu only lacks a row.
                let local = copy::local(&dir).unwrap_or_default();
                Ok(told::start(&start, &local))
            }),
            "look" => {
                let words = words(&v["words"])?;
                Box::new(move || look(&dir, &words, chat.as_ref()))
            }
            "list" => Box::new(move || list(&dir)),
            "make" => {
                let wish = Wish {
                    dir,
                    words: words(&v["words"])?,
                    main: v["main"].yes(),
                    work: v["work"].yes(),
                    picked: picked(&v["picked"])?,
                };
                let (making, cancel) = all.begin(&id(&v["copy"])?)?;
                Box::new(move || all.make(making, &cancel, wish))
            }
            "keep" => {
                let id = id(&v["copy"])?;
                let mut kept = all.kept();
                let new = kept.made.iter_mut().find(|new| new.id == id);
                new.ok_or(OLD)?.wanted = true;
                Box::new(|| Ok("{}".into()))
            }
            "drop" => {
                let id = id(&v["copy"])?;
                let made = all
                    .kept()
                    .made
                    .iter()
                    .find(|new| new.id == id)
                    .map(|n| n.copy.dir.clone());
                let held = made.as_deref().map(|dir| all.hold(dir)).transpose()?;
                if made.is_some_and(|dir| at_work(&dir)) {
                    return Err(BUSY.into());
                }
                Box::new(move || {
                    let _held = held;
                    all.unmake(&id)
                })
            }
            "enter" | "prepare" => {
                let to = PathBuf::from(v["dir"].text());
                if !to.is_absolute() {
                    return Err(BAD.into());
                }
                if action == "prepare" {
                    return Ok(Box::new(move || all.prepare(&dir, &to)));
                }
                Box::new(move || {
                    let project = all.open(&same(&dir, &to)?)?;
                    Ok(format!(r#"{{"project":{}}}"#, quote(&project)))
                })
            }
            "clear" => {
                let token = id(&v["token"])?;
                let going = all.kept().going.take();
                let (_, removal) = going.filter(|(own, _)| *own == token).ok_or(OLD)?;
                // A message that comes from now on waits, and finds the folder gone.
                let held = all.hold(removal.path())?;
                if at_work(removal.path()) {
                    return Err(BUSY.into());
                }
                Box::new(move || {
                    let _held = held;
                    all.clear(removal)
                })
            }
            _ => return Err(BAD.into()),
        })
    }
    /// The answer at once, for a test or a picture whose other computer is this one.
    pub fn at_once(&self, v: &Value<'_>, root: &Path, write: bool) -> Result<String> {
        self.work(v, root, write, None, &|_| false)?()
    }
}

#[cfg(test)]
mod tests;
