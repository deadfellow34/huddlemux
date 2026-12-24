//! What a list of all copies tells of each. Nothing here changes anything.
use super::super::{
    Path, PathBuf, Result,
    run::{self, Place},
    status::{Take, scan},
};
use super::{Other, home, others};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// For one project or one copy.
const LOOKING: Duration = Duration::from_secs(20);

/// The copies of the project that this folder belongs to, each with its top folder. The first
/// one is the folder of the project itself.
pub fn copies(dir: &Path, cancel: &Arc<AtomicBool>) -> Result<(PathBuf, Vec<Other>)> {
    run::bound(Instant::now() + LOOKING, cancel, || {
        let root = Place::find(dir)?.root;
        let root = home(&root).unwrap_or(root);
        let place = Place::find(&root)?;
        Ok((place.root.clone(), others(&place, &place.root)?))
    })
}
/// Files in this folder with changes that no commit has. An error when Git was too slow: a part
/// of them would look like less work than there is.
pub fn open_work(dir: &Path, cancel: &Arc<AtomicBool>) -> Result<usize> {
    run::bound(Instant::now() + LOOKING, cancel, || {
        let mut count = 0;
        scan(&Place::find(dir)?, true, &mut |_| {
            count += 1;
            Take::Skip
        })?
        .ok_or(run::LATE)?;
        Ok(count)
    })
}
/// Bytes of all files below a folder, and whether that is all of them. Links are not followed.
pub fn size(dir: &Path, cancel: &AtomicBool) -> (u64, bool) {
    let until = Instant::now() + LOOKING;
    let (mut bytes, mut whole) = (0, true);
    let mut folders = vec![dir.to_owned()];
    while let Some(folder) = folders.pop() {
        if cancel.load(Ordering::Relaxed) || Instant::now() > until {
            return (bytes, false);
        }
        let Ok(list) = fs::read_dir(folder) else {
            whole = false;
            continue;
        };
        for entry in list.flatten() {
            // Of a link this tells about the link itself.
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => folders.push(entry.path()),
                Ok(meta) if meta.is_file() => bytes += meta.len(),
                Ok(_) => {}
                Err(_) => whole = false,
            }
        }
    }
    (bytes, whole)
}
