//! Reads Git's index file (versions 2 to 4) without starting Git. Every length is checked,
//! because the file belongs to somebody else.
use std::{
    fmt,
    path::{Path, PathBuf},
};

pub(super) const LINK: u32 = 0o120000;
pub(super) const MODULE: u32 = 0o160000;
const FOLDER: u32 = 0o040000;

/// A SHA-1 or SHA-256 object name.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Id {
    bytes: [u8; 32],
    len: usize,
}
impl Id {
    fn new(raw: &[u8]) -> Self {
        let mut bytes = [0; 32];
        bytes[..raw.len()].copy_from_slice(raw);
        Self {
            bytes,
            len: raw.len(),
        }
    }
}
impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.bytes[..self.len]
            .iter()
            .try_for_each(|b| write!(f, "{b:02x}"))
    }
}
impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub mode: u32,
    pub id: Id,
    /// Size on disk, before any line ending conversion. Git keeps the lower 32 bits.
    pub size: u32,
    pub mtime: (u32, u32),
    /// When anything about the file changed, its content or its name. On Windows its age.
    pub ctime: (u32, u32),
    /// Lower half of the number that the file system gave the file. Zero on Windows.
    pub node: u32,
}
impl Entry {
    /// Nobody wrote to this file in between. A submodule does not show it.
    pub fn untouched(&self, other: &Self) -> bool {
        let look = |e: &Self| (e.mode, e.size, e.mtime, e.ctime, e.node);
        self.mode != MODULE && look(self) == look(other)
    }
    /// Same bytes on disk as far as Git can tell. The size also notices changed line endings.
    /// A link has none, and Git forgets its size at times.
    pub fn same(&self, other: &Self) -> bool {
        let size = self.size == other.size || self.mode == LINK;
        self.mode == other.mode && self.id == other.id && size
    }
}

#[derive(Debug)]
pub(super) struct Row {
    pub path: Vec<u8>,
    pub entry: Entry,
    /// The user told Git not to look at this file (assume-unchanged).
    pub trusted: bool,
    /// Not checked out (skip-worktree, sparse checkout).
    pub absent: bool,
    pub stage: u8,
}

#[derive(Debug)]
pub(super) struct Index {
    pub rows: Vec<Row>,
    /// Split and sparse indexes keep a part of their entries elsewhere. Git must rewrite them.
    pub partial: bool,
    /// Name of the shared file which a split index needs.
    pub shared: Option<String>,
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let part = self.data.get(self.at..end)?;
        self.at = end;
        Some(part)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn text(&mut self) -> Option<&'a [u8]> {
        let rest = self.data.get(self.at..)?;
        let n = rest.iter().position(|b| *b == 0)?;
        self.at += n + 1;
        Some(&rest[..n])
    }
    /// Git's offset encoding: every continued byte adds one, so no number has two spellings.
    fn offset(&mut self) -> Option<usize> {
        let mut byte = *self.take(1)?.first()?;
        let mut value = usize::from(byte & 127);
        while byte & 128 != 0 {
            byte = *self.take(1)?.first()?;
            value = value.checked_add(1)?.checked_mul(128)? + usize::from(byte & 127);
        }
        Some(value)
    }
}

/// An index in the second version with only what [`parse`] reads. Git never sees it, so nothing
/// stands in the place of its checksum.
pub(super) fn write(rows: &std::collections::BTreeMap<Vec<u8>, Entry>, sha256: bool) -> Vec<u8> {
    let mut data = b"DIRC\0\0\0\x02".to_vec();
    data.extend((rows.len() as u32).to_be_bytes());
    for (path, e) in rows {
        let start = data.len();
        let numbers = [
            e.ctime.0, e.ctime.1, e.mtime.0, e.mtime.1, 0, e.node, e.mode, 0, 0, e.size,
        ];
        data.extend(numbers.iter().flat_map(|n| n.to_be_bytes()));
        data.extend(&e.id.bytes[..if sha256 { 32 } else { 20 }]);
        data.extend((path.len().min(0xfff) as u16).to_be_bytes());
        data.extend(path);
        data.push(0);
        let used = data.len() - start;
        data.resize(start + used.next_multiple_of(8), 0)
    }
    data.resize(data.len() + if sha256 { 32 } else { 20 }, 0);
    data
}

/// None if this is not an index that we understand.
pub(super) fn parse(data: &[u8], sha256: bool) -> Option<Index> {
    let hash = if sha256 { 32 } else { 20 };
    let mut r = Reader { data, at: 0 };
    if r.take(4)? != b"DIRC" {
        return None;
    }
    let version = r.u32()?;
    if !(2..=4).contains(&version) {
        return None;
    }
    let count = r.u32()? as usize;
    // An entry takes at least 62 bytes, so a wrong count cannot reserve much memory.
    let mut rows = Vec::with_capacity(count.min(data.len() / 62));
    let mut last = Vec::new();
    // Version 4 names share their beginning, so a small file could spell out endless names.
    let mut names = data.len().saturating_mul(16);
    for _ in 0..count {
        let row = row(&mut r, version, hash, &last)?;
        names = names.checked_sub(row.path.len())?;
        if version == 4 {
            last.clone_from(&row.path);
        }
        rows.push(row);
    }
    let mut partial = rows.iter().any(|r| r.entry.mode & 0o170000 == FOLDER);
    let mut shared = None;
    // A checksum follows the last extension. Anything else means that the end is missing.
    let end = data.len().checked_sub(hash)?;
    while r.at < end {
        let kind = r.take(4)?;
        let size = r.u32()? as usize;
        let body = r.take(size)?;
        if kind == b"link" {
            let base = Id::new(body.get(..hash)?);
            shared = base.bytes.iter().any(|b| *b != 0).then(|| base.to_string());
        }
        // Lower case marks an extension that must not be ignored.
        partial |= kind[0].is_ascii_lowercase();
    }
    (r.at == end).then_some(Index {
        rows,
        partial,
        shared,
    })
}

fn row(r: &mut Reader<'_>, version: u32, hash: usize, last: &[u8]) -> Option<Row> {
    let start = r.at;
    let ctime = (r.u32()?, r.u32()?);
    let mtime = (r.u32()?, r.u32()?);
    r.take(4)?;
    let node = r.u32()?;
    let mode = r.u32()?;
    r.take(8)?;
    let size = r.u32()?;
    let id = Id::new(r.take(hash)?);
    let flags = r.u16()?;
    let more = if flags & 0x4000 != 0 { r.u16()? } else { 0 };
    let path = if version == 4 {
        let keep = last.len().checked_sub(r.offset()?)?;
        [&last[..keep], r.text()?].concat()
    } else {
        let path = r.text()?.to_vec();
        // The entry ends on a multiple of eight, counted from its start.
        let used = r.at - start;
        r.take(used.next_multiple_of(8) - used)?;
        path
    };
    Some(Row {
        path,
        entry: Entry {
            mode,
            id,
            size,
            mtime,
            ctime,
            node,
        },
        trusted: flags & 0x8000 != 0,
        absent: more & 0x4000 != 0,
        stage: (flags >> 12 & 3) as u8,
    })
}

/// Git paths are bytes with forward slashes. On Windows they are always UTF-8.
#[cfg(unix)]
pub(super) fn native(path: &[u8]) -> Option<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    Some(PathBuf::from(OsStr::from_bytes(path)))
}
#[cfg(not(unix))]
pub(super) fn native(path: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(path).ok().map(PathBuf::from)
}
#[cfg(unix)]
pub(super) fn bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}
#[cfg(not(unix))]
pub(super) fn bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().replace('\\', "/").into_bytes()
}
