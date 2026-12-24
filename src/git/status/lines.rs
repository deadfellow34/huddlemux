//! How many lines changed, and which files only got another name.
//!
//! `git status` looks for renames twice: from HEAD to the index and from the index to the
//! files. A file that was staged and moved afterwards appears in both halves, once under a name
//! that is gone. So the names come from the comparison that counts: HEAD against the files.
use super::super::run;
use super::{Bulk, Kind, Path, Result, Row, is_pdf};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    time::Duration,
};

/// Line counts are worth a short wait, not a long one.
const COUNTING: Duration = Duration::from_secs(15);
const NEW_FILE: u64 = 1024 * 1024;
const NEW_FILES: u64 = 32 * 1024 * 1024;
/// Git looks for a zero byte in as many bytes to tell a binary file.
const START: u64 = 8000;

pub(in crate::git) type Lines = (Option<u32>, Option<u32>);
/// New name to old name.
pub(in crate::git) type Moves = HashMap<String, String>;

/// Fills in the line counts and joins the two names of every renamed file. The list is useful
/// without either, so a slow disk or a broken filter only leaves them out.
pub(super) fn count(root: &Path, base: &str, rows: &mut Vec<Row>) {
    let mut left = NEW_FILES;
    let mut names = HashSet::new();
    for row in rows.iter_mut() {
        let c = &mut row.change;
        if c.kind == Kind::Untracked {
            ((c.added, c.removed), c.bulk) = new_lines(&root.join(&c.path), &mut left);
        } else {
            names.insert(c.path.clone());
        }
    }
    if names.is_empty() {
        return;
    }
    let mut moves = Moves::new();
    let (mut whole, mut moved) = (HashMap::new(), HashMap::new());
    let complete = numstat(root, base, "--find-renames", &mut |from, path, lines| {
        if from.is_empty() && names.contains(path) {
            whole.insert(path.to_owned(), lines);
        } else if names.contains(path) || names.contains(from) {
            moves.insert(path.into(), from.into());
            moved.insert(path.to_owned(), lines);
        }
    });
    if !complete {
        return;
    }
    // What was counted for a pair fits neither half, in case the other one is not in the list.
    if join(rows, &moves) < moves.len()
        && !numstat(root, base, "--no-renames", &mut |_, path, lines| {
            if names.contains(path) {
                whole.insert(path.to_owned(), lines);
            }
        })
    {
        return;
    }
    for row in rows.iter_mut() {
        let c = &mut row.change;
        let lines = match c.kind {
            Kind::Untracked => continue,
            Kind::Renamed => moved.get(&c.path),
            _ => whole.get(&c.path),
        };
        // Not listed means that index and file changed in opposite directions.
        (c.added, c.removed) = lines.copied().unwrap_or((Some(0), Some(0)));
        // Some PDFs look like text to Git, but not to anybody who reads them.
        if is_pdf(&c.path) {
            (c.added, c.removed) = (None, None)
        }
        if c.kind == Kind::Added && c.added.is_none() {
            let of = if is_pdf(&c.path) {
                Bulk::Pdf
            } else {
                Bulk::Binary
            };
            let size = root.join(&c.path).symlink_metadata();
            c.bulk = Some((of, size.map_or(0, |meta| meta.len())))
        }
    }
}

/// Makes one row out of a deleted file and the new one that got its content. Returns how many
/// pairs were complete.
pub(in crate::git) fn join(rows: &mut Vec<Row>, moves: &Moves) -> usize {
    let at = rows.iter().enumerate();
    let at = at.map(|(i, row)| (row.change.path.clone(), i));
    let at = at.collect::<HashMap<_, _>>();
    let mut joined = HashSet::new();
    for (new, old) in moves {
        let (Some(new), Some(old)) = (at.get(new), at.get(old)) else {
            continue;
        };
        let from = rows[*old].clone();
        let row = &mut rows[*new];
        // After `git rm --cached` the old file is still on disk, and both are listed.
        if row.change.kind != Kind::Added || from.change.kind != Kind::Deleted || from.kept() {
            continue;
        }
        row.head = from.head;
        row.change.kind = Kind::Renamed;
        row.change.staged |= from.change.staged;
        row.change.unstaged |= from.change.unstaged;
        row.change.from = from.change.path;
        joined.insert(*old);
    }
    let mut at = 0..;
    rows.retain(|_| at.next().is_none_or(|i| !joined.contains(&i)));
    joined.len()
}

/// Passes on the old and the new name of every file that moved.
pub(in crate::git) fn renames(
    root: &Path,
    base: &str,
    each: &mut dyn FnMut(&str, &str),
) -> Result<()> {
    let mut git = run::local(root);
    git.args(["diff", "--name-status", "-z", "--diff-filter=R"])
        .args(["--find-renames", "--no-ext-diff"])
        .args(["--ignore-submodules=dirty", base, "--"]);
    let mut fields = Vec::new();
    run::records(&mut git, &mut |field| {
        fields.push(String::from_utf8_lossy(field).into_owned());
        // How similar they are comes first.
        if let [_, from, to] = &fields[..] {
            each(from, to);
            fields.clear();
        }
        true
    })
}

/// Lines of difference per file: old name of a rename, name, counts. False when incomplete.
pub(in crate::git) fn numstat(
    root: &Path,
    base: &str,
    renames: &str,
    each: &mut dyn FnMut(&str, &str, Lines),
) -> bool {
    let mut git = run::local(root);
    git.args(["diff", "--numstat", "-z", "--no-ext-diff", "--no-textconv"])
        .args(["--ignore-submodules=dirty", renames, base, "--"]);
    // For a rename the names follow as two records of their own.
    let mut open: Option<(Lines, Option<String>)> = None;
    let complete = run::records_within(&mut git, COUNTING, &mut |record| {
        let text = String::from_utf8_lossy(record);
        match open.take() {
            None => {
                let mut parts = text.splitn(3, '\t');
                let mut number = || parts.next().and_then(|n| n.parse().ok());
                let lines = (number(), number());
                match parts.next() {
                    Some("") => open = Some((lines, None)),
                    Some(path) => each("", path, lines),
                    None => {}
                }
            }
            Some((lines, None)) => open = Some((lines, Some(text.into_owned()))),
            Some((lines, Some(from))) => each(&from, &text, lines),
        }
        true
    });
    complete == Ok(true)
}

/// Git has no count for a file it does not track. `left` limits how much is read in total.
fn new_lines(path: &Path, left: &mut u64) -> (Lines, Option<(Bulk, u64)>) {
    let none = (None, None);
    let Ok(meta) = path.symlink_metadata() else {
        return (none, None);
    };
    if meta.is_symlink() {
        return ((Some(1), Some(0)), None);
    }
    if !meta.is_file() {
        return (none, None);
    }
    let size = meta.len();
    let named = is_pdf(&path.to_string_lossy());
    let mut bytes = Vec::new();
    let start = if named { 0 } else { START.min(*left) };
    let Ok(mut file) = File::open(path) else {
        return (none, None);
    };
    if (&mut file).take(start).read_to_end(&mut bytes).is_err() {
        return (none, None);
    }
    *left -= bytes.len() as u64;
    let bulk = if named || bytes.starts_with(b"%PDF-") {
        Some(Bulk::Pdf)
    } else if bytes.contains(&0) {
        Some(Bulk::Binary)
    } else {
        (size > NEW_FILE).then_some(Bulk::Long)
    };
    if let Some(bulk) = bulk {
        return (none, Some((bulk, size)));
    }
    let rest = size.saturating_sub(bytes.len() as u64);
    if rest > *left || file.take(rest).read_to_end(&mut bytes).is_err() {
        return (none, None);
    }
    *left -= rest;
    let breaks = bytes.iter().filter(|b| **b == b'\n').count();
    let open = bytes.last().is_some_and(|b| *b != b'\n');
    let lines = breaks + usize::from(open);
    ((u32::try_from(lines).ok(), Some(0)), None)
}
