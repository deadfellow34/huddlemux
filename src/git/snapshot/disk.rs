//! What Git does not tell about the files of an index: their permission bits, how their names
//! are written on disk, and which folders are submodules. It is looked up while Git makes its
//! lists.
use super::{
    Fail, MIB, Outcome, Skip,
    index::{LINK, MODULE, Row, native, parse},
    names::{spellings, words},
    place::{File, Place},
    record::Job,
    run,
    seed::Seed,
    site::{Env, Site},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, Metadata},
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    thread,
    time::Instant,
};

/// Names for one command. The longest ones together still fit into its arguments.
const NAMES: usize = 1000;

/// Git stores only whether a file is executable. These are the bits of all files that differ
/// from what a new file gets. Always empty on Windows.
pub(super) type Modes = BTreeMap<Vec<u8>, u32>;

/// Files in an index that are called differently on disk.
#[derive(Debug, Default)]
pub(super) struct Respelled {
    pub old: Vec<Vec<u8>>,
    pub new: Vec<Vec<u8>>,
}

#[derive(Debug, Default)]
pub(super) struct Disk {
    pub modes: Modes,
    pub respelled: Respelled,
    /// NUL separated, with a slash. Git never lists a file in a submodule, not even as ignored.
    pub modules: Vec<u8>,
}

#[cfg(unix)]
pub(super) fn mode(meta: &Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    meta.is_file().then(|| meta.permissions().mode() & 0o7777)
}
#[cfg(not(unix))]
pub(super) fn mode(_: &Metadata) -> Option<u32> {
    None
}

/// What the system gives a new file. `sample` is one that we created without asking for more.
pub(super) fn usual(sample: &Path, exec: bool) -> Option<u32> {
    let mode = mode(&sample.symlink_metadata().ok()?)?;
    Some(if exec {
        mode | (mode & 0o444) >> 2
    } else {
        mode
    })
}

impl Job<'_> {
    pub fn disk(&self, seed: &Seed) -> Outcome<Receiver<Outcome<Disk>>> {
        let (send, receive) = mpsc::channel();
        let search = Search {
            dir: self.dir.into(),
            site: self.site.clone(),
            place: seed.place.clone(),
            index: seed.index.clone(),
            env: self.inner.env.clone(),
            usual: [false, true].map(|exec| usual(&self.inner.empty, exec)),
            until: self.until,
        };
        thread::Builder::new()
            .spawn(move || drop(send.send(search.run())))
            .map(|_| receive)
            .map_err(|e| Fail::Text(format!("Dosyalar okunamadı. Biraz sonra yeniden dene. {e}")))
    }
}

pub(super) fn wait(disk: &Receiver<Outcome<Disk>>, until: Instant) -> Outcome<Disk> {
    let left = until.saturating_duration_since(Instant::now());
    disk.recv_timeout(left)
        .map_err(|_| Fail::Skip(Skip::TooSlow))?
}

/// Runs in a thread of its own, so it owns what it needs.
struct Search {
    dir: PathBuf,
    site: Site,
    place: Arc<Place>,
    index: Arc<File>,
    env: Env,
    usual: [Option<u32>; 2],
    until: Instant,
}
impl Search {
    /// An index that cannot be read must not look like "nothing unusual": a secret file would
    /// come back with wider permissions. The same goes for a search that is cut short.
    fn run(&self) -> Outcome<Disk> {
        let data = fs::read(&self.index.path).ok();
        let index = data.and_then(|data| parse(&data, self.site.settings.sha256));
        let index = index.ok_or("Dosya bilgileri okunamadı. Biraz sonra yeniden dene.")?;
        let found = Disk {
            modes: self.unusual(&index.rows),
            respelled: self.respelled(&index.rows)?,
            modules: self.modules(&index.rows),
        };
        match Instant::now() < self.until {
            true => Ok(found),
            false => Err(Fail::Skip(Skip::TooSlow)),
        }
    }
    /// With paths relative to the recorded folder.
    fn files<'a>(&'a self, rows: &'a [Row]) -> impl Iterator<Item = (&'a [u8], &'a Row)> {
        rows.iter()
            .take_while(|_| Instant::now() < self.until)
            .filter_map(|r| Some((r.path.strip_prefix(self.site.prefix.as_slice())?, r)))
    }

    fn unusual(&self, rows: &[Row]) -> Modes {
        if !cfg!(unix) {
            return Modes::new();
        }
        let files = self.files(rows);
        let files = files.filter(|(_, r)| !r.absent && !matches!(r.entry.mode, LINK | MODULE));
        let found = files.filter_map(|(path, row)| {
            let mode = mode(&self.dir.join(native(path)?).symlink_metadata().ok()?)?;
            let expected = self.usual[usize::from(row.entry.mode & 0o111 != 0)];
            (Some(mode) != expected).then(|| (path.to_vec(), mode))
        });
        found.collect()
    }

    fn modules(&self, rows: &[Row]) -> Vec<u8> {
        let modules = self.files(rows).filter(|(_, r)| r.entry.mode == MODULE);
        modules
            .flat_map(|(path, _)| [path, b"/\0"].concat())
            .collect()
    }

    /// The names on disk decide and not the ones that Git lists, because an ignore rule can
    /// hide a new spelling.
    fn respelled(&self, rows: &[Row]) -> Outcome<Respelled> {
        if !self.site.ignores_case() {
            return Ok(Respelled::default());
        }
        let on = ["true", "yes", "on", "1"];
        let knows_ascii = self.site.settings.is("core.ignorecase", &on);
        let known = |a: &str, b: &str| a == b || knows_ascii && a.eq_ignore_ascii_case(b);
        let files = self.files(rows).filter(|(_, r)| r.entry.mode != MODULE);
        let files = files.filter_map(|(path, _)| std::str::from_utf8(path).ok());
        let mut pairs = spellings(&self.dir, files);
        pairs.retain(|(path, real)| !known(path, real));
        self.compose(&mut pairs)?;
        pairs.retain(|(path, seen)| !known(path, seen));
        let mut found = Respelled {
            old: pairs.iter().map(|(path, _)| Vec::from(*path)).collect(),
            new: pairs.into_iter().map(|(_, seen)| seen.into()).collect(),
        };
        found.new.extend(self.strays(rows)?);
        Ok(found)
    }

    /// The recorded folder itself can be called "alt" on disk and "Alt" in the index. Git then
    /// takes the files in it neither for tracked nor for new ones of this folder.
    fn strays(&self, rows: &[Row]) -> Outcome<Vec<Vec<u8>>> {
        let folder = &*self.site.prefix;
        let files = rows.iter().filter_map(|r| {
            let (top, path) = r.path.split_at_checked(folder.len())?;
            let other = top != folder && top.eq_ignore_ascii_case(folder);
            std::str::from_utf8(path).ok().filter(|_| other)
        });
        let mut pairs = spellings(&self.dir, files);
        if pairs.is_empty() {
            return Ok(Vec::new());
        }
        self.compose(&mut pairs)?;
        let known: HashSet<_> = self.files(rows).map(|(path, _)| path).collect();
        let new = pairs.into_iter().map(|(_, seen)| Vec::from(seen));
        Ok(new.filter(|p| !known.contains(p.as_slice())).collect())
    }

    /// Turns names on disk into the ones that Git sees. On macOS a "ğ" can have two parts, as
    /// Finder writes it, and Git puts them together. It does the same with its arguments.
    fn compose(&self, pairs: &mut [(&str, String)]) -> Outcome<()> {
        if !cfg!(target_os = "macos") {
            return Ok(());
        }
        let parts = pairs.iter().flat_map(|(_, real)| real.split('/'));
        let parts: BTreeSet<_> = parts.filter(|p| !p.is_ascii()).map(String::from).collect();
        let parts: Vec<_> = parts.into_iter().collect();
        let mut seen = HashMap::new();
        for parts in parts.chunks(NAMES) {
            let (site, index) = (&self.site, &self.index.path);
            let mut cmd = self.place.command(site, &self.dir, index, &[], &self.env);
            cmd.args(["rev-parse", "--sq-quote"]).args(parts);
            let answer = run::run(cmd, Vec::new(), 4 * MIB, self.until)?;
            let answer = words(&String::from_utf8_lossy(&answer));
            if answer.len() != parts.len() {
                return Err("Dosya adları okunamadı. Git’i güncelleyip yeniden dene.".into());
            }
            seen.extend(parts.iter().zip(answer));
        }
        for (_, real) in pairs {
            let parts = real.split('/').map(String::from);
            let parts: Vec<_> = parts.map(|p| seen.get(&p).cloned().unwrap_or(p)).collect();
            *real = parts.join("/");
        }
        Ok(())
    }
}
