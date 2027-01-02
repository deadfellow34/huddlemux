//! The provider owns row order. A filter takes a snapshot of matching numbers
//! so a status transition cannot move the row being clicked.
use super::{Agent, Status};
use crate::{
    seek::plain,
    story::crew::{short::folded, state},
};

/// The states that occur, in the words of the rows, and how many there are of each. What
/// waits for the user comes first.
pub(crate) fn chips(rows: &[Agent]) -> Vec<(&'static str, usize)> {
    let order = |a: &Agent| match a.status {
        Status::Waiting if a.permission_wait => 0,
        Status::Waiting => 1,
        Status::Running => 2,
        Status::Failed => 3,
        Status::Lost => 4,
        Status::Stopped => 5,
        Status::Idle => 6,
        Status::Complete => 7,
    };
    let mut told: Vec<(u8, &str, usize)> = Vec::new();
    for a in rows {
        match told.iter_mut().find(|(_, word, _)| *word == state(a)) {
            Some((.., count)) => *count += 1,
            None => told.push((order(a), state(a), 1)),
        }
    }
    told.sort_by_key(|(order, ..)| *order);
    told.into_iter().map(|(_, word, n)| (word, n)).collect()
}

#[derive(Default)]
pub(crate) struct RosterView {
    pub query: String,
    /// The word of a state.
    pub filter: Option<&'static str>,
    selected: Vec<u64>,
    pub collapsed: Vec<u64>,
}

impl RosterView {
    pub fn select(&mut self, rows: &[Agent], filter: &'static str) {
        self.filter = (self.filter != Some(filter)).then_some(filter);
        self.selected = rows
            .iter()
            .filter(|r| state(r) == filter)
            .map(|r| r.number)
            .collect();
    }
    pub fn toggle(&mut self, number: u64) {
        if self.collapsed.contains(&number) {
            self.collapsed.retain(|&n| n != number);
        } else {
            self.collapsed.push(number);
        }
    }
    /// The rows that are shown while the one at `current` is open, and how many more stand in
    /// the line of those that are done. Whoever looks for one sees all that fit.
    pub fn list(&self, rows: &[Agent], current: usize, open: bool) -> (Vec<(usize, usize)>, usize) {
        let mut tree = self.tree(rows);
        if self.filter.is_some() || !self.query.trim().is_empty() {
            return (tree, 0);
        }
        let quiet = folded(rows, rows.get(current).map(|a| a.number));
        let count = quiet.iter().filter(|q| **q).count();
        let (mut shown, done): (Vec<_>, Vec<_>) = tree.drain(..).partition(|(i, _)| !quiet[*i]);
        if open {
            shown.extend(done)
        }
        (shown, count)
    }
    pub fn tree(&self, rows: &[Agent]) -> Vec<(usize, usize)> {
        let query = plain(self.query.trim());
        if self.filter.is_some() || !query.is_empty() {
            return rows
                .iter()
                .enumerate()
                .filter(|(_, r)| self.filter.is_none() || self.selected.contains(&r.number))
                .filter(|(_, r)| {
                    let has = |name: &str| plain(name).contains(&query);
                    has(&r.name()) || has(&r.title)
                })
                .map(|(i, _)| (i, 0))
                .collect();
        }
        // Traverse hidden descendants too, so fallback roots only recover cycles.
        let mut seen = vec![false; rows.len()];
        let mut out = Vec::new();
        let roots =
            (0..rows.len()).filter(|&i| !rows.iter().any(|r| Some(r.number) == rows[i].parent));
        for root in roots.chain(0..rows.len()) {
            let mut stack = vec![(root, 0, true)];
            while let Some((i, depth, visible)) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                if visible {
                    out.push((i, depth));
                }
                let number = rows[i].number;
                let show = visible && !self.collapsed.contains(&number);
                for (child, r) in rows.iter().enumerate().rev() {
                    if r.parent == Some(number) {
                        stack.push((child, depth + 1, show));
                    }
                }
            }
        }
        out
    }
}
