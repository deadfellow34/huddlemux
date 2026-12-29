//! The lines of a sequence.
use super::super::text::{after, color};
use super::{ACTORS, Actor, Chart, DEEP, EVENTS, Event, Message, NOTE, Place, SAID, WHO, wrapped};
use crate::drawing::{Why, graph::Tip};
use std::collections::HashMap;

/// The signs between two names, the longest first.
const ARROWS: [(&str, bool, [Tip; 2]); 10] = [
    ("<<-->>", true, [Tip::Arrow, Tip::Arrow]),
    ("<<->>", false, [Tip::Arrow, Tip::Arrow]),
    ("-->>", true, [Tip::None, Tip::Arrow]),
    ("->>", false, [Tip::None, Tip::Arrow]),
    ("-->", true, [Tip::None, Tip::None]),
    ("--x", true, [Tip::None, Tip::Cross]),
    ("--)", true, [Tip::None, Tip::Open]),
    ("->", false, [Tip::None, Tip::None]),
    ("-x", false, [Tip::None, Tip::Cross]),
    ("-)", false, [Tip::None, Tip::Open]),
];
const FRAMES: [&str; 6] = ["loop", "alt", "opt", "par", "critical", "break"];
/// What has no part in a drawing.
const UNSEEN: [&str; 6] = ["link", "links", "properties", "details", "destroy", "acc"];

#[derive(Default)]
struct Reader {
    chart: Chart,
    known: HashMap<String, usize>,
    /// What is open: a box around names, or a frame.
    open: Vec<Open>,
    /// The next number and how far it goes on.
    number: Option<(usize, usize)>,
}
#[derive(PartialEq)]
enum Open {
    Group(usize),
    Frame,
}
pub fn chart(title: String, rest: &[&str]) -> Result<Chart, Why> {
    let mut reader = Reader::default();
    reader.chart.title = title;
    let mut lines = rest.iter();
    while let Some(own) = lines.next() {
        // A note can go over several lines.
        if begins(own, "note ").is_some_and(|head| !head.contains(':')) {
            let inner: Vec<&str> = lines
                .by_ref()
                .take_while(|line| !line.eq_ignore_ascii_case("end note"))
                .copied()
                .collect();
            reader.line(&format!("{own}: {}", inner.join("<br>")))?;
            continue;
        }
        reader.line(own)?
    }
    match reader.open.is_empty() && !reader.chart.actors.is_empty() {
        true => Ok(reader.chart),
        false => Err(Why::Broken),
    }
}
/// Whether the line begins with this word, however it is written, and what follows.
fn begins<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let head = line.get(..word.len())?;
    head.eq_ignore_ascii_case(word).then(|| &line[word.len()..])
}
impl Reader {
    fn line(&mut self, line: &str) -> Result<(), Why> {
        if self.chart.events.len() >= EVENTS {
            return Err(Why::Large);
        }
        let line = line.trim_end_matches(';').trim_end();
        if UNSEEN.iter().any(|word| after(line, word).is_some()) || line.is_empty() {
            return Ok(());
        }
        let made = after(line, "create").unwrap_or(line);
        for (word, person) in [("participant", false), ("actor", true)] {
            if let Some(rest) = after(made, word) {
                return self.named(rest, person);
            }
        }
        if let Some(rest) = begins(line, "note ") {
            return self.note(rest.trim());
        }
        if self.framed(line)? {
            return Ok(());
        }
        for (word, on) in [("activate", true), ("deactivate", false)] {
            if let Some(name) = after(line, word) {
                let who = self.actor(name)?;
                self.chart.events.push(Event::Active(who, on));
                return Ok(());
            }
        }
        if let Some(rest) = after(line, "autonumber") {
            let mut numbers = rest.split_whitespace().map(|n| n.parse().unwrap_or(1));
            let first = numbers.next().unwrap_or(1).min(9999);
            let step = numbers.next().unwrap_or(1).clamp(1, 1000);
            self.number = (rest != "off").then_some((first, step));
            return Ok(());
        }
        let title = line
            .strip_prefix("title")
            .filter(|rest| rest.starts_with([' ', ':']));
        if let Some(rest) = title.filter(|_| arrow(line).is_none()) {
            self.chart.title = super::super::text::line(rest.trim_start_matches(':'));
            return Ok(());
        }
        self.message(line)
    }
    /// What begins and ends a frame, or a part of one.
    fn framed(&mut self, line: &str) -> Result<bool, Why> {
        if let Some(name) = after(line, "box") {
            // The name of a colour can stand before the title.
            let title = match name.split_once(char::is_whitespace) {
                Some((first, rest)) if color(first).is_some() || first == "transparent" => rest,
                _ if name.starts_with("rgb") => name.split_once(')').map_or("", |(_, rest)| rest),
                _ => name,
            };
            self.open.push(Open::Group(self.chart.groups.len()));
            self.chart.groups.push(super::super::text::line(title));
            return self.nested();
        }
        for word in FRAMES {
            if let Some(words) = after(line, word) {
                let begin = Event::Begin(word, wrapped(words, SAID), None);
                self.chart.events.push(begin);
                self.open.push(Open::Frame);
                return self.nested();
            }
        }
        if let Some(value) = after(line, "rect") {
            let begin = Event::Begin("", Vec::new(), Some(shade(value)));
            self.chart.events.push(begin);
            self.open.push(Open::Frame);
            return self.nested();
        }
        for word in ["else", "and", "option"] {
            if let Some(words) = after(line, word).filter(|_| arrow(line).is_none()) {
                if self.open.last() != Some(&Open::Frame) {
                    return Err(Why::Broken);
                }
                self.chart.events.push(Event::Else(wrapped(words, SAID)));
                return Ok(true);
            }
        }
        if line != "end" {
            return Ok(false);
        }
        if self.open.pop().ok_or(Why::Broken)? == Open::Frame {
            self.chart.events.push(Event::End)
        }
        Ok(true)
    }
    fn nested(&self) -> Result<bool, Why> {
        if self.open.len() > DEEP {
            Err(Why::Large)
        } else {
            Ok(true)
        }
    }
    /// `A as Ayşe`
    fn named(&mut self, rest: &str, person: bool) -> Result<(), Why> {
        let (id, words) = rest.split_once(" as ").unwrap_or((rest, rest));
        let bare = id.split("@{").next().unwrap_or(id);
        let words = if words == rest { bare } else { words };
        let who = self.actor(bare)?;
        let group = self.open.iter().rev().find_map(|open| match open {
            Open::Group(g) => Some(*g),
            Open::Frame => None,
        });
        let actor = &mut self.chart.actors[who];
        actor.lines = wrapped(words, WHO);
        actor.person = person;
        actor.group = group;
        Ok(())
    }
    /// The one of this name, who is new with the first mention.
    fn actor(&mut self, id: &str) -> Result<usize, Why> {
        let id = id.trim();
        if id.is_empty() || id.len() > 200 {
            return Err(Why::Broken);
        }
        if let Some(&n) = self.known.get(id) {
            return Ok(n);
        }
        if self.chart.actors.len() >= ACTORS {
            return Err(Why::Large);
        }
        self.known.insert(id.to_owned(), self.chart.actors.len());
        self.chart.actors.push(Actor {
            id: id.to_owned(),
            lines: wrapped(id, WHO),
            ..Default::default()
        });
        Ok(self.chart.actors.len() - 1)
    }
    /// `right of A: …`, `over A,B: …`
    fn note(&mut self, rest: &str) -> Result<(), Why> {
        let (place, words) = rest.split_once(':').ok_or(Why::Broken)?;
        let place = if let Some(name) = begins(place, "left of ") {
            Place::Left(self.actor(name)?)
        } else if let Some(name) = begins(place, "right of ") {
            Place::Right(self.actor(name)?)
        } else {
            let names = begins(place, "over ").ok_or(Why::Broken)?;
            let (a, b) = names.split_once(',').unwrap_or((names, names));
            let (a, b) = (self.actor(a)?, self.actor(b)?);
            Place::Over(a.min(b), a.max(b))
        };
        self.chart
            .events
            .push(Event::Note(place, wrapped(words, NOTE)));
        Ok(())
    }
    fn message(&mut self, line: &str) -> Result<(), Why> {
        let (from, to, dashed, tips, words) = arrow(line).ok_or(Why::Broken)?;
        let (on, off) = (to.starts_with('+'), to.starts_with('-'));
        let from = self.actor(from)?;
        let to = self.actor(to.trim_start_matches(['+', '-']))?;
        let number = self.number.map(|(number, _)| number);
        if let Some((number, step)) = &mut self.number {
            *number += *step
        }
        self.chart.events.push(Event::Message(Message {
            from,
            to,
            lines: wrapped(words, SAID),
            dashed,
            tips,
            number,
        }));
        if on {
            self.chart.events.push(Event::Active(to, true))
        }
        if off {
            self.chart.events.push(Event::Active(from, false))
        }
        Ok(())
    }
}
/// `A->>B: words`. A name can have strokes, so the first sign counts that leaves two names.
fn arrow(line: &str) -> Option<(&str, &str, bool, [Tip; 2], &str)> {
    let (head, words) = line.split_once(':').unwrap_or((line, ""));
    for (at, _) in head.char_indices().filter(|(_, c)| "<-".contains(*c)) {
        let own = ARROWS
            .iter()
            .find(|(sign, ..)| head[at..].starts_with(sign));
        let Some((sign, dashed, tips)) = own else {
            continue;
        };
        let (from, to) = (head[..at].trim(), head[at + sign.len()..].trim());
        if !from.is_empty() && !to.is_empty() && !to.contains("->") && !to.contains("-)") {
            return Some((from, to, *dashed, *tips, words.trim()));
        }
    }
    None
}
/// "rgb(191, 223, 255)", also with a fourth number, or a name.
fn shade(value: &str) -> [u8; 3] {
    let inner = value
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'));
    let numbers = inner.map(|(inner, _)| inner.split(',').map(|n| n.trim().parse::<u8>().ok()));
    let mut numbers = numbers.into_iter().flatten().flatten();
    match (numbers.next(), numbers.next(), numbers.next()) {
        (Some(r), Some(g), Some(b)) => [r, g, b],
        _ => color(value).unwrap_or([120, 140, 170]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_with_their_signs() {
        for (line, from, to, dashed, tip, words) in [
            ("A->>B: Merhaba", "A", "B", false, Tip::Arrow, "Merhaba"),
            ("A-->>+B: x", "A", "+B", true, Tip::Arrow, "x"),
            ("web-app->>db: x", "web-app", "db", false, Tip::Arrow, "x"),
            (
                "web-xml->>db: x: y",
                "web-xml",
                "db",
                false,
                Tip::Arrow,
                "x: y",
            ),
            ("A-xB: x", "A", "B", false, Tip::Cross, "x"),
            ("A--)B: x", "A", "B", true, Tip::Open, "x"),
            (
                "Ana Sayfa->Ürün Servisi: x",
                "Ana Sayfa",
                "Ürün Servisi",
                false,
                Tip::None,
                "x",
            ),
        ] {
            let read = arrow(line);
            assert_eq!(
                read.map(|r| (r.0, r.1, r.2, r.3[1], r.4)),
                Some((from, to, dashed, tip, words)),
                "{line}"
            );
        }
        assert_eq!(arrow("A B: x"), None);
        assert_eq!(arrow("->>B: x"), None);
    }
    #[test]
    fn numbers_frames_and_names_are_kept() {
        let source = [
            "autonumber 5 5",
            "box Aqua Sunucu",
            "participant A as Ayşe",
            "end",
            "actor B",
            "A->>+B: bir",
            "alt var",
            "B-->>-A: iki",
            "else yok",
            "Note over A,B: not",
            "end",
        ];
        let chart = chart(String::new(), &source).unwrap();
        assert_eq!(chart.groups, ["Sunucu"]);
        assert_eq!(chart.actors[0].lines, ["Ayşe"]);
        assert_eq!(
            (chart.actors[0].group, chart.actors[1].group),
            (Some(0), None)
        );
        assert!(chart.actors[1].person);
        let numbers = chart.events.iter().filter_map(|event| match event {
            Event::Message(m) => m.number,
            _ => None,
        });
        assert_eq!(numbers.collect::<Vec<_>>(), [5, 10]);
        let active = chart
            .events
            .iter()
            .filter(|e| matches!(e, Event::Active(1, _)));
        assert_eq!(active.count(), 2);
    }
    #[test]
    fn an_open_frame_and_an_end_too_many_are_broken() {
        for source in [
            &["loop x", "A->>B: a"][..],
            &["A->>B: a", "end"],
            &["else a"],
            &["A B"],
        ] {
            assert_eq!(chart(String::new(), source), Err(Why::Broken), "{source:?}");
        }
        let deep = vec!["loop x"; 20];
        assert_eq!(chart(String::new(), &deep), Err(Why::Large));
    }
}
