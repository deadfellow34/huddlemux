//! The start of an owner, until it has the message. In the end it has to be certain whether
//! anybody can still answer that: a message in doubt would be sent a second time, or be lost.
use super::*;
use crate::remote::bridge::delivery::START;
use std::{
    path::Path,
    sync::{OnceLock, mpsc},
};

const UNSTARTED: &str =
    "Uzak bilgisayarda yanıt süreci başlatılamadı. Mesaj gönderilmedi, yeniden gönderebilirsin.";
const UPDATED: &str = "Uzak bilgisayardaki Huddlemux güncellendi. Mesaj gönderilmedi. Bağlantıyı kesip yeniden aç, sonra yeniden gönder.";

/// The file of the program that runs here, as it lies on the disk.
type Stamp = Option<(u64, u64, i64)>;
static BEGAN: OnceLock<Stamp> = OnceLock::new();
fn stamp() -> Stamp {
    let file = std::env::current_exe().ok()?.metadata().ok()?;
    Some((file.dev(), file.ino(), file.mtime()))
}
/// Looks at the program at the start of a connection, which can outlive an update of it.
pub(in crate::remote::bridge) fn remember() {
    BEGAN.get_or_init(stamp);
}
fn why() -> String {
    let updated = BEGAN.get().is_some_and(|began| *began != stamp());
    if updated { UPDATED } else { UNSTARTED }.into()
}

/// Gives the message to a process of its own.
pub(super) fn run(ticket: &Ticket, input: String) -> Result<(), String> {
    let place = socket(ticket)?;
    let spawned = system::program().and_then(|program| {
        let mut cmd = Command::new(program);
        cmd.args(["remote", "turn-owner"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe extern "C" {
            fn setsid() -> i32;
        }
        // SAFETY: setsid is async-signal-safe and does not allocate.
        unsafe {
            cmd.pre_exec(|| match setsid() {
                -1 => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        cmd.spawn()
    });
    let Ok(mut child) = spawned else {
        ticket.give_up();
        return Err(why());
    };
    let mut pipe = child.stdin.take().ok_or(IO)?;
    let (tell, ended) = mpsc::channel::<()>();
    thread::spawn(move || {
        // One that does not read it ends, and that is noticed.
        let _ = writeln!(pipe, "{input}");
        drop(pipe);
        let _ = child.wait();
        drop(tell)
    });
    let alive = || matches!(ended.try_recv(), Err(mpsc::TryRecvError::Empty));
    wait(ticket, &place, alive, START)
}
/// Waits until the owner has the message, or until it is certain that it never gets it.
pub(super) fn wait(
    ticket: &Ticket,
    place: &Path,
    alive: impl Fn() -> bool,
    limit: Duration,
) -> Result<(), String> {
    let has = |mark: &str| ticket.path.join(mark).exists();
    let start = Instant::now();
    loop {
        // Asked first: an owner that ends has told before how far it came.
        let failed = !alive() || has("aborted");
        if place.exists() && has("active") {
            return Ok(());
        }
        if failed || start.elapsed() > limit {
            if ticket.give_up() {
                return Err(why());
            }
            if failed {
                return Err(LOST.into());
            }
            // It has the message and is only slow. The next polls tell what comes of it.
            if start.elapsed() > limit + LIMIT {
                return Ok(());
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
}
