//! What the hands of the user do in the terminal: they mark, scroll, type and paste, and the
//! program hears of the mouse if it wants to.
use super::{
    Act,
    glyphs::Face,
    keys::{self, Means, Own, Press},
    live::Live,
    mouse::{self as told, Button, Kind, Link},
};
use crate::{app::Msg, toast::Toast};
use alacritty_terminal::{
    grid::{Dimensions, Scroll},
    index::{Column, Point as Cell, Side},
    selection::{Selection, SelectionType},
    term::{TermMode, viewport_to_point},
};
use iced::{
    Point, Rectangle,
    advanced::{Clipboard, Shell, clipboard::Kind as Board, mouse},
    keyboard::{self, Modifiers},
    touch,
};
use std::{
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Rows for one step of the wheel.
const STEP: f32 = 3.;
/// Marking past the edge moves the text so often.
pub(super) const CRAWL: Duration = Duration::from_millis(40);
/// Nobody pastes more than this on purpose.
const PASTED: usize = 1024 * 1024;

/// Key presses that the terminal has taken and the shortcuts of the window have still to pass
/// over, and when the last one was.
static TAKEN: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));
fn take() {
    let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
    *taken = (taken.0 + 1, Some(Instant::now()))
}
/// Whether a key that something in the window has taken was for the terminal. Asked once for
/// each key.
pub(crate) fn took() -> bool {
    let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
    // One that was never asked for must not count for another key much later.
    let new = taken
        .1
        .is_some_and(|at| at.elapsed() < Duration::from_secs(1));
    let own = new && taken.0 > 0;
    taken.0 = if own { taken.0 - 1 } else { 0 };
    own
}

/// Where the screen stands in the window.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub bounds: Rectangle,
    pub corner: Point,
    pub face: Face,
    pub columns: usize,
    pub rows: usize,
}
impl Place {
    /// The cell at this point, or the nearest one, and the half of it.
    fn cell(&self, at: Point) -> (usize, usize, Side) {
        let x = ((at.x - self.corner.x) / self.face.cell.width).max(0.);
        let y = ((at.y - self.corner.y) / self.face.cell.height).max(0.);
        let column = (x as usize).min(self.columns.saturating_sub(1));
        let side = match x - column as f32 {
            part if part < 0.5 => Side::Left,
            _ => Side::Right,
        };
        (column, (y as usize).min(self.rows.saturating_sub(1)), side)
    }
}
#[derive(Default)]
pub(super) struct Hands {
    pub held: Modifiers,
    /// The text up to the pointer is being marked.
    marks: bool,
    last: Option<mouse::Click>,
    /// The program has heard of this button and hears when it is let go.
    pressed: Option<Button>,
    /// The cell that it heard of last.
    cell: Option<(usize, usize)>,
    /// Parts of a row that the wheel has gone.
    rest: f32,
    finger: Option<(touch::Finger, f32)>,
    crawled: Option<Instant>,
    pub link: Option<Link>,
}
/// All that a hand can reach.
pub(super) struct Desk<'a, 'b> {
    pub live: &'a Live,
    pub place: Place,
    pub clipboard: &'a mut dyn Clipboard,
    pub shell: &'a mut Shell<'b, Msg>,
}
impl Desk<'_, '_> {
    fn mode(&self) -> TermMode {
        self.live.mode()
    }
    /// Puts the marked text into the clipboard and takes the mark away, which shows that it
    /// is done.
    fn copy(&mut self) -> bool {
        let text = marked(self.live);
        if let Some(text) = &text {
            self.clipboard.write(Board::Standard, text.clone());
            self.live.term().selection = None;
            self.shell.request_redraw()
        }
        text.is_some()
    }
    fn paste(&mut self, from: Board) {
        let Some(text) = self.clipboard.read(from).filter(|text| !text.is_empty()) else {
            return;
        };
        if text.len() > PASTED {
            let words = "Kopyalanan metin terminale yapıştırmak için çok uzun.";
            return self.shell.publish(Msg::Say(Toast::error(words)));
        }
        let pasted = keys::pasted(&text, self.mode());
        match pasted.asks {
            true => self.shell.publish(Act::Pasted(self.live.id, text).into()),
            false => self.live.keys(pasted.bytes),
        }
    }
    fn scroll(&mut self, how: Scroll) {
        self.live.term().scroll_display(how);
        self.shell.request_redraw()
    }
}
/// The marked text, if there is any.
pub(super) fn marked(live: &Live) -> Option<String> {
    let text = live.term().selection_to_string()?;
    Some(text).filter(|text| !text.is_empty())
}

impl Hands {
    /// The program wants to hear of the mouse. With Shift the mouse marks text all the same.
    fn told(&self, mode: TermMode) -> bool {
        mode.intersects(TermMode::MOUSE_MODE) && !self.held.shift()
    }
    fn tell(&mut self, desk: &Desk, button: Button, kind: Kind, cell: (usize, usize)) {
        if let Some(bytes) = told::report(button, kind, self.held, cell, desk.mode()) {
            desk.live.answer(bytes)
        }
        self.cell = Some(cell)
    }
    pub fn key(&mut self, desk: &mut Desk, event: &keyboard::Event) {
        let keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            location,
            modifiers,
            text,
            ..
        } = event
        else {
            return;
        };
        self.held = *modifiers;
        let press = Press {
            key,
            typed: modified_key,
            code: *physical_key,
            place: *location,
            held: *modifiers,
            text: text.as_deref(),
        };
        let marked = marked(desk.live).is_some();
        match keys::means(&press, desk.mode(), marked) {
            Means::Nothing => return,
            Means::Own(own) => self.own(desk, own),
            // Enter begins a program that has ended once more, everything else is lost.
            Means::Bytes(bytes) if desk.live.over() => {
                if bytes.contains(&b'\r') {
                    desk.shell.publish(Act::Again(desk.live.id).into())
                }
            }
            Means::Bytes(bytes) => desk.live.keys(bytes),
        }
        take();
        desk.shell.capture_event();
        desk.shell.request_redraw()
    }
    fn own(&mut self, desk: &mut Desk, own: Own) {
        let id = desk.live.id;
        let act = match own {
            Own::Copy => {
                desk.copy();
                return;
            }
            Own::Paste => return desk.paste(Board::Standard),
            Own::Scroll(how) => return desk.scroll(how),
            Own::Quote => Act::Quote(id),
            Own::Leave => Act::Leave,
            Own::Step(back) => Act::Step(back),
            Own::New => Act::New,
            Own::Close => Act::Close(id),
        };
        desk.shell.publish(act.into())
    }
    /// A button goes down over the screen.
    pub fn press(&mut self, desk: &mut Desk, button: mouse::Button, at: Point) {
        let (column, row, side) = desk.place.cell(at);
        let link = self.held.command().then(|| self.link.clone()).flatten();
        if let (mouse::Button::Left, Some(link)) = (button, link) {
            return desk.shell.publish(Msg::OpenLink(link.address));
        }
        if self.told(desk.mode()) {
            let own = match button {
                mouse::Button::Left => Button::Left,
                mouse::Button::Middle => Button::Middle,
                mouse::Button::Right => Button::Right,
                _ => return,
            };
            self.pressed = Some(own);
            return self.tell(desk, own, Kind::Press, (column, row));
        }
        match button {
            mouse::Button::Left => self.begin(desk, at, (column, row, side)),
            // As in the terminals of Windows.
            mouse::Button::Right if !desk.copy() => desk.paste(Board::Standard),
            // Only Linux has such a board.
            mouse::Button::Middle => desk.paste(Board::Primary),
            _ => {}
        }
    }
    fn begin(&mut self, desk: &mut Desk, at: Point, (column, row, side): (usize, usize, Side)) {
        let click = mouse::Click::new(at, mouse::Button::Left, self.last);
        self.last = Some(click);
        self.marks = true;
        let mut term = desk.live.term();
        let cell = Cell::new(row, Column(column));
        let cell = viewport_to_point(term.grid().display_offset(), cell);
        let further = self.held.shift() && click.kind() == mouse::click::Kind::Single;
        match term.selection.as_mut().filter(|_| further) {
            Some(selection) => selection.update(cell, side),
            None => {
                let kind = match click.kind() {
                    mouse::click::Kind::Single => SelectionType::Simple,
                    mouse::click::Kind::Double => SelectionType::Semantic,
                    mouse::click::Kind::Triple => SelectionType::Lines,
                };
                term.selection = Some(Selection::new(kind, cell, side))
            }
        }
        drop(term);
        desk.shell.request_redraw()
    }
    pub fn lift(&mut self, desk: &mut Desk, at: Option<Point>) {
        if let Some(button) = self.pressed.take() {
            let cell = at.map(|at| desk.place.cell(at));
            let cell = cell.map(|(column, row, _)| (column, row)).or(self.cell);
            return self.tell(desk, button, Kind::Release, cell.unwrap_or_default());
        }
        if std::mem::take(&mut self.marks) {
            let mut term = desk.live.term();
            // A click marks nothing.
            if term.selection.as_ref().is_some_and(Selection::is_empty) {
                term.selection = None
            }
        }
    }
    /// The pointer has moved. `over`: it is over the screen and nothing covers that.
    pub fn moves(&mut self, desk: &mut Desk, at: Point, over: bool) {
        if self.marks {
            return self.reach(desk, at);
        }
        let (column, row, _) = desk.place.cell(at);
        let new = self.cell != Some((column, row));
        if new && (over || self.pressed.is_some()) && self.told(desk.mode()) {
            let button = self.pressed.unwrap_or(Button::None);
            self.tell(desk, button, Kind::Move, (column, row))
        }
        self.look(desk, over.then_some(at))
    }
    /// Finds the address under the pointer.
    pub fn look(&mut self, desk: &mut Desk, at: Option<Point>) {
        let link = at.and_then(|at| {
            let (column, row, _) = desk.place.cell(at);
            let term = desk.live.term();
            let cell = Cell::new(row, Column(column));
            told::link(&term, viewport_to_point(term.grid().display_offset(), cell))
        });
        if link != self.link {
            self.link = link;
            desk.shell.request_redraw()
        }
    }
    /// Marks up to the pointer.
    fn reach(&mut self, desk: &mut Desk, at: Point) {
        let (column, row, side) = desk.place.cell(at);
        let mut term = desk.live.term();
        let cell = Cell::new(row, Column(column));
        let cell = viewport_to_point(term.grid().display_offset(), cell);
        if let Some(selection) = &mut term.selection {
            selection.update(cell, side)
        }
        drop(term);
        desk.shell.request_redraw()
    }
    /// Moves the text while something is marked past its edge. Called with every frame.
    pub fn crawl(&mut self, desk: &mut Desk, at: Option<Point>, now: Instant) {
        let Some(at) = at.filter(|_| self.marks) else {
            return;
        };
        let place = desk.place.bounds;
        let past = match at.y {
            y if y < place.y => place.y - y,
            y if y > place.y + place.height => place.y + place.height - y,
            _ => return,
        };
        let waits = |last: Instant| now.saturating_duration_since(last) < CRAWL;
        if !self.crawled.is_some_and(waits) {
            self.crawled = Some(now);
            // Further away it goes faster.
            let rows = (past.abs() / desk.place.face.cell.height).ceil().min(8.) as i32;
            desk.scroll(Scroll::Delta(rows * past.signum() as i32));
            self.reach(desk, at)
        }
        desk.shell.request_redraw_at(now + CRAWL)
    }
    pub fn wheel(&mut self, desk: &mut Desk, delta: mouse::ScrollDelta, at: Point) {
        let rows = match delta {
            mouse::ScrollDelta::Lines { y, .. } => y * STEP,
            mouse::ScrollDelta::Pixels { y, .. } => y / desk.place.face.cell.height,
        };
        self.turn(desk, rows, at)
    }
    /// Goes so many rows up.
    fn turn(&mut self, desk: &mut Desk, rows: f32, at: Point) {
        // The other direction begins anew.
        if self.rest * rows < 0. {
            self.rest = 0.
        }
        self.rest += rows;
        let mode = desk.mode();
        // A program counts steps of the wheel, not rows.
        let one = if self.told(mode) { STEP } else { 1. };
        let whole = (self.rest / one).trunc() as i32;
        self.rest -= whole as f32 * one;
        if whole == 0 {
            return;
        }
        let (column, row, _) = desk.place.cell(at);
        let times = whole.unsigned_abs().min(50);
        if self.told(mode) {
            let button = if whole > 0 { Button::Up } else { Button::Down };
            for _ in 0..times {
                self.tell(desk, button, Kind::Press, (column, row))
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let sign = if whole > 0 { 'A' } else { 'B' };
            let head = match mode.contains(TermMode::APP_CURSOR) {
                true => 'O',
                false => '[',
            };
            let one = format!("\x1b{head}{sign}");
            desk.live.answer(one.repeat(times as usize).into_bytes())
        } else {
            desk.scroll(Scroll::Delta(whole));
            self.look(desk, Some(at))
        }
    }
    /// A finger moves the text as it does on a phone.
    pub fn touch(&mut self, desk: &mut Desk, event: &touch::Event, over: bool) {
        match *event {
            touch::Event::FingerPressed { id, position } if over => {
                self.finger = Some((id, position.y))
            }
            touch::Event::FingerMoved { id, position } => {
                if let Some((own, y)) = self.finger.filter(|(own, _)| *own == id) {
                    self.finger = Some((own, position.y));
                    let rows = (position.y - y) / desk.place.face.cell.height;
                    self.turn(desk, rows, position)
                }
            }
            touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. } => {
                self.finger = None
            }
            _ => {}
        }
    }
    pub fn marks(&self) -> bool {
        self.marks
    }
    /// What the pointer looks like over the screen.
    pub fn pointer(&self, live: &Live) -> mouse::Interaction {
        match () {
            () if self.held.command() && self.link.is_some() => mouse::Interaction::Pointer,
            () if self.told(live.mode()) => mouse::Interaction::Idle,
            () => mouse::Interaction::Text,
        }
    }
}
/// How far the screen is scrolled back, from 0 to 1, and how much of the whole is in view.
pub(super) fn reached(live: &Live) -> Option<(f32, f32)> {
    let term = live.term();
    let (rows, past) = (term.screen_lines() as f32, term.history_size() as f32);
    let back = term.grid().display_offset() as f32;
    (past > 0.).then(|| (1. - back / past, rows / (rows + past)))
}
