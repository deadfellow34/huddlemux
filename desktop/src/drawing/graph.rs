//! Boxes, the lines between them, and groups around them: what flowcharts, states, classes
//! and entities have in common. It finds a place for each, in rows that follow the lines.
mod draw;
mod order;
mod place;
mod rank;
mod rows;
#[cfg(test)]
mod tests;
pub mod tip;

pub use draw::{Body, Look, NAME};
pub use tip::Tip;

use super::scene::{Dash, Scene, Tone, Type};
use iced::{Point, Rectangle, Size, Vector};
use rows::{Bend, Item, Link, Rows, Team};

/// Room between two boxes of a row, around what is in a group, and around all of it.
const APART: f32 = 34.;
const PAD: f32 = 16.;
const MARGIN: f32 = 14.;
/// Parts that nothing joins stand beside each other up to this width.
const WIDE: f32 = 860.;
/// More than this is no drawing that a person can follow, and takes too long.
pub const NODES: usize = 240;
pub const EDGES: usize = 480;
pub const GROUPS: usize = 60;
const DEEP: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Way {
    #[default]
    Down,
    Up,
    Right,
    Left,
}
impl Way {
    fn lies(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }
}
/// Colours of the author for one box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Colors {
    pub fill: Option<[u8; 3]>,
    pub rim: Option<[u8; 3]>,
}
#[derive(Clone, Debug)]
pub struct Node {
    pub look: Look,
    pub size: Size,
    pub body: Body,
    pub group: Option<usize>,
    pub colors: Colors,
    /// Its middle, once it has a place.
    pub at: Point,
}
#[derive(Clone, Debug, Default)]
pub struct Group {
    pub title: String,
    pub parent: Option<usize>,
    pub way: Option<Way>,
    pub colors: Colors,
    pub area: Rectangle,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Node(usize),
    Group(usize),
}
#[derive(Clone, Debug)]
pub struct Edge {
    pub from: End,
    pub to: End,
    pub label: Vec<String>,
    /// How many each end counts, as in "1" and "0..*".
    pub counts: [String; 2],
    pub tips: [Tip; 2],
    pub dash: Dash,
    pub bold: bool,
    /// Only keeps its ends apart.
    pub hidden: bool,
    /// So many rows lie between its ends at least.
    pub least: usize,
    pub path: Vec<Bend>,
}
impl Edge {
    pub fn new(from: End, to: End) -> Self {
        Self {
            from,
            to,
            label: Vec::new(),
            counts: Default::default(),
            tips: [Tip::None, Tip::None],
            dash: Dash::Whole,
            bold: false,
            hidden: false,
            least: 1,
            path: Vec::new(),
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub title: String,
    pub way: Way,
    pub nodes: Vec<Node>,
    pub groups: Vec<Group>,
    pub edges: Vec<Edge>,
    /// The whole page, once everything has a place.
    pub size: Size,
}
/// The words on lines, and the titles of groups.
pub const LABEL: Type = Type::new(12.5);
pub const TITLE: Type = Type::new(12.5).bold();

/// One thing that is placed within a group or on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Node(usize),
    /// A group that no line enters: it is placed for itself, and then as one box.
    Box(usize),
}
/// A page with the places on it.
struct Laid {
    size: Size,
    parts: Vec<(Part, Point)>,
    groups: Vec<(usize, Rectangle)>,
    edges: Vec<(usize, Vec<Bend>)>,
}

impl Graph {
    /// None when it is too large, or when its groups make no sense.
    pub fn scene(mut self) -> Option<Scene> {
        self.arrange()?;
        draw::scene(&self)
    }
    fn arrange(&mut self) -> Option<()> {
        let sizes = [
            (self.nodes.len(), NODES),
            (self.edges.len(), EDGES),
            (self.groups.len(), GROUPS),
        ];
        if self.nodes.is_empty() || sizes.iter().any(|(n, most)| n > most) || !self.nested() {
            return None;
        }
        let closed = self.closed();
        let laid = self.page(None, self.way, &closed, 0)?;
        let title = super::words::width(&self.title, NAME);
        let left = MARGIN + (title - laid.size.width).max(0.) / 2.;
        self.settle(&laid, Vector::new(left, MARGIN + self.head()));
        self.size = Size::new(
            laid.size.width.max(title) + 2. * MARGIN,
            laid.size.height + self.head() + 2. * MARGIN,
        );
        Some(())
    }
    /// The room for the title above all of it.
    fn head(&self) -> f32 {
        if self.title.is_empty() { 0. } else { 30. }
    }
    /// Whether every group has an end of its parents.
    fn nested(&self) -> bool {
        (0..self.groups.len()).all(|g| self.above(Some(g)).count() <= DEEP)
    }
    /// The group and the ones around it.
    fn above(&self, group: Option<usize>) -> impl Iterator<Item = usize> {
        let parent = |g: &usize| self.groups[*g].parent;
        std::iter::successors(group, parent).take(DEEP + 2)
    }
    /// The group that an end lies in.
    fn around(&self, end: End) -> Option<usize> {
        match end {
            End::Node(n) => self.nodes[n].group,
            End::Group(g) => self.groups[g].parent,
        }
    }
    fn holds(&self, group: usize, end: End) -> bool {
        self.above(self.around(end)).any(|g| g == group)
    }
    /// The groups that no line enters.
    fn closed(&self) -> Vec<bool> {
        let closed = |g: usize| {
            let inside = |end| self.holds(g, end);
            self.edges.iter().all(|e| inside(e.from) == inside(e.to))
        };
        let filled = |g: usize| (0..self.nodes.len()).any(|n| self.holds(g, End::Node(n)));
        (0..self.groups.len())
            .map(|g| closed(g) || !filled(g))
            .collect()
    }
    /// Where an end of a line is, within this page: at a node, or at a box.
    fn part(&self, end: End, leaves: bool, home: Option<usize>, closed: &[bool]) -> Option<Part> {
        let homed = |group| self.above(group).find(|g| closed[*g]) == home;
        match end {
            End::Node(n) => homed(self.nodes[n].group).then_some(Part::Node(n)),
            End::Group(g) if closed[g] => homed(self.groups[g].parent).then_some(Part::Box(g)),
            End::Group(g) => {
                // The one of its boxes that a line would leave from, or come to.
                let inner = |n: &usize| self.holds(g, End::Node(*n));
                let ends = |n: usize, e: &Edge| {
                    let (own, other) = if leaves {
                        (e.from, e.to)
                    } else {
                        (e.to, e.from)
                    };
                    own == End::Node(n) && self.holds(g, other)
                };
                let nodes = || (0..self.nodes.len()).filter(inner);
                let last = |n: &usize| !self.edges.iter().any(|e| ends(*n, e));
                let n = if leaves {
                    nodes().rev().find(last).or_else(|| nodes().next_back())
                } else {
                    nodes().find(last).or_else(|| nodes().next())
                }?;
                // It can be in a box of its own, which stands for it then.
                let group = self.nodes[n].group;
                let shut = self.above(group).filter(|g| closed[*g]);
                match shut.take_while(|g| Some(*g) != home).last() {
                    Some(own) => homed(self.groups[own].parent).then_some(Part::Box(own)),
                    None => homed(group).then_some(Part::Node(n)),
                }
            }
        }
    }
    /// Places what is in this group, or on the page, and in none of the closed groups in it.
    fn page(&self, home: Option<usize>, way: Way, closed: &[bool], deep: usize) -> Option<Laid> {
        if deep > DEEP {
            return None;
        }
        let homed = |group| self.above(group).find(|g| closed[*g]) == home;
        let nodes = (0..self.nodes.len()).filter(|n| homed(self.nodes[*n].group));
        let mut parts: Vec<Part> = nodes.map(Part::Node).collect();
        let (mut teams, mut inner) = (Vec::new(), Vec::new());
        for g in 0..self.groups.len() {
            if !homed(self.groups[g].parent) {
                continue;
            }
            if closed[g] {
                let way = self.groups[g].way.unwrap_or(way);
                inner.push((g, self.page(Some(g), way, closed, deep + 1)?));
                parts.push(Part::Box(g))
            } else {
                teams.push(g)
            }
        }
        let size = |part: &Part| match part {
            Part::Node(n) => self.nodes[*n].size,
            Part::Box(g) => {
                let laid = inner.iter().find(|(own, _)| own == g);
                self.boxed(*g, laid.map_or(Size::ZERO, |(_, laid)| laid.size))
            }
        };
        let team = |group: Option<usize>| {
            let own = self.above(group).find(|g| teams.contains(g))?;
            teams.iter().position(|g| *g == own)
        };
        let items: Vec<Item> = parts
            .iter()
            .map(|part| Item {
                size: size(part),
                team: team(match part {
                    Part::Node(n) => self.nodes[*n].group,
                    Part::Box(g) => self.groups[*g].parent,
                }),
                look: match part {
                    Part::Node(n) => Some(self.nodes[*n].look),
                    Part::Box(_) => None,
                },
            })
            .collect();
        let find = |part: Part| parts.iter().position(|own| *own == part);
        let mut links = Vec::new();
        for (n, edge) in self.edges.iter().enumerate() {
            let from = self.part(edge.from, true, home, closed).and_then(find);
            let to = self.part(edge.to, false, home, closed).and_then(find);
            let (Some(from), Some(to)) = (from, to) else {
                continue;
            };
            let outer = |end| match end {
                End::Group(g) => teams.iter().position(|own| *own == g),
                End::Node(_) => None,
            };
            links.push(Link {
                edge: n,
                from,
                to,
                teams: [outer(edge.from), outer(edge.to)],
                label: draw::label(edge),
                least: edge.least,
                counted: edge.counts.iter().any(|count| !count.is_empty()),
                tip: edge.tips.iter().map(|tip| tip.length()).fold(0., f32::max),
            })
        }
        let teams_of = |g: &usize| Team {
            parent: team(self.groups[*g].parent),
            title: super::words::size(&[self.groups[*g].title.as_str()], TITLE),
        };
        let teams_in: Vec<Team> = teams.iter().map(teams_of).collect();
        let mut laid = self.spread(way, &items, &links, &teams_in, &parts, &teams)?;
        // What is in a closed group moves with its box.
        for (g, own) in inner {
            let (_, middle) = *laid.parts.iter().find(|(part, _)| *part == Part::Box(g))?;
            let size = self.boxed(g, own.size);
            let corner = middle - Vector::new(size.width / 2., size.height / 2.);
            laid.groups.push((g, Rectangle::new(corner, size)));
            let title = self.title_height(g);
            let left = (size.width - own.size.width) / 2.;
            let by = Vector::new(corner.x + left, corner.y + PAD + title);
            laid.parts
                .extend(own.parts.iter().map(|(part, at)| (*part, *at + by)));
            laid.groups
                .extend(own.groups.iter().map(|(g, area)| (*g, *area + by)));
            let moved = own.edges.into_iter().map(|(n, path)| (n, moved(path, by)));
            laid.edges.extend(moved)
        }
        Some(laid)
    }
    fn title_height(&self, group: usize) -> f32 {
        match self.groups[group].title.is_empty() {
            true => 0.,
            false => TITLE.line() + 4.,
        }
    }
    /// The size of a group around a content of this size.
    fn boxed(&self, group: usize, inner: Size) -> Size {
        let title = super::words::size(&[self.groups[group].title.as_str()], TITLE).width;
        Size::new(
            inner.width.max(title) + 2. * PAD,
            inner.height + 2. * PAD + self.title_height(group),
        )
    }
    /// Places the parts that nothing joins beside and below each other.
    fn spread(
        &self,
        way: Way,
        items: &[Item],
        links: &[Link],
        teams: &[Team],
        parts: &[Part],
        groups: &[usize],
    ) -> Option<Laid> {
        let mut laid = Laid {
            size: Size::ZERO,
            parts: Vec::new(),
            groups: Vec::new(),
            edges: Vec::new(),
        };
        let mut pieces = Vec::new();
        for own in rows::apart(items, links, teams) {
            pieces.push(Rows::lay(way, items, links, teams, &own)?)
        }
        let widest = pieces.iter().map(|p| p.size.width).fold(WIDE, f32::max);
        let (mut at, mut high) = (Vector::new(0., 0.), 0f32);
        for piece in pieces {
            if at.x > 0. && at.x + piece.size.width > widest {
                at = Vector::new(0., at.y + high + APART);
                high = 0.
            }
            let middles = piece.items.iter().map(|(n, p)| (parts[*n], *p + at));
            laid.parts.extend(middles);
            let areas = piece.teams.iter().map(|(n, area)| (groups[*n], *area + at));
            laid.groups.extend(areas);
            let paths = piece
                .links
                .into_iter()
                .map(|(n, path)| (n, moved(path, at)));
            laid.edges.extend(paths);
            laid.size.width = laid.size.width.max(at.x + piece.size.width);
            high = high.max(piece.size.height);
            laid.size.height = laid.size.height.max(at.y + high);
            at.x += piece.size.width + APART
        }
        Some(laid)
    }
    fn settle(&mut self, laid: &Laid, by: Vector) {
        for (part, at) in &laid.parts {
            if let Part::Node(n) = part {
                self.nodes[*n].at = *at + by
            }
        }
        for (g, area) in &laid.groups {
            self.groups[*g].area = *area + by
        }
        for (n, path) in &laid.edges {
            self.edges[*n].path = moved(path.clone(), by)
        }
    }
}
fn moved(path: Vec<Bend>, by: Vector) -> Vec<Bend> {
    path.into_iter().map(|bend| bend.moved(by)).collect()
}
/// The colour of an edge: that of the author, or the one of the theme.
fn rim(colors: Colors, own: Tone) -> Tone {
    let chosen = colors.rim.or(colors.fill);
    chosen.map_or(own, Tone::TintRim)
}
fn fill(colors: Colors, own: Tone) -> Tone {
    colors.fill.map_or(own, Tone::Tint)
}
