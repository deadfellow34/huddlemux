//! The order in a row: so that few lines cross, that a group stays together, and that two
//! groups have the same order in every row.
use super::rows::Cell;

const SWEEPS: usize = 18;
/// So many cells are still tried in pairs.
const PAIRS: usize = 1500;

pub struct Net<'a> {
    pub cells: &'a [Cell],
    /// The group around each group.
    pub parents: &'a [Option<usize>],
    /// The cells above and below each one that it is joined with.
    pub up: &'a [Vec<usize>],
    pub down: &'a [Vec<usize>],
}
impl Net<'_> {
    pub fn order(&self, rows: usize) -> Vec<Vec<usize>> {
        let mut order = self.first(rows);
        self.sort(&mut order, |_, own| own);
        let (mut best, mut fewest) = (order.clone(), self.crossings(&order));
        for sweep in 0..SWEEPS {
            if fewest == 0 {
                break;
            }
            let place = self.places(&order);
            let mean = |all: &[usize], own: f32| match all.len() {
                0 => own,
                n => all.iter().map(|c| place[*c]).sum::<f32>() / n as f32,
            };
            self.sort(&mut order, |cell, own| match sweep % 3 {
                0 => mean(&self.up[cell], own),
                1 => mean(&self.down[cell], own),
                _ => (mean(&self.up[cell], own) + mean(&self.down[cell], own)) / 2.,
            });
            self.pairs(&mut order);
            let now = self.crossings(&order);
            if now < fewest {
                (best, fewest) = (order.clone(), now)
            }
        }
        best
    }
    /// As they are met on the way down.
    fn first(&self, rows: usize) -> Vec<Vec<usize>> {
        let mut order = vec![Vec::new(); rows];
        let mut seen = vec![false; self.cells.len()];
        let mut starts: Vec<usize> = (0..self.cells.len()).collect();
        starts.sort_by_key(|c| self.cells[*c].row);
        for start in starts {
            let mut stack = vec![start];
            while let Some(c) = stack.pop() {
                if std::mem::replace(&mut seen[c], true) {
                    continue;
                }
                order[self.cells[c].row].push(c);
                stack.extend(self.down[c].iter().rev())
            }
        }
        order
    }
    /// The middle of each cell when the rows are as narrow as they can be.
    fn places(&self, order: &[Vec<usize>]) -> Vec<f32> {
        let mut place = vec![0.; self.cells.len()];
        for row in order {
            let room = |c: &usize| self.cells[*c].wide + 24.;
            let mut at = -row.iter().map(room).sum::<f32>() / 2.;
            for c in row {
                place[*c] = at + room(c) / 2.;
                at += room(c)
            }
        }
        place
    }
    /// Sorts every row by the place that each cell wants. A group wants the middle of what
    /// its cells want, which is the same in all rows.
    fn sort(&self, order: &mut [Vec<usize>], wants: impl Fn(usize, f32) -> f32) {
        let place = self.places(order);
        let want: Vec<f32> = (0..place.len()).map(|c| wants(c, place[c])).collect();
        let mut teams = vec![(0f32, 0usize); self.parents.len()];
        for (c, cell) in self.cells.iter().enumerate() {
            for team in self.above(cell.team) {
                teams[team].0 += want[c];
                teams[team].1 += 1
            }
        }
        let teams: Vec<f32> = teams
            .iter()
            .map(|(sum, n)| sum / (*n).max(1) as f32)
            .collect();
        for row in order {
            *row = self.within(std::mem::take(row), None, &want, &teams, 0)
        }
    }
    fn above(&self, team: Option<usize>) -> impl Iterator<Item = usize> {
        std::iter::successors(team, |t| self.parents[*t]).take(16)
    }
    /// Sorts cells that are all in this group.
    fn within(
        &self,
        row: Vec<usize>,
        team: Option<usize>,
        want: &[f32],
        teams: &[f32],
        deep: usize,
    ) -> Vec<usize> {
        let child = |c: usize| {
            self.above(self.cells[c].team)
                .find(|t| self.parents[*t] == team)
        };
        let mut parts: Vec<(f32, usize, Vec<usize>)> = Vec::new();
        for c in row {
            // One that lies in the group itself has no group below it.
            let inner = child(c).filter(|_| self.cells[c].team != team && deep < 16);
            let known = inner.and_then(|t| parts.iter().position(|(_, own, _)| *own == t));
            match (inner, known) {
                (_, Some(n)) => parts[n].2.push(c),
                (Some(t), None) => parts.push((teams[t], t, vec![c])),
                (None, None) => parts.push((want[c], usize::MAX, vec![c])),
            }
        }
        parts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let parts = parts.into_iter().map(|(_, t, cells)| match t {
            usize::MAX => cells,
            t => self.within(cells, Some(t), want, teams, deep + 1),
        });
        parts.flatten().collect()
    }
    /// Changes two neighbours of one group when fewer lines cross then.
    fn pairs(&self, order: &mut [Vec<usize>]) {
        if self.cells.len() > PAIRS {
            return;
        }
        let mut place = vec![0; self.cells.len()];
        for row in order.iter() {
            row.iter().enumerate().for_each(|(n, c)| place[*c] = n)
        }
        // How many lines cross when `a` stands left of `b`.
        let cross = |place: &[usize], a: usize, b: usize| {
            let count = |a: &[usize], b: &[usize]| {
                let over = |p: usize| b.iter().filter(|c| place[**c] < p).count();
                a.iter().map(|c| over(place[*c])).sum::<usize>()
            };
            count(&self.up[a], &self.up[b]) + count(&self.down[a], &self.down[b])
        };
        for _ in 0..4 {
            let mut better = false;
            for row in order.iter_mut() {
                for n in 1..row.len() {
                    let (a, b) = (row[n - 1], row[n]);
                    let same = self.cells[a].team == self.cells[b].team;
                    if same && cross(&place, b, a) < cross(&place, a, b) {
                        row.swap(n - 1, n);
                        (place[a], place[b]) = (n, n - 1);
                        better = true
                    }
                }
            }
            if !better {
                break;
            }
        }
    }
    pub fn crossings(&self, order: &[Vec<usize>]) -> usize {
        let mut place = vec![0; self.cells.len()];
        for row in order {
            row.iter().enumerate().for_each(|(n, c)| place[*c] = n)
        }
        let mut all = 0;
        for (row, next) in order.iter().zip(order.iter().skip(1)) {
            // Counts for every line the ones before it that end further right.
            let mut ends = vec![0usize; next.len() + 1];
            let mut before = 0;
            for c in row {
                let mut to: Vec<usize> = self.down[*c].iter().map(|d| place[*d]).collect();
                to.sort_unstable();
                for &p in &to {
                    let (mut n, mut left) = (p + 1, 0);
                    while n > 0 {
                        left += ends[n];
                        n &= n - 1
                    }
                    all += before - left
                }
                for p in to {
                    let mut n = p + 1;
                    while n < ends.len() {
                        ends[n] += 1;
                        n += n & n.wrapping_neg()
                    }
                    before += 1
                }
            }
        }
        all
    }
}
