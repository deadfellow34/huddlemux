//! Draws on a picture of the message box before it is sent: an arrow, a frame, words, or a
//! part that nobody may read. The result takes the place of the picture. The first one
//! stays until the message goes, so that the drawing can be changed again.
mod blur;
mod canvas;
mod letters;
mod raster;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
mod shape;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    app::{App, Msg, blocking, focus},
    extra::{self, Card},
    mosaic::{Area, Mosaic},
};
use blur::Cells;
use iced::Task;
use image::RgbaImage;
use raster::Look;
use shape::{Bounds, Dot, Figure, INKS, Shape, Thick, Tool};
use std::{cell::RefCell, collections::HashMap, hash::RandomState, path::PathBuf, sync::Arc};

const FIELD: &str = "sketch-words";
/// So many steps can be taken back.
const PAST: usize = 200;

/// What was drawn, and which part of the picture stays.
#[derive(Clone, Debug, Default, PartialEq)]
struct Doc {
    shapes: Vec<Arc<Shape>>,
    crop: Option<Area>,
}
impl Doc {
    fn is_empty(&self) -> bool {
        self.shapes.is_empty() && self.crop.is_none()
    }
}
/// Something that is not finished yet.
#[derive(Clone, Debug)]
enum Draft {
    Drag(Dot, Dot),
    Pen(Vec<Dot>),
    Words(Dot, String),
}
/// What stands in the window, with the state it shows.
struct Seen {
    look: Look,
    ground: RgbaImage,
    mosaic: Mosaic,
    doc: Doc,
    draft: Option<Shape>,
}
/// A drawing that is in the message box already.
struct Drawn {
    source: PathBuf,
    doc: Doc,
    /// The steps that led to it.
    past: Vec<Doc>,
    /// The newest file of it, and whether that could not be written.
    read: u64,
    failed: bool,
}
/// The drawings of the pictures in the message boxes, by the key of the picture.
#[derive(Default)]
pub struct Drawings(HashMap<u64, Drawn>);
impl Drawings {
    /// A file with it is on its way.
    pub(crate) fn begins(&mut self, key: u64, read: u64) {
        if let Some(own) = self.0.get_mut(&key) {
            (own.read, own.failed) = (read, false)
        }
    }
    /// The file is there or failed. False: a newer one is on its way or there already.
    pub(crate) fn ends(&mut self, key: u64, read: u64, good: bool) -> bool {
        let Some(own) = self.0.get_mut(&key) else {
            return true;
        };
        let newest = own.read == read;
        if newest {
            own.failed = !good
        }
        newest
    }
}

pub struct Sketch {
    /// The picture of the message box.
    key: u64,
    source: PathBuf,
    /// None while it is read.
    picture: Option<Arc<RgbaImage>>,
    /// The same with fewer points, if it has very many.
    copy: Option<Arc<RgbaImage>>,
    unreadable: bool,
    /// What the message has. None: the last drawing could not be written.
    first: Option<Doc>,
    doc: Doc,
    past: Vec<Doc>,
    next: Vec<Doc>,
    tool: Tool,
    ink: usize,
    thick: Thick,
    draft: Option<Draft>,
    /// Asks whether the drawing may be thrown away.
    leaves: bool,
    chance: RandomState,
    seen: RefCell<Option<Seen>>,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// The picture of the message box with this key.
    Open(u64),
    /// The picture, and a smaller copy of a very large one.
    Read(u64, Option<Arc<RgbaImage>>, Option<Arc<RgbaImage>>),
    Tool(Tool),
    Ink(usize),
    Thick(Thick),
    Down(Dot),
    Move(Dot),
    Up,
    Write(String),
    /// The words are complete.
    Written,
    Undo,
    Redo,
    /// Takes the drawing over, or asks and goes without it.
    Done,
    Leave,
    /// It is not thrown away after all.
    Stay,
    Drop,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Sketch(act).into()
    }
}
impl Act {
    /// A move of the pointer, which changes nothing but the drawing.
    pub fn light(&self) -> bool {
        matches!(self, Self::Move(_))
    }
}

impl Sketch {
    fn new(key: u64, source: PathBuf, doc: Doc) -> Self {
        Self {
            key,
            source,
            picture: None,
            copy: None,
            unreadable: false,
            first: Some(doc.clone()),
            doc,
            past: Vec::new(),
            next: Vec::new(),
            tool: Tool::default(),
            ink: 0,
            thick: Thick::default(),
            draft: None,
            leaves: false,
            chance: RandomState::new(),
            seen: RefCell::default(),
        }
    }
    fn size(&self) -> (u32, u32) {
        self.picture.as_ref().map_or((1, 1), |p| p.dimensions())
    }
    fn crop(&self) -> Area {
        let (w, h) = self.size();
        self.doc.crop.unwrap_or(Area { x: 0, y: 0, w, h })
    }
    fn changed(&self) -> bool {
        self.first.as_ref() != Some(&self.doc)
    }
    /// One step on, which can be taken back.
    fn step(&mut self, change: impl FnOnce(&mut Doc)) {
        let old = self.doc.clone();
        change(&mut self.doc);
        if self.doc != old {
            self.past.push(old);
            let more = self.past.len().saturating_sub(PAST);
            self.past.drain(..more);
            self.next.clear()
        }
    }
    fn undo(&mut self) {
        // What is not finished goes first.
        if self.draft.take().is_some() {
            return;
        }
        if let Some(old) = self.past.pop() {
            self.next.push(std::mem::replace(&mut self.doc, old))
        }
    }
    fn redo(&mut self) {
        if let Some(new) = self.next.pop() {
            self.past.push(std::mem::replace(&mut self.doc, new))
        }
    }
    /// The number for the next badge.
    fn count(&self) -> u32 {
        let numbers = self
            .doc
            .shapes
            .iter()
            .filter_map(|shape| match shape.figure {
                Figure::Number(_, n) => Some(n),
                _ => None,
            });
        numbers.max().unwrap_or(0) + 1
    }
    /// The draft as it will be.
    fn drafted(&self) -> Option<Shape> {
        let (size, ink) = (self.size(), INKS[self.ink].0);
        let line = |figure| Shape {
            figure,
            ink,
            thick: self.thick.line(size),
        };
        Some(match self.draft.as_ref()? {
            Draft::Words(at, words) => Shape::words(*at, words, ink, self.thick.letter(size)),
            Draft::Pen(dots) => line(Figure::Pen(dots.clone())),
            Draft::Drag(a, b) => match self.tool {
                Tool::Arrow => line(Figure::Arrow(*a, *b)),
                Tool::Frame => line(Figure::Frame(*a, *b)),
                Tool::Blur => {
                    let area = Bounds::of(*a, *b).whole(size)?;
                    let picture = self.picture.as_ref()?;
                    line(Figure::Blur(Cells::new(picture, area, &self.chance)))
                }
                _ => return None,
            },
        })
    }
    /// The part that a crop would leave.
    fn cropping(&self) -> Option<Area> {
        match (&self.draft, self.tool) {
            (Some(Draft::Drag(a, b)), Tool::Crop) => Bounds::of(*a, *b).whole(self.size()),
            _ => None,
        }
    }
    fn down(&mut self, at: Dot) -> Task<Msg> {
        self.finish();
        self.leaves = false;
        match self.tool {
            Tool::Pen => self.draft = Some(Draft::Pen(vec![at])),
            Tool::Words => {
                self.draft = Some(Draft::Words(at, String::new()));
                return crate::layer::take(FIELD);
            }
            Tool::Number => {
                let shape = Shape {
                    figure: Figure::Number(at, self.count()),
                    ink: INKS[self.ink].0,
                    thick: self.thick.badge(self.size()),
                };
                self.step(|doc| doc.shapes.push(Arc::new(shape)))
            }
            _ => self.draft = Some(Draft::Drag(at, at)),
        }
        Task::none()
    }
    fn moved(&mut self, at: Dot) {
        match &mut self.draft {
            Some(Draft::Drag(_, to)) => *to = at,
            Some(Draft::Pen(dots)) => {
                let far = |old: &Dot| (old.x - at.x).hypot(old.y - at.y) >= 1.;
                if dots.last().is_none_or(far) {
                    dots.push(at)
                }
            }
            _ => {}
        }
    }
    /// The draft becomes a part of the drawing, unless there is nothing in it.
    fn finish(&mut self) {
        /// A shorter crop is a hand that slipped.
        const LEAST: u32 = 12;
        if let Some(area) = self.cropping() {
            self.draft = None;
            if area.w >= LEAST && area.h >= LEAST {
                self.step(|doc| doc.crop = Some(area))
            }
            return;
        }
        let shape = self.drafted().filter(Shape::counts);
        self.draft = None;
        if let Some(shape) = shape {
            self.step(|doc| doc.shapes.push(Arc::new(shape)))
        }
    }
    /// The drawing for this much room, in pixels of the screen. Only what has changed is
    /// drawn again, and only once for each look at the window.
    fn drawing(&self, room: (f32, f32), most: f32) -> Option<(Mosaic, Look)> {
        let picture = self.picture.as_ref()?;
        let crop = self.crop();
        let fits = (room.0 / crop.w as f32).min(room.1 / crop.h as f32);
        let look = Look {
            crop,
            scale: fits.min(most).max(0.001),
        };
        let mut seen = self.seen.borrow_mut();
        let draft = self.drafted();
        match seen.as_mut().filter(|seen| seen.look == look) {
            Some(seen) => seen.freshen(&self.doc, draft),
            None => {
                let copy = self.copy.as_ref();
                let quick = copy.and_then(|copy| look.quick(picture.dimensions(), copy));
                let ground = quick.unwrap_or_else(|| look.ground(picture));
                *seen = Some(Seen::new(ground, look, self.doc.clone(), draft))
            }
        }
        seen.as_ref().map(|seen| (seen.mosaic.clone(), look))
    }
}
/// A part of what is seen. Without memory for it, it stays empty.
fn piece<'a>(
    ground: &RgbaImage,
    look: Look,
    shapes: impl Iterator<Item = &'a Shape>,
    area: Area,
) -> Vec<u8> {
    let empty = || vec![0; area.w as usize * area.h as usize * 4];
    raster::draw(ground, look, shapes, area).unwrap_or_else(empty)
}
impl Seen {
    fn new(ground: RgbaImage, look: Look, doc: Doc, draft: Option<Shape>) -> Self {
        let shapes = || doc.shapes.iter().map(|shape| &**shape).chain(&draft);
        let mosaic = Mosaic::drawn(look.size(), |area| piece(&ground, look, shapes(), area));
        Self {
            look,
            ground,
            mosaic,
            doc,
            draft,
        }
    }
    fn freshen(&mut self, doc: &Doc, draft: Option<Shape>) {
        let look = self.look;
        let mut stale: Vec<Area> = Vec::new();
        let mut spoil = |shape: &Shape| stale.extend(look.touched(shape.bounds()));
        if self.draft != draft {
            self.draft.iter().chain(&draft).for_each(&mut spoil)
        }
        let (old, new) = (&self.doc.shapes, &doc.shapes);
        let same = old
            .iter()
            .zip(new)
            .take_while(|(a, b)| Arc::ptr_eq(a, b))
            .count();
        old[same..]
            .iter()
            .chain(&new[same..])
            .for_each(|shape| spoil(shape));
        (self.doc, self.draft) = (doc.clone(), draft);
        if stale.is_empty() {
            return;
        }
        let shapes = || {
            self.doc
                .shapes
                .iter()
                .map(|shape| &**shape)
                .chain(&self.draft)
        };
        let ground = &self.ground;
        self.mosaic.redraw(
            |area| stale.iter().any(|own| own.meets(area)),
            |area| piece(ground, look, shapes(), area),
        )
    }
}
impl App {
    fn sketch(&mut self) -> Option<&mut Sketch> {
        match &mut self.extra.card {
            Some(Card::Sketch(sketch)) => Some(sketch),
            _ => None,
        }
    }
    pub(crate) fn sketch_act(&mut self, act: Act) -> Task<Msg> {
        if let Act::Open(key) = act {
            return self.sketch_opens(key);
        }
        let Some(sketch) = self.sketch() else {
            return Task::none();
        };
        match act {
            Act::Open(_) => {}
            Act::Read(key, picture, copy) if key == sketch.key => {
                sketch.unreadable = picture.is_none();
                (sketch.picture, sketch.copy) = (picture, copy)
            }
            Act::Read(..) => {}
            Act::Tool(tool) => {
                sketch.finish();
                sketch.tool = tool
            }
            Act::Ink(ink) => sketch.ink = ink % INKS.len(),
            Act::Thick(thick) => sketch.thick = thick,
            Act::Down(at) => return sketch.down(at),
            Act::Move(at) => sketch.moved(at),
            Act::Up => {
                // Words are finished with Enter and not with the pointer.
                if !matches!(sketch.draft, Some(Draft::Words(..))) {
                    sketch.finish()
                }
            }
            Act::Write(new) => {
                if let Some(Draft::Words(_, words)) = &mut sketch.draft {
                    *words = new.chars().take(letters::MOST).collect()
                }
            }
            Act::Written => sketch.finish(),
            Act::Undo => sketch.undo(),
            Act::Redo => sketch.redo(),
            Act::Stay => sketch.leaves = false,
            Act::Leave => return self.sketch_leaves(),
            Act::Drop => {
                self.extra.card = None;
                return focus();
            }
            Act::Done => return self.sketch_done(),
        }
        Task::none()
    }
    fn sketch_opens(&mut self, key: u64) -> Task<Msg> {
        let kept: Vec<_> = self.tabs.iter().flat_map(|t| &t.pictures).collect();
        let Some(path) = kept
            .iter()
            .find(|shot| shot.key() == key && !shot.plain())
            .map(|shot| shot.file.path.clone())
        else {
            return Task::none();
        };
        let keys: Vec<_> = kept.iter().map(|shot| shot.key()).collect();
        let drawings = &mut self.extra.drawings.0;
        // What has gone with a message needs its first picture no more.
        drawings.retain(|key, _| keys.contains(key));
        let sketch = match drawings.get(&key) {
            Some(drawn) => {
                let mut own = Sketch::new(key, drawn.source.clone(), drawn.doc.clone());
                own.past = drawn.past.clone();
                own.first.take_if(|_| drawn.failed);
                own
            }
            None => Sketch::new(key, path, Doc::default()),
        };
        let source = sketch.source.clone();
        self.tab().viewer = None;
        self.close_popup();
        self.menu = None;
        self.extra.card = Some(Card::Sketch(Box::new(sketch)));
        blocking(
            move || {
                let picture = crate::pictures::whole(&source);
                let copy = picture.as_ref().and_then(raster::copy);
                (picture.map(Arc::new), copy.map(Arc::new))
            },
            move |(picture, copy)| Act::Read(key, picture, copy).into(),
        )
    }
    /// Escape and "Vazgeç": what is not finished goes first, and a drawing only after a
    /// question.
    pub(crate) fn sketch_leaves(&mut self) -> Task<Msg> {
        let Some(sketch) = self.sketch() else {
            return Task::none();
        };
        if sketch.draft.take().is_some() || std::mem::take(&mut sketch.leaves) {
            return Task::none();
        }
        if sketch.changed() {
            sketch.leaves = true;
            return Task::none();
        }
        self.extra.card = None;
        focus()
    }
    pub(crate) fn sketches(&self) -> bool {
        matches!(self.extra.card, Some(Card::Sketch(_)))
    }
    fn sketch_done(&mut self) -> Task<Msg> {
        let Some(Card::Sketch(mut sketch)) = self.extra.card.take() else {
            return Task::none();
        };
        sketch.finish();
        let Some(picture) = sketch.picture.clone().filter(|_| sketch.changed()) else {
            return focus();
        };
        let (key, crop) = (sketch.key, sketch.crop());
        let Sketch {
            source, doc, past, ..
        } = *sketch;
        let shapes = doc.shapes.clone();
        let plain = doc.is_empty();
        let drawn = Drawn {
            source: source.clone(),
            doc,
            past,
            read: 0,
            failed: false,
        };
        self.extra.drawings.0.insert(key, drawn);
        let swapped = self.swap_picture(key, move || {
            if plain {
                return Ok(source);
            }
            let shapes = shapes.iter().map(|shape| &**shape);
            let whole = raster::whole(&picture, crop, shapes);
            crate::pictures::store(whole.ok_or("no picture")?)
        });
        Task::batch([swapped, focus()])
    }
}
