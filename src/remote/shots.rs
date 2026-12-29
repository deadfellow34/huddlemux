//! The answer to `POST /picture`: the bytes of one picture of a message, and nothing that a
//! browser could take for a page.
use super::sessions::Shot;
use std::{
    io::{self, Write},
    net::TcpStream,
    sync::atomic::{AtomicUsize, Ordering},
};

/// The first line of the request. It needs the code just as every other question does.
pub(super) const ASKED: &str = "POST /picture HTTP/1.1";

/// So many pictures are read and sent at a time. Each takes a part of a log and the whole
/// picture into the memory, and a page asks for one after the other.
const MOST: usize = 2;
#[derive(Default)]
pub(super) struct Turns(AtomicUsize);
/// The right to one picture. It ends when this goes.
pub(super) struct Turn<'a>(&'a AtomicUsize);
impl Turns {
    /// None while others have them all.
    pub(super) fn take(&self) -> Option<Turn<'_>> {
        let before = self.0.fetch_add(1, Ordering::AcqRel);
        // One too many gives its place back at once.
        let turn = Turn(&self.0);
        (before < MOST).then_some(turn)
    }
}
impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) fn send(s: &mut TcpStream, (kind, bytes): Shot) -> io::Result<()> {
    write!(
        s,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: {kind}\r\nConnection: close\r\nCache-Control: no-store\r\nPragma: no-cache\r\nContent-Security-Policy: default-src 'none'; sandbox; frame-ancestors 'none'\r\nX-Frame-Options: DENY\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\n\r\n",
        bytes.len()
    )?;
    s.write_all(&bytes)
}
