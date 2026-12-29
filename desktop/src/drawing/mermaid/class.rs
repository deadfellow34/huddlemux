//! Classes with their members, and what they have to do with each other.
use super::{
    flow::{labelled, way},
    state::note,
    text::{after, colors, line, lines},
};
use crate::drawing::{
    Why,
    graph::{Colors, EDGES, Edge, End, GROUPS, Graph, Group, NODES, Node, Tip},
    scene::{Dash, Scene, Type},
    words::{cut, wrap},
};
use std::collections::HashMap;

/// More members than this make a list, not a box.
const MEMBERS: usize = 40;
const LONG: usize = 70;

#[derive(Default)]
struct Class {
    name: String,
    /// "interface", "abstract" and others.
    kind: String,
    values: Vec<String>,
    methods: Vec<String>,
    group: Option<usize>,
    colors: Colors,
}
#[derive(Default)]
struct Chart {
    graph: Graph,
    classes: Vec<Class>,
    known: HashMap<String, usize>,
    looks: HashMap<String, Colors>,
    space: Option<usize>,
    /// The class whose members come line by line.
    inside: Option<usize>,
    notes: Vec<(Option<usize>, String)>,
}
/// The signs at the left and at the right end of a relation, the longest first.
const LEFT: [(&str, Tip); 5] = [
    ("<|", Tip::Hollow),
    ("()", Tip::Circle),
    ("*", Tip::Diamond),
    ("o", Tip::DiamondHollow),
    ("<", Tip::Open),
];
const RIGHT: [(&str, Tip); 5] = [
    ("|>", Tip::Hollow),
    ("()", Tip::Circle),
    ("*", Tip::Diamond),
    ("o", Tip::DiamondHollow),
    (">", Tip::Open),
];

pub fn scene(title: String, rest: &[&str]) -> Result<Scene, Why> {
    let mut chart = Chart::default();
    chart.graph.title = title;
    for line in rest {
        chart.line(line)?
    }
    if chart.space.is_some() || chart.inside.is_some() {
        return Err(Why::Broken);
    }
    super::placed(chart.done())
}
impl Chart {
    fn line(&mut self, line: &str) -> Result<(), Why> {
        if let Some(n) = self.inside {
            if line == "}" {
                self.inside = None
            } else {
                self.member(n, line)?
            }
            return Ok(());
        }
        let line = line.trim_end_matches(';').trim_end();
        if line == "}" {
            return self.space.take().map(|_| ()).ok_or(Why::Broken);
        }
        let unseen = [
            "click", "link", "callback", "cssClass", "style", "classDef", "href",
        ];
        if unseen.iter().any(|word| after(line, word).is_some()) || line.is_empty() {
            return self.dressed(line);
        }
        if let Some(name) = after(line, "direction") {
            self.graph.way = way(name).ok_or(Why::Broken)?;
            return Ok(());
        }
        if let Some(name) = after(line, "namespace") {
            return self.begins(name);
        }
        if let Some(rest) = after(line, "note") {
            return self.note(rest);
        }
        if let Some(rest) = after(line, "class") {
            return self.class(rest);
        }
        if let Some((kind, name)) = line
            .strip_prefix("<<")
            .and_then(|rest| rest.split_once(">>"))
        {
            let n = self.named(name)?;
            self.classes[n].kind = kind.trim().to_owned();
            return Ok(());
        }
        if self.joined(line)? {
            return Ok(());
        }
        let (name, member) = line.split_once(':').unwrap_or((line, ""));
        let n = self.named(name)?;
        self.member(n, member.trim())
    }
    /// Colours by name, or for one class. Links and what a press would do are left out.
    fn dressed(&mut self, line: &str) -> Result<(), Why> {
        if let Some((name, style)) = after(line, "classDef").and_then(|r| r.split_once(' ')) {
            self.looks.insert(name.to_owned(), colors(style));
        } else if let Some((name, style)) = after(line, "style").and_then(|r| r.split_once(' ')) {
            let n = self.named(name)?;
            self.classes[n].colors = colors(style)
        }
        Ok(())
    }
    fn begins(&mut self, name: &str) -> Result<(), Why> {
        let name = name.strip_suffix('{').ok_or(Why::Broken)?;
        if self.graph.groups.len() >= GROUPS {
            return Err(Why::Large);
        }
        self.space = Some(self.graph.groups.len());
        self.graph.groups.push(Group {
            title: super::text::line(name),
            ..Default::default()
        });
        Ok(())
    }
    /// `Name~T~["Words"]:::look {`
    fn class(&mut self, rest: &str) -> Result<(), Why> {
        let (rest, inner) = match rest.split_once('{') {
            Some((rest, inner)) => (rest, Some(inner.trim())),
            None => (rest, None),
        };
        let (rest, look) = rest.split_once(":::").unwrap_or((rest, ""));
        let (name, words) = match rest.split_once('[') {
            Some((name, words)) => (name, Some(words.trim_end().trim_end_matches(']'))),
            None => (rest, None),
        };
        let n = self.named(name)?;
        if let Some(words) = words {
            self.classes[n].name = line(words)
        }
        if let Some(colors) = self.looks.get(look.trim()) {
            self.classes[n].colors = *colors
        }
        match inner {
            Some("") => self.inside = Some(n),
            // All of it on one line.
            Some(inner) => {
                let inner = inner.strip_suffix('}').ok_or(Why::Broken)?;
                for member in inner.split(';').filter(|member| !member.trim().is_empty()) {
                    self.member(n, member)?
                }
            }
            None => {}
        }
        Ok(())
    }
    fn named(&mut self, name: &str) -> Result<usize, Why> {
        let name = name.trim();
        let name = name
            .strip_prefix('`')
            .and_then(|n| n.strip_suffix('`'))
            .unwrap_or(name);
        let id = name.split('~').next().unwrap_or(name).trim();
        let plain = |c: char| c.is_alphanumeric() || "_-. ".contains(c);
        if id.is_empty() || !id.chars().all(plain) {
            return Err(Why::Broken);
        }
        if let Some(&n) = self.known.get(id) {
            if let Some(space) = self.space {
                self.classes[n].group.get_or_insert(space);
            }
            return Ok(n);
        }
        if self.classes.len() >= NODES {
            return Err(Why::Large);
        }
        self.known.insert(id.to_owned(), self.classes.len());
        self.classes.push(Class {
            name: typed(name),
            group: self.space,
            ..Default::default()
        });
        Ok(self.classes.len() - 1)
    }
    fn member(&mut self, n: usize, source: &str) -> Result<(), Why> {
        let class = &mut self.classes[n];
        let kind = source
            .strip_prefix("<<")
            .and_then(|rest| rest.strip_suffix(">>"));
        if let Some(kind) = kind {
            class.kind = kind.trim().to_owned();
            return Ok(());
        }
        if source.is_empty() {
            return Ok(());
        }
        // "$" and "*" at the end say that it is static or abstract.
        let words = source.trim_end_matches(['$', '*']);
        let words = cut(&typed(&line(words)), LONG);
        let list = match source.contains('(') {
            true => &mut class.methods,
            false => &mut class.values,
        };
        list.push(words);
        if list.len() > MEMBERS {
            Err(Why::Large)
        } else {
            Ok(())
        }
    }
    /// `note "words"`, `note for Name "words"`
    fn note(&mut self, rest: &str) -> Result<(), Why> {
        let (whom, words) = rest.split_once('"').ok_or(Why::Broken)?;
        let whom = match whom.trim().strip_prefix("for ") {
            Some(name) => Some(self.named(name)?),
            None => None,
        };
        self.notes
            .push((whom, words.trim_end().trim_end_matches('"').to_owned()));
        if self.notes.len() > MEMBERS {
            Err(Why::Large)
        } else {
            Ok(())
        }
    }
    /// `A "1" *-- "0..*" B : words`. False when no relation is in the line.
    fn joined(&mut self, source: &str) -> Result<bool, Why> {
        let Some((at, dashed)) = stroke(source) else {
            return Ok(false);
        };
        let (left, right) = (source[..at].trim_end(), &source[at + 2..]);
        let (right, words) = right.split_once(':').unwrap_or((right, ""));
        let left_tip = LEFT.iter().find(|(sign, tip)| {
            // The "o" at the end of a name is none.
            let rest = left.strip_suffix(sign);
            rest.is_some_and(|r| *tip != Tip::DiamondHollow || r.ends_with([' ', '"']))
        });
        let right_tip = RIGHT.iter().find(|(sign, tip)| {
            let rest = right.strip_prefix(sign);
            rest.is_some_and(|r| *tip != Tip::DiamondHollow || r.starts_with([' ', '"']))
        });
        let left = &left[..left.len() - left_tip.map_or(0, |(sign, _)| sign.len())];
        let right = &right[right_tip.map_or(0, |(sign, _)| sign.len())..];
        let (left, first) = counted(left);
        let (right, last) = counted(right);
        let (from, to) = (self.named(left)?, self.named(right)?);
        if self.graph.edges.len() >= EDGES {
            return Err(Why::Large);
        }
        self.graph.edges.push(Edge {
            label: labelled(words),
            counts: [first, last],
            tips: [left_tip, right_tip].map(|tip| tip.map_or(Tip::None, |(_, tip)| *tip)),
            dash: if dashed { Dash::Short } else { Dash::Whole },
            ..Edge::new(End::Node(from), End::Node(to))
        });
        Ok(true)
    }
    fn done(mut self) -> Graph {
        for class in self.classes {
            let above = match class.kind.is_empty() {
                true => String::new(),
                false => format!("«{}»", cut(&class.kind, 40)),
            };
            let name = wrap(&[class.name], Type::new(14.).bold(), 240., 3);
            let mut parts = vec![class.values, class.methods];
            parts.retain(|part| !part.is_empty());
            self.graph.nodes.push(Node {
                group: class.group,
                colors: class.colors,
                ..Node::class(above, name, parts)
            })
        }
        for (whom, words) in self.notes {
            let group = whom.and_then(|n| self.graph.nodes[n].group);
            let own = self.graph.nodes.len();
            self.graph.nodes.push(note(&words, group));
            if let Some(n) = whom {
                self.graph.edges.push(Edge {
                    dash: Dash::Short,
                    ..Edge::new(End::Node(n), End::Node(own))
                })
            }
        }
        self.graph
    }
}
/// Where "--" or ".." stands outside of quotes, before the words of the relation.
fn stroke(source: &str) -> Option<(usize, bool)> {
    let mut quoted = false;
    for (at, c) in source.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return None,
            '-' if !quoted && source[at..].starts_with("--") => return Some((at, false)),
            '.' if !quoted && source[at..].starts_with("..") => return Some((at, true)),
            _ => {}
        }
    }
    None
}
/// A name with the count beside it: `A "1"` or `"1" B`.
fn counted(source: &str) -> (&str, String) {
    let source = source.trim();
    let count = |inner: &str| cut(&lines(inner).join(" "), 16);
    if let Some((name, rest)) = source.strip_suffix('"').and_then(|s| s.rsplit_once('"')) {
        return (name, count(rest));
    }
    match source.strip_prefix('"').and_then(|s| s.split_once('"')) {
        Some((inner, name)) => (name, count(inner)),
        None => (source, String::new()),
    }
}
/// `List~int~` is "List<int>". The first of two signs opens, the second closes.
fn typed(source: &str) -> String {
    if source.matches('~').count() < 2 {
        return source.to_owned();
    }
    let mut deep = 0;
    let mut done = String::with_capacity(source.len());
    let mut signs = source.char_indices().peekable();
    while let Some((at, c)) = signs.next() {
        if c != '~' {
            done.push(c);
            continue;
        }
        // Another one opens only before a letter, and when enough are left to close.
        let next = signs.peek().is_some_and(|(_, c)| c.is_alphanumeric());
        let left = source[at + 1..].matches('~').count();
        if next && left > deep {
            deep += 1;
            done.push('<')
        } else {
            deep = deep.saturating_sub(1);
            done.push('>')
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_in_types_are_closed_again() {
        assert_eq!(typed("List~int~"), "List<int>");
        assert_eq!(
            typed("Map~String, List~int~~ m"),
            "Map<String, List<int>> m"
        );
        assert_eq!(typed("~gizli()"), "~gizli()");
    }
    #[test]
    fn relations_have_their_signs_and_counts() {
        let mut chart = Chart::default();
        for line in [
            "Animal <|-- Duck",
            "Musteri \"1\" *-- \"0..*\" Siparis : verir",
            "Foo --> Bar",
            "Foo ..|> Bar",
            "Foo o-- Bar",
            "Logo --o Foo",
        ] {
            assert_eq!(chart.joined(line), Ok(true), "{line}");
        }
        let tips: Vec<_> = chart.graph.edges.iter().map(|edge| edge.tips).collect();
        use Tip::{Diamond, DiamondHollow, Hollow, None, Open};
        let expected = [
            [Hollow, None],
            [Diamond, None],
            [None, Open],
            [None, Hollow],
            [DiamondHollow, None],
            [None, DiamondHollow],
        ];
        assert_eq!(tips, expected);
        assert_eq!(chart.graph.edges[1].counts, ["1", "0..*"]);
        assert_eq!(chart.graph.edges[1].label, ["verir"]);
        assert_eq!(chart.graph.edges[3].dash, Dash::Short);
        assert_eq!(chart.classes.len(), 7);
        assert_eq!(chart.joined("Foo : bar--"), Ok(false));
    }
}
