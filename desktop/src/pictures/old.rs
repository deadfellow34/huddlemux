//! The pictures of old messages. What only the log holds becomes a file again: the
//! window, the program of the system and a second message all take files.
use super::{Shot, next, paste};
use crate::platform;
use huddlemux_core::{
    cache,
    picture::{self, Picture, Sent},
    system,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Begins the name of every such file.
const NAME: &str = "gecmis-";

/// Writes the ones that the log holds. It takes a moment, so not in the window.
pub(crate) fn unpack(sent: &mut [Sent]) {
    let own = || system::own().map(|own| own.join(paste::FOLDER));
    for picture in sent {
        if let Sent::Data(bytes) = picture
            && platform::keeps()
            && let Ok(dir) = own()
            && let Ok(path) = keep(&dir, bytes)
        {
            *picture = Sent::File(path)
        }
    }
}
/// The same picture always gets the same file.
fn keep(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let kind = picture::ending(bytes).ok_or(io::ErrorKind::InvalidData)?;
    let path = dir.join(format!("{NAME}{:016x}.{kind}", cache::hash(bytes)));
    let len = bytes.len() as u64;
    if fs::symlink_metadata(&path).is_ok_and(|about| about.is_file() && about.len() == len) {
        // It is needed again, so it stays longer.
        let file = fs::File::options().write(true).open(&path)?;
        file.set_modified(SystemTime::now())?;
        return Ok(path);
    }
    system::private(dir)?;
    system::atomic(&path, bytes).map(|()| path)
}
/// A file that `keep` wrote.
pub(super) fn own(path: &Path) -> bool {
    paste::named(path, NAME)
}
/// What is left of them, as they stand over the message.
pub(crate) fn shots(sent: &[Sent]) -> Vec<Shot> {
    let shot = |sent: &Sent| match sent {
        Sent::File(path) => Some(Shot::new(next(), Picture::kept(path.clone()))),
        Sent::Data(_) => None,
    };
    sent.iter().filter_map(shot).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-";

    #[test]
    fn a_picture_out_of_a_log_becomes_one_private_file() {
        let name = format!("ortak-old-{}", std::process::id());
        let home = std::env::temp_dir().join(name);
        let dir = home.join(paste::FOLDER);
        let first = keep(&dir, PNG).unwrap();
        assert_eq!(fs::read(&first).unwrap(), PNG);
        assert!(own(&first) && !own(Path::new("/a/gecmis-1.png")));
        assert_eq!(first.extension().unwrap(), "png");
        assert_eq!(keep(&dir, PNG).unwrap(), first);
        // One that was cut is written anew.
        fs::write(&first, b"x").unwrap();
        assert_eq!(keep(&dir, PNG).unwrap(), first);
        assert_eq!(fs::read(&first).unwrap(), PNG);
        assert!(keep(&dir, b"%PDF-1.7").is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&dir), mode(&first)), (0o700, 0o600));
        }
        fs::remove_dir_all(&home).unwrap();
    }
}
