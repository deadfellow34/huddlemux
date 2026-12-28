//! Edits as unified diffs for the local window: bounded, and without characters
//! that could hide or reorder what is around them.
use super::{
    change::{self, COUNT},
    detail::head,
    visible,
};
use crate::model::clean;
use std::path::{Component, Path};

/// Ends a list of files that goes on.
pub(crate) const CUT: &str = "\n… Devamı kısaltıldı.";
/// Bytes read of a path. Real ones are shorter, but a log can hold any text.
const PATH: usize = 8 * 1024;

/// Lines of a hunk with the sign in front of each.
pub(crate) type Rows<'a> = Vec<(char, &'a str)>;

/// The change of one file.
pub(crate) struct Diff {
    /// Names the file above a diff that is cut, as Git does.
    title: String,
    head: String,
    text: String,
    limit: usize,
    /// All its lines, also those that find no room.
    added: usize,
    removed: usize,
}
impl Diff {
    /// From one path to another. A side that does not exist has none.
    pub(crate) fn new(cwd: &Path, old: Option<&str>, new: Option<&str>, limit: usize) -> Self {
        let side = |mark: char, path: Option<&str>| match path.map(|p| head(p, PATH)) {
            Some(path) => match name(cwd, path) {
                Some(rel) => format!("{mark}/{rel}"),
                None => clean(path),
            },
            None => "/dev/null".into(),
        };
        let path = head(new.or(old).unwrap_or_default(), PATH);
        let path = name(cwd, path).unwrap_or_else(|| clean(path));
        let became = match (old, new) {
            (None, _) => "\nnew file mode 100644",
            (_, None) => "\ndeleted file mode 100644",
            _ => "",
        };
        Self {
            title: format!("diff --git a/{path} b/{path}{became}"),
            head: format!("--- {}\n+++ {}", side('a', old), side('b', new)),
            text: String::new(),
            limit,
            added: 0,
            removed: 0,
        }
    }
    pub(crate) fn hunk(&mut self, old: u64, new: u64, rows: Rows<'_>) {
        self.hunk_in(old, new, "", rows)
    }
    /// A hunk that names the code around it.
    pub(crate) fn hunk_in(&mut self, old: u64, new: u64, place: &str, rows: Rows<'_>) {
        self.render(old, new, place, rows, false)
    }

    /// Two texts that have so many lines of the file above them.
    pub(crate) fn compare(&mut self, above: u64, old: &str, new: &str) {
        let mut simplified = false;
        let hunks = compare_text(old, new, &mut simplified);
        let note = if simplified {
            "Büyük değişiklik · yaklaşık satır sayıları"
        } else {
            ""
        };
        for (a, b, rows) in hunks {
            self.render(a + above, b + above, note, rows, true);
        }
    }

    fn render(&mut self, old: u64, new: u64, place: &str, rows: Rows<'_>, endings: bool) {
        // Counted here, because the given counts need not match the lines.
        let count = |other: char| rows.iter().filter(|(sign, _)| *sign != other).count();
        let (n, m) = (count('+'), count('-'));
        self.added += rows.len() - n;
        self.removed += rows.len() - m;
        if rows.is_empty() || self.full() {
            return;
        }
        let place = clean(head(place, 200));
        let gap = if place.is_empty() { "" } else { " " };
        self.text
            .push_str(&format!("\n@@ -{old},{n} +{new},{m} @@{gap}{place}"));
        for (sign, line) in rows {
            if self.full() {
                return;
            }
            self.text.push('\n');
            self.text.push(sign);
            // One line can be a whole minified file.
            let missing = endings && !line.ends_with('\n');
            let line = if endings {
                line.strip_suffix('\n').unwrap_or(line)
            } else {
                line
            };
            let line = head(line, self.limit).trim_end_matches('\r');
            self.text.push_str(&shown(line));
            if missing {
                self.text.push_str("\n\\ No newline at end of file");
            }
        }
    }
    /// The same, and of a file without any lines at least its name.
    pub(crate) fn named(self) -> String {
        match self.text.is_empty() {
            true => self.title,
            false => self.text(),
        }
    }
    /// All added and removed lines.
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.added, self.removed)
    }
    /// The lines that found room, below the two names of the file.
    pub(crate) fn lines(self) -> String {
        match self.text.is_empty() {
            true => self.text,
            false => self.head + &self.text,
        }
    }
    /// More lines would only be cut off again.
    pub(crate) fn full(&self) -> bool {
        self.text.len() > self.limit
    }
    /// Nothing when no line has changed. One that is cut says how many lines there are.
    pub(crate) fn text(self) -> String {
        if self.text.is_empty() {
            return self.text;
        }
        if self.full() {
            let (added, removed) = (self.added, self.removed);
            let whole = format!("{}\n{COUNT}{added} {removed}{}", self.title, self.text);
            return change::fit(&whole, self.limit);
        }
        self.head + &self.text
    }
}
/// Tabs are indentation. What else hides or reorders text gets a name, and so does
/// a line break: one entry must not pretend to be several lines.
fn shown(line: &str) -> String {
    let parts = line
        .split('\t')
        .map(|s| visible(s).replace('\n', "<U+000A>"));
    parts.collect::<Vec<_>>().join("\t")
}
/// The path inside the project, with slashes on every system.
pub(crate) fn name(cwd: &Path, path: &str) -> Option<String> {
    let path = Path::new(path);
    let mut parts = vec![];
    for part in path.strip_prefix(cwd).unwrap_or(path).components() {
        let Component::Normal(part) = part else {
            return None;
        };
        parts.push(clean(part.to_str()?))
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Unchanged context lines kept around every changed region.
const AROUND: usize = 3;
/// Maximum Myers edit distance before falling back to a single replacement hunk.
const MOST_EDITS: usize = 400;

/// Computes minimal unified-diff hunks `(old_start, new_start, rows)` between `old` and `new`,
/// with exact 1-based line numbers and `AROUND` lines of context.
fn compare_text<'a>(
    old: &'a str,
    new: &'a str,
    simplified: &mut bool,
) -> Vec<(u64, u64, Rows<'a>)> {
    let a: Vec<&'a str> = old.split_inclusive('\n').collect();
    let b: Vec<&'a str> = new.split_inclusive('\n').collect();
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    if a.is_empty() {
        return vec![(0, 1, b.into_iter().map(|l| ('+', l)).collect())];
    }
    if b.is_empty() {
        return vec![(1, 0, a.into_iter().map(|l| ('-', l)).collect())];
    }
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let room = a.len().min(b.len()) - head;
    let tail = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(room)
        .take_while(|(x, y)| x == y)
        .count();
    let gone = &a[head..a.len() - tail];
    let come = &b[head..b.len() - tail];
    if gone.is_empty() && come.is_empty() {
        return Vec::new();
    }

    let middle = myers(gone, come, MOST_EDITS).unwrap_or_else(|| {
        *simplified = true;
        gone.iter()
            .map(|l| ('-', *l))
            .chain(come.iter().map(|l| ('+', *l)))
            .collect()
    });

    // Build steps over `[ctx_before .. middle .. ctx_after]` anchored at `from`.
    let from = head.saturating_sub(AROUND);
    let after = &a[a.len() - tail..];
    let after_keep = tail.min(AROUND);
    let mut steps: Vec<(char, &'a str)> =
        Vec::with_capacity((head - from) + middle.len() + after_keep);
    steps.extend(a[from..head].iter().map(|l| (' ', *l)));
    steps.extend(middle);
    steps.extend(after[..after_keep].iter().map(|l| (' ', *l)));

    let near = |i: usize| {
        let lo = i.saturating_sub(AROUND);
        let hi = (i + AROUND + 1).min(steps.len());
        steps[lo..hi].iter().any(|(sign, _)| *sign != ' ')
    };

    let mut hunks = Vec::new();
    let mut old_line = from as u64 + 1;
    let mut new_line = from as u64 + 1;
    let mut cur: Option<(u64, u64, Rows<'a>)> = None;

    for (i, &(sign, line)) in steps.iter().enumerate() {
        if near(i) {
            let entry = cur.get_or_insert_with(|| (old_line, new_line, Vec::new()));
            entry.2.push((sign, line));
        } else if let Some(done) = cur.take() {
            hunks.push(done);
        }
        if sign != '+' {
            old_line += 1;
        }
        if sign != '-' {
            new_line += 1;
        }
    }
    if let Some(done) = cur {
        hunks.push(done);
    }
    hunks
}

/// Myers O(ND) shortest edit script over lines. Returns `None` if more than `most` edits.
fn myers<'a>(old: &[&'a str], new: &[&'a str], most: usize) -> Option<Rows<'a>> {
    let (n, m) = (old.len(), new.len());
    let most = (n + m).min(most);
    let at = |k: isize| (k + most as isize + 1) as usize;
    let down = |v: &[usize], k: isize, d: isize| k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]);
    let mut v = vec![0usize; 2 * most + 3];
    let mut trail = Vec::new();
    'edits: for d in 0..=most as isize {
        trail.push(v.clone());
        for k in (-d..=d).step_by(2) {
            let mut x = if down(&v, k, d) {
                v[at(k + 1)]
            } else {
                v[at(k - 1)] + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && old[x] == new[y] {
                (x, y) = (x + 1, y + 1);
            }
            v[at(k)] = x;
            if x >= n && y >= m {
                break 'edits;
            }
        }
        if d == most as isize {
            return None;
        }
    }
    let mut steps = Vec::new();
    let (mut x, mut y) = (n, m);
    for (d, v) in trail.iter().enumerate().rev() {
        let (d, k) = (d as isize, x as isize - y as isize);
        let before = if down(v, k, d) { k + 1 } else { k - 1 };
        let start = v[at(before)];
        let start_y = start as isize - before;
        while x > start && y as isize > start_y {
            (x, y) = (x - 1, y - 1);
            steps.push((' ', old[x]));
        }
        if d > 0 {
            if x == start {
                y -= 1;
                steps.push(('+', new[y]));
            } else {
                x -= 1;
                steps.push(('-', old[x]));
            }
        }
    }
    steps.reverse();
    Some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_edit_deep_in_large_file_keeps_exact_line_numbers_and_tabs() {
        let mut old_lines: Vec<String> = (1..=3889)
            .map(|i| format!("satir {i}\tdeger {i}"))
            .collect();
        let mut new_lines = old_lines.clone();
        old_lines[3880] = "%{pct:.0} önbellek\t{pct:.0}% cached".into();
        new_lines[3880] = "%{cache_pct:.0} önbellek\t{cache_pct:.0}% cached".into();
        let old = old_lines.join("\n");
        let new = new_lines.join("\n");

        let mut diff = Diff::new(
            Path::new("/p"),
            Some("/p/window.txt"),
            Some("/p/window.txt"),
            64 * 1024,
        );
        diff.compare(0, &old, &new);
        assert_eq!(diff.counts(), (1, 1));
        let text = diff.text();
        assert!(text.contains("@@ -3878,7 +3878,7 @@"), "{text}");
        assert!(
            text.contains("-%{pct:.0} önbellek\t{pct:.0}% cached"),
            "{text}"
        );
        assert!(
            text.contains("+%{cache_pct:.0} önbellek\t{cache_pct:.0}% cached"),
            "{text}"
        );
        assert!(
            !text.contains("<U+0009>"),
            "tabs should stay literal: {text}"
        );
        assert!(
            text.len() < 1024,
            "tiny diff expected, got {} bytes",
            text.len()
        );
    }

    #[test]
    fn multi_hunk_edit_splits_into_separate_numbered_hunks() {
        let old_lines: Vec<String> = (1..=100).map(|i| format!("line {i}")).collect();
        let mut new_lines = old_lines.clone();
        new_lines[9] = "changed 10".into();
        new_lines[89] = "changed 90".into();
        let old = old_lines.join("\n");
        let new = new_lines.join("\n");
        let hunks = compare_text(&old, &new, &mut false);
        assert_eq!(hunks.len(), 2);
        assert_eq!((hunks[0].0, hunks[0].1), (7, 7));
        assert_eq!((hunks[1].0, hunks[1].1), (87, 87));
    }

    #[test]
    fn final_line_breaks_and_large_edits_remain_visible() {
        let make = || Diff::new(Path::new("/p"), Some("file"), Some("file"), 64 * 1024);
        let mut diff = make();
        diff.compare(0, "abc", "abc\n");
        assert_eq!(diff.counts(), (1, 1));
        assert!(
            diff.text()
                .contains("-abc\n\\ No newline at end of file\n+abc")
        );
        let mut diff = make();
        diff.compare(0, &"a\n".repeat(250), &"b\n".repeat(250));
        assert!(diff.text().contains("yaklaşık satır"));
    }

    #[test]
    fn create_delete_and_unchanged_texts() {
        assert!(compare_text("a\nb", "a\nb", &mut false).is_empty());
        assert_eq!(
            compare_text("", "a\nb", &mut false),
            vec![(0, 1, vec![('+', "a\n"), ('+', "b")])]
        );
        assert_eq!(
            compare_text("a\nb", "", &mut false),
            vec![(1, 0, vec![('-', "a\n"), ('-', "b")])]
        );
    }
}
