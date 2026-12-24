//! The lines of a file as one widget. Only the rows in view are shaped and
//! drawn, so a patch of any length scrolls the same, and all lines are one
//! text to a selection.
use super::{
    LINE, TEXT,
    between::{self, Between, Hint},
    letters::column,
    page::{Line, Numbers, Page},
    patch::Kind,
    shape::Shape,
    state::{Columns, State, Wish},
    tints,
};
use crate::{app::Msg, theme::Ink, view::El};
use iced::{
    Color, Element, Event, Length, Pixels, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        text::{self, Renderer as _},
        widget::{Id, Operation, Tree, tree},
    },
    alignment::Vertical,
};
use std::{ops::Range, sync::Arc};

/// The name of the line that stands out, for whoever wants to scroll there.
pub const MARK: &str = "diff-mark";
/// How far a selected line break reaches behind its line.
const BREAK: f32 = 5.;
/// Width of the line at the left of a conflict.
pub const EDGE: f32 = 3.;

pub struct Code<'a> {
    pub page: Arc<Page>,
    /// What stands under a line, by its number in the page. The first one keeps
    /// what it is even if others come and go: somebody may write in it.
    pub cards: Vec<(usize, El<'a>)>,
    /// What stands over the blocks. Only the first block can be without.
    pub bars: Vec<El<'a>>,
    /// Who wants to hear about chosen lines, and the words that say so.
    pub take: Option<Take<'a>>,
    pub wish: Wish,
    /// A line of the new file that stands out.
    pub mark: Option<u32>,
    pub c: Ink,
}
pub struct Take<'a> {
    pub ask: between::Ask<'a>,
    hint: El<'a>,
}
impl<'a> Code<'a> {
    /// Puts something between the lines that are shown.
    pub fn with(mut self, between: Between<'a>) -> Self {
        let lines = self.page.lines.len().min(self.wish.lines);
        let cards = between.cards.into_iter();
        let cards = cards.filter(|(own, _)| !own.is_empty() && own.end <= lines);
        self.cards = cards.map(|(own, card)| (own.end - 1, card)).collect();
        let hint = between::hint();
        self.take = between.take.map(|ask| Take { ask, hint });
        self
    }
    /// Everything that is a widget of its own, in the order of the trees.
    fn parts(&self) -> Vec<&El<'a>> {
        let cards = self.cards.iter().map(|(_, card)| card);
        let hint = self.take.iter().map(|take| &take.hint);
        cards.chain(&self.bars).chain(hint).collect()
    }
    /// The same without the words that float.
    fn placed(&mut self) -> impl Iterator<Item = &mut El<'a>> {
        let cards = self.cards.iter_mut().map(|(_, card)| card);
        cards.chain(&mut self.bars)
    }
}
impl<'a> From<Code<'a>> for El<'a> {
    fn from(code: Code<'a>) -> Self {
        Element::new(code)
    }
}

/// Whether a line of the page needs more than this room.
pub fn too_long(page: &Page, room: f32) -> bool {
    let room = Columns::new(page).room(room);
    (0..page.lines.len()).any(|line| page.width(line) > room)
}
/// What a press beside the selected lines would do, for an order that is given
/// somewhere else.
pub struct Offer(pub Option<Msg>);
/// Selects the lines between two words, for a picture.
#[cfg(feature = "visual-test")]
pub fn choose(from: &'static str, to: &'static str) -> iced::Task<Msg> {
    struct Choose(&'static str, &'static str);
    impl Operation<Msg> for Choose {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
            each(self)
        }
        fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
            if let Some(state) = state.downcast_mut::<State>() {
                state.choose(self.0, self.1)
            }
        }
    }
    iced::advanced::widget::operate(Choose(from, to))
}
pub(super) fn fill(r: &mut Renderer, bounds: Rectangle, clip: Rectangle, color: Color) {
    if let Some(bounds) = bounds.intersection(&clip) {
        let quad = renderer::Quad {
            bounds,
            ..Default::default()
        };
        r.fill_quad(quad, color)
    }
}
/// Some letters that end at this place.
fn write(r: &mut Renderer, words: String, end: Point, clip: Rectangle, color: Color) {
    let words = text::Text {
        content: words,
        bounds: Size::new(f32::INFINITY, LINE),
        size: Pixels(TEXT),
        line_height: text::LineHeight::Absolute(Pixels(LINE)),
        font: crate::theme::mono(),
        align_x: text::Alignment::Right,
        align_y: Vertical::Top,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    };
    r.fill_text(words, end, color, clip)
}

/// What one frame needs to know about.
struct Frame<'a> {
    state: &'a State,
    corner: Point,
    clip: Rectangle,
    /// The line that has the sign for new notes.
    signed: Option<usize>,
}
impl Code<'_> {
    fn marked(&self, state: &State, line: usize) -> bool {
        let Line { kind, new, .. } = state.page.lines[line];
        self.mark == Some(new)
            && kind != Kind::Removed
            && state.page.blocks[state.page.block_at(line)].numbered
    }
    /// The tints of the lines. Neighbours of one colour are one piece: between
    /// two pieces a thin line could shine through.
    fn grounds(&self, frame: &Frame, rows: Range<usize>, r: &mut Renderer) {
        let Frame { state, corner, .. } = frame;
        let tint = |row: usize| {
            let line = state.rows.line(row);
            let marked = self.marked(state, line);
            let color = match state.page.lines[line] {
                Line { gap: true, .. } => tints::gap(self.c),
                Line { kind, .. } => tints::line(kind, marked, self.c)?,
            };
            let top = state.top(row);
            Some((color, top, top + LINE))
        };
        let torn = tints::line(Kind::Either, false, self.c);
        let mut open: Option<(Color, f32, f32)> = None;
        for next in rows.map(tint).chain([None]) {
            match (&mut open, next) {
                (Some((color, _, end)), Some((same, top, further)))
                    if *color == same && *end == top =>
                {
                    *end = further
                }
                _ => {
                    if let Some((color, top, end)) = std::mem::replace(&mut open, next) {
                        let at = Point::new(corner.x, corner.y + top);
                        let mut piece = |wide, color| {
                            let bounds = Rectangle::new(at, Size::new(wide, end - top));
                            fill(r, bounds, frame.clip, color)
                        };
                        piece(state.size.width, color);
                        if Some(color) == torn {
                            piece(EDGE, self.c.gold)
                        }
                    }
                }
            }
        }
    }
    fn row(&self, frame: &Frame, row: usize, shape: &Shape, r: &mut Renderer) {
        let Frame { state, clip, .. } = *frame;
        let index = state.rows.line(row);
        let line = state.page.lines[index];
        if line.gap {
            return;
        }
        let y = frame.corner.y + state.top(row);
        let x = frame.corner.x + state.columns.code + state.rows.indent(&state.page, row);
        let mut part = |(from, to): (f32, f32), color| {
            let bounds = Rectangle::new(Point::new(x + from, y), Size::new(to - from, LINE));
            fill(r, bounds, clip, color)
        };
        if !self.marked(state, index) {
            let text = state.rows.text(&state.page, row);
            for word in state.page.changed(state.rows.block_at(row), &text) {
                let (from, to) = (word.start.max(text.start), word.end.min(text.end));
                let reach = shape.reach(from - text.start..to - text.start);
                part(reach, tints::word(line.kind, self.c))
            }
        }
        if let Some((selected, broken)) = state.selected(row) {
            let (from, to) = shape.reach(selected);
            let end = to + if broken { BREAK } else { 0. };
            part((from, end), self.c.chosen())
        }
        if state.rows.begins(row) {
            self.margin(frame, index, y, r)
        }
        r.fill_paragraph(&shape.drawn, Point::new(x, y), self.c.fg, clip)
    }
    /// The numbers and the sign of a line.
    fn margin(&self, frame: &Frame, index: usize, y: f32, r: &mut Renderer) {
        let Frame { state, clip, .. } = *frame;
        let line = state.page.lines[index];
        let signed = frame.signed == Some(index);
        let mut put = |words: String, end: f32, color| {
            let from = end - words.len() as f32 * column();
            if !(signed && between::covers(from)) {
                write(r, words, Point::new(frame.corner.x + end, y), clip, color)
            }
        };
        let known = state.page.blocks[state.page.block_at(index)].numbered;
        let marked = self.marked(state, index);
        if let Some([old, new]) = state.columns.numbers.filter(|_| known) {
            let ink = tints::number(line.kind, marked, self.c);
            let shown = state.page.numbers;
            if shown != Numbers::New && !matches!(line.kind, Kind::Added | Kind::Either) {
                put(line.old.to_string(), old, ink)
            }
            if shown != Numbers::Old && line.kind != Kind::Removed {
                put(line.new.to_string(), new, ink)
            }
        }
        let sign = match line.kind {
            Kind::Added => "+",
            Kind::Removed => "−",
            Kind::Same | Kind::Either => return,
        };
        let end = state.columns.sign + column();
        put(sign.into(), end, tints::sign(line.kind, marked, self.c))
    }
}

impl Widget<Msg, Theme, Renderer> for Code<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.page.clone()))
    }
    fn children(&self) -> Vec<Tree> {
        self.parts().into_iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        state.turn_to(&self.page);
        state.takes = self.take.is_some();
        tree.diff_children(&self.parts())
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        // Something that scrolls sideways has no end, there the wish counts.
        let most = limits.max().width;
        let room = if most.is_finite() {
            most
        } else {
            self.wish.room
        };
        let (cards, bars) = tree.children.split_at_mut(self.cards.len());
        let limits = layout::Limits::new(Size::ZERO, Size::new(room, f32::INFINITY));
        let cards = self.cards.iter_mut().zip(cards);
        let nodes = cards.map(|((_, card), tree)| card.as_widget_mut().layout(tree, r, &limits));
        let nodes: Vec<_> = nodes.collect();
        let lines = self.cards.iter().map(|(line, _)| *line);
        let gaps = lines.zip(nodes.iter().map(|node| node.size().height));
        state.lay_out(Wish { room, ..self.wish }, gaps.collect());
        let nodes = nodes.into_iter().enumerate();
        let mut nodes: Vec<_> = nodes
            .map(|(i, node)| node.move_to(Point::new(0., state.gap(i))))
            .collect();
        let places = state.tops.iter().zip(&state.highs);
        let places = places.skip(usize::from(self.wish.bare));
        let bars = self.bars.iter_mut().zip(bars).zip(places);
        nodes.extend(bars.map(|((bar, tree), (top, high))| {
            let limits = layout::Limits::new(Size::ZERO, Size::new(state.size.width, *high));
            let node = bar.as_widget_mut().layout(tree, r, &limits);
            node.move_to(Point::new(0., top - high))
        }));
        layout::Node::with_children(state.size, nodes)
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        view: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(view) else {
            return;
        };
        let state = tree.state.downcast_ref::<State>();
        let over = cursor.position_in(bounds);
        let row = state.signed(over);
        let frame = Frame {
            state,
            corner: bounds.position(),
            clip,
            signed: row
                .filter(|&row| state.rows.begins(row))
                .map(|row| state.rows.line(row)),
        };
        let top = clip.y - bounds.y;
        let rows = frame.state.seen(top, top + clip.height);
        self.grounds(&frame, rows.clone(), r);
        frame.state.each(rows, frame.corner, self.c, |row, shape| {
            self.row(&frame, row, shape, r)
        });
        if let Some(row) = row {
            let hot = state.choosing() || over.is_some_and(|at| state.beside_code(at));
            between::sign(r, (frame.corner, state.top(row)), clip, hot, self.c)
        }
        let parts = self.parts().into_iter().zip(&tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            if layout.bounds().intersects(view) {
                part.as_widget()
                    .draw(tree, r, theme, style, layout, cursor, view)
            }
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        view: &Rectangle,
    ) {
        let parts = self.placed().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            part.as_widget_mut()
                .update(tree, event, layout, cursor, r, clipboard, shell, view)
        }
        let state = tree.state.downcast_mut::<State>();
        let before = (state.range(), state.choosing());
        let free = !shell.is_event_captured();
        if state.update(event, layout.bounds(), cursor, clipboard, free) {
            shell.capture_event()
        }
        let Some(take) = &self.take else {
            if state.range() != before.0 {
                shell.request_redraw()
            }
            return;
        };
        if let Some(lines) = state.take_chosen() {
            shell.publish((take.ask)(&state.page, lines))
        }
        if matches!(event, Event::Mouse(_) | Event::Window(_)) {
            // What lies over the lines has the pointer for itself.
            let at = cursor.position_over(layout.bounds());
            let at = at.filter(|at| view.contains(*at));
            let corner = layout.position();
            let at = at.map(|at| Point::new(at.x - corner.x, at.y - corner.y));
            if state.hovers(at) {
                shell.request_redraw()
            }
            state.rests(at, event, shell)
        }
        if (state.range(), state.choosing()) != before {
            shell.request_redraw()
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        view: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        let parts = self.parts().into_iter().zip(&tree.children);
        let parts = parts.zip(layout.children()).map(|((part, tree), layout)| {
            part.as_widget()
                .mouse_interaction(tree, layout, cursor, view, r)
        });
        let part = parts.max().unwrap_or_default();
        let state = tree.state.downcast_ref::<State>();
        let over = cursor.position_in(layout.bounds());
        if part != mouse::Interaction::None {
            return part;
        }
        if state.choosing() || !state.dragging() && over.is_some_and(|at| state.beside_code(at)) {
            return mouse::Interaction::Pointer;
        }
        if state.dragging() || over.is_some_and(|at| state.on_code(at)) {
            return mouse::Interaction::Text;
        }
        part
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        let bounds = layout.bounds();
        op.container(None, bounds);
        op.traverse(&mut |op| {
            let parts = self.placed().zip(&mut tree.children);
            let mut parts: Vec<_> = parts.zip(layout.children()).collect();
            // The keys go through them as they stand.
            parts.sort_by(|a, b| a.1.position().y.total_cmp(&b.1.position().y));
            for ((part, tree), layout) in parts {
                part.as_widget_mut().operate(tree, layout, r, op)
            }
        });
        op.custom(None, bounds, tree.state.downcast_mut::<State>());
        let state = tree.state.downcast_ref::<State>();
        let chosen = state.span().filter(|_| !state.range().is_empty());
        if let Some((take, lines)) = self.take.as_ref().zip(chosen) {
            let mut offer = Offer(Some((take.ask)(&state.page, lines)));
            op.custom(None, bounds, &mut offer)
        }
        let rows = |rows: Range<usize>| {
            let (top, code) = (state.top(rows.start), state.columns.code);
            let size = Size::new(bounds.width - code, rows.len() as f32 * LINE);
            Rectangle::new(bounds.position() + Vector::new(code, top), size)
        };
        for run in state.runs() {
            let (first, last) = (run.start, run.end - 1);
            let text = state.page.line(first).start..state.page.line(last).end;
            let place = state.rows.of_line(first)..state.rows.of_line(run.end);
            op.text(None, rows(place), &state.page.text[text])
        }
        if self.mark.is_some() {
            let lines = 0..state.lines();
            if let Some(line) = lines.clone().find(|&line| self.marked(state, line)) {
                let place = state.rows.of_line(line)..state.rows.of_line(line + 1);
                op.container(Some(&Id::new(MARK)), rows(place))
            }
        }
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        view: &Rectangle,
        moved: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let state = tree.state.downcast_ref::<State>();
        let row = state.hinted().filter(|_| self.take.is_some());
        let sign = row.map(|row| (layout.position(), state.top(row)));
        let (parts, hint) = tree
            .children
            .split_at_mut(self.cards.len() + self.bars.len());
        let cards = self.cards.iter_mut().map(|(_, card)| card);
        let own = cards.chain(&mut self.bars).zip(parts);
        let own = own
            .zip(layout.children())
            .filter_map(|((part, tree), layout)| {
                part.as_widget_mut().overlay(tree, layout, r, view, moved)
            });
        let words = sign.zip(self.take.as_mut()).zip(hint.first_mut());
        let words = words.map(|((sign, take), tree)| Hint::over(&mut take.hint, tree, sign, moved));
        let all: Vec<_> = own.chain(words).collect();
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }
}
