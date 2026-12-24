//! What a review found, under the lines that it is about: notes that an assistant
//! wrote. They wait there until somebody takes one into the message or passes it.
use super::{Act, REMARKS, Remark};
use crate::{
    app::{App, Msg, Page, blocking},
    open::split_line,
    toast::Toast,
};
use iced::Task;
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Component, Path},
};

/// Most findings of a review, and bytes that are read of a file for one.
const MOST: usize = 60;
const BYTES: u64 = 2 * 1024 * 1024;
/// Stands before the words of a finding that somebody took.
const HEAD: &str = "İnceleme bulgusu:";

/// The findings of the last review of a folder that name a line.
pub struct Finds {
    /// The number of its job. An older one does not come back.
    job: usize,
    pub(crate) all: Vec<Remark>,
}
/// What a review says about a line of a file. `key` is its place in the answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    key: u64,
    path: String,
    line: u32,
    text: String,
}
/// Takes apart "`src/a.rs:41` · text". The path comes from an assistant, so one that
/// leads out of the folder is no path.
fn named(key: u64, words: &str) -> Option<Named> {
    let (name, text) = words.strip_prefix('`')?.split_once('`')?;
    let (path, line) = split_line(name);
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches("./");
    let inside = |part| matches!(part, Component::Normal(_));
    let sound = !path.is_empty() && Path::new(path).components().all(inside);
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || "·:,;–—-".contains(c));
    let line = line.filter(|line| *line > 0 && sound && !text.trim().is_empty())?;
    Some(Named {
        key,
        path: path.into(),
        line,
        text: text.trim().into(),
    })
}
/// The lines of a file of the folder. A link could lead anywhere.
fn lines(root: &Path, path: &str) -> Option<Vec<String>> {
    let root = root.canonicalize().ok()?;
    let file = root.join(path).canonicalize().ok()?;
    if !file.starts_with(&root) {
        return None;
    }
    // Opening a pipe would wait for ever.
    let sound = file.metadata().ok()?;
    if !sound.is_file() || sound.len() > BYTES {
        return None;
    }
    let mut text = String::new();
    let file = File::open(file).ok()?;
    file.take(BYTES).read_to_string(&mut text).ok()?;
    Some(text.lines().map(str::to_owned).collect())
}
/// A file that a review names, as the folder calls it, and its lines. The review reads
/// a diff, and that names files from the top of the repository. The folder can have
/// another one with the same name.
fn file(dir: &Path, path: &str) -> Option<(String, Vec<String>)> {
    let top = dir.ancestors().find(|top| top.join(".git").exists());
    let from_top = top.and_then(|top| {
        let below = dir.strip_prefix(top).ok()?;
        let own = match Path::new(path).strip_prefix(below) {
            Ok(own) => own.display().to_string().replace('\\', "/"),
            Err(_) => "../".repeat(below.components().count()) + path,
        };
        Some((own, lines(top, path)?))
    });
    from_top.or_else(|| Some((path.to_owned(), lines(dir, path)?)))
}
/// Remembers how the lines read now: files go on changing.
fn read(dir: &Path, all: Vec<Named>) -> Vec<Remark> {
    let mut files: HashMap<String, Option<(String, Vec<String>)>> = HashMap::new();
    let mut remarks = Vec::new();
    for named in all {
        let file = files
            .entry(named.path.clone())
            .or_insert_with(|| file(dir, &named.path));
        let Some((path, lines)) = file else { continue };
        if let Some(code) = lines.get(named.line as usize - 1) {
            let remark = Remark::said(path, named.line, code, named.text);
            remarks.push(Remark {
                key: named.key,
                ..remark
            })
        }
    }
    remarks
}

impl App {
    fn known_finds(&self) -> Option<&Finds> {
        self.finds.get(&self.git_folder()?)
    }
    /// The findings about the files of the chat in view.
    pub(crate) fn finds(&self) -> &[Remark] {
        self.known_finds().map_or(&[], |finds| &finds.all)
    }
    /// Whether the diff shows this part of the answer of a job. An older review, or
    /// one of another folder, has parts with the same numbers.
    pub(crate) fn shows_find(&self, job: usize, key: u64) -> bool {
        let finds = self.known_finds().filter(|finds| finds.job == job);
        finds.is_some_and(|finds| finds.all.iter().any(|find| find.key == key))
    }
    /// A review of this folder has ended and is read, finding by finding.
    pub(crate) fn review_came(&mut self, dir: &Path, job: usize, answer: &[&str]) {
        if self.finds.get(dir).is_some_and(|finds| finds.job >= job) {
            return;
        }
        let known = answer.iter().zip(1..).take(MOST);
        let all: Vec<_> = known.filter_map(|(words, key)| named(key, words)).collect();
        let finds = Finds {
            job,
            all: Vec::new(),
        };
        self.finds.insert(dir.to_owned(), finds);
        self.found = (!all.is_empty()).then(|| (dir.to_owned(), all));
    }
    /// Looks at the lines that a new review is about, beside the window.
    pub(crate) fn read_finds(&mut self) -> Task<Msg> {
        let Some((dir, all)) = self.found.take() else {
            return Task::none();
        };
        let Some(job) = self.finds.get(&dir).map(|finds| finds.job) else {
            return Task::none();
        };
        let at = dir.clone();
        blocking(
            move || read(&dir, all),
            move |all| Act::Finds(at.clone(), job, all).into(),
        )
    }
    pub(super) fn finds_came(&mut self, dir: &Path, job: usize, all: Vec<Remark>) {
        if let Some(finds) = self.finds.get_mut(dir).filter(|finds| finds.job == job) {
            finds.all = all
        }
    }
    /// Takes a finding into the message as a note on its line, or passes it.
    pub(super) fn find_done(&mut self, key: u64, takes: bool) -> Task<Msg> {
        let t = self.current();
        if takes && t.along.remarks.len() >= REMARKS {
            return self.toast(Toast::error("Bir mesaja en fazla 50 satır notu sığar."));
        }
        let (dir, outer) = (self.git_folder().unwrap_or_default(), self.outer());
        let Some(finds) = self.finds.get_mut(&dir) else {
            return Task::none();
        };
        let Some(at) = finds.all.iter().position(|find| find.key == key) else {
            return Task::none();
        };
        let find = finds.all.remove(at);
        if takes {
            let text = format!("{HEAD} {}", find.text);
            let path = outer + &find.path;
            self.tab().along.add(Remark { text, path, ..find });
        }
        Task::none()
    }
    pub(super) fn finds_over(&mut self) {
        let dir = self.git_folder().unwrap_or_default();
        if let Some(finds) = self.finds.get_mut(&dir) {
            finds.all.clear()
        }
    }
    /// Shows a finding in the diff, or the first one.
    pub(super) fn show_find(&mut self, key: Option<u64>) -> Task<Msg> {
        let mut finds = self.finds().iter();
        let find = finds.find(|find| key.is_none_or(|key| find.key == key));
        let Some((path, line)) = find.map(|find| (find.path.clone(), find.line())) else {
            return self.toast(Toast::new("Bu bulgunun satırı artık bilinmiyor."));
        };
        let page = match self.page {
            Page::Git => Task::none(),
            _ => self.update(Msg::Page(Page::Git)),
        };
        Task::batch([page, self.lead_to_find(&path, line)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{diff, git::tests::Project};

    #[test]
    fn a_finding_names_its_file_and_its_line() {
        let read = |words: &str| {
            let named = named(1, words)?;
            Some((named.path, named.line, named.text))
        };
        let is = |path: &str, line, text: &str| Some((path.into(), line, text.into()));
        assert_eq!(
            read("`src/a.rs:41` · Yanlış.\nNeden"),
            is("src/a.rs", 41, "Yanlış.\nNeden")
        );
        assert_eq!(read("`./a.rs:3-9`: dene"), is("a.rs", 3, "dene"));
        assert_eq!(read("`src\\a.rs:4` dene"), is("src/a.rs", 4, "dene"));
        for other in [
            "`src/a.rs` · satırsız",
            "Bulgu yok.",
            "`a.rs:0` sıfır",
            "`a.rs:3`",
            "`../a.rs:3` dışarı",
            "`/etc/passwd:3` dışarı",
        ] {
            assert_eq!(read(other), None, "{other}")
        }
    }
    #[test]
    fn a_finding_stands_at_its_line_as_long_as_that_reads_the_same() {
        let p = Project::new();
        let named = |path: &str, line: u32| Named {
            key: line.into(),
            path: path.into(),
            line,
            text: "bak".into(),
        };
        let all = vec![named("a.txt", 2), named("a.txt", 90), named("yok.txt", 1)];
        let found = read(&p.dir, all);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].key, found[0].line(), found[0].code()),
            (2, 2, "iki")
        );
        let place = |text: &str| found[0].place(&diff::File::created("a.txt", text).page());
        assert_eq!(place("bir\niki\nüç"), Some(1..2));
        assert_eq!(place("yeni\nbir\niki\nüç"), Some(2..3), "it has moved");
        assert_eq!(place("bir\nİKİ\nüç"), None);
    }
    #[test]
    fn a_chat_in_a_folder_finds_the_file_that_the_diff_names() {
        let p = Project::new();
        p.write("alt/a.txt", "başka\nbir\ndosya\n");
        p.write("alt/c.txt", "yalnız\n");
        let found = |path: &str| {
            let named = Named {
                key: 1,
                path: path.into(),
                line: 1,
                text: "bak".into(),
            };
            let found = read(&p.dir.join("alt"), vec![named]);
            (found[0].path.clone(), found[0].code().to_owned())
        };
        let is = |path: &str, code: &str| (path.to_owned(), code.to_owned());
        // The folder has one with this name as well.
        assert_eq!(found("a.txt"), is("../a.txt", "bir"));
        assert_eq!(found("alt/a.txt"), is("a.txt", "başka"));
        // Named from the folder after all.
        assert_eq!(found("c.txt"), is("c.txt", "yalnız"));
    }
    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_folder_is_not_read() {
        let p = Project::new();
        std::fs::write(p.base.join("gizli"), "anahtar\n").unwrap();
        std::os::unix::fs::symlink(p.base.join("gizli"), p.dir.join("c.txt")).unwrap();
        assert!(lines(&p.dir, "c.txt").is_none() && lines(&p.dir, "a.txt").is_some());
    }
}
