//! Puts chosen files back to how they were before a turn. `prepare` only looks. `apply` looks at
//! every file once more before it touches the first one.
mod merge;
use super::{
    Fail, FileChange, Inner, Kind, Limits, MIB, Skip, Snapshot, Store,
    age::steady,
    compare::{Compared, Entries, Pair, TIME, entries},
    disk::usual,
    index::{Entry, LINK, MODULE},
    place::File,
    record::Record,
    replace::{self, Back, Going, Look, Step},
    run,
};
use crate::model::clean;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Read},
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Instant,
};

const CONTENT: u64 = 512 * MIB;
/// A dialog does not get longer by listing thousands of files.
const ROWS: usize = 40;

const CHANGED: &str = "Bu turdan sonra değişti";
const OCCUPIED: &str = "Yerinde başka bir dosya var";
const OLDER: &str = "Bu turdan eski, tek kopyası olabilir";
const SUBMODULE: &str = "Alt modül";
const UNCHANGED: &str = "Bu turda değişmedi";
const UNKNOWN: &str = "Eski içeriği bilinmiyor";
const UNNAMED: &str = "Adı okunamıyor";

/// A chosen file that stays as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub path: String,
    pub reason: &'static str,
}
impl Left {
    /// The reason as a sentence, for a question that is about this file alone.
    pub fn why(&self) -> &'static str {
        match self.reason {
            CHANGED => "Bu turdan sonra yeniden değişti. O değişiklikler kaybolurdu.",
            OCCUPIED => "Yerinde artık başka bir dosya var. O dosya kaybolurdu.",
            OLDER => "Bu turdan önce de vardı ve içeriği yalnızca burada olabilir.",
            SUBMODULE => "Bu bir alt modül. Değişikliği kendi deposundan geri alınır.",
            UNCHANGED => "Bu turda değişmedi.",
            UNKNOWN => "Turdan önceki içeriği bilinmiyor.",
            _ => "Dosyanın adı okunamıyor.",
        }
    }
}
fn leave(path: &str, reason: &'static str) -> Left {
    let path = path.into();
    Left { path, reason }
}

/// What lies on disk at this moment.
struct Now {
    files: Entries,
    looks: HashMap<String, Look>,
    /// See [`Restore::strangers`].
    strangers: HashSet<String>,
}

/// The chosen files that can be put back now, and the others.
struct Checked {
    files: Vec<FileChange>,
    steps: Vec<Step>,
    left: Vec<Left>,
}

/// A checked proposal. It changes nothing until [`Restore::apply`].
#[derive(Clone, Debug)]
pub struct Restore {
    inner: Arc<Inner>,
    dir: PathBuf,
    before: Snapshot,
    after: Snapshot,
    compared: Arc<Compared>,
    files: Vec<FileChange>,
    left: Vec<Left>,
    content: Content,
    /// Exact preconditions and a preview for non-overlapping edits.
    merged: BTreeMap<String, (Entry, String)>,
}

/// The old content of the chosen files, read before anybody is asked. What is missing in the
/// user's repository is known at that point and not in the middle of the work.
#[derive(Clone, Debug)]
struct Content {
    file: Arc<File>,
    back: BTreeMap<String, Back>,
    usual: [Option<u32>; 2],
}

fn names(file: &FileChange) -> impl Iterator<Item = &str> {
    file.from.iter().chain([&file.path]).map(String::as_str)
}
/// Git never records such a path. This is the last look before files are moved.
fn inside(path: &str) -> bool {
    let normal = |c| matches!(c, Component::Normal(n) if !n.eq_ignore_ascii_case(".git"));
    !path.is_empty() && Path::new(path).components().all(normal)
}

/// Keep the exact comparison that supplied the names, including any pairs
/// that must be restored together. Other files may have changed independently.
pub(in crate::git) struct Selection<'a> {
    store: &'a Store,
    before: &'a Snapshot,
    after: &'a Snapshot,
    compared: Arc<Compared>,
}
impl Store {
    pub(in crate::git) fn selected<'a>(
        &'a self,
        before: &'a Snapshot,
        after: &'a Snapshot,
        names: &BTreeSet<String>,
    ) -> Result<Selection<'a>, String> {
        let compared = self.0.compare_paths(before, after, Some(names))?;
        Ok(Selection {
            store: self,
            before,
            after,
            compared,
        })
    }
}
impl Selection<'_> {
    pub(in crate::git) fn changes(&self) -> &[FileChange] {
        &self.compared.files
    }

    pub(in crate::git) fn look(&self, dir: &Path, paths: &[String]) -> Result<Restore, String> {
        Restore::from_comparison(
            self.store,
            dir,
            self.before,
            self.after,
            paths,
            self.compared.clone(),
        )
    }
}

impl Restore {
    /// Each chosen file must still be as it was in `after`. All others end up in [`Self::left`],
    /// and so do files that the turn only moved here from an ignored folder or from outside.
    /// With `before` and `after` swapped it does the turn again.
    pub fn prepare(
        store: &Store,
        dir: &Path,
        before: &Snapshot,
        after: &Snapshot,
        paths: &[String],
    ) -> Result<Self, String> {
        let plan = Self::look(store, dir, before, after, paths)?;
        if plan.files.is_empty() {
            let rows = plan.rows().join("\n");
            return Err(format!(
                "Seçtiğin dosyaların hiçbiri geri alınamıyor. Başka dosya seç.\n{rows}"
            ));
        }
        Ok(plan)
    }
    /// The same for a caller that lists the reasons itself: it is no error here when
    /// [`Self::files`] stays empty.
    pub fn look(
        store: &Store,
        dir: &Path,
        before: &Snapshot,
        after: &Snapshot,
        paths: &[String],
    ) -> Result<Self, String> {
        let compared = store.0.compare(before, after)?;
        Self::from_comparison(store, dir, before, after, paths, compared)
    }

    fn from_comparison(
        store: &Store,
        dir: &Path,
        before: &Snapshot,
        after: &Snapshot,
        paths: &[String],
        compared: Arc<Compared>,
    ) -> Result<Self, String> {
        let dir = std::path::absolute(dir)
            .map_err(|e| format!("Klasör yolu geçersiz. Klasörü yeniden seç. {e}"))?;
        let mut wanted: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
        if wanted.is_empty() {
            return Err("Geri almak için en az bir dosya seç.".into());
        }
        let chosen = compared.files.iter().filter(|f| wanted.remove(&*f.path));
        let chosen: Vec<_> = chosen.cloned().collect();
        let content = Content::read(&store.0, before, after, &compared, &chosen)?;
        let mut plan = Self {
            inner: store.0.clone(),
            dir,
            before: before.clone(),
            after: after.clone(),
            compared,
            files: Vec::new(),
            left: wanted.into_iter().map(|p| leave(p, UNCHANGED)).collect(),
            content,
            merged: BTreeMap::new(),
        };
        let found = plan.check(chosen)?;
        plan.files = found.files;
        plan.left.extend(found.left);
        Ok(plan)
    }
    pub fn title(&self) -> String {
        format!("{} dosyayı eski haline getir", self.files.len())
    }
    pub fn detail(&self) -> String {
        let mut rows = self.rows();
        rows.push("Git hazırlık alanı, HEAD ve dallar değişmez.".into());
        rows.join("\n")
    }
    /// The changes that `apply` takes back.
    pub fn files(&self) -> &[FileChange] {
        &self.files
    }
    /// The chosen files that it does not touch, with the reason.
    pub fn left(&self) -> &[Left] {
        &self.left
    }
    /// The file has line endings of both kinds, and they all become one kind.
    pub fn mixed(&self, file: &FileChange) -> bool {
        let old = file.from.as_ref().unwrap_or(&file.path);
        self.content.back.get(old).is_some_and(|b| b.mixed)
    }
    fn rows(&self) -> Vec<String> {
        let files = self.files.iter().map(|f| {
            let what = match f.kind {
                Kind::Created => "Silinecek",
                Kind::Modified => "Eski içeriği yazılacak",
                Kind::Deleted => "Yeniden oluşturulacak",
                Kind::Renamed => "Eski adına dönecek",
            };
            let old = f.from.as_deref().map(|p| format!("  ·  {}", clean(p)));
            let note = match self.mixed(f) {
                true => "  ·  Karışık satır sonları tek türe çevrilecek",
                false => "",
            };
            format!(
                "{what}  ·  {}{}{note}",
                clean(&f.path),
                old.unwrap_or_default()
            )
        });
        let rest = self.left.iter();
        let rest = rest.map(|l| format!("Dokunulmayacak  ·  {}  ·  {}", clean(&l.path), l.reason));
        let mut rows = Vec::new();
        for list in [files.collect::<Vec<_>>(), rest.collect()] {
            let more = list.len().saturating_sub(ROWS);
            rows.extend(list.into_iter().take(ROWS));
            if more > 0 {
                rows.push(format!("ve {more} dosya daha"));
            }
        }
        rows
    }

    /// Writes the old content back: all files, or none if one of them cannot be replaced.
    pub fn apply(self) -> Result<String, String> {
        let (count, rest) = self.run()?;
        let done = format!("{count} dosya eski haline döndü.");
        Ok(match rest {
            Some(path) => format!(
                "{done} Geçici klasör silinemedi, onu elle sil: {}",
                path.display()
            ),
            None => done,
        })
    }
    /// The same for a caller with words of its own: how many files it were, and the temporary
    /// folder if that could not be deleted.
    pub fn run(self) -> Result<(usize, Option<PathBuf>), String> {
        let found = self.check(self.files.clone())?;
        if !found.left.is_empty() {
            return Err(
                "Dosyalar bu arada değişti. Hiçbirine dokunulmadı. Listeyi yenileyip yeniden dene."
                    .into(),
            );
        }
        let renamed = found
            .files
            .iter()
            .filter_map(|f| Some((f.from.as_ref()?, &f.path)));
        let renamed = renamed.flat_map(|(old, new)| replace::moved(&self.dir, old, new));
        let content = &self.content.file.path;
        let since = self.before.0.at;
        let rest = replace::all(&self.dir, &found.steps, content, since, &renamed.collect())?;
        Ok((found.files.len(), rest))
    }

    /// Reads the project again, with a look at the chosen files before Git does. See [`Look`].
    fn now(&self, chosen: &[FileChange]) -> Result<Now, String> {
        let limits = Limits {
            time: TIME,
            files: self.inner.limits.files * 4,
            bytes: self.inner.limits.bytes * 4,
            ..self.inner.limits
        };
        let looks = chosen.iter().flat_map(names);
        let looks = looks.filter_map(|p| Some((p.to_owned(), Look::at(&self.dir.join(p))?)));
        let looks: HashMap<String, Look> = looks.collect();
        let now = self.inner.take(&self.dir, &limits).map_err(|e| {
            let text = e.text();
            format!("Dosyaların şimdiki hali okunamadı. Hiçbirine dokunulmadı. {text}")
        })?;
        self.inner.pair(&self.after, &now)?;
        let files = entries(&now.0)?;
        let strangers = self.strangers(chosen, &files)?;
        Ok(Now {
            files,
            looks,
            strangers,
        })
    }

    /// Files that are older than the turn although the first snapshot does not have them. The
    /// turn moved them here from a place that is not recorded, so nobody could bring them back.
    fn strangers(&self, chosen: &[FileChange], now: &Entries) -> Result<HashSet<String>, String> {
        let before = &self.before.0;
        let settings = &before.site.settings;
        // Git does not keep the numbers up to date with this setting.
        let sure = steady(&self.dir) && !settings.is("core.checkstat", &["minimal"]);
        let node = |e: &Entry| Some(e.node).filter(|n| sure && *n != 0);
        let mut found = Vec::new();
        for (file, path) in chosen.iter().flat_map(|f| names(f).map(move |p| (f, p))) {
            let Some(now) = now.get(path.as_bytes()) else {
                continue;
            };
            let place = self.dir.join(path);
            let pair = self.compared.pairs.get(path.as_bytes());
            let old = pair.and_then(|p| p.old.as_ref()).and_then(node);
            let moved = match node(now) {
                Some(now) => old != Some(now),
                // Then it can also be a file that the turn changed or renamed.
                None => file.kind == Kind::Created && before.at.untouched(&place),
            };
            if moved && before.at.knew(&place) == Some(true) {
                found.push((path, now));
            }
        }
        if found.is_empty() {
            return Ok(HashSet::new());
        }
        // The turn may also have moved a file that is recorded under its old name.
        let known = entries(before)?;
        let ids: HashSet<_> = known.values().map(|e| e.id).collect();
        let nodes: HashSet<_> = known.values().filter_map(node).collect();
        found.retain(|(_, e)| !ids.contains(&e.id) && node(e).is_none_or(|n| !nodes.contains(&n)));
        Ok(found.into_iter().map(|(path, _)| path.into()).collect())
    }

    /// Compares the chosen files with what lies on disk.
    fn check(&self, chosen: Vec<FileChange>) -> Result<Checked, String> {
        let now = self.now(&chosen)?;
        let (mut good, mut left) = (Vec::new(), Vec::new());
        for file in chosen {
            let steps = names(&file).map(|p| self.step(p, &now));
            match steps.collect::<Result<Vec<_>, _>>() {
                Ok(steps) => good.push((file, steps)),
                Err(reason) => left.push(leave(&file.path, reason)),
            }
        }
        self.make_room(&mut good, &mut left);
        let (files, steps): (Vec<_>, Vec<_>) = good.into_iter().unzip();
        Ok(Checked {
            files,
            steps: steps.into_iter().flatten().collect(),
            left,
        })
    }

    /// Leaves out files whose old place is taken. That can block another file whose place gets
    /// free only if this one goes, so it is repeated until all remaining files fit.
    fn make_room(&self, good: &mut Vec<(FileChange, Vec<Step>)>, left: &mut Vec<Left>) {
        loop {
            let steps = good.iter().flat_map(|(_, steps)| steps);
            let going = steps.filter(|s| s.back.is_none()).map(|s| s.path.clone());
            let going = Going::new(&self.dir, going.collect());
            let fits = |s: &Step| s.now.is_some() || going.free(&s.path);
            let count = good.len();
            good.retain(|(file, steps)| {
                let fits = steps.iter().all(fits);
                if !fits {
                    left.push(leave(&file.path, OCCUPIED));
                }
                fits
            });
            if good.len() == count {
                return;
            }
        }
    }

    fn step(&self, path: &str, disk: &Now) -> Result<Step, &'static str> {
        let name = path.as_bytes();
        let pair = self.compared.pairs.get(name).ok_or(UNNAMED)?;
        let Pair { old, new } = pair;
        if !inside(path) {
            return Err(UNNAMED);
        }
        if [old, new].into_iter().flatten().any(|e| e.mode == MODULE) {
            return Err(SUBMODULE);
        }
        let look = disk.looks.get(path).cloned();
        let expected = self.merged.get(path).map(|(e, _)| e).or(new.as_ref());
        let (same, now) = match (expected, disk.files.get(name)) {
            (Some(new), Some(now)) => {
                let same =
                    new.same(now) && look.as_ref().is_some_and(|l| self.same_mode(path, new, l));
                (same, look)
            }
            // Something that is not recorded may lie there. See [`Self::make_room`].
            (None, None) => (true, None),
            _ => (false, None),
        };
        if !same {
            return Err(CHANGED);
        }
        if disk.strangers.contains(path) {
            return Err(OLDER);
        }
        let back = match old {
            Some(_) => Some(self.content.back.get(path).ok_or(UNKNOWN)?.clone()),
            None => None,
        };
        let path = path.into();
        Ok(Step { path, now, back })
    }

    /// Git compares only the executable bit. A chmod after the snapshot
    /// must not be lost when the old contents are installed again.
    fn same_mode(&self, path: &str, expected: &Entry, look: &Look) -> bool {
        if !cfg!(unix) || expected.mode == LINK {
            return true;
        }
        let mode = if self.merged.contains_key(path) {
            self.content.back.get(path).and_then(|back| back.mode)
        } else {
            let usual = self.content.usual[usize::from(expected.mode & 0o111 != 0)];
            self.after.0.modes.get(path.as_bytes()).copied().or(usual)
        };
        mode.is_some() && mode == look.mode
    }
}

impl Content {
    fn read(
        inner: &Inner,
        before: &Snapshot,
        after: &Snapshot,
        compared: &Compared,
        chosen: &[FileChange],
    ) -> Result<Self, String> {
        let (old, new) = inner.pair(before, after)?;
        let wanted: Vec<_> = chosen
            .iter()
            .flat_map(names)
            .filter_map(|p| Some((p, compared.pairs.get(p.as_bytes())?.old.as_ref()?)))
            .filter(|(p, e)| e.mode != MODULE && !old.opaque.contains_key(p.as_bytes()))
            .collect();
        let file = inner.index(&new.place);
        let usual = [false, true].map(|exec| usual(&inner.empty, exec));
        let mut back = BTreeMap::new();
        if !wanted.is_empty() {
            let size: u64 = wanted.iter().map(|(_, e)| u64::from(e.size)).sum();
            if size > CONTENT {
                return Err(TOO_MUCH.into());
            }
            fetch(inner, old, new, &file, &wanted)?;
            let mut data = BufReader::new(fs::File::open(&file.path).map_err(unread)?);
            let mut at = 0;
            for (path, entry) in wanted {
                let blob = Blob::next(&mut data, &mut at).map_err(unread)?;
                if let Some(mut found) = blob.and_then(|b| b.back(old, entry)) {
                    let known = old.modes.get(path.as_bytes()).copied();
                    let exec = usize::from(entry.mode & 0o111 != 0);
                    found.mode = known.or(usual[exec]).filter(|_| !found.link);
                    back.insert(path.to_owned(), found);
                }
            }
        }
        Ok(Self { file, back, usual })
    }
}

const TOO_MUCH: &str = "Geri alınacak dosyalar çok büyük. Daha az dosya seç.";
fn unread(e: io::Error) -> String {
    format!(
        "Dosyaların eski içeriği okunamadı. Hiçbir dosyaya dokunulmadı. Disk alanını denetleyip yeniden dene. {e}"
    )
}

fn fetch(
    inner: &Inner,
    old: &Record,
    new: &Record,
    file: &File,
    wanted: &[(&str, &Entry)],
) -> Result<(), String> {
    let mut cmd = inner.reading(old, new);
    cmd.args(["cat-file", "--batch"]);
    let list: String = wanted.iter().map(|(_, e)| format!("{}\n", e.id)).collect();
    let out = fs::File::create(&file.path).map_err(unread)?;
    // Git adds a short line in front of each file.
    let limit = CONTENT + MIB;
    run::start(cmd, list.into_bytes(), limit, Some(out))
        .and_then(|r| r.finish(Instant::now() + TIME)?.data())
        .map(drop)
        .map_err(|e| match e {
            Fail::Skip(Skip::TooSlow) => {
                "Dosyaların eski içeriği zamanında okunamadı. Daha az dosya seç.".into()
            }
            Fail::Skip(_) => TOO_MUCH.into(),
            Fail::Text(text) => text,
        })
}

/// One object in the output of `git cat-file --batch`.
struct Blob {
    at: u64,
    len: u64,
    /// Line feeds without a carriage return before them.
    lines: u64,
}
impl Blob {
    fn next(data: &mut impl BufRead, at: &mut u64) -> io::Result<Option<Self>> {
        let mut head = Vec::new();
        *at += data.by_ref().take(256).read_until(b'\n', &mut head)? as u64;
        let head = String::from_utf8_lossy(&head);
        let mut cols = head.trim_end().split(' ').skip(1);
        if cols.next() != Some("blob") {
            return Ok(None);
        }
        let len = cols.next().and_then(|n| n.parse().ok());
        let len = len.ok_or_else(|| io::Error::other("cat-file"))?;
        let (mut seen, mut lines, mut last) = (0, 0, 0);
        let mut part = [0; 16 * 1024];
        while seen < len {
            let n = data.by_ref().take(len - seen).read(&mut part)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            for b in &part[..n] {
                lines += u64::from(*b == b'\n' && last != b'\r');
                last = *b;
            }
            seen += n as u64;
        }
        let blob = Self {
            at: *at,
            len,
            lines,
        };
        // The line feed behind the content does not belong to it.
        *at += len + data.by_ref().take(1).read(&mut part)? as u64;
        Ok(Some(blob))
    }

    /// Git keeps the size that the file had on disk. That tells how its lines ended there. None
    /// if line endings alone do not explain it: then this is not the content the file had.
    fn back(self, record: &Record, entry: &Entry) -> Option<Back> {
        let (size, all) = (u64::from(entry.size), self.len + self.lines);
        let link = entry.mode == LINK && !record.site.settings.is("core.symlinks", &FALSE);
        if !link && !(self.len..=all).contains(&size) {
            return None;
        }
        Some(Back {
            at: self.at,
            len: self.len,
            link,
            crlf: !link && (size - self.len) * 2 > self.lines,
            mixed: !link && size != self.len && size != all,
            mode: None,
        })
    }
}
const FALSE: [&str; 4] = ["false", "no", "off", "0"];
