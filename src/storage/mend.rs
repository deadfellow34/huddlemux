//! A chat can stand in its place while a pack of it is in the archive: it was packed before
//! its time, or somebody was interrupted while it was taken out. Before one of both goes, it
//! is made sure here that the other one has everything.
use super::{
    card::Card,
    place::{Files, Spot},
    vault::{Vault, foreign, put, there, unpack},
};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

const PART: usize = 128 * 1024;

/// Both have something that the other one has not. They stay as they are.
fn apart() -> io::Error {
    let why = "Arşivde bu sohbetin başka bir hali var, ikisi de olduğu gibi bırakıldı.";
    io::Error::new(io::ErrorKind::AlreadyExists, why)
}
/// The chat is in use. Another time it may work.
pub(super) fn busy(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::ResourceBusy, why.to_owned())
}
/// The pack itself is broken.
pub(super) fn broken(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
    )
}
/// A file that waits under another name until all of them are there.
#[derive(Default)]
pub(super) struct Waiting(Vec<(PathBuf, PathBuf)>);
impl Waiting {
    pub fn add(
        &mut self,
        to: PathBuf,
        ending: &str,
        at: u64,
        from: &mut dyn Read,
    ) -> io::Result<()> {
        let mut name = to.file_name().unwrap_or_default().to_owned();
        name.push(format!(".{ending}"));
        let new = to.with_file_name(name);
        self.0.push((new.clone(), to));
        put(&new, at, from)?.sync_all()
    }
    pub fn has(&self, path: &Path) -> bool {
        self.0.iter().any(|(_, to)| to == path)
    }
    /// Gives them their names, this one last. If that does not work, nothing is left over.
    pub fn settle(mut self, done: io::Result<()>, last: &Path) -> io::Result<()> {
        self.0.sort_by_key(|(_, to)| to == last);
        let done = done.and_then(|()| self.0.iter().try_for_each(|(new, to)| name(new, to)));
        if done.is_err() {
            for (new, _) in &self.0 {
                let _ = fs::remove_file(new);
            }
        }
        done
    }
}
/// Gives a file its name. What has that name already is never written over.
fn name(new: &Path, to: &Path) -> io::Result<()> {
    match fs::hard_link(new, to) {
        Ok(()) => fs::remove_file(new),
        // Not every disk knows a second name for a file.
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists && !there(to) => fs::rename(new, to),
        Err(e) => Err(e),
    }
}
/// Whether a file begins with all of this. It may go on after that.
pub(super) fn begins(path: &Path, from: &mut dyn Read) -> io::Result<bool> {
    let mut live = fs::File::open(path)?;
    let (mut a, mut b) = (vec![0; PART], vec![0; PART]);
    loop {
        let n = from.read(&mut a)?;
        if n == 0 {
            return Ok(true);
        }
        match live.read_exact(&mut b[..n]) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
            read => read?,
        }
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

impl Vault {
    /// Makes sure that a chat in its place has all that its pack has. What is missing beside
    /// its log comes back from there. The chat is locked by whoever calls this.
    pub(super) fn merge(&self, spot: &Spot, card: &Card) -> io::Result<()> {
        let ending = super::vault::fresh("back");
        let mut waiting = Waiting::default();
        let done = unpack(&self.pack_file(&card.id), card.bytes, &mut |item, from| {
            let to = spot.at(&item.name).ok_or_else(foreign)?;
            if !there(&to) {
                spot.way(&to)?;
                return waiting.add(to, &ending, item.at, from);
            }
            // Everything that is said is only added to. Other files may be written anew.
            let grows = to.extension().is_some_and(|end| end == "jsonl");
            match !grows || begins(&to, from)? {
                true => io::copy(from, &mut io::sink()).map(drop),
                false => Err(apart()),
            }
        });
        waiting.settle(done, &spot.log())
    }
    /// The same before the chat is packed anew. Gives its files as they are then.
    pub(super) fn merged(&self, spot: &Spot, project: &str, old: &Card) -> io::Result<Files> {
        if old.project != project {
            return Err(apart());
        }
        match self.merge(spot, old) {
            // Nobody can read it, but it is not for us to throw it away.
            Err(e) if broken(&e) => self.aside(&old.id)?,
            done => done?,
        }
        spot.files()
    }
    /// Puts a broken pack aside, so that the chat can be packed anew.
    pub(super) fn aside(&self, id: &str) -> io::Result<()> {
        let pack = self.pack_file(id);
        let new = pack.with_file_name(super::vault::fresh(id).replace(".tmp-", ".damaged-"));
        fs::rename(pack, new)
    }
}
