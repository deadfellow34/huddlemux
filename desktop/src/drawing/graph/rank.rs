//! In which row each box stands: below everything that leads to it.

/// A line from one box to another, and the rows between them at least.
#[derive(Clone, Copy, Debug)]
pub struct Way {
    pub from: usize,
    pub to: usize,
    pub least: usize,
}
/// The lines that go back up. Without them there is no circle.
pub fn back(count: usize, ways: &[Way]) -> Vec<bool> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut entered = vec![false; count];
    for (n, way) in ways.iter().enumerate() {
        out[way.from].push(n);
        entered[way.to] = true
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Seen {
        No,
        Open,
        Done,
    }
    let (mut seen, mut back) = (vec![Seen::No; count], vec![false; ways.len()]);
    // What nothing leads to comes first, then the rest as it was written.
    let first = (0..count).filter(|n| !entered[*n]);
    for start in first.chain(0..count) {
        if seen[start] != Seen::No {
            continue;
        }
        seen[start] = Seen::Open;
        let mut stack = vec![(start, 0)];
        while let Some((n, next)) = stack.last_mut() {
            let Some(&way) = out[*n].get(*next) else {
                seen[*n] = Seen::Done;
                stack.pop();
                continue;
            };
            *next += 1;
            let to = ways[way].to;
            match seen[to] {
                Seen::Open => back[way] = true,
                Seen::Done => {}
                Seen::No => {
                    seen[to] = Seen::Open;
                    stack.push((to, 0))
                }
            }
        }
    }
    back
}
/// The rows, counted from 0. `ways` have no circle.
pub fn rows(count: usize, ways: &[Way]) -> Vec<usize> {
    let (mut into, mut out) = (vec![Vec::new(); count], vec![Vec::new(); count]);
    for way in ways {
        out[way.from].push((way.to, way.least));
        into[way.to].push((way.from, way.least))
    }
    let mut waits: Vec<usize> = into.iter().map(Vec::len).collect();
    let mut sorted: Vec<usize> = (0..count).filter(|n| waits[*n] == 0).collect();
    let mut row = vec![0; count];
    let mut at = 0;
    while let Some(&n) = sorted.get(at) {
        at += 1;
        for &(to, least) in &out[n] {
            row[to] = row[to].max(row[n] + least);
            waits[to] -= 1;
            if waits[to] == 0 {
                sorted.push(to)
            }
        }
    }
    // One with more lines down than up comes nearer to what it leads to.
    for _ in 0..3 {
        for &n in sorted.iter().rev() {
            let down = out[n]
                .iter()
                .map(|(to, least)| row[*to].saturating_sub(*least));
            if let Some(low) = down.min().filter(|_| out[n].len() > into[n].len()) {
                row[n] = row[n].max(low)
            }
        }
        for &n in &sorted {
            let up = into[n].iter().map(|(from, least)| row[*from] + least);
            if let Some(high) = up.max().filter(|_| into[n].len() > out[n].len()) {
                row[n] = high
            }
        }
    }
    let first = row.iter().copied().min().unwrap_or(0);
    row.iter_mut().for_each(|row| *row -= first);
    row
}
