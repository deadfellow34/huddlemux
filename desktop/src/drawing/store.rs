//! What was drawn. The window only looks here while it draws itself; what is missing is made
//! beside it, one at a time, and kept until others need the room.
use super::{Kind, Why, formula, mermaid, raster, scene::Scene};
use crate::{app::Msg, extra, theme::Ink};
use iced::{Size, Subscription, futures::SinkExt, widget::image::Handle};
use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::sync::Notify;

/// So many bytes of pixels, so many drawings, and so many that wait.
const BYTES: usize = 96 << 20;
const DRAWINGS: usize = 300;
const WAITING: usize = 48;
/// The looks that are kept of one drawing: its place in the answer, and the large one.
const LOOKS: usize = 2;
/// The pixels of a new one, once all of them take more room than they may.
const SMALL: f32 = 500_000.;
/// What was seen a moment ago is not thrown away, however large it is: it would be made
/// again at once.
const SEEN: Duration = Duration::from_secs(3);

/// The place that a drawing has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub width: f32,
    pub height: f32,
    /// How much smaller and how much larger than it is it can become.
    pub least: f32,
    pub most: f32,
}
impl Room {
    /// Steps of a twentieth, so that a window that is dragged needs no new pixels each time.
    pub fn factor(&self, size: Size) -> f32 {
        let fits = (self.width / size.width).min(self.height / size.height);
        let steps = (fits * 20. + 0.001).floor() / 20.;
        let own = if fits >= self.most { self.most } else { steps };
        own.max(self.least).min(self.most)
    }
}
pub enum Seen {
    /// Nobody knows yet what it is.
    Waits,
    Cannot(Why),
    /// Its size on the page, and its pixels as soon as they are there.
    Drawn(Option<Handle>, Size),
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    colors: u64,
    scale: f32,
}
struct Pixels {
    look: Look,
    handle: Handle,
    bytes: usize,
    used: Instant,
}
enum State {
    Waits,
    Cannot(Why),
    Known(Arc<Scene>),
}
struct Drawing {
    kind: Kind,
    source: Arc<str>,
    state: State,
    pixels: Vec<Pixels>,
    /// What is being made, or waits for it.
    asked: Option<Look>,
    used: Instant,
    /// The reader wants to see the code.
    coded: bool,
}
struct Job {
    key: u64,
    kind: Kind,
    source: Arc<str>,
    scene: Option<Arc<Scene>>,
    colors: u64,
    ink: Ink,
    room: Room,
    screen: f32,
    /// So many pixels at most.
    most: f32,
}
type Made = Result<(Arc<Scene>, Option<(Look, raster::Pixels)>), Why>;
#[derive(Default)]
struct Store {
    all: HashMap<u64, Drawing>,
    jobs: VecDeque<Job>,
}
static STORE: Mutex<Option<Store>> = Mutex::new(None);
static WORK: Notify = Notify::const_new();

/// The store holds no rule that a thread which died could have broken half way.
fn with<T>(act: impl FnOnce(&mut Store) -> T) -> T {
    let mut store: MutexGuard<_> = STORE.lock().unwrap_or_else(|e| e.into_inner());
    act(store.get_or_insert_default())
}
pub fn key(kind: Kind, source: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    (kind as u8, source).hash(&mut hasher);
    hasher.finish()
}
/// All the colours that a drawing can have.
fn colors(c: &Ink) -> u64 {
    let mut hasher = DefaultHasher::new();
    let own = [
        c.bg,
        c.layer,
        c.sunken,
        c.strong,
        c.fg,
        c.muted,
        c.gold,
        c.red,
        c.line(),
        c.link(),
    ];
    for color in own {
        color.into_linear().map(f32::to_bits).hash(&mut hasher)
    }
    hasher.finish()
}
/// How it looks in this place. What is missing for that begins to be made.
pub fn look(kind: Kind, source: &str, room: Room, c: &Ink) -> Seen {
    let screen = crate::graphics::scale();
    let (key, now) = (key(kind, source), Instant::now());
    let (colors, ink) = (colors(c), *c);
    let (seen, asked) = with(|store| {
        let own = store.all.entry(key).or_insert_with(|| Drawing {
            kind,
            source: source.into(),
            state: State::Waits,
            pixels: Vec::new(),
            asked: None,
            used: now,
            coded: false,
        });
        own.used = now;
        let scene = match &own.state {
            State::Cannot(why) => return (Seen::Cannot(*why), false),
            State::Waits => None,
            State::Known(scene) => Some(scene.clone()),
        };
        let want = Look {
            colors,
            scale: scene.as_ref().map_or(0., |s| scale(s, room, screen)),
        };
        let seen = match &scene {
            Some(scene) => own.seen(scene, room, screen, want, now),
            None => (Seen::Waits, true),
        };
        let asks = seen.1 && own.asked != Some(want);
        if asks {
            own.asked = Some(want);
            let source = own.source.clone();
            store.push(Job {
                key,
                kind,
                source,
                scene,
                colors,
                ink,
                room,
                screen,
                most: f32::INFINITY,
            })
        }
        (seen.0, asks)
    });
    if asked {
        WORK.notify_one()
    }
    seen
}
/// Pixels for one point of the scene.
fn scale(scene: &Scene, room: Room, screen: f32) -> f32 {
    raster::bounded(scene, room.factor(scene.size) * screen)
}
impl Drawing {
    /// The pixels for this place, or others until those are there. True when they are missing.
    fn seen(
        &mut self,
        scene: &Scene,
        room: Room,
        screen: f32,
        want: Look,
        now: Instant,
    ) -> (Seen, bool) {
        let factor = room.factor(scene.size) * screen;
        // Whole pixels, so that nothing between them blurs it.
        let side = |n: f32| (n * factor).ceil().max(1.) / screen;
        let size = Size::new(side(scene.size.width), side(scene.size.height));
        let far = |p: &Pixels| {
            let colors = if p.look.colors == want.colors {
                0.
            } else {
                1000.
            };
            colors + (p.look.scale - want.scale).abs()
        };
        let near = self
            .pixels
            .iter_mut()
            .min_by(|a, b| far(a).total_cmp(&far(b)));
        let Some(near) = near else {
            return (Seen::Drawn(None, size), true);
        };
        near.used = now;
        let handle = Some(near.handle.clone());
        (Seen::Drawn(handle, size), near.look != want)
    }
}
impl Store {
    /// The newest comes first: it is what is seen now.
    fn push(&mut self, job: Job) {
        self.jobs.retain(|old| old.key != job.key);
        self.jobs.push_back(job);
        if self.jobs.len() > WAITING
            && let Some(old) = self.jobs.pop_front()
            && let Some(own) = self.all.get_mut(&old.key)
        {
            own.asked = None
        }
    }
    fn done(&mut self, key: u64, made: Made) {
        let now = Instant::now();
        let Some(own) = self.all.get_mut(&key) else {
            return;
        };
        match made {
            Err(why) => own.state = State::Cannot(why),
            Ok((scene, pixels)) => {
                own.state = State::Known(scene);
                if let Some((look, pixels)) = pixels {
                    let bytes = pixels.bytes.len();
                    let handle = Handle::from_rgba(pixels.width, pixels.height, pixels.bytes);
                    own.pixels.retain(|old| old.look != look);
                    own.pixels.sort_by_key(|old| std::cmp::Reverse(old.used));
                    own.pixels.truncate(LOOKS - 1);
                    own.pixels.push(Pixels {
                        look,
                        handle,
                        bytes,
                        used: now,
                    })
                }
            }
        }
        // Another look can have been asked for in the meantime.
        if !self.jobs.iter().any(|job| job.key == key)
            && let Some(own) = self.all.get_mut(&key)
        {
            own.asked = None
        }
        self.tidy(now)
    }
    fn bytes(&self) -> usize {
        let pixels = self.all.values().flat_map(|own| &own.pixels);
        pixels.map(|p| p.bytes).sum()
    }
    fn tidy(&mut self, now: Instant) {
        let old = |used: Instant| now.duration_since(used) > SEEN;
        let mut all = self.bytes();
        while all > BYTES {
            let pixels = self
                .all
                .iter()
                .flat_map(|(key, own)| own.pixels.iter().map(|p| (*key, p)));
            let oldest = pixels
                .filter(|(_, p)| old(p.used))
                .min_by_key(|(_, p)| p.used);
            let Some((key, look, size)) = oldest.map(|(key, p)| (key, p.look, p.bytes)) else {
                break;
            };
            if let Some(own) = self.all.get_mut(&key) {
                own.pixels.retain(|p| p.look != look)
            }
            all -= size
        }
        while self.all.len() > DRAWINGS {
            let used = self.all.iter().filter(|(_, own)| old(own.used));
            let Some(key) = used.min_by_key(|(_, own)| own.used).map(|(key, _)| *key) else {
                break;
            };
            self.all.remove(&key);
        }
    }
}
impl Job {
    fn run(self) -> Made {
        let scene = match self.scene {
            Some(scene) => scene,
            None => Arc::new(match self.kind {
                Kind::Diagram => mermaid::scene(&self.source)?,
                Kind::Formula => formula::scene(&self.source).ok_or(Why::Broken)?,
            }),
        };
        let look = Look {
            colors: self.colors,
            scale: scale(&scene, self.room, self.screen),
        };
        // A card has a colour of its own; a formula stands on that of its message.
        let ground = (self.kind == Kind::Diagram).then_some(self.ink.sunken);
        // One with fewer pixels has the same look: nobody asks for it again.
        let points = (scene.size.width * scene.size.height).max(1.);
        let scale = look.scale.min((self.most / points).sqrt());
        let pixels = raster::paint(&scene, &self.ink, scale, ground).ok_or(Why::Large)?;
        Ok((scene, Some((look, pixels))))
    }
}
/// Makes the next one. None when nothing waits.
fn next() -> Option<Job> {
    with(|store| {
        let mut job = store.jobs.pop_back()?;
        if store.bytes() > BYTES {
            job.most = SMALL
        }
        Some(job)
    })
}
/// Makes what the window asked for, for as long as it is there.
pub fn work() -> Subscription<Msg> {
    Subscription::run(|| {
        iced::stream::channel(4, async |mut window| {
            loop {
                let Some(job) = next() else {
                    WORK.notified().await;
                    continue;
                };
                let key = job.key;
                let made = tokio::task::spawn_blocking(move || job.run()).await;
                // One that did not come to an end is not tried again. It can have held the
                // lock on the fonts, without which the window draws no letter.
                let made = made.unwrap_or_else(|_| {
                    iced::advanced::graphics::text::font_system().clear_poison();
                    Err(Why::Broken)
                });
                with(|store| store.done(key, made));
                let told = extra::Act::Drawing(super::Act::Drawn);
                if window.send(told.into()).await.is_err() {
                    return;
                }
            }
        })
    })
}
/// Whether the reader wants the code of this one, and the change of it.
pub fn coded(key: u64) -> bool {
    with(|store| store.all.get(&key).is_some_and(|own| own.coded))
}
pub fn switch(key: u64, coded: bool) {
    with(|store| {
        if let Some(own) = store.all.get_mut(&key) {
            own.coded = coded
        }
    })
}
pub fn source(key: u64) -> Option<(Kind, Arc<str>)> {
    with(|store| {
        store
            .all
            .get(&key)
            .map(|own| (own.kind, own.source.clone()))
    })
}
/// The size of a drawing as it is, once it is known.
pub fn size(key: u64) -> Option<Size> {
    with(|store| match &store.all.get(&key)?.state {
        State::Known(scene) => Some(scene.size),
        _ => None,
    })
}
/// Whether nothing waits and nothing is being made.
#[cfg(feature = "visual-test")]
pub fn idle() -> bool {
    with(|store| store.all.values().all(|own| own.asked.is_none()))
}
/// Does all that waits, here and now.
#[cfg(test)]
pub fn finish() {
    // Tests run beside each other: when this ends, nothing that waited is still being made.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    while let Some(job) = next() {
        let key = job.key;
        let made = job.run();
        with(|store| store.done(key, made))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room {
        width: 600.,
        height: f32::INFINITY,
        least: 0.7,
        most: 1.,
    };
    fn seen(source: &str, room: Room, c: &Ink) -> Seen {
        look(Kind::Diagram, source, room, c);
        finish();
        look(Kind::Diagram, source, room, c)
    }
    #[test]
    fn it_is_drawn_once_for_every_look() {
        let source = "graph TD\nStore-->Once";
        let (dark, light) = (Ink::new(true), Ink::new(false));
        assert!(matches!(
            look(Kind::Diagram, source, ROOM, &dark),
            Seen::Waits
        ));
        let Seen::Drawn(Some(first), size) = seen(source, ROOM, &dark) else {
            panic!("it is not drawn")
        };
        assert!(size.width > 40. && size.width < 600.);
        let Seen::Drawn(Some(again), _) = seen(source, ROOM, &dark) else {
            panic!()
        };
        assert_eq!(first.id(), again.id());
        // The old one stays until the one with the new colours is there.
        let Seen::Drawn(Some(old), _) = look(Kind::Diagram, source, ROOM, &light) else {
            panic!()
        };
        assert_eq!(first.id(), old.id());
        let Seen::Drawn(Some(new), _) = seen(source, ROOM, &light) else {
            panic!()
        };
        assert_ne!(first.id(), new.id());
    }
    #[test]
    fn what_cannot_be_read_says_why_and_is_not_tried_again() {
        let c = Ink::new(true);
        let bad = "graph TD\nStore[";
        assert!(matches!(seen(bad, ROOM, &c), Seen::Cannot(Why::Broken)));
        let waits = |store: &mut Store| store.all[&key(Kind::Diagram, bad)].asked.is_some();
        assert!(!with(waits));
        assert!(matches!(
            seen("mindmap\nStore", ROOM, &c),
            Seen::Cannot(Why::Unknown)
        ));
    }
    #[test]
    fn many_large_ones_do_not_fill_the_memory() {
        let mut store = Store::default();
        let c = Ink::new(true);
        let now = Instant::now();
        for key in 0..40u64 {
            store.all.insert(
                key,
                Drawing {
                    kind: Kind::Diagram,
                    source: "graph TD\nViele-->Grosse".into(),
                    state: State::Waits,
                    pixels: Vec::new(),
                    asked: None,
                    used: now,
                    coded: false,
                },
            );
            for screen in [1., 2., 3.] {
                let most = match store.bytes() > BYTES {
                    true => SMALL,
                    false => f32::INFINITY,
                };
                let job = Job {
                    key,
                    kind: Kind::Diagram,
                    source: "graph TD\nViele-->Grosse".into(),
                    scene: None,
                    colors: 1,
                    ink: c,
                    room: Room {
                        least: 6.,
                        most: 6.,
                        ..ROOM
                    },
                    screen,
                    most,
                };
                store.done(key, job.run());
            }
            assert!(store.all[&key].pixels.len() <= LOOKS);
        }
        // All of them are in view, so none goes; the later ones are only less fine.
        assert!(store.bytes() < BYTES + (12 << 20) * 4 + 40 * 2 * 4 * SMALL as usize);
    }
    #[test]
    fn a_wide_one_becomes_smaller_but_not_too_small() {
        let size = Size::new(1000., 300.);
        let room = |width| Room { width, ..ROOM };
        assert_eq!(room(2000.).factor(size), 1.);
        assert_eq!(room(860.).factor(size), 0.85);
        assert_eq!(room(300.).factor(size), 0.7);
    }
}
