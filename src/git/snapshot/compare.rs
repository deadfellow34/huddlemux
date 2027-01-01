//! Compares two snapshots. Finding the changed paths needs no Git at all. Only for those paths
//! Git then builds two small trees and counts lines, finds renames and prints the patch.
use super::{
    Fail, FileChange, Inner, Kind, MIB, Outcome, Skip, Snapshot, guard,
    index::{Entry, MODULE, parse},
    lists::paths,
    names::folded,
    place::File,
    record::Record,
    run,
    site::Site,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

/// Longer than for a snapshot, because no turn waits for it.
pub(super) const TIME: Duration = Duration::from_secs(30);
const PATCH: u64 = 2 * MIB;
const LISTING: u64 = 64 * MIB;
/// Git knows the empty tree by name, so it does not have to exist anywhere.
const EMPTY: [&str; 2] = [
    "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
    "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321",
];
type Counts = (Option<usize>, Option<usize>);
/// By path, relative to the recorded folder.
pub(super) type Entries = BTreeMap<Vec<u8>, Entry>;

/// One path before and after the turn. None means that there was no such file.
#[derive(Clone, Debug)]
pub(super) struct Pair {
    pub old: Option<Entry>,
    pub new: Option<Entry>,
}

#[derive(Debug, Default)]
pub(super) struct Compared {
    pub files: Vec<FileChange>,
    pub pairs: BTreeMap<Vec<u8>, Pair>,
    /// Two trees with only the changed files.
    sides: Option<[String; 2]>,
    /// An old version is no longer in the user's repository. The names are still known.
    lost: bool,
}
impl Compared {
    /// Whether nobody read the content of a watched file. What Git has instead, like the pointer
    /// of Git LFS, only tells that a file with a new name is the same one.
    fn unread(&self, old: &Record, new: &Record, file: &FileChange) -> bool {
        let (was, now) = (file.from.as_ref().unwrap_or(&file.path), &file.path);
        let pair = |path: &String| self.pairs.get(path.as_bytes());
        let first = pair(was).and_then(|p| p.old.as_ref()).map(|e| e.id);
        let last = pair(now).and_then(|p| p.new.as_ref()).map(|e| e.id);
        let watched =
            old.opaque.contains_key(was.as_bytes()) || new.opaque.contains_key(now.as_bytes());
        watched && (file.from.is_none() || first != last)
    }
}

/// The recorded files, with paths relative to the recorded folder.
pub(super) fn entries(record: &Record) -> Result<Entries, String> {
    let mut found = listed(&record.index, &record.site)?;
    let watched = record.opaque.iter().map(|(p, e)| (p.clone(), e.clone()));
    found.extend(watched);
    Ok(found)
}
pub(super) fn listed(index: &File, site: &Site) -> Result<Entries, String> {
    let lost = "Değişiklik kaydı okunamadı. Sonraki turda yenisi alınır.";
    let data = fs::read(&index.path).map_err(|_| lost)?;
    let index = parse(&data, site.settings.sha256).ok_or(lost)?;
    let prefix = site.prefix.as_slice();
    Ok(index
        .rows
        .into_iter()
        .filter(|row| !row.absent && row.stage == 0)
        .filter_map(|row| Some((row.path.strip_prefix(prefix)?.to_vec(), row.entry)))
        .collect())
}

/// Paths that exist without being recorded. What is in a snapshot but hidden from the other one
/// was not created or deleted: an ignore rule or another repository changed what Git shows. Only
/// a file that the other one knows as [`Record::gone`] was.
pub(super) struct Hidden<'a> {
    names: HashSet<Cow<'a, [u8]>>,
    ignores_case: bool,
}
impl<'a> Hidden<'a> {
    pub fn of(record: &'a Record) -> Self {
        let ignores_case = record.ignores_case;
        let names = paths(&record.hidden).map(|p| spelling(p, ignores_case));
        Self {
            names: names.collect(),
            ignores_case,
        }
    }
    /// The same for all spellings of a path.
    fn name<'p>(&self, path: &'p [u8]) -> Cow<'p, [u8]> {
        spelling(path, self.ignores_case)
    }
    pub fn covers(&self, path: &[u8]) -> bool {
        let path = &*self.name(path);
        let mut parts = path.iter().enumerate();
        let has = |path: &[u8]| self.names.contains(path);
        has(path) || parts.any(|(n, b)| *b == b'/' && has(&path[..=n]))
    }
}
fn spelling(path: &[u8], ignores_case: bool) -> Cow<'_, [u8]> {
    match std::str::from_utf8(path) {
        Ok(text) if ignores_case => folded(text).into_bytes().into(),
        _ => path.into(),
    }
}

fn pairs(before: &Record, after: &Record) -> Result<BTreeMap<Vec<u8>, Pair>, String> {
    let old = entries(before)?;
    let mut new = entries(after)?;
    let (unseen, unseen_now) = (Hidden::of(before), Hidden::of(after));
    let without = |a: &Entries, b: &Entries| -> HashSet<_> {
        let paths = a.keys().filter(|p| !b.contains_key(*p));
        paths.map(|p| unseen.name(p).into_owned()).collect()
    };
    let (gone, came) = (without(&old, &new), without(&new, &old));
    // Recorded both times under different names, so it is not hidden even if a rule matches one.
    let respelled = |path: &[u8]| {
        let name = &*unseen.name(path);
        gone.contains(name) && came.contains(name)
    };
    let mut found = BTreeMap::new();
    for (path, old) in old {
        let now = new.remove(&path);
        // The stored form of a watched file is not its content, so its size and time decide.
        let watched = before.opaque.contains_key(&path) || after.opaque.contains_key(&path);
        let changed = match &now {
            Some(now) if watched && old.size != now.size => true,
            Some(now) if watched && old.mtime == now.mtime => false,
            Some(now) => old.id != now.id || old.mode != now.mode,
            None => respelled(&path) || after.gone.contains(&path) || !unseen_now.covers(&path),
        };
        if changed {
            let old = Some(old);
            found.insert(path, Pair { old, new: now });
        }
    }
    for (path, now) in new {
        if respelled(&path) || before.gone.contains(&path) || !unseen.covers(&path) {
            let new = Some(now);
            found.insert(path, Pair { old: None, new });
        }
    }
    Ok(found)
}

/// Watched files that changed while their stored form stayed the same. Git shows no difference.
fn unlisted(pairs: &BTreeMap<Vec<u8>, Pair>) -> impl Iterator<Item = FileChange> {
    let stored = |e: &Option<Entry>| e.as_ref().map(|e| (e.id, e.mode));
    let same = pairs
        .iter()
        .filter(move |(_, p)| stored(&p.old) == stored(&p.new));
    same.map(|(path, _)| FileChange {
        path: String::from_utf8_lossy(path).into_owned(),
        from: None,
        kind: Kind::Modified,
        added: None,
        removed: None,
    })
}

impl Inner {
    /// Remembers the last answer, because a patch is asked for right after the list of files.
    pub fn compare(&self, before: &Snapshot, after: &Snapshot) -> Result<Arc<Compared>, String> {
        self.compare_paths(before, after, None)
    }

    pub(super) fn compare_paths(
        &self,
        before: &Snapshot,
        after: &Snapshot,
        paths: Option<&BTreeSet<String>>,
    ) -> Result<Arc<Compared>, String> {
        let (old, new) = self.pair(before, after)?;
        if paths.is_none()
            && let Some((a, b, known)) = &*guard(&self.compared)
            && (*a, *b) == (old.id, new.id)
        {
            return Ok(known.clone());
        }
        let found = self.differ(old, new, paths).map_err(|e| match e {
            Fail::Skip(Skip::TooSlow) => {
                "Dosyalar zamanında karşılaştırılamadı. Biraz sonra yeniden dene.".into()
            }
            Fail::Skip(_) => "Bu turda çok fazla dosya değişti. Farkı git diff ile aç.".into(),
            Fail::Text(text) => text,
        })?;
        let found = Arc::new(found);
        if paths.is_none() {
            *guard(&self.compared) = Some((old.id, new.id, found.clone()));
        }
        Ok(found)
    }

    fn differ(
        &self,
        before: &Record,
        after: &Record,
        paths: Option<&BTreeSet<String>>,
    ) -> Outcome<Compared> {
        let until = Instant::now() + TIME;
        let mut pairs = pairs(before, after)?;
        // Filter before Git pairs additions with deletions. An unrelated copy
        // created during confirmation must never stand in for a discarded file.
        if let Some(paths) = paths {
            pairs.retain(|path, _| std::str::from_utf8(path).is_ok_and(|p| paths.contains(p)));
        }
        self.only_stored_anew(before, after, &mut pairs, until)?;
        if pairs.is_empty() {
            return Ok(Compared::default());
        }
        let sides = self.trees(after, &pairs, until)?;
        let list = |rest: &[&str]| {
            let mut cmd = self.diff_tree(before, after);
            cmd.args(["-z", "--raw"]).args(rest).args(&sides);
            run::run(cmd, Vec::new(), LISTING, until)
        };
        let (data, lost) = match list(&["--numstat"]) {
            Err(Fail::Text(_)) => (list(&["-M100%"])?, true),
            data => (data?, false),
        };
        let mut files = changes(&data, |path| {
            let odd = |e: &Option<Entry>| e.as_ref().is_some_and(|e| e.mode == MODULE);
            let watched = before.opaque.contains_key(path) || after.opaque.contains_key(path);
            !watched
                && pairs
                    .get(path)
                    .is_some_and(|p| !odd(&p.old) && !odd(&p.new))
        })
        .ok_or("Git farkı okunamadı. Huddlemux’u güncelleyip yeniden dene.")?;
        files.extend(unlisted(&pairs));
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Compared {
            files,
            pairs,
            sides: Some(sides),
            lost,
        })
    }

    /// Drops files that nobody touched. A turn can change the rules for line endings, and then Git
    /// keeps the same file in a longer or shorter form. Two forms of one length are a change that
    /// the times were too coarse to show.
    fn only_stored_anew(
        &self,
        before: &Record,
        after: &Record,
        pairs: &mut BTreeMap<Vec<u8>, Pair>,
        until: Instant,
    ) -> Outcome<()> {
        let quiet = |pair: &Pair| match pair {
            Pair {
                old: Some(old),
                new: Some(new),
            } => old.untouched(new).then_some([old.id, new.id]),
            _ => None,
        };
        let ids: Vec<_> = pairs.values().filter_map(quiet).flatten().collect();
        if ids.is_empty() {
            return Ok(());
        }
        let list: String = ids.iter().map(|id| format!("{id}\n")).collect();
        let mut cmd = self.reading(before, after);
        cmd.args(["cat-file", "--batch-check=%(objectsize)"]);
        let data = run::run(cmd, list.into_bytes(), LISTING, until)?;
        let text = String::from_utf8_lossy(&data);
        // A lost object has no size here.
        let mut sizes = text.lines().map(|row| row.parse::<u64>().ok());
        pairs.retain(|_, pair| {
            if quiet(pair).is_none() {
                return true;
            }
            let sizes = (sizes.next().flatten(), sizes.next().flatten());
            !matches!(sizes, (Some(old), Some(new)) if old != new)
        });
        Ok(())
    }

    /// Sees the objects of both snapshots and of the user's repository. It gets no index: Git would
    /// take files from the project if an index says that they have the content it needs, and
    /// somebody can be writing to them.
    pub fn reading(&self, before: &Record, after: &Record) -> Command {
        let own = before.place.objects();
        let reads = [&*after.site.objects, &*before.site.objects, &*own];
        let site = &after.site;
        let none = after.place.path.join("no-index");
        let mut cmd = after
            .place
            .command(site, &site.root, &none, &reads, &self.env);
        cmd.env("GIT_LITERAL_PATHSPECS", "1");
        cmd
    }
    fn diff_tree(&self, before: &Record, after: &Record) -> Command {
        let mut cmd = self.reading(before, after);
        cmd.args(["diff-tree", "-r", "-M", "-l400"]);
        cmd.args(["--no-ext-diff", "--no-textconv"]);
        cmd
    }

    fn trees(
        &self,
        after: &Record,
        pairs: &BTreeMap<Vec<u8>, Pair>,
        until: Instant,
    ) -> Outcome<[String; 2]> {
        let mut list = Vec::new();
        let mut used = [false; 2];
        for (path, pair) in pairs {
            for (n, entry) in [&pair.old, &pair.new].into_iter().enumerate() {
                if let Some(e) = entry {
                    used[n] = true;
                    list.extend(format!("{:o} {}\t{}/", e.mode, e.id, ["a", "b"][n]).bytes());
                    list.extend(path);
                    list.push(0);
                }
            }
        }
        // Both commands only need the names of the objects, not the objects.
        let index = self.index(&after.place);
        let git = |args: &[&str], list| {
            let (site, place) = (&after.site, &after.place);
            let mut cmd = place.command(site, &site.root, &index.path, &[], &self.env);
            cmd.args(args);
            run::run(cmd, list, 4096, until)
        };
        git(&["update-index", "--add", "-z", "--index-info"], list)?;
        let tree = git(&["write-tree", "--missing-ok"], Vec::new())?;
        let tree = String::from_utf8_lossy(&tree);
        let empty = EMPTY[usize::from(after.site.settings.sha256)];
        let side = |n: usize| match used[n] {
            true => format!("{}:{}", tree.trim(), ["a", "b"][n]),
            false => empty.into(),
        };
        Ok([side(0), side(1)])
    }

    pub fn patch(
        &self,
        before: &Snapshot,
        after: &Snapshot,
        path: Option<&str>,
    ) -> Result<String, String> {
        let compared = self.compare(before, after)?;
        let Some(sides) = &compared.sides else {
            return Ok(String::new());
        };
        let (old, new) = self.pair(before, after)?;
        let mut cmd = self.diff_tree(old, new);
        cmd.args(["-p", "--src-prefix=a/", "--dst-prefix=b/"]);
        cmd.args(sides);
        if let Some(path) = path {
            let Some(file) = compared.files.iter().find(|f| f.path == path) else {
                return Ok(String::new());
            };
            if compared.unread(old, new, file) {
                return Err("Bu dosya büyük olduğu için içeriği kaydedilmedi, farkı gösterilemiyor. Başka bir dosya seç.".into());
            }
            // Git shows a rename only if it may look at both names.
            cmd.arg("--").args(&file.from).arg(&file.path);
        }
        let data =
            run::run(cmd, Vec::new(), PATCH, Instant::now() + TIME).map_err(|e| match e {
                Fail::Skip(Skip::TooManyFiles) if path.is_some() => {
                    "Bu dosyanın farkı 2 MiB sınırını geçti. Farkı git diff ile aç.".into()
                }
                Fail::Skip(Skip::TooManyFiles) => {
                    "Fark 2 MiB sınırını geçti. Tek dosya seç.".into()
                }
                Fail::Skip(_) if path.is_some() => {
                    "Fark zamanında hazırlanamadı. Biraz sonra yeniden dene.".into()
                }
                Fail::Skip(_) => "Fark zamanında hazırlanamadı. Tek dosya seç.".into(),
                // Git can also have cleaned up after the files were listed.
                Fail::Text(_)
                    if compared.lost || self.differ(old, new, None).is_ok_and(|c| c.lost) =>
                {
                    "Eski içerik artık Git deposunda yok, fark gösterilemiyor. Başka bir dosya seç."
                        .into()
                }
                Fail::Text(text) => text,
            })?;
        Ok(String::from_utf8_lossy(&data).into_owned())
    }
}

/// Reads "diff-tree -z --raw --numstat": first every file with its status, then the line counts.
fn changes(data: &[u8], countable: impl Fn(&[u8]) -> bool) -> Option<Vec<FileChange>> {
    let mut parts = data.split(|b| *b == 0).peekable();
    let mut rows = Vec::new();
    while let Some(head) = parts.next_if(|p| p.first() == Some(&b':')) {
        let status = *head.rsplit(|b| *b == b' ').next()?.first()?;
        let first = parts.next()?;
        rows.push(match status {
            b'R' => (Kind::Renamed, Some(first), parts.next()?),
            b'A' => (Kind::Created, None, first),
            b'D' => (Kind::Deleted, None, first),
            _ => (Kind::Modified, None, first),
        });
    }
    let mut counts: HashMap<&[u8], Counts> = HashMap::new();
    while let Some(row) = parts.next().filter(|p| !p.is_empty()) {
        let mut cols = row.splitn(3, |b| *b == b'\t');
        // Binary files have "-" instead of a number.
        let mut number = || std::str::from_utf8(cols.next()?).ok()?.parse().ok();
        let count = (number(), number());
        let mut path = cols.next()?;
        if path.is_empty() {
            // A rename puts both names behind an empty one.
            parts.next()?;
            path = parts.next()?;
        }
        counts.insert(path, count);
    }
    let text = |path: &[u8]| String::from_utf8_lossy(path).into_owned();
    let file = |(kind, from, path): (Kind, Option<&[u8]>, &[u8])| {
        let sure = countable(path) && from.is_none_or(&countable);
        let known = counts.get(path).copied().filter(|_| sure);
        let (added, removed) = known.unwrap_or_default();
        FileChange {
            path: text(path),
            from: from.map(text),
            kind,
            added,
            removed,
        }
    };
    Some(rows.into_iter().map(file).collect())
}
