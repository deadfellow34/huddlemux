//! Finds a place for everything in a sequence, from the top to the bottom.
use super::{Actor, Chart, Event, Message, NOTE, Place, SAID, WHO};
use crate::drawing::{
    graph::{NAME, tip},
    scene::{Dash, Pen, Scene, Side, Step, Tone, Type, at, open, oval, polygon, rounded},
    words,
};
use iced::{Point, Rectangle, Size, Vector};

/// Room between two names, and around the whole.
const GAP: f32 = 34.;
const MARGIN: f32 = 14.;
/// Half the width of the bar of somebody who works, and how far the next one stands out.
const BAR: f32 = 5.;
const OUT: f32 = 4.;
/// The way of a line that comes back to where it began.
const LOOP: Vector = Vector::new(34., 20.);
const PAD: f32 = 12.;
/// From the word of a frame to what it says: past the line and the bar at its left.
const SAY: f32 = 24.;
/// A drawing higher than this has the names below as well.
const HIGH: f32 = 460.;
const NUMBER: Type = Type::new(10.5).bold();
const TAG: Type = Type::new(11.5).bold();

struct Frame {
    word: &'static str,
    lines: Vec<String>,
    color: Option<[u8; 3]>,
    top: f32,
    left: f32,
    right: f32,
    /// Where its other parts begin.
    parts: Vec<(f32, Vec<String>)>,
}
/// What lies below and above each other.
#[derive(Default)]
struct Layers {
    under: Scene,
    lives: Scene,
    frames: Scene,
    bars: Scene,
    over: Scene,
}
struct Lay<'a> {
    chart: &'a Chart,
    /// The middle of each name.
    xs: Vec<f32>,
    halves: Vec<f32>,
    y: f32,
    /// Where the last line was.
    line: f32,
    bars: Vec<Vec<f32>>,
    frames: Vec<Frame>,
    layers: Layers,
    left: f32,
    right: f32,
    /// Where words stand that the line below a name is not to cross.
    words: Vec<Rectangle>,
}
pub fn scene(chart: &Chart) -> Scene {
    let halves: Vec<f32> = chart.actors.iter().map(half).collect();
    let mut lay = Lay {
        chart,
        xs: places(chart, &halves),
        halves,
        y: 0.,
        line: 0.,
        bars: vec![Vec::new(); chart.actors.len()],
        frames: Vec::new(),
        layers: Layers::default(),
        left: f32::INFINITY,
        right: f32::NEG_INFINITY,
        words: Vec::new(),
    };
    lay.all()
}
fn half(actor: &Actor) -> f32 {
    (words::size(&actor.lines, WHO).width / 2. + 14.).max(36.)
}
fn head(actor: &Actor) -> f32 {
    let words = words::size(&actor.lines, WHO).height;
    if actor.person {
        words + 40.
    } else {
        (words + 16.).max(38.)
    }
}
/// As far to the left as the names and the words between them allow.
fn places(chart: &Chart, halves: &[f32]) -> Vec<f32> {
    let mut needs: Vec<(usize, usize, f32)> = Vec::new();
    let last = chart.actors.len() - 1;
    for event in &chart.events {
        match event {
            Event::Message(m) => {
                let wide = words::size(&m.lines, SAID).width;
                let wide = wide + if m.number.is_some() { 24. } else { 0. };
                if m.from != m.to {
                    needs.push((m.from.min(m.to), m.from.max(m.to), wide + 36.))
                } else if m.from < last {
                    needs.push((m.from, m.from + 1, wide + LOOP.x + 34.))
                }
            }
            Event::Note(place, lines) => {
                let wide = words::size(lines, NOTE).width + 20.;
                match *place {
                    Place::Right(n) if n < last => needs.push((n, n + 1, wide + 34.)),
                    Place::Left(n) if n > 0 => needs.push((n - 1, n, wide + 34.)),
                    Place::Over(a, b) if a == b => {
                        if a > 0 {
                            needs.push((a - 1, a, wide / 2. + 18.))
                        }
                        if a < last {
                            needs.push((a, a + 1, wide / 2. + 18.))
                        }
                    }
                    Place::Over(a, b) => needs.push((a, b, wide - 40.)),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let mut xs = vec![0f32; chart.actors.len()];
    for n in 1..xs.len() {
        let beside = xs[n - 1] + halves[n - 1] + halves[n] + GAP;
        let needed = needs.iter().filter(|(_, to, _)| *to == n);
        xs[n] = needed
            .fold(beside, |x, (from, _, wide)| x.max(xs[*from] + wide))
            .round()
    }
    xs
}
impl Lay<'_> {
    fn all(&mut self) -> Scene {
        let chart = self.chart;
        let titled = if chart.title.is_empty() { 0. } else { 32. };
        let grouped = if chart.groups.is_empty() { 0. } else { 28. };
        let high = chart.actors.iter().map(head).fold(0., f32::max);
        let top = titled + grouped;
        self.y = top + high;
        self.heads(top, high);
        let begin = self.y;
        self.y += 14.;
        self.line = self.y;
        for n in 0..chart.events.len() {
            self.event(n)
        }
        for n in 0..self.bars.len() {
            while !self.bars[n].is_empty() {
                self.rests(n, self.y)
            }
        }
        self.y += 10.;
        self.words.sort_by(|a, b| a.y.total_cmp(&b.y));
        for n in 0..self.xs.len() {
            self.life(self.xs[n], begin)
        }
        if self.y - top > HIGH {
            let below = self.y;
            self.heads(below, high);
            self.y += high
        }
        self.groups(titled);
        self.done()
    }
    /// The line below a name, which leaves out the words on its way.
    fn life(&mut self, x: f32, begin: f32) {
        let pen = Pen::new(Tone::Rim, 1.);
        let mut from = begin;
        let ends = [Rectangle::new(at(x, self.y), Size::new(0., 0.))];
        for area in self.words.iter().chain(&ends) {
            if x < area.x - 3. || x > area.x + area.width + 3. || area.y + area.height < from {
                continue;
            }
            if area.y > from {
                let steps = open(&[at(x, from), at(x, area.y)]);
                self.layers.lives.crisp(steps, None, Some(pen))
            }
            from = area.y + area.height
        }
    }
    /// Words over the lines below the names. `place` is the middle of the side they begin at.
    fn says(&mut self, place: Point, side: Side, lines: &[String], tone: Tone) {
        let size = words::size(lines, SAID);
        let left = match side {
            Side::Left => place.x,
            Side::Middle => place.x - size.width / 2.,
            Side::Right => place.x - size.width,
        };
        let corner = at(left, place.y - size.height / 2.);
        self.words.push(Rectangle::new(corner, size));
        self.layers.over.lines(place, side, lines, SAID, tone)
    }
    /// Puts the layers over each other and everything within the margins.
    fn done(&mut self) -> Scene {
        let mut all = Scene::default();
        let layers = std::mem::take(&mut self.layers);
        for layer in [
            layers.under,
            layers.lives,
            layers.frames,
            layers.bars,
            layers.over,
        ] {
            all.items.extend(layer.items)
        }
        let title = words::width(&self.chart.title, NAME);
        let wide = (self.right - self.left).max(title);
        let middle = (self.left + self.right) / 2.;
        all.words(
            at(middle, 10.),
            Side::Middle,
            &self.chart.title,
            NAME,
            Tone::Fg,
        );
        let mut all = all.moved(Vector::new(MARGIN + wide / 2. - middle, MARGIN));
        all.size = iced::Size::new(wide + 2. * MARGIN, self.y + 2. * MARGIN);
        all
    }
    /// Something reaches from here to there.
    fn spans(&mut self, left: f32, right: f32) {
        self.left = self.left.min(left);
        self.right = self.right.max(right);
        if let Some(frame) = self.frames.last_mut() {
            frame.left = frame.left.min(left);
            frame.right = frame.right.max(right)
        }
    }
    fn heads(&mut self, top: f32, high: f32) {
        for (n, actor) in self.chart.actors.iter().enumerate() {
            let (x, half, own) = (self.xs[n], self.halves[n], head(actor));
            let over = &mut self.layers.over;
            let y = top + high - own;
            let size = words::size(&actor.lines, WHO);
            if actor.person {
                person(over, x, y + 2.);
                let middle = at(x, y + 38. + size.height / 2.);
                over.lines(middle, Side::Middle, &actor.lines, WHO, Tone::Fg)
            } else {
                let pen = Pen::new(Tone::Rim, 1.2);
                let steps = rounded(x - half, y, 2. * half, own, 6.);
                over.crisp(steps, Some(Tone::Node), Some(pen));
                over.lines(
                    at(x, y + own / 2.),
                    Side::Middle,
                    &actor.lines,
                    WHO,
                    Tone::Fg,
                )
            }
            self.left = self.left.min(x - half);
            self.right = self.right.max(x + half)
        }
    }
    /// The boxes around some of the names, over the whole height.
    fn groups(&mut self, top: f32) {
        for (g, title) in self.chart.groups.iter().enumerate() {
            let actors = self.chart.actors.iter().enumerate();
            let own = actors.filter(|(_, actor)| actor.group == Some(g));
            let sides =
                own.map(|(n, _)| (self.xs[n] - self.halves[n], self.xs[n] + self.halves[n]));
            let Some((left, right)) = sides.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else {
                continue;
            };
            let more = ((words::width(title, TAG) - (right - left)) / 2.).max(0.) + 10.;
            let (left, right) = (left - more, right + more);
            let steps = rounded(left, top, right - left, self.y - top + 10., 8.);
            let pen = Pen::new(Tone::GroupRim, 1.);
            self.layers.under.crisp(steps, Some(Tone::Group), Some(pen));
            let place = at((left + right) / 2., top + 14.);
            self.layers
                .under
                .words(place, Side::Middle, title, TAG, Tone::Muted);
            self.left = self.left.min(left);
            self.right = self.right.max(right)
        }
        if !self.chart.groups.is_empty() {
            self.y += 10.
        }
    }
    fn event(&mut self, n: usize) {
        let chart = self.chart;
        match &chart.events[n] {
            Event::Message(message) => {
                // The bar that begins with this line is there already where the line ends.
                let next = chart.events.get(n + 1);
                let begins = next == Some(&Event::Active(message.to, true));
                self.message(message, begins)
            }
            Event::Note(place, lines) => self.note(*place, lines),
            Event::Active(who, true) => {
                let from = self.line;
                self.bars[*who].push(from)
            }
            Event::Active(who, false) => self.rests(*who, self.line),
            Event::Begin(word, lines, color) => {
                self.y += 2.;
                self.frames.push(Frame {
                    word,
                    lines: lines.clone(),
                    color: *color,
                    top: self.y,
                    left: f32::INFINITY,
                    right: f32::NEG_INFINITY,
                    parts: Vec::new(),
                });
                self.y += match color {
                    Some(_) => 8.,
                    None => 12. + words::size(lines, SAID).height.max(20.),
                }
            }
            Event::Else(lines) => {
                self.y += 4.;
                if let Some(frame) = self.frames.last_mut() {
                    frame.parts.push((self.y, lines.clone()))
                }
                self.y += 12. + words::size(lines, SAID).height
            }
            Event::End => self.ends(),
        }
    }
    /// How far the bar of somebody stands out on this side.
    fn beside(&self, who: usize, right: bool, more: usize) -> f32 {
        match (self.bars[who].len() + more, right) {
            (0, _) => 0.,
            (deep, true) => BAR + OUT * (deep - 1) as f32,
            (_, false) => BAR,
        }
    }
    fn message(&mut self, m: &Message, begins: bool) {
        let size = words::size(&m.lines, SAID);
        let dash = if m.dashed { Dash::Short } else { Dash::Whole };
        let pen = Pen::new(Tone::Line, 1.4).dash(dash);
        if m.from == m.to {
            return self.comes_back(m, pen, usize::from(begins));
        }
        let right = m.to > m.from;
        let to = if right { 1. } else { -1. };
        let a = self.xs[m.from] + to * self.beside(m.from, right, 0);
        let b = self.xs[m.to] - to * self.beside(m.to, !right, usize::from(begins));
        self.y += size.height + 8.;
        let y = self.y;
        // The words stand between the two bars and beside the number.
        let by = if m.number.is_some() { to * 9. } else { 0. };
        let middle = at((a + b) / 2. + by, y - 5. - size.height / 2.);
        self.says(middle, Side::Middle, &m.lines, Tone::Fg);
        let over = &mut self.layers.over;
        tip::line(over, &[at(a, y), at(b, y)], m.tips, pen);
        number(over, m.number, at(a, y));
        let half = size.width / 2.;
        self.spans(
            a.min(b).min(middle.x - half) - 8.,
            a.max(b).max(middle.x + half) + 8.,
        );
        self.line = y;
        self.y += 14.
    }
    fn comes_back(&mut self, m: &Message, pen: Pen, more: usize) {
        let size = words::size(&m.lines, SAID);
        let x = self.xs[m.from];
        let (a, b) = (
            x + self.beside(m.from, true, 0),
            x + self.beside(m.to, true, more),
        );
        let high = LOOP.y.max(size.height - 8.);
        let y = self.y + 8.;
        let far = b + LOOP.x;
        let points = [at(a, y), at(far, y), at(far, y + high), at(b, y + high)];
        let over = &mut self.layers.over;
        tip::line(over, &points, m.tips, pen);
        number(over, m.number, at(a, y));
        self.says(at(far + 8., y + high / 2.), Side::Left, &m.lines, Tone::Fg);
        self.spans(x - 16., far + 16. + size.width);
        self.line = y + high;
        self.y = y + high + 14.
    }
    fn note(&mut self, place: Place, lines: &[String]) {
        let size = words::size(lines, NOTE);
        let (wide, high) = (size.width + 20., size.height + 12.);
        let (left, wide) = match place {
            Place::Right(n) => (self.xs[n] + self.beside(n, true, 0) + 12., wide),
            Place::Left(n) => (self.xs[n] - BAR - 12. - wide, wide),
            Place::Over(a, b) => {
                let (a, b) = (self.xs[a], self.xs[b]);
                let wide = wide.max(b - a + 44.).max(60.);
                ((a + b - wide) / 2., wide)
            }
        };
        self.y += 4.;
        let steps = rounded(left, self.y, wide, high, 3.);
        let over = &mut self.layers.over;
        over.crisp(steps, Some(Tone::Note), Some(Pen::new(Tone::NoteRim, 1.)));
        let middle = at(left + wide / 2., self.y + high / 2.);
        over.lines(middle, Side::Middle, lines, NOTE, Tone::Fg);
        self.spans(left, left + wide);
        self.y += high + 10.
    }
    fn rests(&mut self, who: usize, until: f32) {
        let Some(from) = self.bars[who].pop() else {
            return;
        };
        let x = self.xs[who] - BAR + OUT * self.bars[who].len() as f32;
        let high = (until - from).max(10.);
        let steps = rounded(x, from, 2. * BAR, high, 2.);
        let pen = Pen::new(Tone::Rim, 1.);
        // Those within it end earlier and are drawn before it.
        self.layers.bars.items.insert(0, {
            let mut own = Scene::default();
            own.crisp(steps, Some(Tone::Node), Some(pen));
            own.items.remove(0)
        })
    }
    fn ends(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        self.y += 2.;
        let empty = frame.left > frame.right;
        let first = self.xs.first().copied().unwrap_or(0.) - 20.;
        let last = self.xs.last().copied().unwrap_or(0.) + 20.;
        let (left, right) = if empty {
            (first, last)
        } else {
            (frame.left, frame.right)
        };
        let tag = words::width(frame.word, TAG) + 22.;
        let said = |lines: &[String]| words::size(lines, SAID).width;
        let parts = frame.parts.iter().map(|(_, lines)| said(lines));
        let least = parts.fold(said(&frame.lines), f32::max) + tag + SAY + 14.;
        // The word stands beside the first line and not on it.
        let left = left - tag.max(PAD);
        let right = (right + PAD).max(left + least);
        self.framed(&frame, left, right, tag);
        self.spans(left, right);
        self.y += 12.
    }
    fn framed(&mut self, frame: &Frame, left: f32, right: f32, tag: f32) {
        let (top, high) = (frame.top, self.y - frame.top);
        let steps = rounded(left, top, right - left, high, 4.);
        if let Some(color) = frame.color {
            return self
                .layers
                .under
                .crisp(steps, Some(Tone::Tint(color)), None);
        }
        let pen = Pen::new(Tone::Rim, 1.);
        let own = &mut self.layers.frames;
        own.crisp(steps, None, Some(pen));
        let (end, low) = (left + tag, top + 20.);
        let corner = [
            at(left, top),
            at(end, top),
            at(end, low - 6.),
            at(end - 6., low),
            at(left, low),
        ];
        own.crisp(polygon(&corner), Some(Tone::Node), Some(pen));
        let place = at(left + (tag - 4.) / 2., top + 10.);
        own.words(place, Side::Middle, frame.word, TAG, Tone::Muted);
        let size = words::size(&frame.lines, SAID);
        let place = at(end + SAY, top + 2. + size.height / 2.);
        self.says(place, Side::Left, &frame.lines, Tone::Muted);
        for (y, lines) in &frame.parts {
            let steps = open(&[at(left, *y), at(right, *y)]);
            let dash = Some(pen.dash(Dash::Short));
            self.layers.frames.crisp(steps, None, dash);
            let place = at(end + SAY, y + 4. + words::size(lines, SAID).height / 2.);
            self.says(place, Side::Left, lines, Tone::Muted)
        }
    }
}
fn number(scene: &mut Scene, number: Option<usize>, place: Point) {
    if let Some(number) = number {
        let text = number.to_string();
        let half = (words::width(&text, NUMBER) / 2. + 5.).max(9.);
        let steps = rounded(place.x - half, place.y - 9., 2. * half, 18., 9.);
        scene.shape(steps, Some(Tone::Fg), None);
        scene.words(place, Side::Middle, &text, NUMBER, Tone::Ground)
    }
}
fn person(scene: &mut Scene, x: f32, y: f32) {
    let pen = Some(Pen::new(Tone::Fg, 1.5));
    scene.shape(oval(at(x, y + 6.), 5.5, 5.5), None, pen);
    let limbs = [
        Step::Move(at(x, y + 11.5)),
        Step::Line(at(x, y + 23.)),
        Step::Move(at(x - 9., y + 16.)),
        Step::Line(at(x + 9., y + 16.)),
        Step::Move(at(x - 7., y + 33.)),
        Step::Line(at(x, y + 23.)),
        Step::Line(at(x + 7., y + 33.)),
    ];
    scene.shape(limbs.to_vec(), None, pen)
}
