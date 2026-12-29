//! Parts of a whole. Each has its share beside it and its name in the list, so that the
//! colour is never the only sign.
use super::text::{after, line};
use crate::drawing::{
    Why,
    graph::NAME,
    scene::{Pen, Scene, Side, Step, Tone, Type, at, oval, rounded},
    words::{cut, width},
};
use iced::{Point, Size, Vector};
use std::f32::consts::{FRAC_PI_2, TAU};

const PARTS: usize = 24;
const RADIUS: f32 = 92.;
const TEXT: Type = Type::new(13.5);
const SHARE: Type = Type::new(12.5);
const ROW: f32 = 26.;

struct Part {
    name: String,
    value: f64,
    /// The value as it was written.
    said: String,
}
pub fn scene(title: String, head: &str, rest: &[&str]) -> Result<Scene, Why> {
    let (mut title, mut shown, mut parts) = (title, false, Vec::new());
    let mut head = head;
    if let Some(more) = after(head, "showData") {
        (shown, head) = (true, more)
    }
    for own in std::iter::once(&head)
        .chain(rest)
        .filter(|line| !line.is_empty())
    {
        if let Some(words) = after(own, "title") {
            title = line(words)
        } else if *own == "showData" {
            shown = true
        } else {
            parts.push(part(own).ok_or(Why::Broken)?)
        }
    }
    let whole: f64 = parts.iter().map(|part| part.value).sum();
    if parts.len() > PARTS {
        return Err(Why::Large);
    }
    if !whole.is_finite() || whole <= 0. {
        return Err(Why::Broken);
    }
    super::whole(draw(&title, &parts, whole, shown))
}
/// `"Name" : 12.5`
fn part(source: &str) -> Option<Part> {
    let (name, value) = source.rsplit_once(':')?;
    let name = name.trim();
    let quoted = name.strip_prefix('"')?.strip_suffix('"')?;
    let said = value.trim();
    let value: f64 = said.parse().ok()?;
    (value.is_finite() && value >= 0.).then(|| Part {
        name: cut(&line(quoted), 48),
        value,
        said: cut(said, 14),
    })
}
/// The point on a circle, from the top in the direction of a clock.
fn round(middle: Point, radius: f32, turn: f32) -> Point {
    let angle = turn * TAU - FRAC_PI_2;
    middle + Vector::new(angle.cos(), angle.sin()) * radius
}
/// A piece of the circle between two turns.
fn piece(middle: Point, radius: f32, from: f32, to: f32) -> Vec<Step> {
    if to - from > 0.9999 {
        return oval(middle, radius, radius);
    }
    let mut steps = vec![Step::Move(middle), Step::Line(round(middle, radius, from))];
    let count = ((to - from) * 8.).ceil().max(1.);
    let each = (to - from) / count;
    // How far the control points of a bow of this angle lie from its ends.
    let far = 4. / 3. * (each * TAU / 4.).tan() * radius;
    let along = |turn: f32| {
        let angle = turn * TAU;
        Vector::new(angle.cos(), angle.sin()) * far
    };
    for n in 0..count as usize {
        let (a, b) = (from + each * n as f32, from + each * (n + 1) as f32);
        let (first, last) = (round(middle, radius, a), round(middle, radius, b));
        steps.push(Step::Curve(first + along(a), last - along(b), last))
    }
    steps.push(Step::Close);
    steps
}
fn percent(share: f64) -> String {
    let percent = share * 100.;
    match (percent - percent.round()).abs() < 0.05 {
        true => format!("{percent:.0}%"),
        false => format!("{percent:.1}%"),
    }
}
fn draw(title: &str, parts: &[Part], whole: f64, shown: bool) -> Scene {
    let mut scene = Scene::default();
    let top = if title.is_empty() { 14. } else { 48. };
    let list = ROW * parts.len() as f32;
    let high = (2. * RADIUS + 44.).max(list);
    // The shares stand around the circle.
    let middle = at(RADIUS + 54., top + high / 2.);
    let mut turn = 0.;
    let gap = Some(Pen::new(Tone::Ground, 2.));
    for (n, part) in parts.iter().enumerate() {
        let share = part.value / whole;
        let next = turn + share as f32;
        if share > 0. {
            let steps = piece(middle, RADIUS, turn, next);
            let gap = gap.filter(|_| share < 0.9999);
            scene.shape(steps, Some(Tone::Series(n.min(254) as u8)), gap)
        }
        if share >= 0.035 {
            let place = round(middle, RADIUS + 22., (turn + next) / 2.);
            scene.words(place, Side::Middle, &percent(share), SHARE, Tone::Fg)
        }
        turn = next
    }
    let left = 2. * RADIUS + 124.;
    let names = parts
        .iter()
        .map(|part| width(&part.name, TEXT))
        .fold(60., f32::max);
    let shares = left + 20. + names + 64.;
    let values = parts
        .iter()
        .map(|part| width(&part.said, SHARE))
        .fold(0., f32::max);
    let right = shares + if shown { values + 24. } else { 0. };
    for (n, part) in parts.iter().enumerate() {
        let y = middle.y - list / 2. + ROW * (n as f32 + 0.5);
        let steps = rounded(left, y - 5.5, 11., 11., 3.);
        scene.shape(steps, Some(Tone::Series(n.min(254) as u8)), None);
        scene.words(at(left + 20., y), Side::Left, &part.name, TEXT, Tone::Fg);
        let share = percent(part.value / whole);
        scene.words(at(shares, y), Side::Right, &share, SHARE, Tone::Muted);
        if shown {
            scene.words(at(right, y), Side::Right, &part.said, SHARE, Tone::Muted)
        }
    }
    let wide = (right + 20.).max(width(title, NAME) + 40.);
    scene.words(at(wide / 2., 24.), Side::Middle, title, NAME, Tone::Fg);
    scene.size = Size::new(wide, top + high + 14.);
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shares_are_those_of_the_values() {
        let rest = ["title Diller", "\"Rust\" : 75", "\"Kabuk\" : 25"];
        let scene = scene(String::new(), "showData", &rest).unwrap();
        let has = |words: &str| {
            let mut items = scene.items.iter();
            items.any(|item| matches!(item, crate::drawing::scene::Item::Words { text, .. } if text == words))
        };
        for words in ["Diller", "Rust", "75%", "25%", "75"] {
            assert!(has(words), "{words}");
        }
        assert_eq!(percent(0.0312), "3.1%");
        assert_eq!(percent(0.5), "50%");
        assert_eq!(percent(0.625), "62.5%");
    }
    #[test]
    fn what_is_no_number_is_no_part() {
        for bad in [
            "\"a\" : x",
            "\"a\" : -3",
            "\"a\" : NaN",
            "\"a\" : inf",
            "a : 3",
            "\"a\"",
        ] {
            assert!(scene(String::new(), "", &[bad]).is_err(), "{bad}");
        }
        assert!(scene(String::new(), "", &["\"a\" : 0"]).is_err());
        assert!(scene(String::new(), "", &["\"a\" : 1"]).is_ok());
    }
}
