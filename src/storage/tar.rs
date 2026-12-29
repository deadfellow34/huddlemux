//! Several files in one, as `tar` writes them: the log of a chat and what lies beside it.
//! Whoever wants to can open a pack with the programs of the system.
use std::io::{self, Read, Write};

const BLOCK: usize = 512;
/// The names of a pack are ours, and no longer than the format takes.
const NAME: usize = 100;
const FRONT: usize = 155;
/// Eleven digits to the base of eight.
const LARGEST: u64 = 0o77_777_777_777;

fn odd(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.to_owned())
}
/// A name that stays inside the folder it is opened in, on every system.
pub fn plain(name: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && !part.starts_with(' ')
            && !part.ends_with(['.', ' '])
            && !part.contains(['\\', ':', '\0'])
            && !part.chars().any(char::is_control)
    };
    !name.is_empty() && name.split('/').all(part)
}
/// A long name stands in two places, cut at a slash.
fn halves(name: &str) -> Option<(&str, &str)> {
    if name.len() <= NAME {
        return Some(("", name));
    }
    name.match_indices('/')
        .map(|(at, _)| (&name[..at], &name[at + 1..]))
        .find(|(front, rest)| front.len() <= FRONT && rest.len() <= NAME)
}
fn head(name: &str, len: u64, at: u64) -> io::Result<[u8; BLOCK]> {
    let halves = halves(name).filter(|_| plain(name) && len <= LARGEST);
    let (front, rest) = halves.ok_or_else(|| odd("Dosya adı veya boyutu pakete sığmıyor."))?;
    let mut head = [0; BLOCK];
    let mut put =
        |at: usize, text: &str| head[at..at + text.len()].copy_from_slice(text.as_bytes());
    put(0, rest);
    put(100, "0000600\0");
    put(108, "0000000\0");
    put(116, "0000000\0");
    put(124, &format!("{len:011o}\0"));
    put(136, &format!("{:011o}\0", at.min(LARGEST)));
    put(148, "        ");
    put(156, "0");
    put(257, "ustar\x0000");
    put(345, front);
    let sum = sum(&head);
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    Ok(head)
}
/// The sum of a head, with blanks in place of the sum itself.
fn sum(head: &[u8; BLOCK]) -> u32 {
    let bytes = head.iter().enumerate();
    let bytes = bytes.map(|(i, b)| if (148..156).contains(&i) { b' ' } else { *b });
    bytes.map(u32::from).sum()
}
fn padding(len: u64) -> usize {
    (BLOCK - (len % BLOCK as u64) as usize) % BLOCK
}

pub struct Writer<W: Write>(W);
impl<W: Write> Writer<W> {
    pub fn new(out: W) -> Self {
        Self(out)
    }
    /// Adds a file with exactly so many bytes. One that has become shorter is an error, and
    /// what was added to it meanwhile stays out.
    pub fn add(&mut self, name: &str, len: u64, at: u64, from: &mut dyn Read) -> io::Result<()> {
        self.0.write_all(&head(name, len, at)?)?;
        if io::copy(&mut from.take(len), &mut self.0)? != len {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.0.write_all(&[0; BLOCK][..padding(len)])
    }
    pub fn finish(mut self) -> io::Result<W> {
        self.0.write_all(&[0; 2 * BLOCK])?;
        Ok(self.0)
    }
}

/// A file in a pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub len: u64,
    /// When it was written last, in Unix seconds.
    pub at: u64,
}
/// Reads one file after the other. The bytes of the last one come from `Read`.
pub struct Reader<R: Read> {
    input: R,
    left: u64,
    skip: usize,
}
impl<R: Read> Reader<R> {
    pub fn new(input: R) -> Self {
        Self {
            input,
            left: 0,
            skip: 0,
        }
    }
    /// The next file. What is left of the one before is passed over.
    pub fn file(&mut self) -> io::Result<Option<Item>> {
        let rest = self.left + self.skip as u64;
        if io::copy(&mut self.input.by_ref().take(rest), &mut io::sink())? != rest {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        (self.left, self.skip) = (0, 0);
        let mut head = [0; BLOCK];
        self.input.read_exact(&mut head)?;
        if head == [0; BLOCK] {
            // To its end, where the sum of the pack is compared.
            io::copy(&mut self.input, &mut io::sink())?;
            return Ok(None);
        }
        let item = item(&head).ok_or_else(|| odd("Paketteki bir dosyanın bilgisi bozuk."))?;
        (self.left, self.skip) = (item.len, padding(item.len));
        Ok(Some(item))
    }
}
impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 || buf.is_empty() {
            return Ok(0);
        }
        let most = buf
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.input.read(&mut buf[..most])?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= n as u64;
        Ok(n)
    }
}
fn item(head: &[u8; BLOCK]) -> Option<Item> {
    let text = |at: usize, most: usize| {
        let field = &head[at..at + most];
        let end = field.iter().position(|b| *b == 0).unwrap_or(most);
        std::str::from_utf8(&field[..end]).ok()
    };
    let number = |at: usize, most: usize| {
        let text = text(at, most)?.trim_matches(' ');
        u64::from_str_radix(text, 8).ok()
    };
    if number(148, 8)? != u64::from(sum(head)) || head[156] != b'0' {
        return None;
    }
    let (front, rest) = (text(345, FRONT)?, text(0, NAME)?);
    let name = match front {
        "" => rest.to_owned(),
        front => format!("{front}/{rest}"),
    };
    plain(&name).then_some(Item {
        name,
        len: number(124, 12)?,
        at: number(136, 12)?,
    })
}
