//! An answer that is still coming. Only its last blocks can change with what comes next, so
//! the text before them is read once and not again with each new part.
use super::{COMMENT, Round, Told, linked, written};
use pulldown_cmark::Event;

/// So much is read again without a look for a block that is over.
const PART: usize = 512;

/// What a new part of the answer changes.
pub(crate) enum News {
    /// The new form goes on, from this place in it.
    More(usize),
    /// Its last blocks are others now.
    Other,
    /// Something before them would change as well: all of it has to be read again.
    Old,
}
pub(crate) struct Fed {
    /// All of the answer, as iced is to read it.
    pub(crate) text: String,
    /// Where the blocks begin in it that can still change.
    at: usize,
    /// These blocks as they came.
    tail: String,
    /// What the blocks before them say, and the tags that had both ends when `text` was written.
    told: Told,
    both: u32,
    /// With this length of `tail`, the blocks that are over leave it.
    next: usize,
}
impl Fed {
    pub(crate) fn new(all: &str) -> Self {
        let (text, own) = written(all, &Told::default());
        let mut fed = Self {
            text: text.into_owned(),
            at: 0,
            tail: all.to_owned(),
            told: Told::default(),
            both: own.ends.both(),
            next: 0,
        };
        fed.settle(own);
        fed
    }
    pub(crate) fn push(&mut self, more: &str) -> News {
        self.tail.push_str(more);
        let last = &self.text[self.at..];
        let (new, own) = written(&self.tail, &self.told);
        let both = self.told.ends.and(own.ends).both();
        // The sources that are shown can be addresses now.
        let shown = &self.told.sources;
        let asked = || linked(&new).iter().any(|name| shown.contains(name));
        let sources = shown.is_empty() || !own.addresses && !asked();
        if (both ^ self.both) & self.told.ends.any() != 0 || !sources {
            return News::Old;
        }
        let from = self.text.len();
        // iced keeps the address of a link that was only half there, and what it finds for
        // the texts before it with a whole one is not always all of them.
        let line = last.rfind('\n').map_or(0, |n| n + 1);
        let half = new.get(line..).is_some_and(|new| new.lines().any(address));
        let news = match new
            .strip_prefix(last)
            .filter(|_| !half && !pictured(&self.text))
            .map(str::len)
        {
            Some(more) => {
                self.text.push_str(&new[new.len() - more..]);
                News::More(from)
            }
            None => {
                self.text.truncate(self.at);
                self.text.push_str(&new);
                News::Other
            }
        };
        self.both = both;
        self.settle(own);
        news
    }
    /// Leaves the blocks behind that nothing can change any more.
    fn settle(&mut self, own: Told) {
        // With its next letters, "[2]: ht" is a source and "[1]" can be a link with an address.
        let listed = own.addresses || !own.sources.is_empty() || !self.told.sources.is_empty();
        if self.tail.len() < self.next || listed && last_block(&self.tail).contains('[') {
            return;
        }
        if let Some((cut, new, mut told)) = self.over(own) {
            told.links = linked(&self.text[self.at..self.at + new]);
            let opened = told.ends.opened & COMMENT != 0;
            self.tail.drain(..cut);
            self.at += new;
            self.told = std::mem::take(&mut self.told).and(told);
            if opened {
                // Only a sign behind it can close it.
                self.told.ends.closed &= !COMMENT;
                self.both &= !COMMENT
            }
        }
        self.next = PART.max(2 * self.tail.len())
    }
    /// How long these blocks are, as they came and in the new form, and what they say.
    fn over(&self, own: Told) -> Option<(usize, usize, Told)> {
        let round = Round::new(&self.tail);
        let cut = *starts(&round.text).last()?;
        let cut = round.came(cut);
        let last = &self.text[self.at..];
        let mut before = self.told.clone().and(own);
        before.links.extend(linked(last));
        let (new, told) = written(&self.tail[..cut], &before);
        // Without a tag, a line can begin another block than with it.
        let same = last.starts_with(&*new) && starts(last).contains(&new.len());
        same.then_some((cut, new.len(), told))
    }
}
/// Whether the last block has a picture. iced makes several items of the text around it, but
/// takes only one of them back when it reads the block again: the others would stand twice.
/// A block below it of which nothing is drawn, or not yet, is no such last block.
pub(super) fn pictured(text: &str) -> bool {
    let drawn = |block: &str| {
        let block = block.trim_matches(|c: char| c == '|' || c.is_whitespace());
        !block.is_empty() && !address(block)
    };
    for block in text.rsplit("\n\n") {
        if block.contains("![") {
            return true;
        }
        if drawn(block) {
            break;
        }
    }
    false
}
fn last_block(text: &str) -> &str {
    let text = text.trim_end();
    &text[text.rfind("\n\n").unwrap_or(0)..]
}
/// "[1]: https://…"
fn address(line: &str) -> bool {
    let line = super::inside(line);
    line.starts_with('[') && line.contains("]:")
}
/// Where the blocks of a text begin that stand by themselves: behind an empty line, and with a
/// whole first line. "2" could still become the "2." of the list before it.
fn starts(text: &str) -> Vec<usize> {
    let (mut all, mut deep) = (Vec::new(), 0);
    for (event, at) in super::read(text) {
        let begins = deep == 0;
        match event {
            Event::Start(_) => deep += 1,
            Event::End(_) => {
                deep -= 1;
                continue;
            }
            Event::Rule => {}
            _ => continue,
        }
        let line = text[..at.start].rfind('\n').map_or(0, |n| n + 1);
        let above = text[..line].strip_suffix('\n').unwrap_or_default();
        let above = &above[above.rfind('\n').map_or(0, |n| n + 1)..];
        if begins && line > 0 && above.trim().is_empty() && text[line..].contains('\n') {
            all.push(line)
        }
    }
    all
}
