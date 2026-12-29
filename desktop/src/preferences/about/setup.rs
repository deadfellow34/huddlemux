//! The setup file on this computer: it lies in a new folder of its own among the data of
//! Huddlemux, and is looked at again right before it is started.
use super::{
    latest::Version,
    release::{self, Digest},
};
use huddlemux_core::{digest::sha256, remote::random_code, system};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const FOLDER: &str = "update";
/// What the setup of a newer version understands: it opens its window, renews what is
/// installed and starts Huddlemux again. `desktop/installer/src/main.rs` knows the same word.
const ORDER: &str = "--update";
/// Another window may still be working with a younger one.
const OLD: Duration = Duration::from_secs(60 * 60);
const CHANGED: &str = "Kurulum dosyası indirildikten sonra değişti. Silindi, yeniden indir.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub version: Version,
    path: PathBuf,
    digest: Digest,
}
fn folder() -> Result<PathBuf, String> {
    // A test never writes among the data of the user.
    if cfg!(test) {
        let name = format!("hmux-update-{}", std::process::id());
        return Ok(std::env::temp_dir().join(name));
    }
    Ok(system::own()?.join(FOLDER))
}
pub(super) fn keep(version: Version, bytes: &[u8], digest: Digest) -> Result<Setup, String> {
    keep_in(&folder()?, version, bytes, digest)
}
fn keep_in(base: &Path, version: Version, bytes: &[u8], digest: Digest) -> Result<Setup, String> {
    let failed = |e: io::Error| {
        let full = e.kind() == io::ErrorKind::StorageFull;
        let why = if full {
            "Diskte yer aç."
        } else {
            "Huddlemux klasörünün iznini denetle."
        };
        format!("Kurulum dosyası kaydedilemedi. {why}")
    };
    // Nobody can have put another program or a library beside it: the folder is new.
    let dir = base.join(random_code()?);
    system::private(base).map_err(failed)?;
    fs::create_dir(&dir).map_err(failed)?;
    let path = dir.join(release::setup_name(version));
    let write = || {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(bytes)?;
        file.sync_all()
    };
    if let Err(e) = write() {
        let _ = fs::remove_dir_all(&dir);
        return Err(failed(e));
    }
    Ok(Setup {
        version,
        path,
        digest,
    })
}
/// Nobody can write to it, rename it or delete it as long as this is open.
fn sealed(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        /// FILE_SHARE_READ: Windows itself has to read it to start it.
        const READ: u32 = 1;
        options.share_mode(READ);
    }
    options.open(path)
}
impl Setup {
    /// The file as it was checked, held so that it stays so. It lies alone: Windows would
    /// load a library that somebody has put beside it.
    fn hold(&self) -> Result<File, String> {
        let look = || {
            let file = sealed(&self.path).ok()?;
            let mut beside = fs::read_dir(self.path.parent()?).ok()?;
            beside.next()?.ok()?;
            if beside.next().is_some() {
                return None;
            }
            let mut bytes = Vec::new();
            let most = release::MOST + 1;
            (&file).take(most).read_to_end(&mut bytes).ok()?;
            (sha256(&bytes) == self.digest).then_some(file)
        };
        look().ok_or_else(|| {
            self.forget();
            CHANGED.to_owned()
        })
    }
    /// Starts it. It closes the windows of Huddlemux itself, and each may ask its user first.
    pub(super) fn start(&self) -> Result<(), String> {
        if !self.version.newer() {
            return Err("Bu sürüm zaten kurulu.".into());
        }
        let held = self.hold()?;
        let dir = self.path.parent().unwrap_or(&self.path);
        let started = std::process::Command::new(&self.path)
            .arg(ORDER)
            .current_dir(dir)
            .spawn();
        drop(held);
        started.map(|_| ()).map_err(|_| {
            "Kurulum başlatılamadı. Windows ya da virüs koruman engellemiş olabilir.".into()
        })
    }
    pub(super) fn forget(&self) {
        if let Some(dir) = self.path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}
/// Takes away what updates of the past have left. One that cannot go yet goes another time.
pub(super) fn sweep() {
    if let Ok(base) = folder() {
        sweep_in(&base, OLD)
    }
}
fn sweep_in(base: &Path, old: Duration) {
    let Ok(rows) = fs::read_dir(base) else {
        return;
    };
    for row in rows.flatten() {
        let age = row.metadata().and_then(|m| m.modified());
        let age = age.ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age >= old) {
            let _ = fs::remove_dir_all(row.path());
        }
    }
    let _ = fs::remove_dir(base);
}
/// Whether this window is the installed one. Another copy would stay as old as it is.
pub(super) fn installed() -> bool {
    #[cfg(windows)]
    {
        let own = std::env::current_exe().ok();
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        base.zip(own).is_some_and(|(base, own)| {
            let there = base.join(r"Programs\Huddlemux Desktop\huddlemux-desktop.exe");
            there.as_os_str().eq_ignore_ascii_case(own.as_os_str())
        })
    }
    #[cfg(not(windows))]
    false
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
