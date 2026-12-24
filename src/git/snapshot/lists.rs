//! Asks Git what differs from a private index. The questions run side by side and write nothing.
use super::{
    Fail, Outcome, Skip,
    disk::{Disk, wait},
    index::{bytes, native},
    record::Job,
    run::{self, Running},
    seed::Seed,
};
use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::Path,
    sync::mpsc::Receiver,
    time::Instant,
};

/// Lists of NUL separated paths, relative to the recorded folder.
#[derive(Default)]
pub(super) struct Lists {
    /// Tracked files whose time or size changed: a raw diff line, then the path.
    pub dirty: Vec<u8>,
    /// Files that are neither tracked nor ignored, and other repositories with a slash.
    pub fresh: Vec<u8>,
    /// Ignored files, and with a slash folders that are ignored as a whole or cannot be opened.
    pub ignored: Vec<u8>,
    /// Tracked files that an ignore rule matches.
    pub kept: Vec<u8>,
    /// Git could not look at every tracked file, because a folder is closed.
    pub blind: bool,
    pub disk: Disk,
}

/// The questions for one [`Lists`], while Git is working on them.
pub(super) struct Asked {
    disk: Receiver<Outcome<Disk>>,
    rule: Option<Running>,
    status: Running,
    kept: Running,
    dirty: Running,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Dirty<'a> {
    pub gone: bool,
    pub module: bool,
    /// Name of the version in the index.
    pub stored: Option<&'a [u8]>,
}

pub(super) fn paths(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    data.split(|b| *b == 0).filter(|p| !p.is_empty())
}
pub(super) fn joined(paths: &[&[u8]]) -> Vec<u8> {
    paths
        .iter()
        .flat_map(|p| p.iter().copied().chain([0]))
        .collect()
}

impl Lists {
    /// A file in a merge conflict appears twice, so the answers are combined.
    pub fn dirty(&self) -> BTreeMap<&[u8], Dirty<'_>> {
        let mut found = BTreeMap::<_, Dirty>::new();
        let mut rows = paths(&self.dirty);
        while let (Some(head), Some(path)) = (rows.next(), rows.next()) {
            // Old and new mode, old and new object, status.
            let cols: Vec<_> = head.split(|b| *b == b' ').collect();
            let module = |n: usize| cols.get(n).is_some_and(|mode| mode.ends_with(b"160000"));
            let stored = cols.get(2).filter(|id| id.iter().any(|b| *b != b'0'));
            // Git calls any repository a submodule that takes the place of a file.
            let replaced = module(1) && !module(0);
            let old = found.entry(path).or_default();
            *old = Dirty {
                gone: old.gone || replaced || head.ends_with(b"D"),
                module: old.module || module(1),
                stored: old.stored.or(stored.copied()),
            };
        }
        found
    }
}

impl Job<'_> {
    pub fn lists(&self, seed: &Seed) -> Outcome<Lists> {
        self.answers(self.ask(seed)?)
    }
    pub fn ask(&self, seed: &Seed) -> Outcome<Asked> {
        let ask = |args: &[&str]| {
            let mut cmd = self.git(&seed.place, &seed.index, true);
            cmd.args(args);
            run::start(cmd, Vec::new(), self.limits.listing, None)
        };
        let disk = self.disk(seed)?;
        let rule = self.rule(seed)?;
        // "matching" names a folder only if a rule ignores it, not if all files in it happen to
        // be ignored. A new file in the second kind is a new file.
        let status = ask(&[
            "status",
            "-z",
            "--porcelain=v1",
            "--untracked-files=all",
            "--ignored=matching",
            "--ignore-submodules=all",
            "--no-renames",
            "--",
            ".",
        ])?;
        let kept = ask(&["ls-files", "-z", "-c", "-i", "--exclude-standard"])?;
        let dirty = self.diff_files(seed)?;
        Ok(Asked {
            disk,
            rule,
            status,
            kept,
            dirty,
        })
    }
    pub fn answers(&self, asked: Asked) -> Outcome<Lists> {
        if let Some(rule) = asked.rule
            && rule.finish(self.until)?.code == Some(0)
        {
            return Err(Fail::Skip(Skip::Ignored));
        }
        let status = asked.status.finish(self.until)?;
        let warned = !status.err.is_empty();
        let (fresh, mut ignored) = self.sorted(&status.data()?);
        if warned {
            ignored.extend(self.closed(&[&ignored, &fresh])?);
        }
        let dirty = asked.dirty.finish(self.until)?;
        Ok(Lists {
            fresh,
            ignored,
            kept: asked.kept.finish(self.until)?.data()?,
            blind: !dirty.err.is_empty(),
            dirty: dirty.data()?,
            disk: wait(&asked.disk, self.until)?,
        })
    }

    /// Files that Git would not store the way they are on disk, because of a filter, an encoding
    /// or a keyword rule. The last two are switched off where files are read, so this question
    /// needs the rules as the user wrote them.
    pub fn converted(&self, seed: &Seed) -> Outcome<Running> {
        let mut cmd = self.git(&seed.place, &seed.index, false);
        cmd.env("GIT_DIR", seed.place.rules());
        cmd.args(["ls-files", "-z", "--", "."]);
        // A filter without a program changes nothing.
        cmd.arg(match self.site.settings.filters.is_empty() {
            true => ":(exclude,attr:!ident !working-tree-encoding)",
            false => ":(exclude,attr:!ident !working-tree-encoding !filter)",
        });
        run::start(cmd, Vec::new(), self.limits.listing, None)
    }

    /// Folders that cannot be opened. Git warns about them, but only in words. What lies in one
    /// is not new when somebody opens it, and undoing that must not delete it.
    fn closed(&self, known: &[&[u8]]) -> Outcome<Vec<u8>> {
        let known: HashSet<_> = known.iter().flat_map(|list| paths(list)).collect();
        let mut open = vec![Vec::new()];
        let mut found = Vec::new();
        while let Some(folder) = open.pop() {
            if Instant::now() >= self.until {
                return Err(Fail::Skip(Skip::TooSlow));
            }
            let rows = match native(&folder).map(|p| fs::read_dir(self.dir.join(p))) {
                Some(Ok(rows)) => rows,
                Some(Err(e)) if e.kind() != ErrorKind::NotFound => {
                    found.extend_from_slice(&folder);
                    found.push(0);
                    continue;
                }
                _ => continue,
            };
            for row in rows.flatten() {
                let name = row.file_name();
                if name != ".git" && row.file_type().is_ok_and(|t| t.is_dir()) {
                    let path = [&folder, bytes(Path::new(&name)).as_slice(), b"/"].concat();
                    if !known.contains(path.as_slice()) {
                        open.push(path);
                    }
                }
            }
        }
        Ok(found)
    }

    /// New and ignored paths in the output of `git status`. It names them from the top. All
    /// tracked files are in it too, because our Git folder has no commit to compare with.
    fn sorted(&self, status: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let own = self.own_folder();
        let (mut fresh, mut ignored) = (Vec::new(), Vec::new());
        for row in paths(status) {
            let list = match row.get(..3) {
                Some(b"?? ") => &mut fresh,
                Some(b"!! ") => &mut ignored,
                _ => continue,
            };
            // A project can have a rule that beats ours, so our own folder is left out here.
            if own.as_ref().is_some_and(|own| row[3..].starts_with(own)) {
                continue;
            }
            if let Some(path) = row[3..].strip_prefix(self.site.prefix.as_slice()) {
                list.extend_from_slice(path);
                list.push(0);
            }
        }
        (fresh, ignored)
    }

    /// Asks whether a rule ignores the recorded folder. New files in it would never be seen.
    fn rule(&self, seed: &Seed) -> Outcome<Option<Running>> {
        let Some(folder) = self.site.prefix.strip_suffix(b"/").and_then(native) else {
            return Ok(None);
        };
        // The dot keeps Git from reading special characters at the start of the name.
        let mut name = OsString::from("./");
        name.push(folder);
        let mut cmd = self.git(&seed.place, &seed.index, false);
        cmd.current_dir(&self.site.root);
        cmd.args(["check-ignore", "-q", "--no-index", "--"])
            .arg(name);
        run::start(cmd, Vec::new(), 4096, None).map(Some)
    }

    fn diff_files(&self, seed: &Seed) -> Outcome<Running> {
        let mut cmd = self.git(&seed.place, &seed.index, true);
        cmd.args(["diff-files", "-z", "--raw", "--no-renames", "--relative"]);
        // Only a moved submodule counts. Looking into one would start Git there.
        cmd.args(["--no-ext-diff", "--ignore-submodules=dirty"]);
        run::start(cmd, Vec::new(), self.limits.listing, None)
    }

    /// Reads files whose time changed and keeps the new time if the content is the same.
    pub fn refresh(&self, seed: &Seed) -> Outcome<Vec<u8>> {
        self.renew(seed)?;
        self.diff_files(seed)?.finish(self.until)?.data()
    }
    pub fn renew(&self, seed: &Seed) -> Outcome<()> {
        let mut cmd = self.git(&seed.place, &seed.index, true);
        cmd.args(["update-index", "-q", "--ignore-submodules", "--refresh"]);
        // Its exit code only says that some files really differ. The next list names them.
        let running = run::start(cmd, Vec::new(), self.limits.listing, None)?;
        running.finish(self.until).map(drop)
    }

    /// The folder of all stores, if it lies inside this work tree.
    fn own_folder(&self) -> Option<Vec<u8>> {
        let root = self.site.root.canonicalize().ok()?;
        let path = bytes(self.inner.base.strip_prefix(root).ok()?);
        (!path.is_empty()).then(|| [path.as_slice(), b"/"].concat())
    }
    /// Keeps Git from walking through it.
    pub fn own_rule(&self) -> Vec<u8> {
        let mut rule = b"\n/".to_vec();
        for b in self.own_folder().unwrap_or_default() {
            if matches!(b, b'\\' | b'*' | b'?' | b'[') {
                rule.push(b'\\');
            }
            rule.push(b);
        }
        if rule.len() > 2 { rule } else { Vec::new() }
    }

    /// Of the files that Git would convert: the ones to read byte for byte, smallest first, and
    /// the ones that would be too much to read before a turn.
    pub fn split(&self, list: &[u8]) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        let mut sized: Vec<_> = paths(list)
            .filter_map(|p| {
                let meta = self.dir.join(native(p)?).symlink_metadata().ok()?;
                meta.is_file().then(|| (meta.len(), p.to_vec()))
            })
            .collect();
        sized.sort_unstable();
        let mut sum = 0;
        let fit = sized
            .iter()
            .take(self.limits.files / 2)
            .take_while(|(size, _)| {
                sum += size;
                sum <= self.limits.filtered
            })
            .count();
        let large = sized.split_off(fit);
        let paths = |files: Vec<(u64, Vec<u8>)>| files.into_iter().map(|f| f.1).collect();
        (paths(sized), paths(large))
    }
}
