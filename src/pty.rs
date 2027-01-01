//! Lightweight POSIX PTY helper for interactive terminal sessions (macOS / Linux)
//! with safe fallback on non-Unix targets.

#[cfg(unix)]
mod session;
#[cfg(unix)]
pub use session::Session;

#[cfg(unix)]
mod unix {
    use std::{
        ffi::{CStr, c_char},
        os::fd::RawFd,
        sync::Mutex,
    };

    unsafe extern "C" {
        fn posix_openpt(flags: i32) -> i32;
        fn grantpt(fd: i32) -> i32;
        fn unlockpt(fd: i32) -> i32;
        fn ptsname(fd: i32) -> *const c_char;
        fn close(fd: i32) -> i32;
    }

    const O_RDWR: i32 = 2;
    #[cfg(target_os = "macos")]
    const O_NOCTTY: i32 = 0x20000;
    #[cfg(not(target_os = "macos"))]
    const O_NOCTTY: i32 = 0x100;
    #[cfg(target_os = "macos")]
    const O_CLOEXEC: i32 = 0x100_0000;
    #[cfg(not(target_os = "macos"))]
    const O_CLOEXEC: i32 = 0x8_0000;
    /// `ptsname` answers every caller in the same place.
    static ONE: Mutex<()> = Mutex::new(());

    /// Opens and unlocks a POSIX pseudo-terminal master fd and returns `(master, slave_path)`.
    pub fn open_pair() -> Result<(RawFd, String), String> {
        let _one = ONE.lock().unwrap_or_else(|broken| broken.into_inner());
        // A program that is started elsewhere meanwhile must not hold this end: nobody would
        // ever hear that it was closed.
        // SAFETY: POSIX standard PTY allocation calls; invalid fd and null pointer checked.
        let fd = unsafe { posix_openpt(O_RDWR | O_NOCTTY | O_CLOEXEC) };
        if fd < 0 {
            return Err("PTY açılamadı.".into());
        }
        let ok = unsafe { grantpt(fd) == 0 && unlockpt(fd) == 0 };
        if !ok {
            unsafe { close(fd) };
            return Err("PTY hazırlanamadı.".into());
        }
        let name_ptr = unsafe { ptsname(fd) };
        if name_ptr.is_null() {
            unsafe { close(fd) };
            return Err("PTY aygıt yolu okunamadı.".into());
        }
        let path = unsafe { CStr::from_ptr(name_ptr) }
            .to_string_lossy()
            .into_owned();
        Ok((fd, path))
    }

    pub fn close_fd(fd: RawFd) {
        // SAFETY: caller owns `fd`.
        unsafe {
            close(fd);
        }
    }
}

/// Whether this platform supports native POSIX PTY allocation.
pub fn available() -> bool {
    #[cfg(unix)]
    {
        match unix::open_pair() {
            Ok((fd, _)) => {
                unix::close_fd(fd);
                true
            }
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Runs a command attached to a real POSIX PTY (Unix) and returns its output.
pub fn run_in_pty(
    program: &str,
    args: &[&str],
    timeout: std::time::Duration,
) -> Result<String, String> {
    #[cfg(unix)]
    {
        Session::capture(program, args, timeout)
    }
    #[cfg(not(unix))]
    {
        let _ = (program, args, timeout);
        Err("Bu sistemde doğrudan POSIX PTY desteklenmiyor.".into())
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::time::Duration;

    #[cfg(unix)]
    #[test]
    fn a_descendant_with_the_slave_open_does_not_hold_the_capture_forever() {
        let start = std::time::Instant::now();
        let result = super::run_in_pty(
            "/bin/sh",
            &["-c", "/bin/sleep 4 & printf done"],
            Duration::from_millis(1400),
        );
        assert!(start.elapsed() < Duration::from_secs(3), "{result:?}");
        assert!(result.unwrap().contains("done"));
    }

    #[cfg(unix)]
    #[test]
    fn a_timed_out_capture_still_releases_the_terminal() {
        let result = super::run_in_pty("/bin/sleep", &["4"], Duration::from_millis(100));
        assert!(result.unwrap_err().contains("zaman aşımına"));
        assert!(super::available());
    }

    #[cfg(unix)]
    #[test]
    fn no_other_program_gets_the_end_of_the_terminal() {
        unsafe extern "C" {
            fn fcntl(fd: i32, what: i32, ...) -> i32;
        }
        const F_GETFD: i32 = 1;
        const FD_CLOEXEC: i32 = 1;
        let (fd, _) = super::unix::open_pair().unwrap();
        // SAFETY: the descriptor is open and only its flags are read.
        let flags = unsafe { fcntl(fd, F_GETFD) };
        super::unix::close_fd(fd);
        assert_eq!(flags & FD_CLOEXEC, FD_CLOEXEC);
    }
    #[test]
    fn pty_probe_and_real_tty_execution() {
        let ok = super::available();
        #[cfg(unix)]
        {
            assert!(ok, "POSIX PTY should be available on Unix");
            let out = super::run_in_pty("/usr/bin/tty", &[], Duration::from_secs(3)).unwrap();
            assert!(
                out.contains("/dev/"),
                "expected real tty device path, got: {out:?}"
            );
        }
        #[cfg(not(unix))]
        assert!(!ok);
    }
}
