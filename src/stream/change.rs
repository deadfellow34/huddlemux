//! The change of a step in little room. The files that do not fit keep their names and the
//! true number of their lines.
use crate::{
    git::status::LONG,
    model::safe,
    stream::{detail::head, diff::CUT},
};

/// Stands in the header of a file of which only the first lines follow, before the number of
/// all its added and of all its removed lines.
// Keep this wire marker readable by previous clients and archived turns.
pub const COUNT: &str = "ortak-count ";
/// Less than this of a file is not worth the room.
const LEAST: usize = 1024;

/// One file of a patch: as Git writes it, or below its name alone as Codex does.
#[derive(Debug, Default, PartialEq)]
struct File<'a> {
    name: &'a str,
    created: bool,
    deleted: bool,
    added: u32,
    removed: u32,
    /// Its lines were counted before some of them were taken away. This says so.
    word: Option<&'a str>,
    /// The lines that name it, and those below.
    head: &'a str,
    body: &'a str,
}
impl File<'_> {
    /// The lines that name it as Git does. Only below such ones a reader looks for the words
    /// of Ortak.
    fn title(&self) -> String {
        if self.head.starts_with("diff --git ") {
            let sides = self
                .head
                .find("\n--- ")
                .map_or(self.head.len(), |at| at + 1);
            let lines = self.head[..sides].lines();
            let lines = lines.filter(|line| !counts(line));
            return lines.map(|line| format!("{line}\n")).collect();
        }
        let name = self.name;
        let became = match (self.created, self.deleted) {
            (true, _) => "new file mode 100644\n",
            (_, true) => "deleted file mode 100644\n",
            _ => "",
        };
        format!("diff --git a/{name} b/{name}\n{became}")
    }
    /// The same with a word about its lines.
    fn told(&self, word: &str) -> String {
        format!("{}{word}{} {}\n", self.title(), self.added, self.removed)
    }
}

/// The patch in `most` bytes.
pub(crate) fn fit(patch: &str, most: usize) -> String {
    if patch.len() <= most {
        return safe(patch);
    }
    let files = files(patch);
    let long: Vec<_> = files.iter().map(|file| file.told(LONG)).collect();
    // The names of all that follow go before the lines of one, but never before all lines.
    let mut names: usize = long.iter().map(String::len).sum();
    let most = most - CUT.len();
    let mut out = String::new();
    let mut whole = true;
    for (file, long) in files.iter().zip(long) {
        names -= long.len();
        let left = most.saturating_sub(out.len());
        let room = left.saturating_sub(names.min(most / 2));
        let title = if whole {
            file.head.to_owned()
        } else {
            file.title() + &file.word.map(|w| format!("{w}\n")).unwrap_or_default()
        };
        let size = title.len() + file.body.len() + 1;
        if size <= room {
            out.push_str(&title);
            out.push_str(file.body.trim_end_matches('\n'));
            out.push('\n');
            continue;
        }
        whole = false;
        let begun = file.told(COUNT);
        if room >= begun.len() + LEAST {
            let part = head(file.body, room - begun.len());
            // Half a line would say something else.
            let part = part.rsplit_once('\n').map_or("", |(lines, _)| lines);
            // One line can be a whole minified file.
            if part.lines().any(|line| !line.starts_with("@@ -")) {
                out.push_str(&format!("{begun}{part}\n"));
                continue;
            }
        }
        if long.len() > left {
            return safe(out.trim_end_matches('\n')) + CUT;
        }
        out.push_str(&long)
    }
    safe(&out)
}

/// Whether a patch has all of its lines. A line of a file has a sign in front of it, so none
/// can look like the words that say something is missing.
pub(crate) fn whole(patch: &str) -> bool {
    !patch
        .lines()
        .any(|line| counts(line) || line == CUT.trim_start())
}
/// The line says how many lines of a file there are.
fn counts(line: &str) -> bool {
    line.starts_with(COUNT) || line.starts_with(LONG)
}
/// The two numbers behind a sign in "@@ -4,3 +4,6 @@".
fn count(range: &str) -> Option<u32> {
    range
        .split_once(',')
        .map_or(Some(1), |(_, n)| n.parse().ok())
}
fn hunk(line: &str) -> Option<(u32, u32)> {
    let (ranges, _) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    Some((count(old)?, count(new)?))
}
fn path(line: &str) -> &str {
    let line = line.split('\t').next().unwrap_or(line).trim();
    let sides = line.strip_prefix("a/").or_else(|| line.strip_prefix("b/"));
    sides.unwrap_or(line)
}

/// The files of a patch with their lines counted, as the window counts them.
fn files(patch: &str) -> Vec<File<'_>> {
    let mut lines = Vec::new();
    let mut at = 0;
    for line in patch.split_inclusive('\n') {
        lines.push((at, line.trim_end_matches(['\n', '\r'])));
        at += line.len()
    }
    let starts = |i: usize, word: &str| lines.get(i).is_some_and(|(_, l)| l.starts_with(word));
    // Of each file: where it begins, where its lines begin, and what is known of it.
    let mut all: Vec<(usize, usize, File<'_>)> = Vec::new();
    let mut open = (0u32, 0u32);
    // The lines that name it are still being read.
    let mut naming = false;
    // Lines with a sign that stand under no "@@".
    let mut marked: (Vec<&str>, Vec<&str>) = Default::default();
    let settle = |marked: &mut (Vec<&str>, Vec<&str>), file: Option<&mut File<'_>>| {
        let (old, new) = std::mem::take(marked);
        if let Some(file) = file {
            // They are the text before and after it. What both have is no change.
            let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
            let (old, new) = (&old[same..], &new[same..]);
            let ends = old.iter().rev().zip(new.iter().rev());
            let same = ends.take_while(|(a, b)| a == b).count();
            file.removed += (old.len() - same) as u32;
            file.added += (new.len() - same) as u32
        }
    };
    for (i, &(at, line)) in lines.iter().enumerate() {
        let sides = line.starts_with("--- ") && starts(i + 1, "+++ ") && starts(i + 2, "@@ -");
        if open != (0, 0) && !(sides && open != (1, 1)) {
            let (old, new) = &mut open;
            let file = &mut all.last_mut().expect("a hunk has a file").2;
            let read = match line.as_bytes().first() {
                Some(b'+') if *new > 0 => {
                    (file.added, *new) = (file.added + 1, *new - 1);
                    true
                }
                Some(b'-') if *old > 0 => {
                    (file.removed, *old) = (file.removed + 1, *old - 1);
                    true
                }
                Some(b' ') | None => {
                    (*old, *new) = (old.saturating_sub(1), new.saturating_sub(1));
                    true
                }
                Some(b'\\') => true,
                // The counts were wrong.
                _ => false,
            };
            if read {
                continue;
            }
            open = (0, 0)
        }
        let whole = line.strip_prefix("diff --git ");
        if whole.is_some() || sides && !naming {
            settle(&mut marked, all.last_mut().map(|(_, _, file)| file));
            let name = whole.map_or(path(line.get(4..).unwrap_or_default()), |rest| {
                path(rest.rsplit_once(" b/").map_or(rest, |(_, name)| name))
            });
            let file = File {
                name,
                created: whole.is_none() && line.ends_with("/dev/null"),
                ..Default::default()
            };
            all.push((at, at, file));
            naming = true
        } else if naming && counts(line) {
            let file = &mut all.last_mut().expect("it was named").2;
            file.word.get_or_insert(line);
        } else if let Some(name) = line.strip_prefix("+++ ").filter(|_| naming) {
            let file = &mut all.last_mut().expect("it was named").2;
            match name.trim() == "/dev/null" {
                true => file.deleted = true,
                false => file.name = path(name),
            }
        } else if let Some(counts) = hunk(line).filter(|_| !all.is_empty()) {
            let (_, body, file) = all.last_mut().expect("not empty");
            settle(&mut marked, Some(file));
            if std::mem::take(&mut naming) {
                *body = at
            }
            open = counts
        } else if line.starts_with(['+', '-']) && !naming && !all.is_empty() {
            match line.strip_prefix('+') {
                Some(new) => marked.1.push(new),
                None => {
                    if !marked.1.is_empty() {
                        settle(&mut marked, all.last_mut().map(|(_, _, file)| file))
                    }
                    marked.0.push(&line[1..])
                }
            }
        } else if naming || line.trim().is_empty() {
        } else if starts(i + 1, "@@ -") || starts(i + 1, "+") || starts(i + 1, "-") {
            // The path alone on its line.
            settle(&mut marked, all.last_mut().map(|(_, _, file)| file));
            let next = lines.get(i + 1).map_or(patch.len(), |(at, _)| *at);
            let file = File {
                name: line,
                ..Default::default()
            };
            all.push((at, next, file))
        }
    }
    settle(&mut marked, all.last_mut().map(|(_, _, file)| file));
    let ends: Vec<_> = all.iter().skip(1).map(|(at, ..)| *at).collect();
    let ends = ends.into_iter().chain([patch.len()]);
    let mut files = Vec::with_capacity(all.len());
    for ((at, body, file), end) in all.into_iter().zip(ends) {
        // Without a hunk all of it names the file.
        let body = if body == at { end } else { body };
        let head = &patch[at..body];
        let word = file.word.filter(|_| head.starts_with("diff --git "));
        let mut told = word.into_iter().flat_map(|w| w.split(' ').skip(1));
        let mut told = |known: u32| told.next().and_then(|n| n.parse().ok()).unwrap_or(known);
        files.push(File {
            added: told(file.added),
            removed: told(file.removed),
            word,
            head,
            body: &patch[body..end],
            ..file
        })
    }
    files
}

#[cfg(test)]
mod tests;
