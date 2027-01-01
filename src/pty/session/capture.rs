//! Short commands use the same session cleanup as the interactive console.
use super::Session;
use std::{
    io::{self, Read},
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn failed(e: io::Error) -> String {
    format!("PTY komutu izlenemedi: {e}")
}

impl Session {
    pub(in crate::pty) fn capture(
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<String, String> {
        let mut command = Command::new(program);
        command.args(args);
        let Self { master, process } = Self::spawn(command, 80, 24, true)?;
        thread::scope(|scope| {
            let waiter = thread::Builder::new().spawn_scoped(scope, || process.wait_checked());
            let waiter = match waiter {
                Ok(waiter) => waiter,
                Err(e) => {
                    drop(master);
                    process.end();
                    process.wait_checked().map_err(failed)?;
                    return Err(failed(e));
                }
            };
            let result = Self::read_until(&master, timeout, || waiter.is_finished());
            // On macOS a child can be stuck flushing the terminal on exit.
            // Closing the master also releases it if reading timed out.
            drop(master);
            if result.is_err() {
                process.end();
            }
            let status = waiter
                .join()
                .map_err(|_| failed(io::ErrorKind::Other.into()))?;
            let text = result?;
            status.map_err(failed)?;
            Ok(text)
        })
    }

    fn read_until(
        mut reader: impl Read,
        timeout: Duration,
        ended: impl Fn() -> bool,
    ) -> Result<String, String> {
        let start = Instant::now();
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        let mut drain = None;
        loop {
            // The final sleep may end at the deadline after the child has
            // already finished. Give its queued output one bounded drain.
            let last = ended();
            if start.elapsed() >= timeout
                && (!last || drain.get_or_insert_with(Instant::now).elapsed() >= super::LOOK)
            {
                return Err("PTY komutu zaman aşımına uğradı.".into());
            }
            // Read once more after observing the exit to drain the final
            // bytes. A descendant outside the session may still hold a slave.
            match reader.read(&mut buf) {
                Ok(0) => {}
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    continue;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                // A closed PTY slave also reports EIO on Linux.
                Err(e) if e.raw_os_error() == Some(5) => {}
                Err(e) => return Err(failed(e)),
            }
            if last {
                return Ok(String::from_utf8_lossy(&bytes).into_owned());
            }
            thread::sleep(super::LOOK.min(timeout.saturating_sub(start.elapsed())));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_command_can_drain_its_last_line_at_the_deadline() {
        let text = Session::read_until(&b"last"[..], Duration::ZERO, || true).unwrap();
        assert_eq!(text, "last");
    }

    #[test]
    fn a_timeout_with_a_full_terminal_releases_the_child() {
        let start = Instant::now();
        let result = Session::capture(
            "/bin/sh",
            &["-c", "while :; do printf 'still writing\\n'; done"],
            Duration::from_millis(50),
        );
        assert!(result.unwrap_err().contains("zaman aşımına"));
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
