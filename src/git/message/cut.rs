//! What may leave this computer from the patch of one file, and as much of that as there is room for.
use super::super::{header, likely_secret, opinion::safe};

/// Room for the word about what is missing.
const NOTE: usize = 90;
/// Takes the place of a line that stays here.
const HELD: &str = "[line left out, it may hold a secret]";

pub(super) fn long(text: &str) -> usize {
    text.chars().count()
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Sifted {
    /// The patch without its doubtful lines, and how many those were.
    Open(String, usize),
    /// What was in the file before looks like a key. Its other lines can belong to it.
    Closed,
    /// The change adds a likely key or password in this line of the file.
    Secret(usize),
}

/// The rules of a review by another provider, line by line.
pub(super) fn sift(patch: &str) -> Sifted {
    let mut out = String::with_capacity(patch.len());
    // The line in the new file, once the first block has begun.
    let (mut held, mut closed, mut line) = (0, false, None);
    for row in patch.split_inclusive('\n') {
        let text = row.trim_end_matches(['\r', '\n']);
        if text.starts_with("@@ ") {
            line = Some(header(text).unwrap_or_default());
            out.push_str(&place(text));
            out.push('\n');
            continue;
        }
        let Some(at) = line.as_mut().filter(|_| !text.starts_with('\\')) else {
            out.push_str(row);
            continue;
        };
        // With one of its settings Git leaves an empty line without a sign.
        let (sign, body) = text.split_at_checked(1).unwrap_or((" ", ""));
        if likely_secret(body.trim()) {
            if sign == "+" {
                return Sifted::Secret(*at);
            }
            closed = true;
        }
        *at += usize::from(sign != "-");
        if open(body) {
            out.push_str(row);
        } else {
            held += 1;
            out.push_str(&format!("{sign}{HELD}\n"));
        }
    }
    if closed {
        return Sifted::Closed;
    }
    Sifted::Open(out, held)
}
/// Tabs are part of many files and hide nothing.
fn open(line: &str) -> bool {
    safe(&line.replace('\t', " "))
}
/// Behind the numbers of a block Git repeats a line of the file.
fn place(row: &str) -> String {
    let end = row[2..].find("@@").map_or(row.len(), |i| i + 4);
    let (numbers, line) = row.split_at(end);
    if open(line) && !likely_secret(line.trim()) {
        return row.into();
    }
    numbers.into()
}

/// The top of a patch and its blocks. Every line of a file has a sign before it, so nothing in
/// a file can look like the start of a block.
fn parts(patch: &str) -> (&str, Vec<&str>) {
    let starts = patch.match_indices("\n@@ ").map(|(i, _)| i + 1);
    let starts = starts.chain([patch.len()]).collect::<Vec<_>>();
    let blocks = starts.windows(2).map(|w| &patch[w[0]..w[1]]).collect();
    (&patch[..starts[0]], blocks)
}

/// The patch, or as many of its blocks as fit into `room` characters with a note about the
/// others. None when that would say nothing.
pub(super) fn fit(patch: &str, room: usize) -> Option<String> {
    if long(patch) <= room {
        return Some(patch.into());
    }
    let (head, blocks) = parts(patch);
    let mut left = room.checked_sub(NOTE + long(head))?;
    let mut out = String::from(head);
    let mut missing = 0;
    for block in &blocks {
        match left.checked_sub(long(block)) {
            Some(rest) => {
                left = rest;
                out.push_str(block);
            }
            None => missing += 1,
        }
    }
    if missing < blocks.len() {
        let all = blocks.len();
        out.push_str(&format!("[not shown: {missing} of the {all} blocks]\n"));
        return Some(out);
    }
    // A new file is a single block, however long it is. Its beginning tells more than its name.
    let rows = blocks.first()?.split_inclusive('\n').collect::<Vec<_>>();
    let mut shown = 0;
    for row in &rows {
        let Some(rest) = left.checked_sub(long(row)) else {
            break;
        };
        left = rest;
        out.push_str(row);
        shown += 1;
    }
    if shown < 2 {
        return None;
    }
    out.push_str(&match blocks.len() - 1 {
        0 => format!("[not shown: the other {} lines]\n", rows.len() - shown),
        n => format!(
            "[not shown: the other {} lines and {n} more blocks]\n",
            rows.len() - shown
        ),
    });
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n";
    fn block(at: usize, rows: usize) -> String {
        let row = |n| format!("+satır {n} ışık\n");
        format!(
            "@@ -{at},0 +{at},{rows} @@ fn iş()\n{}",
            (0..rows).map(row).collect::<String>()
        )
    }

    #[test]
    fn a_patch_is_cut_between_its_blocks() {
        let patch = format!("{HEAD}{}{}{}", block(1, 3), block(20, 400), block(900, 3));
        assert_eq!(fit(&patch, long(&patch)).unwrap(), patch);
        let cut = fit(&patch, 400).unwrap();
        assert!(long(&cut) <= 400, "{}", long(&cut));
        // The long one in the middle is missing, the short one after it is not.
        let kept = format!("{HEAD}{}{}", block(1, 3), block(900, 3));
        let note = "[not shown: 1 of the 3 blocks]\n";
        assert_eq!(cut, kept + note);
    }

    #[test]
    fn a_single_long_block_keeps_its_first_lines() {
        let patch = format!("{HEAD}{}", block(1, 4000));
        let cut = fit(&patch, 1000).unwrap();
        assert!(long(&cut) <= 1000 && cut.starts_with(HEAD) && cut.contains("+satır 40 ışık\n"));
        let (kept, note) = cut.rsplit_once("[not shown: the other ").unwrap();
        assert!(kept.ends_with(" ışık\n"), "a line was cut");
        let lines = kept.lines().count() - HEAD.lines().count();
        assert_eq!(note, format!("{} lines]\n", 4001 - lines));
        // One endless line, as in a file that a program wrote.
        let patch = format!("{HEAD}@@ -1 +1 @@\n+{}\n", "x".repeat(5000));
        assert_eq!(fit(&patch, 1000), None);
        // Not even the top fits.
        assert_eq!(fit(&patch, 30), None);
        // Nothing but another name or another mode.
        let patch = "diff --git a/x b/y\nrename from x\nrename to y\n";
        assert_eq!(fit(patch, 1000).unwrap(), patch);
        assert_eq!(fit(patch, 10), None);
    }

    #[test]
    fn a_line_in_a_file_cannot_look_like_a_block() {
        let patch = format!("{HEAD}@@ -1 +1,2 @@\n+@@ -9 +9 @@\n ışık\n");
        let (head, blocks) = parts(&patch);
        assert_eq!((head, blocks.len()), (HEAD, 1));
    }

    #[test]
    fn doubtful_lines_stay_here() {
        let patch = format!(
            "{HEAD}@@ -3,3 +5,4 @@ fn cookie()\n \tiç\r\n-let cookie = 1;\n+disk-12\n+{{ sk-12 }}\n\\ No newline at end of file\n"
        );
        let held = format!(
            "{HEAD}@@ -3,3 +5,4 @@\n \tiç\r\n-{HELD}\n+disk-12\n+{HELD}\n\\ No newline at end of file\n"
        );
        assert_eq!(sift(&patch), Sifted::Open(held, 2));
        // Something that nobody would see in the field for the message.
        let patch = format!("{HEAD}@@ -1 +1 @@\n+gör\u{200b}ünmez\n");
        assert!(matches!(sift(&patch), Sifted::Open(_, 1)));
        // The names in the header are not content.
        let patch = "diff --git a/cookie b/cookie\nrename from cookie\nrename to b\n";
        assert_eq!(sift(patch), Sifted::Open(patch.into(), 0));
    }

    #[test]
    fn a_key_stops_everything_and_an_old_one_closes_its_file() {
        let key = r#"password = "gizli-değer""#;
        let patch = format!("{HEAD}@@ -1,3 +7,4 @@\n bir\n-iki\n\n+üç\n+{key}\n");
        assert_eq!(sift(&patch), Sifted::Secret(10));
        for sign in ['-', ' '] {
            let patch = format!("{HEAD}@@ -1,2 +7,3 @@\n{sign}{key}\n+MIIB\n");
            assert_eq!(sift(&patch), Sifted::Closed, "{sign}");
        }
        // The new one counts, also behind the old one.
        let patch = format!("{HEAD}@@ -1 +1 @@\n-{key}\n+{key}\n");
        assert_eq!(sift(&patch), Sifted::Secret(1));
    }
}
