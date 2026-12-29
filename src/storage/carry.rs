//! A chat goes on in another account of Claude Code: all of it is copied to the folder of
//! that one, compared, and never written over anything there.
use super::{
    Places, live,
    mend::{Waiting, begins, busy},
    place::{self, Spot},
    vault::{foreign, fresh, there},
};
use crate::{system, time};
use std::{
    fs,
    io::{self, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// In the name of a file that waits to be complete.
const LEFT: &str = ".carry.tmp-";
/// What Claude Code keeps of a chat elsewhere in its folder, one folder for each: the task
/// list, and the files as they were before it changed them.
const BESIDE: [&str; 2] = ["tasks", "file-history"];
const MOST: usize = 20_000;

/// Gives the log in the other folder. None when a chat with this name stands there that has
/// gone another way: then nothing is changed. Whoever calls this holds the lock of the chat.
pub(crate) fn carry(from: &Places, to: &Places, id: &str) -> io::Result<Option<PathBuf>> {
    for places in [from, to] {
        places.vault().back(&places.projects(), id)?;
    }
    let log = live(&from.projects(), id).ok_or(io::ErrorKind::NotFound)?;
    let project = log.parent().and_then(|dir| dir.file_name());
    let project = project.and_then(|name| name.to_str()).ok_or_else(foreign)?;
    let old = Spot::new(&from.projects(), project, id).ok_or_else(foreign)?;
    if place::one_name(project) {
        system::private(&to.projects().join(project))?
    }
    let new = Spot::new(&to.projects(), project, id).ok_or_else(foreign)?;
    new.sweep_up(LEFT)?;
    let files = old.files()?;
    let mut waiting = Waiting::default();
    // Those that are there and only have to go on, the log last.
    let mut behind = Vec::new();
    let done = (|| {
        for file in &files.0 {
            let (source, target) = (old.at(&file.name), new.at(&file.name));
            let (source, target) = source.zip(target).ok_or_else(foreign)?;
            if !there(&target) {
                new.way(&target)?;
                add(&mut waiting, &source, target)?;
            } else if target.extension().is_some_and(|end| end == "jsonl") {
                match stands(&source, &target)? {
                    Stands::Behind => behind.push((source, target)),
                    Stands::Whole => {}
                    Stands::Apart => return Ok(false),
                }
            }
        }
        for name in BESIDE {
            aside(&mut waiting, &from.claude, &to.claude, name, id)?
        }
        match old.files()? == files {
            true => Ok(true),
            false => Err(busy("Sohbet bu sırada değişti.")),
        }
    })();
    match done {
        Ok(true) => waiting.settle(Ok(()), &new.log())?,
        Ok(false) => {
            // Nothing of it stays.
            let _ = waiting.settle(Err(foreign()), &new.log());
            return Ok(None);
        }
        Err(e) => return waiting.settle(Err(e), &new.log()).map(|()| None),
    }
    for (source, target) in &behind {
        go_on(source, target)?
    }
    for file in files.0.iter().filter(|file| file.name.ends_with(".jsonl")) {
        let (source, target) = (old.at(&file.name), new.at(&file.name));
        let (source, target) = source.zip(target).ok_or_else(foreign)?;
        if !begins(&target, &mut fs::File::open(source)?)? {
            return Err(io::Error::other("Kopya sohbetle aynı çıkmadı."));
        }
    }
    // The one that was written last is where the chat goes on.
    let log = new.log();
    let file = fs::OpenOptions::new().append(true).open(&log)?;
    file.set_modified(SystemTime::now())?;
    Ok(Some(log))
}

enum Stands {
    /// All that is there is the beginning of the chat.
    Behind,
    /// It has everything, or more.
    Whole,
    Apart,
}
fn stands(source: &Path, target: &Path) -> io::Result<Stands> {
    let meta = fs::symlink_metadata(target)?;
    if !meta.is_file() {
        return Err(foreign());
    }
    let (longer, shorter, stands) = match meta.len() < source.metadata()?.len() {
        true => (source, target, Stands::Behind),
        false => (target, source, Stands::Whole),
    };
    let same = begins(longer, &mut fs::File::open(shorter)?)?;
    Ok(if same { stands } else { Stands::Apart })
}
/// Adds what is missing at the end. When that is interrupted, what stands there still is a
/// beginning, and the next time goes on from it.
fn go_on(source: &Path, target: &Path) -> io::Result<()> {
    let mut to = fs::OpenOptions::new().append(true).open(target)?;
    let mut from = fs::File::open(source)?;
    from.seek(SeekFrom::Start(to.metadata()?.len()))?;
    io::copy(&mut from, &mut to)?;
    to.sync_all()
}
fn add(waiting: &mut Waiting, source: &Path, target: PathBuf) -> io::Result<()> {
    let now = time::now().max(0) as u64;
    let ending = fresh("carry");
    waiting.add(target, &ending, now, &mut fs::File::open(source)?)
}
/// The files of a chat in a folder beside the chats, as far as they are not there yet.
fn aside(waiting: &mut Waiting, from: &Path, to: &Path, name: &str, id: &str) -> io::Result<()> {
    let (from, to) = (from.join(name).join(id), to.join(name));
    let real = |dir: &Path| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir());
    if !real(&from) || there(&to) && !real(&to) {
        return Ok(());
    }
    let to = to.join(id);
    if there(&to) && !real(&to) {
        return Ok(());
    }
    system::private(&to)?;
    for item in fs::read_dir(from)?.take(MOST) {
        let item = item?;
        let target = to.join(item.file_name());
        if item.file_type()?.is_file() && !there(&target) {
            add(waiting, &item.path(), target)?
        }
    }
    Ok(())
}
