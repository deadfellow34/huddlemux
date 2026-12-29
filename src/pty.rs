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
        fs::OpenOptions,
        io::Read,
        os::fd::{FromRawFd, OwnedFd, RawFd},
        process::{Command, Stdio},
        sync::Mutex,
        time::{Duration, Instant},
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

    /// Runs a short-lived command attached to a real POSIX PTY and captures its output.
    pub fn run_in_pty(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
        let (master_raw, slave_path) = open_pair()?;
        // SAFETY: `master_raw` is a newly opened owned fd.
        let master_fd = unsafe { OwnedFd::from_raw_fd(master_raw) };
        let slave_in = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&slave_path)
            .map_err(|e| format!("PTY açılamadı: {e}"))?;
        let slave_out = slave_in
            .try_clone()
            .map_err(|e| format!("PTY kopyalanamadı: {e}"))?;
        let slave_err = slave_in
            .try_clone()
            .map_err(|e| format!("PTY kopyalanamadı: {e}"))?;

        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::from(slave_in))
            .stdout(Stdio::from(slave_out))
            .stderr(Stdio::from(slave_err))
            .spawn()
            .map_err(|e| format!("Komut başlatılamadı: {e}"))?;

        let mut master = std::fs::File::from(master_fd);
        let reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match master.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    Err(_) => break,
                }
            }
            buf
        });

        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if start.elapsed() < timeout => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("PTY komutu zaman aşımına uğradı.".into());
                }
                Err(e) => return Err(format!("PTY komutu izlenemedi: {e}")),
            }
        }
        let buf = reader.join().unwrap_or_default();
        Ok(String::from_utf8_lossy(&buf).into_owned())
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
        unix::run_in_pty(program, args, timeout)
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
