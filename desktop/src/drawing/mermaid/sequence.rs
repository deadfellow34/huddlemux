//! Sequences: who says what to whom, from the top to the bottom.
mod lay;
mod read;

use super::text::lines;
use crate::drawing::{
    Why,
    graph::Tip,
    scene::{Scene, Type},
    words::wrap,
};

/// More than this no person can follow.
const ACTORS: usize = 40;
const EVENTS: usize = 400;
const DEEP: usize = 8;

/// The words of those who speak, on the lines between them, and in notes.
const WHO: Type = Type::new(14.);
const SAID: Type = Type::new(13.);
const NOTE: Type = Type::new(12.5);
const WIDE: f32 = 250.;

#[derive(Clone, Debug, Default, PartialEq)]
struct Actor {
    id: String,
    lines: Vec<String>,
    person: bool,
    /// The number of the box around some of them.
    group: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Left(usize),
    Right(usize),
    Over(usize, usize),
}
#[derive(Clone, Debug, PartialEq)]
struct Message {
    from: usize,
    to: usize,
    lines: Vec<String>,
    dashed: bool,
    tips: [Tip; 2],
    number: Option<usize>,
}
#[derive(Clone, Debug, PartialEq)]
enum Event {
    Message(Message),
    Note(Place, Vec<String>),
    /// Somebody begins to work, or ends it.
    Active(usize, bool),
    /// "loop", "alt" and others with their words. `rect` has only a colour.
    Begin(&'static str, Vec<String>, Option<[u8; 3]>),
    Else(Vec<String>),
    End,
}
#[derive(Clone, Debug, Default, PartialEq)]
struct Chart {
    title: String,
    actors: Vec<Actor>,
    groups: Vec<String>,
    events: Vec<Event>,
}
pub fn scene(title: String, rest: &[&str]) -> Result<Scene, Why> {
    let chart = read::chart(title, rest)?;
    super::whole(lay::scene(&chart))
}
fn wrapped(words: &str, kind: Type) -> Vec<String> {
    wrap(&lines(words), kind, WIDE, 10)
}
