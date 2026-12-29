//! Reads the diagrams that assistants write in the language of Mermaid: flowcharts,
//! sequences, states, classes, entities, pies and plans. Everything else stays code, and so
//! does what cannot be read for certain: a wrong drawing would be worse than none.
mod class;
mod entity;
mod flow;
mod gantt;
mod pie;
mod sequence;
mod state;
#[cfg(test)]
mod tests;
mod text;

use super::{Why, graph::Graph, scene::Scene};
use std::borrow::Cow;

/// Longer ones are not read.
const LONGEST: usize = 40_000;
const LINES: usize = 1500;
const WIDE: usize = 4000;

pub fn scene(source: &str) -> Result<Scene, Why> {
    let wide = source.lines().any(|line| line.len() > WIDE);
    if source.len() > LONGEST || source.lines().count() > LINES || wide {
        return Err(Why::Large);
    }
    let (title, source) = opening(source);
    let source = without_directives(source);
    let lines = source.lines().map(str::trim);
    let lines = lines.filter(|line| !line.is_empty() && !line.starts_with("%%"));
    let lines: Vec<&str> = lines.filter(|line| !told(line)).collect();
    let (first, rest) = lines.split_first().ok_or(Why::Broken)?;
    let first = first.trim_end_matches(';');
    let (kind, more) = first.split_once(char::is_whitespace).unwrap_or((first, ""));
    let more = more.trim();
    match kind {
        "graph" | "flowchart" | "flowchart-elk" => flow::scene(title, more, rest),
        "sequenceDiagram" => sequence::scene(title, rest),
        "stateDiagram" | "stateDiagram-v2" => state::scene(title, rest),
        "classDiagram" | "classDiagram-v2" => class::scene(title, rest),
        "erDiagram" => entity::scene(title, rest),
        "pie" => pie::scene(title, more, rest),
        "gantt" => gantt::scene(title, rest),
        _ => Err(Why::Unknown),
    }
}
/// The title between two lines of dashes at the beginning, and what comes after them.
fn opening(source: &str) -> (String, &str) {
    let source = source.trim_start();
    let Some((inner, rest)) = source
        .strip_prefix("---")
        .and_then(|s| s.split_once("\n---"))
    else {
        return (String::new(), source);
    };
    let title = inner
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("title:"));
    let title = title.map(|title| text::line(title.trim().trim_matches(['"', '\''])));
    (title.unwrap_or_default(), rest)
}
/// `%%{init: …}%%` chooses colours and fonts, which the theme does here.
fn without_directives(source: &str) -> Cow<'_, str> {
    let mut source = Cow::Borrowed(source);
    while let Some(from) = source.find("%%{") {
        let end = source[from..]
            .find("}%%")
            .map_or(source.len(), |n| from + n + 3);
        source = Cow::Owned([&source[..from], &source[end..]].concat())
    }
    source
}
/// What only a program that reads aloud needs.
fn told(line: &str) -> bool {
    line.starts_with("accTitle") || line.starts_with("accDescr")
}
/// What has more boxes or lines than a person can follow gets no places.
fn placed(graph: Graph) -> Result<Scene, Why> {
    match graph.nodes.is_empty() {
        true => Err(Why::Broken),
        false => graph.scene().ok_or(Why::Large),
    }
}
/// A drawing of a size that can be shown.
fn whole(scene: Scene) -> Result<Scene, Why> {
    if scene.sound() {
        Ok(scene)
    } else {
        Err(Why::Large)
    }
}
