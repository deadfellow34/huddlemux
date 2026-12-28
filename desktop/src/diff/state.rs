//! What the lines of a file keep from one view to the next: how they fall into
//! rows, which of them were shaped, and what is selected.
use super::{
    LINE,
    between::Rest,
    letters::column,
    page::{Bar, Page},
    rows::Rows,
    select::{Select, Unit, next},
    shape::Shape,
    tints,
};
use crate::{app::Msg, theme::Ink};
use iced::{
    Color, Event, Point, Rectangle, Size,
    advanced::{Clipboard, Shell, clipboard::Kind, mouse::click},
    keyboard::{self, Key, Modifiers, key::Named},
    mouse, window,
};
use std::{cell::RefCell, collections::HashMap, ops::Range, sync::Arc, time::Instant};

/// Room before the line numbers, behind each of them, and after the longest
/// line.
const LEFT: f32 = 8.;
const GAP: f32 = 12.;
const RIGHT: f32 = 16.;
/// Room for the sign of a line.
const SIGN: f32 = 18.;
/// Heights of the bars of a conflict, one with buttons and one without.
const VERSION: f32 = 36.;
const END: f32 = 9.;
/// Columns that every line number gets, so most files look alike.
const DIGITS: u32 = 4;

/// Where the columns of a page stand.
#[derive(Clone, Copy, Default)]
pub struct Columns {
    /// Right edges of both line numbers. They are the same if no line has the
    /// other one.
    pub numbers: Option<[f32; 2]>,
    pub sign: f32,
    pub code: f32,
}
impl Columns {
    /// What is left for the code.
    pub fn room(&self, whole: f32) -> f32 {
        whole - self.code - RIGHT
    }
    pub fn new(page: &Page) -> Self {
        let number = page.digits().max(DIGITS) as f32 * column();
        let step = number + GAP;
        let count = if page.both() { 2. } else { 1. };
        let sign = LEFT + if page.numbered() { count * step } else { 0. };
        Self {
            numbers: page
                .numbered()
                .then(|| [1., count].map(|n| LEFT + n * step - GAP)),
            sign,
            code: sign + SIGN,
        }
    }
}
/// How the caller wants the lines.
#[derive(Clone, Copy, PartialEq)]
pub struct Wish {
    /// At most this many lines.
    pub lines: usize,
    pub room: f32,
    pub wrap: bool,
    /// Height of the bar over every block. The first one can be without.
    pub bar: f32,
    pub bare: bool,
}
impl Wish {
    fn high(&self, block: usize, bar: Bar) -> f32 {
        match bar {
            _ if block == 0 && self.bare => 0.,
            Bar::Plain => self.bar,
            Bar::Version => VERSION,
            Bar::End => END,
        }
    }
}
/// Rows with nothing between them: the first one, and its top.
#[derive(Clone, Copy)]
struct Piece {
    first: usize,
    top: f32,
}
/// Something under a line: the line, and its height.
pub type Gap = (usize, f32);
/// Rows that were shaped, for as long as they are in view. The renderer only
/// borrows them, and the one without a graphics card takes two rows of the
/// same width for the same row while both of them live. So they have to go
/// when another text or colour comes to their place.
#[derive(Default)]
struct Shaped {
    rows: HashMap<usize, Shape>,
    colors: [Color; 8],
    at: Point,
}
pub struct State {
    pub page: Arc<Page>,
    pub rows: Rows,
    pub columns: Columns,
    /// Top of the first row of every block that is shown, and the height of
    /// the bar over it.
    pub tops: Vec<f32>,
    pub highs: Vec<f32>,
    pub size: Size,
    wish: Option<Wish>,
    gaps: Vec<Gap>,
    pieces: Vec<Piece>,
    shaped: RefCell<Shaped>,
    /// Also a place without any letters, from which a selection can begin.
    select: Option<Select>,
    drag: Option<Unit>,
    click: Option<click::Click>,
    keys: Modifiers,
    /// Whole lines can be chosen beside the code, for whoever wants to hear of
    /// them.
    pub takes: bool,
    /// The button went down beside the code and is still held.
    choosing: bool,
    /// The selection was made there, or used there already.
    used: bool,
    chosen: Option<Range<usize>>,
    /// The row under the pointer.
    over: Option<usize>,
    rest: Rest,
}

impl State {
    pub fn new(page: Arc<Page>) -> Self {
        Self {
            page,
            rows: Rows::default(),
            columns: Columns::default(),
            tops: Vec::new(),
            highs: Vec::new(),
            size: Size::ZERO,
            wish: None,
            gaps: Vec::new(),
            pieces: Vec::new(),
            shaped: RefCell::default(),
            select: None,
            drag: None,
            click: None,
            keys: Modifiers::default(),
            takes: false,
            choosing: false,
            used: false,
            chosen: None,
            over: None,
            rest: Rest::default(),
        }
    }
    /// Shows this page from now on. One that says the same as the last one is
    /// let go: that one has its colours already.
    pub fn turn_to(&mut self, page: &Arc<Page>) {
        if Arc::ptr_eq(&self.page, page) || self.page == *page {
            return;
        }
        // A patch that is still being written only grows at its end.
        let end = self.range().end;
        if page.text.get(..end) != self.page.text.get(..end) {
            self.let_go()
        }
        self.page = page.clone();
        self.wish = None
    }
    /// Nothing is selected any more, and no button is held.
    fn let_go(&mut self) {
        (self.select, self.drag, self.choosing) = (None, None, false)
    }
    /// `gaps` is the room under lines that are shown. Several under one line
    /// follow each other.
    pub fn lay_out(&mut self, wish: Wish, gaps: Vec<Gap>) {
        if self.wish == Some(wish) && self.gaps == gaps {
            return;
        }
        self.gaps = gaps;
        self.columns = Columns::new(&self.page);
        let wide = wish.wrap.then(|| self.columns.room(wish.room));
        self.rows = Rows::new(&self.page, wish.lines, wide);
        if self.rows.count() == 0 {
            // No row is left that the pointer or a key could lead to.
            self.let_go()
        }
        self.shaped.get_mut().rows.clear();
        self.tops.clear();
        self.highs.clear();
        self.pieces.clear();
        let mut y = 0.;
        let blocks = self.page.blocks.iter();
        let shown = blocks.take_while(|b| b.lines.start < wish.lines).count();
        for block in 0..shown {
            let high = wish.high(block, self.page.blocks[block].bar);
            self.highs.push(high);
            y += high;
            self.tops.push(y);
            y = self.stack(block, y)
        }
        let wide = if wish.wrap {
            wish.room
        } else {
            wish.room.max(self.columns.code + self.rows.widest + RIGHT)
        };
        self.size = Size::new(wide, y);
        self.wish = Some(wish)
    }

    /// Places the rows of a block from this height on, and gives where it ends.
    fn stack(&mut self, block: usize, mut y: f32) -> f32 {
        let (rows, lines) = (self.rows.block(block), &self.page.blocks[block].lines);
        let own = self.gaps.iter().filter(|(line, _)| lines.contains(line));
        let mut stops: Vec<_> = own.map(|(line, _)| *line).collect();
        stops.sort_unstable();
        stops.dedup();
        let mut first = rows.start;
        self.pieces.push(Piece { first, top: y });
        for line in stops {
            let next = self.rows.of_line(line + 1).clamp(first, rows.end);
            y += (next - first) as f32 * LINE;
            y += self.gaps_of(line, self.gaps.len());
            first = next;
            if first < rows.end {
                self.pieces.push(Piece { first, top: y })
            }
        }
        y + (rows.end - first) as f32 * LINE
    }
    /// What the first `count` gaps take under a line.
    fn gaps_of(&self, line: usize, count: usize) -> f32 {
        let own = self.gaps[..count].iter().filter(|(l, _)| *l == line);
        own.map(|(_, high)| high).sum()
    }
    /// The top of a gap.
    pub fn gap(&self, i: usize) -> f32 {
        let line = self.gaps[i].0;
        let last = self.rows.of_line(line + 1).saturating_sub(1);
        self.top(last) + LINE + self.gaps_of(line, i)
    }
    pub fn top(&self, row: usize) -> f32 {
        let after = self.pieces.partition_point(|piece| piece.first <= row);
        let piece = self.pieces[after.saturating_sub(1)];
        piece.top + (row - piece.first) as f32 * LINE
    }
    /// The row at this height, or the last one above it.
    fn row_at(&self, y: f32) -> usize {
        let after = self.pieces.partition_point(|piece| piece.top <= y);
        let at = after.saturating_sub(1);
        let next = self.pieces.get(at + 1).map(|piece| piece.first);
        let (piece, end) = (self.pieces[at], next.unwrap_or(self.rows.count()));
        let into = ((y - piece.top) / LINE).max(0.) as usize;
        (piece.first + into).min(end.saturating_sub(1))
    }
    /// The rows between two heights.
    pub fn seen(&self, from: f32, to: f32) -> Range<usize> {
        if self.rows.count() == 0 {
            return 0..0;
        }
        let (mut first, mut last) = (self.row_at(from), self.row_at(to));
        if self.top(first) + LINE <= from {
            first += 1
        }
        if self.top(last) >= to {
            last = last.saturating_sub(1)
        }
        first..(last + 1).max(first)
    }
    /// Hands out the shaped rows, once each.
    pub fn each(&self, rows: Range<usize>, at: Point, c: Ink, mut draw: impl FnMut(usize, &Shape)) {
        let mut shaped = self.shaped.borrow_mut();
        let colors = tints::codes(c);
        if shaped.colors != colors || shaped.at != at {
            shaped.rows.clear();
            (shaped.colors, shaped.at) = (colors, at)
        }
        shaped.rows.retain(|row, _| rows.contains(row));
        for row in rows {
            let shape = shaped.rows.entry(row);
            draw(row, shape.or_insert_with(|| self.painted(row, &colors)))
        }
    }
    fn painted(&self, row: usize, colors: &[Color; 8]) -> Shape {
        let text = self.rows.text(&self.page, row);
        let roles = self.page.roles(self.rows.block_at(row), &text);
        let parts = roles.iter().map(|(at, role)| {
            let (from, to) = (at.start.max(text.start), at.end.min(text.end));
            (from - text.start..to - text.start, colors[*role as usize])
        });
        self.shape(row, &parts.collect::<Vec<_>>())
    }
    fn shape(&self, row: usize, parts: &[(Range<usize>, Color)]) -> Shape {
        let text = &self.page.text[self.rows.text(&self.page, row)];
        // A very narrow window has less room than the rows ask for.
        let room = self.columns.room(self.size.width).max(self.rows.widest);
        let start = self.rows.indent(&self.page, row);
        Shape::new(text, parts, room - start + RIGHT / 2.)
    }

    #[cfg(any(test, feature = "visual-test"))]
    pub fn choose(&mut self, from: &str, to: &str) {
        let text = &self.page.text;
        if let (Some(from), Some(to)) = (text.find(from), text.rfind(to)) {
            let mut select = Select::new(&self.page, from, Unit::Letter);
            select.reach(&self.page, to, Unit::Letter);
            self.select = Some(select)
        }
    }
    #[cfg(test)]
    pub fn shaped(&self) -> usize {
        self.shaped.borrow().rows.len()
    }
    /// The part of the text that is selected.
    pub fn range(&self) -> Range<usize> {
        self.select.as_ref().map_or(0..0, Select::range)
    }
    /// Which part of a row is selected, and whether its line break is as well.
    pub fn selected(&self, row: usize) -> Option<(Range<usize>, bool)> {
        let all = self.range();
        let text = self.rows.text(&self.page, row);
        let ends = text.end == self.page.line(self.rows.line(row)).end;
        // An empty line would look as if it was left out.
        let broken = ends && all.start <= text.end && all.end > text.end;
        let (from, to) = (all.start.max(text.start), all.end.min(text.end));
        (from < to || broken).then(|| (from - text.start..to - text.start, broken))
    }
    /// The place in the text of the page that is closest to a point.
    fn place(&self, at: Point) -> usize {
        let row = self.row_at(at.y);
        let text = self.rows.text(&self.page, row);
        match at.y - self.top(row) {
            y if y < 0. => text.start,
            y if y >= LINE => text.end,
            _ => self.place_in(row, at.x - self.columns.code),
        }
    }
    fn place_in(&self, row: usize, x: f32) -> usize {
        let text = self.rows.text(&self.page, row);
        let x = x - self.rows.indent(&self.page, row);
        if x <= 0. {
            return text.start;
        }
        // Hardly ever more than one row a time, and never in a frame.
        text.start + self.shape(row, &[]).place(x)
    }
    /// The place above or below another one.
    fn beside(&self, at: usize, below: bool) -> usize {
        let row = self.rows.of_place(at);
        let text = self.rows.text(&self.page, row);
        let to = if below {
            Some(row + 1).filter(|&row| row < self.rows.count())
        } else {
            row.checked_sub(1)
        };
        let Some(to) = to else {
            return if below { text.end } else { text.start };
        };
        let x = self.shape(row, &[]).reach(0..at - text.start).1;
        self.place_in(to, x + self.rows.indent(&self.page, row))
    }
    /// Where the lines that are shown end.
    fn end(&self) -> usize {
        let last = self.rows.count().checked_sub(1);
        last.map_or(0, |row| self.rows.text(&self.page, row).end)
    }

    /// How many lines are shown.
    pub fn lines(&self) -> usize {
        let last = self.rows.count().checked_sub(1);
        last.map_or(0, |row| self.rows.line(row) + 1)
    }
    /// Lines of one kind that follow each other with nothing between them.
    pub fn runs(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let (shown, mut from) = (self.lines(), 0);
        std::iter::from_fn(move || {
            let kind = self.page.lines.get(from).filter(|_| from < shown)?.kind;
            let end = self.page.blocks[self.page.block_at(from)].lines.end;
            let stops = self.gaps.iter().map(|(line, _)| line + 1);
            let end = stops.filter(|&stop| stop > from).fold(end, usize::min);
            let same = |&i: &usize| self.page.lines[i].kind == kind;
            let count = (from..end.min(shown)).take_while(same).count();
            let run = from..from + count.max(1);
            from = run.end;
            Some(run)
        })
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// Whether a point is on a row and not on a bar or a number.
    pub fn on_code(&self, at: Point) -> bool {
        at.x >= self.columns.code - 4. && self.on_row(at)
    }
    /// Whether a press here chooses whole lines.
    pub fn beside_code(&self, at: Point) -> bool {
        !self.on_code(at) && self.row_over(at).is_some()
    }
    /// The row under the pointer, where lines can be chosen.
    pub fn row_over(&self, at: Point) -> Option<usize> {
        let row = (self.takes && self.on_row(at)).then(|| self.row_at(at.y))?;
        // Beside a line without a partner there is nothing to choose.
        (!self.page.lines[self.rows.line(row)].gap).then_some(row)
    }
    /// Notes the row under the pointer. True when it is another one.
    pub fn hovers(&mut self, at: Option<Point>) -> bool {
        let over = at.and_then(|at| self.row_over(at));
        std::mem::replace(&mut self.over, over) != over
    }
    /// The words over the sign come when the pointer rests on it for a moment.
    pub fn rests(&mut self, at: Option<Point>, event: &Event, shell: &mut Shell<'_, Msg>) {
        let own = at.filter(|&at| self.beside_code(at) && !self.choosing);
        let row = own.map(|at| self.row_at(at.y));
        let shown = self.rest.shown;
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                self.rest.due(*now);
            }
            Event::Mouse(mouse::Event::ButtonPressed(_)) => self.rest.over(),
            Event::Mouse(_) => {
                if let Some(due) = self.rest.moved(row, Instant::now()) {
                    shell.request_redraw_at(due)
                }
            }
            _ => {}
        }
        if self.rest.shown != shown {
            shell.invalidate_layout();
            shell.request_redraw()
        }
    }
    /// The row whose sign says what it is for.
    pub fn hinted(&self) -> Option<usize> {
        self.rest.row().filter(|&row| row < self.rows.count())
    }
    pub fn choosing(&self) -> bool {
        self.choosing
    }
    /// The row that has the sign: the one under the pointer, or the last one of
    /// the lines that are being chosen.
    pub fn signed(&self, at: Option<Point>) -> Option<usize> {
        if !self.choosing {
            return self.row_over(at.filter(|_| !self.dragging())?);
        }
        let last = self.span()?.end - 1;
        self.rows.of_line(last + 1).checked_sub(1)
    }
    /// The lines that are selected, also when they are empty.
    pub fn span(&self) -> Option<Range<usize>> {
        let part = self.select.as_ref()?.range();
        let (first, last) = (self.page.line_at(part.start), self.page.line_at(part.end));
        let line = self.page.line(last);
        // It ends before the first letter of the last one.
        let short = last > first && part.end == line.start && !line.is_empty();
        Some(first..last + usize::from(!short))
    }
    /// Lines that somebody wants to say something about, once.
    pub fn take_chosen(&mut self) -> Option<Range<usize>> {
        self.chosen.take()
    }
    fn on_row(&self, at: Point) -> bool {
        self.rows.count() > 0 && {
            let into = at.y - self.top(self.row_at(at.y));
            (0. ..LINE).contains(&into)
        }
    }
    /// Lets an event change the selection. `free` says that nobody else took
    /// it. True when it was meant for the lines.
    pub fn update(
        &mut self,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        clipboard: &mut dyn Clipboard,
        free: bool,
    ) -> bool {
        let corner = bounds.position();
        let from = |at: Point| Point::new(at.x - corner.x, at.y - corner.y);
        match event {
            // Something beside the lines took it, maybe a button that is about what is chosen.
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if !free && matches!(cursor, mouse::Cursor::Levitating(_)) =>
            {
                false
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_over(bounds).filter(|_| free).map(from);
                self.press(at.filter(|at| self.on_row(*at)))
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                self.drag = None;
                if std::mem::take(&mut self.choosing) {
                    self.chosen = self.span();
                    return true;
                }
                false
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                // The pointer may leave the lines while the button is held.
                if let (Some(unit), Some(at)) = (self.drag, cursor.land().position()) {
                    let place = self.place(from(at));
                    if let Some(select) = &mut self.select {
                        select.reach(&self.page, place, unit)
                    }
                }
                false
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(keys)) => {
                self.keys = *keys;
                false
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                free && !self.range().is_empty() && self.key(key, *modifiers, clipboard)
            }
            _ => false,
        }
    }
    fn press(&mut self, at: Option<Point>) -> bool {
        let Some(at) = at else {
            self.select = None;
            return false;
        };
        if self.beside_code(at) {
            self.choose_lines(at);
            return true;
        }
        let click = click::Click::new(at, mouse::Button::Left, self.click);
        let unit = match click.kind() {
            click::Kind::Single => Unit::Letter,
            click::Kind::Double => Unit::Word,
            click::Kind::Triple => Unit::Line,
        };
        let place = self.place(at);
        match &mut self.select {
            Some(select) if self.keys.shift() && unit == Unit::Letter => {
                select.reach(&self.page, place, unit)
            }
            select => *select = Some(Select::new(&self.page, place, unit)),
        }
        (self.click, self.drag, self.used) = (Some(click), Some(unit), false);
        true
    }
    /// The line of this row, and the others as long as the button is held. Lines
    /// whose code is selected already stay so, once.
    fn choose_lines(&mut self, at: Point) {
        let line = self.rows.line(self.row_at(at.y));
        let used = std::mem::replace(&mut self.used, true);
        let own = self.span().filter(|own| own.len() > 1 && !used);
        (self.click, self.choosing) = (None, true);
        if own.is_some_and(|own| own.contains(&line)) {
            return;
        }
        let place = self.page.lines[line].from;
        self.drag = Some(Unit::Line);
        match &mut self.select {
            Some(select) if self.keys.shift() => select.reach(&self.page, place, Unit::Line),
            select => *select = Some(Select::new(&self.page, place, Unit::Line)),
        }
    }
    /// The keys that every selected text of the app knows.
    fn key(&mut self, key: &Key, keys: Modifiers, clipboard: &mut dyn Clipboard) -> bool {
        match key.as_ref() {
            Key::Character("c") if keys.command() => {
                let text = self.page.taken(self.range());
                clipboard.write(Kind::Standard, text)
            }
            Key::Character("a") if keys.command() => {
                self.select = Some(Select::new(&self.page, 0, Unit::Letter));
                self.turn_end(self.end())
            }
            Key::Character("n" | "N") if self.takes && keys.is_empty() => self.chosen = self.span(),
            Key::Named(Named::Escape) => {
                // That is all it does then.
                crate::layer::take_escape();
                self.let_go()
            }
            Key::Named(named) if keys.shift() => return self.step(named, keys),
            _ => return false,
        }
        true
    }
    fn step(&mut self, key: Named, keys: Modifiers) -> bool {
        let Some(select) = &mut self.select else {
            return false;
        };
        let ahead = match key {
            Named::ArrowLeft | Named::ArrowUp | Named::Home => false,
            Named::ArrowRight | Named::ArrowDown | Named::End => true,
            _ => return false,
        };
        let from = select.loose();
        let line = matches!(key, Named::Home | Named::End);
        let across = matches!(key, Named::ArrowLeft | Named::ArrowRight);
        let to = |unit| next(&self.page, from, ahead, unit);
        let to = if keys.macos_command() && !across || line && keys.jump() {
            if ahead { self.end() } else { 0 }
        } else if line || keys.macos_command() || keys.jump() && !across {
            to(Unit::Line)
        } else if !across {
            self.beside(from, ahead)
        } else if keys.jump() {
            to(Unit::Word)
        } else {
            to(Unit::Letter)
        };
        self.turn_end(to);
        true
    }
    fn turn_end(&mut self, to: usize) {
        let to = to.min(self.end());
        if let Some(select) = &mut self.select {
            select.turn_to(to)
        }
    }
}
