//! Moves files into place, and back again if one of them cannot be moved. New content is written
//! to a folder next to the project's files first, so running out of space changes nothing.
use super::{
    age::Moment,
    home::{delete, folder},
    index::native,
    names::{Node, node, one},
};
use std::{
    cell::OnceCell,
    collections::HashSet,
    fs,
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// One path and what happens to it.
#[derive(Clone, Debug)]
pub(super) struct Step {
    pub path: String,
    /// What is there now. None if nothing may be there.
    pub now: Option<Look>,
    /// What comes back. None if the file goes away.
    pub back: Option<Back>,
}

/// A file as it looks without opening it. If that is the same before and after its content was
/// compared, then nobody wrote to it in between. The index is no help here: its times are only
/// exact to the second for a file that was written twice in one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Look {
    size: u64,
    time: Option<SystemTime>,
    link: bool,
    pub mode: Option<u32>,
    /// None for an empty file. There is nothing to lose, and FAT gives it a new number with
    /// each move.
    #[cfg(unix)]
    node: Option<u64>,
}
impl Look {
    pub fn at(path: &Path) -> Option<Self> {
        let meta = path.symlink_metadata().ok()?;
        Some(Self {
            size: meta.len(),
            time: meta.modified().ok(),
            link: meta.is_symlink(),
            mode: super::disk::mode(&meta),
            #[cfg(unix)]
            node: (meta.len() > 0).then(|| std::os::unix::fs::MetadataExt::ino(&meta)),
        })
    }
}

/// Old content: a part of the file that holds all of it, and how the file looked on disk.
#[derive(Clone, Debug)]
pub(super) struct Back {
    pub at: u64,
    pub len: u64,
    pub link: bool,
    /// Lines ended in CR LF, although Git keeps them with LF.
    pub crlf: bool,
    /// Only some lines did. Which ones is not known.
    pub mixed: bool,
    /// Permission bits. None for links, and on Windows.
    pub mode: Option<u32>,
}

/// The files that go away before the first one comes back.
pub(super) struct Going<'a> {
    dir: &'a Path,
    paths: HashSet<String>,
    nodes: OnceCell<HashSet<Node>>,
}
impl<'a> Going<'a> {
    pub fn new(dir: &'a Path, paths: HashSet<String>) -> Self {
        let nodes = OnceCell::new();
        Self { dir, paths, nodes }
    }
    /// Whether a file can be created at `path` once they are away.
    pub fn free(&self, path: &str) -> bool {
        for (n, _) in path.match_indices('/') {
            match self.dir.join(&path[..n]).symlink_metadata() {
                Ok(meta) if meta.is_dir() => {}
                // Nothing is below a missing folder, and nothing is left below a file that goes.
                Err(e) if e.kind() == ErrorKind::NotFound => return true,
                _ => return self.paths.contains(&path[..n]),
            }
        }
        let place = self.dir.join(path);
        match place.symlink_metadata() {
            Ok(meta) if meta.is_dir() => self.fill(path),
            Ok(_) => self.has(&place),
            Err(e) => e.kind() == ErrorKind::NotFound,
        }
    }
    /// The turn may have changed only the spelling of a name. Then the file in the way is one
    /// that goes.
    fn has(&self, place: &Path) -> bool {
        let nodes = self.nodes.get_or_init(|| {
            let nodes = self.paths.iter().map(|p| node(&self.dir.join(p)));
            nodes.flatten().collect()
        });
        node(place).is_some_and(|n| nodes.contains(&n))
    }
    /// Whether a folder has no other files.
    fn fill(&self, path: &str) -> bool {
        let Ok(rows) = fs::read_dir(self.dir.join(path)) else {
            return false;
        };
        for row in rows {
            let Some((name, kind)) = row
                .ok()
                .and_then(|r| Some((r.file_name(), r.file_type().ok()?)))
            else {
                return false;
            };
            let path = format!("{path}/{}", name.to_string_lossy());
            if !(self.paths.contains(path.as_str()) || kind.is_dir() && self.fill(&path)) {
                return false;
            }
        }
        true
    }
}

/// Folders around `now` that the turn renamed, for a file that was called `then` before. They
/// are as old as they were, so their age does not tell that the turn put them there.
pub(super) fn moved<'a>(dir: &Path, then: &str, now: &'a str) -> Vec<&'a str> {
    let folders = then.rmatch_indices('/').zip(now.rmatch_indices('/'));
    folders
        .map(|((a, _), (b, _))| (&then[..a], &now[..b]))
        .filter(|(old, new)| {
            let place = dir.join(old);
            old != new && (place.symlink_metadata().is_err() || one(&place, &dir.join(new)))
        })
        .map(|(_, new)| new)
        .collect()
}

/// Replaces all files, or none of them. `since` is when the first snapshot was taken, `renamed`
/// are the folders of [`moved`]. Returns the staging folder if it could not be deleted.
pub(super) fn all(
    dir: &Path,
    steps: &[Step],
    content: &Path,
    since: Moment,
    renamed: &HashSet<&str>,
) -> Result<Option<PathBuf>, String> {
    let id = crate::cache::hash((SystemTime::now(), std::process::id()));
    let mut work = Work {
        dir,
        desk: dir.join(format!(".huddlemux-geri-{id:016x}")),
        since,
        renamed,
        done: Vec::new(),
    };
    if let Err(e) = work.write(steps, content) {
        delete(&work.desk);
        return Err(format!(
            "Eski içerik yazılamadı. Hiçbir dosyaya dokunulmadı. Disk alanını ve klasör izinlerini denetle. {e}"
        ));
    }
    match work.replace(steps) {
        Ok(()) => Ok((!delete(&work.desk)).then_some(work.desk)),
        Err(reason) => Err(work.undo(&reason)),
    }
}

enum Done {
    Moved { from: PathBuf, to: PathBuf },
    Made(PathBuf),
    Removed(PathBuf),
}

struct Work<'a> {
    dir: &'a Path,
    /// New files wait here, and the replaced ones stay here until everything worked.
    desk: PathBuf,
    since: Moment,
    renamed: &'a HashSet<&'a str>,
    done: Vec<Done>,
}

impl Work<'_> {
    fn write(&self, steps: &[Step], content: &Path) -> io::Result<()> {
        // Old content can be secret, and the files do not have their own permissions yet.
        folder(&self.desk)?;
        // Keeps Git and other programs that follow its rules from looking at the files here.
        fs::write(self.desk.join(".gitignore"), "*\n")?;
        let mut source = fs::File::open(content).ok();
        for (n, step) in steps.iter().enumerate() {
            let Some(back) = &step.back else { continue };
            let source = source.as_mut().ok_or(ErrorKind::NotFound)?;
            source.seek(SeekFrom::Start(back.at))?;
            let mut data = source.take(back.len);
            let file = self.new_file(n);
            if back.link {
                let mut target = Vec::new();
                data.read_to_end(&mut target)?;
                let target = native(&target).ok_or(ErrorKind::InvalidData)?;
                symlink(&target, &file, self.dir.join(&step.path).parent())?;
                continue;
            }
            let mut out = io::BufWriter::new(fs::File::create_new(&file)?);
            if back.crlf {
                returns(data, &mut out)?;
            } else {
                io::copy(&mut data, &mut out)?;
            }
            out.into_inner().map_err(io::IntoInnerError::into_error)?;
            permit(&file, back.mode)?;
        }
        Ok(())
    }
    fn new_file(&self, n: usize) -> PathBuf {
        self.desk.join(format!("yeni-{n}"))
    }
    fn old(&self) -> PathBuf {
        self.desk.join("eski")
    }

    /// Created files go first, because an old file may need the name of a new folder.
    fn replace(&mut self, steps: &[Step]) -> Result<(), String> {
        for step in steps.iter().filter(|s| s.back.is_none()) {
            self.away(step)?;
            self.prune(&step.path);
        }
        for (n, step) in steps.iter().enumerate().filter(|(_, s)| s.back.is_some()) {
            if step.now.is_some() {
                self.away(step)?;
            } else {
                self.folders(&step.path)?;
                self.clear(self.dir.join(&step.path))
                    .map_err(|e| failed(&step.path, &e))?;
            }
            self.put(n, step)?;
        }
        Ok(())
    }

    /// The files keep their names, so that a user finds them if they cannot be put back.
    fn away(&mut self, step: &Step) -> Result<(), String> {
        let from = self.dir.join(&step.path);
        let to = self.old().join(&step.path);
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder).map_err(|e| failed(&step.path, &e))?;
        }
        self.shift(from, to.clone(), &step.path)?;
        // Looking at the file after it was moved leaves no gap for a last change.
        (Look::at(&to) == step.now)
            .then_some(())
            .ok_or_else(|| format!("{} tam bu sırada değişti.", step.path))
    }
    fn put(&mut self, n: usize, step: &Step) -> Result<(), String> {
        let to = self.dir.join(&step.path);
        self.shift(self.new_file(n), to, &step.path)
    }
    /// A plain rename would replace a file that appeared at the target in the meantime.
    fn shift(&mut self, from: PathBuf, to: PathBuf, name: &str) -> Result<(), String> {
        if to.symlink_metadata().is_ok() {
            return Err(format!(
                "{name} için yer dolu. Tam bu sırada bir dosya oluştu."
            ));
        }
        fs::rename(&from, &to).map_err(|e| failed(name, &e))?;
        self.done.push(Done::Moved { from, to });
        Ok(())
    }

    /// Removes folders that the turn created and that are empty now. A folder that was there
    /// before stays.
    fn prune(&mut self, path: &str) {
        for (n, _) in path.rmatch_indices('/') {
            let folder = self.dir.join(&path[..n]);
            let new = self.since.knew(&folder) == Some(false);
            let new = new || self.renamed.contains(&path[..n]);
            if !new || fs::remove_dir(&folder).is_err() {
                return;
            }
            self.done.push(Done::Removed(folder));
        }
    }
    /// Removes empty folders from the place of an old file. Anything else in there is an error.
    fn clear(&mut self, folder: PathBuf) -> io::Result<()> {
        if !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Ok(());
        }
        for row in fs::read_dir(&folder)? {
            self.clear(row?.path())?;
        }
        fs::remove_dir(&folder)?;
        self.done.push(Done::Removed(folder));
        Ok(())
    }
    fn folders(&mut self, path: &str) -> Result<(), String> {
        for (n, _) in path.match_indices('/') {
            let folder = self.dir.join(&path[..n]);
            match fs::create_dir(&folder) {
                Ok(()) => self.done.push(Done::Made(folder)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => {
                    let name = &path[..n];
                    return Err(format!(
                        "{name} klasörü oluşturulamadı. İzinlerini denetle. {e}"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Takes back every step, last one first, and says what could not be taken back.
    fn undo(&mut self, reason: &str) -> String {
        let mut stuck = Vec::new();
        for step in self.done.drain(..).rev() {
            let (path, ok) = match &step {
                Done::Moved { from, to } => {
                    let free = from.symlink_metadata().is_err();
                    (from, free && fs::rename(to, from).is_ok())
                }
                Done::Made(path) => (path, fs::remove_dir(path).is_ok()),
                Done::Removed(path) => (path, fs::create_dir(path).is_ok()),
            };
            if !ok {
                let name = path.strip_prefix(self.dir).unwrap_or(path);
                stuck.push(name.display().to_string());
            }
        }
        if stuck.is_empty() {
            delete(&self.desk);
            return format!("{reason} Geri alma durdu, bütün dosyalar yerinde. Yeniden dene.");
        }
        format!(
            "{reason} Geri alma yarıda kaldı. Şunlar yerine konamadı: {}. Kaldırılan dosyalar burada duruyor, onları elle geri taşı: {}",
            stuck.join(", "),
            self.old().display()
        )
    }
}

fn failed(name: &str, e: &io::Error) -> String {
    format!("{name} değiştirilemedi. Başka bir programda açıksa kapat, izinlerini denetle. {e}")
}

/// Some file systems know no permissions and refuse to change them, so equal ones stay.
#[cfg(unix)]
fn permit(file: &Path, wanted: Option<u32>) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    match wanted {
        Some(new) if super::disk::mode(&file.symlink_metadata()?) != wanted => {
            fs::set_permissions(file, fs::Permissions::from_mode(new))
        }
        _ => Ok(()),
    }
}
#[cfg(not(unix))]
fn permit(_: &Path, _: Option<u32>) -> io::Result<()> {
    Ok(())
}

/// Puts a CR before every LF that has none.
fn returns(data: impl Read, out: &mut impl Write) -> io::Result<()> {
    let mut last = 0;
    for byte in io::BufReader::new(data).bytes() {
        let byte = byte?;
        if byte == b'\n' && last != b'\r' {
            out.write_all(b"\r")?;
        }
        out.write_all(&[byte])?;
        last = byte;
    }
    Ok(())
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path, _: Option<&Path>) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}
/// Windows has two kinds of links and wants to know what the target is.
#[cfg(windows)]
fn symlink(target: &Path, link: &Path, folder: Option<&Path>) -> io::Result<()> {
    if folder.is_some_and(|f| f.join(target).is_dir()) {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

/// The rest of the module cannot make these things happen: somebody else writes exactly while
/// the files are moved.
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    const NAMES: [&str; 2] = ["klasör/ğ.txt", "öbür.txt"];

    /// Two files that contain their names, and a staging folder.
    fn folder() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let id = crate::cache::hash((SystemTime::now(), std::process::id(), n));
        let dir = std::env::temp_dir().join(format!("huddlemux-geri-testi-{id:016x}"));
        fs::create_dir_all(dir.join("klasör")).unwrap();
        fs::create_dir(dir.join("geçici")).unwrap();
        for name in NAMES {
            fs::write(dir.join(name), name).unwrap();
        }
        dir
    }
    fn work<'a>(dir: &'a Path, renamed: &'a HashSet<&'a str>) -> Work<'a> {
        Work {
            dir,
            desk: dir.join("geçici"),
            since: Moment::now(&dir.join("an")),
            renamed,
            done: Vec::new(),
        }
    }
    fn goes(dir: &Path, name: &str) -> Step {
        Step {
            path: name.into(),
            now: Look::at(&dir.join(name)),
            back: None,
        }
    }

    #[test]
    fn a_file_that_cannot_go_back_is_kept_and_named() {
        let (dir, none) = (folder(), HashSet::new());
        let mut work = work(&dir, &none);
        for name in NAMES {
            work.away(&goes(&dir, name)).unwrap();
        }
        fs::write(dir.join("klasör/ğ.txt"), "yeni gelen").unwrap();
        let text = work.undo("Bir şey oldu.");
        let read = |path: &str| fs::read_to_string(dir.join(path)).unwrap();
        assert_eq!(read("öbür.txt"), "öbür.txt");
        assert_eq!(read("klasör/ğ.txt"), "yeni gelen");
        assert_eq!(read("geçici/eski/klasör/ğ.txt"), "klasör/ğ.txt");
        let old = dir.join("geçici").join("eski");
        assert_eq!(
            text.replace('\\', "/"),
            format!(
                "Bir şey oldu. Geri alma yarıda kaldı. Şunlar yerine konamadı: klasör/ğ.txt. Kaldırılan dosyalar burada duruyor, onları elle geri taşı: {}",
                old.display()
            )
            .replace('\\', "/")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_change_at_the_last_moment_stays() {
        let (dir, none) = (folder(), HashSet::new());
        let mut work = work(&dir, &none);
        let steps = NAMES.map(|name| goes(&dir, name));
        fs::write(dir.join("öbür.txt"), "az önce yazıldı").unwrap();
        let reason = work.replace(&steps).unwrap_err();
        assert_eq!(reason, "öbür.txt tam bu sırada değişti.");
        let text = work.undo(&reason);
        assert!(
            text.ends_with("Geri alma durdu, bütün dosyalar yerinde. Yeniden dene."),
            "{text}"
        );
        let read = |path: &str| fs::read_to_string(dir.join(path)).unwrap();
        assert_eq!(read("klasör/ğ.txt"), "klasör/ğ.txt");
        assert_eq!(read("öbür.txt"), "az önce yazıldı");
        assert!(!dir.join("geçici").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    /// FAT does this to an empty file that is only moved.
    #[test]
    fn an_empty_file_with_a_new_number_has_not_changed() {
        let (dir, none) = (folder(), HashSet::new());
        let file = dir.join("öbür.txt");
        fs::write(&file, "").unwrap();
        let step = goes(&dir, "öbür.txt");
        let time = file.metadata().unwrap().modified().unwrap();
        // The old file still has its number, so the new one gets another.
        fs::rename(&file, dir.join("başka.txt")).unwrap();
        fs::write(&file, "").unwrap();
        let new = fs::File::options().write(true).open(&file).unwrap();
        new.set_modified(time).unwrap();
        drop(new);
        work(&dir, &none).away(&step).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// Old content can be secret, and it lies here before it gets its own permissions.
    #[cfg(unix)]
    #[test]
    fn only_the_user_can_open_the_staging_folder() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, none) = (folder(), HashSet::new());
        let mut work = work(&dir, &none);
        work.desk = dir.join("yeni masa");
        work.write(&[], &dir.join("öbür.txt")).unwrap();
        let mode = work.desk.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_just_appeared_is_not_replaced() {
        let (dir, none) = (folder(), HashSet::new());
        let mut work = work(&dir, &none);
        let step = goes(&dir, "yok.txt");
        fs::write(work.new_file(0), "eski içerik").unwrap();
        fs::write(dir.join("yok.txt"), "yeni gelen").unwrap();
        let reason = work.put(0, &step).unwrap_err();
        assert!(reason.starts_with("yok.txt için yer dolu."), "{reason}");
        assert_eq!(
            fs::read_to_string(dir.join("yok.txt")).unwrap(),
            "yeni gelen"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
