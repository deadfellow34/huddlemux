//! Files of a chat that has a window of its own. With one it goes there: the new window
//! takes it like one that a window before it left, so it is removed when its own file
//! says all of it, and until then the chat can still go back. Another one is the own file
//! of such a window. Any window that finds it alone takes over what was written there.
use super::{Found, Store, gone, halves, is_there, look, named, read, take, why};
use crate::{
    keep::file::{Entry, Kept, Words},
    shared::{hold, mark},
};
use huddlemux_core::system::{self, Lock};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const OVER: &str = "desktop-keep-chat-";
/// The own file of the window.
pub(super) const ONE: &str = "desktop-keep-one-";
/// Nobody waits for a file that is older. The window that wrote it still has the words.
const OLD: Duration = Duration::from_secs(3600);

/// What a file says, and the file.
type Left = (Kept, (PathBuf, Lock));

/// `key` is the name of the chat in the notes. No part of it gets into a path.
fn over_name(key: &str) -> String {
    format!("{OVER}{}", mark(key))
}
pub(crate) fn put(home: &Path, key: &str, kept: &Kept) -> Result<(), String> {
    system::private(&home.join("locks")).map_err(why)?;
    let name = over_name(key);
    // Another window may be reading one at this moment.
    let (file, _lock) = take(home, &name).ok_or("Sohbet şu an başka bir pencereye taşınıyor.")?;
    let text = kept.encode();
    // The file has bounds, and here nothing may stay behind.
    let words = |kept: &Kept| {
        kept.chats
            .iter()
            .map(|e| Words {
                along: e.words.along.settled(),
                ..e.words.clone()
            })
            .collect::<Vec<_>>()
    };
    let whole = Kept::decode(text.as_bytes()).is_ok_and(|(read, _)| words(&read) == words(kept));
    if !whole {
        return Err("Yazdıkların taşınamayacak kadar uzun.".into());
    }
    system::atomic(&file, text.as_bytes()).map_err(why)
}
/// The new window has written down what was in it.
pub(crate) fn arrived(home: &Path, key: &str) -> bool {
    !is_there(home, &over_name(key))
}
/// Takes it back. False: a window has it already.
pub(crate) fn take_back(home: &Path, key: &str) -> bool {
    let Some((file, _lock)) = take(home, &over_name(key)) else {
        return false;
    };
    // One that cannot be removed is still nobody's.
    let there = fs::symlink_metadata(&file).is_ok();
    let _ = gone(&file);
    there
}
/// Files whose windows never came.
pub(crate) fn sweep(home: &Path) {
    let old = |file: &Path| {
        let age = fs::metadata(file).and_then(|found| found.modified());
        age.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > OLD))
    };
    for file in named(home, OVER).into_iter().filter(|file| old(file)) {
        let name = file.file_stem().map(|name| name.to_string_lossy());
        if let Some((_, _lock)) = name.and_then(|name| take(home, &name)) {
            let _ = gone(&file);
        }
    }
}

impl Store {
    /// The file of a new window that is there for the chat `key` alone. What other
    /// windows left stays for the next usual one.
    pub fn over(home: &Path, key: &str, now: i64) -> Option<Found> {
        system::private(&home.join("locks")).ok()?;
        let (file, lock) = take(home, &over_name(key))?;
        if !matches!(read(&file), Some(Ok((_, true)))) {
            return None;
        }
        let kept = look(home, &file, now)?.0?;
        let ours = |chat: &Entry| chat.key().as_deref() == Some(key);
        if !matches!(&kept.chats[..], [chat] if chat.space.is_none() && ours(chat)) {
            return None;
        }
        let name = format!("{ONE}{}", mark(key));
        // A window that has just looked at it may still have it for a moment.
        let own_lock = hold(home, &name).ok()?;
        let own = home.join(format!("{name}.json"));
        for half in halves(home, &name) {
            let _ = gone(&half);
        }
        // The window that the chat had before may have left something.
        let (left, moved) = look(home, &own, now)?;
        Some(Found {
            store: Self {
                home: home.into(),
                file: own,
                _lock: own_lock,
                taken: vec![(file, lock)],
                ticket: 0,
                retry_clear: false,
            },
            kept: Some(left.into_iter().fold(kept, Kept::join)),
            aside: moved.into_iter().collect(),
            stale: true,
        })
    }
    /// What windows for one chat have left, beside the window with the file `own`. True: one
    /// of them still has its file.
    pub(super) fn left(home: &Path, own: &Path, now: i64) -> (Vec<Left>, bool) {
        let mut held = false;
        let files = named(home, ONE).into_iter().filter(|file| file != own);
        let left = files.filter_map(|file| {
            // One that is being written has another end.
            let name = file.file_name()?.to_str()?.strip_suffix(".json")?;
            let taken = take(home, name);
            held |= taken.is_none();
            let (file, lock) = taken?;
            // What cannot be read stays for the window of that chat, which tells it.
            let (mut kept, _) = read(&file)?.ok().filter(|(_, whole)| *whole)?;
            kept.chats.iter_mut().for_each(|e| e.at = e.at.min(now));
            Some((kept, (file, lock)))
        });
        (left.collect(), held)
    }
    /// The same for a window that is open. The files go when its own has the words. A chat
    /// that was never sent comes back with those when a window begins.
    pub fn collect(&mut self, now: i64) -> (Vec<Entry>, bool) {
        let mut words = Vec::new();
        let (left, held) = Self::left(&self.home, &self.file, now);
        for (mut kept, (file, lock)) in left {
            kept.chats.retain(|e| !e.words.is_empty());
            if !kept.chats.is_empty() {
                words.extend(kept.chats);
                self.taken.push((file, lock))
            } else {
                let _ = gone(&file);
            }
        }
        (words, held)
    }
    /// What was taken over is only in the window from now on: its user wants nothing kept.
    pub fn forget_taken(&mut self) {
        self.taken.retain(|(file, _)| gone(file).is_err())
    }
}
