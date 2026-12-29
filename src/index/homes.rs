//! The chats of all accounts of this computer stand in one list. One that went on in another
//! account lies in two folders, and counts only once: where it was used last.
use super::{FileInfo, Index, discover};
use crate::{
    accounts::{Account, Shelf, WITH},
    model::Provider,
};
use std::{
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
};

impl Index {
    /// The accounts beside the folders of this index.
    fn shelf(&self) -> Shelf {
        Shelf {
            own: self.own.clone(),
            claude: Some(self.claude.clone()),
            codex: Some(self.codex.clone()),
        }
    }
    /// The folders of an assistant, the ordinary one first.
    pub fn homes(&self, p: Provider) -> Vec<(Account, PathBuf)> {
        let mut all = vec![(Account::default(), self.home(p).to_owned())];
        // An index of a test that has no place of its own must not look around.
        if !self.own.as_os_str().is_empty() {
            all.extend(self.shelf().homes(p))
        }
        all
    }
    pub(super) fn logs_with_children<const CHILDREN: bool>(&self) -> (Vec<FileInfo>, usize) {
        let (mut files, mut errors) = (Vec::new(), 0);
        for p in WITH {
            for (account, home) in self.homes(p) {
                let from = files.len();
                let base = home.join(below(p));
                discover::<CHILDREN>(&base, &base, p, 0, &mut files, &mut errors);
                files[from..].iter_mut().for_each(|f| f.account = account);
            }
        }
        (files, errors)
    }
    /// Says of each chat that lies in two folders which of the logs is the older one.
    pub(super) fn settle(&mut self) {
        let mut newest = HashMap::<(Provider, String), (_, PathBuf)>::new();
        let mut twice = false;
        for (path, (stamp, log)) in &self.data {
            if log.parent.is_some() {
                continue;
            }
            let rank = (stamp.modified, stamp.len, log.account);
            let key = (log.connection.provider(), log.id.clone());
            let known = newest.get(&key).map(|(rank, _)| *rank);
            twice |= known.is_some();
            if known.is_none_or(|known| rank > known) {
                newest.insert(key, (rank, path.clone()));
            }
        }
        for (path, (_, log)) in &mut self.data {
            log.older = twice && log.parent.is_none() && {
                let key = (log.connection.provider(), log.id.clone());
                newest.get(&key).is_some_and(|(_, newest)| newest != path)
            }
        }
    }
    /// The log of a chat in the account in which it was used last.
    pub(super) fn newest(
        &self,
        p: Provider,
        find: impl Fn(&Path) -> Option<PathBuf>,
    ) -> Option<PathBuf> {
        let homes = self.homes(p).into_iter();
        let mut hits: Vec<_> = homes
            .filter_map(|(_, home)| find(&home.join(below(p))))
            .collect();
        if hits.len() > 1 {
            hits.sort_by_key(|path| {
                let meta = path.metadata().ok();
                Reverse(meta.map(|m| (m.modified().ok(), m.len())))
            })
        }
        hits.into_iter().next()
    }
}
/// Where the assistant has its logs in its folder.
pub(super) fn below(p: Provider) -> &'static str {
    match p {
        Provider::Codex => "sessions",
        _ => "projects",
    }
}
