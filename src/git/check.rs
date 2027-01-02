//! A look through everything that changed for what does not belong into a commit: keys, marks
//! of a conflict, debugging aids. It reads the added lines only.
use super::{
    Finding, Path, Result,
    inspect::inspect_marked,
    patch,
    status::{self, Change, Kind},
    tear,
};
use std::collections::HashMap;

/// Files that are compared one by one. All tracked files together need a single call.
const SINGLE: usize = 300;
/// Findings that are told.
const MOST: usize = 300;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// The one file that somebody wanted to know about, if it was only one.
    pub only: Option<String>,
    /// Files that were looked through.
    pub files: usize,
    /// Files that were not: binary, too large or too many.
    pub skipped: usize,
    /// The grave ones first.
    pub findings: Vec<Finding>,
    /// More were found than are told.
    pub cut: bool,
}
impl Checked {
    /// The same for changes that somebody else has compared.
    pub fn of(patch: &str) -> Self {
        let mut found = Self::default();
        files(patch).for_each(|part| found.read(part, &HashMap::new()));
        found.sorted()
    }
    /// The grave ones first, and not more than anybody would read.
    fn sorted(mut self) -> Self {
        let order = |f: &Finding| (f.rank(), f.file.clone(), f.line);
        self.findings.sort_by_cached_key(order);
        self.cut |= self.findings.len() > MOST;
        self.findings.truncate(MOST);
        self
    }
    /// The patch of one file. Anything else is a sentence about it.
    fn read(&mut self, patch: &str, rows: &HashMap<String, usize>) {
        // Every line of a file begins with a sign, so none of them can be taken for these.
        let says = |words: &str| patch.contains(&format!("\n{words}"));
        let unread = says("Binary files ") || says(status::LONG);
        if !patch.starts_with("diff --git ") || unread {
            self.skipped += 1;
            return;
        }
        self.files += 1;
        self.findings.extend(inspect_marked(patch, rows).1)
    }
}

/// `only` is a path from the list of changes.
pub fn check(dir: &Path, only: Option<&str>) -> Result<Checked> {
    let list = status::status(dir)?;
    let wanted = |c: &&Change| only.is_none_or(|path| c.path == path);
    let mut single: Vec<&Change> = list.changes.iter().filter(wanted).collect();
    let mut found = Checked {
        only: only.map(Into::into),
        ..Checked::default()
    };
    let names: Vec<_> = single.iter().map(|c| &*c.path).collect();
    // Without them the usual length has to do.
    let rows = tear::rows(&list.root, &names).unwrap_or_default();
    if only.is_none()
        && let Some(patch) = patch::whole(&list.root, &list.oid)?
    {
        files(&patch).for_each(|part| found.read(part, &rows));
        single.retain(|c| c.kind == Kind::Untracked)
    }
    for change in single.iter().take(SINGLE) {
        // A file that cannot be read now is no reason to say nothing of the others.
        found.read(
            &patch::file_diff(&list.root, change).unwrap_or_default(),
            &rows,
        )
    }
    found.skipped += single.len().saturating_sub(SINGLE);
    found.cut = list.truncated;
    Ok(found.sorted())
}
/// The parts of a patch, one for each file. No line of a file begins like a header.
fn files(patch: &str) -> impl Iterator<Item = &str> {
    let head = "diff --git ";
    let later = patch.match_indices("\ndiff --git ").map(|(i, _)| i + 1);
    let mut starts = patch
        .starts_with(head)
        .then_some(0)
        .into_iter()
        .chain(later);
    let mut next = starts.next();
    std::iter::from_fn(move || {
        let start = next?;
        next = starts.next();
        Some(&patch[start..next.unwrap_or(patch.len())])
    })
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{ODD, Repo};
    use super::*;

    fn told(c: &Checked) -> Vec<(&str, usize, u8)> {
        let told = c.findings.iter();
        told.map(|f| (&*f.file, f.line, f.rank())).collect()
    }

    #[test]
    fn new_changed_and_moved_files_are_read_and_the_grave_things_come_first() {
        let r = Repo::new();
        r.write("eski.txt", "a\nb\nc\nd\ndebugger;\n");
        r.commit("iki");
        r.write("a.txt", "bir \niki\nüç\n");
        r.write("alt/b.txt", "bir\niki\n<<<<<<< HEAD\nüç\n");
        r.write(
            "yeni klasör/ışık.py",
            "x = 1\nbreakpoint()\nPASSWORD = 'çok-gizli'\n",
        );
        // What was in a moved file before is not new.
        r.git(&["mv", "--", "eski.txt", ODD]);
        let c = check(&r.dir, None).unwrap();
        assert_eq!(
            told(&c),
            [
                ("alt/b.txt", 3, 0),
                ("yeni klasör/ışık.py", 3, 0),
                ("yeni klasör/ışık.py", 2, 1),
                ("a.txt", 1, 2),
            ]
        );
        assert_eq!((c.files, c.skipped, c.cut), (4, 0, false));
        // From a folder inside, and for one file alone.
        assert_eq!(check(&r.path("alt"), None).unwrap(), c);
        let one = check(&r.dir, Some("yeni klasör/ışık.py")).unwrap();
        assert_eq!((one.files, one.findings.len()), (1, 2));
        assert_eq!(one.only.as_deref(), Some("yeni klasör/ışık.py"));
        let none = check(&r.dir, Some("yok.txt")).unwrap();
        assert_eq!((none.files, none.skipped, none.findings.len()), (0, 0, 0));
    }

    #[test]
    fn what_cannot_be_read_is_counted() {
        let r = Repo::empty();
        r.write("a.txt", "debugger;\n");
        std::fs::write(r.path("resim.png"), [0, 1, 2, 0]).unwrap();
        r.write("büyük.txt", &"satır satır\n".repeat(200_000));
        let c = check(&r.dir, None).unwrap();
        assert_eq!((c.files, c.skipped), (1, 2));
        assert_eq!(told(&c), [("a.txt", 1, 1)]);
        // Staged, too much for a single patch.
        r.git(&["add", "-A"]);
        let c = check(&r.dir, None).unwrap();
        assert_eq!((c.files, c.skipped), (1, 2));
        // Now a single patch holds them all.
        r.remove("büyük.txt");
        r.git(&["add", "-A"]);
        let c = check(&r.dir, None).unwrap();
        assert_eq!((c.files, c.skipped, c.findings.len()), (1, 1, 1));
    }

    #[test]
    fn a_file_that_was_only_named_was_not_looked_through() {
        let patch = "diff --git a/a.lock b/a.lock\nindex 1..2 100644\nortak-long 90000 3\n\
            diff --git a/b.txt b/b.txt\nindex 1..2 100644\n--- a/b.txt\n+++ b/b.txt\n\
            @@ -1 +1,2 @@\n bir\n+ortak-long 1 0\n";
        let c = Checked::of(patch);
        assert_eq!((c.files, c.skipped, c.findings.len()), (1, 1, 0));
    }

    #[test]
    fn an_underlined_heading_is_no_conflict() {
        let r = Repo::new();
        r.write("a.txt", "Başlık\n============\n\n    <<<<<<< örnek\n");
        assert!(check(&r.dir, None).unwrap().findings.is_empty());
        r.write(
            "a.txt",
            "<<<<<<< HEAD\nbir\n||||||| eski\n=======\niki\n>>>>>>> yan\n",
        );
        // One conflict is one finding, however many marks it has.
        let lines = |r: &Repo| {
            let found = check(&r.dir, None).unwrap().findings;
            found.iter().map(|f| f.line).collect::<Vec<_>>()
        };
        assert_eq!(lines(&r), [1]);
        // Two of them, and a mark that somebody forgot.
        r.write(
            "a.txt",
            "<<<<<<< HEAD\nbir\n=======\niki\n>>>>>>> yan\nüç\n<<<<<<< HEAD\n=======\n>>>>>>> yan\n>>>>>>> yan\n",
        );
        r.write("b.txt", "=======\n");
        assert_eq!(lines(&r), [1, 7, 10, 1]);
    }

    #[test]
    fn a_finding_shows_its_line_but_no_secret() {
        let r = Repo::new();
        let long = "ş".repeat(300);
        r.write(
            "a.js",
            &format!(
                "\tif (x)  debugger;\u{202e}\ndebugger;\n  const password = 'çok-gizli';  \n{long}ab \t \ndebugger;{long}\n"
            ),
        );
        let found = check(&r.dir, None).unwrap().findings;
        let code = |line| &*found.iter().find(|f| f.line == line).unwrap().code;
        assert_eq!(code(2), "debugger;");
        assert_eq!(code(3), "");
        assert_eq!(code(4), format!("…{}ab·→·", "ş".repeat(158)));
        assert_eq!(code(5), format!("debugger;{}…", "ş".repeat(151)));
        assert!(found.iter().all(|f| !f.code.contains("gizli")));
        assert_eq!(found[0].line, 3, "the grave one first");
        // The same from a patch that another computer has sent.
        r.git(&["add", "-A"]);
        let patch = r.git(&["diff", "--cached"]);
        assert_eq!(Checked::of(&patch).findings, found);
        assert_eq!(
            Checked::of("İncelenecek değişiklik yok."),
            Checked::default()
        );
    }

    #[test]
    fn many_findings_end_with_the_least_grave() {
        let r = Repo::new();
        for i in 0..5 {
            r.write(&format!("{i}.txt"), &"x \n".repeat(90));
        }
        r.write("son.txt", "debugger;\n");
        let c = check(&r.dir, None).unwrap();
        assert!(c.cut && c.findings.len() == MOST);
        assert_eq!(c.findings[0].file, "son.txt");
    }
}
