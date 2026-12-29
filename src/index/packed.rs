//! Chats of the archive stand in the lists like the others, without their packs being opened.
use super::{Index, Stamp};
use crate::{
    model::{Log, Provider},
    storage::Vault,
};
use std::{collections::HashSet, path::PathBuf, time::SystemTime};

impl Index {
    /// Reads the cards of what is new in the archive. A chat that still is in its place, or
    /// is there again, stands in the list only once.
    pub(super) fn scan_packed(&mut self) {
        let live = self.data.values().map(|(_, log)| log);
        let live =
            live.filter(|l| l.parent.is_none() && l.connection.provider() == Provider::Claude);
        let live: HashSet<&str> = live.map(|log| log.id.as_str()).collect();
        let mut old = std::mem::take(&mut self.packed);
        for (account, home) in self.homes(Provider::Claude) {
            let vault = Vault::of(&self.own, &home);
            for (id, meta) in vault.list() {
                if live.contains(id.as_str()) {
                    continue;
                }
                let stamp = Stamp {
                    modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    len: meta.len(),
                };
                // Two accounts can have packed a chat that went from one to the other.
                let other = self.packed.get(&id);
                if other.is_some_and(|(other, _)| other.modified >= stamp.modified) {
                    continue;
                }
                let same = |(at, logs): &(Stamp, Vec<Log>)| {
                    *at == stamp && logs.first().is_none_or(|log| log.account == account)
                };
                let known = old.remove(&id).filter(same);
                // Without its pack there is nothing to show.
                let known = known.filter(|_| vault.has(&id));
                let read = || {
                    let mut logs = vault.card(&id)?.logs(&vault, self.preview_only);
                    logs.iter_mut().for_each(|log| log.account = account);
                    Some((stamp, logs))
                };
                if let Some(logs) = known.or_else(read) {
                    self.packed.insert(id, logs);
                }
            }
        }
    }
    pub(super) fn packed_logs(&self) -> impl Iterator<Item = &Log> {
        self.packed.values().flat_map(|(_, logs)| logs)
    }
    /// The log of a chat of the archive, opened for reading.
    pub(super) fn packed_transcript(&self, id: &str, cwd: &std::path::Path) -> Option<PathBuf> {
        let homes = self.homes(Provider::Claude).into_iter();
        let mut vaults = homes.map(|(_, home)| Vault::of(&self.own, &home));
        let (vault, card) = vaults.find_map(|vault| vault.card(id).map(|card| (vault, card)))?;
        let same = |a: &std::path::Path| a.canonicalize().ok().zip(cwd.canonicalize().ok());
        let own = std::path::Path::new(&card.cwd);
        let here = own == cwd || same(own).is_some_and(|(a, b)| a == b);
        here.then(|| vault.open(id).ok()).flatten()
    }
}
