//! Terminal controls. No stty, shell, or terminal library needed.
use std::io::{self, Read, Write};
#[cfg(any(windows, test))]
mod ahead;
#[cfg(any(windows, test))]
mod keys;
mod stay;
pub use stay::Stay;

#[cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_env = "gnu", target_env = "musl"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
mod native {
    use std::{ffi::c_int, io};

    #[cfg(target_env = "musl")]
    type Request = c_int;
    #[cfg(not(target_env = "musl"))]
    type Request = std::ffi::c_ulong;
    #[cfg(target_os = "macos")]
    type Flag = std::ffi::c_ulong;
    #[cfg(target_os = "linux")]
    type Flag = u32;
    #[cfg(target_os = "macos")]
    const SPEC: (usize, usize, usize, Request) = (20, 16, 17, 0x40087468);
    #[cfg(target_os = "linux")]
    const SPEC: (usize, usize, usize, Request) = (32, 6, 5, 0x5413);

    // Darwin termios, and the glibc/musl layout for Linux x86-64 and arm64.
    #[derive(Default, Clone, Copy)]
    #[repr(C)]
    struct Termios {
        flags: [Flag; 4],
        #[cfg(target_os = "linux")]
        line: u8,
        cc: [u8; SPEC.0],
        speeds: [Flag; 2],
    }
    #[cfg(target_os = "linux")]
    const _: () = assert!(size_of::<Termios>() == 60 && std::mem::offset_of!(Termios, cc) == 17);

    unsafe extern "C" {
        fn tcgetattr(fd: c_int, out: *mut Termios) -> c_int;
        fn tcsetattr(fd: c_int, when: c_int, mode: *const Termios) -> c_int;
        fn cfmakeraw(mode: *mut Termios);
        fn ioctl(fd: c_int, request: Request, ...) -> c_int;
    }
    pub struct Guard(Termios);
    impl Guard {
        pub fn open() -> io::Result<Self> {
            Self::mode(false)
        }
        pub fn streaming() -> io::Result<Self> {
            Self::mode(true)
        }
        fn mode(streaming: bool) -> io::Result<Self> {
            let mut orig = Termios::default();
            // SAFETY: stdin is borrowed and orig is writable with the platform's termios layout.
            if unsafe { tcgetattr(0, &mut orig) } != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = orig;
            // SAFETY: raw is a private, initialized copy of the returned settings.
            unsafe { cfmakeraw(&mut raw) }
            raw.cc[SPEC.1] = 0; // VMIN
            raw.cc[SPEC.2] = if streaming { 0 } else { 2 }; // VTIME, tenths of a second
            if streaming {
                raw.flags[1] = orig.flags[1];
            } // keep output newline processing
            // SAFETY: tcsetattr reads raw only during this call. TCSANOW is zero.
            if unsafe { tcsetattr(0, 0, &raw) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(orig))
        }
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: the original settings were saved from this terminal on entry.
            unsafe {
                tcsetattr(0, 0, &self.0);
            }
        }
    }
    pub fn size() -> (usize, usize) {
        let mut dimensions = [0_u16; 4];
        // SAFETY: winsize is four consecutive unsigned shorts on the supported OSes.
        if unsafe { ioctl(1, SPEC.3, dimensions.as_mut_ptr()) } == 0
            && dimensions[0] > 0
            && dimensions[1] > 0
        {
            return (
                usize::from(dimensions[1]).min(500),
                usize::from(dimensions[0]).min(200),
            );
        }
        (88, 24)
    }
}

#[cfg(windows)]
#[path = "terminal/windows.rs"]
mod native;
#[cfg(windows)]
pub use native::{discard_pending, input, row};
#[cfg(not(windows))]
pub fn input(_: bool) -> impl io::BufRead {
    io::stdin().lock()
}
/// Where the cursor stands is told by Windows only.
#[cfg(not(windows))]
pub fn row() -> Option<usize> {
    None
}

#[cfg(not(any(
    windows,
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_env = "gnu", target_env = "musl"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
mod native {
    pub struct Guard;
    impl Guard {
        pub fn streaming() -> std::io::Result<Self> {
            Self::open()
        }
        pub fn open() -> std::io::Result<Self> {
            Err(std::io::Error::other(
                "Canlı panel bu platformda desteklenmiyor. huddlemux list ve huddlemux resume kullan.",
            ))
        }
    }
    pub fn size() -> (usize, usize) {
        (80, 24)
    }
}
pub use native::{Guard, size};
pub struct Screen {
    _mode: native::Guard,
    previous: Vec<String>,
    size: (usize, usize),
}
fn send(data: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(data.as_bytes())?;
    stdout.flush()
}
impl Screen {
    pub fn open() -> io::Result<Self> {
        let screen = Self {
            _mode: native::Guard::open()?,
            previous: vec![],
            size: (0, 0),
        };
        send(
            "\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[?2004h\x1b[2J\x1b[H  HUDDLEMUX   ·   Oturumlar okunuyor…",
        )?;
        Ok(screen)
    }
    pub fn paint(&mut self, lines: &[String]) -> io::Result<()> {
        use std::fmt::Write as _;
        let next = size();
        let mut frame = String::new();
        if self.size == next && self.previous.len() == lines.len() {
            for (i, (old, new)) in self.previous.iter().zip(lines).enumerate() {
                if old != new {
                    let _ = write!(frame, "\x1b[{};1H{new}\x1b[K", i + 1);
                }
            }
        } else {
            frame.push_str("\x1b[H");
            frame.push_str(&lines.join("\x1b[K\r\n"));
            frame.push_str("\x1b[K\x1b[J");
        }
        if !frame.is_empty() {
            send(&frame)?;
            lines.clone_into(&mut self.previous);
            self.size = next;
        }
        Ok(())
    }
    pub fn input(&self) -> io::Result<Vec<u8>> {
        let mut data = [0; 4096];
        match input(false).read(&mut data) {
            Ok(n) => Ok(data[..n].to_vec()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        if std::env::var_os("NO_COLOR").is_none() {
            let _ = send("\x1b[0m");
        }
        let _ = send("\x1b[?2004l\x1b[?7h\x1b[?25h\x1b[?1049l");
    }
}
