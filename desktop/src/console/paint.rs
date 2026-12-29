//! Draws the screen of a terminal: grounds, marked text and frames below, letters above.
use super::{
    boxes,
    colors::{Colors, readable},
    glyphs::{Face, Look, Shape, Shapes, simple},
    live::Screen,
    mouse::Link,
};
use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line, Point as Cell},
    selection::SelectionRange,
    term::cell::Flags,
    vte::ansi::{CursorShape, NamedColor},
};
use iced::{
    Border, Color, Point, Rectangle, Renderer, Size,
    advanced::{Renderer as _, renderer::Quad, text::Renderer as _},
    border::Radius,
};

/// More marks on one letter than this are a heap, and higher than a row.
const MARKS: usize = 8;
/// The caret stands out from the ground that it stands on at least so much.
const SEEN: f32 = 1.6;

/// Where the caret is drawn, and how.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Caret {
    /// The keyboard is here.
    Full,
    /// It is somewhere else.
    Hollow,
    None,
}
/// The line under or through letters.
#[derive(Clone, Copy, PartialEq)]
enum Rule {
    Single,
    Double,
    Wave,
    Dotted,
    Dashed,
    Through,
}
struct Drawn<'a> {
    sign: char,
    marks: &'a [char],
    look: Look,
    /// 0 for the second half of a wide one.
    cells: usize,
    fg: Color,
    bg: Color,
    rules: [Option<(Rule, Color)>; 2],
}
pub(super) struct Canvas<'a> {
    pub r: &'a mut Renderer,
    pub clip: Rectangle,
    pub corner: Point,
    pub face: Face,
    pub colors: Colors,
    pub shapes: &'a mut Shapes,
    /// The address under the mouse.
    pub link: Option<&'a Link>,
    pub caret: Caret,
}

fn row_of<'a>(
    term: &'a Screen,
    line: Line,
    chosen: Option<&SelectionRange>,
    canvas: &Canvas,
) -> Vec<Drawn<'a>> {
    let colors = &canvas.colors;
    let one = |column: usize| {
        let at = Cell::new(line, Column(column));
        let cell = &term.grid()[at];
        let (mut fg, mut bg) = colors.cell(cell, term.colors());
        if chosen.is_some_and(|range| range.contains(at)) {
            (fg, bg) = (readable(fg, colors.chosen, 4.5), colors.chosen)
        }
        let flags = cell.flags;
        let hidden = flags.contains(Flags::HIDDEN) || cell.c.is_control();
        let cells = match flags {
            f if f.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) => 0,
            f if f.contains(Flags::WIDE_CHAR) => 2,
            _ => 1,
        };
        let under = || {
            cell.underline_color()
                .map_or(fg, |own| colors.found(own, term.colors()))
        };
        let pointed = canvas.link.is_some_and(|link| link.cells.contains(&at));
        let rule = [
            (Flags::UNDERLINE, Rule::Single),
            (Flags::DOUBLE_UNDERLINE, Rule::Double),
            (Flags::UNDERCURL, Rule::Wave),
            (Flags::DOTTED_UNDERLINE, Rule::Dotted),
            (Flags::DASHED_UNDERLINE, Rule::Dashed),
        ];
        let rule = rule.into_iter().find(|(flag, _)| flags.contains(*flag));
        let below = match rule {
            _ if pointed => Some((Rule::Single, colors.link)),
            Some((_, rule)) => Some((rule, under())),
            None if cell.hyperlink().is_some() => Some((Rule::Dotted, colors.link)),
            None => None,
        };
        let through = flags
            .contains(Flags::STRIKEOUT)
            .then_some((Rule::Through, fg));
        Drawn {
            sign: if hidden { ' ' } else { cell.c },
            marks: match cell.zerowidth() {
                Some(marks) if !hidden => &marks[..marks.len().min(MARKS)],
                _ => &[],
            },
            look: Look {
                bold: flags.contains(Flags::BOLD),
                slanted: flags.contains(Flags::ITALIC),
            },
            cells,
            fg: if pointed { colors.link } else { fg },
            bg,
            rules: [below, through],
        }
    };
    (0..term.columns()).map(one).collect()
}

impl Canvas<'_> {
    pub fn draw(&mut self, term: &Screen) {
        let content = term.renderable_content();
        let (offset, caret) = (content.display_offset as i32, content.cursor);
        for row in 0..term.screen_lines() as i32 {
            if self.top(row) > self.clip.y + self.clip.height {
                break;
            }
            let line = Line(row - offset);
            let mut cells = row_of(term, line, content.selection.as_ref(), self);
            self.grounds(row, &cells);
            if caret.point.line == line {
                let own = term.colors()[NamedColor::Cursor as usize];
                let own = own.map(|c| Color::from_rgb8(c.r, c.g, c.b));
                self.caret(row, &mut cells, caret.point.column.0, caret.shape, own)
            }
            self.signs(row, &cells);
            self.rules(row, &cells)
        }
    }
    /// So thick or thin in whole pixels, for a thinner line would be missing in places.
    fn whole(thick: f32) -> f32 {
        let pixels = crate::graphics::scale().max(0.1);
        (thick * pixels).round().max(1.) / pixels
    }
    fn top(&self, row: i32) -> f32 {
        self.corner.y + row as f32 * self.face.cell.height
    }
    fn at(&self, row: i32, column: usize) -> Point {
        let x = self.corner.x + column as f32 * self.face.cell.width;
        Point::new(x, self.top(row))
    }
    fn fill(&mut self, bounds: Rectangle, color: Color) {
        self.quad(
            Quad {
                bounds,
                ..Quad::default()
            },
            color,
        )
    }
    fn quad(&mut self, quad: Quad, color: Color) {
        // Not cut at the edge: there is an empty strip around the screen.
        if quad.bounds.intersects(&self.clip) {
            self.r.fill_quad(quad, color)
        }
    }
    /// Neighbours of one colour are one piece.
    fn grounds(&mut self, row: i32, cells: &[Drawn]) {
        let mut from = 0;
        for piece in cells.chunk_by(|a, b| a.bg == b.bg) {
            if piece[0].bg != self.colors.bg {
                let size = Size::new(
                    piece.len() as f32 * self.face.cell.width,
                    self.face.cell.height,
                );
                self.fill(Rectangle::new(self.at(row, from), size), piece[0].bg)
            }
            from += piece.len()
        }
    }
    fn caret(
        &mut self,
        row: i32,
        cells: &mut [Drawn],
        column: usize,
        shape: CursorShape,
        own: Option<Color>,
    ) {
        let Some(cell) = cells.get_mut(column) else {
            return;
        };
        if self.caret == Caret::None || shape == CursorShape::Hidden {
            return;
        }
        let color = readable(own.unwrap_or(self.colors.fg), cell.bg, SEEN);
        let at = self.at(row, column);
        let Size { width, height } = self.face.cell;
        let width = width * cell.cells.max(1) as f32;
        let whole = Rectangle::new(at, Size::new(width, height));
        let thick = Self::whole(self.face.size / 7.);
        if self.caret == Caret::Hollow || shape == CursorShape::HollowBlock {
            let border = Border {
                color,
                width: Self::whole(1.),
                radius: Radius::default(),
            };
            let quad = Quad {
                bounds: whole,
                border,
                ..Quad::default()
            };
            return self.quad(quad, Color::TRANSPARENT);
        }
        match shape {
            CursorShape::Beam => self.fill(
                Rectangle {
                    width: thick,
                    ..whole
                },
                color,
            ),
            CursorShape::Underline => self.fill(
                Rectangle {
                    y: whole.y + height - thick,
                    height: thick,
                    ..whole
                },
                color,
            ),
            _ => {
                cell.fg = readable(cell.bg, color, 4.5);
                self.fill(whole, color)
            }
        }
    }
    /// Letters of one style and colour are drawn as one text.
    fn signs(&mut self, row: i32, cells: &[Drawn]) {
        let mut run = String::new();
        // Where it begins, and its look.
        let mut open: Option<(usize, Look, Color)> = None;
        for (column, cell) in cells.iter().enumerate() {
            let blank = cell.sign == ' ' && cell.marks.is_empty() && cell.cells == 1;
            let plain = simple(cell.sign) && cell.marks.is_empty() && cell.cells == 1;
            let same = open.is_some_and(|(_, look, fg)| (look, fg) == (cell.look, cell.fg));
            if open.is_some() && (blank || plain && same) {
                run.push(cell.sign);
                continue;
            }
            self.run(row, open.take(), &run);
            run.clear();
            if blank || cell.cells == 0 {
                continue;
            }
            if plain {
                open = Some((column, cell.look, cell.fg));
                run.push(cell.sign)
            } else if cell.marks.is_empty()
                && let Some(pieces) =
                    boxes::pieces(cell.sign, self.face.cell, Self::whole(self.face.size / 13.))
            {
                self.pieces(self.at(row, column), pieces, cell.fg)
            } else {
                let sign: String = [cell.sign].iter().chain(cell.marks).collect();
                self.sign(self.at(row, column), &sign, cell)
            }
        }
        self.run(row, open, &run)
    }
    fn run(&mut self, row: i32, open: Option<(usize, Look, Color)>, run: &str) {
        let Some((column, look, fg)) = open else {
            return;
        };
        let run = run.trim_end_matches(' ');
        let at = self.at(row, column);
        if let Shape::One(shape, _) = self.shapes.run(self.face, look, run) {
            return self.r.fill_paragraph(shape, at, fg, self.clip);
        }
        for (n, sign) in run.chars().enumerate().filter(|(_, sign)| *sign != ' ') {
            let mut place = [0; 4];
            let sign = sign.encode_utf8(&mut place);
            let at = self.at(row, column + n);
            if let Shape::One(shape, left) = self.shapes.sign(self.face, look, sign, 1) {
                self.r.fill_paragraph(shape, at + *left, fg, self.clip)
            }
        }
    }
    fn sign(&mut self, at: Point, sign: &str, cell: &Drawn) {
        let shape = self.shapes.sign(self.face, cell.look, sign, cell.cells);
        if let Shape::One(shape, left) = shape {
            self.r.fill_paragraph(shape, at + *left, cell.fg, self.clip)
        }
    }
    fn pieces(&mut self, at: Point, pieces: Vec<boxes::Piece>, color: Color) {
        for piece in pieces {
            let bounds = piece.at + iced::Vector::new(at.x, at.y);
            let mut quad = Quad {
                bounds,
                ..Quad::default()
            };
            if piece.round {
                quad.border.radius = (bounds.width / 2.).into();
                quad.snap = false
            }
            let color = color.scale_alpha(piece.ink);
            self.quad(quad, color)
        }
    }
    fn rules(&mut self, row: i32, cells: &[Drawn]) {
        for which in 0..2 {
            let mut from = 0;
            for piece in cells.chunk_by(|a, b| a.rules[which] == b.rules[which]) {
                if let Some((rule, color)) = piece[0].rules[which] {
                    self.rule(self.at(row, from), piece.len(), rule, color)
                }
                from += piece.len()
            }
        }
    }
    fn rule(&mut self, at: Point, cells: usize, rule: Rule, color: Color) {
        let Size { width, height } = self.face.cell;
        let long = width * cells as f32;
        let one = Self::whole(self.face.size / 13.);
        let low = at.y + height - 2.5 * one;
        let mut line = |x: f32, y: f32, long: f32| {
            let bounds = Rectangle::new(Point::new(at.x + x, y), Size::new(long, one));
            self.fill(bounds, color)
        };
        match rule {
            Rule::Single => line(0., low, long),
            Rule::Through => line(0., at.y + height * 0.54, long),
            Rule::Double => {
                line(0., low - one, long);
                line(0., low + one, long)
            }
            Rule::Wave | Rule::Dotted | Rule::Dashed => {
                // Each cell looks the same, so nothing moves when the text beside changes.
                let (parts, share) = match rule {
                    Rule::Dashed => (1, 0.6),
                    Rule::Dotted => (2, 0.5),
                    _ => (4, 1.),
                };
                let step = width / parts as f32;
                for n in 0..cells * parts {
                    let up = if rule == Rule::Wave && n % 2 == 1 {
                        one
                    } else {
                        0.
                    };
                    line(n as f32 * step, low - up, step * share)
                }
            }
        }
    }
}
