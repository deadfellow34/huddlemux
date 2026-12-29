//! Flowcharts: `A[Bir] -->|evet| B{İki}`, with groups in each other and colours by name.
mod read;

use super::text::{after, colors, lines};
use crate::drawing::{
    Why,
    graph::{Colors, EDGES, Edge, End, GROUPS, Graph, Group, Look, NODES, Node, Way},
    scene::{Scene, Type},
    words::wrap,
};
use read::{Arrow, Reader};
use std::collections::HashMap;

/// Words in a box and on a line are broken at this width.
const BOX: f32 = 220.;
const NARROW: f32 = 150.;
const LINE: f32 = 190.;

pub fn way(name: &str) -> Option<Way> {
    match name.trim() {
        "" | "TD" | "TB" => Some(Way::Down),
        "BT" => Some(Way::Up),
        "LR" => Some(Way::Right),
        "RL" => Some(Way::Left),
        _ => None,
    }
}
pub fn boxed(look: Look, words: &str, group: Option<usize>) -> Node {
    let most = if look == Look::Diamond { NARROW } else { BOX };
    Node::new(look, wrap(&lines(words), Type::new(14.), most, 10), group)
}
pub fn labelled(words: &str) -> Vec<String> {
    wrap(&lines(words), Type::new(12.5), LINE, 6)
}
/// A box as it was named so far.
struct Named {
    id: String,
    /// Its shape and its words, once they came.
    look: Option<(Look, String)>,
    group: Option<usize>,
    classes: Vec<String>,
    colors: Colors,
}
#[derive(Default)]
struct Chart {
    boxes: Vec<Named>,
    known: HashMap<String, usize>,
    groups: Vec<(String, Group)>,
    /// The groups that are open now.
    open: Vec<usize>,
    lines: Vec<(String, String, Arrow)>,
    classes: HashMap<String, Colors>,
}
pub fn scene(title: String, head: &str, rest: &[&str]) -> Result<Scene, Why> {
    // "graph TD; A-->B" goes on in the first line.
    let (first, more) = head.split_once(';').unwrap_or((head, ""));
    let way = way(first).ok_or(Why::Broken)?;
    let mut chart = Chart::default();
    for line in std::iter::once(&more).chain(rest) {
        for part in statements(line) {
            chart.statement(part)?
        }
    }
    if !chart.open.is_empty() {
        return Err(Why::Broken);
    }
    super::placed(chart.graph(title, way)?)
}
/// The parts of a line between ";", but not those in quotes or brackets.
fn statements(line: &str) -> Vec<&str> {
    let (mut all, mut from, mut quoted, mut deep) = (Vec::new(), 0, false, 0i32);
    for (at, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '[' | '(' | '{' if !quoted => deep += 1,
            ']' | ')' | '}' if !quoted => deep -= 1,
            ';' if !quoted && deep <= 0 => {
                all.push(line[from..at].trim());
                from = at + 1
            }
            _ => {}
        }
    }
    all.push(line[from..].trim());
    all.retain(|part| !part.is_empty() && !part.starts_with("%%"));
    all
}
impl Chart {
    fn statement(&mut self, line: &str) -> Result<(), Why> {
        if let Some(name) = after(line, "subgraph") {
            return self.begins(name);
        }
        if line == "end" {
            return self.open.pop().map(|_| ()).ok_or(Why::Broken);
        }
        if let Some(name) = after(line, "direction") {
            let way = way(name).ok_or(Why::Broken)?;
            if let Some(g) = self.open.last() {
                self.groups[*g].1.way = Some(way)
            }
            return Ok(());
        }
        // An address behind a box is no part of a drawing, and nothing opens it here.
        let unseen = ["click", "linkStyle", "href"];
        if unseen.iter().any(|word| after(line, word).is_some()) {
            return Ok(());
        }
        if let Some(rest) = after(line, "classDef") {
            let (names, style) = rest.split_once(char::is_whitespace).ok_or(Why::Broken)?;
            for name in names.split(',') {
                self.classes.insert(name.to_owned(), colors(style));
            }
            return Ok(());
        }
        if let Some(rest) = after(line, "class") {
            let (ids, class) = rest.rsplit_once(char::is_whitespace).ok_or(Why::Broken)?;
            for id in ids.split(',') {
                let n = self.named(id.trim())?;
                self.boxes[n].classes.push(class.to_owned())
            }
            return Ok(());
        }
        if let Some(rest) = after(line, "style") {
            let (ids, style) = rest.split_once(char::is_whitespace).ok_or(Why::Broken)?;
            for id in ids.split(',') {
                let n = self.named(id.trim())?;
                self.boxes[n].colors = colors(style)
            }
            return Ok(());
        }
        self.joined(line)
    }
    fn begins(&mut self, name: &str) -> Result<(), Why> {
        if self.groups.len() >= GROUPS {
            return Err(Why::Large);
        }
        let (id, title) = match name.split_once('[') {
            Some((id, title)) => (id.trim(), title.trim_end().trim_end_matches(']')),
            None => (name, name),
        };
        let group = Group {
            title: crate::drawing::words::cut(&super::text::line(title), 60),
            parent: self.open.last().copied(),
            ..Default::default()
        };
        self.open.push(self.groups.len());
        self.groups.push((id.trim_matches('"').to_owned(), group));
        Ok(())
    }
    /// The box of this name, which is new with its first mention.
    fn named(&mut self, id: &str) -> Result<usize, Why> {
        if id.is_empty() {
            return Err(Why::Broken);
        }
        if let Some(&n) = self.known.get(id) {
            return Ok(n);
        }
        if self.boxes.len() >= NODES + GROUPS {
            return Err(Why::Large);
        }
        self.known.insert(id.to_owned(), self.boxes.len());
        self.boxes.push(Named {
            id: id.to_owned(),
            look: None,
            group: None,
            classes: Vec::new(),
            colors: Colors::default(),
        });
        Ok(self.boxes.len() - 1)
    }
    /// Boxes, and the lines between them: `A & B --> C --> D`.
    fn joined(&mut self, line: &str) -> Result<(), Why> {
        let mut reader = Reader::new(line);
        let mut left = self.several(&mut reader)?;
        while !reader.over() {
            let arrow = reader.arrow().ok_or(Why::Broken)?;
            let right = self.several(&mut reader)?;
            for a in &left {
                for b in &right {
                    if self.lines.len() >= EDGES {
                        return Err(Why::Large);
                    }
                    self.lines.push((a.clone(), b.clone(), arrow.clone()))
                }
            }
            left = right
        }
        Ok(())
    }
    fn several(&mut self, reader: &mut Reader) -> Result<Vec<String>, Why> {
        let mut ids = Vec::new();
        loop {
            let id = reader.id().ok_or(Why::Broken)?;
            let n = self.named(id)?;
            if let Some(look) = reader.look().ok_or(Why::Broken)? {
                self.boxes[n].look = Some(look)
            }
            if let Some(class) = reader.class() {
                self.boxes[n].classes.push(class.to_owned())
            }
            if let Some(group) = self.open.last() {
                self.boxes[n].group.get_or_insert(*group);
            }
            ids.push(id.to_owned());
            if !reader.takes("&") {
                return Ok(ids);
            }
        }
    }
    fn graph(self, title: String, way: Way) -> Result<Graph, Why> {
        let mut graph = Graph {
            title,
            way,
            ..Default::default()
        };
        // The name of a group stands for the group, also before that begins.
        let groups: HashMap<&str, usize> = self
            .groups
            .iter()
            .enumerate()
            .map(|(n, (id, _))| (id.as_str(), n))
            .collect();
        graph.groups = self.groups.iter().map(|(_, group)| group.clone()).collect();
        let mut ends = Vec::with_capacity(self.boxes.len());
        for own in &self.boxes {
            let mut colors = self.classes.get("default").copied().unwrap_or_default();
            for class in &own.classes {
                let class = self.classes.get(class).copied().unwrap_or_default();
                colors.fill = class.fill.or(colors.fill);
                colors.rim = class.rim.or(colors.rim)
            }
            colors.fill = own.colors.fill.or(colors.fill);
            colors.rim = own.colors.rim.or(colors.rim);
            if own.look.is_none()
                && let Some(&g) = groups.get(own.id.as_str())
            {
                graph.groups[g].colors = colors;
                ends.push(End::Group(g));
                continue;
            }
            let (look, words) = match &own.look {
                Some((look, words)) => (*look, words.as_str()),
                None => (Look::Box, own.id.as_str()),
            };
            let node = boxed(look, words, own.group);
            ends.push(End::Node(graph.nodes.len()));
            graph.nodes.push(Node { colors, ..node })
        }
        for (from, to, arrow) in &self.lines {
            let [from, to] = [from, to].map(|id| ends[self.known[id]]);
            graph.edges.push(Edge {
                label: labelled(&arrow.label),
                tips: arrow.tips,
                dash: arrow.dash,
                bold: arrow.bold,
                hidden: arrow.hidden,
                least: arrow.least,
                ..Edge::new(from, to)
            })
        }
        Ok(graph)
    }
}
