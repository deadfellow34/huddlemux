//! File changes of a Codex log as one unified diff. Events and items keep the
//! hunks with their line numbers. The patch in a raw call has none.
use super::items::{Fields, text};
use crate::{
    json::Value,
    model::clean,
    stream::{
        change::{self, COUNT},
        diff::{Diff, Rows, name},
    },
};
use std::path::Path;

/// Bytes of a whole patch.
const LIMIT: usize = 256 * 1024;
/// Lines read of one change. Each takes two bytes at least, so more of them could
/// not be shown. The rest is counted.
const LINES: usize = LIMIT / 2;
/// The names of more files than this do not fit either, and that is said then.
const FILES: usize = LIMIT / 16;

#[derive(Default)]
pub(super) struct Edit<'v> {
    path: &'v str,
    /// The new path of a file that was moved.
    to: &'v str,
    created: bool,
    deleted: bool,
    hunks: Vec<Hunk<'v>>,
    /// Added and removed lines that were not collected.
    more: (usize, usize),
}
struct Hunk<'v> {
    old: u64,
    new: u64,
    place: &'v str,
    rows: Rows<'v>,
}

/// The files of an event or an item: a map from the path to its change.
pub(super) fn recorded<'v>(changes: &'v Value<'v>) -> Vec<Edit<'v>> {
    let Value::Object(files) = changes else {
        return vec![];
    };
    let edit = |(path, change): &'v (_, Value<'v>)| {
        let path: &std::borrow::Cow<'v, str> = path;
        let (kind, change) = match change {
            // Older logs wrote the kind around the change.
            Value::Object(o) if o.len() == 1 && o[0].0 != "type" => (o[0].0.as_ref(), &o[0].1),
            change => (change["type"].text(), change),
        };
        let mut content = change["content"].text().lines();
        let mut all = |sign: char| {
            let lines = content.by_ref().take(LINES);
            lines.map(|l| (sign, l)).collect::<Rows<'v>>()
        };
        let (hunks, more) = match kind {
            "add" => (vec![Hunk::new(0, 1, all('+'))], (content.count(), 0)),
            "delete" => (vec![Hunk::new(1, 0, all('-'))], (0, content.count())),
            _ => hunks(change["unified_diff"].text()),
        };
        Edit {
            path,
            to: change["move_path"].text(),
            created: kind == "add",
            deleted: kind == "delete",
            hunks,
            more,
        }
    };
    files.iter().map(edit).collect()
}
/// The files of a patch as the model writes it for `apply_patch`.
pub(super) fn written(patch: &str) -> Vec<Edit<'_>> {
    let mut edits: Vec<Edit<'_>> = vec![];
    for (i, line) in patch.lines().enumerate() {
        let start = |mark: &str| line.strip_prefix(mark).map(str::trim);
        let file = if let Some(path) = start("*** Add File: ") {
            Edit {
                path,
                created: true,
                hunks: vec![Hunk::new(0, 1, vec![])],
                ..Default::default()
            }
        } else if let Some(path) = start("*** Delete File: ") {
            Edit {
                path,
                deleted: true,
                ..Default::default()
            }
        } else if let Some(path) = start("*** Update File: ") {
            Edit {
                path,
                ..Default::default()
            }
        } else {
            if let Some(edit) = edits.last_mut() {
                match start("*** Move to: ") {
                    Some(to) => edit.to = to,
                    None if i < LINES => edit.line(line),
                    None => edit.count(line),
                }
            }
            continue;
        };
        if edits.len() > FILES {
            break;
        }
        edits.push(file)
    }
    edits
}
/// The patch of a command that does nothing but apply it.
pub(super) fn called<'v>(command: &'v Value<'v>) -> Option<&'v str> {
    let tool = |s: &str| matches!(s, "apply_patch" | "applypatch");
    let script = match command.items() {
        [name, patch] if tool(name.text()) => return Some(patch.text()),
        [_, option, script] if matches!(option.text(), "-lc" | "-c") => script.text(),
        _ => command.text(),
    };
    let (name, rest) = script.trim().split_once([' ', '<'])?;
    let from = rest.find("*** Begin Patch").filter(|_| tool(name))?;
    let mark = rest[..from].trim().trim_start_matches('<').trim();
    let patch = &rest[from..];
    let end = patch.rfind("*** End Patch")? + "*** End Patch".len();
    (patch[end..].trim() == mark.trim_matches(['\'', '"'])).then(|| &patch[..end])
}
/// The files as a live item names them.
pub(super) fn named<'v>(edits: &[Edit<'v>]) -> Value<'v> {
    let file = |e: &Edit<'v>| {
        let kind: Fields<'v> = vec![("move_path".into(), text(e.to))];
        Value::Object(vec![
            ("path".into(), text(e.path)),
            ("kind".into(), Value::Object(kind)),
        ])
    };
    Value::Array(edits.iter().map(file).collect())
}
pub(super) fn patch(cwd: &Path, edits: Vec<Edit<'_>>) -> String {
    let all = joined(cwd, edits);
    match all.len() > LIMIT {
        true => change::fit(&all, LIMIT),
        false => all,
    }
}
/// The changes with a little more than what can be shown of them.
fn joined(cwd: &Path, edits: Vec<Edit<'_>>) -> String {
    let mut room = 8 * LIMIT;
    let each = edits.into_iter().map(|edit| {
        let diff = edit.diff(cwd, LIMIT.min(room));
        room = room.saturating_sub(diff.len());
        diff
    });
    each.collect::<Vec<_>>().join("\n")
}

/// The hunks of a unified diff. What stands before the first names the files.
fn hunks(diff: &str) -> (Vec<Hunk<'_>>, (usize, usize)) {
    let mut edit = Edit::default();
    let mut lines = diff.lines();
    for line in lines.by_ref().take(LINES) {
        if line.starts_with("@@") || !edit.hunks.is_empty() {
            edit.line(line)
        }
    }
    lines.for_each(|line| edit.count(line));
    (edit.hunks, edit.more)
}
/// Where a hunk begins on both sides, and the code around it.
fn header(line: &str) -> Option<(u64, u64, &str)> {
    let (ranges, place) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let start = |range: &str| range.split(',').next().and_then(|n| n.parse().ok());
    Some((start(old)?, start(new)?, place.trim()))
}
impl<'v> Hunk<'v> {
    fn new(old: u64, new: u64, rows: Rows<'v>) -> Self {
        Self {
            old,
            new,
            place: "",
            rows,
        }
    }
}
impl<'v> Edit<'v> {
    fn count(&mut self, line: &str) {
        self.more.0 += usize::from(line.starts_with('+'));
        self.more.1 += usize::from(line.starts_with('-'))
    }
    fn line(&mut self, line: &'v str) {
        if let Some(place) = line.strip_prefix("@@") {
            // A raw patch only names the code around the change. Its lines are
            // counted from one, because the log does not say where they stand.
            let (old, new, place) = header(line).unwrap_or((1, 1, place.trim()));
            self.hunks.push(Hunk {
                place,
                ..Hunk::new(old, new, vec![])
            });
            return;
        }
        let row = match line.chars().next() {
            Some(sign @ (' ' | '+' | '-')) => (sign, &line[1..]),
            None => (' ', ""),
            // "\ No newline at end of file" and the marks of a raw patch.
            _ => return,
        };
        if self.hunks.is_empty() {
            self.hunks.push(Hunk::new(1, 1, vec![]))
        }
        if let Some(hunk) = self.hunks.last_mut() {
            hunk.rows.push(row)
        }
    }
    /// The change as Git writes it. A file without lines is told only by the
    /// first ones, and they end what belongs to the file before. Lines beyond `limit`
    /// are only counted.
    fn diff(self, cwd: &Path, limit: usize) -> String {
        let to = if self.to.is_empty() {
            self.path
        } else {
            self.to
        };
        let shown = |path: &str| name(cwd, path).unwrap_or_else(|| clean(path));
        let (from, into) = (shown(self.path), shown(to));
        let mut text = format!("diff --git a/{from} b/{into}");
        if to != self.path {
            text.push_str(&format!("\nrename from {from}\nrename to {into}"))
        } else if self.created {
            text.push_str("\nnew file mode 100644")
        } else if self.deleted {
            text.push_str("\ndeleted file mode 100644")
        }
        let (old, new) = (!self.created, !self.deleted);
        let (old, new) = (old.then_some(self.path), new.then_some(to));
        let mut diff = Diff::new(cwd, old, new, limit);
        for h in self.hunks {
            diff.hunk_in(h.old, h.new, h.place, h.rows)
        }
        if self.more != (0, 0) || diff.full() {
            let (added, removed) = diff.counts();
            let (added, removed) = (added + self.more.0, removed + self.more.1);
            text.push_str(&format!("\n{COUNT}{added} {removed}"))
        }
        let lines = diff.lines();
        if !lines.is_empty() {
            text.push('\n');
            text.push_str(&lines)
        }
        text
    }
}

#[cfg(test)]
mod tests;
