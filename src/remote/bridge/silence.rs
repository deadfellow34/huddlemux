//! The way of the requests from the window. When the computer of the window has another network
//! or sleeps, `sshd` hears nothing of it for hours, and as long this program would hold the
//! chats. So a window says how long it is silent at most, and lets hear of itself by then.
//! After that the line has ended for this program, as if it had been closed. Only an answer
//! that is at work there without the user is still finished: it would be lost otherwise, and
//! a computer that slept for ten minutes goes on with the same line.
use super::Value;
use std::{
    io::{self, BufRead, Read},
    sync::mpsc::{self, RecvTimeoutError::Timeout},
    thread,
    time::{Duration, Instant},
};

/// In the answer to hello: this program takes the request `alive`, which does nothing.
pub const FEATURE: &str = "alive-v1";
/// The name of that request, and in hello the seconds after which the window is gone.
pub const ALIVE: &str = "alive";
/// So long an answer is finished for a silent window. One that hangs may not hold its chat
/// for ever.
const LONGEST: Duration = Duration::from_secs(6 * 60 * 60);

/// What the window has promised. An older one promises nothing.
pub(super) fn promised(hello: &Value<'_>) -> Option<Duration> {
    let seconds = hello[ALIVE].number::<u64>().filter(|n| *n > 0)?;
    Some(Duration::from_secs(seconds))
}

pub(super) struct Line {
    parts: mpsc::Receiver<io::Result<Vec<u8>>>,
    part: Vec<u8>,
    /// So much of the part was read.
    at: usize,
}
impl Line {
    /// Reads in a thread of its own, because nothing ends the wait for a pipe that stays open.
    pub fn of(mut input: impl Read + Send + 'static) -> Self {
        let (send, parts) = mpsc::sync_channel(4);
        thread::spawn(move || {
            loop {
                let mut part = vec![0; 64 * 1024];
                let part = match input.read(&mut part) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    read => read.map(|n| {
                        part.truncate(n);
                        part
                    }),
                };
                let last = part.as_ref().map_or(true, Vec::is_empty);
                if send.send(part).is_err() || last {
                    return;
                }
            }
        });
        Self {
            parts,
            part: Vec::new(),
            at: 0,
        }
    }
    /// The line for one request. It ends when nothing comes for `most` while nothing is at
    /// work. None: it never ends by itself.
    pub fn within<'a>(
        &'a mut self,
        most: Option<Duration>,
        at_work: &'a dyn Fn() -> bool,
    ) -> Within<'a> {
        Within {
            line: self,
            most,
            at_work,
        }
    }
}
pub(super) struct Within<'a> {
    line: &'a mut Line,
    most: Option<Duration>,
    at_work: &'a dyn Fn() -> bool,
}
impl Within<'_> {
    /// None at the end of the line.
    fn next(&self) -> Option<io::Result<Vec<u8>>> {
        let parts = &self.line.parts;
        let Some(most) = self.most else {
            return parts.recv().ok();
        };
        let since = Instant::now();
        loop {
            match parts.recv_timeout(most) {
                Err(Timeout) if since.elapsed() < LONGEST && (self.at_work)() => (),
                part => return part.ok(),
            }
        }
    }
}
impl BufRead for Within<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.line.at >= self.line.part.len() {
            self.line.part = self.next().transpose()?.unwrap_or_default();
            self.line.at = 0
        }
        Ok(&self.line.part[self.line.at..])
    }
    fn consume(&mut self, n: usize) {
        self.line.at += n
    }
}
impl Read for Within<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let n = self.fill_buf()?.read(into)?;
        self.consume(n);
        Ok(n)
    }
}
