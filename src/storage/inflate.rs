//! Opens what `gzip` has packed, piece by piece, so that a long log never has to fit into
//! the memory. A pack that is damaged says so, and never gives wrong bytes as good ones.
use super::gzip::WINDOW;
use std::io::{self, Read};

/// The first length or distance of each code, and how many bits follow it.
pub(super) const LENGTHS: [(u16, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];
pub(super) const DISTANCES: [(u16, u8); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];
/// In this order stand the lengths of the code for the lengths.
pub(super) const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
/// So much is opened at a time.
const STEP: usize = 64 * 1024;

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Sıkıştırılmış dosya bozuk.")
}

const fn table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1
        }
        table[n] = c;
        n += 1
    }
    table
}
static CRC: [u32; 256] = table();
/// The sum that stands at the end of each pack.
pub(super) struct Crc(u32);
impl Default for Crc {
    fn default() -> Self {
        Self(u32::MAX)
    }
}
impl Crc {
    pub fn add(&mut self, bytes: &[u8]) {
        self.0 = bytes.iter().fold(self.0, |sum, byte| {
            CRC[usize::from(sum as u8 ^ byte)] ^ (sum >> 8)
        })
    }
    pub fn sum(&self) -> u32 {
        !self.0
    }
}

struct Tree {
    /// For the next bits: a word and its length. 0 where no word begins like this.
    words: Vec<u16>,
    bits: u32,
}
impl Tree {
    fn new(lengths: &[u8]) -> io::Result<Self> {
        let bits = lengths.iter().copied().max().unwrap_or(0).max(1);
        let mut words = vec![0; 1 << bits];
        let mut word = 0usize;
        for len in 1..=bits {
            for (at, _) in lengths.iter().enumerate().filter(|(_, l)| **l == len) {
                // More words than fit into so many bits.
                if word >= 1 << len {
                    return Err(damaged());
                }
                let first = ((word as u16) << (16 - len)).reverse_bits();
                let same = (usize::from(first)..1 << bits).step_by(1 << len);
                same.for_each(|i| words[i] = (at as u16) << 4 | u16::from(len));
                word += 1
            }
            word <<= 1
        }
        Ok(Self {
            words,
            bits: u32::from(bits),
        })
    }
}

enum State {
    Head,
    Block,
    Stored(usize),
    Coded(Box<(Tree, Tree)>),
    Over,
}
pub struct Gunzip<R: Read> {
    input: R,
    raw: Vec<u8>,
    at: usize,
    bits: u64,
    count: u32,
    /// What was opened last. Everything before `told` was handed over.
    out: Vec<u8>,
    told: usize,
    state: State,
    last: bool,
    /// It was opened to its end, and the sum is right.
    good: bool,
    crc: Crc,
    size: u32,
}
impl<R: Read> Gunzip<R> {
    pub fn new(input: R) -> Self {
        Self {
            input,
            raw: Vec::new(),
            at: 0,
            bits: 0,
            count: 0,
            out: Vec::new(),
            told: 0,
            state: State::Head,
            last: false,
            good: false,
            crc: Crc::default(),
            size: 0,
        }
    }
    /// Takes bytes until so many bits are there, or the input is at its end.
    fn fill(&mut self, count: u32) -> io::Result<()> {
        while self.count < count {
            if self.at == self.raw.len() {
                self.raw.resize(STEP, 0);
                let n = loop {
                    match self.input.read(&mut self.raw) {
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
                        other => break other?,
                    }
                };
                self.raw.truncate(n);
                self.at = 0;
                if n == 0 {
                    return Ok(());
                }
            }
            self.bits |= u64::from(self.raw[self.at]) << self.count;
            self.at += 1;
            self.count += 8
        }
        Ok(())
    }
    fn drop(&mut self, count: u32) -> io::Result<()> {
        if self.count < count {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.bits >>= count;
        self.count -= count;
        Ok(())
    }
    fn take(&mut self, count: u32) -> io::Result<u32> {
        self.fill(count)?;
        let bits = self.bits & ((1 << count) - 1);
        self.drop(count)?;
        Ok(bits as u32)
    }
    fn word(&mut self, tree: &Tree) -> io::Result<usize> {
        self.fill(tree.bits)?;
        let word = tree.words[(self.bits & ((1 << tree.bits) - 1)) as usize];
        if word == 0 {
            return Err(damaged());
        }
        self.drop(u32::from(word & 15))?;
        Ok(usize::from(word >> 4))
    }
    fn head(&mut self) -> io::Result<()> {
        // `Gzip` writes neither a name nor a remark.
        for byte in [0x1f, 0x8b, 8, 0] {
            if self.take(8)? != byte {
                return Err(damaged());
            }
        }
        for _ in 0..6 {
            self.take(8)?;
        }
        Ok(())
    }
    fn block(&mut self) -> io::Result<State> {
        self.last = self.take(1)? == 1;
        Ok(match self.take(2)? {
            0 => {
                self.drop(self.count % 8)?;
                let (len, check) = (self.take(16)?, self.take(16)?);
                if len != !check & 0xffff {
                    return Err(damaged());
                }
                State::Stored(len as usize)
            }
            1 => {
                let letters = (0..288).map(|n| match n {
                    144..256 => 9,
                    256..280 => 7,
                    _ => 8,
                });
                let letters = Tree::new(&letters.collect::<Vec<_>>())?;
                State::Coded(Box::new((letters, Tree::new(&[5; 30])?)))
            }
            2 => State::Coded(Box::new(self.trees()?)),
            _ => return Err(damaged()),
        })
    }
    fn trees(&mut self) -> io::Result<(Tree, Tree)> {
        let letters = self.take(5)? as usize + 257;
        let all = letters + self.take(5)? as usize + 1;
        let count = self.take(4)? as usize + 4;
        let mut lengths = [0; 19];
        for at in &ORDER[..count] {
            lengths[*at] = self.take(3)? as u8
        }
        let tree = Tree::new(&lengths)?;
        let mut lengths = Vec::with_capacity(all);
        while lengths.len() < all {
            let (len, times) = match self.word(&tree)? {
                16 => {
                    let len = lengths.last().copied().ok_or_else(damaged)?;
                    (len, 3 + self.take(2)?)
                }
                17 => (0, 3 + self.take(3)?),
                18 => (0, 11 + self.take(7)?),
                len => (len as u8, 1),
            };
            lengths.extend(std::iter::repeat_n(len, times as usize))
        }
        if lengths.len() > all || letters > 286 {
            return Err(damaged());
        }
        let (letters, distances) = lengths.split_at(letters);
        Ok((Tree::new(letters)?, Tree::new(distances)?))
    }
    /// Opens a part of a block. True at its end.
    fn coded(&mut self, (letters, distances): &(Tree, Tree)) -> io::Result<bool> {
        let until = self.out.len() + STEP;
        while self.out.len() < until {
            let word = self.word(letters)?;
            if word < 256 {
                self.out.push(word as u8);
                continue;
            }
            if word == 256 {
                return Ok(true);
            }
            let (base, more) = *LENGTHS.get(word - 257).ok_or_else(damaged)?;
            let len = usize::from(base) + self.take(u32::from(more))? as usize;
            let word = self.word(distances)?;
            let (base, more) = *DISTANCES.get(word).ok_or_else(damaged)?;
            let far = usize::from(base) + self.take(u32::from(more))? as usize;
            let from = self.out.len().checked_sub(far).ok_or_else(damaged)?;
            if far >= len {
                self.out.extend_from_within(from..from + len)
            } else {
                // It repeats what it has just written.
                (0..len).for_each(|i| self.out.push(self.out[from + i]))
            }
        }
        Ok(false)
    }
    fn stored(&mut self, left: usize) -> io::Result<usize> {
        let mut n = 0;
        while n < left.min(STEP) {
            let byte = self.take(8)? as u8;
            self.out.push(byte);
            n += 1
        }
        Ok(left - n)
    }
    fn tail(&mut self) -> io::Result<()> {
        self.drop(self.count % 8)?;
        let sum = self.take(16)? | self.take(16)? << 16;
        let size = self.take(16)? | self.take(16)? << 16;
        if sum != self.crc.sum() || size != self.size {
            return Err(damaged());
        }
        Ok(())
    }
    fn step(&mut self) -> io::Result<()> {
        let old = self.out.len().saturating_sub(WINDOW);
        if old > WINDOW {
            self.out.drain(..old);
        }
        let from = self.out.len();
        self.told = from;
        let done = self.advance(from);
        if done.is_err() {
            self.out.truncate(from)
        }
        done
    }
    fn advance(&mut self, from: usize) -> io::Result<()> {
        // A failure in between leaves it over, and not good.
        let state = std::mem::replace(&mut self.state, State::Over);
        let (next, ended) = match state {
            State::Head => {
                self.head()?;
                (State::Block, false)
            }
            State::Block => (self.block()?, false),
            State::Stored(left) => {
                let left = self.stored(left)?;
                (State::Stored(left), left == 0)
            }
            State::Coded(trees) => {
                let ended = self.coded(&trees)?;
                (State::Coded(trees), ended)
            }
            State::Over => return Err(damaged()),
        };
        let fresh = &self.out[from..];
        self.crc.add(fresh);
        self.size = self.size.wrapping_add(fresh.len() as u32);
        self.state = match ended {
            false => next,
            true if !self.last => State::Block,
            true => {
                self.tail()?;
                self.good = true;
                State::Over
            }
        };
        Ok(())
    }
}
impl<R: Read> Read for Gunzip<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.told == self.out.len() {
            if self.good {
                return Ok(0);
            }
            self.step()?
        }
        let n = buf.len().min(self.out.len() - self.told);
        buf[..n].copy_from_slice(&self.out[self.told..self.told + n]);
        self.told += n;
        Ok(n)
    }
}
