//! How boxes, lines and their ends look, and the scene of a graph whose places are known.
use super::{Colors, Graph, Group, LABEL, Node, TITLE, Way, fill, rim, rows::Bend, tip::point};
use crate::drawing::{
    scene::{Pen, Scene, Side, Step, Tone, Type, at, open, oval, polygon, rounded},
    words,
};
use iced::{Point, Size, Vector};

/// The words in boxes, the lines of a class or a table, and the name above all of it.
pub const TEXT: Type = Type::new(14.);
const ROW: Type = Type::new(12.5);
pub const NAME: Type = Type::new(15.).bold();
/// How far a leaning side leans, and how high the lid of a drum is.
const LEAN: f32 = 14.;
const LID: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Box,
    Round,
    Stadium,
    Subroutine,
    Drum,
    Circle,
    Ring,
    Flag,
    Diamond,
    Hexagon,
    LeanRight,
    LeanLeft,
    /// Narrow at the top, and narrow at the bottom.
    Trapezoid,
    Funnel,
    /// Where states begin and end, and where they part.
    Dot,
    Eye,
    Bar,
    Note,
    /// Only its words.
    Bare,
}
/// What stands in a box.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Words(Vec<String>),
    /// The words above the name, the name, and the parts below it.
    Class(String, Vec<String>, Vec<Vec<String>>),
    /// The name, and the rows with their columns.
    Table(String, Vec<Vec<String>>),
}
impl Look {
    /// How far its edge is from its middle, at this distance beside it: at its lower side, or
    /// with `across` at its right side.
    pub fn deep(self, size: Size, off: f32, across: bool) -> f32 {
        let (along, deep) = match across {
            true => (size.height / 2., size.width / 2.),
            false => (size.width / 2., size.height / 2.),
        };
        let part = (off / along.max(1.)).abs().min(1.);
        let round = (1. - part * part).sqrt();
        match self {
            Self::Diamond => deep * (1. - part),
            Self::Circle | Self::Ring | Self::Dot | Self::Eye => deep * round,
            Self::Stadium if across => deep - along + along * round,
            Self::Hexagon if across => deep - LEAN * part,
            Self::LeanRight | Self::LeanLeft | Self::Trapezoid | Self::Funnel if across => {
                deep - LEAN / 2.
            }
            Self::Drum if !across => deep - LID + LID * round,
            _ => deep,
        }
    }
    /// The size it needs around words of this size.
    fn around(self, text: Size) -> Size {
        let (w, h) = (text.width, text.height);
        let least = |w: f32, h: f32| Size::new(w.max(44.), h.max(36.));
        match self {
            Self::Diamond => {
                let wide = w * 1.55 + 24.;
                Size::new(wide, (h + 6.) / (1. - (w + 6.) / wide)).max_side(48.)
            }
            Self::Circle | Self::Ring => {
                let more = if self == Self::Ring { 24. } else { 14. };
                let side = (w.hypot(h) + more).max(40.);
                Size::new(side, side)
            }
            Self::Stadium => least(w + 36., h + 16.),
            Self::Subroutine => least(w + 42., h + 16.),
            Self::Drum => least(w + 28., h + 14. + 3. * LID),
            Self::Hexagon | Self::Flag => least(w + 44., h + 16.),
            Self::LeanRight | Self::LeanLeft | Self::Trapezoid | Self::Funnel => {
                least(w + 24. + 2. * LEAN, h + 16.)
            }
            Self::Dot => Size::new(16., 16.),
            Self::Eye => Size::new(20., 20.),
            Self::Bar => Size::new(72., 6.),
            Self::Note => Size::new(w + 24., h + 14.),
            Self::Bare => Size::new(w + 8., h + 4.),
            Self::Box | Self::Round => least(w + 28., h + 16.),
        }
    }
    fn draw(self, scene: &mut Scene, node: &Node, colors: Colors) {
        let (w, h) = (node.size.width, node.size.height);
        let (x, y) = (node.at.x - w / 2., node.at.y - h / 2.);
        let (right, down, middle) = (x + w, y + h, node.at);
        let ground = Some(fill(colors, Tone::Node));
        let pen = Some(Pen::new(rim(colors, Tone::Rim), 1.2));
        match self {
            Self::Bare => {}
            Self::Box => scene.crisp(rounded(x, y, w, h, 4.), ground, pen),
            Self::Round => scene.crisp(rounded(x, y, w, h, 10.), ground, pen),
            Self::Stadium => scene.crisp(rounded(x, y, w, h, h / 2.), ground, pen),
            Self::Subroutine => {
                scene.crisp(rounded(x, y, w, h, 2.), ground, pen);
                for side in [x + 7., right - 7.] {
                    scene.crisp(open(&[at(side, y), at(side, down)]), None, pen)
                }
            }
            Self::Drum => drum(scene, (x, y, w, h), ground, pen),
            Self::Circle => scene.shape(oval(middle, w / 2., h / 2.), ground, pen),
            Self::Ring => {
                scene.shape(oval(middle, w / 2., h / 2.), ground, pen);
                scene.shape(oval(middle, w / 2. - 4., h / 2. - 4.), None, pen)
            }
            Self::Flag => {
                let notch = at(x + LEAN, middle.y);
                let all = [at(x, y), at(right, y), at(right, down), at(x, down), notch];
                scene.shape(polygon(&all), ground, pen)
            }
            Self::Diamond => {
                let (top, low) = (at(middle.x, y), at(middle.x, down));
                let all = [top, at(right, middle.y), low, at(x, middle.y)];
                scene.shape(polygon(&all), ground, pen)
            }
            Self::Hexagon => {
                let (a, b) = (x + LEAN, right - LEAN);
                let (tip, end) = (at(right, middle.y), at(x, middle.y));
                let all = [at(a, y), at(b, y), tip, at(b, down), at(a, down), end];
                scene.shape(polygon(&all), ground, pen)
            }
            Self::LeanRight | Self::LeanLeft | Self::Trapezoid | Self::Funnel => {
                // How far each corner moves in: top left, top right, bottom right, bottom left.
                let [a, b, c, d] = match self {
                    Self::LeanRight => [LEAN, 0., LEAN, 0.],
                    Self::LeanLeft => [0., LEAN, 0., LEAN],
                    Self::Trapezoid => [LEAN, LEAN, 0., 0.],
                    _ => [0., 0., LEAN, LEAN],
                };
                let top = [at(x + a, y), at(right - b, y)];
                let low = [at(right - c, down), at(x + d, down)];
                scene.shape(polygon(&[top, low].concat()), ground, pen)
            }
            Self::Dot => scene.shape(oval(middle, w / 2., h / 2.), Some(Tone::Fg), None),
            Self::Eye => {
                let pen = Some(Pen::new(Tone::Fg, 1.4));
                scene.shape(oval(middle, w / 2. - 1., h / 2. - 1.), None, pen);
                scene.shape(oval(middle, w / 2. - 5., h / 2. - 5.), Some(Tone::Fg), None)
            }
            Self::Bar => scene.shape(rounded(x, y, w, h, 3.), Some(Tone::Fg), None),
            Self::Note => {
                let ground = Some(fill(colors, Tone::Note));
                let pen = Some(Pen::new(rim(colors, Tone::NoteRim), 1.));
                scene.crisp(rounded(x, y, w, h, 3.), ground, pen)
            }
        }
    }
}
trait Least {
    fn max_side(self, least: f32) -> Self;
}
impl Least for Size {
    fn max_side(self, least: f32) -> Self {
        Self::new(self.width.max(least), self.height.max(least))
    }
}
fn drum(scene: &mut Scene, area: (f32, f32, f32, f32), ground: Option<Tone>, pen: Option<Pen>) {
    let (x, y, w, h) = area;
    let (right, top, low, middle) = (x + w, y + LID, y + h - LID, x + w / 2.);
    let k = 0.5523;
    let (kx, ky) = (w / 2. * k, LID * k);
    // The front half of the lid, or its back, from the left to the right side.
    let bow = |v: f32, by: f32| {
        [
            Step::Curve(
                at(x, v + ky * by),
                at(middle - kx, v + LID * by),
                at(middle, v + LID * by),
            ),
            Step::Curve(
                at(middle + kx, v + LID * by),
                at(right, v + ky * by),
                at(right, v),
            ),
        ]
    };
    let mut body = vec![Step::Move(at(x, top))];
    body.extend(bow(top, -1.));
    body.push(Step::Line(at(right, low)));
    body.extend([
        Step::Curve(
            at(right, low + ky),
            at(middle + kx, low + LID),
            at(middle, low + LID),
        ),
        Step::Curve(at(middle - kx, low + LID), at(x, low + ky), at(x, low)),
        Step::Close,
    ]);
    scene.shape(body, ground, pen);
    let mut lid = vec![Step::Move(at(x, top))];
    lid.extend(bow(top, 1.));
    scene.shape(lid, None, pen)
}

impl Node {
    pub fn new(look: Look, lines: Vec<String>, group: Option<usize>) -> Self {
        let size = look.around(words::size(&lines, TEXT));
        Self::with(look, size, Body::Words(lines), group)
    }
    fn with(look: Look, size: Size, body: Body, group: Option<usize>) -> Self {
        Self {
            look,
            size,
            body,
            group,
            colors: Colors::default(),
            at: Point::ORIGIN,
        }
    }
    pub fn class(above: String, name: Vec<String>, parts: Vec<Vec<String>>) -> Self {
        let head = words::size(&name, TEXT.bold());
        let small = words::size(&[above.as_str()], ROW.slanted());
        let rows = parts.iter().map(|part| words::size(part, ROW).width);
        let wide = rows.fold(head.width.max(small.width), f32::max) + 24.;
        let below = parts.iter().map(|part| part_height(part)).sum::<f32>();
        let high = small.height + head.height + 14. + below;
        let body = Body::Class(above, name, parts);
        Self::with(Look::Box, Size::new(wide.max(80.), high), body, None)
    }
    pub fn table(name: String, rows: Vec<Vec<String>>) -> Self {
        let head = words::width(&name, TEXT.bold()) + 28.;
        let wide = columns(&rows).iter().sum::<f32>().max(head).max(80.);
        let high = 34. + rows.len() as f32 * TABLE;
        Self::with(
            Look::Box,
            Size::new(wide, high),
            Body::Table(name, rows),
            None,
        )
    }
}
/// Height of a row in a table.
const TABLE: f32 = 23.;
fn part_height(part: &[String]) -> f32 {
    ROW.line() * part.len() as f32 + 12.
}
fn columns(rows: &[Vec<String>]) -> Vec<f32> {
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let width = |n: usize| {
        let cells = rows.iter().filter_map(|row| row.get(n));
        cells.map(|cell| words::width(cell, ROW)).fold(0., f32::max)
    };
    let widths = (0..count).map(width);
    widths.map(|w| if w > 0. { w + 20. } else { 0. }).collect()
}
/// The room that the words on a line take.
pub fn label(edge: &super::Edge) -> Size {
    let size = words::size(&edge.label, LABEL);
    match size == Size::ZERO {
        true => size,
        false => Size::new(size.width + 10., size.height + 4.),
    }
}
pub fn scene(graph: &Graph) -> Option<Scene> {
    let mut scene = Scene {
        size: graph.size,
        items: Vec::new(),
    };
    let middle = scene.size.width / 2.;
    scene.words(at(middle, 20.), Side::Middle, &graph.title, NAME, Tone::Fg);
    // The outer ones lie below the ones in them.
    let deep = |g: usize| graph.above(Some(g)).count();
    let mut groups: Vec<usize> = (0..graph.groups.len()).collect();
    groups.sort_by_key(|g| deep(*g));
    for g in groups {
        frame(&mut scene, &graph.groups[g])
    }
    for edge in graph.edges.iter().filter(|edge| !edge.hidden) {
        line(&mut scene, edge, graph.way)
    }
    for node in &graph.nodes {
        node.look.draw(&mut scene, node, node.colors);
        body(&mut scene, node)
    }
    scene.sound().then_some(scene)
}
fn frame(scene: &mut Scene, group: &Group) {
    let area = group.area;
    let pen = Pen::new(rim(group.colors, Tone::GroupRim), 1.);
    let ground = Some(fill(group.colors, Tone::Group));
    let steps = rounded(area.x, area.y, area.width, area.height, 8.);
    scene.crisp(steps, ground, Some(pen));
    let place = at(area.x + area.width / 2., area.y + 8. + TITLE.line() / 2.);
    scene.words(place, Side::Middle, &group.title, TITLE, Tone::Muted)
}
fn body(scene: &mut Scene, node: &Node) {
    let (w, h) = (node.size.width, node.size.height);
    let (x, y) = (node.at.x - w / 2., node.at.y - h / 2.);
    let pen = Pen::new(rim(node.colors, Tone::GroupRim), 1.);
    let rule =
        |scene: &mut Scene, v: f32| scene.crisp(open(&[at(x, v), at(x + w, v)]), None, Some(pen));
    match &node.body {
        Body::Words(lines) => {
            // The lid of a drum takes room above the words, the notch of a flag beside them.
            let by = match node.look {
                Look::Drum => Vector::new(0., LID / 2. + 1.),
                Look::Flag => Vector::new(LEAN / 2., 0.),
                _ => Vector::new(0., 0.),
            };
            scene.lines(node.at + by, Side::Middle, lines, TEXT, Tone::Fg)
        }
        Body::Class(above, name, parts) => {
            let mut v = y + 7.;
            let small = ROW.slanted();
            if !above.is_empty() {
                let place = at(node.at.x, v + small.line() / 2.);
                scene.words(place, Side::Middle, above, small, Tone::Muted);
                v += small.line()
            }
            let high = TEXT.line() * name.len() as f32;
            let place = at(node.at.x, v + high / 2.);
            scene.lines(place, Side::Middle, name, TEXT.bold(), Tone::Fg);
            v += high + 7.;
            for part in parts {
                rule(scene, v);
                let place = at(x + 12., v + part_height(part) / 2.);
                scene.lines(place, Side::Left, part, ROW, Tone::Fg);
                v += part_height(part)
            }
        }
        Body::Table(name, rows) => {
            let place = at(node.at.x, y + 17.);
            scene.words(place, Side::Middle, name, TEXT.bold(), Tone::Fg);
            let widths = columns(rows);
            // What is left goes to the names.
            let spare = w - widths.iter().sum::<f32>();
            for (n, row) in rows.iter().enumerate() {
                let v = y + 34. + TABLE * n as f32;
                rule(scene, v);
                let mut u = x;
                for (n, cell) in row.iter().enumerate() {
                    let tone = if n == 1 { Tone::Fg } else { Tone::Muted };
                    scene.words(at(u + 10., v + TABLE / 2.), Side::Left, cell, ROW, tone);
                    u += widths[n] + if n == 1 { spare } else { 0. }
                }
            }
        }
    }
}
fn unit(v: Vector) -> Vector {
    let long = v.x.hypot(v.y);
    match long > 0.001 {
        true => v * (1. / long),
        false => Vector::new(0., 1.),
    }
}
/// Which way a line goes where it begins and where it ends: always outwards.
fn ends(steps: &[Step]) -> Option<[(Point, Vector); 2]> {
    let points: Vec<Point> = steps
        .iter()
        .flat_map(|step| match *step {
            Step::Move(p) | Step::Line(p) => vec![p],
            Step::Quad(a, b) => vec![a, b],
            Step::Curve(a, b, c) => vec![a, b, c],
            Step::Close => Vec::new(),
        })
        .collect();
    let (first, last) = (*points.first()?, *points.last()?);
    let far = |from: Point| move |p: &&Point| (p.x - from.x).hypot(p.y - from.y) > 0.5;
    let second = *points.iter().find(far(first))?;
    let before = *points.iter().rev().find(far(last))?;
    Some([(first, unit(first - second)), (last, unit(last - before))])
}
fn line(scene: &mut Scene, edge: &super::Edge, way: Way) {
    let mut steps: Vec<Step> = Vec::new();
    let mut label = None;
    for bend in &edge.path {
        match bend {
            Bend::Step(step) => steps.push(*step),
            Bend::Label(at) => label = Some(*at),
        }
    }
    let Some(ends) = ends(&steps) else {
        return;
    };
    let tone = if edge.bold { Tone::Fg } else { Tone::Line };
    let pen = Pen::new(tone, if edge.bold { 2.4 } else { 1.4 }).dash(edge.dash);
    // The line ends where its tip begins.
    let [first, last] = ends;
    if let Some(Step::Move(p)) = steps.first_mut() {
        *p = first.0 - first.1 * edge.tips[0].covers()
    }
    if let Some(Step::Line(p)) = steps.last_mut() {
        *p = last.0 - last.1 * edge.tips[1].covers()
    }
    scene.shape(steps, None, Some(pen));
    for (tip, (place, to)) in edge.tips.iter().zip(ends) {
        point(scene, *tip, place, to, Pen::new(tone, 1.4))
    }
    if let Some(middle) = label {
        scene.lines(middle, Side::Middle, &edge.label, LABEL, Tone::Fg)
    }
    for ((count, (place, to)), tip) in edge.counts.iter().zip(ends).zip(edge.tips) {
        // Beside the line and behind its tip, on the side that the line does not turn to.
        let back = place - to * (tip.length().max(6.) + 5.);
        let other = if place == ends[0].0 {
            ends[1].0
        } else {
            ends[0].0
        };
        let place = match way.lies() {
            true => {
                let up = if other.y < place.y - 1. { -1. } else { 1. };
                (at(back.x - to.x * 6., back.y - 9. * up), Side::Middle)
            }
            false if other.x > place.x + 1. => (at(back.x - 6., back.y), Side::Right),
            false => (at(back.x + 6., back.y), Side::Left),
        };
        scene.words(place.0, place.1, count, LABEL, Tone::Muted)
    }
}
/// Whether an end is where it should be: at the edge of its box, or of its group.
#[cfg(test)]
pub fn touches(graph: &Graph, end: super::End, place: Point) -> bool {
    let near = |v: f32, edge: f32| (v - edge).abs() < 1.;
    let (area, inner) = match end {
        super::End::Node(n) => {
            let node = &graph.nodes[n];
            let half = Vector::new(node.size.width / 2., node.size.height / 2.);
            let area = iced::Rectangle::new(node.at - half, node.size);
            // Round and leaning ones have their edge within this area.
            (area, !matches!(node.look, Look::Box | Look::Round))
        }
        super::End::Group(g) => (graph.groups[g].area, false),
    };
    let wide = area.expand(1.).contains(place);
    let edge = near(place.x, area.x)
        || near(place.x, area.x + area.width)
        || near(place.y, area.y)
        || near(place.y, area.y + area.height);
    wide && (edge || inner)
}
