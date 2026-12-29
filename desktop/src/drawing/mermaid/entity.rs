//! Tables of a database, their columns, and how many of one belong to the other.
use super::{
    flow::{labelled, way},
    text::{after, line},
};
use crate::drawing::{
    Why,
    graph::{EDGES, Edge, End, Graph, NODES, Node, Tip},
    scene::{Dash, Scene},
    words::cut,
};
use std::collections::HashMap;

const COLUMNS: usize = 60;
const LONG: usize = 48;

#[derive(Default)]
struct Table {
    name: String,
    rows: Vec<Vec<String>>,
}
#[derive(Default)]
struct Chart {
    graph: Graph,
    tables: Vec<Table>,
    known: HashMap<String, usize>,
    /// The table whose columns come line by line.
    inside: Option<usize>,
}
pub fn scene(title: String, rest: &[&str]) -> Result<Scene, Why> {
    let mut chart = Chart::default();
    chart.graph.title = title;
    for line in rest {
        chart.line(line)?
    }
    if chart.inside.is_some() {
        return Err(Why::Broken);
    }
    let Chart {
        mut graph, tables, ..
    } = chart;
    let nodes = tables
        .into_iter()
        .map(|table| Node::table(table.name, table.rows));
    graph.nodes = nodes.collect();
    super::placed(graph)
}
impl Chart {
    fn line(&mut self, source: &str) -> Result<(), Why> {
        if let Some(n) = self.inside {
            if source == "}" {
                self.inside = None;
                return Ok(());
            }
            return self.column(n, source);
        }
        let unseen = ["classDef", "class", "style"];
        if unseen.iter().any(|word| after(source, word).is_some()) {
            return Ok(());
        }
        if let Some(name) = after(source, "direction") {
            self.graph.way = way(name).ok_or(Why::Broken)?;
            return Ok(());
        }
        if let Some((name, inner)) = source.split_once('{')
            && ends(source).is_none()
        {
            let n = self.table(name)?;
            // "NAME { }", or all columns on the next lines.
            return match inner.trim() {
                "" => {
                    self.inside = Some(n);
                    Ok(())
                }
                "}" => Ok(()),
                _ => Err(Why::Broken),
            };
        }
        match ends(source) {
            Some(joint) => self.joined(source, joint),
            None => self.table(source).map(|_| ()),
        }
    }
    /// `NAME`, `"Two words"`, `p[Person]`
    fn table(&mut self, source: &str) -> Result<usize, Why> {
        let source = source.split(":::").next().unwrap_or(source).trim();
        let (id, words) = match source.split_once('[') {
            Some((id, words)) => (id.trim(), words.trim_end_matches(']')),
            None => (source, source),
        };
        let quoted = id.len() > 1 && id.starts_with('"') && id.ends_with('"');
        let plain = |c: char| c.is_alphanumeric() || "_-.".contains(c);
        if id.is_empty() || !quoted && !id.chars().all(plain) {
            return Err(Why::Broken);
        }
        let name = cut(&line(words), LONG);
        if let Some(&n) = self.known.get(id) {
            if id != words {
                self.tables[n].name = name
            }
            return Ok(n);
        }
        if self.tables.len() >= NODES {
            return Err(Why::Large);
        }
        self.known.insert(id.to_owned(), self.tables.len());
        self.tables.push(Table {
            name,
            rows: Vec::new(),
        });
        Ok(self.tables.len() - 1)
    }
    /// `string name PK, FK "words"`
    fn column(&mut self, n: usize, source: &str) -> Result<(), Why> {
        let (head, words) = source.split_once('"').unwrap_or((source, ""));
        let mut parts = head.split_whitespace();
        let kind = parts.next().ok_or(Why::Broken)?;
        let name = parts.next().ok_or(Why::Broken)?;
        let keys: Vec<&str> = parts
            .flat_map(|key| key.split(','))
            .filter(|k| !k.is_empty())
            .collect();
        if keys.iter().any(|key| !["PK", "FK", "UK"].contains(key)) {
            return Err(Why::Broken);
        }
        let words = cut(&line(words.trim_end().trim_end_matches('"')), LONG);
        let row = vec![cut(kind, LONG), cut(name, LONG), keys.join(", "), words];
        let rows = &mut self.tables[n].rows;
        rows.push(row);
        if rows.len() > COLUMNS {
            Err(Why::Large)
        } else {
            Ok(())
        }
    }
    fn joined(&mut self, source: &str, joint: Joint) -> Result<(), Why> {
        if self.graph.edges.len() >= EDGES {
            return Err(Why::Large);
        }
        let from = self.table(&source[..joint.from])?;
        let rest = &source[joint.to..];
        let (to, words) = rest.split_once(':').unwrap_or((rest, ""));
        let to = self.table(to)?;
        self.graph.edges.push(Edge {
            label: labelled(words),
            tips: joint.tips,
            dash: if joint.dashed {
                Dash::Short
            } else {
                Dash::Whole
            },
            ..Edge::new(End::Node(from), End::Node(to))
        });
        Ok(())
    }
}
struct Joint {
    /// Where the signs stand in the line.
    from: usize,
    to: usize,
    tips: [Tip; 2],
    dashed: bool,
}
/// The signs between two tables, as `||--o{`.
fn ends(source: &str) -> Option<Joint> {
    let known = |sign: &str| match sign {
        "||" => Some(Tip::One),
        "|o" | "o|" => Some(Tip::MaybeOne),
        "}|" | "|{" => Some(Tip::Many),
        "}o" | "o{" => Some(Tip::MaybeMany),
        _ => None,
    };
    let quotes = |at: usize| source[..at].matches('"').count() % 2 == 1;
    ["--", ".."].iter().find_map(|stroke| {
        source.match_indices(stroke).find_map(|(at, _)| {
            let left = known(source.get(at.checked_sub(2)?..at)?)?;
            let right = known(source.get(at + 2..at + 4)?)?;
            (!quotes(at)).then_some(Joint {
                from: at - 2,
                to: at + 4,
                tips: [left, right],
                dashed: *stroke == "..",
            })
        })
    })
}
