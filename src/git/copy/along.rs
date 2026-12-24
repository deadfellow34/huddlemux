//! Files that Git ignores and that a copy needs all the same, such as `.env`. The project names
//! them in `.worktreeinclude`, with the rules of a `.gitignore`, or the user picks them.
//!
//! Only ordinary files are copied, never a link and never through one, and only as long as Git
//! ignores them in the copy too. Nobody gets to see what is in them.
use super::super::{
    Path, Result,
    run::{self, Limit, Place},
    write::Temp,
};
use std::{
    fs, io,
    io::Read,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

const LIST: &str = ".worktreeinclude";
/// Bytes of that list.
const RULES: u64 = 64 * 1024;
/// Files that come along, and their bytes together.
const FILES: usize = 200;
const BYTES: u64 = 50 * 1024 * 1024;
/// Names that are looked at before the rest only counts as too much.
const NAMES: usize = 5_000;
/// Files that are offered.
const OFFERS: usize = 12;
/// Git walks through every ignored folder for the list.
const LOOKING: Duration = Duration::from_secs(20);

/// Local files of a project that a new copy can get.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Local {
    /// The project names them itself, so all of them come along. Otherwise the user picks.
    pub listed: bool,
    pub files: Vec<String>,
    /// Files that are named as well, but would be too much, or are links.
    pub left: usize,
}

/// Looks which files could come along from the project that `dir` is in.
pub fn local(dir: &Path) -> Result<Local> {
    let root = Place::find(dir)?.root;
    let look = || match rules(&root)? {
        Some(rules) => listed(&root, &rules),
        None => offered(&root),
    };
    run::bound(Instant::now() + LOOKING, &Arc::default(), look)
}
/// What the project asks for. A link would let the list lie anywhere, so it is none.
fn rules(root: &Path) -> Result<Option<Vec<u8>>> {
    let path = root.join(LIST);
    let Some(meta) = path.symlink_metadata().ok().filter(|m| m.is_file()) else {
        return Ok(None);
    };
    if meta.len() > RULES {
        return Err(format!("{LIST} dosyası 64 KiB sınırını geçiyor."));
    }
    let mut text = Vec::new();
    let file = fs::File::open(path).map_err(|e| format!("{LIST} okunamadı. {e}"))?;
    let read = file.take(RULES).read_to_end(&mut text);
    read.map_err(|e| format!("{LIST} okunamadı. {e}"))?;
    Ok(Some(text))
}
fn listed(root: &Path, rules: &[u8]) -> Result<Local> {
    let place = Temp::new()?;
    let list = place.file("list");
    fs::write(&list, rules).map_err(|e| format!("Geçici dosya yazılamadı. {e}"))?;
    let mut from = std::ffi::OsString::from("--exclude-from=");
    from.push(&list);
    let mut git = run::local(root);
    git.args(["ls-files", "-z", "--others", "--ignored"])
        .arg(from);
    let (mut names, mut more) = (Vec::new(), 0);
    run::records(&mut git, &mut |name| {
        match std::str::from_utf8(name) {
            Ok(name) if names.len() < NAMES => names.push(name.to_owned()),
            _ => more += 1,
        }
        true
    })?;
    let mut found = Local {
        listed: true,
        left: more,
        ..Local::default()
    };
    let mut bytes = 0;
    for name in ignored(root, &names)? {
        let size = size(root, &name).filter(|size| bytes + size <= BYTES);
        match size.filter(|_| found.files.len() < FILES) {
            Some(size) => {
                bytes += size;
                found.files.push(name)
            }
            None => found.left += 1,
        }
    }
    Ok(found)
}
/// The usual files with settings and secrets, outside of ignored folders.
fn offered(root: &Path) -> Result<Local> {
    let mut git = run::local(root);
    git.args(["ls-files", "-z", "--others", "--ignored"])
        .args(["--exclude-standard", "--directory"]);
    let mut files = Vec::new();
    run::records(&mut git, &mut |name| {
        let name = std::str::from_utf8(name).unwrap_or_default();
        let last = name.rsplit('/').next().unwrap_or_default();
        let fits = last == ".env" || last.starts_with(".env.");
        if fits && size(root, name).is_some_and(|size| size <= BYTES) {
            files.push(name.to_owned())
        }
        files.len() < OFFERS
    })?;
    Ok(Local {
        files,
        ..Local::default()
    })
}
/// Those of the names that Git ignores in this folder. They need not be there.
fn ignored(root: &Path, names: &[String]) -> Result<Vec<String>> {
    if names.is_empty() {
        return Ok(vec![]);
    }
    let mut git = run::local(root);
    // It refuses to work under literal pathspecs. A name with a folder in front is one anyway.
    git.args(["--no-literal-pathspecs", "check-ignore", "-z", "--stdin"]);
    let input: String = names.iter().map(|name| format!("./{name}\0")).collect();
    let limit = Limit {
        time: LOOKING,
        cancel: &AtomicBool::new(false),
        hooks: false,
    };
    let answer = run::gather_within(&mut git, input.into_bytes(), limit)?;
    match answer.code {
        _ if answer.cut => Err("Dosya listesi çok uzun.".into()),
        // One: none of them is ignored.
        Some(0 | 1) => {
            let all = answer.out.split(|b| *b == 0);
            let all = all.filter_map(|name| std::str::from_utf8(name).ok()?.strip_prefix("./"));
            Ok(all.map(str::to_owned).collect())
        }
        _ => Err(run::explain(&answer.err)),
    }
}
/// How large an ordinary file is that no link leads to.
pub(super) fn size(root: &Path, name: &str) -> Option<u64> {
    let mut path = root.to_owned();
    let (above, last) = name.rsplit_once('/').unwrap_or(("", name));
    for part in above.split('/').filter(|part| !part.is_empty()) {
        path.push(part);
        path.symlink_metadata().ok().filter(|m| m.is_dir())?;
    }
    let meta = path.join(last).symlink_metadata().ok()?;
    meta.is_file().then_some(meta.len())
}

/// What came along into a copy, and what did not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Along {
    pub files: Vec<String>,
    /// Names, or a sentence about all of them.
    pub trouble: String,
}
/// Copies the files that the project names, or those of `picked` that it offers.
pub(in crate::git) fn bring(root: &Path, top: &Path, picked: &[String]) -> Along {
    let wanted = || -> Result<Vec<String>> {
        if picked.is_empty() && rules(root)?.is_none() {
            return Ok(vec![]);
        }
        let mut local = local(root)?;
        if !local.listed {
            local.files.retain(|name| picked.contains(name))
        }
        Ok(local.files)
    };
    // A link in the copy could lead out of it, and Git refuses to answer beyond one.
    let open = |name: &&String| {
        let above = Path::new(name.as_str()).ancestors().skip(1);
        let mut above = above.map(|dir| top.join(dir).symlink_metadata());
        above.all(|meta| meta.map_or(true, |meta| meta.is_dir()))
    };
    let known = |all: &[String]| {
        let all: Vec<_> = all.iter().filter(open).cloned().collect();
        ignored(top, &all)
    };
    let mut along = Along::default();
    let (wanted, fine) = match wanted().and_then(|all| Ok((known(&all)?, all))) {
        Ok((fine, all)) => (all, fine),
        Err(why) => {
            along.trouble = format!("Yerel dosyalar kopyaya gelmedi. {why}");
            return along;
        }
    };
    let mut lost = Vec::new();
    for name in wanted {
        // Where Git does not ignore it, it would soon be in a commit.
        if fine.contains(&name) && write(root, top, &name).is_some() {
            along.files.push(name)
        } else {
            lost.push(name)
        }
    }
    if let Some(first) = lost.first() {
        let more = match lost.len() - 1 {
            0 => String::new(),
            n => format!(" ve {n} dosya daha"),
        };
        along.trouble = format!(
            "{}{more} kopyaya gelmedi: kopyada Git bu dosyaları yok saymıyor ya da dosya okunamıyor.",
            crate::model::clean(first)
        )
    }
    along
}
/// Copies one file to a place where nothing is.
pub(super) fn write(root: &Path, top: &Path, name: &str) -> Option<()> {
    let size = size(root, name)?;
    let (above, last) = name.rsplit_once('/').unwrap_or(("", name));
    let mut folder = top.to_owned();
    for part in above.split('/').filter(|part| !part.is_empty()) {
        folder.push(part);
        match folder.symlink_metadata() {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(&folder).ok()?,
            _ => return None,
        }
    }
    let from = root.join(name);
    let mut old = fs::File::open(&from).ok()?;
    let mut options = fs::OpenOptions::new();
    let options = options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        options.mode(old.metadata().ok()?.mode() & 0o777);
    }
    let path = folder.join(last);
    let mut new = options.open(&path).ok()?;
    let whole = io::copy(&mut Read::by_ref(&mut old).take(size), &mut new);
    if whole.is_ok_and(|n| n == size) {
        return Some(());
    }
    drop(new);
    let _ = fs::remove_file(path);
    None
}
/// Takes them away again from a copy that nobody has used, as long as they are the same.
pub(super) fn drop_unused(root: &Path, top: &Path, files: &[String]) {
    for name in files {
        let (old, new): (PathBuf, PathBuf) = (root.join(name), top.join(name));
        if size(top, name).is_none() || fs::read(&old).ok() != fs::read(&new).ok() {
            continue;
        }
        let _ = fs::remove_file(&new);
        // Only folders that are empty now can go.
        let above = new.ancestors().skip(1);
        for folder in above.take_while(|folder| *folder != top) {
            if fs::remove_dir(folder).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests;
