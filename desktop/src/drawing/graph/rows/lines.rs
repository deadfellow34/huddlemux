//! The ways of the lines once every cell has its place, and the page that comes of it.
use super::{Bend, Kind, LEAD, LOOP, Look, Plan, Rows, Step, Way};
use iced::{Point, Rectangle, Size};

/// Room between two lines at the same side of a box, and between two with broad tips.
const PORT: f32 = 17.;
const BROAD: f32 = 25.;
/// Lines go straight past rows that are higher than this.
const LOW: f32 = 24.;
/// The same when numbers stand beside them.
const COUNTED: f32 = 34.;

fn p(u: f32, v: f32) -> Point {
    Point::new(u, v)
}
/// A line that is drawn from its upper to its lower end.
struct Pen {
    path: Vec<Bend>,
    at: Point,
    /// How far it goes aside for each step down.
    slope: f32,
}
/// A place on the way of a line, and the room there that it leaves free for its words.
struct Stop {
    at: Point,
    slope: f32,
    label: f32,
}
impl Pen {
    fn line(&mut self, to: Point) {
        if (to.x - self.at.x).abs() + (to.y - self.at.y).abs() > 0.05 {
            self.path.push(Bend::Step(Step::Line(to)));
            self.at = to
        }
        self.slope = 0.
    }
    /// Swings to another place across, past the words at both ends of this part.
    fn swing(&mut self, stop: &Stop, before: f32) {
        let (from, to) = (self.at, stop.at);
        let far = (to.y - from.y) / 2.;
        let curve = [
            from,
            p(from.x + self.slope * far, from.y + far),
            p(to.x - stop.slope * far, to.y - far),
            to,
        ];
        let long = (to.y - from.y).max(0.01);
        let start = (before / 2. / long).min(0.9);
        let end = 1. - (stop.label / 2. / long).min(0.9);
        let curve = piece(curve, along(curve, start), along(curve, end.max(start)));
        if before > 0. {
            self.path.push(Bend::Step(Step::Move(curve[0])))
        }
        self.path
            .push(Bend::Step(Step::Curve(curve[1], curve[2], curve[3])));
        if stop.label > 0. {
            self.path.push(Bend::Label(to))
        }
        self.at = to;
        self.slope = stop.slope
    }
}
/// The part of a curve that goes from one share of it to another.
fn piece(curve: [Point; 4], from: f32, to: f32) -> [Point; 4] {
    let mix = |a: Point, b: Point, t: f32| p(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    let split = |c: [Point; 4], t: f32| {
        let (a, b, d) = (mix(c[0], c[1], t), mix(c[1], c[2], t), mix(c[2], c[3], t));
        let (e, f) = (mix(a, b, t), mix(b, d, t));
        let g = mix(e, f, t);
        ([c[0], a, e, g], [g, f, d, c[3]])
    };
    let first = split(curve, to).0;
    split(first, if to > 0. { from / to } else { 0. }).1
}
/// Where the curve, which only goes down, has gone this part of the way down.
fn along(c: [Point; 4], part: f32) -> f32 {
    if part <= 0. || part >= 1. {
        return part.clamp(0., 1.);
    }
    let v = c[0].y + (c[3].y - c[0].y) * part;
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..24 {
        let t = (low + high) / 2.;
        let own = piece(c, 0., t)[3].y;
        if own < v { low = t } else { high = t }
    }
    (low + high) / 2.
}
/// How a line goes through a place between two others: on towards the next one, or straight
/// down where it turns back.
fn through(before: Point, own: Point, next: Point, most: f32) -> f32 {
    let slope = |a: Point, b: Point| (b.x - a.x) / (b.y - a.y).max(1.);
    let (a, b) = (slope(before, own), slope(own, next));
    match a * b > 0. {
        true => (2. * a * b / (a + b)).clamp(-most, most),
        false => 0.,
    }
}
/// The same way from its other end.
fn reversed(path: Vec<Bend>) -> Vec<Bend> {
    let mut back = Vec::with_capacity(path.len() + 1);
    let steps: Vec<Bend> = path;
    let place = |n: usize| {
        let before = steps[..n].iter().rev().find(|b| matches!(b, Bend::Step(_)));
        before.map_or(Point::ORIGIN, Bend::far)
    };
    let last = steps.iter().rev().find(|b| matches!(b, Bend::Step(_)));
    back.push(Bend::Step(Step::Move(
        last.map_or(Point::ORIGIN, Bend::far),
    )));
    for (n, bend) in steps.iter().enumerate().rev() {
        let to = place(n);
        back.push(match *bend {
            Bend::Label(at) => Bend::Label(at),
            Bend::Step(Step::Move(_)) if n == 0 => continue,
            Bend::Step(Step::Move(_)) => Bend::Step(Step::Move(to)),
            Bend::Step(Step::Quad(a, _)) => Bend::Step(Step::Quad(a, to)),
            Bend::Step(Step::Curve(a, b, _)) => Bend::Step(Step::Curve(b, a, to)),
            Bend::Step(_) => Bend::Step(Step::Line(to)),
        })
    }
    back
}
impl Plan<'_> {
    /// The middle of a cell.
    fn middle(&self, cell: usize) -> Point {
        let (start, high) = self.rows[self.cells[cell].row];
        p(self.at[cell], start + high / 2.)
    }
    /// How far the edge of a box is from its middle, at this distance beside it.
    fn deep(&self, cell: usize, off: f32) -> f32 {
        let Kind::Item(item) = self.cells[cell].kind else {
            return 0.;
        };
        let item = &self.items[item];
        let across = self.way.lies();
        item.look.unwrap_or(Look::Box).deep(item.size, off, across)
    }
    /// Where each line leaves the lower or the upper side of its boxes: spread over the
    /// side, in the order in which they go on.
    pub(super) fn ports(&self) -> Vec<[f32; 2]> {
        let mut ports = vec![[0f32; 2]; self.chains.len()];
        let mut sides: Vec<[Vec<(f32, usize)>; 2]> = vec![Default::default(); self.cells.len()];
        for (n, (_, chain)) in self.chains.iter().enumerate() {
            let last = chain.len() - 1;
            sides[chain[0]][0].push((self.at[chain[1]], n));
            sides[chain[last]][1].push((self.at[chain[last - 1]], n))
        }
        for (cell, sides) in sides.into_iter().enumerate() {
            for (side, mut lines) in sides.into_iter().enumerate() {
                lines.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let link = |(_, n): &(f32, usize)| &self.links[self.chains[*n].0];
                let Kind::Item(item) = self.cells[cell].kind else {
                    continue;
                };
                let wide = self.turned(self.items[item].size).width;
                let room = if lines.iter().any(|line| link(line).counted) {
                    COUNTED
                } else if lines.iter().any(|line| link(line).tip > 12.) {
                    BROAD
                } else {
                    PORT
                };
                let room = room.min(wide * 0.7 / lines.len().max(1) as f32);
                let first = room * (lines.len() as f32 - 1.) / 2.;
                for (at, (_, n)) in lines.into_iter().enumerate() {
                    ports[n][side] = room * at as f32 - first
                }
            }
        }
        ports
    }
    fn line(&self, chain: &[usize], link: usize, ports: [f32; 2]) -> Vec<Bend> {
        let (own, lead) = (&self.links[link], self.lead());
        let last = chain.len() - 1;
        // The upper end is the one it goes to when it leads back.
        let (upper, lower) = match self.back[link] {
            true => (own.teams[1], own.teams[0]),
            false => (own.teams[0], own.teams[1]),
        };
        let row = |cell: usize| self.rows[self.cells[cell].row];
        let (from, to) = (self.middle(chain[0]), self.middle(chain[last]));
        let mut begin = p(from.x + ports[0], from.y + self.deep(chain[0], ports[0]));
        let mut leave = row(chain[0]).0 + row(chain[0]).1;
        if let Some(team) = upper {
            begin.y = self.extent(team, &self.long).1;
            leave = begin.y
        }
        let mut end = p(to.x + ports[1], to.y - self.deep(chain[last], ports[1]));
        let mut enter = row(chain[last]).0;
        if let Some(team) = lower {
            end.y = self.extent(team, &self.long).0;
            enter = end.y
        }
        let mut pen = Pen {
            path: vec![Bend::Step(Step::Move(begin))],
            at: begin,
            slope: 0.,
        };
        pen.line(p(begin.x, leave.max(begin.y) + lead));
        let goal = p(end.x, enter.min(end.y) - lead);
        let mut label = 0.;
        for n in 1..last {
            let (cell, (start, high)) = (&self.cells[chain[n]], row(chain[n]));
            let (u, middle) = (self.at[chain[n]], start + high / 2.);
            // Beside high boxes it goes straight down.
            if high > LOW && cell.high == 0. {
                let at = p(u, start);
                pen.swing(
                    &Stop {
                        at,
                        slope: 0.,
                        label: 0.,
                    },
                    label,
                );
                pen.line(p(u, start + high));
                label = 0.;
                continue;
            }
            let next = match n + 1 == last {
                true => goal,
                false => p(self.at[chain[n + 1]], row(chain[n + 1]).0),
            };
            // It meets the words above and below them, not beside them.
            let most = match cell.high > 0. {
                true => (cell.wide / cell.high * 0.5).min(1.),
                false => 1.,
            };
            let at = p(u, middle);
            let slope = through(pen.at, at, next, most);
            pen.swing(
                &Stop {
                    at,
                    slope,
                    label: cell.high,
                },
                label,
            );
            label = cell.high
        }
        pen.swing(
            &Stop {
                at: goal,
                slope: 0.,
                label: 0.,
            },
            label,
        );
        pen.line(end);
        match self.back[link] {
            true => reversed(pen.path),
            false => pen.path,
        }
    }
    /// The lines from a box to itself, one behind the other.
    fn loops_of(&self, cell: usize, item: usize) -> Vec<(usize, Vec<Bend>)> {
        let mut all = Vec::new();
        let (middle, own) = (self.middle(cell), &self.items[item]);
        let size = self.turned(own.size);
        let look = own.look.unwrap_or(Look::Box);
        let mut out = middle.x + size.width / 2.;
        for (n, (link, about)) in self.loops(item).enumerate() {
            let off = (6. + 3. * n as f32).min(size.height / 2. - 2.).max(2.);
            let side = middle.x + look.deep(own.size, off, !self.way.lies());
            let far = out + LOOP;
            let (a, b) = (p(side, middle.y - off), p(side, middle.y + off));
            let turn = p(far - 8., middle.y);
            let mut path = vec![
                Bend::Step(Step::Move(a)),
                Bend::Step(Step::Curve(
                    p(far - 10., a.y - 8.),
                    p(far - 8., middle.y - 6.),
                    turn,
                )),
                Bend::Step(Step::Curve(
                    p(far - 8., middle.y + 6.),
                    p(far - 10., b.y + 3.),
                    p(side + LEAD, b.y),
                )),
                Bend::Step(Step::Line(b)),
            ];
            let label = self.turned(about.label);
            if label != Size::ZERO {
                path.push(Bend::Label(p(far + label.width / 2. - 2., middle.y)))
            }
            out = far + label.width + 6.;
            all.push((link, path))
        }
        all
    }
    pub(super) fn done(self) -> Rows {
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for (cell, u) in self.cells.iter().zip(&self.at) {
            low = low.min(u - cell.wide / 2.);
            high = high.max(u + cell.wide / 2.)
        }
        for (t, (left, right)) in self.edges.iter().enumerate() {
            if self.spans[t].is_some() {
                (low, high) = (low.min(*left), high.max(*right))
            }
        }
        let extents: Vec<_> = (0..self.teams.len())
            .map(|t| self.spans[t].map(|_| self.extent(t, &self.long)))
            .collect();
        let last = self.rows.last().map_or(0., |(at, high)| at + high);
        let (mut first, mut last) = (self.rows.first().map_or(0., |row| row.0), last);
        for (from, to) in extents.iter().flatten() {
            (first, last) = (first.min(*from), last.max(*to))
        }
        let (across, along) = (high - low, last - first);
        let way = self.way;
        let map = move |at: Point| {
            let (u, v) = (at.x - low, at.y - first);
            match way {
                Way::Down => p(u, v),
                Way::Up => p(u, along - v),
                Way::Right => p(v, u),
                Way::Left => p(along - v, u),
            }
        };
        let ports = self.ports();
        let mut links: Vec<(usize, Vec<Bend>)> = Vec::new();
        for ((link, chain), ports) in self.chains.iter().zip(ports) {
            links.push((*link, self.line(chain, *link, ports)))
        }
        let mut items = Vec::new();
        for (n, cell) in self.cells.iter().enumerate() {
            if let Kind::Item(item) = cell.kind {
                items.push((item, map(self.middle(n))));
                links.extend(self.loops_of(n, item))
            }
        }
        let mapped = links.into_iter().map(|(link, path)| {
            let path = path.into_iter().map(|bend| bend.map(map)).collect();
            (self.links[link].edge, path)
        });
        let links = mapped.collect();
        let mut teams = Vec::new();
        for (t, extent) in extents.iter().enumerate() {
            if let Some((from, to)) = extent {
                let (left, right) = self.edges[t];
                let (a, b) = (map(p(left, *from)), map(p(right, *to)));
                let corner = p(a.x.min(b.x), a.y.min(b.y));
                let size = Size::new((a.x - b.x).abs(), (a.y - b.y).abs());
                teams.push((t, Rectangle::new(corner, size)))
            }
        }
        let size = match way.lies() {
            true => Size::new(along, across),
            false => Size::new(across, along),
        };
        Rows {
            size,
            items,
            teams,
            links,
        }
    }
}
