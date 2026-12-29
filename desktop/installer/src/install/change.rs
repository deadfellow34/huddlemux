//! One file of the installation: it is written beside its place, checked, and only then put
//! there. What stood there before stays beside it until all files have made it.
use std::{
    fs,
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        System::Com::*,
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface},
};

fn shortcut(tmp: &Path, target: &Path) -> io::Result<()> {
    // SAFETY: this worker initializes an STA and releases the COM objects before uninitializing.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(target))?;
            link.SetWorkingDirectory(&HSTRING::from(target.parent().unwrap()))?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(tmp), true)?;
            Ok(())
        })();
        CoUninitialize();
        result
    }
}

pub(super) struct Change {
    pub dest: PathBuf,
    stage: PathBuf,
    pub backup: PathBuf,
    prev: Option<Vec<u8>>,
    bytes: Option<Vec<u8>>,
    pub moved: bool,
    placed: bool,
}

impl Change {
    pub fn prepare(
        dest: PathBuf,
        remove: bool,
        payload: Option<&[u8]>,
        gui: &Path,
        retry_locks: bool,
    ) -> io::Result<Self> {
        let dir = dest.parent().unwrap();
        fs::create_dir_all(dir)?;
        if dest.is_symlink() || dir.is_symlink() {
            return Err(io::Error::other("link"));
        }
        let prev = if dest.try_exists()? {
            let mut attempts = if retry_locks { 10 } else { 1 };
            loop {
                match fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(0)
                    .open(&dest)
                {
                    Ok(guard) => {
                        drop(guard);
                        break;
                    }
                    Err(e) if attempts > 1 => {
                        attempts -= 1;
                        thread::sleep(Duration::from_millis(150));
                        let _ = e;
                    }
                    Err(e) => return Err(e),
                }
            }
            Some(fs::read(&dest)?)
        } else {
            None
        };
        let tag = format!(
            ".huddlemux-{}-{}",
            std::process::id(),
            dest.file_name().unwrap().to_string_lossy()
        );
        let stage = dir.join(format!("{tag}.tmp.lnk"));
        let backup = dir.join(format!("{tag}.previous"));
        if backup.try_exists()? || stage.try_exists()? {
            return Err(io::Error::other("staging"));
        }
        let mut change = Self {
            dest,
            stage,
            backup,
            prev,
            bytes: None,
            moved: false,
            placed: false,
        };
        if !remove {
            match payload {
                Some(bytes) => {
                    let mut f = fs::File::create_new(&change.stage)?;
                    f.write_all(bytes)?;
                    f.sync_all()?;
                    drop(f);
                    if fs::read(&change.stage)? != bytes {
                        return Err(io::Error::other("verify"));
                    }
                }
                None => shortcut(&change.stage, gui)?,
            }
            change.bytes = Some(fs::read(&change.stage)?);
        }
        Ok(change)
    }

    pub fn apply(&mut self) -> io::Result<()> {
        if let Some(before) = &self.prev {
            if fs::read(&self.dest)? != *before {
                return Err(io::Error::other("changed"));
            }
            fs::rename(&self.dest, &self.backup)?;
            self.moved = true;
        }
        if self.bytes.is_some() {
            fs::hard_link(&self.stage, &self.dest)?;
            self.placed = true;
        }
        Ok(())
    }

    pub fn rollback(&self) -> io::Result<()> {
        if self.placed && self.dest.try_exists()? {
            if fs::read(&self.dest)? != *self.bytes.as_ref().unwrap() {
                return Err(io::Error::other("Hedef değişti"));
            }
            fs::remove_file(&self.dest)?;
        }
        if self.moved {
            if self.dest.try_exists()? {
                return Err(io::Error::other("Hedef dolu"));
            }
            fs::rename(&self.backup, &self.dest)?;
        }
        match &self.prev {
            Some(old) if fs::read(&self.dest)? != *old => {
                Err(io::Error::other("İçerik doğrulanamadı"))
            }
            None if self.dest.try_exists()? => Err(io::Error::other("Yeni dosya kaldı")),
            _ => Ok(()),
        }
    }
}

impl Drop for Change {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.stage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_reports_locked_destination_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("hm-rollback-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("app.exe");
        fs::write(&dest, b"before").unwrap();
        let mut change =
            Change::prepare(dest.clone(), false, Some(b"after"), &dest, false).unwrap();
        change.apply().unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&dest)
            .unwrap();
        assert!(change.rollback().is_err());
        assert_eq!(fs::read(&change.backup).unwrap(), b"before");
        drop(lock);
        change.rollback().unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"before");
        drop(change);
        fs::remove_dir_all(dir).unwrap();
    }
}
