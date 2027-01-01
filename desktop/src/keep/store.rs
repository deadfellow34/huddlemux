//! Where the file of `file.rs` lies. Every window that runs has a file of its
//! own, so that none writes over the drafts of another. A window that starts
//! takes over what the ones before it left. The window for another computer has
//! the same file every time, and nobody else takes it over.
use super::file::{Entry, Fault, Kept};
use crate::shared::{hold, mark};
use huddlemux_core::system::{self, Lock};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

pub(super) mod over;
const NAME: &str = "desktop-keep";
const ASIDE: &str = "desktop-keep-aside-";
/// Before the mark of another computer.
const FAR: &str = "desktop-keep-ssh-";
/// So many windows can save at the same time.
const WINDOWS: usize = 16;
/// So many unreadable files are left lying about.
const ASIDES: usize = 8;
/// More than any version of Ortak writes.
const MOST: u64 = 2 * super::file::BYTES as u64;

#[derive(Debug)]
pub(crate) struct Store {
    home: PathBuf,
    file: PathBuf,
    /// The file belongs to this window as long as it runs.
    _lock: Lock,
    /// Files of windows that are gone. They go as soon as what they say stands
    /// in the own file, so nothing is lost when Ortak ends before that.
    taken: Vec<(PathBuf, Lock)>,
    /// The last successful write or requested clear. Older writes cannot pass it.
    ticket: u64,
    /// A failed clear still blocks older writes, but shutdown may retry it.
    retry_clear: bool,
}
/// What a window finds when it starts.
#[derive(Debug)]
pub(crate) struct Found {
    pub store: Store,
    /// None on the first start.
    pub kept: Option<Kept>,
    /// Files that nobody could read, where they are now.
    pub aside: Vec<PathBuf>,
    /// The own file does not say all of it yet.
    pub stale: bool,
}

fn name(window: usize) -> String {
    match window {
        1 => NAME.into(),
        n => format!("{NAME}-{n}"),
    }
}
/// The same for the window of the other computer with this id.
fn far_name(id: &str) -> String {
    format!("{FAR}{}", mark(id))
}
fn is_there(home: &Path, name: &str) -> bool {
    fs::symlink_metadata(home.join(format!("{name}.json"))).is_ok()
}
/// Takes the file with this name, unless a window that runs has it.
fn take(home: &Path, name: &str) -> Option<(PathBuf, Lock)> {
    let lock = home.join("locks").join(format!("{name}.lock"));
    let lock = system::lock(&lock, false).ok()?;
    Some((home.join(format!("{name}.json")), lock))
}
/// None when there is no file.
fn read(file: &Path) -> Option<Result<(Kept, bool), Fault>> {
    let found = fs::metadata(file).ok()?;
    let bytes = || -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(file)?.take(MOST + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    if !found.is_file() || found.len() > MOST {
        return Some(Err(Fault::Damaged));
    }
    Some(match bytes() {
        Ok(bytes) => Kept::decode(&bytes),
        Err(_) => Err(Fault::Damaged),
    })
}
/// What a file says, and where it is now if it could not be read whole. None: it
/// is broken and must not be written over.
fn look(home: &Path, file: &Path, now: i64) -> Option<(Option<Kept>, Option<PathBuf>)> {
    let found = read(file);
    let whole = matches!(found, None | Some(Ok((_, true))));
    let aside = match whole {
        true => None,
        false => Some(put_aside(home, file, now).ok()?),
    };
    let kept = found.and_then(Result::ok).map(|(mut kept, _)| {
        // A clock that went wrong makes nothing new for ever.
        kept.chats.iter_mut().for_each(|e| e.at = e.at.min(now));
        kept
    });
    Some((kept, aside))
}
/// Moves a file out of the way under a name that says when.
fn put_aside(home: &Path, file: &Path, now: i64) -> io::Result<PathBuf> {
    let free = (1..=ASIDES + 1)
        .map(|n| match n {
            1 => home.join(format!("{ASIDE}{now}.json")),
            n => home.join(format!("{ASIDE}{now}-{n}.json")),
        })
        .find(|path| fs::symlink_metadata(path).is_err())
        .ok_or(io::ErrorKind::AlreadyExists)?;
    fs::rename(file, &free)?;
    let mut old = asides(home);
    old.retain(|path| *path != free);
    for path in &old[..(old.len() + 1).saturating_sub(ASIDES)] {
        let _ = fs::remove_file(path);
    }
    Ok(free)
}
/// The files whose names begin like this, in their order.
fn named(home: &Path, start: &str) -> Vec<PathBuf> {
    let files = fs::read_dir(home).into_iter().flatten().flatten();
    let same = |e: &fs::DirEntry| e.file_name().to_string_lossy().starts_with(start);
    let mut files: Vec<PathBuf> = files.filter(same).map(|e| e.path()).collect();
    files.sort();
    files
}
/// The files that were put aside, the oldest first.
fn asides(home: &Path) -> Vec<PathBuf> {
    named(home, ASIDE)
}
/// What a window left that was ended while it wrote. Nobody reads it again, and
/// it holds what the user wrote. Only for whoever has the lock of the window.
fn halves(home: &Path, name: &str) -> Vec<PathBuf> {
    named(home, &format!("{name}.tmp-"))
}
/// All of them are chats of the computer with this id, whatever address it had when they
/// were written.
pub(super) fn settle(chats: &mut [Entry], id: &str) {
    for space in chats.iter_mut().filter_map(|e| e.space.as_mut()) {
        if let Some((_, project)) = space.split_once('#') {
            *space = format!("{id}#{project}")
        }
    }
}
/// What other windows keep for the chats of another computer, at whatever address. Before
/// it had a window of its own, its chats were in a usual one.
fn left_for(home: &Path, id: &str, before: &[String], now: i64) -> Option<Kept> {
    let ids = || before.iter().map(String::as_str).chain([id]);
    let usual = (1..=WINDOWS).map(|n| home.join(name(n) + ".json"));
    let whole = |file: &PathBuf| file.extension().is_some_and(|end| end == "json");
    let far = named(home, FAR).into_iter().filter(whole);
    let read = usual.chain(far).filter_map(|file| read(&file)?.ok());
    let kept = read.map(|(mut kept, _)| {
        kept.frame = None;
        kept.chats.retain_mut(|e| {
            e.at = e.at.min(now);
            let of = e.space.as_ref().and_then(|s| s.split_once('#'));
            of.is_some_and(|(of, _)| ids().any(|id| id == of)) && e.has_saved_content()
        });
        kept
    });
    kept.reduce(Kept::join)
        .filter(|kept| !kept.chats.is_empty())
}
/// What went wrong and what to do about it, where a person can do something.
fn why(e: io::Error) -> String {
    use io::ErrorKind::{PermissionDenied, QuotaExceeded, ReadOnlyFilesystem, StorageFull};
    match e.kind() {
        StorageFull | QuotaExceeded => "Diskte yer kalmadı, biraz yer aç.".into(),
        PermissionDenied | ReadOnlyFilesystem => {
            "Huddlemux klasörüne yazma izni yok, iznini denetle.".into()
        }
        _ => format!("Huddlemux klasörüne yazılamadı ({e})."),
    }
}

/// What stands in the files of all windows, to look something up in it. An
/// error when one of them cannot be read.
pub(crate) fn texts(home: &Path) -> io::Result<Vec<Vec<u8>>> {
    let read = |file: PathBuf| {
        let mut text = Vec::new();
        match File::open(file) {
            Ok(file) => file.take(MOST).read_to_end(&mut text)?,
            // Its window has taken it away meanwhile.
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e),
        };
        Ok(text)
    };
    named(home, NAME).into_iter().map(read).collect()
}

impl Store {
    /// Finds a file for this window, and what the windows before it left.
    pub fn open(home: &Path, now: i64) -> Result<Found, String> {
        system::private(&home.join("locks")).map_err(why)?;
        let mut own = None;
        let (mut kept, mut taken) = (Vec::new(), Vec::new());
        let (mut aside, mut stale) = (Vec::new(), false);
        for window in 1..=WINDOWS {
            // Others are only of interest when they left something.
            let left = home.join(name(window) + ".json");
            let other = own.is_some() && fs::symlink_metadata(&left).is_err();
            let name = name(window);
            if other && halves(home, &name).is_empty() {
                continue;
            }
            let Some((file, lock)) = take(home, &name) else {
                continue;
            };
            for half in halves(home, &name) {
                let _ = fs::remove_file(half);
            }
            if other {
                continue;
            }
            let Some((found, moved)) = look(home, &file, now) else {
                continue;
            };
            stale |= moved.is_some();
            aside.extend(moved);
            kept.extend(found);
            if own.is_none() {
                own = Some((file, lock))
            } else {
                taken.push((file, lock))
            }
        }
        let (file, lock) = own.ok_or("Huddlemux’un kendi klasörüne yazılamıyor.")?;
        for (left, file) in Self::left(home, &file, now).0 {
            kept.push(left);
            taken.push(file)
        }
        stale |= !taken.is_empty();
        // The window that was used last says what stood in front.
        kept.sort_by_key(|k| std::cmp::Reverse(k.at));
        Ok(Found {
            store: Self {
                home: home.into(),
                file,
                _lock: lock,
                taken,
                ticket: 0,
                retry_clear: false,
            },
            kept: kept.into_iter().reduce(Kept::join),
            aside,
            stale,
        })
    }
    /// Finds the file of the window for the other computer with this id, and the ones that
    /// it had at other addresses. The first time it gets what the usual windows have for it.
    pub fn far(home: &Path, id: &str, before: &[String], now: i64) -> Result<Found, String> {
        system::private(&home.join("locks")).map_err(why)?;
        // `bring` may have it for a moment.
        let lock =
            hold(home, &far_name(id)).map_err(|_| "Bu bilgisayarın penceresi zaten açık.")?;
        Self::settled(home, lock, id, before, now)
    }
    /// Whoever has the lock of the file for `id` reads it, together with the older ones.
    fn settled(
        home: &Path,
        lock: Lock,
        id: &str,
        before: &[String],
        now: i64,
    ) -> Result<Found, String> {
        let name = far_name(id);
        let file = home.join(format!("{name}.json"));
        for half in halves(home, &name) {
            let _ = fs::remove_file(half);
        }
        let mut first = !is_there(home, &name);
        let (kept, moved) =
            look(home, &file, now).ok_or("Huddlemux’un kendi klasörüne yazılamıyor.")?;
        let mut kept: Vec<Kept> = kept.into_iter().collect();
        let mut aside: Vec<PathBuf> = moved.into_iter().collect();
        let mut taken = Vec::new();
        for old in before.iter().map(|id| far_name(id)) {
            if !is_there(home, &old) {
                continue;
            }
            first = false;
            // A window that still runs goes on with its file. Then it is for the next time.
            let Some((file, lock)) = take(home, &old) else {
                continue;
            };
            let Some((found, moved)) = look(home, &file, now) else {
                continue;
            };
            kept.extend(found);
            aside.extend(moved);
            taken.push((file, lock))
        }
        if first {
            kept.extend(left_for(home, id, before, now))
        }
        kept.iter_mut().for_each(|kept| settle(&mut kept.chats, id));
        // The window that was used last says how big it was.
        kept.sort_by_key(|k| std::cmp::Reverse(k.at));
        let stale = !aside.is_empty() || !taken.is_empty() || first && !kept.is_empty();
        Ok(Found {
            store: Self {
                home: home.into(),
                file,
                _lock: lock,
                taken,
                ticket: 0,
                retry_clear: false,
            },
            kept: kept.into_iter().reduce(Kept::join),
            aside,
            stale,
        })
    }
    /// The computer of this window has another address now, and the next run looks for the
    /// file under that one. The old file goes when the new one says it all. Returns what
    /// was left there at another time.
    pub fn moves(&mut self, id: &str, now: i64) -> Vec<Entry> {
        // Another window may have it. Then everything stays where it is.
        let Some((file, lock)) = take(&self.home, &far_name(id)) else {
            return Vec::new();
        };
        let Some((kept, _)) = look(&self.home, &file, now) else {
            return Vec::new();
        };
        let file = std::mem::replace(&mut self.file, file);
        let lock = std::mem::replace(&mut self._lock, lock);
        self.taken.push((file, lock));
        let mut chats = kept.map_or_else(Vec::new, |kept| kept.chats);
        chats.retain(Entry::has_saved_content);
        settle(&mut chats, id);
        chats
    }
    /// A superseded snapshot cannot authorize removing a remote queue.
    pub(super) fn checkpoint(&mut self, kept: &Kept, ticket: u64) -> Result<(), String> {
        if self.ticket >= ticket {
            return Err(super::UNSAVED.into());
        }
        self.write(kept, ticket)
    }
    /// Writes the file unless a later state was written already.
    pub fn write(&mut self, kept: &Kept, ticket: u64) -> Result<(), String> {
        if self.ticket >= ticket {
            return Ok(());
        }
        system::private(&self.home).map_err(why)?;
        system::atomic(&self.file, kept.encode().as_bytes()).map_err(why)?;
        self.ticket = ticket;
        self.retry_clear = false;
        // Windows removes none that somebody reads just now. It is tried with the next state.
        self.taken.retain(|(file, _)| gone(file).is_err());
        Ok(())
    }
    /// Removes the file. A state from before that is not written any more.
    pub fn clear(&mut self, ticket: u64) -> Result<(), String> {
        // Saving may already have been turned back on and written a newer draft.
        if self.ticket > ticket || self.ticket == ticket && !self.retry_clear {
            return Ok(());
        }
        self.ticket = ticket;
        // Now `forget` finds them.
        self.taken.clear();
        let done = gone(&self.file).and(forget(&self.home));
        self.retry_clear = done.is_err();
        done
    }
}
/// The computer `old` is called `id` now, and its window is not open: the file for the new
/// address says what both of them say.
pub(super) fn bring(home: &Path, old: &str, id: &str, now: i64) -> Result<(), String> {
    let [from, to] = [old, id].map(far_name);
    // A window that starts tells about a file that cannot be read.
    let sound = |name: &str| {
        let kept = read(&home.join(format!("{name}.json")));
        matches!(kept, None | Some(Ok((_, true))))
    };
    if !is_there(home, &from) || !sound(&from) || !sound(&to) {
        return Ok(());
    }
    let Some((_, lock)) = take(home, &to) else {
        return Ok(());
    };
    let mut found = Store::settled(home, lock, id, &[old.into()], now)?;
    match found.kept.take().filter(|_| found.stale) {
        Some(kept) => found.store.write(&kept, 1),
        None => Ok(()),
    }
}
fn gone(file: &Path) -> Result<(), String> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(why(e)),
        _ => Ok(()),
    }
}
/// Removes what windows that are gone left, for someone who wants nothing to
/// be kept. The files of windows that run are theirs.
pub(crate) fn forget(home: &Path) -> Result<(), String> {
    system::private(&home.join("locks")).map_err(why)?;
    let left = |name: &String| {
        let whole = fs::symlink_metadata(home.join(format!("{name}.json"))).is_ok();
        whole || !halves(home, name).is_empty()
    };
    // Up to the first point it is the name of a window.
    let own = [FAR, over::ONE].map(|start| named(home, start)).concat();
    let far = own.into_iter().filter_map(|file| {
        let file = file.file_name()?.to_string_lossy().into_owned();
        Some(file.split('.').next()?.to_owned())
    });
    let mut names: Vec<String> = (1..=WINDOWS).map(name).chain(far).collect();
    names.dedup();
    let free = names.iter().filter(|name| left(name)).filter_map(|name| {
        let (file, lock) = take(home, name)?;
        let mut files = halves(home, name);
        files.push(file);
        Some((files, lock))
    });
    let (files, _locks): (Vec<Vec<PathBuf>>, Vec<Lock>) = free.unzip();
    let mut done = Ok(());
    for file in files.into_iter().flatten().chain(asides(home)) {
        // One that stays does not keep the others.
        done = done.and(gone(&file))
    }
    done
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::keep::file::{Entry, Words};
    use huddlemux_core::connection::Connection;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    /// A folder that leaves nothing behind.
    pub struct Home(pub PathBuf);
    impl Home {
        pub fn new(name: &str) -> Self {
            // Tests run side by side, and two may use the same name.
            static NEXT: AtomicUsize = AtomicUsize::new(1);
            let n = NEXT.fetch_add(1, Relaxed);
            let dir = format!("ortak-keep-{name}-{}-{n}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
        fn open(&self) -> Found {
            Store::open(&self.0, 1000).unwrap()
        }
        /// The files beside the settings.
        pub fn files(&self) -> Vec<String> {
            let files = fs::read_dir(&self.0).unwrap().flatten();
            let mut names: Vec<_> = files
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|name| name != "locks")
                .collect();
            names.sort();
            names
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn draft(text: &str, at: i64) -> Kept {
        Kept {
            at,
            chats: vec![Entry {
                connection: Connection::Claude,
                account: Default::default(),
                id: None,
                dir: std::env::temp_dir(),
                space: None,
                model: None,
                effort: None,
                agent_limit: None,
                hands: None,
                context_size: None,
                title: "Yeni sohbet".into(),
                named: false,
                place: None,
                words: Words {
                    text: text.into(),
                    ..Words::default()
                },
                open: true,
                active: false,
                at,
            }],
            ..Kept::default()
        }
    }
    fn texts(kept: &Option<Kept>) -> Vec<&str> {
        let chats = kept.iter().flat_map(|k| &k.chats);
        chats.map(|e| e.words.text.as_str()).collect()
    }

    #[test]
    fn a_state_comes_back_in_the_next_run() {
        let home = Home::new("next");
        let mut first = home.open();
        assert!(first.kept.is_none() && first.aside.is_empty() && !first.stale);
        assert!(home.files().is_empty(), "a start alone writes nothing");
        first.store.write(&draft("eski", 5), 2).unwrap();
        first.store.write(&draft("daha eski", 4), 1).unwrap();
        drop(first);
        let next = home.open();
        assert_eq!(texts(&next.kept), ["eski"]);
        assert!(!next.stale);
        assert_eq!(home.files(), ["desktop-keep.json"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = home.0.join("desktop-keep.json");
            let mode = file.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "nobody else reads it");
        }
    }
    #[test]
    fn two_windows_keep_out_of_each_others_way() {
        let home = Home::new("two");
        let mut one = home.open();
        one.store.write(&draft("bir", 1), 1).unwrap();
        let mut two = home.open();
        assert!(two.kept.is_none(), "the first window still has its chats");
        two.store.write(&draft("iki", 2), 1).unwrap();
        one.store.write(&draft("bir, uzun", 3), 2).unwrap();
        assert_eq!(home.files(), ["desktop-keep-2.json", "desktop-keep.json"]);
        drop(one);
        // The next window takes the free file and leaves the other alone.
        let again = home.open();
        assert_eq!(texts(&again.kept), ["bir, uzun"]);
        drop((again, two));
        let mut last = home.open();
        assert_eq!(texts(&last.kept), ["bir, uzun", "iki"]);
        assert!(last.stale, "the own file does not say it yet");
        // Nothing is taken away before it stands somewhere else.
        assert_eq!(home.files().len(), 2);
        let all = last.kept.take().unwrap();
        last.store.write(&all, 1).unwrap();
        assert_eq!(home.files(), ["desktop-keep.json"]);
        drop(last);
        assert_eq!(texts(&home.open().kept), ["bir, uzun", "iki"]);
    }
    #[test]
    fn an_end_between_two_steps_doubles_nothing() {
        let home = Home::new("between");
        let (mut one, mut two) = (home.open(), home.open());
        one.store.write(&draft("bir", 1), 1).unwrap();
        two.store.write(&draft("iki", 2), 1).unwrap();
        drop((one, two));
        let old = fs::read(home.0.join("desktop-keep-2.json")).unwrap();
        let mut next = home.open();
        let all = next.kept.take().unwrap();
        next.store.write(&all, 1).unwrap();
        drop(next);
        fs::write(home.0.join("desktop-keep-2.json"), old).unwrap();
        assert_eq!(texts(&home.open().kept), ["iki", "bir"]);
    }
    #[test]
    fn what_cannot_be_read_is_put_aside() {
        let home = Home::new("aside");
        drop(home.open());
        let file = home.0.join("desktop-keep.json");
        let sound = draft("bir", 1).encode();
        let strange = sound.replacen("/sub claude", "/sub yarın", 1);
        let huge = " ".repeat(MOST as usize + 1);
        let newer = sound.replacen("\"version\":1", "\"version\":9", 1);
        for (i, bad) in ["{", &newer, &strange, &huge].into_iter().enumerate() {
            fs::write(&file, bad).unwrap();
            let found = home.open();
            assert!(texts(&found.kept).is_empty() && found.stale);
            assert_eq!(found.aside.len(), 1);
            assert_eq!(fs::read(&found.aside[0]).unwrap(), bad.as_bytes());
            assert_eq!(home.files().len(), i + 1, "and nothing else lies there");
        }
        // They do not pile up.
        for _ in 0..ASIDES {
            fs::write(&file, "{").unwrap();
            let found = home.open();
            assert!(found.aside[0].exists());
        }
        assert_eq!(home.files().len(), ASIDES);
    }
    #[test]
    fn someone_who_wants_nothing_kept_leaves_nothing() {
        let home = Home::new("off");
        let (mut one, mut two) = (home.open(), home.open());
        one.store.write(&draft("bir", 1), 1).unwrap();
        two.store.write(&draft("iki", 2), 1).unwrap();
        fs::write(home.0.join("desktop-keep-3.json"), "{}").unwrap();
        fs::write(home.0.join("desktop-keep-aside-7.json"), "{}").unwrap();
        one.store.clear(5).unwrap();
        assert_eq!(home.files(), ["desktop-keep-2.json"], "the other window's");
        // A state that was on its way comes too late.
        one.store.write(&draft("geç", 1), 4).unwrap();
        assert_eq!(home.files().len(), 1);
        one.store.write(&draft("yeniden", 1), 6).unwrap();
        assert_eq!(home.files().len(), 2);
        // Someone has tidied up the folder.
        drop((one, two));
        fs::remove_dir_all(home.0.join("locks")).unwrap();
        forget(&home.0).unwrap();
        assert!(home.files().is_empty());
    }
    #[test]
    fn half_a_file_of_a_sudden_end_is_taken_away() {
        let home = Home::new("sudden");
        let half = |n: usize| home.0.join(format!("{}.tmp-77-ab{n}", name(n)));
        let mut one = home.open();
        for n in [1, 2, 4] {
            fs::write(half(n), "{\"version\":1,\"chats\":[{\"text\":\"yarım").unwrap()
        }
        // The first window still runs, and this may be what it writes just now.
        let two = home.open();
        assert_eq!(home.files(), ["desktop-keep.tmp-77-ab1"]);
        drop(two);
        one.store.write(&draft("bir", 1), 1).unwrap();
        drop(one);
        let next = home.open();
        assert_eq!(texts(&next.kept), ["bir"]);
        assert!(!next.stale, "nothing else was found");
        assert_eq!(home.files(), ["desktop-keep.json"]);
        drop(next);
        // Nothing of it stays with someone who wants nothing kept.
        for n in [1, 3] {
            fs::write(half(n), "yarım").unwrap()
        }
        forget(&home.0).unwrap();
        assert!(home.files().is_empty(), "{:?}", home.files());
    }
    #[test]
    fn a_file_that_stays_does_not_keep_the_others() {
        let home = Home::new("stays");
        let mut one = home.open();
        one.store.write(&draft("bir", 1), 1).unwrap();
        // Nothing removes a folder that is taken for a file.
        for name in ["desktop-keep-2.json", "desktop-keep-aside-1.json"] {
            fs::create_dir_all(home.0.join(name).join("içi")).unwrap()
        }
        fs::write(home.0.join("desktop-keep-3.json"), "{}").unwrap();
        fs::write(home.0.join("desktop-keep-aside-2.json"), "{}").unwrap();
        let told = one.store.clear(2).unwrap_err();
        assert!(told.contains("Huddlemux klasörü"), "{told}");
        let left = ["desktop-keep-2.json", "desktop-keep-aside-1.json"];
        assert_eq!(home.files(), left);
    }
    #[test]
    fn a_failed_clear_can_retry_the_same_ticket_without_allowing_stale_writes() {
        let home = Home::new("clear-retry");
        let mut store = home.open().store;
        let old = draft("eski taslak", 1);
        store.write(&old, 1).unwrap();
        let path = home.0.join("desktop-keep.json");
        let aside = home.0.join("paused");
        fs::rename(&path, &aside).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(store.clear(3).is_err());
        fs::remove_dir(&path).unwrap();
        fs::rename(&aside, &path).unwrap();
        let stale = draft("geciken", 2);
        store.write(&stale, 2).unwrap();
        assert!(store.checkpoint(&stale, 2).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), old.encode());
        store.clear(3).unwrap();
        assert!(!path.exists());
        let new = draft("yeni taslak", 4);
        store.write(&new, 4).unwrap();
        store.clear(3).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), new.encode());
    }
    #[test]
    fn a_reason_says_what_to_do() {
        use io::ErrorKind::*;
        let told = |kind| why(io::Error::from(kind));
        assert!(told(StorageFull).ends_with("yer aç."));
        for kind in [PermissionDenied, ReadOnlyFilesystem] {
            assert!(told(kind).ends_with("iznini denetle."))
        }
        assert!(told(TimedOut).starts_with("Huddlemux klasörüne yazılamadı ("));
    }
    #[test]
    fn a_folder_that_takes_nothing_is_told() {
        let home = Home::new("closed");
        fs::write(&home.0, "bir dosya").unwrap();
        assert!(Store::open(&home.0, 1).is_err());
        fs::remove_file(&home.0).unwrap();
    }
    #[test]
    fn the_window_of_another_computer_keeps_to_itself() {
        let home = Home::new("far");
        const OFFICE: &str = "deniz@ofis:22";
        let far = |id| Store::far(&home.0, id, &[], 1000);
        let words = |kept: &Option<Kept>| -> Vec<String> {
            let chats = kept.iter().flat_map(|k| &k.chats);
            chats.map(|e| e.words.text.clone()).collect()
        };
        // A usual window has a draft of its own, and one for a chat of the office.
        let mut kept = draft("burada", 1);
        let mut there = kept.chats[0].clone();
        there.space = Some(format!("{OFFICE}#proje"));
        there.words.text = "ofiste".into();
        kept.chats.push(there);
        let mut usual = home.open();
        usual.store.write(&kept, 1).unwrap();
        // The first time the window of the office finds it, and only that one.
        let mut office = far(OFFICE).unwrap();
        assert_eq!(
            (words(&office.kept), office.stale),
            (vec!["ofiste".into()], true)
        );
        assert!(far(OFFICE).is_err(), "it is open already");
        assert!(far("deniz@ofis2:22").unwrap().kept.is_none());
        let mut later = office.kept.clone().unwrap();
        later.chats[0].words.text = "ofiste yeni".into();
        office.store.write(&later, 1).unwrap();
        drop((office, usual));
        // No usual window takes it over, and it does not come a second time.
        assert_eq!(words(&home.open().kept), ["burada", "ofiste"]);
        let office = far(OFFICE).unwrap();
        assert_eq!(
            (words(&office.kept), office.stale),
            (vec!["ofiste yeni".into()], false)
        );
        // The office gets another address while its window is open. The file goes along.
        const MOVED: &str = "deniz@ofis.local:22";
        let mut office = office;
        assert!(office.store.moves(MOVED, 1000).is_empty());
        assert!(office.store.moves(MOVED, 1000).is_empty(), "it is there");
        office.store.write(&later, 1).unwrap();
        assert!(far(MOVED).is_err(), "it is open already");
        drop(office);
        let names = home.files().join(" ");
        assert_eq!(names.matches(FAR).count(), 1, "{names}");
        let office = far(MOVED).unwrap();
        assert_eq!(words(&office.kept), ["ofiste yeni"]);
        let space = office.kept.as_ref().unwrap().chats[0].space.clone();
        assert_eq!(space.unwrap(), format!("{MOVED}#proje"));
        // Whoever wants nothing to be kept: the file of a window that runs is its own.
        forget(&home.0).unwrap();
        assert_eq!(home.files().len(), 1, "{:?}", home.files());
        drop(office);
        forget(&home.0).unwrap();
        assert!(home.files().is_empty());
    }
    const OLD: &str = "deniz@192.168.1.20:22";
    const NEW: &str = "deniz@ofis:22";
    /// One unsent text for a project of the computer with this id.
    fn there(id: &str, text: &str, at: i64) -> Kept {
        let mut kept = draft(text, at);
        kept.chats[0].space = Some(format!("{id}#proje"));
        kept
    }
    fn far(home: &Home, id: &str, before: &[&str]) -> Found {
        let before: Vec<_> = before.iter().map(|id| (*id).to_owned()).collect();
        Store::far(&home.0, id, &before, 1000).unwrap()
    }
    fn spaces(kept: &Option<Kept>) -> Vec<&str> {
        let chats = kept.iter().flat_map(|k| &k.chats);
        chats.filter_map(|e| e.space.as_deref()).collect()
    }
    #[test]
    fn a_closed_window_is_found_at_the_new_address_with_its_texts() {
        let home = Home::new("bring");
        // The usual window had a text for it before it had a window of its own.
        let mut usual = home.open();
        usual.store.write(&there(OLD, "çok eski", 1), 1).unwrap();
        far(&home, OLD, &[])
            .store
            .write(&there(OLD, "eski", 5), 1)
            .unwrap();
        bring(&home.0, OLD, NEW, 1000).unwrap();
        let file = format!("{}.json", far_name(NEW));
        assert_eq!(home.files(), [file.as_str(), "desktop-keep.json"]);
        for before in [&[][..], &[OLD]] {
            let found = far(&home, NEW, before);
            assert_eq!(texts(&found.kept), ["eski"]);
            assert_eq!(spaces(&found.kept), [format!("{NEW}#proje")]);
            assert!(!found.stale);
        }
        // Something is kept at both addresses.
        far(&home, OLD, &[])
            .store
            .write(&there(OLD, "yine", 7), 1)
            .unwrap();
        bring(&home.0, OLD, NEW, 1000).unwrap();
        assert_eq!(texts(&far(&home, NEW, &[]).kept), ["yine", "eski"]);
        assert_eq!(home.files().len(), 2);
        // Without a window of its own the usual one still has it.
        let home = Home::new("bring-usual");
        let mut usual = home.open();
        usual.store.write(&there(OLD, "çok eski", 1), 1).unwrap();
        bring(&home.0, OLD, NEW, 1000).unwrap();
        assert_eq!(home.files().len(), 1);
        assert_eq!(texts(&far(&home, NEW, &[OLD]).kept), ["çok eski"]);
    }
    #[test]
    fn a_window_that_runs_keeps_its_file_until_the_next_one_starts() {
        let home = Home::new("bring-later");
        let mut old = far(&home, OLD, &[]);
        old.store.write(&there(OLD, "eski", 5), 1).unwrap();
        let mut new = far(&home, NEW, &[OLD]);
        assert!(new.kept.is_none() && !new.stale);
        new.store.write(&there(NEW, "yeni", 6), 1).unwrap();
        bring(&home.0, OLD, NEW, 1000).unwrap();
        old.store.write(&there(OLD, "eski, devamı", 7), 2).unwrap();
        drop((old, new));
        let mut next = far(&home, NEW, &[OLD]);
        assert_eq!(texts(&next.kept), ["eski, devamı", "yeni"]);
        // It stays until the new file says it all.
        assert!(next.stale && home.files().len() == 2);
        next.store.write(&next.kept.take().unwrap(), 1).unwrap();
        assert_eq!(home.files().len(), 1);
        drop(next);
        assert_eq!(texts(&far(&home, NEW, &[OLD]).kept).len(), 2);
    }
    #[test]
    fn nothing_is_taken_away_that_does_not_stand_somewhere_else() {
        let home = Home::new("bring-broken");
        far(&home, OLD, &[])
            .store
            .write(&there(OLD, "eski", 5), 1)
            .unwrap();
        let files = home.files();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |n| fs::set_permissions(&home.0, fs::Permissions::from_mode(n)).unwrap();
            mode(0o500);
            assert!(bring(&home.0, OLD, NEW, 1000).is_err());
            mode(0o700);
            assert_eq!(home.files(), files);
        }
        // The window that starts tells about a file that nobody can read.
        let broken = home.0.join(format!("{}.json", far_name(NEW)));
        fs::write(&broken, "{").unwrap();
        bring(&home.0, OLD, NEW, 1000).unwrap();
        assert_eq!(home.files().len(), 2);
        let found = far(&home, NEW, &[OLD]);
        assert_eq!((texts(&found.kept), found.aside.len()), (vec!["eski"], 1));
        drop(found);
        assert!(home.files().contains(&files[0]), "it was not written yet");
    }
}
