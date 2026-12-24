//! The files of a project as a tree: one row for every file and folder that is in view.
use std::{cmp::Reverse, collections::HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its place among the paths.
    pub at: usize,
    pub depth: usize,
}

pub fn folder(path: &str) -> bool {
    path.ends_with('/')
}
/// The name of a file or a folder, without the folders around it.
pub fn name(path: &str) -> &str {
    let whole = path.trim_end_matches('/');
    whole.rsplit('/').next().unwrap_or(whole)
}
/// The folders around a file, each with its slash, as the paths have them.
pub fn around(path: &str) -> impl Iterator<Item = &str> {
    let ends = path.match_indices('/').map(|(i, _)| i + 1);
    ends.filter(|end| *end < path.len()).map(|end| &path[..end])
}
/// The rows for `paths`, which are in byte order and have a folder before what it holds.
/// Only the folders in `open` show what is in them.
pub fn rows(paths: &[String], open: &HashSet<String>) -> Vec<Row> {
    let mut rows = Vec::new();
    level(paths, 0..paths.len(), ("", 0), open, &mut rows);
    rows
}
fn level(
    paths: &[String],
    part: std::ops::Range<usize>,
    (over, depth): (&str, usize),
    open: &HashSet<String>,
    rows: &mut Vec<Row>,
) {
    // Where each one stands, and where the things in it end.
    let mut here = Vec::new();
    let mut at = part.start;
    while at < part.end {
        let path = &paths[at];
        let end = match folder(path) {
            true => {
                let rest = &paths[at..part.end];
                at + rest.partition_point(|p| p.starts_with(path.as_str()))
            }
            false => at + 1,
        };
        here.push((at, end));
        at = end
    }
    here.sort_by_cached_key(|&(at, _)| {
        let own = &paths[at][over.len()..];
        (Reverse(folder(own)), own.to_lowercase())
    });
    for (at, end) in here {
        rows.push(Row { at, depth });
        if folder(&paths[at]) && open.contains(&paths[at]) {
            level(paths, at + 1..end, (&paths[at], depth + 1), open, rows)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(paths: &[&str], open: &[&str]) -> Vec<String> {
        let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
        let open = open.iter().map(|p| (*p).to_owned()).collect();
        let row = |row: &Row| format!("{}{}", "  ".repeat(row.depth), name(&paths[row.at]));
        rows(&paths, &open).iter().map(row).collect()
    }
    const ALL: &[&str] = &[
        ".gitignore",
        "Cargo.toml",
        "src-eski/",
        "src-eski/a.rs",
        "src/",
        "src/Z.rs",
        "src/a.rs",
        "src/iç/",
        "src/iç/b.rs",
        "zar/",
        "zar/c.rs",
    ];

    #[test]
    fn folders_come_first_and_are_closed_until_opened() {
        let closed = ["src", "src-eski", "zar", ".gitignore", "Cargo.toml"];
        let mut all = shown(ALL, &[]);
        all.sort_unstable();
        let mut sorted = closed.to_vec();
        sorted.sort_unstable();
        assert_eq!(all, sorted);
        assert_eq!(shown(ALL, &[])[3..], [".gitignore", "Cargo.toml"]);
    }
    #[test]
    fn an_open_folder_shows_only_its_own_level() {
        let open = shown(ALL, &["src/"]);
        let from = open.iter().position(|r| r == "src").unwrap();
        assert_eq!(open[from + 1..from + 4], ["  iç", "  a.rs", "  Z.rs"]);
        let deep = shown(ALL, &["src/", "src/iç/"]);
        assert!(deep.contains(&"    b.rs".to_owned()));
        // What is open in a closed folder stays out of sight.
        assert_eq!(shown(ALL, &["src/iç/"]).len(), 5);
        assert!(shown(&[], &["src/"]).is_empty());
    }
    #[test]
    fn the_folders_around_a_file_are_named_as_the_paths_are() {
        assert_eq!(
            around("src/iç/b.rs").collect::<Vec<_>>(),
            ["src/", "src/iç/"]
        );
        assert_eq!(around("src/iç/").collect::<Vec<_>>(), ["src/"]);
        assert_eq!(around("a.rs").count(), 0);
        assert_eq!((name("src/iç/"), name("a.rs")), ("iç", "a.rs"));
    }
}
