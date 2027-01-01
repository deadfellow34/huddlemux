//! Where each cell stands across its row: near to what it is joined with, and apart from its
//! neighbours. The left and the right edge of a group are the same in all its rows.
use super::rows::{Cell, Kind};

/// Rounds in which the cells are drawn to each other.
const ROUNDS: usize = 160;
/// A line that goes aside less than this looks like a mistake.
const KINK: f32 = 16.;

type Positions = (Vec<f32>, Vec<(f32, f32)>);

pub struct Pads {
    /// Room in a group before and behind what is in it.
    pub start: f32,
    pub end: f32,
    /// The least room from edge to edge, for its title.
    pub least: f32,
}
/// `b` stands so much behind `a`.
#[derive(Clone, Copy, Debug)]
struct Gap {
    a: usize,
    b: usize,
    by: f32,
}
pub struct Across<'a> {
    pub cells: &'a [Cell],
    pub order: &'a [Vec<usize>],
    /// For each cell the ones above and below that it is joined with, and how far their middles
    /// are to stand from its own.
    pub joints: Vec<[Vec<(usize, f32)>; 2]>,
    pub parents: &'a [Option<usize>],
    pub pads: &'a [Pads],
}
impl Across<'_> {
    /// Edges of groups are numbered behind the cells: first the left one, then the right one.
    fn left(&self, team: usize) -> usize {
        self.cells.len() + 2 * team
    }
    fn right(&self, team: usize) -> usize {
        self.left(team) + 1
    }
    /// The groups around a cell, the outermost first.
    fn path(&self, cell: usize) -> Vec<usize> {
        let up = |t: &usize| self.parents[*t];
        let mut path: Vec<_> = std::iter::successors(self.cells[cell].team, up)
            .take(16)
            .collect();
        path.reverse();
        path
    }
    /// The room between two things side by side.
    fn apart(&self, a: usize, b: usize) -> f32 {
        let line = |n: usize| {
            self.cells
                .get(n)
                .is_some_and(|c| matches!(c.kind, Kind::Bend(_)))
        };
        let half = |n: usize| self.cells.get(n).map_or(0., |c| c.wide / 2.);
        let room = match (line(a), line(b)) {
            (true, true) => 16.,
            (true, false) | (false, true) => 22.,
            _ => super::APART,
        };
        half(a) + half(b) + room
    }
    fn gaps(&self) -> Vec<Gap> {
        let mut gaps = Vec::new();
        let half = |n: usize| self.cells.get(n).map_or(0., |c| c.wide / 2.);
        for row in self.order {
            let (mut last, mut around): (Option<usize>, Vec<usize>) = (None, Vec::new());
            // `inner`: whether the step goes in or out of a group.
            let mut step = |last: &mut Option<usize>, next: usize, inner: Option<f32>| {
                if let Some(a) = last.replace(next) {
                    let by = match inner {
                        Some(pad) => pad + half(a) + half(next),
                        None => self.apart(a, next),
                    };
                    gaps.push(Gap { a, b: next, by })
                }
            };
            for &c in row {
                let path = self.path(c);
                let same = path.iter().zip(&around).take_while(|(a, b)| a == b).count();
                for t in around[same..].iter().rev() {
                    step(&mut last, self.right(*t), Some(self.pads[*t].end))
                }
                for (n, t) in path[same..].iter().enumerate() {
                    let outer = (n + same).checked_sub(1).map(|n| path[n]);
                    let first = outer.is_some_and(|t| last == Some(self.left(t)));
                    let pad = outer.filter(|_| first).map(|t| self.pads[t].start);
                    step(&mut last, self.left(*t), pad)
                }
                let own = path.last().filter(|t| last == Some(self.left(**t)));
                step(&mut last, c, own.map(|t| self.pads[*t].start));
                around = path
            }
            for t in around.iter().rev() {
                step(&mut last, self.right(*t), Some(self.pads[*t].end))
            }
        }
        for (t, pads) in self.pads.iter().enumerate() {
            gaps.push(Gap {
                a: self.left(t),
                b: self.right(t),
                by: pads.least,
            })
        }
        gaps
    }
    /// The middles of the cells, and the edges of the groups. None when the gaps go round in
    /// a circle, which the order of the rows leaves no way for. `before` are places to begin
    /// with, or nothing.
    pub fn places(&self, before: &[f32]) -> Option<Positions> {
        let gaps = self.gaps();
        let count = self.cells.len() + 2 * self.pads.len();
        let sorted = sorted(count, &gaps)?;
        let mut at = before.to_vec();
        at.resize(count, 0.);
        push(&mut at, &sorted, &gaps);
        // Inner groups come before the ones around them.
        let mut teams: Vec<usize> = (0..self.pads.len()).collect();
        let deep = |t: usize| {
            std::iter::successors(Some(t), |t| self.parents[*t])
                .take(16)
                .count()
        };
        teams.sort_by_key(|t| std::cmp::Reverse(deep(*t)));
        let rounds = if self.cells.len() > 1200 {
            ROUNDS / 3
        } else {
            ROUNDS
        };
        let first = if before.is_empty() { 0 } else { rounds * 2 / 3 };
        for round in first..rounds {
            self.pull(&mut at, round, rounds);
            self.tight(&mut at, &teams, &gaps, false);
            for _ in 0..6 {
                let mut moved = false;
                for gap in &gaps {
                    let lacks = gap.by - (at[gap.b] - at[gap.a]);
                    if lacks > 0.01 {
                        at[gap.a] -= lacks / 2.;
                        at[gap.b] += lacks / 2.;
                        moved = true
                    }
                }
                if !moved {
                    break;
                }
            }
        }
        push(&mut at, &sorted, &gaps);
        self.straight(&mut at, &gaps);
        self.tight(&mut at, &teams, &gaps, true);
        let edges = (0..self.pads.len()).map(|t| (at[self.left(t)], at[self.right(t)]));
        let edges: Vec<_> = edges.collect();
        at.truncate(self.cells.len());
        at.iter().all(|u| u.is_finite()).then_some((at, edges))
    }
    /// Draws every cell towards the ones it is joined with.
    fn pull(&self, at: &mut [f32], round: usize, rounds: usize) {
        let line = |c: usize| !matches!(self.cells[c].kind, Kind::Item(_));
        for n in 0..self.cells.len() {
            // Every second round goes from the last row to the first.
            let c = if round.is_multiple_of(2) {
                n
            } else {
                self.cells.len() - 1 - n
            };
            let [up, down] = &self.joints[c];
            let near: [&[(usize, f32)]; 2] = match (round * 3 / rounds, round % 2) {
                (0, 0) if !up.is_empty() => [up, &[]],
                (0, 1) if !down.is_empty() => [down, &[]],
                _ => [up, down],
            };
            let (mut sum, mut weight) = (0., 0.);
            for &(other, by) in near.into_iter().flatten() {
                // Long lines are to be straight.
                let own = match (line(c), line(other)) {
                    (true, true) => 8.,
                    (false, false) => 1.,
                    _ => 2.,
                };
                sum += (at[other] - by) * own;
                weight += own
            }
            if weight > 0. {
                at[c] += (sum / weight - at[c]) * 0.85
            }
        }
    }
    /// A box with only one line goes the last little way, so that the line has no kink.
    fn straight(&self, at: &mut [f32], gaps: &[Gap]) {
        let mut room = vec![(f32::MIN, f32::MAX); at.len()];
        for gap in gaps {
            room[gap.b].0 = room[gap.b].0.max(at[gap.a] + gap.by);
            room[gap.a].1 = room[gap.a].1.min(at[gap.b] - gap.by)
        }
        for (c, [up, down]) in self.joints.iter().enumerate() {
            let (([(other, by)], []) | ([], [(other, by)])) = (&up[..], &down[..]) else {
                continue;
            };
            let to = at[*other] - by;
            // Two neighbours that both move could meet, so each has half of the room.
            let (low, high) = ((room[c].0 + at[c]) / 2., (room[c].1 + at[c]) / 2.);
            if (to - at[c]).abs() < KINK && (low..=high).contains(&to) {
                at[c] = to
            }
        }
    }
    /// Lays the edges of the groups close around what is in them.
    fn tight(&self, at: &mut [f32], teams: &[usize], gaps: &[Gap], last: bool) {
        for &t in teams {
            let (left, right) = (self.left(t), self.right(t));
            let (mut low, mut high) = (f32::MAX, f32::MIN);
            for gap in gaps {
                if gap.a == left && gap.b != right {
                    low = low.min(at[gap.b] - gap.by)
                }
                if gap.b == right && gap.a != left {
                    high = high.max(at[gap.a] + gap.by)
                }
            }
            if low > high {
                continue;
            }
            let lacks = self.pads[t].least - (high - low);
            if lacks > 0. {
                if last {
                    // Only within the room it has already.
                    low = low.min(at[right] - self.pads[t].least).max(at[left]);
                    high = high.max(low + self.pads[t].least)
                } else {
                    low -= lacks / 2.;
                    high += lacks / 2.
                }
            }
            (at[left], at[right]) = (low, high)
        }
    }
}
/// Moves everything right until each gap is kept.
fn push(at: &mut [f32], sorted: &[usize], gaps: &[Gap]) {
    let mut into: Vec<Vec<&Gap>> = vec![Vec::new(); at.len()];
    gaps.iter().for_each(|gap| into[gap.b].push(gap));
    for &n in sorted {
        let least = into[n].iter().map(|gap| at[gap.a] + gap.by);
        at[n] = least.fold(at[n], f32::max)
    }
}
fn sorted(count: usize, gaps: &[Gap]) -> Option<Vec<usize>> {
    let (mut out, mut waits) = (vec![Vec::new(); count], vec![0; count]);
    for gap in gaps {
        out[gap.a].push(gap.b);
        waits[gap.b] += 1
    }
    let mut sorted: Vec<usize> = (0..count).filter(|n| waits[*n] == 0).collect();
    let mut at = 0;
    while let Some(&n) = sorted.get(at) {
        at += 1;
        for &b in &out[n] {
            waits[b] -= 1;
            if waits[b] == 0 {
                sorted.push(b)
            }
        }
    }
    (sorted.len() == count).then_some(sorted)
}
