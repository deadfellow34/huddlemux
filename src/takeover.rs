//! A chat that is open in two places. Only one process at a time may go on with it, and it
//! keeps the lock of the session between two messages. Whoever has a new message leaves a
//! request beside the lock. The other one looks for it while it rests, ends its assistant
//! and lets go. An answer that still runs there is never cut off: the message waits for it.
use crate::{connection::Connection, stream::Sink, system};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// The host has a terminal let go of a chat when a window says `take` with its message.
pub const FEATURE: &str = "takeover";
/// How often somebody who rests looks for a request.
pub const LOOK: Duration = Duration::from_millis(250);
/// A request that is older was left behind by a process that is gone.
const FRESH: Duration = Duration::from_secs(4);
/// So long the other side has to let go before it counts as one that never will: an older
/// Ortak, or one in its first answer.
const GRACE: Duration = Duration::from_secs(6);
const PAUSE: Duration = Duration::from_millis(100);
pub const WAITS: &str = "Bu sohbet başka bir pencerede yanıtlanıyor, bitince mesajın gidecek";
/// Begins like every message about the lock, a window over SSH is told by that.
const KEPT: &str = "Oturum kilitli. Öbür pencere sohbeti bırakmadı. Orada yanıt sürüyorsa bitince yeniden gönder, sürmüyorsa oradaki Huddlemux’u güncelle ya da konuşmayı kapat.";

pub fn key(c: Connection, id: &str) -> u64 {
    crate::cache::hash((c, id))
}
fn place(key: u64, kind: &str) -> Result<PathBuf, String> {
    place_in(&system::own()?, key, kind)
}
fn place_in(own: &Path, key: u64, kind: &str) -> Result<PathBuf, String> {
    let dir = own.join("asks");
    system::private(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(format!("{key:016x}.{kind}")))
}
/// Somebody else has a message for this chat now.
pub fn wanted(key: u64) -> bool {
    let at = place(key, "ask").and_then(|p| {
        let meta = fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        meta.modified().map_err(|e| e.to_string())
    });
    // A time to come is one of a clock that was set back.
    at.is_ok_and(|at| SystemTime::now().duration_since(at).unwrap_or_default() < FRESH)
}
/// Says that something still runs here, for as long as the lock lives.
pub fn busy(key: u64) -> Option<system::Lock> {
    let path = place(key, "busy").ok()?;
    // Whoever asks holds it for a moment.
    (0..20).find_map(|_| {
        let lock = system::lock(&path, false).ok();
        if lock.is_none() {
            thread::sleep(Duration::from_millis(5))
        }
        lock
    })
}
fn works(key: u64) -> bool {
    place(key, "busy").is_ok_and(|p| p.exists() && system::lock(&p, false).is_err())
}
pub(crate) struct Request(PathBuf);
impl Request {
    /// For whoever needs the chat for a moment without a message.
    pub(crate) fn of(own: &Path, key: u64) -> Result<Self, String> {
        Ok(Self(place_in(own, key, "ask")?))
    }
    pub(crate) fn renew(&self) -> Result<(), String> {
        fs::write(&self.0, "").map_err(|e| e.to_string())
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
/// Does what needs the chat for itself, and has the other side let go of it first.
pub fn take<T>(
    key: u64,
    out: &mut dyn Sink,
    mut attempt: impl FnMut() -> Result<T, String>,
) -> Result<T, String> {
    let held = |why: &str| [system::HELD, crate::journal::HELD].contains(&why);
    match attempt() {
        Err(why) if held(&why) => (),
        other => return other,
    }
    let request = Request(place(key, "ask")?);
    let mut since = Instant::now();
    let mut told = false;
    let result = loop {
        if out.cancelled() {
            break Err("İstek durduruldu.".into());
        }
        if let Err(why) = request.renew() {
            break Err(why);
        }
        match attempt() {
            Err(why) if held(&why) => (),
            other => break other,
        }
        if works(key) {
            since = Instant::now();
            if !std::mem::replace(&mut told, true) {
                out.waits(true)
            }
        } else if since.elapsed() > GRACE {
            break Err(KEPT.into());
        }
        out.refresh();
        thread::sleep(PAUSE)
    };
    if told {
        out.waits(false)
    }
    result
}
