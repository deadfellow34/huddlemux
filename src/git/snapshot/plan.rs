//! What has to be read for one snapshot, whether that is too much, and the reading itself.
use super::{
    Fail, Outcome, Skip,
    compare::Entries,
    disk::mode,
    index::native,
    lists::{Lists, joined, paths},
    record::Job,
    run,
    seed::Seed,
};
use std::{
    collections::HashSet,
    fs,
    io::{self, ErrorKind, Read},
    path::Path,
    time::Instant,
};

#[derive(Default)]
pub(super) struct Plan<'a> {
    /// Leaves the index: deleted files, and files that Git would otherwise not read again.
    pub gone: Vec<&'a [u8]>,
    pub add: Vec<&'a [u8]>,
    pub modes: Vec<(&'a [u8], u32)>,
    /// Other repositories inside this one, and new files that cannot be opened.
    pub hidden: Vec<&'a [u8]>,
    /// A folder has taken the place of a file that Git still knows. As long as it does, it does
    /// not say that the folder is ignored or another repository.
    pub unsure: bool,
    /// Changed files with the name of their stored version.
    known: Vec<(&'a [u8], &'a [u8])>,
    bytes: u64,
}
impl Plan<'_> {
    pub fn is_empty(&self) -> bool {
        self.gone.is_empty() && self.add.is_empty()
    }
}

impl Job<'_> {
    pub fn plan<'l>(
        &self,
        lists: &'l Lists,
        forced: &'l [Vec<u8>],
        watched: &'l Entries,
    ) -> Outcome<Plan<'l>> {
        let mut plan = Plan::default();
        // Only the spelling on disk is recorded. Reading the old one would bring it back.
        let names = &lists.disk.respelled;
        let old: HashSet<_> = names.old.iter().map(Vec::as_slice).collect();
        plan.gone.extend(names.old.iter().map(Vec::as_slice));
        let mut dirty = lists.dirty();
        dirty.retain(|path, _| !old.contains(path));
        for (path, state) in &dirty {
            if state.gone {
                plan.gone.push(path);
            } else if state.module {
                plan.add.push(path);
            } else {
                self.consider(&mut plan, path, true)?;
                plan.known.extend(state.stored.map(|id| (*path, id)));
            }
        }
        let listed: HashSet<_> = paths(&lists.fresh).collect();
        let new = names.new.iter().map(Vec::as_slice);
        for path in new.filter(|p| !listed.contains(p)) {
            self.consider(&mut plan, path, false)?;
        }
        for path in paths(&lists.fresh) {
            if path.ends_with(b"/") {
                plan.hidden.push(path);
            } else {
                self.consider(&mut plan, path, false)?;
            }
        }
        for path in forced.iter().map(Vec::as_slice) {
            if !dirty.contains_key(path) {
                plan.gone.push(path);
                self.consider(&mut plan, path, false)?;
            }
        }
        self.recheck(&mut plan, watched, &old)?;
        plan.unsure = plan.gone.iter().any(|path| self.folder(path));
        if lists.ignored.len() as u64 > self.limits.hidden {
            return Err(Fail::Skip(Skip::TooManyFiles));
        }
        self.enough(&plan)?;
        self.fits(plan.bytes)?;
        Ok(plan)
    }

    fn fits(&self, bytes: u64) -> Outcome<()> {
        let full = || self.inner.used().saturating_add(bytes) > self.limits.total;
        let large = bytes > self.limits.bytes;
        if !large && full() {
            self.inner.forget(self.dir);
        }
        match large || full() {
            true => Err(Fail::Skip(Skip::TooLarge)),
            false => Ok(()),
        }
    }

    /// Asked for every file, because looking at all files of a huge tree takes too long already.
    fn enough(&self, plan: &Plan<'_>) -> Outcome<()> {
        if plan.add.len() > self.limits.files {
            return Err(Fail::Skip(Skip::TooManyFiles));
        }
        if Instant::now() >= self.until {
            return Err(Fail::Skip(Skip::TooSlow));
        }
        Ok(())
    }

    fn folder(&self, path: &[u8]) -> bool {
        let meta = native(path).and_then(|p| self.dir.join(p).symlink_metadata().ok());
        meta.is_some_and(|m| m.is_dir())
    }

    /// Only normal files and symbolic links have content. Git stops at anything else, and at a
    /// file that it cannot open.
    pub fn consider<'l>(&self, plan: &mut Plan<'l>, path: &'l [u8], tracked: bool) -> Outcome<()> {
        self.enough(plan)?;
        let Some(name) = native(path) else {
            return Ok(());
        };
        let file = self.dir.join(&name);
        let found = file.symlink_metadata().and_then(|meta| {
            if meta.is_file() {
                fs::File::open(&file)?;
            }
            Ok(meta)
        });
        match found {
            Ok(meta) if meta.is_file() || meta.is_symlink() => {
                // A file with holes can be larger than any disk.
                plan.bytes = plan.bytes.saturating_add(meta.len());
                plan.modes.extend(mode(&meta).map(|m| (path, m)));
                plan.add.push(path);
            }
            Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                if tracked {
                    let name = name.display();
                    let text = format!("{name} okunamadı. İznini düzeltip yeniden dene. {e}");
                    return Err(Fail::Text(text));
                }
                plan.hidden.push(path);
            }
            _ if tracked => plan.gone.push(path),
            _ => {}
        }
        Ok(())
    }

    pub fn update(&self, seed: &Seed, plan: &Plan<'_>) -> Outcome<()> {
        let git = |args: &[&str], list: &[&[u8]]| {
            let mut cmd = self.git(&seed.place, &seed.index, false);
            cmd.arg("update-index").args(args).args(["-z", "--stdin"]);
            run::run(cmd, joined(list), 4096, self.until).map(drop)
        };
        // First, so that a file can take the place of a folder and the other way round.
        if !plan.gone.is_empty() {
            git(&["--force-remove"], &plan.gone)?;
        }
        if plan.add.is_empty() {
            return Ok(());
        }
        seed.place.grow(plan.bytes);
        self.lend(seed, plan)?;
        git(&["--add", "--remove", "--replace"], &plan.add)
    }

    /// Copies stored versions to our place. Git looks at them before it converts line endings.
    /// It could read them in the user's repository, but a command that writes objects also
    /// renews the time stamp of every object that it finds there again.
    fn lend(&self, seed: &Seed, plan: &Plan<'_>) -> Outcome<()> {
        let mut list = Vec::new();
        for (path, id) in &plan.known {
            // A file without CR LF has nothing to convert.
            if native(path).is_some_and(|p| returns(&self.dir.join(p)).unwrap_or(false)) {
                list.extend_from_slice(id);
                list.push(b'\n');
            }
        }
        if list.is_empty() {
            return Ok(());
        }
        let mut cmd = self.git(&seed.place, &seed.index, true);
        cmd.args(["pack-objects", "-q", "--window=0"]);
        cmd.arg(seed.place.objects().join("pack/pack"));
        // If one is missing there, Git converts the file like a new one.
        run::start(cmd, list, 4096, None)?.finish(self.until)?;
        Ok(())
    }
}

/// Whether a file has a line that ends in CR LF.
fn returns(path: &Path) -> io::Result<bool> {
    if !path.symlink_metadata()?.is_file() {
        return Ok(false);
    }
    let mut file = fs::File::open(path)?;
    let mut part = [0; 32 * 1024];
    let mut last = 0;
    loop {
        let n = file.read(&mut part)?;
        if n == 0 {
            return Ok(false);
        }
        if last == b'\r' && part[0] == b'\n' || part[..n].windows(2).any(|w| w == b"\r\n") {
            return Ok(true);
        }
        last = part[n - 1];
    }
}
