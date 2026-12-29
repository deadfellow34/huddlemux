//! How a run of Ortak finds the window of another one. The window holds a lock for as
//! long as it is there. Whoever wants something of it leaves a file beside that, which
//! the window takes away when it has read it.
use crate::{app::Msg, shared::mark};
use huddlemux_core::system::{self, Lock};
use iced::{
    Task,
    futures::{Stream, stream},
    task::Handle,
};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

/// How often a window looks whether somebody calls it.
pub(crate) const LOOK: Duration = Duration::from_millis(400);
/// More than a path can have. What is longer comes from nobody who knows Ortak.
const MOST: u64 = 256 * 1024;

pub(crate) struct Post {
    pub id: String,
    pub home: PathBuf,
    /// Whoever wants this window writes this file.
    call: PathBuf,
    /// While it is held nobody else has the place.
    _lock: Lock,
    /// Hears the calls for as long as the window is found here.
    ear: Option<Handle>,
}
impl Post {
    pub fn call(home: &Path, id: &str) -> PathBuf {
        home.join(format!("window-{}.call", mark(id)))
    }
    fn lock(home: &Path, id: &str) -> PathBuf {
        let locks = home.join("locks");
        locks.join(format!("window-{}.lock", mark(id)))
    }
    /// Whether a window has it. That is only a look: a place that nobody ever had gets
    /// no file.
    pub fn taken(home: &Path, id: &str) -> bool {
        let lock = Self::lock(home, id);
        lock.exists() && system::lock(&lock, false).is_err()
    }
    /// None while another window has it.
    pub fn take(home: &Path, id: &str) -> Option<Self> {
        let lock = system::lock(&Self::lock(home, id), false).ok()?;
        let call = Self::call(home, id);
        // An old call is meant for nobody.
        let _ = fs::remove_file(&call);
        Some(Self {
            id: id.into(),
            home: home.into(),
            call,
            _lock: lock,
            ear: None,
        })
    }
    /// What a window that is gone has left. Only for an id that no window takes again.
    pub fn forget(home: &Path, id: &str) {
        for left in [Self::lock(home, id), Self::call(home, id)] {
            let _ = fs::remove_file(left);
        }
    }
    /// `hears` makes a message of what was called. It may look at files.
    pub fn listen(&mut self, hears: fn(String) -> Msg) -> Task<Msg> {
        let (calls, ear) = Task::run(calls(self.call.clone()), hears).abortable();
        self.ear = Some(ear.abort_on_drop());
        calls
    }
    /// The window closes. Whoever calls it now waits for its place.
    pub fn hush(&mut self) {
        self.ear = None
    }
}
/// What this window is called for.
fn calls(call: PathBuf) -> impl Stream<Item = String> {
    stream::unfold(call, |call| async {
        loop {
            tokio::time::sleep(LOOK).await;
            if let Some(words) = answer(&call) {
                return Some((words, call));
            }
        }
    })
}
pub(crate) fn answer(call: &Path) -> Option<String> {
    let mut words = String::new();
    let read = File::open(call).ok()?.take(MOST).read_to_string(&mut words);
    fs::remove_file(call).ok()?;
    read.is_ok().then_some(words)
}
/// Leaves words for the window there. False while it has not heard the last ones: they
/// may be from another run.
pub(crate) fn leave(call: &Path, words: &str) -> bool {
    let page = call.with_extension(format!("call-{}", std::process::id()));
    if call.exists() || system::atomic(&page, words.as_bytes()).is_err() {
        return false;
    }
    // Unlike a new name for the file, a second one takes nobody's place.
    let left = match fs::hard_link(&page, call) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => fs::rename(&page, call).is_ok(),
        done => done.is_ok(),
    };
    let _ = fs::remove_file(&page);
    may_come_forward();
    left
}
/// Whether these words still wait there.
pub(crate) fn waits(call: &Path, words: &str) -> bool {
    match fs::read(call) {
        Ok(there) => there == words.as_bytes(),
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}
/// Windows lets a program to the front only when the one that the user has just used
/// agrees to that.
fn may_come_forward() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn AllowSetForegroundWindow(process: u32) -> i32;
        }
        const ANY: u32 = u32::MAX;
        // SAFETY: a number goes in. Without the right to agree nothing happens.
        unsafe { AllowSetForegroundWindow(ANY) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::Home;

    #[test]
    fn two_callers_are_heard_one_after_the_other() {
        let home = Home::new("post");
        system::private(&home.0.join("locks")).unwrap();
        assert!(!Post::taken(&home.0, "a"));
        let post = Post::take(&home.0, "a").unwrap();
        assert!(Post::take(&home.0, "a").is_none() && Post::taken(&home.0, "a"));
        assert!(Post::take(&home.0, "b").is_some(), "another place");
        let call = Post::call(&home.0, "a");
        assert!(leave(&call, "bir"));
        assert!(!leave(&call, "iki"), "the first one waits");
        assert!(waits(&call, "bir") && !waits(&call, "iki"));
        assert_eq!(answer(&call).as_deref(), Some("bir"));
        assert_eq!((answer(&call), waits(&call, "bir")), (None, false));
        assert!(leave(&call, "iki"));
        // Whoever takes the place later is not meant any more.
        drop(post);
        assert!(Post::take(&home.0, "a").is_some());
        assert_eq!(answer(&call), None);
        let left = fs::read_dir(&home.0).unwrap().flatten();
        let left: Vec<_> = left.map(|e| e.file_name()).collect();
        assert_eq!(left, ["locks"]);
    }
}
