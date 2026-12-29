//! Brings a private index up to date with the work tree. The result is the snapshot.
use super::{
    Fail, Inner, Limits, Outcome,
    age::Moment,
    compare::{Entries, listed},
    disk::Modes,
    index::native,
    lists::{Lists, joined, paths},
    place::{File, Place},
    plan::Plan,
    seed::{Seed, Stamp, date, dated, stamp},
    site::Site,
};
use std::{
    collections::{BTreeSet, HashSet},
    io::ErrorKind,
    path::Path,
    process::Command,
    sync::Arc,
    time::Instant,
};

/// More changed files than this are usually a copied project whose file times are all new.
/// Git then reads them once and remembers the new times.
const COPIED: usize = 256;
/// Other programs may change files while Git reads them. Then the lists are made again.
const ROUNDS: usize = 3;
/// Deleted files to remember. More of them are temporary ones, and a forgotten file only counts as
/// hidden again if something covers its place.
const GONE: usize = 20_000;

/// The content of one folder at one moment.
#[derive(Debug)]
pub(super) struct Record {
    pub id: u64,
    /// The store that keeps the content.
    pub store: u64,
    pub site: Site,
    /// When the recording began.
    pub at: Moment,
    pub place: Arc<Place>,
    pub index: Arc<File>,
    /// What exists but is not recorded: ignored files, other repositories, and what cannot be
    /// opened. NUL separated, folders end in a slash.
    pub hidden: Arc<Vec<u8>>,
    /// Files that this folder once had in an index and that are not on disk. A rule or another
    /// repository can cover their place, and then only this tells deleted from hidden.
    pub gone: Arc<BTreeSet<Vec<u8>>>,
    /// Permission bits. A file that is not listed has those that a new file gets.
    pub modes: Arc<Modes>,
    /// Watched files as they were on disk, with what Git has stored for them. See
    /// [`watch`](super::watch). The index has no size and time for them.
    pub opaque: Arc<Entries>,
    /// The file system finds a file under all spellings of its name.
    pub ignores_case: bool,
    stamp: Stamp,
    /// Tracked files that the ignore rules match.
    kept: Vec<u8>,
}

impl Record {
    /// One that nobody took: it stands for only some files of the folder. `ids` are its own and
    /// that of its store. Nothing is hidden in it, and no snapshot goes on from it.
    pub fn alone(
        ids: (u64, u64),
        (site, at): (Site, Moment),
        (place, index): (Arc<Place>, Arc<File>),
        (modes, opaque): (Modes, Entries),
    ) -> Self {
        Self {
            id: ids.0,
            store: ids.1,
            at,
            place,
            index,
            hidden: Arc::default(),
            gone: Arc::default(),
            modes: Arc::new(modes),
            opaque: Arc::new(opaque),
            ignores_case: site.ignores_case(),
            stamp: None,
            kept: Vec::new(),
            site,
        }
    }
}

pub(super) struct Job<'a> {
    pub inner: &'a Inner,
    pub dir: &'a Path,
    pub site: &'a Site,
    pub limits: &'a Limits,
    pub until: Instant,
}

/// A private index and what is known about the files around it.
struct State {
    seed: Seed,
    /// Nobody else reads this index yet, so it may be changed.
    own: bool,
    hidden: Arc<Vec<u8>>,
    kept: Vec<u8>,
    modes: Arc<Modes>,
    opaque: Arc<Entries>,
    /// What left the index. Not all of it has to be gone from the disk.
    left: BTreeSet<Vec<u8>>,
}

impl State {
    /// Everything but the content.
    fn learn(&mut self, lists: &Lists, plan: &Plan<'_>) {
        let hidden = [&*lists.ignored, &joined(&plan.hidden), &lists.disk.modules].concat();
        let mut modes = lists.disk.modes.clone();
        modes.extend(plan.modes.iter().map(|(p, m)| (p.to_vec(), *m)));
        // Both can be long and are nearly always the same as before.
        if *self.hidden != hidden {
            self.hidden = Arc::new(hidden);
        }
        if *self.modes != modes {
            self.modes = Arc::new(modes);
        }
        // A new spelling can be ignored although the old one was not. It stays recorded.
        let new: Vec<_> = lists.disk.respelled.new.iter().map(Vec::as_slice).collect();
        self.kept = [&*lists.kept, &joined(&new)].concat();
    }
}

pub(super) fn take(inner: &Inner, dir: &Path, limits: &Limits) -> Outcome<Record> {
    let until = Instant::now() + limits.time;
    let at = Moment::now(&inner.home.path.join(format!("mark-{}", inner.number())));
    let site = Site::locate(dir, &inner.env, until)?;
    let stamp = stamp(&site.index);
    // A link can point to another folder by now.
    let last = inner.last(dir).filter(|l| {
        let (old, new) = (&l.site, &site);
        let place = old.root == new.root && old.prefix == new.prefix;
        place && old.settings.sha256 == new.settings.sha256
    });
    let job = Job {
        inner,
        dir,
        site: &site,
        limits,
        until,
    };
    let last = last.as_deref();
    let state = match last.filter(|l| l.place.used() <= limits.keep) {
        Some(last) if last.stamp == stamp && last.site.settings == site.settings => {
            job.resume(last)?
        }
        _ => None,
    };
    let state = match state {
        Some(state) => state,
        None => job.start(last)?,
    };
    let gone = job.gone(last, state.left);
    Ok(Record {
        id: inner.number(),
        store: inner.id,
        at,
        place: state.seed.place,
        index: state.seed.index,
        hidden: state.hidden,
        gone,
        modes: state.modes,
        opaque: state.opaque,
        ignores_case: site.ignores_case(),
        stamp,
        kept: state.kept,
        site,
    })
}

impl Job<'_> {
    /// `objects` lets Git read the user's objects. See [`Place::command`].
    pub fn git(&self, place: &Place, index: &File, objects: bool) -> Command {
        let user = [self.site.objects.as_path()];
        let reads = if objects { &user[..] } else { &[] };
        place.command(self.site, self.dir, &index.path, reads, &self.inner.env)
    }

    fn rules(&self, place: &Place) -> Outcome<()> {
        place.copy_rules(self.site, &self.own_rule(), self.inner.number())
    }

    /// Goes on from the last snapshot, because the user's index is still the same. None if a
    /// file that was recorded as new is ignored by now: being in once must not keep it in. And
    /// none if a file came back. The user's index can still have it, and that decides whether an
    /// ignore rule counts and how Git treats its line endings.
    fn resume(&self, last: &Record) -> Outcome<Option<State>> {
        if last.gone.iter().any(|p| self.exists(p) == Some(true)) {
            return Ok(None);
        }
        self.rules(&last.place)?;
        let state = State {
            seed: Seed {
                place: last.place.clone(),
                index: last.index.clone(),
                forced: Vec::new(),
            },
            own: false,
            hidden: last.hidden.clone(),
            kept: Vec::new(),
            modes: last.modes.clone(),
            opaque: last.opaque.clone(),
            left: BTreeSet::new(),
        };
        let lists = self.lists(&state.seed)?;
        let old: HashSet<_> = paths(&last.kept).collect();
        if !paths(&lists.kept).all(|p| old.contains(p)) {
            return Ok(None);
        }
        self.settle(state, lists).map(Some)
    }

    fn start(&self, last: Option<&Record>) -> Outcome<State> {
        let place = match last.filter(|l| l.place.used() <= self.limits.keep) {
            Some(last) => last.place.clone(),
            None => self.inner.place(self.site.settings.sha256)?,
        };
        self.rules(&place)?;
        let mut seed = self.fresh(place)?;
        let converted = self.converted(&seed)?;
        let mut asked = self.ask(&seed)?;
        let (read, large) = self.split(&converted.finish(self.until)?.data()?);
        let mut opaque = Entries::new();
        if !large.is_empty() {
            // Git can be reading them already.
            drop(asked);
            opaque = self.watch(&mut seed, large)?;
            asked = self.ask(&seed)?;
        }
        let lists = self.answers(asked)?;
        seed.forced.extend(read);
        let state = State {
            seed,
            own: true,
            hidden: last.map(|l| l.hidden.clone()).unwrap_or_default(),
            kept: Vec::new(),
            modes: last.map(|l| l.modes.clone()).unwrap_or_default(),
            opaque: Arc::new(opaque),
            left: BTreeSet::new(),
        };
        let mut state = self.settle(state, lists)?;
        if let Some(last) = last {
            let new = listed(&state.seed.index, self.site)?;
            let old = listed(&last.index, &last.site)?.into_keys();
            state.left.extend(old.filter(|p| !new.contains_key(p)));
        }
        Ok(state)
    }

    /// See [`Record::gone`]. `left` are the paths that this snapshot took out of the index.
    fn gone(&self, last: Option<&Record>, mut left: BTreeSet<Vec<u8>>) -> Arc<BTreeSet<Vec<u8>>> {
        let known = last.map(|l| l.gone.clone()).unwrap_or_default();
        left.extend(known.iter().cloned());
        left.retain(|path| self.exists(path) == Some(false));
        while left.len() > GONE {
            left.pop_last();
        }
        if left == *known {
            known
        } else {
            Arc::new(left)
        }
    }

    /// Whether something other than a folder has this path. None if a closed folder hides it.
    fn exists(&self, path: &[u8]) -> Option<bool> {
        match self.dir.join(native(path)?).symlink_metadata() {
            Ok(meta) => Some(!meta.is_dir()),
            Err(e) => match e.kind() {
                ErrorKind::NotFound | ErrorKind::NotADirectory => Some(false),
                _ => None,
            },
        }
    }

    /// Records what differs, again if somebody changed files at the same time.
    fn settle(&self, mut state: State, mut lists: Lists) -> Outcome<State> {
        let mut forced = std::mem::take(&mut state.seed.forced);
        let mut failure = String::new();
        let time = dated(&state.seed.index.path)?;
        for round in 0..ROUNDS {
            if round > 0 {
                lists = self.lists(&state.seed)?;
            }
            if lists.dirty().len() > COPIED {
                self.claim(&mut state)?;
                lists.dirty = self.refresh(&state.seed)?;
            }
            // The plan reads them under their new name.
            forced.retain(|p| !lists.disk.respelled.old.contains(p));
            let watched = state.opaque.clone();
            let plan = self.plan(&lists, &forced, &watched)?;
            if !plan.is_empty() {
                self.claim(&mut state)?;
                match self.update(&state.seed, &plan) {
                    Err(Fail::Text(text)) => {
                        failure = text;
                        continue;
                    }
                    result => result?,
                }
                let marked = self.forgot(&state.seed.index, &watched)?;
                if marked {
                    self.renew(&state.seed)?;
                }
                state.left.extend(plan.gone.iter().map(|p| p.to_vec()));
                state.opaque = Arc::new(opaque(&watched, &plan));
                // Rules for line endings can have gone with this update, and then some files really
                // differ. A program that never stops writing must not make this an error.
                if plan.unsure || marked && round + 1 < ROUNDS {
                    forced.clear();
                    continue;
                }
            }
            // When Git writes an index, it marks files that were written in the same second. It
            // cannot mark one that it does not see, so there the old time has to go on warning.
            if lists.blind && state.own {
                date(&state.seed.index.path, time)?;
            }
            state.learn(&lists, &plan);
            return Ok(state);
        }
        Err(Fail::Text(format!(
            "Dosyalar kaydedilemedi. Bir program onları değiştiriyor olabilir. Biraz sonra yeniden dene. {failure}"
        )))
    }

    /// Whether the index has no size for a file that is not empty. When Git writes an index, it
    /// looks closer at files from the same second. A command that writes does not see the user's
    /// objects, so it takes some of these files for changed, and that is how Git marks them.
    fn forgot(&self, index: &File, watched: &Entries) -> Outcome<bool> {
        let files = listed(index, self.site)?;
        let empty = files.iter().filter(|(_, e)| e.size == 0);
        let mut marked = empty.filter(|(path, _)| !watched.contains_key(*path));
        Ok(marked.any(|(path, _)| {
            let meta = native(path).map(|p| self.dir.join(p).symlink_metadata());
            matches!(meta, Some(Ok(m)) if !m.is_dir() && m.len() > 0)
        }))
    }

    /// An index that an older snapshot still uses is copied before the first change.
    fn claim(&self, state: &mut State) -> Outcome<()> {
        if !state.own {
            state.seed.index = self.copy(&state.seed.place, &state.seed.index)?;
            state.own = true;
        }
        Ok(())
    }
}

fn opaque(old: &Entries, plan: &Plan<'_>) -> Entries {
    let known: HashSet<_> = plan.gone.iter().chain(&plan.add).copied().collect();
    let rest = old.iter().filter(|(p, _)| !known.contains(p.as_slice()));
    rest.map(|(p, e)| (p.clone(), e.clone())).collect()
}
