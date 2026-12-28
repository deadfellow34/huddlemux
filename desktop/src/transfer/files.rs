//! The files that were changed in a chat. The next assistant hears their names.
use crate::app::{Doc, Tab};
use std::collections::HashSet;

/// So many names are kept, the latest ones.
const MOST: usize = 200;

/// The files a message left different, as its events name them.
pub(super) fn of(d: &Doc) -> impl Iterator<Item = &str> {
    let attempt = d.attempt.iter();
    attempt.flat_map(|a| {
        let steps = a.steps.iter().flat_map(|s| &s.files);
        let touched = a.touched.iter().flat_map(|t| &t.files);
        let touched = touched.map(|f| f.path.as_str());
        steps.map(|f| f.path.as_str()).chain(touched)
    })
}
/// A name as it stands in the project. Some events give the whole path.
fn inside<'a>(path: &'a str, folder: &str) -> &'a str {
    let slashes = ['/', '\\'];
    let folder = folder.trim_end_matches(slashes);
    let rest = path.strip_prefix(folder).filter(|_| !folder.is_empty());
    let rest = rest.filter(|rest| rest.starts_with(slashes));
    rest.map_or(path, |rest| rest.trim_start_matches(slashes))
}

impl Tab {
    /// What was changed in the first `most` messages, the latest last. The events of the
    /// messages before a change of the assistant are gone, so that change has kept the names.
    pub(super) fn changed_files(&self, most: usize) -> Vec<String> {
        let folder = self.chat.cwd.to_string_lossy();
        let before = self.continuation.iter().filter(|c| c.through <= most);
        let before = before.flat_map(|c| c.files.iter().map(String::as_str));
        let all: Vec<_> = before
            .chain(self.docs.iter().take(most).flat_map(of))
            .map(|path| inside(path, &folder))
            .collect();
        let mut seen = HashSet::new();
        let last = all.into_iter().rev().filter(|name| seen.insert(*name));
        let mut last: Vec<_> = last.take(MOST).map(String::from).collect();
        last.reverse();
        last
    }
}

#[cfg(test)]
mod tests {
    use super::inside;

    #[test]
    fn a_file_is_named_from_the_folder_of_the_project() {
        for (path, folder, name) in [
            ("/srv/app/src/a.rs", "/srv/app", "src/a.rs"),
            ("/srv/app/src/a.rs", "/srv/app/", "src/a.rs"),
            ("/srv/application/a.rs", "/srv/app", "/srv/application/a.rs"),
            (r"C:\app\src\a.rs", r"C:\app", r"src\a.rs"),
            ("src/a.rs", "/srv/app", "src/a.rs"),
            ("/etc/hosts", "/", "/etc/hosts"),
        ] {
            assert_eq!(inside(path, folder), name)
        }
    }
}
