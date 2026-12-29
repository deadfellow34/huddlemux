//! The letters of the terminal, shaped once and kept as long as they are in view.
use iced::{
    Font, Pixels, Size, Vector,
    advanced::text::{self, Paragraph as _},
    alignment::Vertical,
    font::{Style, Weight},
};
use std::{cell::Cell, collections::HashMap};

type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;
/// How high a row is, by the size of its letters.
const HIGH: f32 = 1.35;
/// So much wider or narrower than its cells a run may be.
const SLACK: f32 = 0.6;
/// After so many shapes those that are out of view go.
const KEPT: usize = 4000;

/// The size of letters and cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Face {
    pub size: f32,
    pub cell: Size,
}
impl Face {
    pub fn of(size: f32) -> Self {
        thread_local!(static LAST: Cell<Option<Face>> = const { Cell::new(None) });
        if let Some(face) = LAST.get().filter(|face| face.size == size) {
            return face;
        }
        let high = (size * HIGH).round();
        let ten = Paragraph::with_text(plain("0123456789", size, high, Look::default()));
        let width = (ten.min_width() / 10.).clamp(size * 0.3, size * 2.);
        let face = Self {
            size,
            cell: Size::new(width, high),
        };
        LAST.set(Some(face));
        face
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Look {
    pub bold: bool,
    pub slanted: bool,
}
impl Look {
    fn font(self) -> Font {
        let mut font = crate::theme::mono();
        // Another family would be taken for a style that this one has not.
        if self.bold && crate::fonts::code_has(true, false) {
            font.weight = Weight::Bold
        }
        if self.slanted && crate::fonts::code_has(font.weight == Weight::Bold, true) {
            font.style = Style::Italic
        }
        font
    }
}
fn plain<C>(content: C, size: f32, high: f32, look: Look) -> text::Text<C, Font> {
    text::Text {
        content,
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: text::LineHeight::Absolute(Pixels(high)),
        font: look.font(),
        align_x: text::Alignment::Left,
        align_y: Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: text::Wrapping::None,
    }
}
/// The face for code has these, and each is as wide as a cell.
pub(super) fn simple(sign: char) -> bool {
    sign < '\u{180}'
}

pub(super) enum Shape {
    /// It begins so far from its first cell.
    One(Paragraph, Vector),
    /// Its letters are not as wide as cells, so each has to be put into its own.
    Apart,
}
struct Kept {
    shape: Shape,
    turn: u64,
}
#[derive(Default)]
pub(super) struct Shapes {
    face: Option<Face>,
    runs: HashMap<Look, HashMap<String, Kept>>,
    signs: HashMap<Look, HashMap<String, Kept>>,
    turn: u64,
}
impl Shapes {
    /// Before a frame. What the last one has drawn may go now, if it is not needed again.
    pub fn begin(&mut self, face: Face) {
        if self.face != Some(face) {
            *self = Self {
                face: Some(face),
                turn: self.turn,
                ..Self::default()
            }
        }
        let all = self.runs.values_mut().chain(self.signs.values_mut());
        let count: usize = all.map(|kept| kept.len()).sum();
        if count > KEPT {
            let turn = self.turn;
            for kept in self.runs.values_mut().chain(self.signs.values_mut()) {
                kept.retain(|_, one| one.turn == turn)
            }
        }
        self.turn += 1
    }
    /// Simple letters, one in each cell.
    pub fn run(&mut self, face: Face, look: Look, text: &str) -> &Shape {
        let kept = self.runs.entry(look).or_default();
        found(kept, text, self.turn, || {
            let run = Paragraph::with_text(plain(text, face.size, face.cell.height, look));
            let wanted = face.cell.width * text.chars().count() as f32;
            // Blanks at the end are not counted by everybody, and there are none.
            match (run.min_width() - wanted).abs() <= SLACK {
                true => Shape::One(run, Vector::ZERO),
                false => Shape::Apart,
            }
        })
    }
    /// One letter with its marks in the middle of its cells, smaller if it is too wide.
    pub fn sign(&mut self, face: Face, look: Look, text: &str, cells: usize) -> &Shape {
        let kept = self.signs.entry(look).or_default();
        found(kept, text, self.turn, || {
            let room = face.cell.width * cells as f32;
            let sized = |size| Paragraph::with_text(plain(text, size, face.cell.height, look));
            let mut sign = sized(face.size);
            let wide = sign.min_width();
            if wide > room + SLACK {
                sign = sized((face.size * room / wide).max(4.))
            }
            let left = (room - sign.min_width()).max(0.) / 2.;
            Shape::One(sign, Vector::new(left, 0.))
        })
    }
}
fn found<'a>(
    kept: &'a mut HashMap<String, Kept>,
    text: &str,
    turn: u64,
    make: impl FnOnce() -> Shape,
) -> &'a Shape {
    if !kept.contains_key(text) {
        let shape = make();
        kept.insert(text.to_owned(), Kept { shape, turn });
    }
    let one = kept.get_mut(text).expect("it is there now");
    one.turn = turn;
    &one.shape
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_stand_in_their_cells() {
        crate::fonts::prepare("", "");
        let face = Face::of(13.);
        assert!(face.cell.width > 5. && face.cell.width < 10., "{face:?}");
        assert_eq!(face.cell.height, 18.);
        let mut shapes = Shapes::default();
        shapes.begin(face);
        for look in [
            Look::default(),
            Look {
                bold: true,
                slanted: false,
            },
            Look {
                bold: true,
                slanted: true,
            },
        ] {
            let run = shapes.run(face, look, "fn main() -> ışğçöü İŞĞ != ===");
            assert!(
                matches!(run, Shape::One(_, left) if left.x == 0.),
                "{look:?}"
            );
        }
        // A wide sign has two cells, and stands in their middle.
        let Shape::One(wide, left) = shapes.sign(face, Look::default(), "漢", 2) else {
            panic!()
        };
        assert!(left.x + wide.min_width() <= 2. * face.cell.width + SLACK);
    }
    #[test]
    fn shapes_go_when_nobody_needs_them() {
        let face = Face::of(13.);
        let mut shapes = Shapes::default();
        for turn in 0..3 {
            shapes.begin(face);
            for n in 0..KEPT {
                shapes.run(face, Look::default(), &format!("{turn}.{n}"));
            }
        }
        shapes.begin(face);
        let count: usize = shapes.runs.values().map(HashMap::len).sum();
        assert_eq!(count, KEPT);
        // Another size needs new ones.
        shapes.begin(Face::of(15.));
        assert!(shapes.runs.is_empty());
    }
}
