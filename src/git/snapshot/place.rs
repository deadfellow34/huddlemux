//! A Git folder of our own. Git writes its index files and objects here and has nothing to
//! write in the user's repository: no refs, hooks, configuration or service of the user apply.
use super::{
    MIB, Outcome,
    home::{delete, folder},
    index::bytes,
    site::{Env, Site},
};
use crate::system::private;
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// Always the same, whatever the user configured. The three write settings trade safety after a
/// power cut for speed: this folder never outlives its process.
const FIXED: [&str; 12] = [
    "color.ui=false",
    "core.compression=0",
    "core.createObject=rename",
    "core.fsmonitor=false",
    "core.fsync=none",
    "core.hooksPath=/dev/null",
    "core.quotePath=false",
    "core.safecrlf=false",
    // Makes Git notice files that exist although they are marked as not checked out.
    "core.sparseCheckout=true",
    "core.splitIndex=false",
    "core.untrackedCache=false",
    "gc.auto=0",
];

/// Files are recorded as they are. Git would refuse one whose encoding is not the expected one,
/// which happens easily when an agent writes UTF-8 everywhere.
const AS_IS: &[u8] = b"\n* !ident !working-tree-encoding\n";

/// Nobody writes a longer list of rules by hand.
const RULES: u64 = 4 * MIB;

/// Shared by all snapshots whose content lies in it. The last one deletes the folder.
#[derive(Debug)]
pub(super) struct Place {
    pub path: PathBuf,
    empty: PathBuf,
    used: AtomicU64,
    total: Arc<AtomicU64>,
}
impl Drop for Place {
    fn drop(&mut self) {
        delete(&self.path);
        self.total
            .fetch_sub(self.used.load(Ordering::Relaxed), Ordering::Relaxed);
    }
}

/// An index file in a place. It goes away with the last snapshot that uses it.
#[derive(Debug)]
pub(super) struct File {
    pub path: PathBuf,
}
impl Drop for File {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        // Only there if Git was stopped while it wrote the index.
        let _ = fs::remove_file(lock(&self.path));
    }
}
fn lock(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    name.into()
}

/// The least that Git accepts as a Git folder. A proposal can outlive the store and must not
/// bring its deleted folder back, so the parent has to exist.
fn skeleton(path: &Path, sha256: bool) -> io::Result<()> {
    folder(path)?;
    for name in ["refs", "objects/info", "objects/pack", "info"] {
        private(&path.join(name))?;
    }
    fs::write(path.join("HEAD"), "ref: refs/heads/huddlemux\n")?;
    let format = if sha256 {
        "[core]\n\trepositoryformatversion = 1\n\tbare = false\n[extensions]\n\tobjectformat = sha256\n"
    } else {
        "[core]\n\trepositoryformatversion = 0\n\tbare = false\n"
    };
    fs::write(path.join("config"), format)
}

/// A file of the user with rules. Only a normal one is read, because a pipe could take forever.
fn rules(path: &Path) -> io::Result<Vec<u8>> {
    match fs::metadata(path) {
        Ok(meta) if !meta.is_file() => Ok(Vec::new()),
        Ok(meta) if meta.len() > RULES => Err(io::ErrorKind::FileTooLarge.into()),
        Ok(_) => fs::read(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Another snapshot of the same folder may be reading this file right now.
pub(super) fn write(path: &Path, data: &[u8], number: u64) -> io::Result<()> {
    if fs::read(path).is_ok_and(|old| old == data) {
        return Ok(());
    }
    let new = path.with_extension(number.to_string());
    fs::write(&new, data)?;
    fs::rename(new, path)
}

impl Place {
    /// `empty` is an empty file that stands in for the user's global configuration.
    pub fn create(
        path: PathBuf,
        sha256: bool,
        empty: &Path,
        total: &Arc<AtomicU64>,
    ) -> io::Result<Self> {
        let place = Self {
            path,
            empty: empty.into(),
            used: AtomicU64::new(0),
            total: total.clone(),
        };
        skeleton(&place.path, sha256)?;
        skeleton(&place.rules(), sha256)?;
        Ok(place)
    }
    /// A second Git folder without files. It only knows the user's attribute rules.
    pub fn rules(&self) -> PathBuf {
        self.path.join("rules")
    }
    pub fn objects(&self) -> PathBuf {
        self.path.join("objects")
    }
    /// Counts what was recorded here, so that old content can be dropped in time.
    pub fn grow(&self, bytes: u64) {
        self.used.fetch_add(bytes, Ordering::Relaxed);
        self.total.fetch_add(bytes, Ordering::Relaxed);
    }
    pub fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }
    /// The ignore and attribute rules that live in the user's Git folder instead of a file.
    /// `own` is one more ignore rule.
    pub fn copy_rules(&self, site: &Site, own: &[u8], number: u64) -> Outcome<()> {
        let rules = |from: &Path, more: &[u8]| match rules(from) {
            Ok(data) => Ok([&data, more].concat()),
            Err(e) => {
                let from = from.display();
                Err(format!(
                    "{from} okunamadı. İznini ve boyutunu denetleyip yeniden dene. {e}"
                ))
            }
        };
        let files = [
            (self.path.join("info/exclude"), rules(&site.exclude, own)?),
            (
                self.path.join("info/attributes"),
                rules(&site.attributes, AS_IS)?,
            ),
            (
                self.rules().join("info/attributes"),
                rules(&site.attributes, b"")?,
            ),
        ];
        for (to, rules) in files {
            write(&to, &rules, number)
                .map_err(|e| format!("Değişiklik kaydı yazılamadı. Disk alanını denetle. {e}"))?;
        }
        Ok(())
    }
    /// `reads` are object folders that Git may look into. It writes only into its own. Leave
    /// them out for a command that writes objects: Git renews the time of those it finds there.
    pub fn command(
        &self,
        site: &Site,
        dir: &Path,
        index: &Path,
        reads: &[&Path],
        extra: &Env,
    ) -> Command {
        let mut git = Command::new("git");
        for (name, _) in env::vars_os() {
            let text = name.to_string_lossy().to_ascii_uppercase();
            if text.starts_with("GIT_") && text != "GIT_EXEC_PATH" {
                git.env_remove(name);
            }
        }
        git.current_dir(dir).arg("--no-pager");
        for row in FIXED.iter().copied().map(String::from) {
            git.args(["-c", &row]);
        }
        for row in &site.settings.pass {
            git.args(["-c", row]);
        }
        // Git before 2.32 still reads the user's global file. An empty command does nothing.
        for name in &site.settings.filters {
            if !name.contains(['=', '\n']) {
                for rest in ["clean=", "process=", "required=false"] {
                    git.args(["-c", &format!("filter.{name}.{rest}")]);
                }
            }
        }
        git.envs(extra.iter().map(|(k, v)| (k, v)))
            .env("GIT_CONFIG_GLOBAL", &self.empty)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_DIR", &self.path)
            .env("GIT_WORK_TREE", &site.root)
            .env("GIT_INDEX_FILE", index)
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C");
        if !reads.is_empty() {
            git.env("GIT_ALTERNATE_OBJECT_DIRECTORIES", joined(reads));
        }
        git
    }
}

/// Quoted, because the list has separators that a folder name may contain as well.
fn joined(paths: &[&Path]) -> OsString {
    let mut list = Vec::new();
    for path in paths {
        if !list.is_empty() {
            list.push(if cfg!(windows) { b';' } else { b':' });
        }
        list.push(b'"');
        for b in bytes(path) {
            match b {
                b'\n' => list.extend(b"\\n"),
                b'"' | b'\\' => list.extend([b'\\', b]),
                _ => list.push(b),
            }
        }
        list.push(b'"');
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(list)
    }
    #[cfg(not(unix))]
    {
        String::from_utf8_lossy(&list).into_owned().into()
    }
}
