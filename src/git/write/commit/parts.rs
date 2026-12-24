//! Only some blocks of a file go into a commit. The rest stays on disk as it is, and is the
//! next change of the file.
use super::super::super::patch::bytes;
use super::super::super::status::{Kind, base};
use super::{Commit, Result};
use crate::model::clean;
use std::{
    collections::BTreeSet,
    hash::{DefaultHasher, Hasher},
};

/// The blocks of one file that go in, counted from zero as `status::file_diff` shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub path: String,
    pub blocks: BTreeSet<usize>,
    /// The differences that the user saw, see `stamp`.
    pub stamp: u64,
}
impl Part {
    /// The chosen blocks out of the patch, as long as it is the one that the user saw.
    fn take(&self, patch: &[u8]) -> Result<Vec<u8>> {
        if stamp(&String::from_utf8_lossy(patch)) != self.stamp {
            return Err(format!(
                "{} blokları seçtikten sonra değişti. Bloklarını yeniden seç.",
                clean(&self.path)
            ));
        }
        select(patch, &self.blocks).ok_or_else(|| self.whole())
    }
    /// The same for the text of `status::file_diff`.
    pub(in crate::git) fn of(&self, patch: &str) -> Result<String> {
        let some = self.take(patch.as_bytes())?;
        Ok(String::from_utf8_lossy(&some).into_owned())
    }
    fn whole(&self) -> String {
        let name = clean(&self.path);
        format!("{name} bloklara bölünemiyor. Dosyanın tamamını seç.")
    }
}
/// Tells the text of `status::file_diff` from another one.
pub fn stamp(patch: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    hash.write(patch.as_bytes());
    hash.finish()
}

impl Commit {
    /// Takes only these blocks of some of its files. When a file is not as the user saw it, or
    /// cannot be taken in parts, there is no commit.
    pub fn with(mut self, parts: &[Part]) -> Result<Self> {
        let base = base(&self.place.root, &self.oid)?;
        for part in parts {
            let name = clean(&part.path);
            let row = self.files.iter().find(|r| r.change.path == part.path);
            let row = row.ok_or_else(|| format!("{name} artık seçili değil. Listeyi yenile."))?;
            if row.change.kind != Kind::Modified || row.head != row.tree {
                return Err(part.whole());
            }
            let patch = bytes(&self.place.root, &base, &part.path)?;
            self.parts.push((part.clone(), part.take(&patch)?));
        }
        Ok(self)
    }
    /// The files that go in only in part, each with the patch for it.
    pub(super) fn parted(&self) -> Vec<(&str, &[u8])> {
        let parts = self.parts.iter();
        parts.map(|(part, patch)| (&*part.path, &**patch)).collect()
    }
    /// The same choice for a commit that was prepared anew.
    pub(super) fn picked(&self) -> Vec<Part> {
        self.parts.iter().map(|(part, _)| part.clone()).collect()
    }
}

/// The patch with these blocks alone. The lines of a block move when an earlier one is left
/// out, and with the old numbers Git could find another place that looks the same.
fn select(patch: &[u8], blocks: &BTreeSet<usize>) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(patch.len());
    let (mut block, mut takes, mut moved) = (None, true, 0);
    for line in patch.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b"@@ ") {
            let n = block.map_or(0, |n| n + 1);
            block = Some(n);
            takes = blocks.contains(&n);
            if takes {
                let (head, by) = moves(std::str::from_utf8(numbers(line)?).ok()?, moved)?;
                moved += by;
                out.extend_from_slice(head.as_bytes());
            }
            continue;
        }
        if takes {
            out.extend_from_slice(line)
        }
    }
    let known = |n: &usize| block.is_some_and(|last| *n <= last);
    (!blocks.is_empty() && blocks.iter().all(known)).then_some(out)
}
/// `-3,7 +3,8` out of the line over a block.
fn numbers(line: &[u8]) -> Option<&[u8]> {
    let rest = line.strip_prefix(b"@@ ")?;
    let end = rest.windows(3).position(|three| three == b" @@")?;
    Some(&rest[..end])
}
/// The line over a block that begins `moved` lines further down than in the old file, and how
/// many lines the block adds.
fn moves(numbers: &str, moved: i64) -> Option<(String, i64)> {
    let side = |text: &str, sign: char| -> Option<(i64, i64)> {
        let text = text.strip_prefix(sign)?;
        let (from, lines) = text.split_once(',').unwrap_or((text, "1"));
        Some((from.parse().ok()?, lines.parse().ok()?))
    };
    let (old, new) = numbers.split_once(' ')?;
    let ((from, less), (_, more)) = (side(old, '-')?, side(new, '+')?);
    // Without a line of its own a side names the one before it.
    let first = from + i64::from(less == 0) + moved;
    let to = first - i64::from(more == 0);
    let head = format!("@@ -{from},{less} +{to},{more} @@\n");
    Some((head, more - less))
}
