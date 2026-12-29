//! States and the ways between them, with states in states.
use super::{
    flow::{boxed, labelled, way},
    text::{after, colors, line, lines},
};
use crate::drawing::{
    Why,
    graph::{Body, Colors, EDGES, Edge, End, GROUPS, Graph, Group, Look, NODES, Node, Tip},
    scene::{Dash, Scene, Type},
    words::wrap,
};
use std::collections::HashMap;

#[derive(Default)]
struct Chart {
    graph: Graph,
    /// A state by its name, and what it says about itself.
    known: HashMap<String, usize>,
    said: Vec<Vec<String>>,
    groups: HashMap<String, usize>,
    open: Vec<usize>,
    /// Where all begins and ends, for each group and each part of it.
    points: HashMap<(Option<usize>, usize, bool), usize>,
    part: usize,
    classes: HashMap<String, Colors>,
}
pub fn scene(title: String, rest: &[&str]) -> Result<Scene, Why> {
    let mut chart = Chart::default();
    chart.graph.title = title;
    let mut lines = rest.iter();
    while let Some(line) = lines.next() {
        let line = line.trim_end_matches(';').trim_end();
        let note = after(line, "note").or_else(|| after(line, "Note"));
        if let Some(rest) = note {
            // Without its words on the same line it goes on until its end.
            let (place, words) = match rest.split_once(':') {
                Some((place, words)) => (place, words.to_owned()),
                None => {
                    let inner = lines.by_ref().take_while(|line| **line != "end note");
                    (rest, inner.copied().collect::<Vec<_>>().join("<br>"))
                }
            };
            chart.note(place, &words)?;
            continue;
        }
        chart.line(line)?
    }
    if !chart.open.is_empty() {
        return Err(Why::Broken);
    }
    super::placed(chart.done())
}
impl Chart {
    fn line(&mut self, line: &str) -> Result<(), Why> {
        if line.is_empty() || line.starts_with("hide ") || after(line, "scale").is_some() {
            return Ok(());
        }
        if line == "}" {
            return self.open.pop().map(|_| ()).ok_or(Why::Broken);
        }
        // Parts that run beside each other have their own beginnings and ends.
        if line.len() > 1 && line.chars().all(|c| c == '-') {
            self.part += 1;
            return Ok(());
        }
        if let Some(name) = after(line, "direction") {
            let way = way(name).ok_or(Why::Broken)?;
            match self.open.last() {
                Some(&g) => self.graph.groups[g].way = Some(way),
                None => self.graph.way = way,
            }
            return Ok(());
        }
        if let Some(rest) = after(line, "classDef") {
            let (name, style) = rest.split_once(char::is_whitespace).ok_or(Why::Broken)?;
            self.classes.insert(name.to_owned(), colors(style));
            return Ok(());
        }
        for (word, own) in [("class", false), ("style", true)] {
            if let Some(rest) = after(line, word) {
                let (ids, value) = rest.split_once(char::is_whitespace).ok_or(Why::Broken)?;
                let colors = match own {
                    true => colors(value),
                    false => self.classes.get(value.trim()).copied().unwrap_or_default(),
                };
                return ids
                    .split(',')
                    .try_for_each(|id| self.painted(id.trim(), colors));
            }
        }
        if let Some(rest) = after(line, "state") {
            return self.state(rest);
        }
        if let Some((from, rest)) = line.split_once("-->") {
            let (to, words) = rest
                .split_once(" :")
                .or(rest.split_once(':'))
                .unwrap_or((rest, ""));
            return self.joined(from, to, words);
        }
        // "s1 : words", or only a name.
        let (id, words) = line.split_once(':').unwrap_or((line, ""));
        let id = id.trim();
        let n = self.named(id)?;
        if let (Some(n), false) = (n, words.trim().is_empty()) {
            self.said[n].extend(lines(words))
        }
        Ok(())
    }
    /// `state "Words" as s1`, `state s1 {`, `state s1 <<choice>>`
    fn state(&mut self, rest: &str) -> Result<(), Why> {
        let (rest, opens) = match rest.strip_suffix('{') {
            Some(rest) => (rest.trim_end(), true),
            None => (rest, false),
        };
        let (words, id) = match rest.split_once(" as ") {
            Some((words, id)) => (Some(words), id.trim()),
            None => (None, rest),
        };
        if opens {
            return self.begins(id.trim_matches('"'), words.unwrap_or(id));
        }
        let Some((id, kind)) = id.split_once("<<") else {
            let n = self.named(id.trim_matches('"'))?;
            if let (Some(n), Some(words)) = (n, words) {
                self.said[n] = lines(words)
            }
            return Ok(());
        };
        let n = self.named(id.trim())?.ok_or(Why::Broken)?;
        let look = match kind.trim_end_matches('>').trim() {
            "choice" => Look::Diamond,
            "fork" | "join" => Look::Bar,
            _ => return Err(Why::Broken),
        };
        self.graph.nodes[n].look = look;
        Ok(())
    }
    fn begins(&mut self, id: &str, words: &str) -> Result<(), Why> {
        if self.graph.groups.len() >= GROUPS {
            return Err(Why::Large);
        }
        if id.is_empty() {
            return Err(Why::Broken);
        }
        self.groups.insert(id.to_owned(), self.graph.groups.len());
        self.graph.groups.push(Group {
            title: line(words),
            parent: self.open.last().copied(),
            ..Default::default()
        });
        self.open.push(self.graph.groups.len() - 1);
        Ok(())
    }
    fn add(&mut self, node: Node) -> Result<usize, Why> {
        if self.graph.nodes.len() >= NODES + GROUPS {
            return Err(Why::Large);
        }
        self.graph.nodes.push(node);
        self.said.push(Vec::new());
        Ok(self.graph.nodes.len() - 1)
    }
    /// The state of this name. None for one that has others in it.
    fn named(&mut self, id: &str) -> Result<Option<usize>, Why> {
        let (id, class) = id.split_once(":::").unwrap_or((id, ""));
        let id = id.trim();
        let plain = |c: char| c.is_alphanumeric() || "_-.".contains(c);
        if id.is_empty() || !id.chars().all(plain) {
            return Err(Why::Broken);
        }
        if self.groups.contains_key(id) {
            return Ok(None);
        }
        let n = match self.known.get(id) {
            Some(&n) => n,
            None => {
                let n = self.add(boxed(Look::Round, id, self.open.last().copied()))?;
                self.known.insert(id.to_owned(), n);
                n
            }
        };
        if let Some(colors) = self.classes.get(class.trim()) {
            self.graph.nodes[n].colors = *colors
        }
        Ok(Some(n))
    }
    fn end(&mut self, id: &str, begins: bool) -> Result<End, Why> {
        let id = id.trim();
        if id != "[*]" {
            let n = self.named(id)?;
            let group = || self.groups.get(id).map(|g| End::Group(*g));
            return n.map(End::Node).or_else(group).ok_or(Why::Broken);
        }
        let key = (self.open.last().copied(), self.part, begins);
        if let Some(&n) = self.points.get(&key) {
            return Ok(End::Node(n));
        }
        let look = if begins { Look::Dot } else { Look::Eye };
        let n = self.add(Node::new(look, Vec::new(), key.0))?;
        self.points.insert(key, n);
        Ok(End::Node(n))
    }
    fn joined(&mut self, from: &str, to: &str, words: &str) -> Result<(), Why> {
        if self.graph.edges.len() >= EDGES {
            return Err(Why::Large);
        }
        let (from, to) = (self.end(from, true)?, self.end(to, false)?);
        self.graph.edges.push(Edge {
            label: labelled(words),
            tips: [Tip::None, Tip::Arrow],
            ..Edge::new(from, to)
        });
        Ok(())
    }
    /// `right of s1`
    fn note(&mut self, place: &str, words: &str) -> Result<(), Why> {
        let id = place
            .split_once(" of ")
            .map(|(_, id)| id.trim())
            .ok_or(Why::Broken)?;
        let to = self.end(id, true)?;
        let group = match to {
            End::Node(n) => self.graph.nodes[n].group,
            End::Group(g) => self.graph.groups[g].parent,
        };
        let note = self.add(note(words, group))?;
        self.graph.edges.push(Edge {
            dash: Dash::Short,
            ..Edge::new(to, End::Node(note))
        });
        Ok(())
    }
    fn painted(&mut self, id: &str, colors: Colors) -> Result<(), Why> {
        let group = self.groups.get(id).copied();
        match (group, self.named(id)?) {
            (Some(g), _) => self.graph.groups[g].colors = colors,
            (None, Some(n)) => self.graph.nodes[n].colors = colors,
            _ => {}
        }
        Ok(())
    }
    /// The states get their words, and one that turned out to hold others makes room for it.
    fn done(mut self) -> Graph {
        for (n, said) in self.said.iter().enumerate() {
            let node = &self.graph.nodes[n];
            let words = match (node.look, said.is_empty()) {
                (Look::Round, false) => said.clone(),
                (Look::Bar | Look::Diamond, _) => Vec::new(),
                _ => continue,
            };
            let words = wrap(&words, Type::new(14.), 230., 10);
            let colors = node.colors;
            self.graph.nodes[n] = Node {
                colors,
                ..Node::new(node.look, words, node.group)
            }
        }
        let twice: Vec<(usize, usize)> = self
            .known
            .iter()
            .filter_map(|(id, n)| self.groups.get(id).map(|g| (*n, *g)))
            .collect();
        for (n, g) in twice {
            for edge in &mut self.graph.edges {
                for end in [&mut edge.from, &mut edge.to] {
                    if *end == End::Node(n) {
                        *end = End::Group(g)
                    }
                }
            }
            // Nothing points to it any more; it only must not be drawn.
            let gone = &mut self.graph.nodes[n];
            *gone = Node::new(Look::Bare, Vec::new(), Some(g));
            gone.size = iced::Size::new(1., 1.)
        }
        self.graph
    }
}
pub fn note(words: &str, group: Option<usize>) -> Node {
    let words = wrap(&lines(words), Type::new(14.), 200., 10);
    let node = Node::new(Look::Note, words, group);
    debug_assert!(matches!(node.body, Body::Words(_)));
    node
}
