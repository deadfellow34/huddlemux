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
            let line = head(line, self.limit).trim_end_matches('\r');
            self.text.push_str(&shown(line))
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
