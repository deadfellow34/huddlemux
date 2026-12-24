//! In what order the changed files stand, and which of them share a row. What somebody has
//! written comes first. PDFs, pictures and whole folders that a program has made wait at the
//! end, each kind in one row.
use crate::diff::File;
use huddlemux_core::git::status::{Bulk, Change, Kind, LINES};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

/// So many files that nobody reads still have a row of their own.
const FEW: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// Nothing goes on before these are solved.
    Torn,
    Changed,
    New,
    /// It changed, but there are no lines to read, or far too many.
    Heavy,
    /// New, and without lines that somebody would read.
    Unread,
    /// Came along with a whole folder of new files.
    Brought,
}
impl Rank {
    fn of(c: &Change) -> Self {
        let lines = c.added.unwrap_or(0).saturating_add(c.removed.unwrap_or(0));
        // A folder that is a repository of its own is one row and has no lines.
        let nested = c.path.ends_with('/');
        match (c.is_new(), c.added) {
            _ if c.kind == Kind::Conflict => Self::Torn,
            _ if !c.within.is_empty() => Self::Brought,
            (true, None) if !nested => Self::Unread,
            (new, Some(_)) if lines <= LINES => [Self::Changed, Self::New][usize::from(new)],
            (true, None) => Self::New,
            _ => Self::Heavy,
        }
    }
}
/// Whether the page shows its lines among those of all others. Too many of them are at
/// least named there, but a picture or a repository of its own has none.
pub(super) fn reads(c: &Change) -> bool {
    c.added.is_some() && matches!(Rank::of(c), Rank::Changed | Rank::New | Rank::Heavy)
}
fn key(c: &Change) -> (Rank, &str) {
    (Rank::of(c), &c.path)
}
pub(super) fn sort(changes: &mut [Change]) {
    changes.sort_by(|a, b| key(a).cmp(&key(b)))
}
/// Puts the lines of files into the order of the list and leaves out those that only
/// say that there is nothing to read.
pub(super) fn arrange(files: &mut Vec<File>, changes: &[Change]) {
    let known: HashMap<_, _> = changes.iter().map(|c| (c.path.as_str(), c)).collect();
    let of = |file: &File| known.get(file.path.as_str()).copied();
    files.retain(|f| of(f).is_none_or(|c| reads(c) || c.kind == Kind::Conflict));
    files.sort_by_key(|f| (of(f).is_none(), of(f).map(key)))
}

/// A row of the list, by the place of what it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    File(usize),
    Fold(usize),
}
/// Files that share a row until somebody wants to see them.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Fold {
    /// The folder that they are in, or nothing when nobody could read them.
    pub folder: String,
    /// What they are.
    pub words: String,
    /// In bytes, as far as that is known.
    pub size: u64,
    pub files: Range<usize>,
    pub open: bool,
}
#[derive(Debug, Default)]
pub(super) struct Order {
    pub rows: Vec<Row>,
    pub folds: Vec<Fold>,
    open: HashSet<String>,
}
impl Order {
    /// Lays out files that were sorted. `cut` says that there are more of them.
    pub fn lay(&mut self, changes: &[Change], cut: bool) {
        (self.rows, self.folds) = (Vec::with_capacity(changes.len()), Vec::new());
        let mut at = 0;
        while let Some(first) = changes.get(at) {
            let rank = Rank::of(first);
            let folds = matches!(rank, Rank::Unread | Rank::Brought);
            let with = |c: &&Change| Rank::of(c) == rank && c.within == first.within;
            let files = changes[at..].iter().take_while(with).count();
            if !folds || files <= FEW {
                self.rows.push(Row::File(at));
                at += 1;
                continue;
            }
            let all = at..at + files;
            let open = self.open.contains(&first.within);
            self.rows.push(Row::Fold(self.folds.len()));
            if open {
                self.rows.extend(all.clone().map(Row::File))
            }
            let size = |c: &Change| c.bulk.map_or(0, |(_, size)| size);
            self.folds.push(Fold {
                folder: first.within.clone(),
                words: words(&changes[all.clone()], cut),
                size: changes[all.clone()].iter().map(size).sum(),
                files: all,
                open,
            });
            at += files
        }
        let folds = &self.folds;
        self.open
            .retain(|folder| folds.iter().any(|f| f.folder == *folder));
    }
    /// Opens a row of many files or closes it. The files have to be laid out again.
    pub fn turn(&mut self, folder: &str) {
        if !self.open.remove(folder) {
            self.open.insert(folder.to_owned());
        }
    }
    /// The files that have a row, from the top to the bottom.
    pub fn files(&self) -> impl Iterator<Item = usize> {
        self.rows.iter().filter_map(|row| match row {
            Row::File(i) => Some(*i),
            Row::Fold(_) => None,
        })
    }
    /// The closed row that a file is in.
    pub fn hides(&self, file: usize) -> Option<&Fold> {
        self.folds
            .iter()
            .find(|f| !f.open && f.files.contains(&file))
    }
    pub fn fold(&self, folder: &str) -> Option<&Fold> {
        self.folds.iter().find(|f| f.folder == folder)
    }
    /// Whether the row of this file stands below one that was opened.
    pub fn inside(&self, file: usize) -> bool {
        self.folds.iter().any(|f| f.files.contains(&file))
    }
}
/// "40 PDF, 12 ikili dosya"
fn words(files: &[Change], cut: bool) -> String {
    if !files[0].within.is_empty() {
        let more = if cut { "+" } else { "" };
        return format!("{}{more} yeni dosya", number(files.len()));
    }
    let count = |of: Bulk| {
        files
            .iter()
            .filter(move |c| c.bulk.is_some_and(|(is, _)| is == of))
    };
    let [pdf, binary, long] = [Bulk::Pdf, Bulk::Binary, Bulk::Long].map(|of| count(of).count());
    let other = files.len() - pdf - binary - long;
    let other_words = if other == files.len() {
        "yeni dosya"
    } else {
        "başka dosya"
    };
    let parts = [
        (pdf, "PDF"),
        (binary, "ikili dosya"),
        (long, "çok uzun dosya"),
        (other, other_words),
    ];
    let parts = parts.iter().filter(|(n, _)| *n > 0);
    let parts: Vec<_> = parts
        .map(|(n, of)| format!("{} {of}", number(*n)))
        .collect();
    parts.join(", ")
}
/// "2.400"
pub(super) fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.')
        }
        out.push(digit)
    }
    out
}
/// "1,2 MB". Nothing when it is not known.
pub(crate) fn size(bytes: u64) -> String {
    let of = |unit: f64| bytes as f64 / unit;
    match bytes {
        0 => String::new(),
        1..1024 => format!("{bytes} bayt"),
        1024..1_048_576 => format!("{:.0} KB", of(1024.)),
        1_048_576..1_073_741_824 => format!("{:.1} MB", of(1_048_576.)).replace('.', ","),
        _ => format!("{:.1} GB", of(1_073_741_824.)).replace('.', ","),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::git::wire::View;

    pub fn change(path: &str, kind: Kind, added: Option<u32>) -> Change {
        let mut change = View::plain("main", &[path.into()]).status.changes.remove(0);
        change.kind = kind;
        (change.added, change.removed) = (added, added.map(|_| 0));
        change
    }
    fn pdf(path: &str, size: u64) -> Change {
        Change {
            bulk: Some((Bulk::Pdf, size)),
            ..change(path, Kind::Untracked, None)
        }
    }
    fn names(changes: &[Change]) -> Vec<&str> {
        changes.iter().map(|c| c.path.as_str()).collect()
    }

    #[test]
    fn what_somebody_wrote_stands_before_what_nobody_reads() {
        let mut list = vec![
            pdf("a.pdf", 1),
            change("b.png", Kind::Modified, None),
            change("c.txt", Kind::Untracked, Some(2)),
            change("d.lock", Kind::Modified, Some(LINES + 1)),
            change("e/", Kind::Untracked, None),
            change("f.rs", Kind::Modified, Some(1)),
            change("g.rs", Kind::Conflict, None),
            change("a.rs", Kind::Deleted, Some(0)),
            Change {
                within: "0".into(),
                ..change("0/x.js", Kind::Untracked, Some(1))
            },
        ];
        sort(&mut list);
        let order = [
            "g.rs", "a.rs", "f.rs", "c.txt", "e/", "b.png", "d.lock", "a.pdf", "0/x.js",
        ];
        assert_eq!(names(&list), order);
        let read: Vec<_> = list.iter().filter(|c| reads(c)).collect();
        assert_eq!(read.len(), 4);
        // A few of them keep their own rows.
        let mut order = Order::default();
        order.lay(&list, false);
        assert!(order.folds.is_empty() && order.files().eq(0..9));
    }

    #[test]
    fn many_files_that_nobody_reads_share_a_row() {
        let mut list: Vec<_> = (0..40)
            .map(|n| pdf(&format!("{n:02}.pdf"), 1 << 20))
            .collect();
        list.push(change("z.bin", Kind::Untracked, None));
        list.push(change("son.rs", Kind::Modified, Some(1)));
        for n in 0..1200 {
            list.push(Change {
                within: "paket".into(),
                ..change(&format!("paket/{n}.js"), Kind::Untracked, Some(1))
            })
        }
        sort(&mut list);
        let mut order = Order::default();
        order.lay(&list, false);
        assert_eq!(order.rows, [Row::File(0), Row::Fold(0), Row::Fold(1)]);
        let [unread, brought] = &order.folds[..] else {
            panic!("{:?}", order.folds)
        };
        assert_eq!(unread.words, "40 PDF, 1 başka dosya");
        assert_eq!((unread.size, unread.files.clone()), (40 << 20, 1..42));
        assert_eq!(
            (&*brought.folder, &*brought.words),
            ("paket", "1.200 yeni dosya")
        );
        assert!(order.hides(41).is_some() && order.hides(0).is_none());
        order.turn("");
        order.lay(&list, true);
        assert_eq!((order.rows.len(), order.files().count()), (44, 42));
        assert!(order.hides(41).is_none() && order.inside(41) && !order.inside(0));
        assert_eq!(order.fold("paket").unwrap().words, "1.200+ yeni dosya");
        // What is gone does not come back as an open row.
        order.lay(&[], false);
        order.lay(&list, false);
        assert_eq!(order.rows.len(), 3);
    }

    #[test]
    fn sizes_are_told_in_the_unit_that_fits() {
        let told = [0, 9, 2048, 1_300_000, 3 << 30].map(size);
        assert_eq!(told, ["", "9 bayt", "2 KB", "1,2 MB", "3,0 GB"]);
        assert_eq!([7, 1000, 1234567].map(number), ["7", "1.000", "1.234.567"]);
    }
}
