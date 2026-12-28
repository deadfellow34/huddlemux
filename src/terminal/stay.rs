//! Ctrl+C while the program is at work and nobody reads the keys, as during `/usage`. The
//! terminal makes a signal of the key then, and that would end the program at once, with the
//! queue and the message in the box. Whoever really wants to leave presses it three times.
use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::Instant,
};

/// What each press says. The one after the last of them ends the program.
const TOLD: [&str; 2] = [
    "\r\n  Bu işlem sürüyor. Huddlemux’tan çıkmak için Ctrl+C’ye iki kez daha bas.\r\n",
    "\r\n  Sırada veya kutuda mesajın varsa kaybolur. Çıkmak için bir kez daha bas.\r\n",
];
/// Milliseconds. A key that is held, or pressed in a hurry, counts once.
const APART: u64 = 300;

/// These are all that is used while a signal is handled: no lock and no memory.
static SINCE: OnceLock<Instant> = OnceLock::new();
static PRESSES: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicU64 = AtomicU64::new(0);

/// What to say about a press at this time. None: the user has been told, and wants to leave.
fn press(now: u64) -> Option<&'static str> {
    let before = LAST.swap(now, Relaxed);
    let count = PRESSES.load(Relaxed);
    if count > 0 && now.saturating_sub(before) < APART {
        return Some("");
    }
    PRESSES.store(count + 1, Relaxed);
    TOLD.get(count).copied()
}
fn now() -> u64 {
    SINCE.get().map_or(0, |t| t.elapsed().as_millis() as u64)
}

/// As long as it lives, Ctrl+C ends the program only when it is meant.
pub struct Stay(native::Before);
impl Stay {
    pub fn begin() -> Self {
        SINCE.get_or_init(Instant::now);
        PRESSES.store(0, Relaxed);
        Self(native::begin())
    }
}
impl Drop for Stay {
    fn drop(&mut self) {
        native::end(self.0)
    }
}

#[cfg(unix)]
mod native {
    use std::ffi::c_void;
    /// The handler that was there. A program that is started gets the default one by itself.
    pub type Before = usize;
    const SIGINT: i32 = 2;
    const DEFAULT: usize = 0;
    unsafe extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
        fn raise(sig: i32) -> i32;
        fn write(fd: i32, data: *const c_void, n: usize) -> isize;
    }
    extern "C" fn pressed(_: i32) {
        // SAFETY: all three may be called while a signal is handled, and the text is static.
        unsafe {
            match super::press(super::now()) {
                Some(told) => drop(write(2, told.as_ptr().cast(), told.len())),
                None => {
                    signal(SIGINT, DEFAULT);
                    raise(SIGINT);
                }
            }
        }
    }
    pub fn begin() -> Before {
        // SAFETY: the handler has the form that signal() asks for and lives for ever.
        unsafe { signal(SIGINT, pressed as extern "C" fn(i32) as usize) }
    }
    pub fn end(before: Before) {
        // SAFETY: it is what signal() has returned, or its sign of an error, which it refuses.
        unsafe {
            signal(SIGINT, before);
        }
    }
}
#[cfg(windows)]
mod native {
    use std::io::Write;
    /// Nothing has to be put back.
    #[derive(Clone, Copy)]
    pub struct Before;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }
    /// Windows calls it in a thread of its own. Zero leaves the event to Windows, which then
    /// ends the program.
    unsafe extern "system" fn pressed(event: u32) -> i32 {
        const CTRL_C: u32 = 0;
        let told = (event == CTRL_C).then(|| super::press(super::now()));
        let Some(Some(told)) = told else {
            return 0;
        };
        let _ = std::io::stderr().write_all(told.as_bytes());
        1
    }
    pub fn begin() -> Before {
        // SAFETY: the handler has the form that Windows asks for and lives for ever.
        unsafe {
            SetConsoleCtrlHandler(Some(pressed), 1);
        }
        Before
    }
    pub fn end(_: Before) {
        // SAFETY: it takes away what begin() has added.
        unsafe {
            SetConsoleCtrlHandler(Some(pressed), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_c_ends_the_program_only_when_it_is_pressed_on_purpose() {
        // A held key and a double press are one.
        for (at, told) in [
            (5000, Some(TOLD[0])),
            (5030, Some("")),
            (5060, Some("")),
            (5400, Some(TOLD[1])),
            (5500, Some("")),
            (9000, None),
        ] {
            assert_eq!(press(at), told, "{at}");
        }
    }
}
