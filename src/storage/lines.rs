//! The lines of a log that matter, while it is read from its beginning to its end.
use std::{
    collections::VecDeque,
    io::{self, Read},
};

/// So much is looked at in one go.
const PART: usize = 1024 * 1024;
/// A line that is longer is no message that somebody would look for.
const LINE: usize = 16 * PART;
/// So many of the last lines are kept, and so many bytes of them.
const MOST: usize = 64;
const ROOM: usize = 32 * PART;

/// Where in some bytes something may stand that matters, looking from their end.
pub type Points<'a> = &'a dyn Fn(&[u8]) -> Option<usize>;

/// The last lines at which `points` points, and whether these are all.
pub(super) fn pointed(
    from: &mut dyn Read,
    points: Points<'_>,
    wanted: &dyn Fn() -> bool,
) -> io::Result<(Vec<Vec<u8>>, bool)> {
    let mut found: VecDeque<Vec<u8>> = VecDeque::new();
    let (mut room, mut all) = (0, true);
    each(from, points, wanted, &mut |line| {
        room += line.len();
        found.push_back(line.to_owned());
        while found.len() > MOST || room > ROOM && found.len() > 1 {
            all = false;
            room -= found.pop_front().map_or(0, |line| line.len())
        }
    })?;
    Ok((found.into(), all))
}
/// The last line that `fits`. Every line at which `points` points is tried for it.
pub(super) fn fitting(
    from: &mut dyn Read,
    points: Points<'_>,
    wanted: &dyn Fn() -> bool,
    fits: &mut dyn FnMut(&[u8]) -> bool,
) -> io::Result<Option<Vec<u8>>> {
    let mut found = None;
    each(from, points, wanted, &mut |line| {
        if wanted() && fits(line) {
            found = Some(line.to_owned())
        }
    })?;
    Ok(found)
}
fn each(
    from: &mut dyn Read,
    points: Points<'_>,
    wanted: &dyn Fn() -> bool,
    tell: &mut dyn FnMut(&[u8]),
) -> io::Result<()> {
    let mut part = Vec::new();
    let mut over = false;
    while !over && wanted() {
        let n = from.take(PART as u64).read_to_end(&mut part)?;
        over = n == 0;
        let end = match part.iter().rposition(|b| *b == b'\n') {
            Some(at) if !over => at + 1,
            _ if over => part.len(),
            // The line goes on. What is too long is dropped piece by piece.
            _ if part.len() <= LINE => continue,
            _ => part.len(),
        };
        // Most parts have nothing, and are passed as a whole.
        let mut rest = &part[..end];
        let mut lines = Vec::new();
        while let Some(at) = points(rest) {
            let new = |b: &u8| *b == b'\n';
            let start = rest[..at].iter().rposition(new).map_or(0, |i| i + 1);
            let stop = rest[at..]
                .iter()
                .position(new)
                .map_or(rest.len(), |i| at + i);
            lines.push(start..stop);
            rest = &rest[..start.saturating_sub(1)]
        }
        lines.into_iter().rev().for_each(|line| tell(&part[line]));
        part.drain(..end);
    }
    Ok(())
}
