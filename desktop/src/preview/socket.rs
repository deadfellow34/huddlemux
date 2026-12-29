//! A WebSocket to the browser that Huddlemux has started itself, on this computer. Only
//! what the DevTools protocol needs of RFC 6455: text in both directions, no extensions.
use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    io::{self, BufReader, Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::Duration,
};

/// A picture of a large page is a few megabytes. Nothing the browser says is longer.
const MOST: usize = 96 * 1024 * 1024;
/// The answer to the first request is a few lines.
const HEAD: usize = 16 * 1024;

const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

#[derive(Debug, PartialEq)]
pub enum Said {
    Text(String),
    /// Wants these bytes back.
    Ping(Vec<u8>),
    Closed,
}
pub struct Ear<R>(R);
pub struct Mouth<W>(W);

fn wrong(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}
/// The protocol wants every frame scrambled with another key. It keeps no secret.
fn key() -> [u8; 4] {
    let mut dice = RandomState::new().build_hasher();
    dice.write_u8(1);
    (dice.finish() as u32).to_be_bytes()
}
impl<W: Write> Mouth<W> {
    pub fn text(&mut self, words: &str) -> io::Result<()> {
        self.frame(TEXT, words.as_bytes())
    }
    pub fn pong(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.frame(PONG, bytes)
    }
    fn frame(&mut self, kind: u8, bytes: &[u8]) -> io::Result<()> {
        const MASKED: u8 = 0x80;
        let mut out = Vec::with_capacity(bytes.len() + 14);
        out.push(0x80 | kind);
        match bytes.len() {
            n @ 0..=125 => out.push(MASKED | n as u8),
            n @ 126..=0xffff => {
                out.push(MASKED | 126);
                out.extend((n as u16).to_be_bytes())
            }
            n => {
                out.push(MASKED | 127);
                out.extend((n as u64).to_be_bytes())
            }
        }
        let key = key();
        out.extend(key);
        out.extend(bytes.iter().zip(key.iter().cycle()).map(|(b, k)| b ^ k));
        self.0.write_all(&out)?;
        self.0.flush()
    }
}
impl<R: Read> Ear<R> {
    fn bytes<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.0.read_exact(&mut bytes)?;
        Ok(bytes)
    }
    /// One frame: whether it is the last of its message, its kind and what it holds.
    fn frame(&mut self, room: usize) -> io::Result<(bool, u8, Vec<u8>)> {
        let [first, second] = self.bytes()?;
        if first & 0x70 != 0 {
            return Err(wrong("an extension nobody asked for"));
        }
        if second & 0x80 != 0 {
            return Err(wrong("only a client scrambles"));
        }
        let kind = first & 0x0f;
        let size = match second & 0x7f {
            126 => u16::from_be_bytes(self.bytes()?).into(),
            127 => u64::from_be_bytes(self.bytes()?),
            n => n.into(),
        };
        let size = usize::try_from(size).ok().filter(|n| *n <= room);
        let size = size.ok_or_else(|| wrong("too long"))?;
        if kind >= CLOSE && (size > 125 || first & 0x80 == 0) {
            return Err(wrong("a broken control frame"));
        }
        // Grows with what really comes, whatever the head claims.
        let mut bytes = Vec::with_capacity(size.min(64 * 1024));
        (&mut self.0).take(size as u64).read_to_end(&mut bytes)?;
        match bytes.len() == size {
            true => Ok((first & 0x80 != 0, kind, bytes)),
            false => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
    /// The next message. Its parts are put together.
    pub fn next(&mut self) -> io::Result<Said> {
        let mut whole: Option<Vec<u8>> = None;
        loop {
            let held = whole.as_ref().map_or(0, Vec::len);
            let (last, kind, bytes) = self.frame(MOST - held)?;
            match (kind, &mut whole) {
                (CLOSE, _) => return Ok(Said::Closed),
                // One between the parts of a message is rare, and nobody needs an answer then.
                (PING, None) => return Ok(Said::Ping(bytes)),
                (PING | PONG, _) => continue,
                (TEXT, None) => whole = Some(bytes),
                (0, Some(whole)) => whole.extend(bytes),
                (BINARY, None) => return Err(wrong("the protocol is text")),
                _ => return Err(wrong("a part in the wrong place")),
            }
            if last {
                let text = String::from_utf8(whole.take().unwrap_or_default());
                return text.map(Said::Text).map_err(|_| wrong("no text"));
            }
        }
    }
}
/// Reads the answer to the first request up to its empty line.
fn agreed(ear: &mut impl Read) -> io::Result<()> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= HEAD {
            return Err(wrong("a very long head"));
        }
        let mut byte = [0];
        ear.read_exact(&mut byte)?;
        head.push(byte[0])
    }
    match head.starts_with(b"HTTP/1.1 101 ") {
        true => Ok(()),
        false => Err(wrong("the browser said no")),
    }
}
/// A web page cannot do the same: the browser refuses everybody who names an origin.
pub fn connect(port: u16, path: &str) -> io::Result<(Ear<BufReader<TcpStream>>, Mouth<TcpStream>)> {
    let place = (Ipv4Addr::LOCALHOST, port).into();
    let mut stream = TcpStream::connect_timeout(&place, Duration::from_secs(3))?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut sign = String::new();
    let nonce: Vec<u8> = (0..4).flat_map(|_| key()).collect();
    huddlemux_core::picture::encode(&nonce, &mut sign);
    let ask = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {sign}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(ask.as_bytes())?;
    let mut ear = BufReader::with_capacity(256 * 1024, stream.try_clone()?);
    agreed(&mut ear)?;
    // From now on it is quiet for as long as nothing happens on the page.
    stream.set_read_timeout(None)?;
    Ok((Ear(ear), Mouth(stream)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(bytes: &[u8]) -> io::Result<Said> {
        Ear(bytes).next()
    }
    /// What the other side sends: the same, without a key.
    fn plain(first: u8, bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![first];
        match bytes.len() {
            n @ 0..=125 => out.push(n as u8),
            n @ 126..=0xffff => {
                out.push(126);
                out.extend((n as u16).to_be_bytes())
            }
            n => {
                out.push(127);
                out.extend((n as u64).to_be_bytes())
            }
        }
        out.extend(bytes);
        out
    }

    #[test]
    fn a_frame_is_written_as_the_standard_says() {
        for words in ["Hello", &"ş".repeat(200), &"a".repeat(70_000)] {
            let mut out = Vec::new();
            Mouth(&mut out).text(words).unwrap();
            assert_eq!(out[0], 0x81);
            let (size, at) = match out[1] & 0x7f {
                126 => (u16::from_be_bytes([out[2], out[3]]) as usize, 4),
                127 => (
                    u64::from_be_bytes(out[2..10].try_into().unwrap()) as usize,
                    10,
                ),
                n => (n as usize, 2),
            };
            assert!(out[1] & 0x80 != 0 && size == words.len());
            let key = &out[at..at + 4];
            let bytes = out[at + 4..].iter().zip(key.iter().cycle());
            let back: Vec<u8> = bytes.map(|(b, k)| b ^ k).collect();
            assert_eq!(back, words.as_bytes());
        }
    }

    #[test]
    fn messages_of_every_length_are_read() {
        for words in [
            String::new(),
            "Hello".into(),
            "ğ".repeat(300),
            "x".repeat(80_000),
        ] {
            let said = heard(&plain(0x81, words.as_bytes())).unwrap();
            assert_eq!(said, Said::Text(words));
        }
    }

    #[test]
    fn parts_are_put_together_around_a_ping() {
        let mut bytes = plain(0x01, "Mer".as_bytes());
        bytes.extend(plain(0x89, b"?"));
        bytes.extend(plain(0x00, "ha".as_bytes()));
        bytes.extend(plain(0x80, "ba".as_bytes()));
        bytes.extend(plain(0x89, b"!"));
        bytes.extend(plain(0x88, b""));
        let mut ear = Ear(&bytes[..]);
        assert_eq!(ear.next().unwrap(), Said::Text("Merhaba".into()));
        assert_eq!(ear.next().unwrap(), Said::Ping(b"!".into()));
        assert_eq!(ear.next().unwrap(), Said::Closed);
        assert!(ear.next().is_err());
    }

    #[test]
    fn what_is_broken_ends_the_connection() {
        let mut long = vec![0x81, 127];
        long.extend(u64::MAX.to_be_bytes());
        let cut = &plain(0x81, b"Hello")[..4];
        let masked = [0x81, 0x81, 1, 2, 3, 4, 5];
        for bytes in [
            &long[..],
            cut,
            &masked,
            &plain(0xc1, b"x"),
            &plain(0x80, b"x"),
            &plain(0x82, b"x"),
            &plain(0x81, &[0xff, 0xfe]),
            &plain(0x89, &[0; 126]),
        ] {
            assert!(heard(bytes).is_err(), "{:?}", &bytes[..2]);
        }
    }

    #[test]
    fn only_a_yes_opens_it() {
        assert!(agreed(&mut &b"HTTP/1.1 101 Switching\r\nUpgrade: websocket\r\n\r\n"[..]).is_ok());
        assert!(agreed(&mut &b"HTTP/1.1 403 Forbidden\r\n\r\n"[..]).is_err());
        assert!(agreed(&mut &b"HTTP/1.1 101 Switching\r\n"[..]).is_err());
        let long = [b'a'; HEAD + 10];
        assert!(agreed(&mut &long[..]).is_err());
    }
}
