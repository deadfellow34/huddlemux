//! Packs bytes in the format of gzip, so that every program for it can open them. The core
//! uses no packages of others, so this is its own. Nobody has to trust it: `vault` reads
//! each pack again and compares it before anything is deleted.
use super::inflate::{Crc, DISTANCES, LENGTHS, ORDER};
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    io::{self, Write},
};

/// How far back a repetition may lie, and the bytes that become one block.
pub(super) const WINDOW: usize = 32 * 1024;
const PIECE: usize = 256 * 1024;
/// The shortest and the longest repetition.
const LEAST: usize = 4;
const MOST: usize = 258;
/// So many earlier places are compared, and one that is this long is good enough.
const TRIES: usize = 48;
const GOOD: usize = 32;
const HASH: u32 = 15;
const NOWHERE: u32 = u32::MAX;
/// The end of a block among the letters.
const END: usize = 256;

pub struct Gzip<W: Write> {
    out: W,
    /// What was packed last, for repetitions, and what still waits.
    data: Vec<u8>,
    kept: usize,
    crc: Crc,
    size: u32,
    bits: Bits,
    places: Places,
}
impl<W: Write> Gzip<W> {
    pub fn new(mut out: W) -> io::Result<Self> {
        // Deflate, no name, no time, and nobody has to know the system.
        out.write_all(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255])?;
        Ok(Self {
            out,
            data: Vec::with_capacity(WINDOW + PIECE),
            kept: 0,
            crc: Crc::default(),
            size: 0,
            bits: Bits::default(),
            places: Places::default(),
        })
    }
    /// Packs what waits.
    fn piece(&mut self, last: bool) -> io::Result<()> {
        let fresh = &self.data[self.kept..];
        self.crc.add(fresh);
        self.size = self.size.wrapping_add(fresh.len() as u32);
        let marks = self.places.marks(&self.data, self.kept);
        block(&mut self.bits, &marks, fresh, last);
        if last {
            self.bits.align()
        }
        self.out.write_all(&self.bits.done)?;
        self.bits.done.clear();
        let old = self.data.len().saturating_sub(WINDOW);
        self.data.drain(..old);
        self.kept = self.data.len();
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<W> {
        self.piece(true)?;
        self.out.write_all(&self.crc.sum().to_le_bytes())?;
        self.out.write_all(&self.size.to_le_bytes())?;
        self.out.flush()?;
        Ok(self.out)
    }
}
impl<W: Write> Write for Gzip<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let room = PIECE - (self.data.len() - self.kept);
        let n = room.min(buf.len());
        self.data.extend_from_slice(&buf[..n]);
        if n == room {
            self.piece(false)?
        }
        Ok(n)
    }
    /// A block ends only when it is full: a small one packs badly.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Bits from the lowest one up, as the format wants them.
#[derive(Default)]
struct Bits {
    done: Vec<u8>,
    open: u64,
    count: u32,
}
impl Bits {
    fn push(&mut self, bits: u32, count: u32) {
        self.open |= u64::from(bits) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.done.push(self.open as u8);
            self.open >>= 8;
            self.count -= 8
        }
    }
    fn align(&mut self) {
        if self.count > 0 {
            self.push(0, 8 - self.count)
        }
    }
}

/// A letter, or a repetition: its length and how far back it lies.
#[derive(Clone, Copy)]
enum Mark {
    Letter(u8),
    Again(u16, u16),
}
/// Where the same four bytes stood before.
#[derive(Default)]
struct Places {
    head: Vec<u32>,
    before: Vec<u32>,
}
impl Places {
    fn note(&mut self, data: &[u8], at: usize) {
        if let Some(four) = data.get(at..at + LEAST) {
            let slot = &mut self.head[slot(four)];
            self.before[at] = std::mem::replace(slot, at as u32)
        }
    }
    /// The longest repetition that begins here.
    fn find(&self, data: &[u8], at: usize) -> (usize, usize) {
        let Some(four) = data.get(at..at + LEAST) else {
            return (0, 0);
        };
        let here = &data[at..data.len().min(at + MOST)];
        let (mut best, mut far) = (0, 0);
        let mut place = self.head[slot(four)];
        for _ in 0..TRIES {
            if place == NOWHERE || at - place as usize > WINDOW {
                break;
            }
            let from = place as usize;
            // Only a longer one is of interest, and that has the byte after the best one.
            if data[from + best] == here[best] {
                let same = here.iter().zip(&data[from..]);
                let same = same.take_while(|(a, b)| a == b).count();
                if same > best {
                    (best, far) = (same, at - from);
                    if best == here.len() {
                        break;
                    }
                }
            }
            place = self.before[from]
        }
        if best < LEAST { (0, 0) } else { (best, far) }
    }
    fn marks(&mut self, data: &[u8], from: usize) -> Vec<Mark> {
        self.head.clear();
        self.head.resize(1 << HASH, NOWHERE);
        self.before.clear();
        self.before.resize(data.len(), NOWHERE);
        (0..from).for_each(|at| self.note(data, at));
        let mut marks = Vec::new();
        let mut at = from;
        while at < data.len() {
            let mut found = self.find(data, at);
            self.note(data, at);
            if (LEAST..GOOD).contains(&found.0) {
                // One letter later there may be a longer one.
                let next = self.find(data, at + 1);
                if next.0 > found.0 {
                    marks.push(Mark::Letter(data[at]));
                    at += 1;
                    self.note(data, at);
                    found = next
                }
            }
            let (len, far) = found;
            if len == 0 {
                marks.push(Mark::Letter(data[at]));
                at += 1;
                continue;
            }
            marks.push(Mark::Again(len as u16, far as u16));
            (at + 1..at + len).for_each(|at| self.note(data, at));
            at += len
        }
        marks
    }
}
fn slot(four: &[u8]) -> usize {
    let four = u32::from_le_bytes([four[0], four[1], four[2], four[3]]);
    (four.wrapping_mul(0x9e37_79b1) >> (32 - HASH)) as usize
}

/// The code for a number, and the bits that are written after it.
fn coded(table: &[(u16, u8)], n: u16) -> (usize, u32, u32) {
    let at = table.partition_point(|(base, _)| *base <= n) - 1;
    let (base, extra) = table[at];
    (at, u32::from(n - base), u32::from(extra))
}
/// How often each code comes in a block.
fn counts(marks: &[Mark]) -> ([u32; 286], [u32; 30]) {
    let (mut letters, mut distances) = ([0; 286], [0; 30]);
    letters[END] = 1;
    for mark in marks {
        match *mark {
            Mark::Letter(byte) => letters[usize::from(byte)] += 1,
            Mark::Again(len, far) => {
                letters[257 + coded(&LENGTHS, len).0] += 1;
                distances[coded(&DISTANCES, far).0] += 1
            }
        }
    }
    (letters, distances)
}
fn block(bits: &mut Bits, marks: &[Mark], raw: &[u8], last: bool) {
    let (letters, distances) = counts(marks);
    let (letter, distance) = (Code::new(&letters, 15), Code::new(&distances, 15));
    let table = Table::new(&letter, &distance);
    let cost = letter.cost(&letters) + distance.cost(&distances) + table.cost();
    let extra = marks.iter().map(|mark| match *mark {
        Mark::Letter(_) => 0,
        Mark::Again(len, far) => {
            u64::from(coded(&LENGTHS, len).2) + u64::from(coded(&DISTANCES, far).2)
        }
    });
    let cost = cost + extra.sum::<u64>();
    // Pictures may be packed already. An empty block has no codes at all.
    if raw.is_empty() || cost / 8 >= raw.len() as u64 {
        return stored(bits, raw, last);
    }
    bits.push(u32::from(last), 1);
    bits.push(2, 2);
    table.write(bits);
    for mark in marks {
        match *mark {
            Mark::Letter(byte) => letter.write(bits, usize::from(byte)),
            Mark::Again(len, far) => {
                let (at, more, count) = coded(&LENGTHS, len);
                letter.write(bits, 257 + at);
                bits.push(more, count);
                let (at, more, count) = coded(&DISTANCES, far);
                distance.write(bits, at);
                bits.push(more, count)
            }
        }
    }
    letter.write(bits, END)
}
fn stored(bits: &mut Bits, raw: &[u8], last: bool) {
    let mut parts = raw.chunks(usize::from(u16::MAX)).peekable();
    loop {
        let part = parts.next().unwrap_or_default();
        let over = parts.peek().is_none();
        bits.push(u32::from(last && over), 1);
        bits.push(0, 2);
        bits.align();
        let len = part.len() as u16;
        bits.done.extend(len.to_le_bytes());
        bits.done.extend((!len).to_le_bytes());
        bits.done.extend(part);
        if over {
            return;
        }
    }
}

/// Short codes for what comes often.
struct Code {
    lengths: Vec<u8>,
    words: Vec<u16>,
}
impl Code {
    fn new(counts: &[u32], limit: u8) -> Self {
        let mut counts = counts.to_vec();
        // A code of a single word is none that every program takes.
        for at in 0..counts.len() {
            if counts.iter().filter(|n| **n > 0).count() >= 2 {
                break;
            }
            counts[at] = counts[at].max(1)
        }
        let lengths = loop {
            let lengths = depths(&counts);
            if lengths.iter().all(|len| *len <= limit) {
                break lengths;
            }
            // Flatter counts give a flatter tree.
            let used = counts.iter_mut().filter(|n| **n > 0);
            used.for_each(|n| *n = *n / 2 + 1)
        };
        let words = words(&lengths);
        Self { lengths, words }
    }
    fn write(&self, bits: &mut Bits, at: usize) {
        bits.push(u32::from(self.words[at]), u32::from(self.lengths[at]))
    }
    fn cost(&self, counts: &[u32]) -> u64 {
        let each = counts.iter().zip(&self.lengths);
        each.map(|(n, len)| u64::from(*n) * u64::from(*len)).sum()
    }
}
/// How deep each word lies in the tree that Huffman builds.
fn depths(counts: &[u32]) -> Vec<u8> {
    let used = counts.iter().enumerate().filter(|(_, n)| **n > 0);
    let mut heap: BinaryHeap<_> = used.map(|(i, n)| Reverse((u64::from(*n), i))).collect();
    let mut above = vec![usize::MAX; counts.len()];
    while heap.len() > 1 {
        let (Some(Reverse(a)), Some(Reverse(b))) = (heap.pop(), heap.pop()) else {
            break;
        };
        let node = above.len();
        above.push(usize::MAX);
        (above[a.1], above[b.1]) = (node, node);
        heap.push(Reverse((a.0 + b.0, node)))
    }
    let depth = |mut at: usize| {
        let mut depth = 0u8;
        while above[at] != usize::MAX {
            at = above[at];
            depth = depth.saturating_add(1)
        }
        depth
    };
    (0..counts.len()).map(depth).collect()
}
/// The words that belong to these lengths, turned round as they are written.
fn words(lengths: &[u8]) -> Vec<u16> {
    let mut words = vec![0; lengths.len()];
    let mut word = 0u32;
    for len in 1..=15u8 {
        for (at, _) in lengths.iter().enumerate().filter(|(_, l)| **l == len) {
            words[at] = ((word as u16) << (16 - len)).reverse_bits();
            word += 1
        }
        word <<= 1
    }
    words
}

/// The lengths of both codes, which stand packed in front of a block.
struct Table {
    letters: usize,
    distances: usize,
    /// A length or a row of the same, and what is written after it.
    rows: Vec<(usize, u32, u32)>,
    code: Code,
    count: usize,
}
impl Table {
    fn new(letter: &Code, distance: &Code) -> Self {
        let used = |code: &Code, least: usize| {
            let last = code.lengths.iter().rposition(|len| *len > 0);
            last.map_or(least, |at| (at + 1).max(least))
        };
        let (letters, distances) = (used(letter, 257), used(distance, 1));
        let all = [&letter.lengths[..letters], &distance.lengths[..distances]].concat();
        let rows = rows(&all);
        let mut counts = [0; 19];
        rows.iter().for_each(|(at, ..)| counts[*at] += 1);
        let code = Code::new(&counts, 7);
        let count = ORDER.iter().rposition(|at| code.lengths[*at] > 0);
        Self {
            letters,
            distances,
            rows,
            code,
            count: count.map_or(4, |at| (at + 1).max(4)),
        }
    }
    fn cost(&self) -> u64 {
        let rows = self.rows.iter();
        let rows = rows.map(|(at, _, more)| u64::from(self.code.lengths[*at]) + u64::from(*more));
        rows.sum::<u64>() + 14 + 3 * self.count as u64
    }
    fn write(&self, bits: &mut Bits) {
        bits.push(self.letters as u32 - 257, 5);
        bits.push(self.distances as u32 - 1, 5);
        bits.push(self.count as u32 - 4, 4);
        let lengths = ORDER[..self.count].iter();
        lengths.for_each(|at| bits.push(u32::from(self.code.lengths[*at]), 3));
        for (at, more, count) in &self.rows {
            self.code.write(bits, *at);
            bits.push(*more, *count)
        }
    }
}
fn rows(all: &[u8]) -> Vec<(usize, u32, u32)> {
    let mut rows = Vec::new();
    let mut at = 0;
    while at < all.len() {
        let len = all[at];
        let mut same = all[at..].iter().take_while(|l| **l == len).count();
        at += same;
        if len != 0 {
            rows.push((usize::from(len), 0, 0));
            same -= 1
        }
        while same >= 3 {
            let (word, base, most, bits) = match (len, same) {
                (0, 11..) => (18, 11, 138, 7),
                (0, _) => (17, 3, 10, 3),
                _ => (16, 3, 6, 2),
            };
            let n = same.min(most);
            rows.push((word, (n - base) as u32, bits));
            same -= n
        }
        rows.extend(std::iter::repeat_n((usize::from(len), 0, 0), same))
    }
    rows
}
