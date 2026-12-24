//! Which project a copy belongs to. The chats of a copy stand among those of the project,
//! also when the copy itself is gone.
use super::Act;
use crate::{
    app::{App, Msg, Tab, blocking},
    sidebar::order::folder_name,
};
use huddlemux_core::git::copy;
use iced::Task;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// Copies that the settings keep. The ones that were learned first go first.
pub(crate) const KEPT: usize = 100;

/// What was found out about the folder of a chat.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub dir: PathBuf,
    /// The folder of the project, if it is a copy.
    pub home: Option<PathBuf>,
    /// Nothing is there any more.
    pub gone: bool,
    /// The folder is there, with nothing in it.
    pub empty: bool,
}
/// Looks at every folder. Only small files of Git are read, and nothing is run.
fn look(dirs: Vec<PathBuf>) -> Vec<Seen> {
    let mut seen: Vec<_> = dirs
        .into_iter()
        .map(|dir| Seen {
            home: copy::home(&dir),
            gone: dir.symlink_metadata().is_err(),
            empty: std::fs::read_dir(&dir).is_ok_and(|mut files| files.next().is_none()),
            dir,
        })
        .collect();
    // Git knows a project by its real path, and its chats may have another one.
    let lost = |s: &&Seen| {
        s.home
            .as_ref()
            .is_some_and(|h| !seen.iter().any(|t| t.dir == *h))
    };
    if seen.iter().any(|s| lost(&s)) {
        let real = |s: &Seen| Some((s.dir.canonicalize().ok()?, s.dir.clone()));
        let real: HashMap<_, _> = seen.iter().filter_map(real).collect();
        for s in &mut seen {
            let same = s
                .home
                .as_ref()
                .and_then(|h| real.get(&h.canonicalize().ok()?));
            if let Some(dir) = same.filter(|dir| **dir != s.dir) {
                s.home = Some(dir.clone())
            }
        }
    }
    seen
}

impl App {
    /// The folder that stands for the project of a chat in `dir`.
    pub(crate) fn home_of<'a>(&'a self, dir: &'a Path) -> &'a Path {
        self.apart.homes.get(dir).map_or(dir, PathBuf::as_path)
    }
    pub(crate) fn is_copy(&self, dir: &Path) -> bool {
        self.apart.homes.contains_key(dir)
    }
    /// What a copy is called beside its project: its folder has the name of the project
    /// in front.
    pub(crate) fn copy_name(&self, dir: &Path) -> String {
        // A chat can work further in, in the same place of both.
        let (mut own, mut home) = (dir, self.home_of(dir));
        while let (Some(a), Some(b)) = (own.file_name(), home.file_name())
            && a == b
            && let (Some(up), Some(above)) = (own.parent(), home.parent())
        {
            (own, home) = (up, above)
        }
        let (own, home) = (folder_name(own), folder_name(home));
        let short = own.strip_prefix(&home).and_then(|s| s.strip_prefix('-'));
        short.map_or_else(|| own.clone(), str::to_owned)
    }
    /// The settings were read.
    pub(crate) fn homes_kept(&mut self) {
        self.apart.homes = self.prefs.copies.iter().cloned().collect()
    }
    /// Takes note of copies and their projects. The settings keep them with the next save.
    pub(super) fn learn(&mut self, pairs: Vec<(PathBuf, PathBuf)>) {
        for (copy, home) in pairs {
            // A copy of a copy belongs to the same project.
            let home = self.home_of(&home).to_owned();
            if copy == home || self.apart.homes.get(&copy) == Some(&home) {
                continue;
            }
            self.prefs.copies.retain(|(known, _)| *known != copy);
            self.prefs.copies.push((copy.clone(), home.clone()));
            self.apart.homes.insert(copy, home);
        }
        let more = self.prefs.copies.len().saturating_sub(KEPT);
        self.prefs.copies.drain(..more);
    }
    /// The chats were read: which of their folders are copies?
    pub(crate) fn look_for_homes(&self) -> Task<Msg> {
        let rows = self.library.rows.iter().map(|r| &r.chat.cwd);
        let open = self.tabs.iter().filter(|t| t.ssh.is_none());
        let dirs = rows.chain(open.map(|t| &t.chat.cwd));
        let mut dirs: Vec<_> = dirs.filter(|dir| dir.is_absolute()).cloned().collect();
        dirs.sort();
        dirs.dedup();
        if dirs.is_empty() {
            return Task::none();
        }
        blocking(move || look(dirs), |seen| Act::Homes(seen).into())
    }
    /// Ortak has sent nothing from a chat in a copy. Is the copy still there?
    pub(crate) fn copy_after(&self, id: u64) -> Task<Msg> {
        let refused = |t: &&Tab| {
            let last = t.docs.last().and_then(|d| d.attempt.as_ref());
            t.id == id && t.ssh.is_none() && last.is_some_and(|a| a.refusal.is_some())
        };
        let Some(t) = self.tabs.iter().find(refused) else {
            return Task::none();
        };
        let dir = t.chat.cwd.clone();
        if !self.is_copy(&dir) {
            return Task::none();
        }
        let dirs = vec![self.home_of(&dir).to_owned(), dir];
        blocking(move || look(dirs), |seen| Act::Homes(seen).into())
    }
    pub(super) fn homes_seen(&mut self, mut seen: Vec<Seen>) -> Task<Msg> {
        // What is left of a copy whose folder a program held while it was removed.
        for s in seen.iter_mut() {
            match s.home {
                Some(_) => self.apart.cleared.retain(|top| !s.dir.starts_with(top)),
                None => {
                    let ours = |top: &PathBuf| s.dir.starts_with(top);
                    s.gone |= s.empty && self.apart.homes.contains_key(&s.dir)
                        || self.apart.cleared.iter().any(ours)
                }
            }
        }
        let before = self.prefs.copies.clone();
        // Something else stands there now.
        for s in seen.iter().filter(|s| s.home.is_none() && !s.gone) {
            if self.apart.homes.remove(&s.dir).is_some() {
                self.prefs.copies.retain(|(copy, _)| *copy != s.dir)
            }
        }
        for s in &seen {
            match s.gone {
                true => self.apart.gone.insert(s.dir.clone()),
                false => self.apart.gone.remove(&s.dir),
            };
        }
        let pairs = seen.into_iter().filter_map(|s| Some((s.dir, s.home?)));
        self.learn(pairs.collect());
        if self.prefs.copies == before {
            return Task::none();
        }
        // The settings of an older run may know a copy as a project of its own.
        if let Some(only) = self.prefs.scope.take() {
            self.prefs.scope = Some(self.home_of(&only).to_owned())
        }
        self.prefs.dir = self.home_of(&self.prefs.dir).to_owned();
        self.filter();
        self.save()
    }
}
