//! Places boxes in rows, and leads the lines between them past the others. `u` runs along a
//! row and `v` from row to row; only at the end they become places on the page.
mod lines;

use super::{
    Look, PAD, TITLE, Way,
    order::Net,
    place::{Across, Pads},
    rank,
};
use crate::drawing::scene::Step;
use iced::{Point, Rectangle, Size, Vector};
use std::collections::HashSet;

/// Room between two rows, and between two when the words on lines have rows of their own.
const GAP: f32 = 44.;
const HALF: f32 = 22.;
/// The straight part of a line at its ends, where its tip is.
const LEAD: f32 = 10.;
/// How much further apart two rows are at most when a line between them goes far aside.
const SWING: f32 = 34.;
/// How far a line from a box to itself reaches out.
const LOOP: f32 = 30.;
/// With more cells than this it takes too long.
const CELLS: usize = 7000;

pub struct Item {
    pub size: Size,
    pub team: Option<usize>,
    /// None for a group that was placed before.
    pub look: Option<Look>,
}
/// A group whose boxes are joined with others outside of it.
pub struct Team {
    pub parent: Option<usize>,
    pub title: Size,
}
pub struct Link {
    pub edge: usize,
    pub from: usize,
    pub to: usize,
    /// The group that it ends at instead of the box.
    pub teams: [Option<usize>; 2],
    pub label: Size,
    pub least: usize,
    /// Numbers stand at its ends.
    pub counted: bool,
    /// How long its longer tip is.
    pub tip: f32,
}
/// A part of the way of a line, or the middle of the words on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bend {
    Step(Step),
    Label(Point),
}
impl Bend {
    fn map(self, to: impl Fn(Point) -> Point) -> Self {
        match self {
            Self::Label(p) => Self::Label(to(p)),
            Self::Step(step) => Self::Step(match step {
                Step::Move(p) => Step::Move(to(p)),
                Step::Line(p) => Step::Line(to(p)),
                Step::Quad(a, b) => Step::Quad(to(a), to(b)),
                Step::Curve(a, b, c) => Step::Curve(to(a), to(b), to(c)),
                Step::Close => Step::Close,
            }),
        }
    }
    pub fn moved(self, by: Vector) -> Self {
        self.map(|p| p + by)
    }
    /// Its last point.
    pub fn far(&self) -> Point {
        match self {
            Self::Label(p) => *p,
            Self::Step(Step::Move(p) | Step::Line(p) | Step::Quad(_, p) | Step::Curve(_, _, p)) => {
                *p
            }
            Self::Step(Step::Close) => Point::ORIGIN,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Item(usize),
    /// Where a line passes a row.
    Bend(usize),
    Label(usize),
    /// Keeps the place of a group in a row in which it has nothing.
    Blank,
}
#[derive(Clone, Debug)]
pub struct Cell {
    pub kind: Kind,
    pub row: usize,
    pub team: Option<usize>,
    pub wide: f32,
    pub high: f32,
}
/// The parts of a page that are joined with each other, each as the numbers of its items.
pub fn apart(items: &[Item], links: &[Link], teams: &[Team]) -> Vec<Vec<usize>> {
    let mut root: Vec<usize> = (0..items.len() + teams.len()).collect();
    fn top(root: &mut [usize], mut n: usize) -> usize {
        while root[n] != n {
            root[n] = root[root[n]];
            n = root[n]
        }
        n
    }
    let mut join = |a: usize, b: usize| {
        let (a, b) = (top(&mut root, a), top(&mut root, b));
        root[a.max(b)] = a.min(b)
    };
    links.iter().for_each(|link| join(link.from, link.to));
    for (n, item) in items.iter().enumerate() {
        if let Some(team) = item.team {
            join(n, items.len() + team)
        }
    }
    for (n, team) in teams.iter().enumerate() {
        if let Some(parent) = team.parent {
            join(items.len() + n, items.len() + parent)
        }
    }
    let mut parts: Vec<(usize, Vec<usize>)> = Vec::new();
    for n in 0..items.len() {
        let own = top(&mut root, n);
        match parts.iter_mut().find(|(root, _)| *root == own) {
            Some((_, part)) => part.push(n),
            None => parts.push((own, vec![n])),
        }
    }
    parts.into_iter().map(|(_, part)| part).collect()
}

/// One part of a page, laid out from its own corner.
pub struct Rows {
    pub size: Size,
    pub items: Vec<(usize, Point)>,
    pub teams: Vec<(usize, Rectangle)>,
    pub links: Vec<(usize, Vec<Bend>)>,
}
struct Plan<'a> {
    way: Way,
    items: &'a [Item],
    links: &'a [Link],
    teams: &'a [Team],
    cells: Vec<Cell>,
    up: Vec<Vec<usize>>,
    down: Vec<Vec<usize>>,
    /// The cells of each line from its upper to its lower end.
    chains: Vec<(usize, Vec<usize>)>,
    back: Vec<bool>,
    /// The first and the last row of each group.
    spans: Vec<Option<(usize, usize)>>,
    /// The middles across, and the edges of the groups.
    at: Vec<f32>,
    edges: Vec<(f32, f32)>,
    /// Where each row begins, and how high it is.
    rows: Vec<(f32, f32)>,
    /// What each group is longer than its rows, for its title.
    long: Vec<f32>,
}
impl Rows {
    pub fn lay(
        way: Way,
        items: &[Item],
        links: &[Link],
        teams: &[Team],
        own: &[usize],
    ) -> Option<Self> {
        let mut plan = Plan {
            way,
            items,
            links,
            teams,
            cells: Vec::new(),
            up: Vec::new(),
            down: Vec::new(),
            chains: Vec::new(),
            back: vec![false; links.len()],
            spans: vec![None; teams.len()],
            at: Vec::new(),
            edges: Vec::new(),
            rows: Vec::new(),
            long: Vec::new(),
        };
        plan.rank(own)?;
        plan.across()?;
        plan.stack();
        Some(plan.done())
    }
}
impl Plan<'_> {
    fn parents(&self) -> Vec<Option<usize>> {
        self.teams.iter().map(|team| team.parent).collect()
    }
    fn above(&self, team: Option<usize>) -> impl Iterator<Item = usize> {
        std::iter::successors(team, |t| self.teams[*t].parent).take(16)
    }
    /// Width and height as they count in rows.
    fn turned(&self, size: Size) -> Size {
        match self.way.lies() {
            true => Size::new(size.height, size.width),
            false => size,
        }
    }
    /// The straight part that every line of this page has at its ends.
    fn lead(&self) -> f32 {
        let tips = self
            .chains
            .iter()
            .map(|(link, _)| self.links[*link].tip + 1.);
        tips.fold(LEAD, f32::max)
    }
    /// The lines of a box to itself.
    fn loops(&self, item: usize) -> impl Iterator<Item = (usize, &Link)> {
        let own = move |(_, link): &(usize, &Link)| link.from == item && link.to == item;
        self.links.iter().enumerate().filter(own)
    }
    /// The room that these take beside it.
    fn beside(&self, item: usize) -> f32 {
        let wide = |link: &Link| LOOP + self.turned(link.label).width;
        self.loops(item).map(|(_, link)| wide(link) + 6.).sum()
    }
    /// Gives each box its row, and each line a cell in every row that it passes.
    fn rank(&mut self, own: &[usize]) -> Option<()> {
        let mut cell_of = vec![usize::MAX; self.items.len()];
        own.iter()
            .enumerate()
            .for_each(|(cell, item)| cell_of[*item] = cell);
        let joins = |link: &Link| link.from != link.to && cell_of[link.from] != usize::MAX;
        let mine: Vec<usize> = (0..self.links.len())
            .filter(|n| joins(&self.links[*n]))
            .collect();
        let unit = match mine.iter().any(|n| self.links[*n].label != Size::ZERO) {
            true => 2,
            false => 1,
        };
        let ways = mine.iter().map(|n| rank::Way {
            from: cell_of[self.links[*n].from],
            to: cell_of[self.links[*n].to],
            least: self.links[*n].least.clamp(1, 6) * unit,
        });
        let mut ways: Vec<rank::Way> = ways.collect();
        for (n, back) in rank::back(own.len(), &ways).into_iter().enumerate() {
            if back {
                self.back[mine[n]] = true;
                (ways[n].from, ways[n].to) = (ways[n].to, ways[n].from)
            }
        }
        let rows = rank::rows(own.len(), &ways);
        for (cell, &item) in own.iter().enumerate() {
            let size = self.turned(self.items[item].size);
            let (team, row) = (self.items[item].team, rows[cell]);
            for t in self.above(team).collect::<Vec<_>>() {
                let (a, b) = self.spans[t].unwrap_or((row, row));
                self.spans[t] = Some((a.min(row), b.max(row)))
            }
            self.cells.push(Cell {
                kind: Kind::Item(item),
                row,
                team,
                wide: size.width + 2. * self.beside(item),
                high: size.height,
            })
        }
        for (n, way) in ways.iter().enumerate() {
            self.chain(mine[n], way.from, way.to)?
        }
        self.blanks()?;
        let mut joined = vec![(Vec::new(), Vec::new()); self.cells.len()];
        for (_, chain) in &self.chains {
            for pair in chain.windows(2) {
                joined[pair[0]].1.push(pair[1]);
                joined[pair[1]].0.push(pair[0])
            }
        }
        (self.up, self.down) = joined.into_iter().unzip();
        Some(())
    }
    /// The cells of a line from one box down to another.
    fn chain(&mut self, link: usize, from: usize, to: usize) -> Option<()> {
        let (first, last) = (self.cells[from].row, self.cells[to].row);
        let label = self.turned(self.links[link].label);
        let labelled = label != Size::ZERO;
        let middle = (first + last) / 2;
        let mut chain = vec![from];
        for row in first + 1..last {
            let (kind, size) = match labelled && row == middle {
                true => (Kind::Label(link), label),
                false => (Kind::Bend(link), Size::ZERO),
            };
            chain.push(self.cells.len());
            self.cells.push(Cell {
                kind,
                row,
                team: self.passes(from, to, row),
                wide: size.width,
                high: size.height,
            });
            if self.cells.len() > CELLS {
                return None;
            }
        }
        chain.push(to);
        self.chains.push((link, chain));
        Some(())
    }
    /// The group in which a line passes a row: it leaves the one it comes from at its end,
    /// and enters the one it goes to where that begins.
    fn passes(&self, from: usize, to: usize, row: usize) -> Option<usize> {
        let [a, b] = [from, to].map(|c| self.above(self.cells[c].team).collect::<Vec<_>>());
        let ends = |t: &&usize| self.spans[**t].is_some_and(|(_, last)| last >= row);
        let begins = |t: &&usize| self.spans[**t].is_some_and(|(first, _)| first <= row);
        let out = a.iter().find(|t| b.contains(t) || ends(t));
        match out {
            Some(t) if !b.contains(t) => Some(*t),
            _ => b.iter().find(begins).copied(),
        }
    }
    /// A group has something in each row that it reaches over.
    fn blanks(&mut self) -> Option<()> {
        let mut has = HashSet::new();
        for cell in &self.cells {
            has.extend(self.above(cell.team).map(|team| (team, cell.row)))
        }
        for t in 0..self.teams.len() {
            let Some((first, last)) = self.spans[t] else {
                continue;
            };
            for row in first..=last {
                if has.contains(&(t, row)) {
                    continue;
                }
                if self.cells.len() >= CELLS {
                    return None;
                }
                has.extend(self.above(Some(t)).map(|team| (team, row)));
                self.cells.push(Cell {
                    kind: Kind::Blank,
                    row,
                    team: Some(t),
                    wide: 0.,
                    high: 0.,
                })
            }
        }
        Some(())
    }
    fn across(&mut self) -> Option<()> {
        let parents = self.parents();
        let rows = self.cells.iter().map(|c| c.row + 1).max()?;
        let net = Net {
            cells: &self.cells,
            parents: &parents,
            up: &self.up,
            down: &self.down,
        };
        let order = net.order(rows);
        let lies = self.way.lies();
        let pads: Vec<Pads> = self
            .teams
            .iter()
            .map(|team| Pads {
                start: PAD + if lies { titled(team) } else { 0. },
                end: PAD,
                least: if lies {
                    0.
                } else {
                    team.title.width + 2. * PAD
                },
            })
            .collect();
        // First the middles are joined, and then the places where the lines really end.
        let mut shifts = vec![[0f32; 2]; self.chains.len()];
        for round in 0..2 {
            let across = Across {
                cells: &self.cells,
                order: &order,
                joints: self.joints(&shifts),
                parents: &parents,
                pads: &pads,
            };
            (self.at, self.edges) = across.places(&self.at)?;
            if round == 0 {
                shifts = self.ports()
            }
        }
        Some(())
    }
    /// What each cell is joined with above and below, and how far beside its middle the other
    /// one has to stand for a straight line.
    fn joints(&self, shifts: &[[f32; 2]]) -> Vec<[Vec<(usize, f32)>; 2]> {
        let mut joints = vec![<[Vec<(usize, f32)>; 2]>::default(); self.cells.len()];
        for ((_, chain), shift) in self.chains.iter().zip(shifts) {
            let last = chain.len() - 1;
            for (n, pair) in chain.windows(2).enumerate() {
                let above = if n == 0 { shift[0] } else { 0. };
                let below = if n + 1 == last { shift[1] } else { 0. };
                joints[pair[0]][1].push((pair[1], above - below));
                joints[pair[1]][0].push((pair[0], below - above))
            }
        }
        joints
    }
    /// The room that groups need before and behind a row.
    fn pads(&self, team: usize) -> (f32, f32) {
        let title = if self.way.lies() {
            0.
        } else {
            titled(&self.teams[team])
        };
        match self.way {
            Way::Up => (PAD, PAD + title),
            _ => (PAD + title, PAD),
        }
    }
    /// How far the edge of a group is from its first or its last row.
    fn reach(&self, team: usize, last: bool, more: &[f32]) -> f32 {
        let end = |t: usize| self.spans[t].map(|(a, b)| if last { b } else { a });
        let inner = (0..self.teams.len())
            .filter(|t| self.teams[*t].parent == Some(team) && end(*t) == end(team))
            .map(|t| self.reach(t, last, more))
            .fold(0., f32::max);
        let (start, stop) = self.pads(team);
        inner + if last { stop + more[team] } else { start }
    }
    /// Lays the rows below each other.
    fn stack(&mut self) {
        let count = self.cells.iter().map(|c| c.row + 1).max().unwrap_or(0);
        let mut high = vec![0f32; count];
        for cell in &self.cells {
            high[cell.row] = high[cell.row].max(cell.high)
        }
        let labelled = self.cells.iter().any(|c| matches!(c.kind, Kind::Label(_)));
        let gap = match labelled {
            true => HALF.max(self.lead() + 12.),
            false => GAP.max(2. * self.lead() + 12.),
        };
        let mut aside = vec![0f32; count];
        for pair in self.chains.iter().flat_map(|(_, chain)| chain.windows(2)) {
            let far = (self.at[pair[0]] - self.at[pair[1]]).abs();
            let row = self.cells[pair[0]].row;
            aside[row] = aside[row].max((far * 0.13).min(SWING))
        }
        let mut more = vec![0f32; self.teams.len()];
        // A group that lies can be shorter than its title: then it gets longer.
        for _ in 0..2 {
            let (mut before, mut behind) = (vec![0f32; count], vec![0f32; count]);
            for t in 0..self.teams.len() {
                if let Some((first, last)) = self.spans[t] {
                    before[first] = before[first].max(self.reach(t, false, &more));
                    behind[last] = behind[last].max(self.reach(t, true, &more))
                }
            }
            let mut at = 0.;
            self.rows.clear();
            for row in 0..count {
                at += before[row];
                self.rows.push((at, high[row]));
                at += high[row] + behind[row] + gap + aside[row]
            }
            if !self.way.lies() {
                break;
            }
            for t in 0..self.teams.len() {
                let (from, to) = self.extent(t, &more);
                let lacks = self.teams[t].title.width + 2. * PAD - (to - from);
                more[t] += lacks.max(0.)
            }
        }
        self.long = more
    }
    /// From where to where a group reaches over the rows.
    fn extent(&self, team: usize, more: &[f32]) -> (f32, f32) {
        let (mut from, mut to) = (f32::MAX, f32::MIN);
        for cell in self
            .cells
            .iter()
            .filter(|c| c.team == Some(team) && c.high > 0.)
        {
            let (start, high) = self.rows[cell.row];
            let middle = start + high / 2.;
            from = from.min(middle - cell.high / 2.);
            to = to.max(middle + cell.high / 2.)
        }
        for t in (0..self.teams.len()).filter(|t| self.teams[*t].parent == Some(team)) {
            if self.spans[t].is_some() {
                let inner = self.extent(t, more);
                (from, to) = (from.min(inner.0), to.max(inner.1))
            }
        }
        let (start, stop) = self.pads(team);
        (from - start, to + stop + more[team])
    }
}
fn titled(team: &Team) -> f32 {
    match team.title.width > 0. {
        true => TITLE.line() + 4.,
        false => 0.,
    }
}
