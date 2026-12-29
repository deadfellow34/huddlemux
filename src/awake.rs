//! Keeps this computer from going to sleep while something runs on it for a window that is
//! elsewhere. The screen may go dark, and closing the lid is stronger than this. The wish
//! ends with this program, however that ends.
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::process::{Child, Command, Stdio};

/// What a host says about itself that knows this, and the field of a message with the wish.
pub const FEATURE: &str = "awake-v1";
pub const WISH: &str = "awake";

/// Belongs to one thread: Windows keeps the wish for the thread that had it.
#[derive(Default)]
pub struct Awake {
    on: bool,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    helper: Option<Child>,
    /// How many ways have been tried in vain.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    tried: usize,
}
impl Awake {
    /// Called again and again with the same wish it costs nothing.
    pub fn hold(&mut self, on: bool) {
        if self.on != on {
            self.on = on;
            self.change()
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        self.look()
    }
    #[cfg(windows)]
    fn change(&mut self) {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        /// It holds until the next call, and the computer is needed, not the screen.
        const CONTINUOUS: u32 = 0x8000_0000;
        const SYSTEM: u32 = 1;
        let flags = if self.on {
            CONTINUOUS | SYSTEM
        } else {
            CONTINUOUS
        };
        // SAFETY: a number goes in and a number comes back.
        unsafe {
            SetThreadExecutionState(flags);
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn change(&mut self) {
        self.tried = 0;
        self.end();
        if self.on {
            self.helper = start(0)
        }
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    fn change(&mut self) {}
    /// A helper that was refused has ended at once, and the next way may be allowed.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn look(&mut self) {
        let ended = |c: &mut Child| !matches!(c.try_wait(), Ok(None));
        if self.on && self.tried < WAYS.len() && self.helper.as_mut().is_none_or(ended) {
            self.tried += 1;
            self.helper = start(self.tried)
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn end(&mut self) {
        if let Some(mut helper) = self.helper.take() {
            let _ = helper.kill();
            let _ = helper.wait();
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "linux"))]
impl Drop for Awake {
    fn drop(&mut self) {
        self.end()
    }
}
#[cfg(target_os = "macos")]
const WAYS: [&[&str]; 1] = [&["/usr/bin/caffeinate", "-i", "-w"]];
/// Who came over SSH may often hold back only the sleep of an idle computer.
#[cfg(target_os = "linux")]
const WAYS: [&[&str]; 2] = [
    &["systemd-inhibit", "--what=idle:sleep"],
    &["systemd-inhibit", "--what=idle"],
];
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn start(way: usize) -> Option<Child> {
    let mut words = WAYS.get(way)?.iter();
    let mut cmd = Command::new(words.next()?);
    cmd.args(words);
    #[cfg(target_os = "macos")]
    cmd.arg(std::process::id().to_string()).stdin(Stdio::null());
    // It ends when its input does, and that ends with this program.
    #[cfg(target_os = "linux")]
    cmd.args([
        "--who=Huddlemux",
        "--why=Yanıt sürüyor",
        "--mode=block",
        "cat",
    ])
    .stdin(Stdio::piped());
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().ok()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_wish_ends_with_the_work() {
        let mut awake = Awake::default();
        awake.hold(false);
        assert!(awake.helper.is_none());
        awake.hold(true);
        let first = awake.helper.as_ref().unwrap().id();
        awake.hold(true);
        assert_eq!(awake.helper.as_ref().unwrap().id(), first);
        // It was ended from outside. There is no other way, and nothing is started again and
        // again.
        awake.helper.as_mut().unwrap().kill().unwrap();
        awake.helper.as_mut().unwrap().wait().unwrap();
        awake.hold(true);
        assert!(awake.helper.is_none());
        awake.hold(true);
        assert!(awake.helper.is_none());
        awake.hold(false);
        awake.hold(true);
        assert!(awake.helper.is_some());
        awake.hold(false);
        assert!(awake.helper.is_none());
    }
}
