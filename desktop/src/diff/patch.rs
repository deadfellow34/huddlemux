//! Reads what changed: patches as Git writes them, the bare hunks of Codex,
//! the marked lines of ACP agents, and texts before and after an edit.
use super::{
    halves::Halves,
    lines::compare,
    page::{Kept, Page},
    torn::Part,
};
use huddlemux_core::{git::status::LONG, remote::bridge::story::COUNT, stream::visible};
use std::{borrow::Cow, ops::Range, sync::Arc};

/// Unchanged lines kept around a change that is found by comparison.
const AROUND: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Same,
    Added,
    Removed,
    /// One of the two versions of a conflict. The file has it now, and it may
    /// not stay.
    Either,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Edited,
    Created,
    Deleted,
    Moved,
}
impl Change {
    pub fn title(self) -> &'static str {
        match self {
            Self::Edited => "Değişti",
            Self::Created => "Yeni",
            Self::Deleted => "Silindi",
            Self::Moved => "Taşındı",
        }
    }
}
/// Lines of one kind that follow each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub kind: Kind,
    /// Number of the first line in the old and in the new file.
    pub old: u32,
    pub new: u32,
    pub text: String,
    pub lines: u32,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hunk {
    /// What Git prints after the second "@@": the enclosing function.
    pub place: String,
    /// The line numbers are those of the files.
    pub numbered: bool,
    /// Unchanged lines that a comparison left out before it.
    pub skipped: Option<u32>,
    /// The version of a conflict that stands in it.
    pub part: Option<Part>,
    pub runs: Vec<Run>,
}
impl Hunk {
    /// Its first line in the old and in the new file, and the first one after
    /// it. None when nobody knows the numbers.
    pub(super) fn reach(&self) -> Option<[Range<u32>; 2]> {
        let first = self.runs.first().filter(|_| self.numbered)?;
        let side = |start: u32, other: Kind| {
            let own = self.runs.iter().filter(|r| r.kind != other);
            let lines: u32 = own.map(|r| r.lines).sum();
            // Without a line of its own Git names the one before the block.
            let start = start.saturating_add(u32::from(lines == 0));
            start..start.saturating_add(lines)
        };
        Some([side(first.old, Kind::Added), side(first.new, Kind::Removed)])
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    /// The former path of a file that was moved.
    pub from: String,
    pub change: Change,
    pub added: u32,
    pub removed: u32,
    /// What the lines do not show: a binary file, a changed mode.
    pub note: String,
    pub hunks: Vec<Hunk>,
    /// It is a file to read, and its lines are not those of a patch.
    pub(super) still: bool,
    pub(super) page: Kept,
}
impl File {
    pub fn new(path: &str, change: Change) -> Self {
        Self {
            path: tame(path),
            from: String::new(),
            change,
            added: 0,
            removed: 0,
            note: String::new(),
            hunks: Vec::new(),
            still: false,
            page: Kept::default(),
        }
    }
    pub fn page(&self) -> Arc<Page> {
        self.page.page(self)
    }
    pub(super) fn halves(&self) -> Arc<Halves> {
        self.page.halves(&self.page())
    }
    /// Lets go of the lines and says why.
    pub fn forget(&mut self, why: &str) {
        self.hunks.clear();
        self.page = Kept::default();
        self.note = why.to_owned()
    }
    /// Where the first change is in the new file.
    pub fn first(&self) -> Option<u32> {
        let hunk = self.hunks.iter().find(|h| h.numbered)?;
        let run = hunk.runs.iter().find(|r| r.kind != Kind::Same)?;
        Some(run.new.max(1))
    }
    /// How many unchanged lines are left out before a block. None when its
    /// numbers do not tell, or tell two things.
    pub fn hidden(&self, block: usize) -> Option<u32> {
        let hunk = self.hunks.get(block)?;
        if hunk.skipped.is_some() {
            return hunk.skipped;
        }
        let [old, new] = hunk.reach()?;
        let [a, b] = match block.checked_sub(1) {
            Some(above) => self.hunks[above].reach()?.map(|r| r.end),
            None => [1, 1],
        };
        let hidden = old.start.checked_sub(a)?;
        (new.start.checked_sub(b) == Some(hidden)).then_some(hidden)
    }
    pub fn lines(&self) -> u32 {
        let runs = self.hunks.iter().flat_map(|h| &h.runs);
        runs.map(|r| r.lines).sum()
    }
    /// Both change the same lines in the same way.
    pub fn says(&self, other: &Self) -> bool {
        let lines = |f: &Self| -> Vec<(Kind, String)> {
            let runs = f.hunks.iter().flat_map(|h| &h.runs);
            runs.map(|r| (r.kind, r.text.clone())).collect()
        };
        self.path == other.path && lines(self) == lines(other)
    }
    /// A file with nothing but added lines.
    pub fn created(path: &str, text: &str) -> Self {
        let mut file = Self::new(path, Change::Created);
        file.whole(Kind::Added, text);
        file
    }
    /// The lines of a file as it is, without any change.
    pub fn plain(path: &str, text: &str) -> Self {
        let mut file = Self::new(path, Change::Edited);
        file.still = true;
        file.whole(Kind::Same, text);
        file
    }
    pub fn deleted(path: &str, text: &str) -> Self {
        let mut file = Self::new(path, Change::Deleted);
        file.whole(Kind::Removed, text);
        file
    }
    /// A file of which only the changed lines are known: the sign of each one,
    /// its number and its code.
    pub fn changed<'a>(path: &str, lines: impl Iterator<Item = (char, u32, &'a str)>) -> Self {
        let mut file = Self::new(path, Change::Edited);
        let (mut old, mut new) = (1, 1);
        for (sign, number, line) in lines {
            let kind = if sign == '+' {
                Kind::Added
            } else {
                Kind::Removed
            };
            let own = if sign == '+' { new } else { old };
            if number != own || file.hunks.is_empty() {
                // As many lines are left out here as there.
                let step = |n: u32| n.saturating_add(number).saturating_sub(own).max(1);
                (old, new) = (step(old), step(new));
                file.hunks.push(Hunk {
                    numbered: true,
                    ..Default::default()
                })
            }
            file.push(kind, &mut old, &mut new, line)
        }
        for run in file
            .hunks
            .iter_mut()
            .filter_map(|hunk| match &mut hunk.runs[..] {
                // Without a line of its own a side names the one before the block.
                [run] => Some(run),
                _ => None,
            })
        {
            match run.kind {
                Kind::Added => run.old -= 1,
                _ => run.new -= 1,
            }
        }
        file
    }
    fn whole(&mut self, kind: Kind, text: &str) {
        self.hunks.push(Hunk {
            numbered: true,
            ..Default::default()
        });
        let (mut old, mut new) = (1, 1);
        for line in text.lines() {
            self.push(kind, &mut old, &mut new, line)
        }
    }
    /// Adds an edit known only as the text before and after it. Where in the
    /// file it happens is not known, so its lines have no numbers.
    pub fn replace(&mut self, old: &str, new: &str) {
        let old: Vec<_> = old.lines().collect();
        let new: Vec<_> = new.lines().collect();
        let steps = compare(&old, &new);
        let near = |i: usize| {
            let (from, to) = (i.saturating_sub(AROUND), (i + AROUND + 1).min(steps.len()));
            steps[from..to].iter().any(|(k, _)| *k != Kind::Same)
        };
        let (mut o, mut n) = (1, 1);
        let mut hidden = 0;
        let mut open = false;
        for (i, (kind, line)) in steps.iter().enumerate() {
            if !near(i) {
                hidden += 1;
                open = false;
                continue;
            }
            if !open {
                open = true;
                // Nothing left out of these texts says nothing about the file.
                let skipped = Some(std::mem::take(&mut hidden)).filter(|&lines| lines > 0);
                self.hunks.push(Hunk {
                    skipped,
                    ..Default::default()
                })
            }
            self.push(*kind, &mut o, &mut n, line)
        }
        if self.hunks.is_empty() {
            self.note = "İçerik aynı kalıyor.".into()
        }
    }
    fn push(&mut self, kind: Kind, old: &mut u32, new: &mut u32, line: &str) {
        let line = code(line);
        match kind {
            Kind::Added => self.added += 1,
            Kind::Removed => self.removed += 1,
            Kind::Same | Kind::Either => {}
        }
        if self.hunks.is_empty() {
            self.hunks.push(Hunk::default())
        }
        let runs = &mut self.hunks.last_mut().expect("a hunk").runs;
        match runs.last_mut() {
            Some(run) if run.kind == kind => {
                run.text.push('\n');
                run.text.push_str(&line);
                run.lines += 1;
            }
            _ => runs.push(Run {
                kind,
                old: *old,
                new: *new,
                text: line,
                lines: 1,
            }),
        }
        *old = old.saturating_add(u32::from(kind != Kind::Added));
        *new = new.saturating_add(u32::from(kind != Kind::Removed));
    }
}

/// Control characters as text, so nothing in a patch can hide or reorder what
/// is shown. Tabs stay: whoever copies the line gets it as the file has it.
pub(super) fn code(line: &str) -> String {
    let parts = line.trim_end_matches('\r').split('\t').map(visible);
    parts.collect::<Vec<_>>().join("\t")
}
/// The same for a name, where a tab is only a space.
fn tame(name: &str) -> String {
    visible(&name.trim_end_matches('\r').replace('\t', "    "))
}
/// A path as a header line writes it: perhaps quoted, dated or prefixed.
fn named(path: &str) -> &str {
    let path = path.split('\t').next().unwrap_or(path).trim();
    let path = path.trim_matches('"');
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
}
/// "@@ -4,3 +4,6 @@ def getir" gives (4, 3, 4, 6, "def getir").
fn header(line: &str) -> Option<(u32, u32, u32, u32, &str)> {
    let (ranges, place) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |s: &str| -> Option<(u32, u32)> {
        let (start, count) = s.split_once(',').unwrap_or((s, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    let ((o, on), (n, nn)) = (range(old)?, range(new)?);
    Some((o, on, n, nn, place.trim()))
}

/// A file with a conflict is compared with both of its versions at once:
/// "@@@ -1,5 -1,5 +1,9 @@@", and as many signs before every line. This is the
/// same patch for the first version alone, which is that of the open branch.
fn single<'a>(line: &'a str, sides: &mut usize, left: &mut [u32; 2]) -> Option<Cow<'a, str>> {
    if let Some(rest) = line.strip_prefix("@@@") {
        let marks = 2 + rest.bytes().take_while(|&b| b == b'@').count();
        let rest = rest.trim_start_matches('@');
        let (ranges, place) = rest.split_once(&"@".repeat(marks + 1))?;
        let ranges: Vec<_> = ranges.split_whitespace().collect();
        let (old, new) = (ranges.first()?, ranges.last()?);
        let count = |r: &str| r.split_once(',').map_or(Some(1), |(_, n)| n.parse().ok());
        *left = [count(old)?, count(new)?];
        *sides = marks;
        return Some(format!("@@ {old} {new} @@{place}").into());
    }
    if !line.is_empty() && !line.starts_with([' ', '+', '-']) {
        // A remark, or the counts were wrong and this is the next file.
        *left = if line.starts_with('\\') {
            *left
        } else {
            [0; 2]
        };
    }
    if *sides < 2 || *left == [0, 0] || line.starts_with('\\') {
        return Some(line.into());
    }
    let signs = line.get(..*sides).unwrap_or(line);
    let gone = signs.contains('-');
    // Neither the branch nor the file has it.
    if gone && !signs.starts_with('-') {
        return None;
    }
    left[0] -= u32::from(!signs.starts_with('+')).min(left[0]);
    left[1] -= u32::from(!gone).min(left[1]);
    let sign = signs.get(..1).unwrap_or(" ");
    Some(format!("{sign}{}", line.get(*sides..).unwrap_or_default()).into())
}

/// The files of a patch, and every line that belongs to none of them. Who has
/// to show all of a patch shows those lines too.
pub fn read(patch: &str) -> (Vec<File>, Vec<String>) {
    let (mut sides, mut left) = (1, [0, 0]);
    let each = |line| single(line, &mut sides, &mut left);
    let lines: Vec<Cow<str>> = patch.lines().filter_map(each).collect();
    let mut reader = Reader::default();
    for i in 0..lines.len() {
        reader.line(&lines[i], &lines[i + 1..])
    }
    reader.settle();
    for (file, added, removed) in std::mem::take(&mut reader.counts) {
        let file = &mut reader.files[file];
        (file.added, file.removed) = (added, removed);
        file.note = "Fark çok uzun, yalnızca başı görünüyor.".into()
    }
    reader
        .files
        .retain(|f| !f.path.is_empty() || !f.hunks.is_empty());
    (reader.files, reader.rest)
}

#[derive(Default)]
struct Reader {
    files: Vec<File>,
    rest: Vec<String>,
    /// Numbers of the next line in both files.
    old: u32,
    new: u32,
    /// Lines the open hunk still promises.
    olds: u32,
    news: u32,
    /// A "diff --git" line began the file, so its "---" line does not.
    begun: bool,
    /// Removed and added lines that stand under no "@@".
    marked: (Vec<String>, Vec<String>),
    /// Files of which only the first lines are here, with the number of all.
    counts: Vec<(usize, u32, u32)>,
}
impl Reader {
    fn begin(&mut self, path: &str) {
        self.settle();
        (self.olds, self.news) = (0, 0);
        self.files.push(File::new(path, Change::Edited))
    }
    fn settle(&mut self) {
        let (old, new) = std::mem::take(&mut self.marked);
        if old.is_empty() && new.is_empty() {
            return;
        }
        if let Some(file) = self.files.last_mut() {
            if old.is_empty() && file.hunks.is_empty() {
                file.change = Change::Created
            }
            file.replace(&old.join("\n"), &new.join("\n"))
        }
    }
    fn line(&mut self, line: &str, next: &[Cow<str>]) {
        if line == "\\ No newline at end of file"
            && let Some(hunk) = self.files.last_mut().and_then(|f| f.hunks.last_mut())
            && let Some(run) = hunk.runs.last()
        {
            let note = crate::lang::say(match run.kind {
                Kind::Added => "Yeni sürümde son satır sonu yok",
                Kind::Removed => "Eski sürümde son satır sonu yok",
                _ => "Dosya sonunda satır sonu yok",
            });
            if !hunk.place.contains(note.as_ref()) {
                if !hunk.place.is_empty() {
                    hunk.place.push_str(" · ");
                }
                hunk.place.push_str(&note);
            }
            return;
        }
        let follows = |i: usize, start: &str| next.get(i).is_some_and(|l| l.starts_with(start));
        // "--- a" and "+++ b" can be a removed and an added line as well. They
        // name a file only before a hunk or at the end.
        let names = line.starts_with("--- ")
            && follows(0, "+++ ")
            && (next.len() == 1 || follows(1, "@@ -"))
            && (self.olds, self.news) != (1, 1);
        if !names && self.olds + self.news > 0 && self.content(line) {
            return;
        }
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let path = rest.rsplit_once(" b/").map_or(rest, |(_, path)| path);
            self.begin(named(path));
            self.begun = true;
        } else if let Some(path) = line
            .strip_prefix("diff --cc ")
            .or_else(|| line.strip_prefix("diff --combined "))
        {
            self.begin(named(path));
            self.begun = true;
        } else if names {
            if !std::mem::take(&mut self.begun) {
                self.begin(named(&line[4..]))
            }
            if line[4..].trim() == "/dev/null"
                && let Some(file) = self.files.last_mut()
            {
                file.change = Change::Created
            }
        } else if let Some(path) = line.strip_prefix("+++ ")
            && let Some(file) = self.files.last_mut()
            && file.hunks.is_empty()
            && self.marked.0.is_empty()
        {
            if path.trim() == "/dev/null" {
                file.change = Change::Deleted
            } else {
                file.path = tame(named(path))
            }
        } else if let Some((old, olds, new, news, place)) = header(line) {
            self.settle();
            self.begun = false;
            if self.files.is_empty() {
                self.begin("")
            }
            (self.old, self.new, self.olds, self.news) = (old, new, olds, news);
            self.files.last_mut().expect("a file").hunks.push(Hunk {
                place: tame(place),
                numbered: true,
                ..Default::default()
            })
        } else if line.starts_with(['+', '-']) && !self.files.is_empty() {
            if let Some(added) = line.strip_prefix('+') {
                self.marked.1.push(added.to_owned())
            } else {
                // A removed line after added ones begins the next change.
                if !self.marked.1.is_empty() {
                    self.settle()
                }
                self.marked.0.push(line[1..].to_owned())
            }
        } else if self.about(line) || line.trim().is_empty() || line.starts_with("\\ ") {
        } else if (follows(0, "@@ -") || follows(0, "+") || follows(0, "-"))
            && !(follows(0, "--- ") && follows(1, "+++ "))
        {
            // Codex and ACP agents write the path alone on its line. Before the names of a file
            // stands only the title of the step.
            self.begin(line)
        } else {
            self.settle();
            self.rest.push(visible(line))
        }
    }
    /// A line of the open hunk. The counts in "@@" decide, so a removed
    /// "-- not" is not mistaken for the next file.
    fn content(&mut self, line: &str) -> bool {
        let (kind, text) = match line.as_bytes().first() {
            Some(b'+') if self.news > 0 => (Kind::Added, &line[1..]),
            Some(b'-') if self.olds > 0 => (Kind::Removed, &line[1..]),
            Some(b' ') => (Kind::Same, &line[1..]),
            Some(b'\\') => return true,
            None => (Kind::Same, ""),
            // The counts were wrong. Read the line as a header instead.
            _ => {
                (self.olds, self.news) = (0, 0);
                return false;
            }
        };
        let Some(file) = self.files.last_mut() else {
            return false;
        };
        file.push(kind, &mut self.old, &mut self.new, text);
        self.olds = self.olds.saturating_sub(u32::from(kind != Kind::Added));
        self.news = self.news.saturating_sub(u32::from(kind != Kind::Removed));
        true
    }
    /// Git's remarks between "diff --git" and the first hunk.
    fn about(&mut self, line: &str) -> bool {
        let last = self.files.len().saturating_sub(1);
        let Some(file) = self.files.last_mut().filter(|_| self.begun) else {
            return false;
        };
        let two = |numbers: &str| {
            let mut numbers = numbers.split(' ').map(|n| n.parse().unwrap_or(0));
            (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0))
        };
        if line.starts_with("new file mode ") {
            file.change = Change::Created
        } else if line.starts_with("deleted file mode ") {
            file.change = Change::Deleted
        } else if let Some(path) = line.strip_prefix("rename from ") {
            file.change = Change::Moved;
            file.from = tame(named(path))
        } else if line == "similarity index 100%" && file.note.is_empty() {
            file.note = "Dosyanın yeri ya da adı değişti, içeriği aynı.".into()
        } else if let Some(lines) = line.strip_prefix(LONG) {
            // Our own word for a file whose lines would leave no room to the others.
            (file.added, file.removed) = two(lines);
            file.note = "Fark çok uzun, burada gösterilmiyor.".into()
        } else if let Some(lines) = line.strip_prefix(COUNT) {
            let (added, removed) = two(lines);
            self.counts.push((last, added, removed))
        } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
            file.note = "İkili dosya, içeriği gösterilmez.".into()
        } else if let Some(mode) = line.strip_prefix("old mode ") {
            file.note = format!("Dosya izni {}", tame(mode))
        } else if let Some(mode) = line.strip_prefix("new mode ") {
            file.note
                .push_str(&format!(" yerine {} oluyor.", tame(mode)))
        } else {
            return [
                "index ",
                "similarity index ",
                "rename to ",
                "dissimilarity ",
            ]
            .iter()
            .any(|start| line.starts_with(start));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/src/takip.py b/src/takip.py\nindex 1..2 100644\n--- a/src/takip.py\n+++ b/src/takip.py\n@@ -4,4 +4,5 @@ class Depo:\n def getir(no):\n-    b = baglan()\n--- eski not\n+    with havuz() as b:\n+        return b\n+\n     return None\n@@ -20 +22 @@\n-x\n+y\n\\ No newline at end of file\ndiff --git a/yeni.md b/yeni.md\nnew file mode 100644\n--- /dev/null\n+++ b/yeni.md\n@@ -0,0 +1,2 @@\n+# Başlık\n+\tgirinti\n";

    fn files(patch: &str) -> Vec<File> {
        let (files, rest) = read(patch);
        assert_eq!(rest, Vec::<String>::new());
        files
    }
    fn runs(hunk: &Hunk) -> Vec<(Kind, u32, u32, &str)> {
        let run = |r: &'_ Run| (r.kind, r.old, r.new);
        hunk.runs
            .iter()
            .map(|r| {
                let (kind, old, new) = run(r);
                (kind, old, new, r.text.as_str())
            })
            .collect()
    }

    #[test]
    fn a_patch_becomes_files_with_both_line_numbers() {
        let files = files(PATCH);
        assert_eq!(files.len(), 2);
        let f = &files[0];
        assert_eq!(
            (f.path.as_str(), f.change),
            ("src/takip.py", Change::Edited)
        );
        assert_eq!((f.added, f.removed), (4, 3));
        assert_eq!(f.hunks.len(), 2);
        assert_eq!(f.hunks[0].place, "class Depo:");
        // A removed line that begins with "--" is content, not a new file.
        assert_eq!(
            runs(&f.hunks[0]),
            [
                (Kind::Same, 4, 4, "def getir(no):"),
                (Kind::Removed, 5, 5, "    b = baglan()\n-- eski not"),
                (
                    Kind::Added,
                    7,
                    5,
                    "    with havuz() as b:\n        return b\n"
                ),
                (Kind::Same, 7, 8, "    return None"),
            ]
        );
        assert_eq!(runs(&f.hunks[1])[1], (Kind::Added, 21, 22, "y"));
        let new = &files[1];
        assert_eq!((new.change, new.added), (Change::Created, 2));
        assert_eq!(new.hunks[0].runs[0].text, "# Başlık\n\tgirinti");
    }

    #[test]
    fn a_final_line_break_has_a_visible_explanation_but_no_extra_row() {
        let rows =
            files("--- a/t\n+++ b/t\n@@ -1 +1 @@\n-same\n\\ No newline at end of file\n+same\n");
        assert!(rows[0].hunks[0].place.contains("Eski sürümde"));
        assert_eq!((rows[0].removed, rows[0].added), (1, 1));
    }

    #[test]
    fn a_file_that_is_only_named_tells_how_long_it_is() {
        let patch = format!(
            "diff --git a/b.lock b/b.lock\nnew file mode 100644\nindex 0..1\n{LONG}90000 2\n{PATCH}"
        );
        let files = files(&patch);
        assert_eq!(files.len(), 3);
        let long = &files[0];
        assert_eq!(
            (long.path.as_str(), long.change),
            ("b.lock", Change::Created)
        );
        assert_eq!((long.added, long.removed, long.hunks.len()), (90000, 2, 0));
        assert!(long.note.contains("çok uzun"));
    }

    #[test]
    fn a_file_that_only_begins_tells_how_long_it_is() {
        let patch = format!(
            "--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/b.py b/b.py\n{COUNT}900 40\n@@ -1,2 +1,900 @@\n-x\n+y\ndiff --git a/c b/c\n{LONG}7 0\ndiff --git a/d b/d\n@@ -1 +1 @@\n-x\n+y\n"
        );
        let files = files(&patch);
        let told = files.iter().map(|f| (f.path.as_str(), f.added, f.removed));
        let told: Vec<_> = told.collect();
        assert_eq!(
            told,
            [("a", 1, 1), ("b.py", 900, 40), ("c", 7, 0), ("d", 1, 1)]
        );
        assert!(files[1].note.contains("başı") && files[1].hunks[0].runs.len() == 2);
        assert!(files[0].note.is_empty() && files[3].note.is_empty());
    }

    #[test]
    fn a_conflict_is_read_as_changes_of_the_open_branch() {
        // Lines of the other version that nobody has any more are left out.
        let both = "diff --cc web/form.css\nindex c344dfa,7dbdd42..0000000\n--- a/web/form.css\n+++ b/web/form.css\n@@@ -1,4 -1,5 +1,8 @@@ .form\n  .form {\n++<<<<<<< HEAD\n +  gap: 20px;\n++=======\n+   gap: 16px;\n++>>>>>>> odeme\n -  eski: 1;\n  }\n- son\n  \ndiff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -1 +1 @@\n-x\n+y\n";
        let files = files(both);
        assert_eq!(files.len(), 2, "{files:#?}");
        let f = &files[0];
        assert_eq!(
            (f.path.as_str(), f.change),
            ("web/form.css", Change::Edited)
        );
        assert_eq!(f.hunks[0].place, ".form");
        assert_eq!(
            runs(&f.hunks[0]),
            [
                (Kind::Same, 1, 1, ".form {"),
                (Kind::Added, 2, 2, "<<<<<<< HEAD"),
                (Kind::Same, 2, 3, "  gap: 20px;"),
                (Kind::Added, 3, 4, "=======\n  gap: 16px;\n>>>>>>> odeme"),
                (Kind::Same, 3, 7, "}"),
                (Kind::Removed, 4, 8, "son"),
                (Kind::Same, 5, 8, ""),
            ]
        );
        assert_eq!((files[1].path.as_str(), files[1].added), ("b", 1));
        // Wrong counts do not swallow the next file.
        let more = both.replace("@@@ -1,4 -1,5 +1,8 @@@", "@@@ -1,9 -1,9 +1,19 @@@");
        let (more, _) = read(&more);
        assert_eq!((more.len(), more[1].path.as_str()), (2, "b"));
        // Broken ones do not stop it.
        for odd in ["@@@", "@@@ @@@", "@@@ -1 +1 @@@\nşğ", "@@@ -1 -1 +1 @@@\nş"] {
            let _ = read(odd);
        }
    }

    #[test]
    fn files_without_lines_say_why() {
        let files = files(
            "diff --git a/logo.png b/logo.png\nindex 1..2\nBinary files a/logo.png and b/logo.png differ\ndiff --git a/eski.rs b/yeni.rs\nsimilarity index 100%\nrename from eski.rs\nrename to yeni.rs\ndiff --git a/x.sh b/x.sh\nold mode 100644\nnew mode 100755\n",
        );
        assert_eq!(files.len(), 3);
        assert!(files[0].note.contains("İkili"));
        assert_eq!(
            (
                files[1].change,
                files[1].from.as_str(),
                files[1].path.as_str()
            ),
            (Change::Moved, "eski.rs", "yeni.rs")
        );
        assert!(files[1].note.ends_with("içeriği aynı."));
        assert_eq!(files[2].note, "Dosya izni 100644 yerine 100755 oluyor.");
    }

    #[test]
    fn a_deleted_file_keeps_its_name() {
        let files = files("--- a/x\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n");
        assert_eq!(
            (files[0].change, files[0].path.as_str()),
            (Change::Deleted, "x")
        );
    }

    #[test]
    fn wrong_counts_neither_swallow_the_next_file_nor_lose_lines() {
        let more = files(
            "--- a/x\n+++ b/x\n@@ -1,9 +1,9 @@\n-a\n+b\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-c\n+d\n",
        );
        assert_eq!(more.len(), 2);
        assert_eq!((more[1].path.as_str(), more[1].added), ("y", 1));
        let fewer = files("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n+c\n");
        assert_eq!((fewer[0].added, fewer[0].removed), (2, 1));
        // The last two lines of a hunk may look like the names of a file.
        let last = files("--- a/x\n+++ b/x\n@@ -1 +1 @@\n--- a\n+++ b\n@@ -9 +9 @@\n-c\n+d\n");
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].hunks[0].runs[0].text, "-- a");
    }

    #[test]
    fn bare_paths_and_marked_lines_are_read() {
        let codex = files("src/a.py\n@@ -3 +3 @@\n-x\n+y\nsrc/b.py\n@@ -1 +1,2 @@\n q\n+z");
        assert_eq!(codex.len(), 2);
        assert_eq!((codex[1].path.as_str(), codex[1].added), ("src/b.py", 1));
        let acp = files("src/a.sql\n-bir\n--- eski\n-üç\n+bir\n+iki\n+üç\nyeni.txt\n+tek");
        assert_eq!(acp.len(), 2);
        assert_eq!(
            runs(&acp[0].hunks[0])
                .iter()
                .map(|r| (r.0, r.3))
                .collect::<Vec<_>>(),
            [
                (Kind::Same, "bir"),
                (Kind::Removed, "-- eski"),
                (Kind::Added, "iki"),
                (Kind::Same, "üç"),
            ]
        );
        assert!(!acp[0].hunks[0].numbered);
        assert_eq!(acp[1].change, Change::Created);
    }

    #[test]
    fn what_is_not_a_patch_is_handed_back() {
        let (files, rest) = read("yalnızca metin\nikinci satır");
        assert!(files.is_empty());
        assert_eq!(rest, ["yalnızca metin", "ikinci satır"]);
        let (files, rest) = read(&format!("{PATCH}rm -rf /\n"));
        assert_eq!(
            (files.len(), rest.as_slice()),
            (2, &["rm -rf /".to_owned()][..])
        );
        assert!(read("").0.is_empty());
    }

    #[test]
    fn an_edit_shows_its_surroundings_and_counts_the_rest() {
        let text = |n: usize| (0..n).map(|i| i.to_string()).collect::<Vec<_>>();
        let old = text(40).join("\n");
        let mut lines = text(40);
        lines[10] = "on".into();
        lines.remove(30);
        let mut file = File::new("a", Change::Edited);
        file.replace(&old, &lines.join("\n"));
        assert_eq!((file.added, file.removed), (1, 2));
        assert_eq!([0, 1].map(|i| file.hidden(i)), [Some(7), Some(13)]);
        assert_eq!(file.hunks[0].runs[0].text, "7\n8\n9");
        let mut same = File::new("a", Change::Edited);
        same.replace("x", "x");
        assert!(same.hunks.is_empty() && !same.note.is_empty());
    }

    #[test]
    fn whole_files_are_numbered_from_one() {
        let new = File::created("a", "bir\niki");
        assert_eq!((new.added, new.hunks[0].runs[0].new), (2, 1));
        assert!(new.hunks[0].numbered);
        let gone = File::deleted("a", "bir\n");
        assert_eq!((gone.change, gone.removed), (Change::Deleted, 1));
    }

    #[test]
    fn text_that_hides_its_order_is_spelled_out() {
        let files = files("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\u{202e}c\r\n");
        assert_eq!(files[0].hunks[0].runs[1].text, "b<U+202E>c");
    }

    #[test]
    fn a_patch_tells_how_much_it_leaves_out() {
        let hidden = |patch: &str| -> Vec<Option<u32>> {
            let (files, _) = read(patch);
            let blocks = 0..files[0].hunks.len();
            blocks.map(|i| files[0].hidden(i)).collect()
        };
        let head = "--- a/x\n+++ b/x\n";
        assert_eq!(
            hidden(&format!(
                "{head}@@ -4,2 +4,3 @@\n a\n-b\n+c\n+d\n@@ -20 +21 @@\n-x\n+y\n"
            )),
            [Some(3), Some(14)]
        );
        // Without unchanged lines around it a block names the line before it.
        assert_eq!(
            hidden(&format!(
                "{head}@@ -5,0 +6,2 @@\n+a\n+b\n@@ -9 +10,0 @@\n-c\n@@ -10,0 +12 @@\n+d\n"
            )),
            [Some(5), Some(3), Some(1)]
        );
        assert_eq!(hidden(&format!("{head}@@ -0,0 +1 @@\n+a\n")), [Some(0)]);
        assert_eq!(hidden(&format!("{head}@@ -1 +0,0 @@\n-a\n")), [Some(0)]);
        // Two files that would leave out different lines.
        assert_eq!(
            hidden(&format!(
                "{head}@@ -1 +1 @@\n-a\n+b\n@@ -9 +12 @@\n-c\n+d\n"
            )),
            [Some(0), None]
        );
        let mut found = File::new("a", Change::Edited);
        found.replace("a\nb", "a\nc");
        assert_eq!((found.hidden(0), found.hidden(7)), (None, None));
        // Two changes that only show their own lines.
        assert_eq!(hidden("a.rs\n-b\n+c\n-e\n+f\n"), [None, None]);
    }

    #[test]
    fn numbers_without_an_end_break_nothing() {
        let last = u32::MAX;
        let files = files(&format!(
            "--- a/x\n+++ b/x\n@@ -{last},2 +{last},3 @@\n a\n-b\n+c\n+d\n"
        ));
        assert_eq!((files[0].added, files[0].lines()), (2, 4));
        assert_eq!(files[0].page().lines[3].new, last);
        assert_eq!(files[0].hidden(0), Some(last - 1));
    }
}
