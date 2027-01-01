//! Clears up old chats as the user has set it. Three things keep a chat from being lost: it
//! goes only when it is old, closed and not pinned; with the archive on it goes only after
//! its pack was read again; and each file is looked at once more before it is removed.
use super::{
    DAY, Places, Policy,
    mend::busy,
    place::{Held, Look, Spot, look},
    safe::{Safe, remember},
    settings,
};
use crate::{connection::Connection, json::Value, system, time};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    time::{Duration, SystemTime},
};

/// After so many failures in a row the disk may be full. Another day is soon enough.
const FAILURES: usize = 3;
const CHANGED: &str =
    "Sohbetler veya yedekleri değişti. Gün sınırı korunuyor, arşivleme yeniden denenecek.";
/// How long before Claude Code deletes a chat it is packed: a third of its days, but never so
/// short that the chat could become too old between two sweeps, which are a day apart.
const EARLY: (Duration, Duration) = (
    Duration::from_secs(30 * 3600),
    Duration::from_secs(14 * DAY),
);

pub(super) const BLIND: &str =
    "Hangi sohbetlerin açık veya sabitlenmiş olduğu okunamadı, bu yüzden hiçbiri silinmedi.";

/// What was cleared up in one go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub at: i64,
    /// Chats that came into the archive, and those that left Claude Code's folder.
    pub packed: usize,
    pub deleted: usize,
    /// The bytes of those that left it.
    pub freed: u64,
    pub failed: usize,
    /// It still holds more than it may: the rest is new, open, running or pinned.
    pub over: bool,
}
impl Done {
    pub fn encode(&self) -> String {
        format!(
            r#"{{"at":{},"packed":{},"deleted":{},"freed":{},"failed":{},"over":{}}}"#,
            self.at, self.packed, self.deleted, self.freed, self.failed, self.over
        )
    }
    pub fn parse(v: &Value<'_>) -> Option<Self> {
        Some(Self {
            at: v["at"].number()?,
            packed: v["packed"].number()?,
            deleted: v["deleted"].number()?,
            freed: v["freed"].number()?,
            failed: v["failed"].number()?,
            over: v["over"].yes(),
        })
    }
}

/// The chats that have to go until the folder holds no more than this, the oldest first.
pub(super) fn due<'a>(look: &'a Look, limit: u64, safe: &Safe<'_>) -> Vec<&'a Held> {
    let mut left = look.bytes;
    let old = look
        .chats
        .iter()
        .filter(|chat| !safe.holds(&chat.id, chat.last));
    let over = old.take_while(|chat| {
        let over = left > limit;
        left = left.saturating_sub(chat.bytes);
        over
    });
    over.collect()
}
/// When a chat has to be written to last, to be packed before these days are over. One of the
/// last hour is still in use.
fn early(days: u32) -> SystemTime {
    let days = Duration::from_secs(u64::from(days) * DAY);
    let least = Duration::from_secs(3600);
    let rests = days.saturating_sub((days / 3).clamp(EARLY.0, EARLY.1));
    SystemTime::now() - rests.max(least)
}

struct Sweep<'a> {
    places: &'a Places,
    done: Done,
    failures: usize,
    /// Chats that did not work, each once.
    odd: HashSet<String>,
    /// Only packs verified during this sweep can cover a shorter retention period.
    verified: HashMap<String, (u64, SystemTime)>,
}
impl Sweep<'_> {
    fn spot(&self, chat: &Held) -> io::Result<Spot> {
        let spot = Spot::new(&self.places.projects(), &chat.project, &chat.id);
        spot.ok_or_else(|| io::Error::other("Sohbetin klasörü bir bağlantı."))
    }
    /// Packs a chat. True when it is in the archive as it is now.
    fn pack(&mut self, chat: &Held, verify: bool) -> bool {
        let vault = self.places.vault();
        let before = vault.card(&chat.id).map(|card| card.stamp);
        let done = self.held(chat).and_then(|_lock| {
            let (card, _) = vault.pack(&self.spot(chat)?, &chat.project, &chat.id, verify)?;
            if verify {
                let at = fs::metadata(vault.pack_file(&chat.id))?.modified()?;
                self.verified.insert(chat.id.clone(), (card.stamp, at));
            }
            Ok(card)
        });
        match done {
            Ok(card) => {
                self.failures = 0;
                self.done.packed += usize::from(before != Some(card.stamp));
                true
            }
            Err(e) => self.failed(chat, &e),
        }
    }
    fn failed(&mut self, chat: &Held, e: &io::Error) -> bool {
        // A chat that is in use says nothing about the next one. A full disk does.
        let own = [io::ErrorKind::ResourceBusy, io::ErrorKind::AlreadyExists];
        self.failures += usize::from(!own.contains(&e.kind()));
        self.done.failed += usize::from(self.odd.insert(chat.id.clone()));
        false
    }
    fn held(&self, chat: &Held) -> io::Result<system::Lock> {
        let lock = system::session_lock_in(&self.places.own, Connection::Claude, &chat.id);
        lock.map_err(|why| busy(&why))
    }
    /// Takes a chat out of the folder. Between the look at it and now it may have been
    /// opened, so everything is asked again.
    fn delete(&mut self, chat: &Held, keep: &HashSet<String>, policy: &Policy) -> bool {
        let archive = policy.archive;
        let done = (|| {
            let _lock = self.held(chat)?;
            let vault = self.places.vault();
            let spot = self.spot(chat)?;
            let before = vault.card(&chat.id).map(|card| card.stamp);
            let (files, packed) = match archive {
                true => {
                    let (card, files) = vault.pack(&spot, &chat.project, &chat.id, true)?;
                    (files, before != Some(card.stamp))
                }
                false => (spot.files()?, false),
            };
            let _vault = vault.lock()?;
            if files.bytes() != chat.bytes || files.last() != chat.last {
                return Err(busy("Sohbet bu sırada değişti."));
            }
            if archive
                && !vault
                    .card(&chat.id)
                    .is_some_and(|card| vault.covers(&card, &chat.project, &spot, &files))
            {
                return Err(busy("Sohbet bu sırada değişti."));
            }
            // Packing takes its time, and somebody may have opened the chat meanwhile.
            let safe = Safe::new(self.places, keep);
            if safe.blind {
                return Err(io::Error::other(BLIND));
            }
            if safe.holds(&chat.id, files.last()) {
                return Err(busy("Sohbet bu sırada açıldı."));
            }
            // The vault can be busy long after the scan. A newer choice wins,
            // and no preference update can slip between the check and removal.
            let _policy = Policy::lock(self.places).map_err(io::Error::other)?;
            let now = Policy::read(self.places);
            if (now.limit, now.archive) != (policy.limit, archive) {
                return Ok(None);
            }
            // A different process may already have freed enough space.
            if !super::place::over_limit(&self.places.projects(), policy.limit)? {
                return Ok(None);
            }
            spot.delete(&files)?;
            Ok(Some((files.bytes(), packed)))
        })();
        match done {
            Ok(None) => false,
            Ok(Some((bytes, packed))) => {
                self.failures = 0;
                self.done.packed += usize::from(packed);
                self.done.deleted += 1;
                self.done.freed += bytes;
                true
            }
            Err(e) => self.failed(chat, &e),
        }
    }
    fn stuck(&self) -> bool {
        self.failures >= FAILURES
    }
}
/// Packs that are no longer needed: the chat goes on in its place, and has all of it.
fn outdated(places: &Places, look: &Look) {
    let vault = places.vault();
    let live = |id: &str| look.chats.iter().find(|chat| chat.id == id);
    for (id, _) in vault.list() {
        let (Some(chat), Some(card)) = (live(&id), vault.card(&id)) else {
            continue;
        };
        let Some(spot) = Spot::new(&places.projects(), &chat.project, &id) else {
            continue;
        };
        let goes_on = |len: u64| len > card.log && chat.project == card.project;
        if fs::metadata(spot.log()).is_ok_and(|log| goes_on(log.len()))
            && let Ok(_chat) = system::session_lock_in(&places.own, Connection::Claude, &id)
            && let Ok(_lock) = vault.lock()
            && vault.merge(&spot, &card).is_ok()
        {
            // The next time there is reason for it, it is packed anew.
            let _ = vault.forget(&id);
        }
    }
}

/// Clears up once. `step` hears after each chat how many of how many are through.
pub fn sweep(
    places: &Places,
    keep: &HashSet<String>,
    step: &mut dyn FnMut(usize, usize),
) -> Result<Done, String> {
    let locks = places.own.join("locks");
    system::private(&locks).map_err(|e| super::told(&e))?;
    // Another window or the terminal may do the same: one after the other.
    let _one = system::lock(&locks.join("storage-sweep.lock"), true)?;
    let policy = Policy::read(places);
    let mut run = Sweep {
        places,
        done: Done::default(),
        failures: 0,
        odd: HashSet::new(),
        verified: HashMap::new(),
    };
    let look = look(&places.projects());
    look.complete()?;
    outdated(places, &look);
    if policy.archive {
        run.save(&look, policy.wish, step)
    }
    let written = run.wish(&policy);
    // Without the notes another window could take these chats for old ones.
    let noted = remember(&places.own, keep).map_err(|e| super::told(&e));
    let shrunk = match policy.limit > 0 && noted.is_ok() {
        true => run.shrink(&look, &policy, keep, step),
        false => Ok(()),
    };
    places.vault().tidy();
    let mut done = run.done;
    done.at = time::now();
    let last = done.clone();
    Policy::change(places, |new| {
        new.swept = done.at;
        new.last = Some(last);
    })?;
    written.and(noted).and(shrunk).map(|()| done)
}
impl Sweep<'_> {
    /// Packs what Claude Code will delete soon. The chats stay where they are.
    fn save(&mut self, look: &Look, wish: Option<u32>, step: &mut dyn FnMut(usize, usize)) {
        let now = self.places.period().ends();
        let new = wish.map(|days| if days == 0 { settings::USUAL } else { days });
        // The shorter one counts as long as both can.
        let Some(days) = now.into_iter().chain(new).min() else {
            return;
        };
        let since = early(days);
        let old: Vec<_> = look.chats.iter().filter(|chat| chat.log < since).collect();
        for (i, chat) in old.iter().enumerate() {
            if self.stuck() {
                return;
            }
            // Reusing a matching stamp is enough for routine pre-packing,
            // but a shorter retention period can make this the only copy.
            self.pack(chat, wish.is_some());
            step(i + 1, old.len())
        }
    }
    /// Recheck the live set after a possibly long pack operation. A newly
    /// imported chat or a replaced backup needs a fresh verification pass.
    fn covered(&self, days: u32) -> Result<(), String> {
        let cutoff = super::policy::cutoff(days, 0);
        let vault = self.places.vault();
        let live = look(&self.places.projects());
        live.complete()?;
        for chat in live.chats.iter().filter(|c| c.log < cutoff) {
            let &(stamp, at) = self.verified.get(&chat.id).ok_or(CHANGED)?;
            let card = vault.card(&chat.id).ok_or(CHANGED)?;
            let meta = fs::symlink_metadata(vault.pack_file(&chat.id)).map_err(|_| CHANGED)?;
            if card.stamp != stamp || meta.modified().ok() != Some(at) {
                return Err(CHANGED.into());
            }
            let spot = self.spot(chat).map_err(|_| CHANGED)?;
            let files = spot.files().map_err(|_| CHANGED)?;
            if !vault.covers(&card, &chat.project, &spot, &files) {
                return Err(CHANGED.into());
            }
        }
        Ok(())
    }
    /// Tells Claude Code the days that had to wait. Not while a chat could be lost by it.
    fn wish(&self, policy: &Policy) -> Result<(), String> {
        let Some(days) = policy.wish else {
            return Ok(());
        };
        // Keep the same vault-before-policy order used for quota cleanup.
        let _vault = policy
            .archive
            .then(|| self.places.vault().lock())
            .transpose()
            .map_err(|e| super::told(&e))?;
        // A later choice can arrive while an archive is being made. Recheck under
        // the same lock used to set the days, before changing either file.
        Policy::edit(self.places, |new| {
            if new.wish != policy.wish || new.archive != policy.archive {
                return Ok(());
            }
            if self.done.failed > 0 {
                return Err(format!(
                    "{} sohbet sıkıştırılamadı. Hiçbiri kaybolmasın diye gün sınırı değiştirilmedi.",
                    self.done.failed
                ));
            }
            let days = Some(days).filter(|days| *days > 0);
            if new.archive {
                self.covered(days.unwrap_or(settings::USUAL))?;
            }
            settings::write(&self.places.claude, &self.places.managed, days)?;
            new.wish = None;
            Ok(())
        })?;
        Ok(())
    }
    fn shrink(
        &mut self,
        look: &Look,
        policy: &Policy,
        keep: &HashSet<String>,
        step: &mut dyn FnMut(usize, usize),
    ) -> Result<(), String> {
        let safe = Safe::new(self.places, keep);
        if safe.blind {
            return Err(BLIND.into());
        }
        let all = due(look, policy.limit, &safe);
        let (mut left, mut through) = (look.bytes, 0);
        // One that cannot go makes room for the next one in the row.
        for chat in look.chats.iter().filter(|c| !safe.holds(&c.id, c.last)) {
            // Turned off or changed while this runs.
            let now = Policy::read(self.places);
            let same = (now.limit, now.archive) == (policy.limit, policy.archive);
            if left <= policy.limit || !same || self.stuck() {
                break;
            }
            if self.delete(chat, keep, policy) {
                left = left.saturating_sub(chat.bytes)
            } else {
                // A different window or Claude may already have removed this
                // chat. Do not compensate by deleting another one from a stale total.
                let now = super::place::look(&self.places.projects());
                now.complete()?;
                left = left.min(now.bytes);
            }
            through += 1;
            step(through, all.len().max(through))
        }
        self.done.over = left > policy.limit;
        Ok(())
    }
}
