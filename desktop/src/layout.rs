//! Pixel ranges for the history and the archive. Only visible rows become widgets.
use std::ops::Range;

/// Space between messages of different turns.
pub const GAP: f32 = 30.;
/// Space between answers of one provider turn (history keeps one message per
/// provider record), close to the paragraph spacing so they read as one reply.
pub const RUN_GAP: f32 = 14.;
/// Heading of a section in the sidebar.
pub const HEADER: f32 = 32.;
/// A chat in the sidebar: title, project and state.
pub const CARD: f32 = 52.;
/// A row of a menu or of the search results.
pub const ROW: f32 = 34.;

/// A message as the spacing rule sees it.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    /// A provider answer from history: not a question, not a live attempt.
    pub answer: bool,
    /// The local day it was written on, when known and day headings are
    /// shown; None otherwise.
    pub day: Option<i64>,
}

/// `cur` continues the turn of `prev`: two history answers in a row with no
/// day heading between them. A heading can only sit above a dated message
/// whose day differs from the last dated one, so an undated `cur` always
/// joins and a dated `cur` after an undated `prev` never does.
pub fn joins(prev: Slot, cur: Slot) -> bool {
    let same_day = match (prev.day, cur.day) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(a), Some(b)) => a == b,
    };
    prev.answer && cur.answer && same_day
}

/// Space above message `index`: none above the first one, RUN_GAP inside a
/// turn, GAP elsewhere.
pub fn gap(index: usize, joined: bool) -> f32 {
    match (index, joined) {
        (0, _) => 0.,
        (_, true) => RUN_GAP,
        _ => GAP,
    }
}

#[derive(Default)]
pub struct Heights {
    // Older pages grow in reverse order, leaving measured rows untouched.
    early: Tree,
    later: Tree,
}
#[derive(Default)]
struct Tree {
    // Fenwick tree of positive, measured heights. Updating one early row in
    // a long archive must not invalidate every following prefix. In the
    // message list entry i is the space above message i plus its measured
    // height, so the spacers window() returns match the drawn list exactly.
    sums: Vec<f64>,
}
impl Tree {
    pub fn clear(&mut self) {
        self.sums.clear();
    }
    /// Build a complete list in one pass, reusing its previous storage.
    /// Each finished subtree adds its sum to the next larger one.
    pub fn rebuild(&mut self, heights: impl Iterator<Item = f32>) {
        self.sums.clear();
        self.sums.extend(heights.map(f64::from));
        for i in 0..self.sums.len() {
            let parent = i | (i + 1);
            if parent < self.sums.len() {
                self.sums[parent] += self.sums[i];
            }
        }
    }
    fn prefix(&self, mut n: usize) -> f64 {
        let mut y = 0.;
        while n > 0 {
            y += self.sums[n - 1];
            n &= n - 1;
        }
        y
    }
    pub fn total(&self) -> f64 {
        self.prefix(self.sums.len())
    }
    pub fn push(&mut self, h: f32) {
        let i = self.sums.len() + 1;
        self.sums
            .push(self.total() - self.prefix(i & (i - 1)) + f64::from(h));
    }
    pub fn adjust(&mut self, index: usize, delta: f32) {
        let mut i = index + 1;
        while i <= self.sums.len() {
            self.sums[i - 1] += f64::from(delta);
            i += i & i.wrapping_neg();
        }
    }
    fn boundary(&self, mut y: f64, inclusive: bool) -> usize {
        let mut n = 0;
        let mut step = self.sums.len().next_power_of_two();
        while step != 0 {
            if let Some(&height) = self.sums.get(n + step - 1)
                && (height < y || (inclusive && height == y))
            {
                n += step;
                y -= height;
            }
            step >>= 1;
        }
        n
    }
}
impl Heights {
    pub fn len(&self) -> usize {
        self.early.sums.len() + self.later.sums.len()
    }
    pub fn clear(&mut self) {
        self.early.clear();
        self.later.clear();
    }
    pub fn rebuild(&mut self, heights: impl Iterator<Item = f32>) {
        self.early.clear();
        self.later.rebuild(heights);
    }
    pub fn total(&self) -> f64 {
        self.early.total() + self.later.total()
    }
    pub fn push(&mut self, height: f32) {
        self.later.push(height);
    }
    pub fn prepend(&mut self, height: f32) {
        self.early.push(height);
    }
    fn prefix(&self, n: usize) -> f64 {
        let start = self.early.sums.len();
        if n < start {
            self.early.total() - self.early.prefix(start - n)
        } else {
            self.early.total() + self.later.prefix(n - start)
        }
    }
    pub fn adjust(&mut self, index: usize, delta: f32) {
        let start = self.early.sums.len();
        if index < start {
            self.early.adjust(start - 1 - index, delta)
        } else {
            self.later.adjust(index - start, delta)
        }
    }
    /// Gives an entry another height. False when it has that already.
    pub fn set(&mut self, index: usize, h: f32) -> bool {
        let old = (self.prefix(index + 1) - self.prefix(index)) as f32;
        let changed = (h - old).abs() > 0.01;
        if changed {
            self.adjust(index, h - old)
        }
        changed
    }
    /// The first entry of which something shows when `offset` pixels are left
    /// under a view of this height.
    pub fn first(&self, offset: f32, height: f32) -> usize {
        let top = self.total() - f64::from(height) - f64::from(offset);
        self.boundary(top.max(0.), true)
    }
    pub fn after(&self, i: usize) -> f32 {
        (self.total() - self.prefix(i + 1)) as f32
    }
    fn boundary(&self, y: f64, inclusive: bool) -> usize {
        let n = self.early.sums.len();
        let before = self.early.total();
        if y < before || (!inclusive && y == before) {
            // The early tree is indexed from the other end. The prefix
            // crossing this pixel belongs to the preceding (zero-based) row.
            n.saturating_sub(1 + self.early.boundary(before - y, !inclusive))
        } else {
            n + self.later.boundary(y - before, inclusive)
        }
    }
    pub fn window(&self, offset: f32, height: f32, tail: bool) -> (Range<usize>, f32, f32) {
        let height = f64::from(height);
        let max = (self.total() - height).max(0.);
        let offset = f64::from(offset).clamp(0., max);
        // Keep the same widgets across small scroll steps. Only round the
        // overscan centre, never the viewport or the measured spacers.
        let y = if tail {
            max - (offset / 224.).round() * 224.
        } else {
            offset
        };
        let buffer = if tail { 200. } else { 160. };
        let low = self.boundary(y - buffer, true);
        let high = (1 + self.boundary(y + height + buffer, false))
            .min(self.early.sums.len() + self.later.sums.len());
        (
            low..high,
            self.prefix(low) as f32,
            (self.total() - self.prefix(high)) as f32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuilding_a_sidebar_matches_pushing_even_after_it_folds_and_reopens() {
        let mut rebuilt = Heights::default();
        for n in [1203, 6, 0, 1, 512] {
            let heights = (0..n).map(|i| if i % 9 == 0 { HEADER } else { CARD });
            let mut pushed = Heights::default();
            for h in heights.clone() {
                pushed.push(h);
            }
            rebuilt.rebuild(heights);
            assert_eq!(rebuilt.later.sums, pushed.later.sums);
            for offset in [0., 481., 25000., 55000.] {
                assert_eq!(
                    rebuilt.window(offset, 760., false),
                    pushed.window(offset, 760., false)
                );
            }
        }
    }

    fn slot(answer: bool, day: Option<i64>) -> Slot {
        Slot { answer, day }
    }
    /// The space above every message of a list, as Tab::gap applies the rule.
    fn gaps(slots: &[Slot]) -> Vec<f32> {
        (0..slots.len())
            .map(|i| gap(i, i > 0 && joins(slots[i - 1], slots[i])))
            .collect()
    }

    #[test]
    fn answers_of_one_turn_sit_closer_than_messages_of_different_turns() {
        let (question, answer) = (slot(false, Some(1)), slot(true, Some(1)));
        assert_eq!(
            gaps(&[question, answer, answer, answer, question, answer]),
            [0., GAP, RUN_GAP, RUN_GAP, GAP, GAP]
        );
        assert!(!joins(question, answer) && !joins(answer, question));
        assert!(!joins(question, question));
        // A day change starts a new block. An undated answer gets no
        // heading and joins; a dated one after it may get one and splits.
        let (next, undated) = (slot(true, Some(2)), slot(true, None));
        assert_eq!(
            gaps(&[answer, next, next, undated, undated, next]),
            [0., GAP, RUN_GAP, RUN_GAP, RUN_GAP, GAP]
        );
        // The first message never has space above it.
        assert_eq!(gap(0, false), 0.);
    }

    #[test]
    fn earlier_pages_match_a_full_rebuild_at_every_pixel() {
        let sizes = [0., 109., 0., 168., 139., 168., 0., 139., 168., 119.];
        let mut expected = Heights::default();
        expected.rebuild(sizes.iter().copied());
        for split in 0..=sizes.len() {
            let mut h = Heights::default();
            h.rebuild(sizes[split..].iter().copied());
            for &v in sizes[..split].iter().rev() {
                h.prepend(v)
            }
            for px in -1..=1011 {
                for eq in [false, true] {
                    assert_eq!(
                        h.boundary(px as f64, eq),
                        expected.boundary(px as f64, eq),
                        "{split}, {px}, {eq}"
                    );
                }
            }
        }
    }
    #[test]
    fn random_edits_keep_pixel_boundaries() {
        let mut h = Heights::default();
        let mut sizes = vec![40.; 1023];
        for &size in &sizes {
            h.push(size);
        }
        for i in 0..512 {
            let j = (i * 151) % sizes.len();
            let delta = (i % 70) as f32 - 20.;
            sizes[j] += delta;
            h.adjust(j, delta);
            let y = sizes[..=j].iter().sum::<f32>();
            assert_eq!(h.boundary(f64::from(y), true), j + 1);
            assert_eq!(h.boundary(f64::from(y), false), j);
        }
    }

    #[test]
    fn archive_spacers_match_the_full_height_even_after_filtering() {
        let mut heights = Heights::default();
        for _ in 0..4 {
            heights.push(HEADER);
            for _ in 0..2500 {
                heights.push(ROW)
            }
        }
        for y in [0., 14_000., 295_000., 730_000.] {
            let (window, before, after) = heights.window(y, 768., false);
            let drawn: f32 = window
                .clone()
                .map(|i| if i % 2501 == 0 { HEADER } else { ROW })
                .sum();
            assert_eq!(before + drawn + after, 4. * HEADER + 10000. * ROW);
            assert!(window.len() <= ((768. + 320.) / ROW).ceil() as usize + 2);
        }
        heights.clear();
        heights.push(ROW);
        assert_eq!(heights.window(100_000., 600., false), (0..1, 0., 0.));
    }

    #[test]
    fn scroll_bands_cover_the_viewport_in_both_directions() {
        let mut h = Heights::default();
        for i in 0..10000 {
            h.push(if i % 23 == 0 { 2200. } else { 72. });
        }
        for height in [340., 600., 850.] {
            for y in (0..20_000).step_by(7) {
                let (_, top, bottom) = h.window(y as f32, height, true);
                assert!(bottom <= y as f32 && top + height + y as f32 <= h.total() as f32);
            }
        }
    }
    #[test]
    fn prepending_and_remeasuring_older_messages_preserves_the_tail_anchor() {
        let mut h = Heights::default();
        for i in 0..500 {
            h.push(85. + (i % 7) as f32);
        }
        let (range, top, bottom) = h.window(3_500., 600., true);
        h.adjust(0, 75.);
        assert_eq!(
            h.window(3_500., 600., true),
            (range.clone(), top + 75., bottom)
        );
        let mut history = Heights::default();
        history.push(317.);
        for i in 0..500 {
            history.push(85. + (i % 7) as f32);
        }
        assert_eq!(
            history.window(3_500., 600., true),
            (range.start + 1..range.end + 1, top + 317., bottom)
        );
    }
}
