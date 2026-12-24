//! What differs from HEAD, and how the branch stands towards its remote.
//!
//! The list covers the whole repository, and every path in it is relative to the root of the
//! repository, also when `dir` is a folder inside it. `git::files` and the headers of a patch
//! do the same, so a name from one of them fits the others. Names are exact and untrusted:
//! clean them before drawing, and never clean what goes back to Git.
pub use super::patch::{BINARY, SAME, file_diff};
use super::remotes::{Remotes, is_default};
use super::run::{self, Place, without_login};
pub use super::together::{LINES, LONG, uncommitted};
use super::{Path, PathBuf, Result};
use crate::model::clean;
use std::{collections::HashMap, fs::File, io::Read};

pub(super) mod lines;

/// The folder is in no repository. `git::start` can make it one.
pub const NONE: &str =
    "Bu klasörde Git deposu yok. Terminalde git init çalıştır ya da başka bir klasör seç.";
/// More than this is a mistake in .gitignore rather than a list that somebody reads.
const CHANGES: usize = if cfg!(test) { 200 } else { 5000 };
/// A new folder with more files than this came from a program: packages, a cache, a build.
const MANY: usize = if cfg!(test) { 20 } else { 200 };

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflict,
    /// A file became a link or the other way round.
    Type,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Modified => "Değişti",
            Self::Added => "Yeni",
            Self::Deleted => "Silindi",
            Self::Renamed => "Adı değişti",
            Self::Untracked => "İzlenmiyor",
            Self::Conflict => "Çakışma",
            Self::Type => "Türü değişti",
        }
    }
}

/// A new file whose lines nobody reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Bulk {
    Pdf,
    Binary,
    /// Text, but too much of it.
    Long,
}
/// One file, compared with HEAD. The index and the work tree count together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    /// The old name of a renamed file, otherwise empty.
    pub from: String,
    pub kind: Kind,
    pub staged: bool,
    /// Also set for an untracked file and for a conflict.
    pub unstaged: bool,
    /// None for a binary file, and when nobody counted.
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// What a new file is when nobody reads its lines, and how many bytes it has.
    pub bulk: Option<(Bulk, u64)>,
    /// The folder that is new as a whole and brought this file along with many others.
    /// Otherwise empty.
    pub within: String,
}
impl Change {
    pub fn is_new(&self) -> bool {
        matches!(self.kind, Kind::Added | Kind::Untracked)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    Branch(String),
    /// No branch. Holds the short commit id.
    Detached(String),
    /// A branch without a first commit.
    Unborn(String),
}

/// Something that Git started and that waits to be finished or given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
    Am,
}
impl Operation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Merge => "birleştirme (merge)",
            Self::Rebase => "rebase",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "geri alma (revert)",
            Self::Bisect => "hata arama (bisect)",
            Self::Am => "yama uygulama (am)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// The top of the repository, where every path of `changes` starts.
    pub root: PathBuf,
    pub head: Head,
    /// The full id of HEAD. Empty before the first commit.
    pub oid: String,
    pub upstream: Option<String>,
    /// The upstream is configured but no longer exists.
    pub gone: bool,
    /// Commits that the upstream does not have. Without an upstream, those that `remote`
    /// does not have on any branch.
    pub ahead: u32,
    pub behind: u32,
    /// Where a push would go: a name, or an address without its login.
    pub remote: Option<String>,
    /// The branch is the default branch of `remote`. main and master count as such when the
    /// remote's own choice is not known.
    pub default: bool,
    pub operation: Option<Operation>,
    /// Sorted by path.
    pub changes: Vec<Change>,
    /// Some changes are missing: there are too many, or a name cannot be shown.
    pub truncated: bool,
}
impl Status {
    /// The name of the current branch, unless HEAD is detached.
    pub fn branch(&self) -> Option<&str> {
        self.head.branch()
    }
}
impl Head {
    pub fn branch(&self) -> Option<&str> {
        match self {
            Self::Branch(name) | Self::Unborn(name) => Some(name),
            Self::Detached(_) => None,
        }
    }
}

/// HEAD and its full id, without a look at any file.
pub(super) fn head(root: &Path) -> Result<(Head, String)> {
    let name = run::maybe(root, &["symbolic-ref", "-q", "HEAD"])?;
    let oid = tip(root, "HEAD")?.unwrap_or_default();
    let head = match name
        .as_deref()
        .map(|n| n.strip_prefix("refs/heads/").unwrap_or(n))
    {
        None => Head::Detached(short(&oid).into()),
        Some(name) if oid.is_empty() => Head::Unborn(name.into()),
        Some(name) => Head::Branch(name.into()),
    };
    Ok((head, oid))
}
/// The commit that a full reference name leads to.
pub(super) fn tip(root: &Path, name: &str) -> Result<Option<String>> {
    let name = format!("{name}^{{commit}}");
    run::maybe(root, &["rev-parse", "-q", "--verify", &name])
}

pub fn status(dir: &Path) -> Result<Status> {
    let place = Place::find(dir)?;
    let (mut list, truncated) = bounded(&place)?;
    let base = base(&place.root, &list.oid)?;
    if !list.oid.is_empty() {
        gather(&place.root, &mut list.rows, truncated)
    }
    lines::count(&place.root, &base, &mut list.rows);
    list.rows
        .sort_unstable_by(|a, b| a.change.path.cmp(&b.change.path));
    let settings = Remotes::read(&place.root)?;
    // No branch has an empty name, so a detached HEAD gets the general settings.
    let branch = list.head.branch().unwrap_or_default();
    let remote = settings.push(branch);
    let born = !list.oid.is_empty();
    let (mut ahead, behind) = list.counts.unwrap_or_default();
    if list.counts.is_none() && born && !branch.is_empty() {
        ahead = unpublished(&place.root, &settings, remote)?;
    }
    Ok(Status {
        default: !branch.is_empty() && is_default(&place, remote, branch),
        remote: remote.map(without_login),
        operation: operation(&place)?,
        gone: born && list.upstream.is_some() && list.counts.is_none(),
        changes: list.rows.into_iter().map(|row| row.change).collect(),
        truncated,
        root: place.root,
        head: list.head,
        oid: list.oid,
        upstream: list.upstream,
        ahead,
        behind,
    })
}

/// Names the folder of every file that came with a whole new folder of many. When the list
/// was cut, new files beside such a folder may be missing in it, and those matter most.
fn gather(root: &Path, rows: &mut Vec<Row>, cut: bool) {
    let new = rows.iter().filter(|r| r.change.kind == Kind::Untracked);
    if !cut && new.count() <= MANY {
        return;
    }
    let mut git = run::local(root);
    git.args(["ls-files", "-z", "--others", "--directory"])
        .args(["--no-empty-directory", "--exclude-standard"]);
    let (mut folders, mut loose) = (Vec::new(), Vec::new());
    let told = run::records_within(&mut git, run::LOCAL, &mut |name| {
        match readable(name) {
            Some(name) if name.ends_with('/') => folders.push(name),
            Some(name) if cut => loose.push(name),
            _ => {}
        }
        folders.len() + loose.len() < CHANGES
    });
    if told.is_err() {
        return;
    }
    if cut {
        let known = rows.iter().map(|r| r.change.path.clone());
        let known = known.collect::<std::collections::HashSet<_>>();
        let lost = loose.iter().filter(|name| !known.contains(*name));
        rows.extend(lost.take(CHANGES).map(|name| new_row(name)));
    }
    for folder in folders {
        let inside =
            |r: &&mut Row| r.change.kind == Kind::Untracked && r.change.path.starts_with(&folder);
        let mut files: Vec<_> = rows.iter_mut().filter(inside).collect();
        if files.len() > MANY {
            for row in &mut files {
                row.change.within = folder.trim_end_matches('/').into()
            }
        }
    }
}

/// Commits of HEAD that the remote does not have on any branch we know of.
fn unpublished(root: &Path, settings: &Remotes, remote: Option<&str>) -> Result<u32> {
    let Some(remote) = remote else {
        return Ok(0);
    };
    let count = run::text(
        root,
        &[
            "rev-list",
            "--count",
            "--max-count=99999",
            "HEAD",
            "--not",
            &settings.known(remote),
        ],
    )?;
    Ok(count.parse().unwrap_or_default())
}

/// What the index and the files are compared with. Before the first commit that is nothing.
pub(super) fn base(root: &Path, oid: &str) -> Result<String> {
    if oid.is_empty() {
        return run::text(root, &["hash-object", "-t", "tree", "--stdin"]);
    }
    Ok(oid.into())
}

/// A change with the modes of the file in HEAD, in the index and on disk. 0 means absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub change: Change,
    pub head: u32,
    pub index: u32,
    pub tree: u32,
}
impl Row {
    /// Left the index, but the file is still there and untracked now.
    fn kept(&self) -> bool {
        self.index == 0 && self.head != 0 && self.change.unstaged
    }
}
pub(super) struct Listing {
    pub head: Head,
    pub oid: String,
    pub upstream: Option<String>,
    /// Missing without an upstream, also when it is gone.
    counts: Option<(u32, u32)>,
    pub rows: Vec<Row>,
    /// Some names cannot be represented.
    skipped: bool,
}
impl Listing {
    /// Git refuses almost everything while a file has a conflict.
    pub fn solved(&self) -> Result<()> {
        let open = self.rows.iter().filter(|r| r.change.kind == Kind::Conflict);
        let names = open.map(|r| r.change.path.as_str()).collect::<Vec<_>>();
        if names.is_empty() {
            return Ok(());
        }
        Err(format!(
            "Çözülmemiş çakışma var: {}. Önce dosyaları düzelt ve git add ile işaretle.",
            some(&names)
        ))
    }
}
/// The first few names of a list, ready for a sentence.
pub(super) fn some(names: &[&str]) -> String {
    const SHOWN: usize = 5;
    let mut text = names
        .iter()
        .take(SHOWN)
        .map(|n| clean(n))
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > SHOWN {
        text.push_str(&format!(" ve {} dosya daha", names.len() - SHOWN));
    }
    text
}
pub(super) enum Take {
    Keep,
    Skip,
    Stop,
}

/// Reads `git status` record by record. `take` chooses what stays, so that a folder with a
/// million new files costs no memory. None means that Git was too slow. The two names of a
/// renamed file are still separate rows, see `lines`.
pub(super) fn scan(
    place: &Place,
    untracked: bool,
    take: &mut dyn FnMut(&Row) -> Take,
) -> Result<Option<Listing>> {
    let mut git = run::local(&place.root);
    git.args([
        "status",
        "--porcelain=v2",
        "-z",
        "--branch",
        "--no-renames",
        "--ahead-behind",
        // Work inside a submodule cannot be committed from here.
        "--ignore-submodules=dirty",
        if untracked {
            "--untracked-files=all"
        } else {
            "--untracked-files=no"
        },
    ]);
    let mut reader = Reader::default();
    let (mut rows, mut unlisted) = (Vec::<Row>::new(), HashMap::<String, usize>::new());
    let complete = run::records_within(&mut git, run::LOCAL, &mut |record| {
        let Some(row) = reader.read(record) else {
            return true;
        };
        // After `git rm --cached` the same file is reported twice.
        if row.change.kind == Kind::Untracked
            && let Some(at) = unlisted.get(&row.change.path)
        {
            rows[*at].change.unstaged = true;
            return true;
        }
        match take(&row) {
            Take::Stop => return false,
            Take::Skip => return true,
            Take::Keep => {}
        }
        if row.index == 0 && row.head != 0 {
            unlisted.insert(row.change.path.clone(), rows.len());
        }
        rows.push(row);
        true
    })?;
    Ok(complete.then(|| reader.finish(rows)))
}

fn bounded(place: &Place) -> Result<(Listing, bool)> {
    for untracked in [true, false] {
        let (mut kept, mut full) = (0, false);
        let list = scan(place, untracked, &mut |row| {
            kept += 1;
            match row.change.kind {
                _ if kept <= CHANGES => Take::Keep,
                // A conflict blocks everything else and must not get lost in a long list.
                Kind::Conflict if kept <= 4 * CHANGES => Take::Keep,
                kind => {
                    full = true;
                    // Untracked files come last.
                    if kind == Kind::Untracked {
                        Take::Stop
                    } else {
                        Take::Skip
                    }
                }
            }
        })?;
        if let Some(list) = list {
            let truncated = full || !untracked || list.skipped;
            return Ok((list, truncated));
        }
    }
    Err(run::LATE.into())
}

#[derive(Default)]
struct Reader {
    oid: String,
    name: String,
    upstream: Option<String>,
    counts: Option<(u32, u32)>,
    skipped: bool,
}
impl Reader {
    fn read(&mut self, record: &[u8]) -> Option<Row> {
        if record.starts_with(b"#") {
            self.header(&String::from_utf8_lossy(record));
            return None;
        }
        let row = entry(record);
        self.skipped |= row.is_none();
        row
    }
    fn header(&mut self, line: &str) {
        let Some((key, value)) = line.trim_start_matches("# ").split_once(' ') else {
            return;
        };
        match key {
            "branch.oid" if value != "(initial)" => self.oid = value.into(),
            "branch.head" => self.name = value.into(),
            "branch.upstream" => self.upstream = Some(value.into()),
            "branch.ab" => {
                self.counts = value.split_once(' ').and_then(|(ahead, behind)| {
                    let ahead = ahead.strip_prefix('+')?.parse().ok()?;
                    Some((ahead, behind.strip_prefix('-')?.parse().ok()?))
                })
            }
            _ => {}
        }
    }
    fn finish(self, rows: Vec<Row>) -> Listing {
        let head = if self.oid.is_empty() {
            Head::Unborn(self.name)
        } else if self.name == "(detached)" {
            Head::Detached(short(&self.oid).into())
        } else {
            Head::Branch(self.name)
        };
        Listing {
            head,
            oid: self.oid,
            upstream: self.upstream,
            counts: self.counts,
            rows,
            skipped: self.skipped,
        }
    }
}
pub(super) fn short(oid: &str) -> &str {
    oid.get(..8).unwrap_or(oid)
}

/// A name with a line break or in another encoding can be neither shown nor chosen.
fn readable(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    (!text.contains(char::is_control)).then(|| text.to_owned())
}

/// One changed file in the format of `git status --porcelain=v2`.
fn entry(record: &[u8]) -> Option<Row> {
    let text = readable(record)?;
    if let Some(path) = text.strip_prefix("? ") {
        return Some(new_row(path));
    }
    let columns = match text.as_bytes().first()? {
        b'1' => 9,
        b'u' => 11,
        _ => return None,
    };
    let parts = text.splitn(columns, ' ').collect::<Vec<_>>();
    let path = parts.get(columns - 1)?;
    let mode = |i: usize| u32::from_str_radix(parts[i], 8).unwrap_or_default();
    if columns == 11 {
        return Some(Row {
            change: change(path, Kind::Conflict, false, true),
            head: mode(4),
            index: 0,
            tree: mode(6),
        });
    }
    let (staged, unstaged) = (!parts[1].starts_with('.'), !parts[1].ends_with('.'));
    let (head, index, tree) = (mode(3), mode(4), mode(5));
    let kind = match (head, tree) {
        (_, 0) => Kind::Deleted,
        (0, _) => Kind::Added,
        (a, b) if (a ^ b) & 0o170000 != 0 => Kind::Type,
        _ => Kind::Modified,
    };
    Some(Row {
        change: change(path, kind, staged, unstaged),
        head,
        index,
        tree,
    })
}
fn new_row(path: &str) -> Row {
    Row {
        change: change(path, Kind::Untracked, false, true),
        head: 0,
        index: 0,
        tree: 0,
    }
}
fn change(path: &str, kind: Kind, staged: bool, unstaged: bool) -> Change {
    Change {
        path: path.into(),
        from: String::new(),
        kind,
        staged,
        unstaged,
        added: None,
        removed: None,
        bulk: None,
        within: String::new(),
    }
}

/// Whether nobody would read the lines of a file with this name.
pub(super) fn is_pdf(path: &str) -> bool {
    let ending = path.rsplit_once('.').map(|(_, ending)| ending);
    ending.is_some_and(|ending| ending.eq_ignore_ascii_case("pdf"))
}

/// What was started in this work tree and not finished.
pub(super) fn operation(place: &Place) -> Result<Option<Operation>> {
    let has = |name: &str| place.git.join(name).exists();
    // In the newer reference format these two are not files.
    let head = |name: &str| -> Result<bool> {
        Ok(has(name)
            || place.refs_in_tables()
                && run::maybe(&place.root, &["rev-parse", "-q", "--verify", name])?.is_some())
    };
    Ok(if has("rebase-apply/applying") {
        Some(Operation::Am)
    } else if has("rebase-merge") || has("rebase-apply") {
        Some(Operation::Rebase)
    } else if has("MERGE_HEAD") {
        Some(Operation::Merge)
    } else if head("CHERRY_PICK_HEAD")? {
        Some(Operation::CherryPick)
    } else if head("REVERT_HEAD")? {
        Some(Operation::Revert)
    } else if has("BISECT_LOG") {
        Some(Operation::Bisect)
    } else {
        sequence(place)
    })
}
/// Between two commits of a longer series only the list of the remaining ones is left.
fn sequence(place: &Place) -> Option<Operation> {
    let mut text = String::new();
    let file = File::open(place.git.join("sequencer/todo")).ok()?;
    file.take(64).read_to_string(&mut text).ok()?;
    match text.split_whitespace().next()? {
        "pick" | "p" => Some(Operation::CherryPick),
        "revert" => Some(Operation::Revert),
        _ => None,
    }
}
/// Refuses to change anything in the middle of a merge, a rebase and the like.
pub(super) fn settled(place: &Place) -> Result<()> {
    match operation(place)? {
        Some(o) => Err(format!(
            "Bu depoda yarım kalmış bir {} var. Önce onu bitir ya da iptal et.",
            o.label()
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
