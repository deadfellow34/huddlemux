//! The differences of many files as one patch.
//!
//! At most 2 MiB of it are kept. One very long file, such as a lock file, must not take the
//! place of all others: when something does not fit, such files are only named.
use super::{
    LIMIT, Path, Result,
    patch::{quoted, reached, show_as},
    run,
    status::{Change, Kind, Status, base},
};
use std::{fs::File, io::Read, process::Command};

/// Stands in the header of a file whose lines were left out, before the number of its added
/// and of its removed lines. A reader that does not know this line sees a file without lines.
// Older SSH clients parse this literal in saved and live patches.
pub const LONG: &str = "ortak-long ";
/// Nobody reads more changed lines of one file than this from end to end.
pub const LINES: u32 = 4000;
/// A file with a longer patch is only named when not everything fits.
const MOST: usize = 256 * 1024;
/// As much of a patch is read to find what fits.
const READ: usize = 64 * 1024 * 1024;

/// A patch, and whether something is missing in it. `git` makes the command, since a patch
/// that is too long is asked for once more.
pub(super) fn gather(git: &dyn Fn() -> Command) -> Result<(String, bool)> {
    let answer = run::gather(&mut git(), vec![])?;
    if answer.code != Some(0) {
        return Err(run::explain(&answer.err));
    }
    if !answer.cut {
        return Ok((lossy(&answer.out), false));
    }
    let mut sieve = Sieve::default();
    let whole = run::pieces(&mut git(), &mut |bytes| sieve.push(bytes))?;
    Ok(sieve.end(whole))
}
/// Older projects keep files in Windows-1254. A few wrong letters are better than nothing.
fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Lets go of the lines of files that are too long, while Git is still writing.
#[derive(Default)]
struct Sieve {
    out: Vec<u8>,
    /// The file that is being read.
    file: Vec<u8>,
    /// Where its own header ends, which names it and says what became of it.
    head: Option<usize>,
    /// Its first block has begun, so signs are lines.
    block: bool,
    long: bool,
    added: u32,
    removed: u32,
    line: Vec<u8>,
    read: usize,
    full: bool,
}
impl Sieve {
    fn push(&mut self, bytes: &[u8]) -> bool {
        for piece in bytes.split_inclusive(|b| *b == b'\n') {
            // A minified file is one endless line. Its sign and its length are enough.
            if self.line.len() <= MOST {
                self.line.extend_from_slice(piece)
            }
            if piece.ends_with(b"\n") {
                self.settle_line()
            }
        }
        self.read += bytes.len();
        !self.full && self.read < READ
    }
    fn settle_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        let starts = |words: &str| line.starts_with(words.as_bytes());
        if ["diff --git ", "diff --cc ", "diff --combined "]
            .into_iter()
            .any(starts)
        {
            self.settle()
        }
        if !self.block && (starts("--- ") || starts("@@")) {
            self.head.get_or_insert(self.file.len());
        }
        match line.first() {
            Some(b'@') => self.block = true,
            Some(b'+') if self.block => self.added = self.added.saturating_add(1),
            Some(b'-') if self.block => self.removed = self.removed.saturating_add(1),
            _ => {}
        }
        self.long |= self.file.len() + line.len() > MOST;
        if !self.long {
            self.file.extend_from_slice(&line)
        }
    }
    /// The file is there as a whole.
    fn settle(&mut self) {
        let mut file = std::mem::take(&mut self.file);
        if self.long {
            file.truncate(self.head.unwrap_or(file.len()));
            file.extend(note(self.added, self.removed).bytes())
        }
        if self.out.len() + file.len() > LIMIT as usize {
            self.full = true
        } else if !self.full {
            self.out.extend(file)
        }
        *self = Self {
            out: std::mem::take(&mut self.out),
            read: self.read,
            full: self.full,
            ..Self::default()
        }
    }
    fn end(mut self, whole: bool) -> (String, bool) {
        let whole = whole && self.read < READ && !self.full;
        if whole {
            self.settle()
        }
        (lossy(&self.out), !whole || self.full)
    }
}
fn note(added: u32, removed: u32) -> String {
    format!("{LONG}{added} {removed}\n")
}

/// Everything that is not committed, as one patch: what was changed, then new files whose
/// lines somebody would read. Nothing stands in for the others.
pub fn uncommitted(status: &Status) -> Result<(String, bool)> {
    let root = &status.root;
    let from = base(root, &status.oid)?;
    let (mut patch, mut cut) = gather(&|| {
        let mut git = show_as(root, &["--patch", "--unified=3"]);
        git.args(["--find-renames", &from, "--"]);
        git
    })?;
    let new = status.changes.iter().filter(|c| c.kind == Kind::Untracked);
    for file in new.filter_map(|change| new_file(root, change)) {
        if patch.len() + file.len() > LIMIT as usize {
            cut = true;
            break;
        }
        patch.push_str(&file)
    }
    Ok((patch, cut))
}
/// Written without Git, which would have to be started for each of them.
fn new_file(root: &Path, change: &Change) -> Option<String> {
    let lines = change.added.filter(|_| change.within.is_empty())?;
    let path = root.join(&change.path);
    if !reached(root, &change.path) || !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let (a, b) = (
        quoted(&format!("a/{}", change.path)),
        quoted(&format!("b/{}", change.path)),
    );
    let mut patch = format!("diff --git {a} {b}\nnew file mode 100644\n");
    let mut bytes = Vec::new();
    let file = File::open(path).ok()?;
    file.take(MOST as u64 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > MOST {
        return Some(patch + &note(lines, 0));
    }
    let text = lossy(&bytes);
    let rows = text.split_inclusive('\n');
    let count = rows.clone().count();
    if count == 0 {
        return Some(patch);
    }
    let tab = if change.path.contains(' ') { "\t" } else { "" };
    patch.push_str(&format!(
        "--- /dev/null\n+++ {b}{tab}\n@@ -0,0 +1,{count} @@\n"
    ));
    for row in rows {
        patch.push('+');
        patch.push_str(row)
    }
    if !text.ends_with('\n') {
        patch.push_str("\n\\ No newline at end of file\n")
    }
    Some(patch)
}

#[cfg(test)]
mod tests {
    use super::super::{fixture::Repo, log, status::status};
    use super::*;
    use std::fs;

    #[test]
    fn a_long_file_makes_room_for_all_others() {
        let r = Repo::new();
        r.write("ortada.txt", "x\n");
        r.commit("iki");
        let long: String = (0..90_000).map(|n| format!("satır {n:>20}\n")).collect();
        r.write("b.lock", &long);
        fs::write(r.path("c.min.js"), "x".repeat(MOST + 9)).unwrap();
        r.write("ortada.txt", "y\n");
        r.write("z.txt", "-- son\n");
        let id = r.commit("çok");
        let shown = log::show(&r.dir, &id).unwrap();
        assert!(!shown.cut, "{}", shown.patch.len());
        let heads: Vec<_> = shown
            .patch
            .lines()
            .filter(|l| l.starts_with("diff "))
            .collect();
        assert_eq!(heads.len(), 4);
        assert!(
            shown
                .patch
                .contains("\nortak-long 90000 0\ndiff --git a/c.min.js")
        );
        assert!(shown.patch.contains("\nortak-long 1 0\n"));
        assert!(shown.patch.contains("\n-x\n+y\n") && shown.patch.contains("\n+-- son\n"));
        assert!(!shown.patch.contains("satır"));
        // What fits is told as it is, however long one file of it may be.
        r.write("d.lock", &long[..MOST * 2]);
        let id = r.commit("bir uzun");
        let shown = log::show(&r.dir, &id).unwrap();
        assert!(!shown.cut && !shown.patch.contains(LONG));
        assert!(shown.patch.len() > MOST * 2);
    }

    #[test]
    fn too_many_files_end_with_a_whole_one() {
        let r = Repo::new();
        let text = "satır\n".repeat(MOST / 14);
        for n in 0..30 {
            r.write(&format!("{n:02}.txt"), &text);
        }
        let id = r.commit("çok");
        let shown = log::show(&r.dir, &id).unwrap();
        assert!(shown.cut && shown.patch.len() <= LIMIT as usize);
        assert!(shown.patch.ends_with("+satır\n") && !shown.patch.contains(LONG));
        assert!(shown.patch.matches("diff --git ").count() > 10);
    }

    #[test]
    fn everything_uncommitted_is_one_patch_without_files_that_nobody_reads() {
        let r = Repo::new();
        r.write("a.txt", "bir\n2\nüç\n");
        r.write("yeni klasör/ş ı.txt", "bir\niki");
        r.write("boş.txt", "");
        r.write("rapor.pdf", "%PDF-1.4\n");
        fs::write(r.path("ikili"), b"\0\x01").unwrap();
        fs::write(r.path("latin5.txt"), b"\xddstanbul\r\n").unwrap();
        r.write("çok.txt", &"satır\n".repeat(MOST / 6));
        for n in 0..30 {
            r.write(&format!("paket/{n}.js"), "x\n");
        }
        r.write(".gitignore", "gizli\n");
        r.write("gizli", "x\n");
        let s = status(&r.dir).unwrap();
        let (patch, cut) = uncommitted(&s).unwrap();
        assert!(!cut);
        let heads = patch
            .lines()
            .filter_map(|l| l.strip_prefix("diff --git a/"));
        let names: Vec<_> = heads.map(|l| l.split(" b/").next().unwrap()).collect();
        assert_eq!(
            names,
            [
                "a.txt",
                ".gitignore",
                "boş.txt",
                "latin5.txt",
                "yeni klasör/ş ı.txt",
                "çok.txt"
            ]
        );
        assert!(patch.contains("\n-iki\n+2\n"));
        assert!(patch.contains("+++ b/yeni klasör/ş ı.txt\t\n@@ -0,0 +1,2 @@\n+bir\n+iki\n\\ No"));
        assert!(patch.contains("stanbul\r\n") && patch.contains("\nortak-long "));
        // Git reads back what is there with all its letters and lines.
        let whole = |file: &&str| !file.contains("latin5") && !file.contains(LONG);
        let files = patch.split("diff --git ").skip(1).filter(whole);
        let part: String = files.map(|file| format!("diff --git {file}")).collect();
        assert_eq!(part.matches("diff --git ").count(), 4);
        fs::write(r.path(".git/yama"), part).unwrap();
        r.git(&["apply", "--check", "--reverse", ".git/yama"]);
        assert_eq!(
            uncommitted(&status(&Repo::empty().dir).unwrap()).unwrap().0,
            ""
        );
    }
}
