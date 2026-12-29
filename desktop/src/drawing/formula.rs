//! A formula in the way of TeX. RaTeX reads and sets it; here its letters and lines become a
//! scene. It has bounds of its own for depth, macros and work.
use super::scene::{Pen, Scene, Side, Step, Tone, Type, at};
use iced::{Point, Size};
use ratex_layout::{LayoutOptions, layout, to_display_list, validate_layout};
use ratex_types::{color::Color, display_item::DisplayItem, path_command::PathCommand};
use std::{borrow::Cow, collections::HashMap};
use ttf_parser::{Face, OutlineBuilder};

/// Size of its letters. Those of these faces look smaller than the ones of the page.
const SIZE: f32 = 19.;
/// Longer ones are no formulas that a person reads.
const LONGEST: usize = 6000;
/// So many letters and lines are drawn at most.
const MOST: usize = 4000;
/// Room around it, for what reaches out of its box.
const EDGE: f32 = 4.;

pub fn scene(tex: &str) -> Option<Scene> {
    if tex.len() > LONGEST || tex.trim().is_empty() {
        return None;
    }
    let nodes = ratex_parser::parse(&cleaned(tex)).ok()?;
    let boxed = layout(&nodes, &LayoutOptions::default());
    validate_layout(&boxed).ok()?;
    let list = to_display_list(&boxed);
    if list.items.is_empty() || list.items.len() > MOST {
        return None;
    }
    let side = |em: f64| em as f32 * SIZE + 2. * EDGE;
    let mut scene = Scene {
        size: Size::new(side(list.width), side(list.total_height())),
        items: Vec::with_capacity(list.items.len()),
    };
    let mut faces = Faces::default();
    for item in &list.items {
        draw(&mut scene, &mut faces, item)
    }
    scene.sound().then_some(scene)
}
/// Without what names or numbers a formula for the rest of a paper, which nothing is drawn of.
fn cleaned(tex: &str) -> Cow<'_, str> {
    let mut text = Cow::Borrowed(tex.trim());
    for name in ["\\label{", "\\require{"] {
        while let Some(from) = text.find(name) {
            let Some(n) = text[from..].find('}') else {
                break;
            };
            text = Cow::Owned([&text[..from], &text[from + n + 1..]].concat())
        }
    }
    text
}
fn place(x: f64, y: f64) -> Point {
    at(x as f32 * SIZE + EDGE, y as f32 * SIZE + EDGE)
}
/// Black is the colour of the text, whatever that is in the theme.
fn tone(color: &Color) -> Tone {
    let part = |v: f32| (v * 255.).round().clamp(0., 255.) as u8;
    match [color.r, color.g, color.b].map(part) {
        [0, 0, 0] => Tone::Fg,
        rgb => Tone::Word(rgb),
    }
}
fn ground(color: &Color) -> Tone {
    match tone(color) {
        Tone::Word(rgb) => Tone::Tint(rgb),
        other => other,
    }
}
fn draw(scene: &mut Scene, faces: &mut Faces, item: &DisplayItem) {
    match item {
        DisplayItem::GlyphPath {
            x,
            y,
            scale,
            font,
            char_code,
            color,
        } => {
            let Some(letter) = char::from_u32(*char_code) else {
                return;
            };
            let (from, size) = (place(*x, *y), *scale as f32 * SIZE);
            match faces.outline(font, letter, from, size) {
                Some(steps) if steps.is_empty() => {}
                Some(steps) => scene.shape(steps, Some(tone(color)), None),
                // Words inside of a formula, in a script that these faces do not have.
                None => {
                    let middle = at(from.x, from.y - size * 0.34);
                    let kind = Type::new(size * 0.86);
                    scene.words(middle, Side::Left, &letter.to_string(), kind, tone(color))
                }
            }
        }
        DisplayItem::Line {
            x,
            y,
            width,
            thickness,
            color,
            dashed,
        } => {
            let (from, wide) = (place(*x, *y), *width as f32 * SIZE);
            let mut pen = Pen::new(tone(color), (*thickness as f32 * SIZE).max(0.9));
            if *dashed {
                pen.dash = super::scene::Dash::Long
            }
            let line = [from, at(from.x + wide, from.y)];
            scene.crisp(super::scene::open(&line), None, Some(pen))
        }
        DisplayItem::Rect {
            x,
            y,
            width,
            height,
            color,
        } => {
            let from = place(*x, *y);
            let (w, h) = (*width as f32 * SIZE, *height as f32 * SIZE);
            // The edges of a frame are thin ones of these as well.
            let tone = if w.min(h) < 2. {
                tone(color)
            } else {
                ground(color)
            };
            let steps = super::scene::rounded(from.x, from.y, w, h, 0.);
            scene.shape(steps, Some(tone), None)
        }
        DisplayItem::Path {
            x,
            y,
            commands,
            fill,
            color,
        } => {
            let p = |dx: f64, dy: f64| place(x + dx, y + dy);
            let step = |command: &PathCommand| match *command {
                PathCommand::MoveTo { x, y } => Step::Move(p(x, y)),
                PathCommand::LineTo { x, y } => Step::Line(p(x, y)),
                PathCommand::QuadTo { x1, y1, x, y } => Step::Quad(p(x1, y1), p(x, y)),
                PathCommand::CubicTo {
                    x1,
                    y1,
                    x2,
                    y2,
                    x,
                    y,
                } => Step::Curve(p(x1, y1), p(x2, y2), p(x, y)),
                PathCommand::Close => Step::Close,
            };
            let steps = commands.iter().map(step).collect();
            let pen = (!fill).then(|| Pen::new(tone(color), 0.045 * SIZE));
            scene.shape(steps, fill.then(|| tone(color)), pen)
        }
    }
}

/// The faces a formula needs, read once for it.
#[derive(Default)]
struct Faces(HashMap<String, Option<Face<'static>>>);
impl Faces {
    /// None when the face has no such letter.
    fn outline(&mut self, name: &str, letter: char, from: Point, size: f32) -> Option<Vec<Step>> {
        let read = || {
            let bytes = ratex_katex_fonts::ttf_bytes(&format!("KaTeX_{name}.ttf"))?;
            match bytes {
                Cow::Borrowed(bytes) => Face::parse(bytes, 0).ok(),
                Cow::Owned(_) => None,
            }
        };
        let face = self
            .0
            .entry(name.to_owned())
            .or_insert_with(read)
            .as_ref()?;
        let glyph = face.glyph_index(letter)?;
        let mut pen = Outline {
            steps: Vec::new(),
            from,
            by: size / f32::from(face.units_per_em()),
        };
        // Nothing comes back for a blank.
        face.outline_glyph(glyph, &mut pen);
        Some(pen.steps)
    }
}
/// The faces count upwards, the window downwards.
struct Outline {
    steps: Vec<Step>,
    from: Point,
    by: f32,
}
impl Outline {
    fn p(&self, x: f32, y: f32) -> Point {
        at(self.from.x + x * self.by, self.from.y - y * self.by)
    }
}
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.steps.push(Step::Move(self.p(x, y)))
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.steps.push(Step::Line(self.p(x, y)))
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.steps.push(Step::Quad(self.p(x1, y1), self.p(x, y)))
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let step = Step::Curve(self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        self.steps.push(step)
    }
    fn close(&mut self) {
        self.steps.push(Step::Close)
    }
}

#[cfg(test)]
mod tests {
    use super::super::scene::Item;
    use super::*;

    #[test]
    fn formulas_of_assistants_are_drawn_with_real_letters() {
        for tex in [
            r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}",
            r"\sum_{i=1}^{n} i = \frac{n(n+1)}{2} \label{eq:sum}",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            r"f(x)=\begin{cases}1 & x>0\\0 & \text{else}\end{cases}",
            r"\begin{aligned} a &= b \\ &= c \end{aligned}",
            r"\hat{\beta} = (X^\top X)^{-1}X^\top y",
        ] {
            let scene = scene(tex).unwrap_or_else(|| panic!("{tex}"));
            let words = |item: &Item| matches!(item, Item::Words { .. });
            assert!(!scene.items.iter().any(words), "{tex}");
            assert!(scene.size.width > 40. && scene.size.height > 15., "{tex}");
        }
        // The faces lack this letter, so it is one of the page.
        let own = scene(r"\text{中} = 1").unwrap();
        assert!(own.items.iter().any(|i| matches!(i, Item::Words { .. })));
    }
    #[test]
    fn a_fraction_has_its_parts_over_and_under_the_line() {
        let scene = scene(r"\frac{a}{b}").unwrap();
        let tops = scene.items.iter().filter_map(|item| match item {
            Item::Shape { steps, .. } => steps.iter().find_map(|s| match s {
                Step::Move(p) => Some(p.y),
                _ => None,
            }),
            _ => None,
        });
        let mut tops: Vec<_> = tops.collect();
        tops.sort_by(f32::total_cmp);
        assert_eq!(tops.len(), 3, "two letters and a line");
        assert!(tops[0] < tops[1] && tops[1] < tops[2]);
    }
    #[test]
    fn what_is_no_formula_or_wants_too_much_is_not_drawn() {
        let deep = "{".repeat(3000);
        let long = "x+".repeat(4000);
        let bomb = r"\def\a#1{#1#1}\a{\a{\a{\a{\a{\a{\a{\a{\a{\a{\a{\a{\a{\a{\a{x}}}}}}}}}}}}}}}";
        for tex in [
            "",
            "  ",
            r"\frac{a}",
            r"\begin{pmatrix} a",
            r"\includegraphics{/etc/passwd}",
            r"\input{x}",
            r"\kern99999em x",
            &deep,
            &long,
            bomb,
        ] {
            let start = std::time::Instant::now();
            assert!(scene(tex).is_none(), "{}", &tex[..tex.len().min(40)]);
            assert!(start.elapsed().as_secs() < 2);
        }
    }
}
