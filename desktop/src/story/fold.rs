//! What a chat folds away: the messages of an old turn before its last one,
//! and the rest of a long question. The archive keeps one message per record
//! and no steps, so an old turn is a row of messages, not one with parts.
use crate::{
    app::Tab,
    layout::{self, Slot},
};
use std::ops::Range;

/// A question longer than this is shown in part.
const LINES: usize = 16;
const LETTERS: usize = 1500;
/// What is left of it.
const HEAD_LINES: usize = 11;
const HEAD_LETTERS: usize = 1000;

/// The beginning of a long question. A chat that went along with it is no part of that.
pub fn head(whole: &str) -> Option<&str> {
    let text = huddlemux_core::handoff::own(whole);
    let long = text.lines().nth(LINES).is_some() || text.chars().nth(LETTERS).is_some();
    if !long {
        return (text.len() < whole.len()).then_some(text);
    }
    let lines = text.match_indices('\n').nth(HEAD_LINES - 1);
    let letters = text.char_indices().nth(HEAD_LETTERS);
    let end = [lines.map(|(i, _)| i), letters.map(|(i, _)| i)];
    let end = end.into_iter().flatten().min()?;
    Some(text[..end].trim_end())
}

impl Tab {
    fn slot(&self, i: usize) -> Slot {
        let d = &self.docs[i];
        Slot {
            answer: !d.user && d.attempt.is_none(),
            // Day headings are drawn only with the clocks; without them a
            // day change splits nothing.
            day: d
                .at
                .filter(|_| self.clocks())
                .map(huddlemux_core::time::day),
        }
    }
    /// docs[i] continues the provider turn of docs[i - 1].
    fn continues(&self, i: usize) -> bool {
        if i == 0 || i >= self.docs.len() {
            return false;
        }
        // Common question/answer pairs never join. Avoid converting their
        // timestamps to local calendar days for every height and gap.
        let current = &self.docs[i];
        let previous = &self.docs[i - 1];
        !current.user
            && current.attempt.is_none()
            && !previous.user
            && previous.attempt.is_none()
            && !self.skipped_pages.contains_key(&current.key)
            && layout::joins(self.slot(i - 1), self.slot(i))
    }
    /// docs[i] is the last message of its turn and carries the turn's
    /// actions and footer.
    pub fn ends_turn(&self, i: usize) -> bool {
        !self.continues(i + 1)
    }
    /// The docs of the turn docs[i] belongs to.
    pub fn run(&self, i: usize) -> Range<usize> {
        let start = (0..=i).rev().find(|&j| !self.continues(j)).unwrap_or(0);
        start..self.run_end(i)
    }
    fn run_end(&self, i: usize) -> usize {
        let mut after = i + 1..=self.docs.len();
        after
            .find(|&j| !self.continues(j))
            .unwrap_or(self.docs.len())
    }
    /// First message of the turn's last record. The archive trims the line
    /// breaks around a record and splits a long one at a line end: a message
    /// that ends in one goes on in the next.
    fn tail(&self, run: &Range<usize>) -> usize {
        let whole = |&i: &usize| i == run.start || !self.docs[i - 1].raw.ends_with('\n');
        run.clone().rev().find(whole).unwrap_or(run.start)
    }
    /// docs[i] was said along the way in an old turn, before what it ended with.
    pub fn aside(&self, i: usize) -> bool {
        !self.docs[i].user && i < self.tail(&self.run(i))
    }
    /// docs[i] begins what an old turn ended with, and more of the turn is in view
    /// above it.
    pub fn concludes(&self, i: usize) -> bool {
        let run = self.run(i);
        !self.docs[i].user && i > run.start && !self.hidden(i - 1) && i == self.tail(&run)
    }
    /// Decides what a turn folds away. Its last message holds the choice of
    /// the user, so older pages can be put before it.
    fn tuck(&mut self, run: &Range<usize>) {
        let whole = !self.folds() || self.docs[run.end - 1].open;
        let tail = if whole { run.start } else { self.tail(run) };
        for i in run.clone() {
            self.docs[i].tucked = i < tail
        }
    }
    /// docs[i] is folded away: the turn went on after it.
    pub fn hidden(&self, i: usize) -> bool {
        self.docs[i].tucked
    }
    /// The line over an old turn, on the first of its messages that is drawn:
    /// how many come before the last one, and whether they are shown.
    pub fn earlier(&self, i: usize) -> Option<(usize, bool)> {
        let first = !self.hidden(i) && (!self.continues(i) || self.hidden(i - 1));
        if !self.folds() || !first || self.ends_turn(i) && !self.continues(i) {
            return None;
        }
        let run = self.run(i);
        let ends = |&j: &usize| !self.docs[j].raw.ends_with('\n');
        let count = (run.start..self.tail(&run)).filter(ends).count();
        (count > 0).then_some((count, i == run.start))
    }
    /// Folds or unfolds the old turn of docs[i]. What comes or goes is below
    /// the line over it, which stays where it is.
    pub fn turn_over(&mut self, i: usize) {
        let last = self.run(i).end - 1;
        let before = self.heights.total();
        self.docs[last].open ^= true;
        self.reflow();
        let grown = self.heights.total() - before;
        self.scroll = (self.scroll + grown as f32).max(0.)
    }
    /// The key that finds docs[i] in the list. The message under the line over
    /// an old turn has the same one whether the turn is folded or not.
    pub fn place(&self, i: usize) -> u64 {
        let line = self.earlier(i).is_some();
        self.docs[if line { self.run(i).start } else { i }].key
    }
    /// Space above docs[i]; part of Heights entry i.
    pub fn gap(&self, i: usize) -> f32 {
        if self.hidden(i) {
            return 0.;
        }
        // The last message of a folded turn stands where its first would.
        let joined = self.continues(i);
        let gap = if joined && self.hidden(i - 1) {
            layout::gap(self.run(i).start, false)
        } else {
            layout::gap(i, joined)
        };
        if self.compact {
            (gap * 0.55).round()
        } else {
            gap
        }
    }
    pub(crate) fn density(&mut self, compact: bool) {
        if self.compact == compact {
            return;
        }
        let first = self.heights.first(self.scroll, self.viewport);
        let anchor = !self.follow && first < self.docs.len();
        let old = anchor.then(|| self.heights.after(first));
        self.compact = compact;
        self.reflow();
        if let Some(old) = old {
            self.scroll = (self.scroll + self.heights.after(first) - old).max(0.);
        }
    }
    pub(crate) fn prepend_heights(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        // The first existing turn may join the page or gain a gap above it.
        let through = if n < self.docs.len() {
            self.run_end(n)
        } else {
            n
        };
        let mut next = 0;
        while next < through {
            let run = next..self.run_end(next);
            self.tuck(&run);
            next = run.end;
        }
        for i in (0..n).rev() {
            self.heights.prepend(self.entry(i));
        }
        for i in n..through {
            self.heights.set(i, self.entry(i));
        }
    }
    fn entry(&self, i: usize) -> f32 {
        if self.hidden(i) {
            0.
        } else {
            self.gap(i) + self.docs[i].height
        }
    }
    /// Rebuilds Heights after docs were replaced, prepended, removed or folded.
    pub fn reflow(&mut self) {
        let mut next = 0;
        while next < self.docs.len() {
            let run = next..self.run_end(next);
            self.tuck(&run);
            next = run.end
        }
        let mut heights = std::mem::take(&mut self.heights);
        heights.rebuild((0..self.docs.len()).map(|i| self.entry(i)));
        self.heights = heights;
    }
    /// Counts a new last doc in. It can fold the messages before it.
    pub(crate) fn grow(&mut self) {
        let last = self.docs.len() - 1;
        let run = self.run(last);
        self.tuck(&run);
        let entry = self.entry(last);
        self.heights.push(entry);
        for i in (run.start..last).rev() {
            let entry = self.entry(i);
            if !self.heights.set(i, entry) {
                break;
            }
        }
    }
    /// What Copy on docs[i] copies: what is shown of its turn. Answers are
    /// joined by a blank line, as a live turn's would read; the parts of a
    /// split record come back unchanged.
    pub fn turn_text(&self, i: usize) -> String {
        let drawn = self.run(i).filter(|&j| !self.hidden(j));
        drawn
            .map(|j| &self.docs[j].raw)
            .fold(String::new(), |mut text, raw| {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push_str("\n\n")
                }
                text.push_str(raw);
                text
            })
    }
}
